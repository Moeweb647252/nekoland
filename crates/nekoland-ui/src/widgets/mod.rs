//! Reusable atomic controls for compositor-drawn UI (R-UI-8).
//!
//! Each control allocates space exactly once, then draws, hit-tests and
//! registers the same `Response.rect`. Parent containers use
//! `UiBuilder::sense` so child controls keep priority over their background.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
use nekoland_shell::UiAction;

use crate::{Theme, UiOutput, Widget};

pub fn panel_frame<R>(
    ui: &mut Ui,
    theme: Theme,
    corner_radius: u8,
    inner_margin: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let frame = egui::Frame::NONE
        .fill(theme.surface_1)
        .stroke(Stroke::new(1.0, theme.outline))
        .corner_radius(CornerRadius::same(corner_radius))
        .inner_margin(egui::Margin::same(inner_margin as i8));
    frame.show(ui, add_contents)
}

/// A frame that occupies the full available area instead of shrinking to its
/// content. Use this for panels whose outer size is fixed by the shell.
pub fn fixed_panel_frame<R>(
    ui: &mut Ui,
    theme: Theme,
    corner_radius: u8,
    inner_margin: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let rect = ui.max_rect();
    ui.painter().rect(
        rect,
        CornerRadius::same(corner_radius),
        theme.surface_1,
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    let content = rect.shrink(inner_margin);
    ui.scope_builder(UiBuilder::new().max_rect(content), add_contents)
}

pub fn card_frame<R>(
    ui: &mut Ui,
    theme: Theme,
    inner_margin: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let frame = egui::Frame::NONE
        .fill(theme.surface_2)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(inner_margin as i8));
    frame.show(ui, add_contents)
}

/// A card whose whole surface is clickable. The sense is attached to the
/// container before children are allocated, so nested buttons win.
pub fn clickable_card<R>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    sense: Sense,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.scope_builder(UiBuilder::new().id_salt(id_salt).sense(sense), add_contents)
}

/// Left text plus fixed right content, with the left side truncated.
pub fn sides_row<R>(
    ui: &mut Ui,
    height: f32,
    gap: f32,
    left: impl FnOnce(&mut Ui) -> R,
    right: impl FnOnce(&mut Ui) -> R,
) -> (R, R) {
    egui::Sides::new()
        .height(height)
        .spacing(gap)
        .shrink_left()
        .truncate()
        .show(ui, left, right)
}

/// Equal or custom-ratio columns with an exact gap, without `Ui::columns`.
pub fn split_columns(
    ui: &mut Ui,
    ratios: &[f32],
    gap: f32,
    mut add_col: impl FnMut(usize, &mut Ui),
) {
    let width = ui.available_width();
    let total_gap = gap * ratios.len().saturating_sub(1) as f32;
    let usable = (width - total_gap).max(0.0);
    let total_ratio: f32 = ratios.iter().sum::<f32>().max(f32::EPSILON);
    let height = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, ratio) in ratios.iter().enumerate() {
            let column_width = (usable * ratio / total_ratio).max(0.0);
            let _response = ui.allocate_ui_with_layout(
                Vec2::new(column_width, height),
                Layout::top_down(Align::Min),
                |column| add_col(index, column),
            );
            let _ = _response;
        }
    });
}

/// A square touch slot centred in `cell`, clamped to the cell's bounds.
pub fn centered_square(cell: Rect, size: f32) -> Rect {
    let side = size.min(cell.width()).min(cell.height()).max(0.0);
    Rect::from_center_size(cell.center(), Vec2::splat(side))
}

