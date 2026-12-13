use std::time::Duration;

use bevy_ecs::prelude::Entity;
use smithay::{
    backend::renderer::element::Id as ElementId, backend::renderer::gles::GlesTexProgram,
    utils::Transform,
};

use nekoland_shell::animation::{MotionDriver, SpringConfig};

use super::rotation_element::RotationElement;
use super::transaction_state::RotationSnapshot;

#[derive(Default)]
pub(crate) struct RotationAnimation {
    pub snapshots: Vec<RotationSnapshot>,
    pub program: Option<GlesTexProgram>,
    pub pending_captures: Vec<PendingCapture>,
    pub capturing: Vec<Entity>,
}

#[derive(Clone, Copy)]
pub(crate) struct PendingCapture {
    pub output: Entity,
    pub old: Transform,
    pub new: Transform,
}

impl RotationAnimation {
    pub(crate) fn request_capture(
        &mut self,
        output: Entity,
        old: Transform,
        new: Transform,
    ) -> bool {
        if self.capture_pending(output) || self.is_capturing(output) {
            return false;
        }
        self.pending_captures
            .push(PendingCapture { output, old, new });
        true
    }

    pub(crate) fn capture_pending(&self, output: Entity) -> bool {
        self.pending_captures
            .iter()
            .any(|pending| pending.output == output)
    }

    pub(crate) fn has_snapshot(&self, output: Entity) -> bool {
        self.snapshots
            .iter()
            .any(|snapshot| snapshot.output == output)
    }

    pub(crate) fn take_pending_capture(&mut self, output: Entity) -> Option<PendingCapture> {
        let position = self
            .pending_captures
            .iter()
            .position(|pending| pending.output == output)?;
        Some(self.pending_captures.remove(position))
    }

    pub(crate) fn complete_capture(
        &mut self,
        output: Entity,
        texture: smithay::backend::renderer::gles::GlesTexture,
        now: Duration,
    ) -> bool {
        let Some(pending) = self.take_pending_capture(output) else {
            return false;
        };
        self.capture(output, texture, pending.old, pending.new, now);
        true
    }

    pub(crate) fn cancel_capture(&mut self, output: Entity) {
        self.pending_captures
            .retain(|pending| pending.output != output);
        self.capturing.retain(|capturing| *capturing != output);
    }

    /// 06 §10: forget everything tied to a removed output.
    pub(crate) fn forget(&mut self, output: Entity) {
        self.cancel_capture(output);
        self.snapshots.retain(|snapshot| snapshot.output != output);
    }

    pub(crate) fn mark_capturing(&mut self, output: Entity) {
        if !self.is_capturing(output) {
            self.capturing.push(output);
        }
    }

    pub(crate) fn unmark_capturing(&mut self, output: Entity) {
        self.capturing.retain(|capturing| *capturing != output);
    }

    pub(crate) fn is_capturing(&self, output: Entity) -> bool {
        self.capturing.contains(&output)
    }

    pub(crate) fn set_config(&mut self, config: SpringConfig) {
        for snapshot in &mut self.snapshots {
            if let Some(driver) = snapshot.driver.as_mut() {
                driver.set_config(config);
            }
        }
    }

    pub(crate) fn advance(&mut self, output: Entity, now: Duration) -> bool {
        let Some(snapshot) = self
            .snapshots
            .iter_mut()
            .find(|snapshot| snapshot.output == output)
        else {
            return false;
        };
        if snapshot.driver.is_none() {
            return false;
        }
        if snapshot.is_animating() {
            let dt = now.saturating_sub(snapshot.sampled);
            if dt > Duration::ZERO {
                snapshot.sampled = now;
                if let Some(driver) = snapshot.driver.as_mut() {
                    driver.step(dt.as_secs_f64());
                }
                snapshot.commit.increment();
            }
        }
        let animating = snapshot.is_animating();
        if !animating {
            self.snapshots.retain(|snapshot| snapshot.output != output);
        }
        animating
    }

    pub(crate) fn capture(
        &mut self,
        output: Entity,
        texture: smithay::backend::renderer::gles::GlesTexture,
        old: Transform,
        new: Transform,
        now: Duration,
    ) {
        self.pending_captures
            .retain(|pending| pending.output != output);
        if let Some(previous) = self
            .snapshots
            .iter_mut()
            .find(|snapshot| snapshot.output == output)
        {
            previous.texture = texture;
            previous.id = ElementId::new();
            previous.sampled = now;
            previous.driver = None;
            previous.from_angle = snapshot_angle(old);
            previous.to_angle = snapshot_angle(new);
            return;
        }
        self.snapshots.push(RotationSnapshot {
            output,
            texture,
            id: ElementId::new(),
            commit: smithay::backend::renderer::utils::CommitCounter::default(),
            driver: None,
            sampled: now,
            from_angle: snapshot_angle(old),
            to_angle: snapshot_angle(new),
        });
    }

