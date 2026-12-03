//! Composition-session protocol state owned by `Nekoland` (U0-5).

use std::collections::HashMap;

use bevy_ecs::prelude::Entity;
use smithay::wayland::{
    foreign_toplevel_list::ForeignToplevelHandle, image_copy_capture::Session,
    input_method::PopupSurface,
};

#[derive(Default)]
pub struct SessionRuntime {
    pub foreign_toplevels: HashMap<Entity, ForeignToplevelHandle>,
    pub ime_popups: Vec<PopupSurface>,
    pub capture_sessions: Vec<Session>,
    pub xwayland: Option<crate::xwayland::Xwayland>,
}
