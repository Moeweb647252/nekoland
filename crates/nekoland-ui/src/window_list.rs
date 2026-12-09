use std::hash::{Hash, Hasher};

use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{UiAction, ui::Density};

use crate::{Metrics, Theme, Widget, touch_target};

#[derive(Debug, Clone, PartialEq)]
pub struct WindowListEntry {
    pub window: nekoland_shell::bevy_ecs::prelude::Entity,
    pub rect: Rect,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowListView {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub entries: Vec<WindowListEntry>,
    pub touchscreen: bool,
}

impl Hash for WindowListView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
        self.entries.hash(state);
        self.touchscreen.hash(state);
    }
}

impl Hash for WindowListEntry {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.rect.min.x.to_bits().hash(state);
        self.rect.min.y.to_bits().hash(state);
        self.rect.max.x.to_bits().hash(state);
        self.rect.max.y.to_bits().hash(state);
        self.title.hash(state);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_window_list(
    ui: &mut Ui,
    view: &WindowListView,
    density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseWindowList);
    }
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    ui.painter().rect_filled(
        panel,
        CornerRadius::ZERO,
        egui::Color32::from_black_alpha(115),
    );
    let backdrop = ui.interact(panel, Id::unique("window-list-backdrop"), Sense::click());
    widgets.push(Widget {
        action: UiAction::CloseWindowList,
        action_label: "window-list.backdrop".to_owned(),
        text: String::new(),
        rect: panel,
        icon_rect: None,
    });
    if view.entries.is_empty() {
        ui.painter().text(
            panel.center() - Vec2::new(0.0, 20.0),
            Align2::CENTER_CENTER,
            "没有打开的窗口",
            FontId::proportional(metrics.bar_font + 5.0),
            theme.text_2,
        );
        let open = Rect::from_center_size(
            panel.center() + Vec2::new(0.0, 28.0),
            Vec2::new(148.0, 40.0),
        );
        let response = ui.interact(open, Id::unique("window-list-open"), Sense::click());
        ui.painter()
            .rect_filled(open, CornerRadius::same(10), theme.accent);
        ui.painter().text(
            open.center(),
            Align2::CENTER_CENTER,
            "打开 Launchpad",
            FontId::proportional(metrics.bar_font),
            theme.contrast_text(),
        );
        widgets.push(Widget {
            action: UiAction::OpenLaunchpad,
            action_label: "window-list.open-launchpad".to_owned(),
            text: "打开 Launchpad".to_owned(),
            rect: open,
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(UiAction::OpenLaunchpad);
        }
        if backdrop.clicked()
            && !ui.input(|input| {
                input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| open.contains(position))
            })
        {
            clicked.push(UiAction::CloseWindowList);
        }
        return;
    }
    for entry in &view.entries {
        let response = ui.interact(
            entry.rect,
            Id::unique(("window-list-card", entry.window)),
            Sense::click_and_drag(),
        );
        if response.hovered() {
            ui.painter().rect_stroke(
                entry.rect.expand(2.0),
                CornerRadius::same(14),
                Stroke::new(1.0, theme.outline),
                StrokeKind::Outside,
            );
        }
        let title_y = entry.rect.bottom() + 7.0;
        ui.painter().text(
            Pos2::new(entry.rect.center().x, title_y),
            Align2::CENTER_TOP,
            truncate(&entry.title, 46),
            FontId::proportional(metrics.bar_font),
            theme.text,
        );
        if view.touchscreen || response.hovered() {
            let close = Rect::from_center_size(
                Pos2::new(entry.rect.right() - 14.0, entry.rect.top() + 14.0),
                Vec2::splat(24.0),
            );
            let close_hit = touch_target(close, metrics.control_height, entry.rect);
            let close_response = ui.interact(
                close_hit,
                Id::unique(("window-list-close", entry.window)),
                Sense::click(),
            );
            ui.painter()
                .circle_filled(close.center(), 12.0, egui::Color32::from_black_alpha(150));
            ui.painter().text(
                close.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(metrics.bar_font + 5.0),
                theme.text,
            );
            widgets.push(Widget {
                action: UiAction::CloseWindow(entry.window),
                action_label: "window-list.close".to_owned(),
                text: "关闭".to_owned(),
                rect: close,
                icon_rect: None,
            });
            if close_response.clicked() {
                clicked.push(UiAction::CloseWindow(entry.window));
            }
        }
        widgets.push(Widget {
            action: UiAction::OpenWindow(entry.window),
            action_label: "window-list.focus".to_owned(),
            text: entry.title.clone(),
            rect: entry.rect,
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(UiAction::OpenWindow(entry.window));
        }
    }
    if backdrop.clicked()
        && !ui.input(|input| {
            input.pointer.interact_pos().is_some_and(|position| {
                view.entries
                    .iter()
                    .any(|entry| entry.rect.contains(position))
            })
        })
    {
        clicked.push(UiAction::CloseWindowList);
    }
}

