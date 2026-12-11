use std::{path::PathBuf, sync::Arc};

use egui::{Color32, FontData, FontDefinitions, FontFamily, Stroke};
use nekoland_shell::ui::{Density, UiMetrics};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub bar_height: f32,
    pub bar_font: f32,
    pub row_height: f32,
    pub control_height: f32,
    pub title_bar_height: f32,
    pub panel_padding: f32,
}

impl Metrics {
    pub fn edge_gutter(self) -> f32 {
        self.control_height
    }
}

impl Metrics {
    pub fn of(density: Density) -> Self {
        let metrics = UiMetrics::of(density);
        Self {
            bar_height: metrics.bar_height,
            bar_font: metrics.bar_font,
            row_height: metrics.menu_row_height,
            control_height: metrics.control_height,
            title_bar_height: metrics.title_bar_height,
            panel_padding: metrics.popup_padding,
        }
    }

    pub fn bar_height(config: &nekoland_shell::config::Config, touchscreen: bool) -> f64 {
        Self::of(Density::resolve(config, touchscreen, false))
            .bar_height
            .into()
    }
}

pub fn accent(value: &str) -> Color32 {
    parse_hex_color(value).unwrap_or(Color32::from_rgb(0x2f, 0x6f, 0xe0))
}

pub fn parse_hex_color(value: &str) -> Option<Color32> {
    let value = value.strip_prefix('#').unwrap_or(value);
    let parsed = u32::from_str_radix(value, 16).ok();
    parsed.map(|v| {
        Color32::from_rgb(
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
        )
    })
}

pub fn is_dark_color(color: Color32) -> bool {
    let luma = 0.2126 * color.r() as f32 + 0.7152 * color.g() as f32 + 0.0722 * color.b() as f32;
    luma < 140.0
}

/// Build the full egui style for one UI block. Font sizes and spacing come
/// from spec 07 §2.5/§2.4, so page code can rely on egui's layout engine
/// instead of duplicating those numbers (R-UI-8).
pub fn theme_style(theme: Theme, density: Density) -> egui::Style {
    let metrics = Metrics::of(density);
    let mut style = egui::Style {
        visuals: theme_visuals(theme, density),
        ..Default::default()
    };
    let (title, body, label, caption, clock) = match density {
        Density::Compact => (17.0, 13.0, 13.0, 11.0, 13.0),
        Density::Comfortable => (20.0, 15.0, 14.0, 12.0, 15.0),
    };
    let bold = FontFamily::Name("bold".into());
    style.text_styles.clear();
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(title, bold.clone()),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(body, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::new(label, bold));
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(caption, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(clock, FontFamily::Proportional),
    );
    let gap = match density {
        Density::Compact => 4.0,
        Density::Comfortable => 8.0,
    };
    style.spacing.item_spacing = egui::vec2(gap, gap);
    style.spacing.button_padding = egui::vec2(gap, gap * 0.5);
    style.spacing.interact_size.y = metrics.control_height;
    style.spacing.interact_size.x = metrics.control_height;

    style
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub surface_1: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub text_2: Color32,
    pub text_3: Color32,
    pub accent: Color32,
    pub bar_background: Color32,
    pub bar_text: Color32,
}

impl Theme {
    pub fn resolve(config: &nekoland_shell::config::Config, dark_bar: bool) -> Self {
        Self::resolve_ui(&config.ui, dark_bar)
    }

    pub fn resolve_ui(config: &nekoland_shell::config::UiConfig, dark_bar: bool) -> Self {
        let accent = accent(&config.accent);
        let dark = config.theme == nekoland_shell::config::Theme::Dark;
        let (surface_1, surface_2, surface_3, outline, text, text_2, text_3) = if dark {
            (
                Color32::from_rgba_unmultiplied(28, 31, 38, 245),
                Color32::from_rgb(39, 43, 52),
                Color32::from_rgb(50, 55, 67),
                Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                Color32::from_rgb(242, 244, 248),
                Color32::from_rgb(168, 175, 188),
                Color32::from_rgb(107, 114, 128),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(250, 250, 252, 245),
                Color32::from_rgb(255, 255, 255),
                Color32::from_rgb(236, 238, 242),
                Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                Color32::from_rgb(21, 23, 28),
                Color32::from_rgb(91, 97, 112),
                Color32::from_rgb(154, 160, 171),
            )
        };
        let (bar_background, bar_text) = if dark_bar {
            (Color32::from_black_alpha(64), Color32::WHITE)
        } else {
            (
                Color32::from_rgba_unmultiplied(255, 255, 255, 90),
                Color32::from_rgb(21, 23, 28),
            )
        };
        Self {
            surface_1,
            surface_2,
            surface_3,
            outline,
            text,
            text_2,
            text_3,
            accent,
            bar_background,
            bar_text,
        }
    }

