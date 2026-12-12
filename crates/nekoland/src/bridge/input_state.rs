//! Input subsystem state owned by `Nekoland` (U0-5, 01 R-CRATE-2).

use std::collections::HashMap;

use smithay::utils::Serial;

use crate::bridge::TouchGestures;
use nekoland_shell::TouchOwner;
use nekoland_shell::geometry::Point as ShellPoint;

pub struct InputState {
    pub touch_gestures: TouchGestures,
    pub pointer_location: ShellPoint,
    pub pointer_output: Option<bevy_ecs::prelude::Entity>,
    pub pointer_visible: bool,
    pub was_virtual_pad_active: bool,
    pub cursor_image: smithay::input::pointer::CursorImageStatus,
    pub touch_positions: HashMap<u32, ShellPoint>,
    /// Output each active contact slot was pressed on. Used to count the
    /// already-pressed contacts on one output for multi-touch takeover.
    pub touch_outputs: HashMap<u32, bevy_ecs::prelude::Entity>,
    /// Stable libinput device pointer -> output mapping for touch/tablet
    /// absolute events. Invalidated whenever `InputDevices` changes.
    pub touch_device_outputs: HashMap<std::path::PathBuf, bevy_ecs::prelude::Entity>,
    pub touch_owners: HashMap<u32, TouchOwner>,
    pub pointer_owner_down: Option<TouchOwner>,
    pub next_serial: u32,
    pub last_input_serial: Option<Serial>,
    pub client_touch_handover: std::collections::HashSet<u32>,
    pub client_pointer_handover: bool,
    pub idle_inhibitors: std::collections::HashSet<
        smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    >,
    pub shortcuts_inhibited: bool,
    pub swipe_fingers: u32,
    pub pinch_fingers: u32,
    pub tablet_devices: Vec<smithay::input::tablet::Tablet>,
    pub tablet_internal: bool,
    pub tablet_position: ShellPoint,
    pub tablet_output: Option<bevy_ecs::prelude::Entity>,
    pub tablet_touch_active: bool,
    pub tablet_tip_down: bool,
    pub tablet_tool_in_proximity: bool,
    pub injected_tablet: Option<smithay::input::tablet::Tablet>,
    pub injected_tablet_descriptor: Option<smithay::input::tablet::TabletDescriptor>,
    pub injected_tool_descriptor: Option<smithay::backend::input::TabletToolDescriptor>,
    pub parsed_bindings: Vec<ParsedBinding>,
    /// Live libinput pointer/touchpad devices, keyed by their stable id so
    /// config reloads can re-apply `[input.pointer]`/`[input.touchpad]`.
    pub libinput_devices: HashMap<String, smithay::reexports::input::Device>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedBinding {
    pub key: smithay::input::keyboard::Keysym,
    pub modifiers: nekoland_shell::KeyModifiers,
    pub action: nekoland_config::BindingAction,
}

impl ParsedBinding {
    pub fn matches(
        &self,
        modifiers: &smithay::input::keyboard::ModifiersState,
        raw: smithay::input::keyboard::Keysym,
    ) -> Option<nekoland_config::BindingAction> {
        (self.key == raw && self.matches_modifiers(modifiers)).then(|| self.action.clone())
    }

    fn matches_modifiers(&self, modifiers: &smithay::input::keyboard::ModifiersState) -> bool {
        self.modifiers.logo == modifiers.logo
            && self.modifiers.alt == modifiers.alt
            && self.modifiers.ctrl == modifiers.ctrl
            && self.modifiers.shift == modifiers.shift
    }
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            touch_gestures: TouchGestures::default(),
            pointer_location: ShellPoint::ZERO,
            pointer_output: None,
            pointer_visible: false,
            was_virtual_pad_active: false,
            cursor_image: smithay::input::pointer::CursorImageStatus::default_named(),
            touch_positions: HashMap::new(),
            touch_outputs: HashMap::new(),
            touch_device_outputs: HashMap::new(),
            touch_owners: HashMap::new(),
            pointer_owner_down: None,
            next_serial: 1,
            last_input_serial: None,
            client_touch_handover: std::collections::HashSet::new(),
            client_pointer_handover: false,
            idle_inhibitors: std::collections::HashSet::new(),
            shortcuts_inhibited: false,
            swipe_fingers: 0,
            pinch_fingers: 0,
            tablet_devices: Vec::new(),
            tablet_internal: false,
            tablet_position: ShellPoint::ZERO,
            tablet_output: None,
            tablet_touch_active: false,
            tablet_tip_down: false,
            tablet_tool_in_proximity: false,
            injected_tablet: None,
            injected_tablet_descriptor: None,
            injected_tool_descriptor: None,
            parsed_bindings: Vec::new(),
            libinput_devices: HashMap::new(),
        }
    }
}
