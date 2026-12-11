//! Transaction and rotation state owned by `Nekoland` (U0-5).

use bevy_ecs::prelude::Entity;
use smithay::backend::renderer::element::Id as ElementId;
use smithay::backend::renderer::gles::GlesTexture;
use smithay::backend::renderer::utils::CommitCounter;
use std::time::Duration;

use crate::transaction::Transactions;

pub struct PendingRotation {
    pub output: Entity,
    pub transform: nekoland_config::Transform,
}

pub struct RotationSnapshot {
    pub output: Entity,
    pub texture: GlesTexture,
    pub id: ElementId,
    pub commit: CommitCounter,
    pub driver: Option<nekoland_shell::animation::MotionDriver>,
    pub sampled: Duration,
    pub from_angle: f64,
    pub to_angle: f64,
}

impl RotationSnapshot {
    pub(crate) fn angle(&self) -> f64 {
        let progress = self
            .driver
            .as_ref()
            .map_or(0.0, nekoland_shell::animation::MotionDriver::position);
        self.from_angle + (self.to_angle - self.from_angle) * progress
    }

    pub(crate) fn opacity(&self) -> f32 {
        let progress = self
            .driver
            .as_ref()
            .map_or(0.0, nekoland_shell::animation::MotionDriver::position);
        (1.0 - progress) as f32
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.driver
            .as_ref()
            .is_some_and(nekoland_shell::animation::MotionDriver::is_animating)
    }

    pub(crate) fn render(
        &self,
        program: smithay::backend::renderer::gles::GlesTexProgram,
        destination: nekoland_shell::geometry::Size,
    ) -> crate::bridge::rotation_element::RotationElement {
        crate::bridge::rotation_element::RotationElement {
            texture: self.texture.clone(),
            id: self.id.clone(),
            commit: self.commit,
            program,
            destination,
            angle: self.angle(),
            opacity: self.opacity(),
        }
    }
}

#[derive(Default)]
pub struct TransactionRuntime {
    pub transactions: Transactions,
    pub pending_rotation: Option<PendingRotation>,
}