/// Equal grid cells produced by the layout engine rather than coordinate
/// arithmetic. Each cell contains one item; the grid itself is the union of
/// all cells and is allocated in the parent so it can be centred.
pub fn equal_grid<R>(
    ui: &mut Ui,
    columns: usize,
    rows: usize,
    gap: Vec2,
    mut add_cell: impl FnMut(usize, Rect, &mut Ui) -> R,
) -> egui::InnerResponse<Vec<R>> {
    let columns = columns.max(1);
    let rows = rows.max(1);
    let total_gap = Vec2::new(
        gap.x * columns.saturating_sub(1) as f32,
        gap.y * rows.saturating_sub(1) as f32,
    );
    let area = ui.available_size();
    let cell = Vec2::new(
        ((area.x - total_gap.x) / columns as f32).max(0.0),
        ((area.y - total_gap.y) / rows as f32).max(0.0),
    );
    let grid = Vec2::new(
        cell.x * columns as f32 + total_gap.x,
        cell.y * rows as f32 + total_gap.y,
    );
    let mut values = Vec::with_capacity(columns * rows);
    let response = ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = gap.y;
        for row in 0..rows {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap.x;
                for column in 0..columns {
                    let index = row * columns + column;
                    let (slot, _) = ui.allocate_exact_size(cell, Sense::hover());
                    values.push(add_cell(index, slot, ui));
                }
            });
        }
        grid
    });
    egui::InnerResponse::new(values, response.response)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Brightness,
    Volume,
}

pub struct SliderSpec<'a> {
    pub label: &'a str,
    pub value: f32,
    pub available: bool,
    pub kind: SliderKind,
    pub action_label: &'static str,
}

/// Full-width pill slider. Returns whether it was changed this pass.
pub fn pill_slider(ui: &mut Ui, out: &mut UiOutput, theme: Theme, spec: SliderSpec<'_>) -> bool {
    let height = crate::Metrics::of(if ui.spacing().interact_size.y >= 40.0 {
        nekoland_shell::ui::Density::Comfortable
    } else {
        nekoland_shell::ui::Density::Compact
    })
    .control_height;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 6.0));
    ui.painter()
        .rect_filled(track, CornerRadius::same(3), theme.surface_3);
    if !spec.available {
        ui.painter().rect_stroke(
            track.expand(2.0),
            CornerRadius::same(5),
            Stroke::new(1.0, theme.text_3),
            StrokeKind::Inside,
        );
    }
    let mut value = spec.value.clamp(0.0, 1.0);
    let mut changed = false;
    if spec.available
        && (response.clicked()
            || response.drag_stopped_by(egui::PointerButton::Primary)
            || (response.is_pointer_button_down_on()
                && ui.input(|input| input.pointer.primary_down())))
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fraction = ((pointer.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
        let percent = (fraction * 100.0).round() as u8;
        changed = percent != (value * 100.0).round() as u8;
        value = f32::from(percent) / 100.0;
        if changed {
            out.push_action(match spec.kind {
                SliderKind::Brightness => UiAction::SetBrightness(percent),
                SliderKind::Volume => UiAction::SetVolume(percent),
            });
        }
    }
    let fill = Rect::from_min_size(track.min, Vec2::new(track.width() * value, track.height()));
    ui.painter().rect_filled(
        fill,
        CornerRadius::same(3),
        if spec.available {
            theme.accent
        } else {
            theme.text_3.gamma_multiply(0.55)
        },
    );
    if spec.available {
        ui.painter().circle_filled(
            Pos2::new(track.left() + track.width() * value, track.center().y),
            7.0,
            theme.text,
        );
    }
    out.register(Widget {
        action: match spec.kind {
            SliderKind::Brightness => UiAction::SliderBrightness,
            SliderKind::Volume => UiAction::SliderVolume,
        },
        action_label: spec.action_label,
        text: spec.label.to_owned(),
        rect: response.rect,
        icon_rect: None,
    });
    changed
}

pub fn toggle_switch(ui: &mut Ui, on: bool, available: bool, theme: Theme) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::click());
    paint_switch(ui, rect, on, available, theme);
    response
}

fn paint_switch(ui: &Ui, rect: Rect, on: bool, available: bool, theme: Theme) {
    let background = if !available {
        theme.surface_3
    } else if on {
        theme.accent
    } else {
        theme.surface_3
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius::same((rect.height() * 0.5) as u8),
        background,
    );
    let knob = Rect::from_center_size(
        Pos2::new(
            if on {
                rect.right() - rect.height() * 0.5
            } else {
                rect.left() + rect.height() * 0.5
            },
            rect.center().y,
        ),
        Vec2::splat(rect.height() * 0.72),
    );
    ui.painter().circle_filled(
        knob.center(),
        knob.width() * 0.5,
        if available { theme.text } else { theme.text_3 },
    );
}

