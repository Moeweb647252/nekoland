//! Bin-owned smithay handles keyed by shell entity (02 §2).

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use bevy_ecs::prelude::Entity;
use smithay::{
    backend::renderer::{element::Id as ElementId, gles::GlesTexture},
    desktop::{LayerSurface, Window},
    output::Output,
    wayland::shell::xdg::ToplevelSurface,
};

use nekoland_shell::components::OutputInfo;

use crate::bridge::RedrawState;

pub struct WindowIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Option<Arc<[u8]>>,
    pub texture: Option<GlesTexture>,
    pub element_id: ElementId,
}

impl WindowIcon {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba: Some(rgba.into()),
            texture: None,
            element_id: ElementId::new(),
        }
    }
}

#[derive(Default)]
pub struct Handles {
    pub outputs: HashMap<Entity, Output>,
    pub output_names: HashMap<String, Entity>,
    pub windows: HashMap<Entity, Window>,
    pub layers: HashMap<Entity, LayerSurface>,
    pub toplevels: HashMap<Entity, ToplevelSurface>,
    pub redraw: HashMap<Entity, RedrawState>,
    pub window_icons: HashMap<Entity, WindowIcon>,
    pub pending_window_icons: HashSet<Entity>,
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
