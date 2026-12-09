//! Material Symbols Rounded icons bundled with the compositor.
//!
//! The SVG files are from google/material-design-icons and are licensed under
//! Apache-2.0; see `LICENSES/Material-Symbols.txt`.

pub fn svg(name: &str) -> Option<&'static str> {
    Some(match name {
        "keyboard" => include_str!("../assets/icons/keyboard.svg"),
        "wifi" => include_str!("../assets/icons/wifi.svg"),
        "wifi_off" => include_str!("../assets/icons/wifi_off.svg"),
        "bluetooth" => include_str!("../assets/icons/bluetooth.svg"),
        "bluetooth_disabled" => include_str!("../assets/icons/bluetooth_disabled.svg"),
        "volume_up" => include_str!("../assets/icons/volume_up.svg"),
        "volume_off" => include_str!("../assets/icons/volume_off.svg"),
        "battery_full" => include_str!("../assets/icons/battery_full.svg"),
        "bedtime" => include_str!("../assets/icons/bedtime.svg"),
        "light_mode" => include_str!("../assets/icons/light_mode.svg"),
        "screen_lock_rotation" => include_str!("../assets/icons/screen_lock_rotation.svg"),
        "chevron_left" => include_str!("../assets/icons/chevron_left.svg"),
        "more_horiz" => include_str!("../assets/icons/more_horiz.svg"),
        "backspace" => include_str!("../assets/icons/backspace.svg"),
        "keyboard_return" => include_str!("../assets/icons/keyboard_return.svg"),
        "shift" => include_str!("../assets/icons/shift.svg"),
        "tab" => include_str!("../assets/icons/tab.svg"),
        "arrow_left" => include_str!("../assets/icons/arrow_left.svg"),
        "arrow_right" => include_str!("../assets/icons/arrow_right.svg"),
        "arrow_up" => include_str!("../assets/icons/arrow_up.svg"),
        "arrow_down" => include_str!("../assets/icons/arrow_down.svg"),
        "keyboard_hide" => include_str!("../assets/icons/keyboard_hide.svg"),
        "escape" => include_str!("../assets/icons/escape.svg"),
        "text_fields" => include_str!("../assets/icons/text_fields.svg"),
        "numbers" => include_str!("../assets/icons/numbers.svg"),
        "grip" => include_str!("../assets/icons/grip.svg"),
        "wallpaper" => include_str!("../assets/wallpaper.svg"),
        _ => return None,
    })
}
