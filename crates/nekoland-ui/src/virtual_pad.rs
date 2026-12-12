//! Pre-baked 4x5 static text atlas for Virtual Pad (SPEC §4.3).
//!
//! Painted once offscreen via egui onto a transparent `UiTexture` and cropped
//! per-pad by `AtlasCell` at composite time: 0 egui repaints and 0 texture
//! uploads during touch interaction.

use std::f32::consts::FRAC_PI_4;

use egui::{Align2, Color32, FontFamily, FontId, Pos2, Rect, Stroke, Ui, Vec2};
use nekoland_shell::{
    geometry::Rect as ShellRect,
    virtual_pad::{AtlasCell, GROUP_LABELS, SECTOR_LABELS_LOWER, SECTOR_LABELS_UPPER},
};

use crate::Theme;

pub const ATLAS_COLS: u32 = 4;
pub const ATLAS_ROWS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualPadAtlasSpec {
    pub cell_px: u32,
    pub scale: f32,
    /// Chord deadzone radius in dp (12 §3.3), drawn on every chord cell.
    pub deadzone_dp: f32,
}

impl VirtualPadAtlasSpec {
    pub fn new(chord_size_dp: f32, scale: f32) -> Self {
        let scale = scale.max(0.5);
        let cell_px = (chord_size_dp.clamp(88.0, 256.0) * scale).ceil().max(1.0) as u32;
        Self {
            cell_px,
            scale,
            deadzone_dp: (chord_size_dp * 0.125).clamp(12.0, 24.0),
        }
    }

    pub fn atlas_pixel_size(self) -> (u32, u32) {
        (self.cell_px * ATLAS_COLS, self.cell_px * ATLAS_ROWS)
    }

    pub fn cell_logical_size(self) -> f32 {
        self.cell_px as f32 / self.scale.max(0.5)
    }

    pub fn atlas_logical_size(self) -> Vec2 {
        let cell = self.cell_logical_size();
        Vec2::new(cell * ATLAS_COLS as f32, cell * ATLAS_ROWS as f32)
    }
}

/// Separately baked touchpad surface so a non-square `touchpad_size` never
/// stretches the baked dots and crosshair (12 §4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadAtlasSpec {
    pub width_px: u32,
    pub height_px: u32,
    pub scale: f32,
}

impl TouchpadAtlasSpec {
    pub fn new(width_dp: f32, height_dp: f32, scale: f32) -> Self {
        let scale = scale.max(0.5);
        Self {
            width_px: (width_dp.max(1.0) * scale).ceil().max(1.0) as u32,
            height_px: (height_dp.max(1.0) * scale).ceil().max(1.0) as u32,
            scale,
        }
    }

    pub fn pixel_size(self) -> (u32, u32) {
        (self.width_px, self.height_px)
    }