pub struct MenuRowSpec<'a> {
    pub label: &'a str,
    pub shortcut: &'a str,
    pub enabled: bool,
    pub action: UiAction,
    pub action_label: &'static str,
}

pub fn menu_row(ui: &mut Ui, out: &mut UiOutput, theme: Theme, spec: MenuRowSpec<'_>) -> Response {
    let height = ui.spacing().interact_size.y.max(26.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    if response.hovered() && spec.enabled {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme.surface_3);
    }
    let color = if spec.enabled {
        theme.text
    } else {
        theme.text_3
    };
    let label_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.top()),
        Pos2::new(rect.right() - 6.0, rect.bottom()),
    );
    ui.painter().text(
        label_rect.left_center(),
        Align2::LEFT_CENTER,
        spec.label,
        FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size),
        color,
    );
    if !spec.shortcut.is_empty() {
        ui.painter().text(
            label_rect.right_center(),
            Align2::RIGHT_CENTER,
            spec.shortcut,
            FontId::proportional(ui.style().text_styles[&egui::TextStyle::Small].size),
            theme.text_2,
        );
    }
    if (response.clicked() || response.secondary_clicked()) && spec.enabled {
        out.push_action(spec.action.clone());
    }
    out.register(Widget {
        action: spec.action,
        action_label: spec.action_label,
        text: spec.label.to_owned(),
        rect,
        icon_rect: None,
    });
    response
}

pub fn paint_focus_ring(ui: &Ui, rect: Rect, radius: u8, theme: Theme, keyboard_nav: bool) {
    if keyboard_nav {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(2.0, theme.accent),
            StrokeKind::Inside,
        );
    }
}

pub fn paint_icon_slot(ui: &Ui, rect: Rect, icon: &str, theme: Theme, active: bool) {
    let _ = icon;
    let tint = if active { theme.accent } else { theme.text_3 };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), theme.surface_3);
    let inner = rect.shrink(rect.width() * 0.28);
    ui.painter()
        .rect_filled(inner, CornerRadius::same(4), tint.gamma_multiply(0.85));
}

