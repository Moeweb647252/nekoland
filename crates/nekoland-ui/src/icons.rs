//! SVG assets bundled with the UI crate.

pub fn svg(name: &str) -> Option<&'static str> {
    Some(match name {
        "nekoland" => include_str!("../../nekoland/assets/icons/nekoland.svg"),
        "control_center" => include_str!("../../nekoland/assets/icons/control_center.svg"),
        "battery_charging" => include_str!("../../nekoland/assets/icons/battery_charging.svg"),
        "keyboard" => include_str!("../../nekoland/assets/icons/keyboard.svg"),
        "wifi" => include_str!("../../nekoland/assets/icons/wifi.svg"),
        "wifi_off" => include_str!("../../nekoland/assets/icons/wifi_off.svg"),
        "bluetooth" => include_str!("../../nekoland/assets/icons/bluetooth.svg"),
        "bluetooth_disabled" => include_str!("../../nekoland/assets/icons/bluetooth_disabled.svg"),
        "volume_up" => include_str!("../../nekoland/assets/icons/volume_up.svg"),
        "volume_off" => include_str!("../../nekoland/assets/icons/volume_off.svg"),
        "battery_full" => include_str!("../../nekoland/assets/icons/battery_full.svg"),
        "bedtime" => include_str!("../../nekoland/assets/icons/bedtime.svg"),
        "light_mode" => include_str!("../../nekoland/assets/icons/light_mode.svg"),
        "lock" => include_str!("../../nekoland/assets/icons/lock.svg"),
        "restart_alt" => include_str!("../../nekoland/assets/icons/restart_alt.svg"),
        "power_settings_new" => {
            include_str!("../../nekoland/assets/icons/power_settings_new.svg")
        }
        "logout" => include_str!("../../nekoland/assets/icons/logout.svg"),
        "screen_lock_rotation" => {
            include_str!("../../nekoland/assets/icons/screen_lock_rotation.svg")
        }
        "chevron_left" => include_str!("../../nekoland/assets/icons/chevron_left.svg"),
        "more_horiz" => include_str!("../../nekoland/assets/icons/more_horiz.svg"),
        "backspace" => include_str!("../../nekoland/assets/icons/backspace.svg"),
        "keyboard_return" => include_str!("../../nekoland/assets/icons/keyboard_return.svg"),
        "shift" => include_str!("../../nekoland/assets/icons/shift.svg"),
        "tab" => include_str!("../../nekoland/assets/icons/tab.svg"),
        "arrow_left" => include_str!("../../nekoland/assets/icons/arrow_left.svg"),
        "arrow_right" => include_str!("../../nekoland/assets/icons/arrow_right.svg"),
        "arrow_up" => include_str!("../../nekoland/assets/icons/arrow_up.svg"),
        "arrow_down" => include_str!("../../nekoland/assets/icons/arrow_down.svg"),
        "keyboard_hide" => include_str!("../../nekoland/assets/icons/keyboard_hide.svg"),
        "escape" => include_str!("../../nekoland/assets/icons/escape.svg"),
        "text_fields" => include_str!("../../nekoland/assets/icons/text_fields.svg"),
        "numbers" => include_str!("../../nekoland/assets/icons/numbers.svg"),
        "grip" => include_str!("../../nekoland/assets/icons/grip.svg"),
        "wallpaper" => include_str!("../../nekoland/assets/wallpaper.svg"),
        _ => return None,
    })
}

pub fn color_image(name: &str, size: u32) -> Option<egui::ColorImage> {
    let tree = resvg::usvg::Tree::from_str(svg(name)?, &resvg::usvg::Options::default()).ok()?;
    if size == 0 {
        return None;
    }
    // The bundled SVGs use a `0 -960 960 960` viewBox. usvg stores that
    // translation on the child group, but the root canvas stays at the origin.
    // Fit the content's absolute bounds to the square before rendering so the
    // glyph fills the texture and stays legible at small key sizes.
    let bound = tree.root().abs_bounding_box().to_non_zero_rect()?;
    let scale = size as f32 / bound.width().max(bound.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let fit = resvg::tiny_skia::Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        (size as f32 - bound.width() * scale) * 0.5 - bound.left() * scale,
        (size as f32 - bound.height() * scale) * 0.5 - bound.top() * scale,
    );
    resvg::render(&tree, fit, &mut pixmap.as_mut());
    Some(egui::ColorImage::new(
        [size as usize, size as usize],
        pixmap
            .pixels()
            .iter()
            .map(|pixel| egui::Color32::from_white_alpha(pixel.alpha()))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::color_image;

    #[test]
    fn level_icons_are_tintable_white_masks() {
        for name in ["light_mode", "volume_up", "volume_off"] {
            let image = color_image(name, 32).unwrap();
            assert!(image.pixels.contains(&egui::Color32::WHITE), "{name}");
            assert!(
                image
                    .pixels
                    .iter()
                    .all(|pixel| *pixel == egui::Color32::from_white_alpha(pixel.a()))
            );
        }
    }

    #[test]
    fn bundled_icons_are_drawn_across_the_whole_image() {
        for name in ["shift", "backspace", "keyboard_return", "numbers"] {
            let image = color_image(name, 64).expect("bundled icon rasterizes");
            let mut left = 64;
            let mut top = 64;
            let mut right = 0;
            let mut bottom = 0;
            for (index, pixel) in image.pixels.iter().enumerate() {
                if pixel.a() == 0 {
                    continue;
                }
                let x = index % 64;
                let y = index / 64;
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
            assert!(right > left, "{name} has no visible pixels");
            assert!(
                (right - left).max(bottom - top) >= 40,
                "{name} only fills a corner: {left},{top}..{right},{bottom}"
            );
        }
    }
}
