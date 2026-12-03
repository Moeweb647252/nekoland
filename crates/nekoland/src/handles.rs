//! Bin-owned smithay handles keyed by shell entity (02 §2).

use std::collections::HashMap;

use bevy_ecs::prelude::Entity;
use smithay::{
    desktop::{LayerSurface, Window},
    output::Output,
    wayland::shell::xdg::ToplevelSurface,
};

use nekoland_shell::components::{LastConfigured, OutputInfo};

use crate::bridge::RedrawState;

#[derive(Default)]
pub struct Handles {
    pub outputs: HashMap<Entity, Output>,
    pub output_names: HashMap<String, Entity>,
    pub windows: HashMap<Entity, Window>,
    pub layers: HashMap<Entity, LayerSurface>,
    pub toplevels: HashMap<Entity, ToplevelSurface>,
    pub last_configured: HashMap<Entity, LastConfigured>,
    pub redraw: HashMap<Entity, RedrawState>,
    pub runtime: HashMap<Entity, u64>,
}

impl Handles {
    pub fn output_for_name(&self, name: &str) -> Option<(Entity, &Output)> {
        let entity = *self.output_names.get(name)?;
        Some((entity, self.outputs.get(&entity)?))
    }

    pub fn output_info<'w>(
        &self,
        world: &'w bevy_ecs::prelude::World,
        entity: Entity,
    ) -> Option<&'w OutputInfo> {
        world.get::<OutputInfo>(entity)
    }
}
