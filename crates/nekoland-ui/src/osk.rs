use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::{
    UiAction,
    geometry::Rect as ShellRect,
    osk::{AlternatePopup, OskForm, OskFormOption, OskKeyId, OskKeyVisual},
    ui::Density,
};

use crate::{IconCache, Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct OskView {
    pub width: f32,
    pub height: f32,
    pub form: OskForm,
    pub keyboard: ShellRect,
    pub panels: Vec<ShellRect>,
    pub candidate: ShellRect,
    pub drag: ShellRect,
    pub form_button: ShellRect,
    pub form_options: Vec<OskFormOption>,
    pub keys: Vec<OskKeyVisual>,
    pub pressed: Option<OskKeyId>,
    pub alternate: Option<AlternatePopup>,
    pub candidates: Vec<String>,
    pub candidate_selected: i32,
    pub ime_name: String,
    pub modifiers: nekoland_shell::osk::OskModifiers,
    pub sensitive: bool,
}

impl Hash for OskView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.form.hash(state);
        hash_rect(self.keyboard, state);
        for panel in &self.panels {
            hash_rect(*panel, state);
        }
        hash_rect(self.candidate, state);
        hash_rect(self.drag, state);
        hash_rect(self.form_button, state);
        for option in &self.form_options {
            option.form.hash(state);
            hash_rect(option.rect, state);
        }
        for key in &self.keys {
            key.id.hash(state);
            hash_rect(key.rect, state);
            key.label.hash(state);
            key.pressed.hash(state);
        }
        self.pressed.hash(state);
        if let Some(alternate) = &self.alternate {
            alternate.key.hash(state);
            hash_rect(alternate.anchor, state);
            alternate.options.hash(state);
            alternate.selected.hash(state);
        } else {
            0u8.hash(state);
        }
        self.candidates.hash(state);
        self.candidate_selected.hash(state);
        self.ime_name.hash(state);
        self.modifiers.hash(state);
        self.sensitive.hash(state);
    }
}

impl OskView {
    pub fn ime_label(&self) -> String {
        let name = self.ime_name.trim();
        if name.is_empty() {
            return String::new();
        }
        let lowered = name.to_lowercase();
        if lowered.contains("pinyin") || lowered.contains("拼音") {
            "拼音".to_owned()
        } else if lowered.contains("english") || lowered.contains("keyboard - english") {
            "英文".to_owned()
        } else {
            name.to_owned()
        }
    }
}

fn hash_rect<H: Hasher>(rect: ShellRect, state: &mut H) {
    rect.x.to_bits().hash(state);
    rect.y.to_bits().hash(state);
    rect.width.to_bits().hash(state);
    rect.height.to_bits().hash(state);
}

