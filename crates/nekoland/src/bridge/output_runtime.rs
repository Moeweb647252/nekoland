//! Output subsystem runtime state owned by `Nekoland` (U0-5).

use std::{collections::HashMap, time::Duration};

use bevy_ecs::prelude::Entity;
use smithay::output::Output;
use smithay::reexports::wayland_server::backend::GlobalId;

use crate::bridge::{PendingPresentation, RedrawState};

#[derive(Default)]
pub struct OutputRuntime {
    pub outputs: Vec<(Entity, Output)>,
    pub output_entities: HashMap<String, Entity>,
    pub output_globals: HashMap<String, GlobalId>,
    pub redraw: HashMap<Entity, RedrawState>,
    pub last_vblank: HashMap<Entity, Duration>,
    pub pending_presentation: HashMap<Entity, PendingPresentation>,
    pub element_buffers: HashMap<Entity, Vec<crate::bridge::NekoElement>>,
}

impl std::ops::Deref for OutputRuntime {
    type Target = Vec<(Entity, Output)>;

    fn deref(&self) -> &Self::Target {
        &self.outputs
    }
}

impl std::ops::DerefMut for OutputRuntime {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.outputs
    }
}
