//! Spring animation, sampled from FrameClock (06 §9).

use crate::geometry::Point;
use bevy_ecs::prelude::*;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f64,
    pub damping_ratio: f64,
    pub slowdown: f64,
}

impl SpringConfig {
    pub fn from_config(config: &nekoland_config::AnimationConfig) -> Self {
        Self {
            stiffness: config.stiffness,
            damping_ratio: config.damping_ratio,
            slowdown: config.slowdown,
        }
    }
}

impl Default for SpringConfig {
    fn default() -> Self {
        Self {
            stiffness: 800.0,
            damping_ratio: 1.0,
            slowdown: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringPrecision {
    pub position_eps: f64,
    pub velocity_eps: f64,
}

impl SpringPrecision {
    pub const PIXELS: Self = Self {
        position_eps: 0.5,
        velocity_eps: 1.0,
    };

    pub const NORMALIZED: Self = Self {
        position_eps: 0.002,
        velocity_eps: 0.02,
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    position: f64,
    velocity: f64,
    target: f64,
    config: SpringConfig,
    precision: SpringPrecision,
}

impl Spring {
    pub fn new(target: f64, config: SpringConfig, precision: SpringPrecision) -> Self {
        Self::from_position(0.0, 0.0, target, config, precision)
    }

    pub fn from_position(
        position: f64,
        velocity: f64,
        target: f64,
        config: SpringConfig,
        precision: SpringPrecision,
    ) -> Self {
        Self {
            position,
            velocity,
            target,
            config,
            precision,
        }
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    pub fn velocity(&self) -> f64 {
        self.velocity
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub fn retarget(&mut self, target: f64, config: SpringConfig) {
        self.target = target;
        self.set_config(config);
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.config = config;
    }

    pub fn set_velocity(&mut self, velocity: f64) {
        self.velocity = velocity;
    }

    /// Advance by `dt_seconds`. Returns true while still animating.
    pub fn step(&mut self, dt_seconds: f64) -> bool {
        if !self.within_precision() && dt_seconds > 0.0 {
            let dt = dt_seconds * self.config.slowdown.max(f64::EPSILON);
            for step in spring_substeps(dt, self.config) {
                self.integrate(step);
            }
        }
        if self.within_precision() {
            self.snap(self.target);
        }
        self.has_work()
    }

    fn integrate(&mut self, dt: f64) {
        let omega = self.config.stiffness.max(0.0).sqrt();
        let zeta = self.config.damping_ratio.max(0.0);
        let displacement = self.position - self.target;
        let acceleration =
            -self.config.stiffness * displacement - 2.0 * zeta * omega * self.velocity;
        self.velocity += acceleration * dt;
        self.position += self.velocity * dt;
    }

    pub fn is_at_rest(&self) -> bool {
        self.position == self.target && self.velocity == 0.0
    }

    pub fn has_work(&self) -> bool {
        !self.is_at_rest()
    }

    fn within_precision(&self) -> bool {
        (self.position - self.target).abs() <= self.precision.position_eps
            && self.velocity.abs() <= self.precision.velocity_eps
    }

    pub fn snap(&mut self, value: f64) {
        self.position = value;
        self.target = value;
        self.velocity = 0.0;
    }
}

fn spring_substeps(dt: f64, config: SpringConfig) -> impl Iterator<Item = f64> {
    let steps = (dt * config.stiffness.max(0.0).sqrt() / 0.5)
        .ceil()
        .max(1.0);
    let steps = steps.min(256.0);
    let step = dt / steps;
    std::iter::repeat_n(step, steps as usize)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualSpring {
    pub offset: PointSpring,
    pub scale: Spring,
    pub alpha: Spring,
    corner_radius: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointSpring {
    pub x: Spring,
    pub y: Spring,
}

impl PointSpring {
    pub fn from_position(current: Point, target: Point, config: SpringConfig) -> Self {
        Self {
            x: Spring::from_position(current.x, 0.0, target.x, config, SpringPrecision::PIXELS),
            y: Spring::from_position(current.y, 0.0, target.y, config, SpringPrecision::PIXELS),
        }
    }

    pub fn retarget(&mut self, target: Point, config: SpringConfig) {
        self.x.retarget(target.x, config);
        self.y.retarget(target.y, config);
    }

    pub fn target(&self) -> Point {
        Point::new(self.x.target(), self.y.target())
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.x.set_config(config);
        self.y.set_config(config);
    }

    pub fn advance(&mut self, dt_seconds: f64) -> bool {
        let mut running = self.x.step(dt_seconds);
        running |= self.y.step(dt_seconds);
        running
    }

    pub fn render(&self) -> Point {
        Point::new(self.x.position(), self.y.position())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionDriver {
    Spring { spring: Spring, tracking: bool },
    Linear(LinearFade),
}

impl MotionDriver {
    pub fn spring(position: f64, config: SpringConfig) -> Self {
        let position = position.clamp(0.0, 1.0);
        Self::Spring {
            spring: Spring::from_position(
                position,
                0.0,
                position,
                config,
                SpringPrecision::NORMALIZED,
            ),
            tracking: false,
        }
    }

    pub fn position(&self) -> f64 {
        match self {
            Self::Spring { spring, .. } => spring.position().clamp(0.0, 1.0),
            Self::Linear(fade) => f64::from(fade.position()),
        }
    }

    pub fn is_tracking(&self) -> bool {
        matches!(self, Self::Spring { tracking: true, .. })
    }

    pub fn is_animating(&self) -> bool {
        match self {
            Self::Spring { spring, tracking } => !tracking && spring.has_work(),
            Self::Linear(fade) => fade.has_work(),
        }
    }

    pub fn track(&mut self, value: f64) {
        if let Self::Spring { spring, tracking } = self {
            spring.snap(value.clamp(0.0, 1.0));
            *tracking = true;
        }
    }

    pub fn release_discrete(&mut self, target: f64, config: SpringConfig) {
        self.release_gesture(target, 0.0, config);
    }

    pub fn release_gesture(&mut self, target: f64, velocity: f64, config: SpringConfig) {
        match self {
            Self::Spring { spring, tracking } => {
                *tracking = false;
                spring.retarget(target.clamp(0.0, 1.0), config);
                spring.set_velocity(velocity.clamp(-8.0, 8.0));
            }
            Self::Linear(fade) => fade.snap(target as f32),
        }
    }

    pub fn cancel_gesture(&mut self, rest_target: f64, config: SpringConfig) {
        self.release_discrete(rest_target, config);
    }

    pub fn step(&mut self, dt_seconds: f64) -> bool {
        match self {
            Self::Spring { spring, tracking } => !*tracking && spring.step(dt_seconds),
            Self::Linear(fade) => fade.step(dt_seconds),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressSpring {
    driver: MotionDriver,
    last: Option<Duration>,
    tracking_output: Option<Entity>,
}

impl Default for ProgressSpring {
    fn default() -> Self {
        Self {
            driver: MotionDriver::spring(0.0, SpringConfig::default()),
            last: None,
            tracking_output: None,
        }
    }
}

impl ProgressSpring {
    pub fn position(&self) -> f64 {
        self.driver.position()
    }

    pub fn target(&self) -> f64 {
        match self.driver {
            MotionDriver::Spring { spring, .. } => spring.target(),
            MotionDriver::Linear(_) => unreachable!(),
        }
    }

    pub fn is_tracking(&self) -> bool {
        self.driver.is_tracking()
    }

    pub fn track(&mut self, value: f64) {
        self.last = None;
        self.tracking_output = None;
        self.driver.track(value);
    }

    pub fn snap(&mut self, value: f64) {
        self.track(value);
        self.release(value, SpringConfig::default());
    }

    pub fn release(&mut self, target: f64, config: SpringConfig) {
        self.release_with_velocity(target, config, 0.0);
    }

    pub fn release_with_velocity(&mut self, target: f64, config: SpringConfig, velocity: f64) {
        self.tracking_output = None;
        self.driver.release_gesture(target, velocity, config);
    }

    pub(crate) fn apply_command(
        &mut self,
        command: crate::policy::UiMotionCmd,
        logical_open: bool,
        config: SpringConfig,
    ) {
        use crate::policy::UiMotionCmd;
        match command {
            UiMotionCmd::Track {
                output, progress, ..
            } => {
                self.track(progress);
                self.tracking_output = Some(output);
            }
            UiMotionCmd::Commit {
                output,
                open,
                velocity,
                ..
            } if self.tracking_output.is_none_or(|tracked| tracked == output) => {
                self.release_with_velocity(if open { 1.0 } else { 0.0 }, config, velocity);
            }
            UiMotionCmd::Cancel { output, .. } if self.tracking_output == Some(output) => {
                self.tracking_output = None;
                self.driver
                    .cancel_gesture(if logical_open { 1.0 } else { 0.0 }, config);
            }
            _ => {}
        }
    }

    pub fn has_work(&self) -> bool {
        self.driver.is_animating()
    }

    pub fn ensure_target(&mut self, target: f64, config: SpringConfig) -> bool {
        let target = target.clamp(0.0, 1.0);
        if self.is_tracking() || self.target() == target {
            return false;
        }
        self.release(target, config);
        true
    }

    /// Advance by wall time. Returns true while still moving.
    pub fn advance(&mut self, now: Duration, frame_start: Duration) -> bool {
        let last = self.last.unwrap_or(frame_start);
        let dt = now.saturating_sub(last).as_secs_f64().min(0.1);
        let active = self.driver.step(dt);
        self.last = active.then_some(now.max(last));
        active
    }
}

/// Linear opacity fade with an explicit duration. Menu close is specified as
/// a 100 ms linear fade (07 §2.5), unlike the spring-driven blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearFade {
    position: f32,
    from: f32,
    target: f32,
    elapsed: f64,
    duration: f64,
    active: bool,
}

impl Default for LinearFade {
    fn default() -> Self {
        Self {
            position: 1.0,
            from: 1.0,
            target: 1.0,
            elapsed: 0.0,
            duration: 0.0,
            active: false,
        }
    }
}

impl LinearFade {
    pub fn position(&self) -> f32 {
        self.position.clamp(0.0, 1.0)
    }

    pub fn has_work(&self) -> bool {
        self.active
    }

    pub fn snap(&mut self, value: f32) {
        self.position = value.clamp(0.0, 1.0);
        self.from = self.position;
        self.target = self.position;
        self.elapsed = 0.0;
        self.duration = 0.0;
        self.active = false;
    }

    pub fn begin(&mut self, target: f32, duration: f64) {
        self.from = self.position();
        self.target = target.clamp(0.0, 1.0);
        self.duration = duration;
        self.elapsed = 0.0;
        self.active = duration > 0.0 && self.from != self.target;
        if !self.active {
            self.snap(self.target);
        }
    }

    pub fn step(&mut self, dt_seconds: f64) -> bool {
        if !self.active {
            return false;
        }
        self.elapsed += dt_seconds.max(0.0);
        if self.elapsed >= self.duration {
            self.snap(self.target);
        } else {
            let progress = (self.elapsed / self.duration) as f32;
            self.position = self.from + (self.target - self.from) * progress;
        }
        self.active
    }
}

impl VisualSpring {
    pub fn from_visual(
        current: crate::components::Visual,
        target: crate::components::Visual,
        config: SpringConfig,
    ) -> Self {
        Self {
            offset: PointSpring::from_position(current.offset, target.offset, config),
            scale: Spring::from_position(
                current.scale,
                0.0,
                target.scale,
                config,
                SpringPrecision::NORMALIZED,
            ),
            alpha: Spring::from_position(
                current.alpha,
                0.0,
                target.alpha,
                config,
                SpringPrecision::NORMALIZED,
            ),
            corner_radius: target.corner_radius,
        }
    }

    pub fn retarget(&mut self, target: crate::components::Visual, config: SpringConfig) {
        self.offset.retarget(target.offset, config);
        self.scale.retarget(target.scale, config);
        self.alpha.retarget(target.alpha, config);
        self.corner_radius = target.corner_radius;
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.offset.set_config(config);
        self.scale.set_config(config);
        self.alpha.set_config(config);
    }

    pub fn target_visual(&self) -> crate::components::Visual {
        crate::components::Visual {
            offset: self.offset.target(),
            scale: self.scale.target(),
            alpha: self.alpha.target(),
            corner_radius: self.corner_radius,
        }
    }

    pub fn advance(&mut self, dt_seconds: f64) -> bool {
        let mut running = self.offset.advance(dt_seconds);
        running |= self.scale.step(dt_seconds);
        running |= self.alpha.step(dt_seconds);
        running
    }

    pub fn render(&self) -> crate::components::Visual {
        crate::components::Visual {
            offset: self.offset.render(),
            scale: self.scale.position(),
            alpha: self.alpha.position(),
            corner_radius: self.corner_radius,
        }
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct VisualAnimation {
    pub spring: VisualSpring,
    pub last: Duration,
}

pub fn advance_visual_animations(
    clock: Res<crate::time::FrameClock>,
    mut commands: Commands,
    mut animations: Query<
        (
            Entity,
            &crate::components::OnOutput,
            &mut crate::components::Visual,
            &mut VisualAnimation,
        ),
        Without<crate::components::Unmapped>,
    >,
    mut redraw: ResMut<crate::ops::RedrawRequest>,
) {
    for (entity, output, mut visual, mut animation) in &mut animations {
        let now = clock
            .next_present(output.0)
            .max(clock.now)
            .max(animation.last);
        let dt = now.saturating_sub(animation.last).as_secs_f64();
        let running = animation.spring.advance(dt);
        if running {
            visual.set_if_neq(animation.spring.render());
            animation.last = now;
        } else {
            visual.set_if_neq(animation.spring.target_visual());
            commands.entity(entity).remove::<VisualAnimation>();
        }
        redraw.queue(output.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critically_damped_spring_converges() {
        let mut spring = Spring::new(1.0, SpringConfig::default(), SpringPrecision::NORMALIZED);
        for _ in 0..200 {
            spring.step(1.0 / 60.0);
        }
        assert!(spring.is_at_rest());
        assert_eq!(spring.position(), 1.0);
        assert_eq!(spring.velocity(), 0.0);
    }

    #[test]
    fn slowdown_stretches_animation() {
        let mut fast = Spring::new(1.0, SpringConfig::default(), SpringPrecision::NORMALIZED);
        let mut slow = Spring::new(
            1.0,
            SpringConfig {
                slowdown: 0.5,
                ..SpringConfig::default()
            },
            SpringPrecision::NORMALIZED,
        );
        fast.step(0.05);
        slow.step(0.05);
        assert!(fast.position() > slow.position());
    }

    #[test]
    fn progress_spring_keeps_release_velocity() {
        let config = SpringConfig::default();
        let mut spring = MotionDriver::spring(0.0, config);
        spring.track(0.4);
        spring.release_gesture(1.0, 2.5, config);
        spring.step(0.016);
        assert!(
            spring.position() > 0.4,
            "release velocity should move toward the open target"
        );

        let mut slow = MotionDriver::spring(0.0, config);
        slow.track(0.4);
        slow.release_gesture(1.0, 0.0, config);
        slow.step(0.016);
        assert!(
            spring.position() > slow.position(),
            "a faster release should advance further than a zero-velocity release"
        );
    }

    #[test]
    fn a_large_progress_step_does_not_overshoot_and_bounce_back() {
        let config = SpringConfig::default();
        let mut spring = Spring::new(1.0, config, SpringPrecision::NORMALIZED);
        spring.step(0.1);
        assert!(spring.velocity() >= 0.0, "large step reversed velocity");
        assert!(
            spring.position() <= 1.0,
            "progress escaped its range: {}",
            spring.position()
        );
    }

    #[test]
    fn near_zero_release_snaps_without_an_extra_frame() {
        let config = SpringConfig::default();
        for position in [0.0001, 0.0005, 0.001, 0.0019] {
            let mut driver = MotionDriver::spring(position, config);
            driver.release_discrete(0.0, config);
            assert!(driver.is_animating());
            assert!(!driver.step(0.0));
            assert!(!driver.is_animating());
            assert_eq!(driver.position(), 0.0);
        }
    }

    #[test]
    fn spring_work_and_exact_rest_are_complements() {
        for position in [0.0, 0.0019, 0.4, 1.0] {
            for velocity in [-2.0, 0.0, 0.01, 8.0] {
                for target in [0.0, 1.0] {
                    let mut spring = Spring::from_position(
                        position,
                        velocity,
                        target,
                        SpringConfig::default(),
                        SpringPrecision::NORMALIZED,
                    );
                    for _ in 0..120 {
                        assert_ne!(spring.has_work(), spring.is_at_rest());
                        assert_eq!(spring.step(0.016), spring.has_work());
                    }
                    assert!(spring.is_at_rest());
                    assert_eq!(spring.position(), target);
                    assert_eq!(spring.velocity(), 0.0);
                }
            }
        }
    }

    #[test]
    fn discrete_close_does_not_inherit_opening_velocity() {
        let config = SpringConfig::default();
        let mut driver = MotionDriver::spring(0.0, config);
        driver.release_discrete(1.0, config);
        driver.step(0.016);
        let position = driver.position();
        driver.release_discrete(0.0, config);
        assert_eq!(driver.position(), position);
        driver.step(0.016);
        assert!(driver.position() < position);
    }

    #[test]
    fn linear_fade_advances_on_its_first_sample() {
        let mut fade = LinearFade::default();
        fade.begin(0.0, 0.1);
        assert!(fade.has_work());
        assert!(fade.step(0.016));
        assert!((fade.position() - 0.84).abs() <= f32::EPSILON);
        assert!(!fade.step(0.1));
        assert!(!fade.has_work());
        assert_eq!(fade.position(), 0.0);

        fade.begin(1.0, 0.0);
        assert_eq!(fade.position(), 1.0);
        assert!(!fade.has_work());
    }

    #[test]
    fn cancelled_gesture_returns_to_logical_target() {
        let config = SpringConfig::default();
        let mut driver = MotionDriver::spring(0.0, config);
        driver.track(0.4);
        assert!(driver.is_tracking());
        assert!(!driver.step(0.016));
        assert_eq!(driver.position(), 0.4);
        driver.cancel_gesture(0.0, config);
        assert!(!driver.is_tracking());
        assert!(driver.is_animating());
        for _ in 0..120 {
            driver.step(0.016);
        }
        assert!(!driver.is_animating());
        assert_eq!(driver.position(), 0.0);
    }

    #[test]
    fn alpha_only_animation_advances_and_lands_on_its_target() {
        use crate::components::{OnOutput, Visual};
        use crate::time::FrameClock;
        use bevy_ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<crate::ops::RedrawRequest>();
        world.init_resource::<FrameClock>();
        let output = world.spawn_empty().id();
        let initial = Visual {
            alpha: 0.55,
            ..Visual::default()
        };
        let target = Visual {
            alpha: 0.8,
            ..initial
        };
        let window = world
            .spawn((
                OnOutput(output),
                initial,
                VisualAnimation {
                    spring: VisualSpring::from_visual(initial, target, SpringConfig::default()),
                    last: Duration::ZERO,
                },
            ))
            .id();

        let mut previous = initial.alpha;
        for frame in 1..=60 {
            world.resource_mut::<FrameClock>().now = Duration::from_millis(frame * 16);
            world.run_system_once(advance_visual_animations).unwrap();
            let visual = world.get::<Visual>(window).unwrap();
            if frame <= 3 {
                assert!(visual.alpha > previous && visual.alpha < target.alpha);
                assert!(world.get::<VisualAnimation>(window).is_some());
            }
            previous = visual.alpha;
        }
        assert_eq!(world.get::<Visual>(window), Some(&target));
        assert!(world.get::<VisualAnimation>(window).is_none());
    }

    #[test]
    fn foreground_retarget_preserves_position_velocity_and_sample_time() {
        use crate::{
            ShellConfig,
            components::{OutputStage, Visual},
            policy::AnimateForeground,
        };
        use bevy_ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<ShellConfig>();
        world.init_resource::<crate::time::FrameClock>();
        world.init_resource::<Messages<AnimateForeground>>();
        let mut spring = VisualSpring::from_visual(
            Visual {
                alpha: 0.55,
                ..Visual::default()
            },
            Visual {
                alpha: 0.8,
                ..Visual::default()
            },
            SpringConfig::default(),
        );
        assert!(spring.advance(0.016));
        let alpha = spring.alpha.position();
        let velocity = spring.alpha.velocity();
        assert!(velocity > 0.0);
        let sample = Duration::from_millis(16);
        let window = world
            .spawn((
                spring.render(),
                VisualAnimation {
                    spring,
                    last: sample,
                },
            ))
            .id();
        let mut stage = crate::Stage::new();
        stage.activate_single(window);
        let output = world.spawn(OutputStage(stage)).id();
        world.write_message(AnimateForeground(output));
        world
            .run_system_once(crate::policy::begin_foreground_animations)
            .unwrap();

        let animation = world.get::<VisualAnimation>(window).unwrap();
        assert_eq!(animation.spring.target_visual(), Visual::default());
        assert_eq!(animation.spring.alpha.position(), alpha);
        assert_eq!(animation.spring.alpha.velocity(), velocity);
        assert_eq!(animation.last, sample);
    }

    #[test]
    fn absolute_monotonic_times_advance_one_frame_at_a_time() {
        use crate::components::{OnOutput, Visual};
        use bevy_ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<crate::ops::RedrawRequest>();
        let output = world.spawn_empty().id();
        let start = Duration::from_secs(86_400);
        let target = Visual::default();
        let initial = Visual {
            offset: Point::new(0.0, 24.0),
            scale: 1.0,
            alpha: 0.55,
            corner_radius: 0.0,
        };
        let entity = world
            .spawn((
                OnOutput(output),
                initial,
                VisualAnimation {
                    spring: VisualSpring::from_visual(initial, target, SpringConfig::default()),
                    last: start,
                },
            ))
            .id();
        world.insert_resource(crate::time::FrameClock {
            now: start + Duration::from_millis(16),
            mode: crate::time::ClockMode::Real,
            next_present: [(output, start + Duration::from_millis(16))].into(),
        });

        world.run_system_once(advance_visual_animations).unwrap();

        let visual = *world.get::<Visual>(entity).unwrap();
        assert!(visual.offset.y < 24.0);
        assert!(visual.offset.y > 0.0);
        assert!(world.get::<VisualAnimation>(entity).is_some());
    }

    #[test]
    fn unmapped_windows_do_not_advance_animations() {
        use crate::components::{OnOutput, Unmapped, Visual};
        use bevy_ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<crate::ops::RedrawRequest>();
        let output = world.spawn_empty().id();
        let start = Duration::from_secs(86_400);
        let initial = Visual {
            offset: Point::new(0.0, 24.0),
            scale: 1.0,
            alpha: 0.55,
            corner_radius: 0.0,
        };
        let entity = world
            .spawn((
                OnOutput(output),
                Unmapped,
                initial,
                VisualAnimation {
                    spring: VisualSpring::from_visual(
                        initial,
                        Visual::default(),
                        SpringConfig::default(),
                    ),
                    last: start,
                },
            ))
            .id();
        world.insert_resource(crate::time::FrameClock {
            now: start + Duration::from_millis(16),
            mode: crate::time::ClockMode::Real,
            next_present: [(output, start + Duration::from_millis(16))].into(),
        });
        world.run_system_once(advance_visual_animations).unwrap();
        assert_eq!(*world.get::<Visual>(entity).unwrap(), initial);
        assert!(world.get::<VisualAnimation>(entity).is_some());
        assert!(
            world.resource::<crate::ops::RedrawRequest>().0.is_empty(),
            "unmapped windows must not queue animations or redraws"
        );
    }
}