pub fn paint_osk(
    ui: &mut Ui,
    view: &OskView,
    density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    _clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
) {
    let metrics = Metrics::of(density);
    for panel in &view.panels {
        let rect = to_egui(*panel);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(14), theme.surface_1);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(1.0, theme.outline),
            StrokeKind::Inside,
        );
    }

    let drag = to_egui(view.drag);
    let grip = Rect::from_center_size(drag.center(), Vec2::new(40.0, 4.0));
    ui.painter()
        .rect_filled(grip, CornerRadius::same(2), theme.text_3);
    widgets.push(Widget {
        action: UiAction::OskDrag,
        action_label: "osk.drag".to_owned(),
        text: "拖动".to_owned(),
        rect: drag,
        icon_rect: None,
    });

    let form_button = to_egui(view.form_button);
    paint_osk_icon(
        ui,
        icons,
        "more_horiz",
        form_button.center(),
        14.0,
        theme.text_2,
    );
    widgets.push(Widget {
        action: UiAction::OskFormMenu,
        action_label: "osk.form-menu".to_owned(),
        text: "键盘形态".to_owned(),
        rect: form_button,
        icon_rect: None,
    });

    if !view.candidates.is_empty() || !view.ime_name.is_empty() {
        let candidate = to_egui(view.candidate);
        ui.painter()
            .rect_filled(candidate, CornerRadius::same(8), theme.surface_2);
        let mut x = candidate.left() + 8.0;
        let ime_label = view.ime_label();
        let ime_width = if ime_label.is_empty() {
            0.0
        } else {
            (ime_label.chars().count() as f32 * (metrics.bar_font - 2.0) * 0.9 + 16.0)
                .min(candidate.width() * 0.45)
        };
        let candidate_right = candidate.right() - 10.0 - ime_width;
        for (index, item) in view.candidates.iter().take(8).enumerate() {
            let width = (item.chars().count() as f32 * metrics.bar_font * 0.8 + 18.0).max(32.0);
            let rect =
                Rect::from_min_size(Pos2::new(x, candidate.top() + 4.0), Vec2::new(width, 32.0));
            if rect.right() > candidate_right {
                break;
            }
            if index as i32 == view.candidate_selected {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), theme.accent);
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                item,
                FontId::proportional(metrics.bar_font),
                if index as i32 == view.candidate_selected {
                    theme.contrast_text()
                } else {
                    theme.text
                },
            );
            widgets.push(Widget {
                action: UiAction::OskCandidate(index),
                action_label: "osk.candidate".to_owned(),
                text: item.clone(),
                rect,
                icon_rect: None,
            });
            x += width + 4.0;
            if x > candidate_right {
                break;
            }
        }
        if !ime_label.is_empty() {
            ui.painter().text(
                Pos2::new(candidate.right() - 10.0, candidate.center().y),
                Align2::RIGHT_CENTER,
                ime_label,
                FontId::proportional(metrics.bar_font - 2.0),
                theme.text_2,
            );
        }
    }

    for key in &view.keys {
        let rect = to_egui(key.rect);
        let pressed = view.pressed == Some(key.id) || key.pressed;
        let active = pressed
            || match key.label.as_str() {
                "Shift" => view.modifiers.shift,
                "Ctrl" => view.modifiers.control,
                "Alt" => view.modifiers.alt,
                "Super" => view.modifiers.super_key,
                _ => false,
            };
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            if active {
                theme.accent
            } else {
                theme.surface_3
            },
        );
        if let Some(name) = key_icon(&key.label) {
            paint_osk_icon(
                ui,
                icons,
                name,
                rect.center(),
                (rect.height() * 0.32).clamp(16.0, 26.0),
                if active {
                    theme.contrast_text()
                } else {
                    theme.text
                },
            );
        } else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                &key.label,
                FontId::proportional(metrics.bar_font),
                if active {
                    theme.contrast_text()
                } else {
                    theme.text
                },
            );
        }
        widgets.push(Widget {
            action: UiAction::OskKey(key.id),
            action_label: "osk.key".to_owned(),
            text: key.label.clone(),
            rect,
            icon_rect: None,
        });
    }

    if let Some(alternate) = &view.alternate {
        let anchor = to_egui(alternate.anchor);
        let panel = Rect::from_min_size(
            Pos2::new(anchor.left(), anchor.top() - 8.0),
            Vec2::new((alternate.options.len() as f32 * 52.0).max(120.0), 48.0),
        );
        ui.painter()
            .rect_filled(panel, CornerRadius::same(10), theme.surface_1);
        for (index, option) in alternate.options.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(panel.left() + 8.0 + index as f32 * 48.0, panel.top() + 6.0),
                Vec2::new(40.0, 36.0),
            );
            if index == alternate.selected {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), theme.accent);
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                option,
                FontId::proportional(metrics.bar_font),
                if index == alternate.selected {
                    theme.contrast_text()
                } else {
                    theme.text
                },
            );
            widgets.push(Widget {
                action: UiAction::OskAlternate(index),
                action_label: "osk.alternate".to_owned(),
                text: option.clone(),
                rect,
                icon_rect: None,
            });
        }
    }

    if !view.form_options.is_empty() {
        let options = &view.form_options;
        let first = to_egui(options[0].rect);
        let last = to_egui(options[options.len() - 1].rect);
        let panel = Rect::from_min_max(
            Pos2::new(first.left() - 4.0, first.top() - 4.0),
            Pos2::new(last.right() + 4.0, last.bottom() + 4.0),
        );
        ui.painter()
            .rect_filled(panel, CornerRadius::same(10), theme.surface_1);
        ui.painter().rect_stroke(
            panel,
            CornerRadius::same(10),
            Stroke::new(1.0, theme.outline),
            StrokeKind::Inside,
        );
        widgets.push(Widget {
            action: UiAction::Consume,
            action_label: "osk.form-backdrop".to_owned(),
            text: String::new(),
            rect: panel,
            icon_rect: None,
        });
        for option in options {
            let rect = to_egui(option.rect);
            let selected = option.form == view.form;
            if selected {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), theme.accent);
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                form_label(option.form),
                FontId::proportional(metrics.bar_font),
                if selected {
                    theme.contrast_text()
                } else {
                    theme.text
                },
            );
            widgets.push(Widget {
                action: UiAction::OskForm(option.form),
                action_label: "osk.form".to_owned(),
                text: form_label(option.form).to_owned(),
                rect,
                icon_rect: None,
            });
        }
    }
}

