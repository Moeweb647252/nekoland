//! Input subsystem state owned by `Nekoland` (U0-5, 01 R-CRATE-2).

use std::collections::HashMap;

use smithay::utils::Serial;

use crate::bridge::{TouchGestures, WindowDrag};
use nekoland_shell::geometry::Point as ShellPoint;

pub struct InputState {
    pub touch_gestures: TouchGestures,
    pub pointer_location: ShellPoint,
    pub touch_positions: HashMap<u32, ShellPoint>,
    pub next_serial: u32,
    pub last_input_serial: Option<Serial>,
    pub volume_key_held: Option<i8>,
    pub idle_inhibitors: std::collections::HashSet<
        smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    >,
    pub shortcuts_inhibited: bool,
    pub swipe_fingers: u32,
    pub pinch_fingers: u32,
    pub top_edge_dwell_armed: bool,
    pub tablet_devices: Vec<smithay::input::tablet::Tablet>,
    pub tablet_internal: bool,
    pub tablet_position: ShellPoint,
    pub tablet_touch_active: bool,
    pub tablet_tip_down: bool,
    pub tablet_tool_in_proximity: bool,
    pub(crate) pointer_ui: Option<bevy_ecs::prelude::Entity>,
    pub(crate) pointer_window_drag: Option<WindowDrag>,
    pub(crate) banner_hovered: bool,
    pub injected_tablet: Option<smithay::input::tablet::Tablet>,
    pub injected_tablet_descriptor: Option<smithay::input::tablet::TabletDescriptor>,
    pub injected_tool_descriptor: Option<smithay::backend::input::TabletToolDescriptor>,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            touch_gestures: TouchGestures::default(),
            pointer_location: ShellPoint::ZERO,
            touch_positions: HashMap::new(),
            next_serial: 1,
            last_input_serial: None,
            volume_key_held: None,
            idle_inhibitors: std::collections::HashSet::new(),
            shortcuts_inhibited: false,
            swipe_fingers: 0,
            pinch_fingers: 0,
            top_edge_dwell_armed: false,
            tablet_devices: Vec::new(),
            tablet_internal: false,
            tablet_position: ShellPoint::ZERO,
            tablet_touch_active: false,
            tablet_tip_down: false,
            tablet_tool_in_proximity: false,
            pointer_ui: None,
            pointer_window_drag: None,
            banner_hovered: false,
            injected_tablet: None,
            injected_tablet_descriptor: None,
            injected_tool_descriptor: None,
        }
    }
}
