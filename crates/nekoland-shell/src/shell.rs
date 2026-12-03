use std::time::Duration;

use bevy_app::App;
use bevy_ecs::prelude::*;

use crate::{
    components::*,
    geometry::{Point, Rect, Size},
    ops::{Op, PendingOps, RedrawRequest, TimerKey},
    time::{FrameClock, TimerFired, TimerService},
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameInput {
    pub now: Duration,
    pub next_present: Vec<(Entity, Duration)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Configure {
    pub entity: Entity,
    pub size: Size,
    pub states: TargetStates,
    pub bounds: Size,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputChange {
    pub entity: Entity,
    pub transform: Option<nekoland_config::Transform>,
    pub scale: Option<crate::geometry::Scale120>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpdateOutput {
    pub configures: Vec<Configure>,
    pub outputs: Vec<OutputChange>,
    pub redraw: Vec<Entity>,
    pub ops: Vec<Op>,
    pub transaction: Option<crate::ops::PendingTransaction>,
}

impl UpdateOutput {
    pub fn clear(&mut self) {
        self.configures.clear();
        self.outputs.clear();
        self.redraw.clear();
        self.ops.clear();
        self.transaction = None;
    }
}

pub struct Shell {
    app: App,
    timers: TimerService,
    pending_backend: Vec<TimerKey>,
    last_transaction: Option<crate::ops::PendingTransaction>,
}

impl Shell {
    pub fn new(config: nekoland_config::Config, clock: crate::time::ClockMode) -> Self {
        let mut app = crate::shell_app();
        let timers = TimerService::default();
        app.insert_resource(FrameClock::new(clock));
        app.insert_resource(crate::ShellConfig(config.clone()));
        let now = app.world().resource::<FrameClock>().now;
        app.world_mut()
            .resource_mut::<crate::system::Power>()
            .last_activity = now;
        {
            let mut rotation = *app.world().resource::<Rotation>();
            rotation.auto = config.rotation.applies_sensor();
            rotation.locked = config.rotation.locked;
            app.world_mut().insert_resource(rotation);
        }
        {
            let mut osk = app.world_mut().resource_mut::<crate::osk::Osk>();
            osk.load_user_overrides();
            osk.apply_config(&config);
        }
        app.finish();
        app.cleanup();
        Self {
            app,
            timers,
            pending_backend: Vec::new(),
            last_transaction: None,
        }
    }

    pub fn world(&self) -> &World {
        self.app.world()
    }

    pub fn resource<R: Resource>(&self) -> Option<&R> {
        self.app.world().get_resource::<R>()
    }

    pub fn send<M: bevy_ecs::message::Message>(&mut self, msg: M) {
        self.app.world_mut().write_message(msg);
    }

    pub fn timer(&self) -> &TimerService {
        &self.timers
    }

    pub fn timer_mut(&mut self) -> &mut TimerService {
        &mut self.timers
    }

    pub fn clock(&self) -> Duration {
        self.app.world().resource::<FrameClock>().now
    }

    pub fn set_clock_now(&mut self, now: Duration) {
        self.app
            .world_mut()
            .resource_mut::<FrameClock>()
            .set_now(now);
    }

    pub fn advance_clock(&mut self, by: Duration) {
        self.app
            .world_mut()
            .resource_mut::<FrameClock>()
            .advance(by);
    }

    pub fn set_next_present(&mut self, output: Entity, at: Duration) {
        self.app
            .world_mut()
            .resource_mut::<FrameClock>()
            .set_next_present(output, at);
    }

    pub fn update(&mut self, frame: &FrameInput, out: &mut UpdateOutput) {
        out.ops.clear();
        out.redraw.clear();
        self.note_schedule_run();
        {
            let mut clock = self.app.world_mut().resource_mut::<FrameClock>();
            clock.set_now(frame.now);
            for (output, at) in &frame.next_present {
                clock.set_next_present(*output, *at);
            }
        }
        let due = self.timers.remove_due(frame.now);
        self.collect_backend_timers(&due);
        for key in due {
            self.app.world_mut().write_message(TimerFired(key));
        }
        self.app.update();
        let now = self.clock();
        let ops = self.app.world_mut().resource_mut::<PendingOps>().take();
        let mut external = Vec::new();
        for op in ops {
            match op {
                Op::ArmTimer(key, delay) => self.timers.arm(key, now + delay),
                Op::DisarmTimer(key) => self.timers.disarm(&key),
                other => external.push(other),
            }
        }
        out.ops.extend(external);
        out.redraw
            .extend(self.app.world_mut().resource_mut::<RedrawRequest>().take());
        out.configures.extend(
            self.app
                .world_mut()
                .resource_mut::<crate::ops::PendingConfigures>()
                .take(),
        );
        out.outputs.extend(
            self.app
                .world_mut()
                .resource_mut::<crate::ops::PendingOutputChanges>()
                .take(),
        );
        let transaction = self
            .app
            .world()
            .get_resource::<crate::ops::PendingTransaction>()
            .cloned()
            .filter(|transaction| transaction.reason.is_some());
        if transaction != self.last_transaction {
            out.transaction = transaction.clone();
            self.last_transaction = transaction;
        }
    }

    fn note_schedule_run(&mut self) {
        if let Some(mut stats) = self
            .app
            .world_mut()
            .get_resource_mut::<crate::ops::LayoutStats>()
        {
            stats.schedule_runs = stats.schedule_runs.saturating_add(1);
            stats.max_schedule_runs = stats.max_schedule_runs.max(stats.schedule_runs);
        }
    }

    /// Starts a new main-loop iteration: layout and schedule counters restart.
    pub fn begin_loop_iteration(&mut self) {
        if let Some(mut stats) = self
            .app
            .world_mut()
            .get_resource_mut::<crate::ops::LayoutStats>()
        {
            stats.last_updates = 0;
            stats.schedule_runs = 0;
        }
    }

    pub fn schedule_runs(&self) -> u64 {
        self.app
            .world()
            .get_resource::<crate::ops::LayoutStats>()
            .map_or(0, |stats| stats.schedule_runs)
    }

    pub fn max_schedule_runs(&self) -> u64 {
        self.app
            .world()
            .get_resource::<crate::ops::LayoutStats>()
            .map_or(0, |stats| stats.max_schedule_runs)
    }

    pub fn fire_due_timers(&mut self, now: Duration) -> Vec<TimerKey> {
        self.timers.remove_due(now)
    }

    /// Removes all due timers and queues their `TimerFired` messages so the
    /// next `update()` can run the matching policy systems.
    pub fn take_due_timers(&mut self, now: Duration) -> Vec<TimerKey> {
        let due = self.timers.remove_due(now);
        self.collect_backend_timers(&due);
        for key in &due {
            self.deliver_timer(key.clone());
        }
        due
    }

    fn collect_backend_timers(&mut self, due: &[TimerKey]) {
        self.pending_backend.extend(
            due.iter()
                .filter(|key| {
                    matches!(
                        key,
                        TimerKey::HeadlessVBlank(_)
                            | TimerKey::EstimatedVBlank(_)
                            | TimerKey::TransactionDeadline(_)
                            | TimerKey::Debounce(_)
                    )
                })
                .cloned(),
        );
    }

    pub fn deliver_timer(&mut self, key: TimerKey) {
        self.app.world_mut().write_message(TimerFired(key));
    }

    pub fn drain_backend_timers(&mut self, _now: Duration) -> Vec<TimerKey> {
        std::mem::take(&mut self.pending_backend)
    }

    pub fn next_timer_deadline(&self) -> Option<Duration> {
        self.timers.next_deadline()
    }

    pub fn arm_timer(&mut self, key: TimerKey, delay: Duration) {
        let now = self.clock();
        self.timers.arm(key, now + delay);
    }

    pub fn arm_timer_at(&mut self, key: TimerKey, at: Duration) {
        self.timers.arm(key, at);
    }

    pub fn spawn_output(&mut self, info: OutputInfo, mode: OutputMode, position: Point) -> Entity {
        let status_height = 0.0;
        let logical = mode.logical_size();
        self.app
            .world_mut()
            .spawn((
                info,
                mode,
                OutputPosition(position),
                OutputPower(PowerLevel::On),
                crate::policy::OutputGesture::default(),
                CanvasViewport::default(),
                OutputStage(crate::stage::Stage::new()),
                ExclusiveZones(Rect::new(0.0, 0.0, logical.width, logical.height)),
                WorkArea(Rect::new(
                    position.x,
                    position.y + status_height,
                    logical.width,
                    (logical.height - status_height).max(1.0),
                )),
            ))
            .id()
    }

    pub fn spawn_window(&mut self) -> Entity {
        self.app
            .world_mut()
            .spawn((
                Window,
                Unmapped,
                FloatingWindow,
                CommitCount::default(),
                AppInfo::default(),
                SizeHints::default(),
                TargetStates::default(),
                Stacking::default(),
                Visual::default(),
            ))
            .id()
    }

    pub fn spawn_layer(&mut self, _namespace: String) -> Entity {
        self.app.world_mut().spawn(()).id()
    }

    pub fn despawn(&mut self, entity: Entity) {
        let world = self.app.world_mut();
        if world.get::<OutputInfo>(entity).is_some() {
            let surfaces: Vec<Entity> = world
                .try_query::<(Entity, &crate::ui::UiSurface)>()
                .map(|mut query| {
                    query
                        .iter(world)
                        .filter(|(_, surface)| surface.output == entity)
                        .map(|(surface, _)| surface)
                        .collect()
                })
                .unwrap_or_default();
            for surface in surfaces {
                world.entity_mut(surface).despawn();
            }
        }
        world.entity_mut(entity).despawn();
        self.app
            .world_mut()
            .write_message(crate::policy::ClientMsg::Destroyed(entity));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_window(
        &mut self,
        entity: Entity,
        output: Option<Entity>,
        app_id: &str,
        title: &str,
        size: Option<Size>,
        hints: Option<SizeHints>,
        parent: Option<Option<Entity>>,
        commit: bool,
    ) {
        let world = self.app.world_mut();
        if let Some(output) = output
            && world
                .get::<OnOutput>(entity)
                .is_none_or(|current| current.0 != output)
        {
            world.entity_mut(entity).insert(OnOutput(output));
        }
        if let Some(mut info) = world.get_mut::<AppInfo>(entity)
            && (info.app_id != app_id || info.title != title)
        {
            info.app_id = app_id.to_owned();
            info.title = title.to_owned();
        }
        if commit && let Some(mut count) = world.get_mut::<CommitCount>(entity) {
            count.0 = count.0.saturating_add(1);
        }
        if let Some(size) = size
            && world
                .get::<ClientSize>(entity)
                .is_none_or(|current| current.0 != size)
        {
            world.entity_mut(entity).insert(ClientSize(size));
        }
        if let Some(hints) = hints
            && world
                .get::<SizeHints>(entity)
                .is_none_or(|current| *current != hints)
        {
            world.entity_mut(entity).insert(hints);
        }
        if let Some(parent) = parent {
            match parent {
                Some(parent) => {
                    world.entity_mut(entity).insert(ParentWindow(parent));
                }
                None => {
                    world.entity_mut(entity).remove::<ParentWindow>();
                }
            }
        }
    }

    pub fn sync_layer(&mut self, entity: Entity, rect: Rect) {
        if self
            .app
            .world()
            .get::<LayoutRect>(entity)
            .is_none_or(|current| current.0 != rect)
        {
            self.app
                .world_mut()
                .entity_mut(entity)
                .insert(LayoutRect(rect));
        }
    }

    pub fn sync_output(
        &mut self,
        entity: Entity,
        mode: OutputMode,
        exclusive: Rect,
        position: Point,
    ) {
        let world = self.app.world_mut();
        if world
            .get::<OutputMode>(entity)
            .is_none_or(|current| *current != mode)
        {
            world.entity_mut(entity).insert(mode);
        }
        if world
            .get::<ExclusiveZones>(entity)
            .is_none_or(|current| current.0 != exclusive)
        {
            world.entity_mut(entity).insert(ExclusiveZones(exclusive));
        }
        if world
            .get::<OutputPosition>(entity)
            .is_none_or(|current| current.0 != position)
        {
            world.entity_mut(entity).insert(OutputPosition(position));
        }
    }

    pub fn load_osk_state(&mut self) {
        let Some(path) = crate::osk::state_path() else {
            return;
        };
        let Ok(state) = crate::osk::load_state(&path) else {
            return;
        };
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.apply_state(state);
        }
    }

    pub fn save_osk_state(&self) -> Result<(), String> {
        let Some(osk) = self.resource::<crate::osk::Osk>() else {
            return Ok(());
        };
        let Some(path) = crate::osk::state_path() else {
            return Ok(());
        };
        crate::osk::save_state(&path, osk.state())
    }

    pub fn mark_configured(&mut self, entity: Entity, rect: Rect, states: TargetStates) {
        crate::export::mark_configured(self.app.world_mut(), entity, rect, states);
    }

    pub fn layout_updates(&self) -> u64 {
        self.app
            .world()
            .get_resource::<crate::ops::LayoutStats>()
            .map_or(0, |stats| stats.max_updates)
    }

    pub fn find_text_field(&self, prefix: &str) -> Option<(Entity, crate::ui::UiTextField)> {
        let world = self.app.world();
        world
            .try_query::<(Entity, &crate::ui::UiTextField)>()
            .and_then(|mut query| {
                query
                    .iter(world)
                    .find(|(_, field)| field.key.starts_with(prefix))
                    .map(|(entity, field)| (entity, field.clone()))
            })
    }

    pub fn osk_highlight_alternate(&mut self, index: usize) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.set_alternate_selected(index);
        }
    }

    pub fn set_ui_rect(&mut self, entity: Entity, rect: Rect) {
        if let Some(mut surface) = self.app.world_mut().get_mut::<crate::ui::UiSurface>(entity) {
            surface.rect = rect;
        }
    }

    pub fn initial_configure(&mut self, entity: Entity) -> Option<(Size, Size, Point)> {
        let area = {
            let world = self.app.world();
            let output = world.get::<OnOutput>(entity)?.0;
            world.get::<WorkArea>(output)?.0
        };
        let viewport = {
            let world = self.app.world();
            let output = world.get::<OnOutput>(entity)?.0;
            world
                .get::<CanvasViewport>(output)
                .copied()
                .unwrap_or_default()
        };
        let size = Size::new(
            (area.width * 0.72).clamp(320.0, (area.width - 48.0).max(320.0)),
            (area.height * 0.62).clamp(240.0, (area.height - 48.0).max(240.0)),
        );
        let title_height = {
            let world = self.app.world();
            let output = world.get::<OnOutput>(entity).map(|on| on.0);
            let touchscreen = output.is_some_and(|output| {
                world
                    .get_resource::<crate::components::InputDevices>()
                    .is_some_and(|devices| {
                        devices
                            .touchscreens
                            .values()
                            .any(|mapped| *mapped == output)
                    })
            });
            let density = world
                .get_resource::<crate::ShellConfig>()
                .map(|config| crate::ui::Density::resolve(&config.0, touchscreen, false))
                .unwrap_or(crate::ui::Density::Compact);
            crate::ui::UiMetrics::of(density).title_bar_height as f64
        };
        let bounds = Size::new(area.width.max(1.0), area.height.max(1.0));
        let at = Point::new(
            viewport.x + area.x + (area.width - size.width) * 0.5,
            viewport.y + area.y + (area.height - size.height) * 0.5,
        );
        let states = TargetStates {
            activated: true,
            ..TargetStates::default()
        };
        self.app.world_mut().entity_mut(entity).insert((
            states,
            CanvasRect(crate::geometry::Rect::from_size(size, at)),
            TargetRect(crate::geometry::Rect::from_size(size, at)),
            LayoutRect(crate::geometry::Rect::from_size(size, at)),
            LastConfigured {
                rect: crate::geometry::Rect::from_size(size, at),
                states,
            },
        ));
        Some((
            Size::new(size.width, (size.height - title_height).max(1.0)),
            bounds,
            at,
        ))
    }

    #[allow(clippy::too_many_lines)]
    pub fn touch_owner(&self, output: Entity, point: Point) -> TouchOwner {
        let world = self.app.world();
        let Some(mode) = world.get::<OutputMode>(output) else {
            return TouchOwner::Client;
        };
        let display = mode.logical_size();
        if point.x < 0.0 || point.y < 0.0 || point.x >= display.width || point.y >= display.height {
            return TouchOwner::Client;
        }
        let locked = world
            .get_resource::<crate::system::SessionLock>()
            .is_some_and(|lock| lock.state != crate::system::LockState::Unlocked);
        if locked {
            return TouchOwner::Compositor;
        }
        let power_off = world
            .get_resource::<crate::system::Power>()
            .is_some_and(|power| {
                matches!(
                    power.state,
                    crate::system::PowerState::Off | crate::system::PowerState::Suspending
                )
            });
        if power_off {
            return TouchOwner::Compositor;
        }
        let gesture_busy = world
            .get::<crate::policy::OutputGesture>(output)
            .is_some_and(crate::policy::OutputGesture::is_busy)
            || world
                .get_resource::<crate::policy::PointerGestures>()
                .is_some_and(|gestures| {
                    gestures
                        .window_drag
                        .is_some_and(|drag| drag.output == output)
                        || gestures.divider.is_some_and(|drag| drag.output == output)
                });
        if gesture_busy {
            return TouchOwner::Compositor;
        }
        let power_menu = world
            .get_resource::<crate::ui::PowerMenu>()
            .is_some_and(|menu| menu.open);
        if power_menu {
            return TouchOwner::Compositor;
        }
        let config = world
            .get_resource::<crate::ShellConfig>()
            .map(|config| config.0.gestures.clone())
            .unwrap_or_default();
        if point.y < config.top_edge as f64
            || point.y >= display.height - config.bottom_edge as f64
            || point.x >= display.width - config.right_edge as f64
        {
            return TouchOwner::Compositor;
        }
        if let Some(osk) = world
            .get_resource::<crate::osk::Osk>()
            .filter(|osk| osk.visible)
        {
            let screen = Rect::new(0.0, 0.0, display.width, display.height);
            if crate::osk::keyboard_rect(screen, osk).contains(point) {
                return TouchOwner::Compositor;
            }
        }
        if world
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .is_some_and(|mut query| {
                query
                    .iter(world)
                    .any(|(_, surface)| surface.output == output && surface.rect.contains(point))
            })
        {
            return TouchOwner::Compositor;
        }
        let touchscreen = world
            .get_resource::<crate::components::InputDevices>()
            .is_some_and(|devices| {
                devices
                    .touchscreens
                    .values()
                    .any(|mapped| *mapped == output)
            });
        let metrics = world
            .get_resource::<crate::ShellConfig>()
            .map(|config| {
                crate::ui::UiMetrics::of(crate::ui::Density::resolve(&config.0, touchscreen, false))
            })
            .unwrap_or_else(|| crate::ui::UiMetrics::of(crate::ui::Density::Compact));
        if let Some(stage) = world.get::<OutputStage>(output) {
            let mut windows: Vec<(Entity, u32)> = world
                .try_query::<(Entity, &crate::components::OnOutput, &LayoutRect)>()
                .map(|mut query| {
                    query
                        .iter(world)
                        .filter(|(entity, on, _)| {
                            on.0 == output
                                && world.get::<crate::components::Window>(*entity).is_some()
                                && world.get::<crate::components::Unmapped>(*entity).is_none()
                        })
                        .filter(|(entity, _, _)| {
                            stage.0.mode.windows().contains(entity)
                                || matches!(&stage.0.mode, crate::stage::StageMode::Canvas)
                        })
                        .filter(|(_, _, rect)| {
                            let edge = metrics.resize_edge as f64;
                            rect.0.contains(point)
                                || Rect::new(
                                    rect.0.x - edge,
                                    rect.0.y - edge,
                                    rect.0.width + edge * 2.0,
                                    rect.0.height + edge * 2.0,
                                )
                                .contains(point)
                        })
                        .map(|(entity, _, _)| {
                            (
                                entity,
                                world
                                    .get::<Stacking>(entity)
                                    .map_or(0, |stacking| stacking.0),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            windows.sort_by_key(|(entity, stacking)| (*stacking, *entity));
            for (entity, _) in windows.into_iter().rev() {
                let Some(rect) = world.get::<LayoutRect>(entity).map(|rect| rect.0) else {
                    continue;
                };
                let edge = metrics.resize_edge as f64;
                let local = Point::new(point.x - rect.x, point.y - rect.y);
                let resize = local.x <= edge
                    || local.y <= edge
                    || local.x >= rect.width - edge
                    || local.y >= rect.height - edge;
                if resize {
                    return TouchOwner::Compositor;
                }
                if rect.contains(point) {
                    return TouchOwner::Client;
                }
            }
        }
        if world
            .try_query::<(Entity, &crate::components::OnOutput, &LayoutRect)>()
            .is_some_and(|mut query| {
                query.iter(world).any(|(entity, on, rect)| {
                    on.0 == output
                        && rect.0.contains(point)
                        && world.get::<crate::components::Window>(entity).is_none()
                })
            })
        {
            return TouchOwner::Client;
        }
        if let Some(stage) = world.get::<OutputStage>(output)
            && let crate::stage::StageMode::Split { ratio, .. } = &stage.0.mode
            && let Some(area) = world.get::<WorkArea>(output)
        {
            let vertical = area.0.height > area.0.width;
            if crate::stage::divider_hit(area.0, *ratio, vertical, point) {
                return TouchOwner::Compositor;
            }
        }
        TouchOwner::Compositor
    }

    pub fn popup_constraint(&self, _entity: Entity) -> Rect {
        Rect::new(0.0, 0.0, 800.0, 600.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchOwner {
    Client,
    Compositor,
}

#[cfg(test)]
mod tests {
    use crate::ui::{InputKind, UiAction};
    const WRITE_API: &[&str] = &[
        "despawn",
        "initial_configure",
        "mark_configured",
        "osk_highlight_alternate",
        "send",
        "set_ui_rect",
        "spawn_layer",
        "spawn_output",
        "spawn_window",
        "sync_layer",
        "sync_output",
        "sync_window",
        "update",
    ];

    const LOOP_API: &[&str] = &[
        "advance_clock",
        "arm_timer",
        "arm_timer_at",
        "begin_loop_iteration",
        "clear",
        "deliver_timer",
        "drain_backend_timers",
        "fire_due_timers",
        "load_osk_state",
        "set_clock_now",
        "set_next_present",
        "take_due_timers",
        "timer_mut",
    ];

    #[test]
    fn shell_write_api_matches_the_whitelist() {
        let source = include_str!("shell.rs");
        let mut found = Vec::new();
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let Some(rest) = line.trim_start().strip_prefix("pub fn ") else {
                continue;
            };
            let Some(name) = rest.split(['(', '<']).next() else {
                continue;
            };
            let mut signature = String::new();
            let mut cursor = index;
            while cursor < lines.len() {
                signature.push_str(lines[cursor]);
                signature.push(' ');
                let stopped = lines[cursor].contains('{');
                cursor += 1;
                if stopped {
                    break;
                }
            }
            if signature.contains("&mut self") {
                found.push(name.trim().to_owned());
            }
        }
        found.sort();
        let mut whitelist: Vec<String> = WRITE_API
            .iter()
            .chain(LOOP_API.iter())
            .map(|name| (*name).to_owned())
            .collect();
        whitelist.sort();
        assert_eq!(
            found, whitelist,
            "Shell write API changed; update spec 02 §6 before changing the whitelist"
        );
    }

    use super::*;
    use crate::{ops::TimerKey, time::ClockMode};

    fn shell() -> Shell {
        Shell::new(nekoland_config::Config::default(), ClockMode::Manual)
    }

    #[test]
    fn update_sets_clock_and_releases_ops() {
        let mut shell = shell();
        let mut out = UpdateOutput::default();
        shell.update(
            &FrameInput {
                now: Duration::from_millis(5),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert_eq!(shell.clock(), Duration::from_millis(5));
        assert!(out.ops.is_empty());
    }

    #[test]
    fn idle_update_does_no_layout_work() {
        let mut shell = shell();
        let _output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        for _ in 0..4 {
            shell.begin_loop_iteration();
            shell.update(&FrameInput::default(), &mut out);
        }
        let stats = *shell.world().resource::<crate::ops::LayoutStats>();
        assert_eq!(stats.last_updates, 0);
    }

    #[test]
    fn timer_messages_are_due_once() {
        let mut shell = shell();
        shell
            .timer_mut()
            .arm(TimerKey::Clock, Duration::from_millis(10));
        let fired = shell.fire_due_timers(Duration::from_millis(10));
        assert_eq!(fired, vec![TimerKey::Clock]);
        assert_eq!(shell.timer().armed_count(), 0);
    }

    #[test]
    fn due_timers_are_delivered_before_the_next_update() {
        let mut shell = shell();
        shell
            .timer_mut()
            .arm(TimerKey::Clock, Duration::from_millis(10));
        let due = shell.take_due_timers(Duration::from_millis(10));
        assert_eq!(due, vec![TimerKey::Clock]);
        assert_eq!(shell.timer().armed_count(), 0);

        let mut out = UpdateOutput::default();
        shell.update(
            &FrameInput {
                now: Duration::from_millis(10),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<FrameClock>().now >= Duration::from_millis(10));
    }

    #[test]
    fn ui_action_closes_control_center_in_shell() {
        let mut shell = shell();
        let output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let surface = shell.app.world_mut().spawn(crate::ui::UiSurface {
            output,
            kind: crate::ui::SurfaceKind::ControlCenter,
            rect: Rect::new(0.0, 36.0, 320.0, 280.0),
            density: crate::ui::Density::Comfortable,
            opened_by: InputKind::Touch,
        });
        let entity = surface.id();
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: Some(entity),
            opened_by: InputKind::Touch,
            action: UiAction::ToggleControlCenter,
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let panel = shell
            .world()
            .get_resource::<crate::ControlCenter>()
            .copied()
            .unwrap();
        assert!(panel.open);
    }

    #[test]
    fn send_uses_the_public_message_path() {
        let mut shell = shell();
        shell.send(crate::policy::SystemMsg::TabletMode(true));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::components::InputDevices>()
                .tablet_mode
        );
    }

    #[test]
    fn power_hold_opens_menu_through_timer_service() {
        let mut shell = shell();
        shell.send(crate::policy::SystemMsg::power_button(true));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let delay = shell
            .world()
            .resource::<crate::ShellConfig>()
            .0
            .power
            .menu_hold_ms as u64;
        shell.update(
            &FrameInput {
                now: Duration::from_millis(delay),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<crate::ui::PowerMenu>().open);
    }

    #[test]
    fn power_menu_keyboard_focus_wraps_and_calendar_actions_update_month() {
        let mut shell = shell();
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::SystemMsg::power_button(true));
        shell.update(&FrameInput::default(), &mut out);
        let delay = shell
            .world()
            .resource::<crate::ShellConfig>()
            .0
            .power
            .menu_hold_ms as u64;
        shell.update(
            &FrameInput {
                now: Duration::from_millis(delay),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<crate::ui::PowerMenu>().open);
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Keyboard,
            action: UiAction::PowerMenuFocus(1),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 1);
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Keyboard,
            action: UiAction::PowerMenuFocus(-1),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 0);
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Keyboard,
            action: UiAction::PowerMenuFocus(-1),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 3);

        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::CalendarNext,
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::system::NotificationPanel>()
                .calendar_month_offset,
            1
        );
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::CalendarPrevious,
        });
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::system::NotificationPanel>()
                .calendar_month_offset,
            0
        );
    }
}
