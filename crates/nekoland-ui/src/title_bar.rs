use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::{UiAction, bevy_ecs::entity::Entity, ui::Density};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct TitleBarView {
    pub window: Entity,
    pub width: f32,
    pub height: f32,
    pub title: String,
    pub focused: bool,
    pub maximized: bool,
}

impl Hash for TitleBarView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.title.hash(state);
        self.focused.hash(state);
        self.maximized.hash(state);
    }
}

pub fn paint_title_bar(
    ui: &mut Ui,
    view: &TitleBarView,
    _density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let metrics = Metrics::of(_density);
    let bar = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    let fill = if view.focused {
        theme.surface_2
    } else {
        theme.surface_1
    };
    ui.painter().rect_filled(
        bar,
        CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        },
        fill,
    );
    ui.painter().rect_stroke(
        bar,
        CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        },
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );

    let title_rect = Rect::from_min_max(
        Pos2::new(12.0, 0.0),
        Pos2::new((view.width - 106.0).max(12.0), view.height),
    );
    let response = ui.interact(
        title_rect,
        Id::unique("title-bar-drag"),
        Sense::click_and_drag(),
    );
    ui.painter().text(
        Pos2::new(title_rect.left(), bar.center().y),
        Align2::LEFT_CENTER,
        &view.title,
        FontId::proportional(metrics.bar_font),
        if view.focused {
            theme.text
        } else {
            theme.text_2
        },
    );
    widgets.push(Widget {
        action: UiAction::FocusWindow(view.window),
        action_label: "title-bar".to_owned(),
        text: view.title.clone(),
        rect: title_rect,
    });
    let _ = response;

    let button_size = (view.height - 8.0).max(16.0);
    let close = Rect::from_min_size(
        Pos2::new(view.width - button_size - 8.0, 4.0),
        Vec2::splat(button_size),
    );
    let maximize = Rect::from_min_size(
        Pos2::new(close.left() - button_size - 4.0, 4.0),
        Vec2::splat(button_size),
    );
    paint_button(
        ui,
        close,
        "×",
        UiAction::CloseWindow(view.window),
        widgets,
        clicked,
        theme,
    );
    paint_button(
        ui,
        maximize,
        if view.maximized { "▢" } else { "□" },
        UiAction::MaximizeWindow(view.window),
        widgets,
        clicked,
        theme,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    action: UiAction,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    theme: Theme,
) {
    let response = ui.interact(rect, Id::unique(("title-bar", label)), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme.surface_3);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        theme.text,
    );
    widgets.push(Widget {
        action: action.clone(),
        action_label: "title-bar.button".to_owned(),
        text: label.to_owned(),
        rect,
    });
    if response.clicked() {
        clicked.push(action);
    }
}
