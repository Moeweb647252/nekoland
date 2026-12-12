//! Libinput device configuration derived from `[input.pointer]` and
//! `[input.touchpad]` (05 §2, C-10).
//!
//! The lists are pure data so they can be unit tested without a device; the
//! handler applies them to the live `input::Device` handles.

use nekoland_config::{AccelProfile, ClickMethod, InputConfig, ScrollMethod};

#[derive(Debug, Clone, PartialEq)]
pub enum DeviceSetting {
    AccelSpeed(f64),
    AccelProfile(AccelProfile),
    NaturalScroll(bool),
    LeftHanded(bool),
    TapEnabled(bool),
    TapAndDrag(bool),
    Dwt(bool),
    ClickMethod(ClickMethod),
    ScrollMethod(ScrollMethod),
    MiddleEmulation(bool),
}

impl PointerKind {
    pub fn from_tap_finger_count(tap_finger_count: u32) -> Self {
        pointer_kind(tap_finger_count)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Touchpad,
    Pointer,
}

/// `config_tap_finger_count() > 0` is libinput's way of saying this device
/// supports tap-to-click, which in practice means a touchpad.
pub fn pointer_kind(tap_finger_count: u32) -> PointerKind {
    if tap_finger_count > 0 {
        PointerKind::Touchpad
    } else {
        PointerKind::Pointer
    }
}

pub fn settings_for(kind: PointerKind, input: &InputConfig) -> Vec<DeviceSetting> {
    match kind {
        PointerKind::Touchpad => {
            let touchpad = &input.touchpad;
            vec![
                DeviceSetting::AccelSpeed(touchpad.accel_speed),
                DeviceSetting::AccelProfile(touchpad.accel_profile),
                DeviceSetting::NaturalScroll(touchpad.natural_scroll),
                DeviceSetting::LeftHanded(touchpad.left_handed),
                DeviceSetting::TapEnabled(touchpad.tap),
                DeviceSetting::TapAndDrag(touchpad.tap_and_drag),
                DeviceSetting::Dwt(touchpad.dwt),
                DeviceSetting::ClickMethod(touchpad.click_method),
                DeviceSetting::ScrollMethod(touchpad.scroll_method),
                DeviceSetting::MiddleEmulation(touchpad.middle_emulation),
            ]
        }
        PointerKind::Pointer => {
            let pointer = &input.pointer;
            vec![
                DeviceSetting::AccelSpeed(pointer.accel_speed),
                DeviceSetting::AccelProfile(pointer.accel_profile),
                DeviceSetting::NaturalScroll(pointer.natural_scroll),
                DeviceSetting::LeftHanded(pointer.left_handed),
            ]
        }
    }
}

pub fn scroll_factor_for(kind: PointerKind, input: &InputConfig) -> f64 {
    match kind {
        PointerKind::Touchpad => input.touchpad.scroll_factor,
        PointerKind::Pointer => input.pointer.scroll_factor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_capable_devices_are_touchpads() {
        assert_eq!(pointer_kind(3), PointerKind::Touchpad);
        assert_eq!(pointer_kind(1), PointerKind::Touchpad);
        assert_eq!(pointer_kind(0), PointerKind::Pointer);
    }

    #[test]
    fn touchpads_get_the_touchpad_settings() {
        let mut input = InputConfig::default();
        input.touchpad.tap = false;
        input.touchpad.scroll_factor = 2.0;
        let settings = settings_for(PointerKind::Touchpad, &input);
        assert!(settings.contains(&DeviceSetting::TapEnabled(false)));
        assert!(settings.contains(&DeviceSetting::TapAndDrag(true)));
        assert!(settings.contains(&DeviceSetting::NaturalScroll(true)));
        assert!(settings.contains(&DeviceSetting::Dwt(true)));
        assert!(settings.contains(&DeviceSetting::ClickMethod(ClickMethod::Clickfinger)));
        assert_eq!(scroll_factor_for(PointerKind::Touchpad, &input), 2.0);
    }

    #[test]
    fn plain_pointers_only_get_pointer_settings() {
        let mut input = InputConfig::default();
        input.pointer.natural_scroll = true;
        input.pointer.scroll_factor = 0.5;
        let settings = settings_for(PointerKind::Pointer, &input);
        assert_eq!(settings.len(), 4);
        assert!(settings.contains(&DeviceSetting::NaturalScroll(true)));
        assert!(settings.contains(&DeviceSetting::LeftHanded(false)));
        assert!(!settings.iter().any(|setting| matches!(
            setting,
            DeviceSetting::TapEnabled(_)
                | DeviceSetting::TapAndDrag(_)
                | DeviceSetting::Dwt(_)
                | DeviceSetting::ClickMethod(_)
                | DeviceSetting::ScrollMethod(_)
                | DeviceSetting::MiddleEmulation(_)
        )));
        assert_eq!(scroll_factor_for(PointerKind::Pointer, &input), 0.5);
    }
}