fn form_label(form: OskForm) -> &'static str {
    match form {
        OskForm::Floating => "浮动",
        OskForm::Docked => "停靠",
        OskForm::Split => "分离",
    }
}

fn key_icon(label: &str) -> Option<&'static str> {
    match label {
        "退格" => Some("backspace"),
        "回车" => Some("keyboard_return"),
        "Shift" => Some("shift"),
        "Tab" => Some("tab"),
        "Escape" => Some("escape"),
        "Letters" | "letters" => Some("text_fields"),
        "Symbols" => Some("numbers"),
        "左" => Some("arrow_left"),
        "右" => Some("arrow_right"),
        "上" => Some("arrow_up"),
        "下" => Some("arrow_down"),
        "收起" => Some("keyboard_hide"),
        _ => None,
    }
}

fn paint_osk_icon(
    ui: &mut Ui,
    icons: &mut IconCache,
    name: &'static str,
    center: Pos2,
    size: f32,
    color: egui::Color32,
) {
    let pixels = (size * ui.ctx().pixels_per_point()).ceil().max(8.0) as u32;
    if let Some(texture) = icons.texture(ui.ctx(), name, pixels) {
        ui.painter().image(
            texture,
            Rect::from_center_size(center, Vec2::splat(size)),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
    }
}

fn to_egui(rect: ShellRect) -> Rect {
    Rect::from_min_size(
        Pos2::new(rect.x as f32, rect.y as f32),
        Vec2::new(rect.width as f32, rect.height as f32),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::{
        geometry::Rect as ShellRect,
        osk::{OskForm, OskFormOption, OskKeyId, OskKeyVisual},
    };

    fn key(row: usize, column: usize, label: &str, x: f32, width: f32) -> OskKeyVisual {
        OskKeyVisual {
            id: OskKeyId {
                layer: 0,
                row,
                column,
            },
            rect: ShellRect::new(x as f64, 40.0, width as f64, 30.0),
            label: label.to_owned(),
            pressed: false,
        }
    }

    fn view(form: OskForm, picker: bool) -> OskView {
        let keyboard = ShellRect::new(80.0, 360.0, 480.0, 240.0);
        OskView {
            width: 640.0,
            height: 600.0,
            form,
            keyboard,
            panels: match form {
                OskForm::Floating | OskForm::Docked => vec![keyboard],
                OskForm::Split => vec![
                    ShellRect::new(0.0, 360.0, 296.0, 240.0),
                    ShellRect::new(344.0, 360.0, 296.0, 240.0),
                ],
            },
            candidate: ShellRect::new(88.0, 396.0, 464.0, 40.0),
            drag: ShellRect::new(80.0, 360.0, 480.0, 32.0),
            form_button: ShellRect::new(528.0, 360.0, 32.0, 32.0),
            form_options: if picker {
                OskForm::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, form)| OskFormOption {
                        form,
                        rect: ShellRect::new(340.0, 396.0 + index as f64 * 36.0, 180.0, 32.0),
                    })
                    .collect()
            } else {
                Vec::new()
            },
            keys: vec![key(0, 0, "q", 88.0, 40.0), key(0, 1, "w", 132.0, 40.0)],
            pressed: None,
            alternate: None,
            candidates: Vec::new(),
            candidate_selected: -1,
            ime_name: String::new(),
            modifiers: Default::default(),
            sensitive: false,
        }
    }

    fn run(view: &OskView) -> Vec<Widget> {
        let ctx = egui::Context::default();
        let mut widgets = Vec::new();
        let mut clicked = Vec::new();
        let viewport_id = egui::ViewportId::from_hash_of("osk-test");
        let input = egui::RawInput {
            viewport_id,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(view.width, view.height),
            )),
            viewports: std::iter::once((
                viewport_id,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(1.0),
                    inner_rect: Some(Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(view.width, view.height),
                    )),
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            let mut icons = IconCache::default();
            paint_osk(
                ui,
                view,
                Density::Comfortable,
                Theme::resolve(&Default::default(), true),
                &mut widgets,
                &mut clicked,
                &mut icons,
            );
        });
        output.drop_without_applying_deltas();
        widgets
    }

    #[test]
    fn floating_view_registers_keys_drag_and_form_button() {
        let widgets = run(&view(OskForm::Floating, false));
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::OskDrag)
        );
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::OskFormMenu)
        );
        assert_eq!(
            widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::OskKey(_)))
                .count(),
            2
        );
        assert!(
            !widgets
                .iter()
                .any(|widget| matches!(widget.action, UiAction::OskForm(_)))
        );
    }

    #[test]
    fn split_view_draws_two_panels() {
        let widgets = run(&view(OskForm::Split, false));
        let drag = widgets
            .iter()
            .find(|widget| widget.action == UiAction::OskDrag)
            .unwrap();
        assert_eq!(drag.rect.width(), 480.0);
        assert_eq!(
            widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::OskKey(_)))
                .count(),
            2
        );
    }

    #[test]
    fn form_picker_registers_three_choices_and_backdrop() {
        let widgets = run(&view(OskForm::Docked, true));
        assert_eq!(
            widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::OskForm(_)))
                .count(),
            3
        );
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action_label == "osk.form-backdrop")
        );
        for label in ["浮动", "停靠", "分离"] {
            assert!(widgets.iter().any(|widget| widget.text == label));
        }
    }

    #[test]
    fn function_keys_use_bundled_icons_instead_of_glyph_fallbacks() {
        for (label, icon) in [
            ("退格", "backspace"),
            ("回车", "keyboard_return"),
            ("Shift", "shift"),
            ("Tab", "tab"),
            ("Escape", "escape"),
            ("Letters", "text_fields"),
            ("左", "arrow_left"),
        ] {
            assert_eq!(key_icon(label), Some(icon), "{label} must use {icon}");
            assert!(crate::icons::svg(icon).is_some(), "{icon}.svg is missing");
        }
    }

    #[test]
    fn ime_names_are_localized_for_the_candidate_bar() {
        let mut state = view(OskForm::Docked, false);
        state.ime_name = "Keyboard - English (US)".to_owned();
        assert_eq!(state.ime_label(), "英文");
        state.ime_name = "拼音".to_owned();
        assert_eq!(state.ime_label(), "拼音");
        state.ime_name = "mozc".to_owned();
        assert_eq!(state.ime_label(), "mozc");
    }
}
