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
        let omega = self.config.stiffness.max(0.0).sqrt();
        let zeta = self.config.damping_ratio.max(0.0);
        let displacement = self.position - self.target;
        let acceleration =
            -self.config.stiffness * displacement - 2.0 * zeta * omega * self.velocity;
        self.velocity += acceleration * dt;
        self.position += self.velocity * dt;
        !self.is_at_rest()
    }

    pub fn is_at_rest(&self) -> bool {
        (self.position - self.target).abs() < 0.5 && self.velocity.abs() < 1.0
    }

    pub fn snap(&mut self) {
        self.position = self.target;
        self.velocity = 0.0;
    }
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
