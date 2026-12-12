use std::{collections::HashMap, time::Duration};

use bevy_ecs::prelude::*;

use crate::{
    ShellConfig,
    animation::{LinearFade, MotionDriver, SpringConfig},
    components::{
        InputDevices, OnOutput, OutputMode, ThumbnailFrom, ThumbnailRect, ThumbnailTarget,
        UiOffset, UiOpacity, UiScale, Unmapped,
    },
    geometry::{Point, Rect},
    ops::RedrawRequest,
    policy::UiMotionCmd,
    system::{LockState, Power, PowerState, SessionLock},
    time::FrameClock,
};

use super::{Density, InputKind, SurfaceKind, UiComposite, UiSurface, animated_surface};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    SlideDown,
    SlideLeft,
    ZoomFade,
    Fade,
    OverviewFade,
}

impl TransitionKind {
    pub(super) fn of(surface: SurfaceKind) -> Option<Self> {
        match surface {
            SurfaceKind::ControlCenter => Some(Self::SlideDown),
            SurfaceKind::NotificationCenter => Some(Self::SlideLeft),
            SurfaceKind::Launchpad => Some(Self::ZoomFade),
            SurfaceKind::WindowList => Some(Self::OverviewFade),
            SurfaceKind::Menu(_) => Some(Self::Fade),
            _ => None,
        }
    }

