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
pub struct Spring {
    position: f64,
    velocity: f64,
    target: f64,
    config: SpringConfig,
}

impl Default for Spring {
    fn default() -> Self {
        Self::new(0.0, SpringConfig::default())
    }
}

impl Spring {
    pub fn new(target: f64, config: SpringConfig) -> Self {
        Self {
            position: 0.0,
            velocity: 0.0,
            target,
            config,
        }
    }

    pub fn from_position(position: f64, velocity: f64, target: f64, config: SpringConfig) -> Self {
        Self {
            position,
            velocity,
            target,
            config,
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

    pub fn retarget(&mut self, target: f64) {
        self.target = target;
    }

    pub fn set_velocity(&mut self, velocity: f64) {
        self.velocity = velocity;
    }

    /// Advance by `dt_seconds`. Returns true while still animating.
    pub fn advance(&mut self, dt_seconds: f64) -> bool {
        if dt_seconds <= 0.0 {
            return !self.is_at_rest();
        }
        let dt = dt_seconds * self.config.slowdown.max(f64::EPSILON);
        for step in spring_substeps(dt, self.config) {
            self.integrate(step);
        }
        !self.is_at_rest()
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
        (self.position - self.target).abs() < 0.5 && self.velocity.abs() < 1.0
    }

    pub fn snap(&mut self) {
        self.position = self.target;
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointSpring {
    pub x: Spring,
    pub y: Spring,
}

impl PointSpring {
    pub fn new(target: Point, config: SpringConfig) -> Self {
        Self {
            x: Spring::new(target.x, config),
            y: Spring::new(target.y, config),
        }
    }

    pub fn from_position(current: Point, target: Point, config: SpringConfig) -> Self {
        Self {
            x: Spring::from_position(current.x, 0.0, target.x, config),
            y: Spring::from_position(current.y, 0.0, target.y, config),
        }
    }

    pub fn retarget(&mut self, target: Point) {
        self.x.retarget(target.x);
        self.y.retarget(target.y);
    }

    pub fn advance(&mut self, dt_seconds: f64) -> bool {
        let mut running = self.x.advance(dt_seconds);
        running |= self.y.advance(dt_seconds);
        running
    }

    pub fn render(&self) -> Point {
        Point::new(self.x.position(), self.y.position())
    }
}

/// Normalized 0..1 spring used by compositor-drawn UI blocks. Unlike
/// `Spring`, its rest thresholds are meaningful for progress values. While
/// `tracking` is set a gesture owns the position (it is written exactly and
/// the velocity is effectively measured from gesture samples); `release`
/// hands it back to the spring so a discrete open/close settles smoothly.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProgressSpring {
    position: f64,
    velocity: f64,
    target: f64,
    config: SpringConfig,
    tracking: bool,
    started: bool,
    last: Duration,
}

impl ProgressSpring {
    pub fn position(&self) -> f64 {
        self.position.clamp(0.0, 1.0)
    }

    pub fn velocity(&self) -> f64 {
        self.velocity
    }

    pub fn target(&self) -> f64 {
        self.target.clamp(0.0, 1.0)
    }

    pub fn started_at(&self) -> Option<Duration> {
        self.started.then_some(self.last)
    }

    pub fn is_tracking(&self) -> bool {
        self.tracking
    }

    pub fn is_at_rest(&self) -> bool {
        !self.tracking && (self.position - self.target).abs() < 0.002 && self.velocity.abs() < 0.02
    }

    /// Gesture path: take the exact visual progress and keep the spring out
    /// of the way until `release`.
    pub fn track(&mut self, value: f64) {
        self.position = value.clamp(0.0, 1.0);
        self.target = self.position;
        self.velocity = 0.0;
        self.tracking = true;
        self.started = false;
        self.last = Duration::ZERO;
    }

    /// Gesture path with the release velocity already in progress units per
    /// second. `track` is used while the gesture moves; the recognizer fills
    /// in `velocity` on the final sample before `release`.
    pub fn track_with_velocity(&mut self, value: f64, velocity: f64) {
        self.track(value);
        self.velocity = velocity.clamp(-8.0, 8.0);
    }

    /// Snap without animation and leave the spring idle.
    pub fn snap(&mut self, value: f64) {
        self.tracking = false;
        self.track(value);
        self.tracking = false;
        self.started = false;
        self.last = Duration::ZERO;
    }

    /// Hand control back to the spring and move toward `target`.
    pub fn release(&mut self, target: f64, config: SpringConfig) {
        self.release_with_velocity(target, config, self.velocity);
    }

    pub fn release_with_velocity(&mut self, target: f64, config: SpringConfig, velocity: f64) {
        self.tracking = false;
        self.config = config;
        self.target = target.clamp(0.0, 1.0);
        self.velocity = velocity.clamp(-8.0, 8.0);
        self.started = false;
        self.last = Duration::ZERO;
        if (self.position - self.target).abs() <= f64::EPSILON {
            self.velocity = 0.0;
        }
    }

    pub fn has_work(&self) -> bool {
        !self.tracking && (!self.is_at_rest() || (self.position - self.target).abs() > f64::EPSILON)
    }

    pub fn ensure_target(&mut self, target: f64, config: SpringConfig) -> bool {
        let target = target.clamp(0.0, 1.0);
        if self.tracking {
            return false;
        }
        if self.position == self.target && (self.position - target).abs() <= f64::EPSILON {
            self.position = target;
            self.velocity = 0.0;
            return false;
        }
        if (self.target - target).abs() <= f64::EPSILON {
            return false;
        }
        self.release(target, config);
        true
    }

    /// Advance by wall time. Returns true while still moving.
    pub fn advance(&mut self, now: Duration) -> bool {
        if self.tracking || self.is_at_rest() {
            return false;
        }
        let dt = if self.last.is_zero() {
            0.0
        } else {
            now.saturating_sub(self.last).as_secs_f64().min(0.1)
        };
        self.started = true;
        self.last = now;
        if dt <= f64::EPSILON {
            return true;
        }
        let dt = dt * self.config.slowdown.max(f64::EPSILON);
        for step in spring_substeps(dt, self.config) {
            let displacement = self.position - self.target;
            let omega = self.config.stiffness.max(0.0).sqrt();
            let damping = 2.0 * self.config.damping_ratio.max(0.0) * omega;
            let acceleration = -self.config.stiffness * displacement - damping * self.velocity;
            self.velocity += acceleration * step;
            self.position += self.velocity * step;
        }
        if (self.position - self.target).abs() < 0.002 && self.velocity.abs() < 0.02 {
            self.position = self.target;
            self.velocity = 0.0;
            self.started = false;
            false
        } else {
            true
        }
    }
}

/// Linear opacity fade with an explicit duration. Menu close is specified as
/// a 100 ms linear fade (07 §2.5), unlike the spring-driven blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearFade {
    position: f32,
    from: f32,
    target: f32,
    started_at: Option<Duration>,
    duration: Duration,
}

impl Default for LinearFade {
    fn default() -> Self {
        Self {
            position: 1.0,
            from: 1.0,
            target: 1.0,
            started_at: None,
            duration: Duration::ZERO,
        }
    }
}

impl LinearFade {
    pub fn position(&self) -> f32 {
        self.position.clamp(0.0, 1.0)
    }

    pub fn has_work(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn snap(&mut self, value: f32) {
        self.position = value.clamp(0.0, 1.0);
        self.from = self.position;
        self.target = self.position;
        self.started_at = None;
        self.duration = Duration::ZERO;
    }

    /// Start a fade from the current position. The first `advance` call
    /// samples the clock; subsequent calls move linearly toward `target`.
    pub fn begin(&mut self, target: f32, duration: Duration) {
        self.from = self.position();
        self.target = target.clamp(0.0, 1.0);
        self.duration = duration;
        self.started_at = None;
        if duration.is_zero() {
            self.position = self.target;
        }
    }

    pub fn advance(&mut self, now: Duration) -> bool {
        if self.duration.is_zero() {
            return false;
        }
        let Some(started_at) = self.started_at else {
            self.started_at = Some(now);
            return true;
        };
        let elapsed = now.saturating_sub(started_at).as_secs_f32();
        let duration = self.duration.as_secs_f32();
        let progress = (elapsed / duration).clamp(0.0, 1.0);
        self.position = self.from + (self.target - self.from) * progress;
        if progress >= 1.0 {
            self.position = self.target;
            self.started_at = None;
            false
        } else {
            true
        }
    }
}

impl VisualSpring {
    pub fn new(target: crate::components::Visual, config: SpringConfig) -> Self {
        Self {
            offset: PointSpring {
                x: Spring::new(target.offset.x, config),
                y: Spring::new(target.offset.y, config),
            },
            scale: Spring::new(target.scale, config),
            alpha: Spring::new(target.alpha, config),
        }
    }

    pub fn from_visual(
        current: crate::components::Visual,
        target: crate::components::Visual,
        config: SpringConfig,
    ) -> Self {
        Self {
            offset: PointSpring {
                x: Spring::from_position(current.offset.x, 0.0, target.offset.x, config),
                y: Spring::from_position(current.offset.y, 0.0, target.offset.y, config),
            },
            scale: Spring::from_position(current.scale, 0.0, target.scale, config),
            alpha: Spring::from_position(current.alpha, 0.0, target.alpha, config),
        }
    }

    pub fn retarget(&mut self, target: crate::components::Visual) {
        self.offset.x.retarget(target.offset.x);
        self.offset.y.retarget(target.offset.y);
        self.scale.retarget(target.scale);
        self.alpha.retarget(target.alpha);
    }

    pub fn advance(&mut self, dt_seconds: f64) -> bool {
        let mut running = self.offset.x.advance(dt_seconds);
        running |= self.offset.y.advance(dt_seconds);
        running |= self.scale.advance(dt_seconds);
        running |= self.alpha.advance(dt_seconds);
        running
    }

    pub fn render(&self) -> crate::components::Visual {
        crate::components::Visual {
            offset: Point::new(self.offset.x.position(), self.offset.y.position()),
            scale: self.scale.position(),
            alpha: self.alpha.position(),
            corner_radius: 0.0,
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
        *visual = animation.spring.render();
        if running {
            animation.last = now;
        } else {
            commands.entity(entity).remove::<VisualAnimation>();
            visual.scale = 1.0;
            visual.alpha = 1.0;
            visual.offset = Point::ZERO;
        }
        redraw.queue(output.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critically_damped_spring_converges() {
        let mut spring = Spring::new(1.0, SpringConfig::default());
        for _ in 0..200 {
            spring.advance(1.0 / 60.0);
        }
        assert!(spring.is_at_rest());
        assert!((spring.position() - 1.0).abs() < 1.0);
    }

    #[test]
    fn slowdown_stretches_animation() {
        let mut fast = Spring::new(1.0, SpringConfig::default());
        let mut slow = Spring::new(
            1.0,
            SpringConfig {
                slowdown: 0.5,
                ..SpringConfig::default()
            },
        );
        fast.advance(0.05);
        slow.advance(0.05);
        assert!(fast.position() > slow.position());
    }

    #[test]
    fn progress_spring_keeps_release_velocity() {
        let config = SpringConfig::default();
        let mut spring = ProgressSpring::default();
        spring.track_with_velocity(0.4, 2.5);
        spring.release_with_velocity(1.0, config, 2.5);
        spring.advance(Duration::from_millis(16));
        spring.advance(Duration::from_millis(32));
        assert!(
            spring.position() > 0.4,
            "release velocity should move toward the open target"
        );

        let mut slow = ProgressSpring::default();
        slow.track_with_velocity(0.4, 0.0);
        slow.release_with_velocity(1.0, config, 0.0);
        slow.advance(Duration::from_millis(16));
        slow.advance(Duration::from_millis(32));
        assert!(
            spring.position() > slow.position(),
            "a faster release should advance further than a zero-velocity release"
        );
    }

    #[test]
    fn a_large_progress_step_does_not_overshoot_and_bounce_back() {
        let config = SpringConfig::default();
        let mut spring = ProgressSpring::default();
        spring.snap(0.0);
        spring.release(1.0, config);
        spring.advance(Duration::from_millis(16));
        spring.advance(Duration::from_millis(116));
        assert!(spring.velocity() >= 0.0, "large step reversed velocity");
        assert!(
            spring.position() <= 1.0,
            "progress escaped its range: {}",
            spring.position()
        );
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
