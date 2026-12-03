//! Transaction and rotation state owned by `Nekoland` (U0-5).

use bevy_ecs::prelude::Entity;
use smithay::backend::renderer::element::Id as ElementId;
use smithay::backend::renderer::gles::GlesTexture;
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
    pub started: Option<Duration>,
}

#[derive(Default)]
pub struct TransactionRuntime {
    pub transactions: Transactions,
    pub pending_rotation: Option<PendingRotation>,
    pub rotation_snapshot: Option<RotationSnapshot>,
}