    fn compose(self, rect: Rect, progress: f64) -> UiComposite {
        let base = UiComposite::default();
        match self {
            Self::SlideDown => UiComposite {
                offset: UiOffset(Point::new(0.0, (progress - 1.0) * (rect.y + rect.height))),
                ..base
            },
            Self::SlideLeft => UiComposite {
                offset: UiOffset(Point::new((1.0 - progress) * rect.width, 0.0)),
                ..base
            },
            Self::ZoomFade => UiComposite {
                opacity: UiOpacity(progress as f32),
                scale: UiScale((1.1 - 0.1 * progress) as f32),
                ..base
            },
            Self::Fade | Self::OverviewFade => UiComposite {
                opacity: UiOpacity(progress as f32),
                ..base
            },
        }
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct UiTransition {
    pub kind: TransitionKind,
    pub driver: MotionDriver,
    pub logical_open: bool,
    pub last_sample: Duration,
}

impl UiTransition {
    pub(crate) fn composite(&self, rect: Rect) -> UiComposite {
        self.kind.compose(rect, self.driver.position())
    }

    pub(super) fn new(
        kind: TransitionKind,
        open: bool,
        now: Duration,
        config: SpringConfig,
    ) -> Self {
        let mut transition = Self {
            kind,
            driver: if kind == TransitionKind::Fade {
                let mut fade = LinearFade::default();
                fade.snap(if open { 1.0 } else { 0.0 });
                MotionDriver::Linear(fade)
            } else {
                MotionDriver::spring(0.0, config)
            },
            logical_open: false,
            last_sample: now,
        };
        transition.sync_open(open, now, config);
        transition
    }

    pub(super) fn sync_open(&mut self, open: bool, now: Duration, config: SpringConfig) {
        if self.logical_open == open {
            return;
        }
        self.logical_open = open;
        self.restart_clock(now);
        match &mut self.driver {
            MotionDriver::Linear(fade) if !open => fade.begin(0.0, 0.1),
            driver => driver.release_discrete(if open { 1.0 } else { 0.0 }, config),
        }
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.driver.set_config(config);
    }

    fn restart_clock(&mut self, now: Duration) {
        self.last_sample = if self.driver.is_animating() {
            now.max(self.last_sample)
        } else {
            now
        };
    }

    fn apply(&mut self, command: UiMotionCmd, now: Duration, config: SpringConfig) {
        let target = if self.logical_open { 1.0 } else { 0.0 };
        match command {
            UiMotionCmd::Track { progress, .. } => {
                self.driver.track(progress);
                self.last_sample = now;
            }
            UiMotionCmd::Commit { open, velocity, .. } if open == self.logical_open => {
                self.restart_clock(now);
                self.driver.release_gesture(target, velocity, config);
            }
            UiMotionCmd::Cancel { .. } | UiMotionCmd::Commit { .. }
                if self.driver.is_tracking() =>
            {
                self.restart_clock(now);
                self.driver.cancel_gesture(target, config);
            }
            _ => {}
        }
    }
}

pub(super) fn spawn_ui_surface(
    commands: &mut Commands,
    surface: UiSurface,
    transition: Option<UiTransition>,
) {
    let pose = transition.map_or_else(UiComposite::default, |motion| {
        motion.composite(surface.rect)
    });
    let mut entity = commands.spawn((surface, pose.offset, pose.opacity, pose.scale));
    if let Some(transition) = transition {
        entity.insert(transition);
    }
}

pub fn apply_ui_motion_cmds(
    mut commands: Commands,
    mut messages: MessageReader<UiMotionCmd>,
    mut surfaces: Query<(&UiSurface, &mut UiTransition)>,
    modes: Query<&OutputMode>,
    config: Res<ShellConfig>,
    devices: Res<InputDevices>,
    lock: Res<SessionLock>,
    power: Res<Power>,
    clock: Res<FrameClock>,
    mut redraw: ResMut<RedrawRequest>,
) {
    let spring = SpringConfig::from_config(&config.0.animation);
    let mut pending = HashMap::<_, (UiSurface, UiTransition)>::new();
    for &message in messages.read() {
        let (output, kind) = message.surface();
        let Some(transition_kind) =
            TransitionKind::of(kind).filter(|kind| *kind != TransitionKind::Fade)
        else {
            continue;
        };
        if let Some((_, mut transition)) = surfaces
            .iter_mut()
            .find(|(surface, _)| (surface.output, surface.kind) == (output, kind))
        {
            let mut next = *transition;
            next.apply(message, clock.now, spring);
            if transition.set_if_neq(next) {
                redraw.queue(output);
            }
        } else if let Some((_, transition)) = pending.get_mut(&(output, kind)) {
            transition.apply(message, clock.now, spring);
        } else if matches!(message, UiMotionCmd::Track { .. })
            && lock.state == LockState::Unlocked
            && !matches!(power.state, PowerState::Off | PowerState::Suspending)
            && let Ok(mode) = modes.get(output)
        {
            let touchscreen = devices
                .touchscreens
                .values()
                .any(|mapped| *mapped == output);
            let bar_height =
                f64::from(Density::resolve(&config.0, touchscreen, false).bar_height());
            let surface = animated_surface(
                output,
                mode.logical_size(),
                bar_height,
                &config.0,
                kind,
                InputKind::Touch,
            );
            let mut transition = UiTransition::new(transition_kind, false, clock.now, spring);
            transition.apply(message, clock.now, spring);
            pending.insert((output, kind), (surface, transition));
        }
    }
    for (_, (surface, transition)) in pending {
        redraw.queue(surface.output);
        spawn_ui_surface(&mut commands, surface, Some(transition));
    }
}

type AnimatedSurfaces<'world, 'state> = Query<
    'world,
    'state,
    (
        &'static UiSurface,
        &'static mut UiTransition,
        &'static mut UiOffset,
        &'static mut UiOpacity,
        &'static mut UiScale,
    ),
>;

pub fn advance_ui_transitions(
    clock: Res<FrameClock>,
    mut surfaces: AnimatedSurfaces,
    mut redraw: ResMut<RedrawRequest>,
) {
    for (surface, mut transition, mut offset, mut opacity, mut scale) in &mut surfaces {
        let sample = clock.next_present(surface.output).max(clock.now);
        let dt = sample.saturating_sub(transition.last_sample).as_secs_f64();
        let mut next = *transition;
        let elapsed = if next.kind == TransitionKind::Fade {
            dt
        } else {
            dt.min(0.1)
        };
        let mut queue = next.driver.step(elapsed) && dt > 0.0;
        next.last_sample = next.last_sample.max(sample);
        transition.set_if_neq(next);
        let pose = transition.composite(surface.rect);
        queue |= offset.set_if_neq(pose.offset);
        queue |= opacity.set_if_neq(pose.opacity);
        queue |= scale.set_if_neq(pose.scale);
        if queue {
            redraw.queue(surface.output);
        }
    }
}

pub fn despawn_settled_ui_surfaces(
    mut commands: Commands,
    surfaces: Query<(Entity, &UiSurface, &UiTransition)>,
    mut redraw: ResMut<RedrawRequest>,
) {
    for (entity, surface, transition) in &surfaces {
        if !transition.logical_open
            && !transition.driver.is_tracking()
            && !transition.driver.is_animating()
        {
            commands.entity(entity).despawn();
            redraw.queue(surface.output);
        }
    }
}

pub(crate) fn remove_thumbnail(commands: &mut Commands, window: Entity) {
    commands
        .entity(window)
        .remove::<(ThumbnailFrom, ThumbnailTarget, ThumbnailRect)>();
}

pub fn animate_thumbnails(
    mut commands: Commands,
    lists: Query<(&UiSurface, &UiTransition, Ref<UiOpacity>)>,
    mut windows: Query<(
        Entity,
        Option<Ref<OnOutput>>,
        Ref<ThumbnailFrom>,
        Ref<ThumbnailTarget>,
        Option<&mut ThumbnailRect>,
        Has<Unmapped>,
    )>,
) {
    for (window, output, from, target, rect, unmapped) in &mut windows {
        let Some((_, transition, opacity)) =
            output.as_ref().filter(|_| !unmapped).and_then(|output| {
                lists.iter().find(|(surface, _, _)| {
                    surface.kind == SurfaceKind::WindowList && surface.output == output.0
                })
            })
        else {
            remove_thumbnail(&mut commands, window);
            continue;
        };
        if rect.is_some()
            && !opacity.is_changed()
            && !target.is_changed()
            && !from.is_changed()
            && !output.is_some_and(|output| output.is_changed())
        {
            continue;
        }
        let progress = transition.driver.position();
        let lerp = |start, end| start + (end - start) * progress;
        let next = ThumbnailRect(Rect::new(
            lerp(from.0.x, target.0.x),
            lerp(from.0.y, target.0.y),
            lerp(from.0.width, target.0.width),
            lerp(from.0.height, target.0.height),
        ));
        if let Some(mut rect) = rect {
            rect.set_if_neq(next);
        } else {
            commands.entity(window).insert(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::system::RunSystemOnce;

    #[test]
    fn slide_down_clears_the_top_inset_at_zero_progress() {
        let panel = Rect::new(312.0, 40.0, 320.0, 522.0);
        let pose = TransitionKind::SlideDown.compose(panel, 0.0);
        let rect = UiSurface::composited_rect(panel, pose);
        assert_eq!(rect.y + rect.height, 0.0);
    }

    #[test]
    fn each_output_advances_only_its_own_transition_and_redraw() {
        let mut world = World::new();
        world.init_resource::<RedrawRequest>();
        world.init_resource::<FrameClock>();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let now = Duration::from_secs(1);
        world.resource_mut::<FrameClock>().now = now;
        let mut transition = UiTransition::new(
            TransitionKind::SlideDown,
            false,
            now,
            SpringConfig::default(),
        );
        transition.last_sample = now;
        transition.driver = MotionDriver::spring(0.0, SpringConfig::default());
        transition
            .driver
            .release_discrete(1.0, SpringConfig::default());
        let first_entity = world
            .spawn((
                UiSurface {
                    output: first,
                    kind: SurfaceKind::ControlCenter,
                    rect: crate::geometry::Rect::new(0.0, 0.0, 320.0, 200.0),
                    density: Density::Compact,
                    opened_by: InputKind::Touch,
                },
                transition,
                UiOffset::default(),
                UiOpacity::default(),
                UiScale::default(),
            ))
            .id();
        let second_entity = world
            .spawn((
                UiSurface {
                    output: second,
                    kind: SurfaceKind::ControlCenter,
                    rect: crate::geometry::Rect::new(0.0, 0.0, 320.0, 200.0),
                    density: Density::Compact,
                    opened_by: InputKind::Touch,
                },
                transition,
                UiOffset::default(),
                UiOpacity::default(),
                UiScale::default(),
            ))
            .id();
        world
            .resource_mut::<FrameClock>()
            .set_next_present(first, now + Duration::from_nanos(16_666_667));
        world
            .resource_mut::<FrameClock>()
            .set_next_present(second, now + Duration::from_nanos(8_333_333));
        world.resource_mut::<RedrawRequest>().0.clear();
        world.run_system_once(advance_ui_transitions).unwrap();
        let first_after_first = world
            .get::<UiTransition>(first_entity)
            .unwrap()
            .driver
            .position();
        let second_after_first = world
            .get::<UiTransition>(second_entity)
            .unwrap()
            .driver
            .position();
        assert!(first_after_first > second_after_first);
        let redraw = world.resource::<RedrawRequest>();
        assert!(redraw.0.contains(&first));
        assert!(redraw.0.contains(&second));

        world.resource_mut::<FrameClock>().now = now + Duration::from_nanos(16_666_667);
        world.resource_mut::<RedrawRequest>().0.clear();
        world.run_system_once(advance_ui_transitions).unwrap();
        let second_after_second = world
            .get::<UiTransition>(second_entity)
            .unwrap()
            .driver
            .position();
        assert!(
            second_after_second > second_after_first,
            "the 120 Hz output must advance on its own next_present"
        );
        assert_eq!(
            world
                .get::<UiTransition>(first_entity)
                .unwrap()
                .driver
                .position(),
            first_after_first,
            "sampling the 120 Hz output must not advance the 60 Hz output"
        );
        assert_eq!(
            world.resource::<RedrawRequest>().0,
            vec![second],
            "sampling the 120 Hz output must only queue that output"
        );
    }
}