fn truncate(input: &str, limit: usize) -> String {
    let mut chars = input.chars();
    let prefix: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::bevy_ecs::prelude::Entity;

    #[test]
    fn empty_window_list_registers_the_launchpad_button() {
        let view = WindowListView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            entries: Vec::new(),
            touchscreen: true,
        };
        let (widgets, _) = crate::run_ui_frame(800.0, 600.0, |ui, widgets, clicked| {
            paint_window_list(
                ui,
                &view,
                view.density,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        assert!(widgets.iter().any(|widget| {
            widget.action == UiAction::OpenLaunchpad
                && widget.action_label == "window-list.open-launchpad"
        }));
    }

    #[test]
    fn window_cards_register_close_and_focus_actions() {
        let window = Entity::PLACEHOLDER;
        let view = WindowListView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window,
                rect: Rect::from_min_size(Pos2::new(60.0, 60.0), Vec2::new(220.0, 150.0)),
                title: "Editor".to_owned(),
            }],
            touchscreen: true,
        };
        let (widgets, _) = crate::run_ui_frame(800.0, 600.0, |ui, widgets, clicked| {
            paint_window_list(
                ui,
                &view,
                view.density,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        assert!(
            widgets
                .iter()
                .any(|widget| { widget.action == UiAction::OpenWindow(window) })
        );
        assert!(
            widgets
                .iter()
                .any(|widget| { widget.action == UiAction::CloseWindow(window) })
        );
        assert!(
            widgets
                .iter()
                .all(|widget| widget.rect.max.x <= 800.0 && widget.rect.max.y <= 600.0),
            "window list controls escaped the surface: {widgets:?}"
        );
    }

    #[test]
    fn clicking_empty_space_closes_the_window_list() {
        let view = WindowListView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window: Entity::PLACEHOLDER,
                rect: Rect::from_min_size(Pos2::new(60.0, 60.0), Vec2::new(220.0, 150.0)),
                title: "Editor".to_owned(),
            }],
            touchscreen: true,
        };
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("window-list-backdrop-test");
        let point = Pos2::new(700.0, 500.0);
        let mut clicks = Vec::new();
        for frame in 0..3 {
            let events = if frame == 0 {
                Vec::new()
            } else if frame == 1 {
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ]
            } else {
                vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }]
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
                paint_window_list(
                    ui,
                    &view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicks,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicks.contains(&UiAction::CloseWindowList),
            "empty-space click did not close the window list: {clicks:?}"
        );
    }

    #[test]
    fn clicking_a_card_opens_it_without_also_closing_the_list() {
        let window = Entity::PLACEHOLDER;
        let card = Rect::from_min_size(Pos2::new(60.0, 60.0), Vec2::new(220.0, 150.0));
        let view = WindowListView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window,
                rect: card,
                title: "Editor".to_owned(),
            }],
            touchscreen: true,
        };
        let clicks = click_window_list(&view, "window-list-card-test", card.center());
        assert!(
            clicks.contains(&UiAction::OpenWindow(window)),
            "card click did not open the window: {clicks:?}"
        );
        assert!(
            !clicks.contains(&UiAction::CloseWindowList),
            "card click also closed the window list: {clicks:?}"
        );
    }

    #[test]
    fn clicking_the_empty_list_launchpad_button_does_not_close_first() {
        let view = WindowListView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            entries: Vec::new(),
            touchscreen: true,
        };
        let button = Rect::from_center_size(Pos2::new(400.0, 328.0), Vec2::new(148.0, 40.0));
        let clicks = click_window_list(&view, "window-list-launchpad-test", button.center());
        assert!(
            clicks.contains(&UiAction::OpenLaunchpad),
            "Launchpad button did not fire: {clicks:?}"
        );
        assert!(
            !clicks.contains(&UiAction::CloseWindowList),
            "Launchpad button also closed the window list: {clicks:?}"
        );
    }

    fn click_window_list(view: &WindowListView, viewport_name: &str, point: Pos2) -> Vec<UiAction> {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of(viewport_name);
        let mut clicks = Vec::new();
        for frame in 0..3 {
            let events = match frame {
                0 => Vec::new(),
                1 => vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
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
                paint_window_list(
                    ui,
                    view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicks,
                );
            });
            output.drop_without_applying_deltas();
        }
        clicks
    }
}
