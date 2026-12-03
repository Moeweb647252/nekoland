//! Material Symbols Rounded assets bundled with the UI crate.

pub fn svg(name: &str) -> Option<&'static str> {
    Some(match name {
        "keyboard" => include_str!("../../nekoland/assets/icons/keyboard.svg"),
        "wifi" => include_str!("../../nekoland/assets/icons/wifi.svg"),
        "wifi_off" => include_str!("../../nekoland/assets/icons/wifi_off.svg"),
        "bluetooth" => include_str!("../../nekoland/assets/icons/bluetooth.svg"),
        "bluetooth_disabled" => include_str!("../../nekoland/assets/icons/bluetooth_disabled.svg"),
        "volume_up" => include_str!("../../nekoland/assets/icons/volume_up.svg"),
        "volume_off" => include_str!("../../nekoland/assets/icons/volume_off.svg"),
        "battery_full" => include_str!("../../nekoland/assets/icons/battery_full.svg"),
        _ => return None,
    })
}

pub fn color_image(name: &str, size: u32) -> Option<egui::ColorImage> {
    let tree = resvg::usvg::Tree::from_str(svg(name)?, &resvg::usvg::Options::default()).ok()?;
    let source = tree.size();
    if source.width() <= 0.0 || source.height() <= 0.0 || size == 0 {
        return None;
    }
    let scale = size as f32 / source.width().max(source.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [size as usize, size as usize],
        pixmap.data(),
    ))
}