    pub(crate) fn start(&mut self, output: Entity, now: Duration, config: SpringConfig) {
        if let Some(previous) = self
            .snapshots
            .iter_mut()
            .find(|snapshot| snapshot.output == output)
        {
            let mut driver = MotionDriver::spring(0.0, config);
            driver.release_discrete(1.0, config);
            previous.driver = Some(driver);
            previous.sampled = now;
            self.snapshots
                .sort_by_key(|snapshot| snapshot.output.to_bits());
        }
    }

    pub(crate) fn frame(
        &self,
        output: Entity,
        display_size: nekoland_shell::geometry::Size,
        program: &GlesTexProgram,
    ) -> Option<RotationElement> {
        let snapshot = self
            .snapshots
            .iter()
            .find(|snapshot| snapshot.output == output)?;
        if snapshot.is_animating() {
            Some(snapshot.render(program.clone(), display_size))
        } else {
            None
        }
    }
}

pub(crate) fn snapshot_angle(transform: Transform) -> f64 {
    match transform {
        Transform::Normal => 0.0,
        Transform::_90 => std::f64::consts::FRAC_PI_2,
        Transform::_180 => std::f64::consts::PI,
        Transform::_270 => 3.0 * std::f64::consts::FRAC_PI_2,
        Transform::Flipped => 0.0,
        Transform::Flipped90 => -std::f64::consts::FRAC_PI_2,
        Transform::Flipped180 => std::f64::consts::PI,
        Transform::Flipped270 => std::f64::consts::FRAC_PI_2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::prelude::World;

    #[test]
    fn a_rotation_capture_is_requested_only_once_until_it_is_taken() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let mut animation = RotationAnimation::default();

        assert!(animation.request_capture(output, Transform::Normal, Transform::_90));
        assert!(animation.capture_pending(output));
        assert!(!animation.request_capture(output, Transform::Normal, Transform::_180));
        assert_eq!(
            animation
                .take_pending_capture(output)
                .map(|pending| pending.new),
            Some(Transform::_90)
        );
        assert!(!animation.capture_pending(output));
        assert!(!animation.has_snapshot(output));
    }

    #[test]
    fn cancelling_a_pending_capture_does_not_capture_the_next_frame() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let mut animation = RotationAnimation::default();

        assert!(animation.request_capture(output, Transform::Normal, Transform::_90));
        animation.cancel_capture(output);
        assert!(!animation.capture_pending(output));
        assert!(!animation.has_snapshot(output));
    }

    #[test]
    fn a_capture_in_flight_blocks_a_second_request() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let mut animation = RotationAnimation::default();

        assert!(animation.request_capture(output, Transform::Normal, Transform::_90));
        animation.mark_capturing(output);
        assert!(!animation.request_capture(output, Transform::Normal, Transform::_180));
        animation.unmark_capturing(output);
        assert!(animation.capture_pending(output));
        animation.take_pending_capture(output);
        assert!(animation.request_capture(output, Transform::Normal, Transform::_270));
    }

    #[test]
    fn completing_a_capture_consumes_the_pending_request() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let mut animation = RotationAnimation::default();
        assert!(animation.request_capture(output, Transform::Normal, Transform::_90));
        assert!(animation.capture_pending(output));

        let texture = {
            use smithay::backend::renderer::{Offscreen, gles::GlesRenderer};
            let context = unsafe {
                smithay::backend::egl::EGLContext::new(
                    &smithay::backend::egl::EGLDisplay::new(
                        smithay::backend::egl::native::EGLSurfacelessDisplay,
                    )
                    .expect("EGL display"),
                )
                .expect("EGL context")
            };
            let mut renderer = unsafe { GlesRenderer::new(context).expect("GLES renderer") };
            renderer
                .create_buffer(
                    smithay::backend::allocator::Fourcc::Xrgb8888,
                    smithay::utils::Size::from((2, 2)),
                )
                .expect("texture")
        };
        assert!(animation.complete_capture(output, texture, Duration::ZERO));
        assert!(!animation.capture_pending(output));
        assert!(animation.has_snapshot(output));
    }
}
