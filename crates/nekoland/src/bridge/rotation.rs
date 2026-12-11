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
}

impl RotationAnimation {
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
