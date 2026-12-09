use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::{
    UiAction,
    bevy_ecs::entity::Entity,
    ui::{Density, title_bar_button_rects, title_bar_icon_rect},
};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct TitleBarView {
    pub window: Entity,
    pub width: f32,
    pub height: f32,
    pub title: String,
    pub icon: Option<String>,
    pub icon_path: Option<std::path::PathBuf>,
    pub focused: bool,
    pub maximized: bool,
}

impl Hash for TitleBarView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.title.hash(state);
        self.icon.hash(state);
        self.icon_path.hash(state);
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

    let icon_rect = title_bar_icon_rect(view.height);
    let icon_rect = Rect::from_min_size(
        Pos2::new(icon_rect.x as f32, icon_rect.y as f32),
        Vec2::new(icon_rect.width as f32, icon_rect.height as f32),
    );
    if let Some(icon) = &view.icon {
        paint_icon_rect(ui, icon_rect, icon, theme, view.focused);
    }
    let buttons = title_bar_button_rects(view.width, view.height, _density);
    let title_left = if view.icon.is_some() {
        icon_rect.right() + 6.0
    } else {
        12.0
    };
    let title_right = (buttons.maximize_hit.x as f32 - 6.0).max(title_left + 1.0);
    let title_rect = Rect::from_min_max(
        Pos2::new(title_left, 0.0),
        Pos2::new(title_right.min(view.width), view.height),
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
        icon_rect: None,
    });
    let _ = response;

    let rect = |rect: nekoland_shell::geometry::Rect| {
        Rect::from_min_size(
            Pos2::new(rect.x as f32, rect.y as f32),
            Vec2::new(rect.width as f32, rect.height as f32),
        )
    };
    let close = rect(buttons.close_visual);
    let maximize = rect(buttons.maximize_visual);
    paint_button(
        ui,
        close,
        rect(buttons.close_hit),
        "×",
        UiAction::CloseWindow(view.window),
        widgets,
        clicked,
        theme,
    );
    paint_button(
        ui,
        maximize,
        rect(buttons.maximize_hit),
        if view.maximized { "▢" } else { "□" },
        UiAction::MaximizeWindow(view.window),
        widgets,
        clicked,
        theme,
    );
}

fn paint_icon_rect(ui: &mut Ui, rect: Rect, icon: &str, theme: Theme, focused: bool) {
    let _ = icon;
    let tint = if theme.surface_1.r() > 180 {
        theme.accent
    } else {
        theme.surface_3
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), tint);
    let initial = icon
        .rsplit(['/', '.', '-', '_'])
        .find(|part| !part.is_empty())
        .and_then(|part| part.chars().next())
        .unwrap_or('A')
        .to_uppercase();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        FontId::proportional(11.0),
        if focused { theme.text } else { theme.text_2 },
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_button(
    ui: &mut Ui,
    rect: Rect,
    hit_rect: Rect,
    label: &str,
    action: UiAction,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    theme: Theme,
) {
    let response = ui.interact(hit_rect, Id::unique(("title-bar", label)), Sense::click());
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
        icon_rect: None,
    });
    if response.clicked() {
        clicked.push(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_bar_registers_drag_title_and_window_buttons() {
        let view = TitleBarView {
            window: Entity::PLACEHOLDER,
            width: 640.0,
            height: 36.0,
            title: "Editor".to_owned(),
            icon: None,
            icon_path: None,
            focused: true,
            maximized: false,
        };
        let (widgets, _) = crate::run_ui_frame(640.0, 36.0, |ui, widgets, clicked| {
            paint_title_bar(
                ui,
                &view,
                Density::Comfortable,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        assert!(
            widgets
                .iter()
                .any(|widget| { widget.action == UiAction::FocusWindow(view.window) })
        );
        assert!(
            widgets
                .iter()
                .any(|widget| { widget.action == UiAction::CloseWindow(view.window) })
        );
        assert!(
            widgets
                .iter()
                .any(|widget| { widget.action == UiAction::MaximizeWindow(view.window) })
        );
        assert!(
            widgets
                .iter()
                .all(|widget| widget.rect.max.x <= 640.0 && widget.rect.max.y <= 36.0),
            "title bar controls escaped the surface: {widgets:?}"
        );
    }

    #[test]
    fn title_bar_buttons_click_from_the_full_hit_slot() {
        let view = TitleBarView {
            window: Entity::PLACEHOLDER,
            width: 640.0,
            height: 40.0,
            title: "Editor".to_owned(),
            icon: None,
            icon_path: None,
            focused: true,
            maximized: false,
        };
        let rects = title_bar_button_rects(view.width, view.height, Density::Comfortable);
        assert_eq!(rects.close_visual.width as f32, 32.0);
        assert_eq!(rects.close_hit.width as f32, 44.0);
        assert_eq!(rects.close_hit.height as f32, 40.0);
        assert!(rects.close_hit.x < rects.close_visual.x);

        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("title-bar-hit-test");
        let point = Pos2::new(
            (rects.close_hit.x + 2.0) as f32,
            (rects.close_hit.y + rects.close_hit.height * 0.5) as f32,
        );
        let mut clicked = Vec::new();
        for frame in 0..3 {
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(point)],
                1 => vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }],
                _ => vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(view.width, view.height),
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_title_bar(
                    ui,
                    &view,
                    Density::Comfortable,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicked,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicked.contains(&UiAction::CloseWindow(view.window)),
            "the hit slot outside the visual button did not close the window: {clicked:?}"
        );
    }

    #[test]
    fn compact_title_text_uses_the_space_next_to_the_button_slots() {
        let view = TitleBarView {
            window: Entity::PLACEHOLDER,
            width: 640.0,
            height: 32.0,
            title: "Editor".to_owned(),
            icon: Some("editor".to_owned()),
            icon_path: None,
            focused: true,
            maximized: false,
        };
        let (widgets, _) = crate::run_ui_frame(640.0, 32.0, |ui, widgets, clicked| {
            paint_title_bar(
                ui,
                &view,
                Density::Compact,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        let title = widgets
            .iter()
            .find(|widget| widget.action == UiAction::FocusWindow(view.window))
            .expect("title drag target");
        let buttons = title_bar_button_rects(view.width, view.height, Density::Compact);
        assert!(
            title.rect.right() <= buttons.maximize_hit.x as f32,
            "title text overlaps the maximize hit slot: {title:?}"
        );
        assert!(
            title.rect.width() > 480.0,
            "compact title text still leaves a fixed 106 px gap: {title:?}"
        );
    }
}