    pub fn contrast_text(&self) -> Color32 {
        let white = Color32::WHITE;
        let dark = Color32::from_rgb(21, 23, 28);
        if contrast_ratio(self.accent, white) >= contrast_ratio(self.accent, dark) {
            white
        } else {
            dark
        }
    }
}

fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Color32) -> f32 {
    let linear = |value: u8| {
        let value = value as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSet {
    pub regular: Option<FontFace>,
    pub bold: Option<FontFace>,
    pub cjk_regular: Option<FontFace>,
    pub cjk_bold: Option<FontFace>,
}

#[derive(Clone)]
pub struct FontFace {
    pub bytes: Arc<dyn AsRef<[u8]> + Send + Sync>,
    pub index: u32,
}

impl std::fmt::Debug for FontFace {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FontFace")
            .field("bytes", &self.bytes.as_ref().as_ref().len())
            .field("index", &self.index)
            .finish()
    }
}

impl PartialEq for FontFace {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && Arc::ptr_eq(&self.bytes, &other.bytes)
    }
}

impl Eq for FontFace {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSelection {
    pub latin: Option<PathBuf>,
    pub latin_bold: Option<PathBuf>,
    pub cjk: Option<PathBuf>,
    pub cjk_bold: Option<PathBuf>,
}

impl FontSet {
    pub fn definitions(&self) -> FontDefinitions {
        let mut defs = FontDefinitions::empty();
        let mut insert = |name: &str, face: Option<&FontFace>| {
            if let Some(face) = face {
                defs.font_data.insert(
                    name.to_owned(),
                    Arc::new(FontData::from_blob(face.bytes.clone(), face.index)),
                );
            }
        };
        insert("inter", self.regular.as_ref());
        insert("inter-bold", self.bold.as_ref());
        insert("cjk", self.cjk_regular.as_ref());
        insert("cjk-bold", self.cjk_bold.as_ref());
        let mut normal = Vec::new();
        for name in ["inter", "cjk"] {
            if defs.font_data.contains_key(name) {
                normal.push(name.to_owned());
            }
        }
        let mut strong = Vec::new();
        for name in ["inter-bold", "cjk-bold", "cjk"] {
            if defs.font_data.contains_key(name) {
                strong.push(name.to_owned());
            }
        }
        if normal.is_empty() {
            normal = strong.clone();
        }
        if strong.is_empty() {
            strong = normal.clone();
        }
        defs.families
            .insert(FontFamily::Proportional, normal.clone());
        defs.families.insert(FontFamily::Monospace, normal);
        defs.families
            .insert(FontFamily::Name("bold".into()), strong);
        defs
    }

    pub fn any(&self) -> bool {
        self.regular.is_some()
            || self.bold.is_some()
            || self.cjk_regular.is_some()
            || self.cjk_bold.is_some()
    }
}

pub(crate) fn visuals(theme: Theme, density: Density) -> egui::Visuals {
    let mut v = if theme.surface_2 == Color32::from_rgb(39, 43, 52) {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.widgets.noninteractive.bg_fill = theme.surface_1;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, theme.text);
    v.widgets.inactive.bg_fill = theme.surface_2;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, theme.text);
    v.widgets.hovered.bg_fill = theme.surface_3;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, theme.text);
    v.widgets.active.bg_fill = theme.surface_3;
    v.widgets.active.fg_stroke = Stroke::new(1.0, theme.text);
    v.selection.bg_fill = theme.accent;
    v.selection.stroke = Stroke::new(1.0, theme.contrast_text());
    // An idle focused text field must not schedule repaints just to blink the
    // caret: a compositor UI has no animation budget while nothing changes.
    v.text_cursor.blink = false;
    let _ = density;
    v
}

pub fn theme_visuals(theme: Theme, density: Density) -> egui::Visuals {
    visuals(theme, density)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_family_falls_back_to_cjk_regular_when_cjk_bold_is_omitted() {
        let face = FontFace {
            bytes: Arc::new(Vec::<u8>::new()),
            index: 0,
        };
        let fonts = FontSet {
            regular: Some(face.clone()),
            bold: Some(face.clone()),
            cjk_regular: Some(face),
            cjk_bold: None,
        };
        let defs = fonts.definitions();
        let bold_chain = defs
            .families
            .get(&FontFamily::Name("bold".into()))
            .expect("bold family registered");
        assert_eq!(bold_chain, &vec!["inter-bold".to_owned(), "cjk".to_owned()]);
    }
}