    pub fn logical_size(self) -> Vec2 {
        Vec2::new(
            self.width_px as f32 / self.scale.max(0.5),
            self.height_px as f32 / self.scale.max(0.5),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadKey {
    pub width_px: u32,
    pub height_px: u32,
}

impl TouchpadKey {
    pub fn new(spec: TouchpadAtlasSpec) -> Self {
        Self {
            width_px: spec.width_px,
            height_px: spec.height_px,
        }
    }
}

/// Physical pixel source rectangle inside the 4x5 atlas (top-down coordinates).
pub fn atlas_cell_src_rect(cell: AtlasCell, cell_px: u32) -> ShellRect {
    let idx = u32::from(cell.index());
    let col = idx % ATLAS_COLS;
    let row = idx / ATLAS_COLS;
    ShellRect::new(
        f64::from(col * cell_px),
        f64::from(row * cell_px),
        f64::from(cell_px),
        f64::from(cell_px),
    )
}

pub fn paint_virtual_pad_atlas(ui: &mut Ui, spec: VirtualPadAtlasSpec, theme: Theme) {
    paint_virtual_pad_atlas_for(ui, spec, theme, false);
}

/// Paint the idle pad atlas: the same labels as [`paint_virtual_pad_atlas`]
/// over the baked rounded frame, outline, deadzone ring, and spokes. Idle pads
/// composite only this texture, so no SDF shader is needed (13 R-PERF-4).
pub fn paint_virtual_pad_idle_atlas(ui: &mut Ui, spec: VirtualPadAtlasSpec, theme: Theme) {
    paint_virtual_pad_atlas_for(ui, spec, theme, true);
}

fn paint_virtual_pad_atlas_for(ui: &mut Ui, spec: VirtualPadAtlasSpec, theme: Theme, idle: bool) {
    let cell = spec.cell_logical_size();
    for idx in 0..AtlasCell::CELL_COUNT {
        let Some(atlas_cell) = AtlasCell::from_index(idx as u8) else {
            continue;
        };
        let col = (idx as u32) % ATLAS_COLS;
        let row = (idx as u32) / ATLAS_COLS;
        let rect = Rect::from_min_size(
            Pos2::new(col as f32 * cell, row as f32 * cell),
            Vec2::splat(cell),
        );
        if idle {
            paint_pad_frame(ui, rect, atlas_cell, theme, spec.deadzone_dp);
        }
        match atlas_cell {
            AtlasCell::LeftOverview => {
                paint_radial_labels(ui, rect, &GROUP_LABELS, "⇧", theme.text, theme.text_2);
            }
            AtlasCell::RightLower(group) => {
                paint_radial_labels(
                    ui,
                    rect,
                    &SECTOR_LABELS_LOWER[(group & 7) as usize],
                    "␣",
                    theme.text,
                    theme.text_2,
                );
            }
            AtlasCell::RightUpper(group) => {
                paint_radial_labels(
                    ui,
                    rect,
                    &SECTOR_LABELS_UPPER[(group & 7) as usize],
                    "⇧",
                    theme.text,
                    theme.accent,
                );
            }
            AtlasCell::Touchpad => {
                paint_touchpad_hint(ui, rect, theme);
            }
        }
    }
}

/// Bake the touchpad surface for both the idle and active overlays. When
/// `idle`, the rounded frame is included so idle pads need no shader pass.
pub fn paint_touchpad_atlas(ui: &mut Ui, spec: TouchpadAtlasSpec, theme: Theme, idle: bool) {
    let rect = Rect::from_min_size(Pos2::ZERO, spec.logical_size());
    if idle {
        paint_frame_for(ui, rect, false, 0.0, theme);
    }
    paint_touchpad_hint(ui, rect, theme);
}

fn paint_frame_for(ui: &Ui, rect: Rect, chord: bool, deadzone_dp: f32, theme: Theme) {
    let painter = ui.painter();
    let radius = (16.0_f32 / 128.0 * rect.width()).min(rect.width() * 0.5);
    let border = Stroke::new(
        (1.15_f32 / 128.0 * rect.width()).max(1.0),
        theme.text_2.gamma_multiply(0.45),
    );
    painter.rect_filled(rect, radius, theme.surface_1);
    painter.rect_stroke(rect, radius, border, egui::StrokeKind::Inside);
    if chord {
        paint_chord_guides(ui, rect, deadzone_dp, theme);
    }
}

fn paint_pad_frame(ui: &Ui, rect: Rect, cell: AtlasCell, theme: Theme, deadzone_dp: f32) {
    let painter = ui.painter();
    let radius = (16.0_f32 / 128.0 * rect.width()).min(rect.width() * 0.5);
    let border = Stroke::new(
        (1.15_f32 / 128.0 * rect.width()).max(1.0),
        theme.text_2.gamma_multiply(0.45),
    );
    painter.rect_filled(rect, radius, theme.surface_1);
    painter.rect_stroke(rect, radius, border, egui::StrokeKind::Inside);

    if cell != AtlasCell::Touchpad {
        paint_chord_guides(ui, rect, deadzone_dp, theme);
    }
}

fn paint_chord_guides(ui: &Ui, rect: Rect, deadzone_dp: f32, theme: Theme) {
    let painter = ui.painter();
    {
        let center = rect.center();
        let pad_dist = rect.width() * 0.5;
        let deadzone = (deadzone_dp / 128.0 * rect.width()).min(pad_dist);
        painter.circle_stroke(
            center,
            deadzone,
            Stroke::new(
                (1.25_f32 / 128.0 * rect.width()).max(1.0),
                theme.text_2.gamma_multiply(0.45),
            ),
        );
        for sector in 0..8 {
            let angle = sector as f32 * FRAC_PI_4;
            let inner = Pos2::new(
                center.x + deadzone * angle.sin(),
                center.y - deadzone * angle.cos(),
            );
            let outer = Pos2::new(
                center.x + pad_dist * 0.97 * angle.sin(),
                center.y - pad_dist * 0.97 * angle.cos(),
            );
            painter.line_segment(
                [inner, outer],
                Stroke::new(
                    (0.9_f32 / 128.0 * rect.width()).max(1.0),
                    theme.text_2.gamma_multiply(0.4),
                ),
            );
        }
    }
}

fn paint_radial_labels(
    ui: &mut Ui,
    rect: Rect,
    labels: &[&str; 8],
    center_label: &str,
    label_color: Color32,
    center_color: Color32,
) {
    let painter = ui.painter();
    let center = rect.center();
    let radius = rect.width() * 0.5 * 0.68;
    let shadow = Color32::from_black_alpha(150);

    for (sector, text) in labels.iter().enumerate() {
        let angle = sector as f32 * FRAC_PI_4;
        let pos = Pos2::new(
            center.x + radius * angle.sin(),
            center.y - radius * angle.cos(),
        );
        if *text == "␣" {
            paint_space_glyph(painter, pos, rect.width() * 0.08, label_color, shadow);
            continue;
        }
        let font_size = if text.chars().count() <= 1 {
            (rect.width() * 0.125).clamp(12.0, 18.0)
        } else {
            (rect.width() * 0.095).clamp(9.5, 13.5)
        };
        let font = FontId::new(font_size, FontFamily::Proportional);
        painter.text(
            Pos2::new(pos.x, pos.y + 0.8),
            Align2::CENTER_CENTER,
            *text,
            font.clone(),
            shadow,
        );
        painter.text(pos, Align2::CENTER_CENTER, *text, font, label_color);
    }

    if center_label == "␣" {
        paint_space_glyph(painter, center, rect.width() * 0.085, center_color, shadow);
        return;
    }
    let center_font = FontId::new(
        (rect.width() * 0.115).clamp(11.0, 16.0),
        FontFamily::Proportional,
    );
    painter.text(
        Pos2::new(center.x, center.y + 0.8),
        Align2::CENTER_CENTER,
        center_label,
        center_font.clone(),
        shadow,
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        center_label,
        center_font,
        center_color,
    );
}

/// Draws a font-independent open-box spacebar glyph (`└─┘`) so tablets without
/// U+2423 coverage never render a tofu box.
fn paint_space_glyph(
    painter: &egui::Painter,
    center: Pos2,
    width: f32,
    color: Color32,
    shadow: Color32,
) {
    let half_w = (width * 0.5).clamp(4.0, 7.0);
    let half_h = (width * 0.22).clamp(1.8, 3.0);
    for (dy, stroke_color) in [(0.8, shadow), (0.0, color)] {
        let stroke = Stroke::new(1.5, stroke_color);
        let tl = Pos2::new(center.x - half_w, center.y - half_h + dy);
        let bl = Pos2::new(center.x - half_w, center.y + half_h + dy);
        let br = Pos2::new(center.x + half_w, center.y + half_h + dy);
        let tr = Pos2::new(center.x + half_w, center.y - half_h + dy);
        painter.line_segment([tl, bl], stroke);
        painter.line_segment([bl, br], stroke);
        painter.line_segment([br, tr], stroke);
    }
}

fn paint_touchpad_hint(ui: &mut Ui, rect: Rect, theme: Theme) {
    let painter = ui.painter();
    let dot_color = theme.text_2.gamma_multiply(0.55);
    let inset = rect.width() * 0.16;
    let dot_r = (rect.width() * 0.018).clamp(1.6, 2.8);
    let corners = [
        Pos2::new(rect.left() + inset, rect.top() + inset),
        Pos2::new(rect.right() - inset, rect.top() + inset),
        Pos2::new(rect.left() + inset, rect.bottom() - inset),
        Pos2::new(rect.right() - inset, rect.bottom() - inset),
    ];
    for pos in corners {
        painter.circle_filled(pos, dot_r, dot_color);
    }
    let center = rect.center();
    let cross = rect.width() * 0.055;
    let stroke = Stroke::new(1.2, theme.text_2.gamma_multiply(0.35));
    painter.line_segment(
        [
            Pos2::new(center.x - cross, center.y),
            Pos2::new(center.x + cross, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - cross),
            Pos2::new(center.x, center.y + cross),
        ],
        stroke,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_cells_stay_within_bounds_and_never_overlap() {
        let spec = VirtualPadAtlasSpec::new(128.0, 1.5);
        let (atlas_w, atlas_h) = spec.atlas_pixel_size();
        assert_eq!(spec.cell_px, 192);
        assert_eq!((atlas_w, atlas_h), (768, 960));

        let rects: Vec<ShellRect> = (0..AtlasCell::CELL_COUNT)
            .map(|idx| atlas_cell_src_rect(AtlasCell::from_index(idx as u8).unwrap(), spec.cell_px))
            .collect();
        for rect in &rects {
            assert!(rect.x >= 0.0 && rect.y >= 0.0);
            assert!(rect.x + rect.width <= f64::from(atlas_w));
            assert!(rect.y + rect.height <= f64::from(atlas_h));
            assert_eq!(rect.width, f64::from(spec.cell_px));
            assert_eq!(rect.height, f64::from(spec.cell_px));
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = rects[i];
                let b = rects[j];
                let separated = a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y;
                assert!(separated, "atlas cells {i} and {j} overlap: {a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn atlas_paints_all_cells_without_panicking() {
        let spec = VirtualPadAtlasSpec::new(128.0, 1.5);
        let size = spec.atlas_logical_size();
        let theme = Theme::resolve(&Default::default(), true);
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("virtual-pad-atlas-test");
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                native_pixels_per_point: Some(spec.scale),
                inner_rect: input.screen_rect,
                ..Default::default()
            },
        );
        let out = ctx.run_ui(input, |ui| {
            paint_virtual_pad_atlas(ui, spec, theme);
        });
        assert!(!out.shapes.is_empty());
        out.drop_without_applying_deltas();
    }
}