/// Paint a simple centered glyph from an `IconCache`. Falls back to the
/// initial letter when the icon is unavailable.
pub fn paint_icon(
    ui: &Ui,
    cache: &mut crate::IconCache,
    name: &'static str,
    rect: Rect,
    color: Color32,
) {
    let pixels = (rect.width() * ui.ctx().pixels_per_point()).ceil().max(8.0) as u32;
    if let Some(texture) = cache.texture(ui.ctx(), name, pixels) {
        ui.painter().image(
            texture,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            name.chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
            FontId::proportional(rect.height() * 0.6),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{
        assert_idle_no_repaint, assert_layout_invariants, assert_no_overlap, click_widget,
        run_ui_frame_full, test_viewport,
    };

    #[test]
    fn clickable_card_keeps_nested_controls_in_front() {
        let theme = Theme::resolve(&Default::default(), true);
        let constraint = Vec2::new(300.0, 120.0);
        let paint = |ui: &mut Ui, _icons: &mut crate::IconCache, out: &mut crate::UiOutput| {
            ui.set_min_size(constraint);
            let card = clickable_card(ui, "card", Sense::click(), |ui| {
                ui.set_min_size(Vec2::new(280.0, 100.0));
                let button = ui.add_sized(Vec2::new(80.0, 28.0), egui::Button::new("child"));
                if button.clicked() {
                    out.push_action(UiAction::Consume);
                }
                out.register(Widget {
                    action: UiAction::Consume,
                    action_label: "child",
                    text: "child".to_owned(),
                    rect: button.rect,
                    icon_rect: None,
                });
                button.rect
            });
            out.register(Widget {
                action: UiAction::DismissBanner,
                action_label: "card",
                text: String::new(),
                rect: card.response.rect,
                icon_rect: None,
            });
            if card.response.clicked() {
                out.push_action(UiAction::DismissBanner);
            }
            out.content_rect = card.response.rect;
        };
        let (out, _) = run_ui_frame_full(
            constraint,
            nekoland_shell::ui::Density::Comfortable,
            theme,
            Vec::new(),
            paint,
        );
        assert_layout_invariants(&out, constraint);
        let child = out
            .widgets
            .iter()
            .find(|widget| widget.action_label == "child")
            .expect("child button");
        let card = out
            .widgets
            .iter()
            .find(|widget| widget.action_label == "card")
            .expect("card");
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            nekoland_shell::ui::Density::Comfortable,
            theme,
            child,
            paint,
        );
        assert!(
            clicked.actions.contains(&UiAction::Consume),
            "nested button was covered by its card: {:?}",
            clicked.actions
        );
        assert!(
            !clicked.actions.contains(&UiAction::DismissBanner),
            "nested button also clicked the card: {:?}",
            clicked.actions
        );
        let blank = egui::Pos2::new(card.rect.left() + 2.0, card.rect.center().y);
        let blank_widget = Widget {
            action: UiAction::DismissBanner,
            action_label: "blank",
            text: String::new(),
            rect: egui::Rect::from_center_size(blank, Vec2::splat(1.0)),
            icon_rect: None,
        };
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            nekoland_shell::ui::Density::Comfortable,
            theme,
            &blank_widget,
            paint,
        );
        assert!(
            clicked.actions.contains(&UiAction::DismissBanner),
            "card blank area did not click: {:?}",
            clicked.actions
        );
    }

    #[test]
    fn sides_row_truncates_left_text_before_the_right_content() {
        let theme = Theme::resolve(&Default::default(), true);
        let constraint = Vec2::new(260.0, 80.0);
        let (out, full) = run_ui_frame_full(
            constraint,
            nekoland_shell::ui::Density::Comfortable,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                let (left, right) = sides_row(
                    ui,
                    44.0,
                    8.0,
                    |ui| {
                        ui.add(egui::Label::new("左侧非常非常长的文本".repeat(8)).truncate());
                    },
                    |ui| {
                        ui.add(egui::Label::new("右侧"));
                    },
                );
                let _ = (left, right);
                out.content_rect = ui.min_rect();
            },
        );
        assert_layout_invariants(&out, constraint);
        assert_no_overlap(&out.widgets.iter().collect::<Vec<_>>());
        assert_idle_no_repaint(&full, test_viewport());
    }

    #[test]
    fn disabled_pill_slider_does_not_change_or_repaint() {
        let theme = Theme::resolve(&Default::default(), true);
        let constraint = Vec2::new(240.0, 80.0);
        let (out, full) = run_ui_frame_full(
            constraint,
            nekoland_shell::ui::Density::Comfortable,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                pill_slider(
                    ui,
                    out,
                    theme,
                    SliderSpec {
                        label: "亮度",
                        value: 0.4,
                        available: false,
                        kind: SliderKind::Brightness,
                        action_label: "disabled-slider",
                    },
                );
                out.content_rect = ui.min_rect();
            },
        );
        assert_layout_invariants(&out, constraint);
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action_label == "disabled-slider")
        );
        let slider = out
            .widgets
            .iter()
            .find(|widget| widget.action_label == "disabled-slider")
            .unwrap();
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            nekoland_shell::ui::Density::Comfortable,
            theme,
            slider,
            |ui, _icons, out| {
                pill_slider(
                    ui,
                    out,
                    theme,
                    SliderSpec {
                        label: "亮度",
                        value: 0.4,
                        available: false,
                        kind: SliderKind::Brightness,
                        action_label: "disabled-slider",
                    },
                );
                out.content_rect = ui.min_rect();
            },
        );
        assert!(
            !clicked
                .actions
                .iter()
                .any(|action| matches!(action, UiAction::SetBrightness(_)),),
            "disabled slider emitted an action: {:?}",
            clicked.actions
        );
        assert_idle_no_repaint(&full, test_viewport());
    }
}
