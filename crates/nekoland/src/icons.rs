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
        "grip" => include_str!("../assets/icons/grip.svg"),
        "wallpaper" => include_str!("../assets/wallpaper.svg"),
        _ => return None,
    })
}
