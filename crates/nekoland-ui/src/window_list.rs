use egui::{
    Align, Align2, CornerRadius, FontId, Id, Key, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2,
};
use nekoland_shell::{UiAction, ui::Density};

use crate::{HashF32, HashRect, Metrics, Theme, Widget, touch_target};

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct WindowListEntry {
    pub window: nekoland_shell::bevy_ecs::prelude::Entity,
    pub rect: HashRect,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct WindowListView {
    pub width: HashF32,
    pub height: HashF32,
    pub density: Density,
    pub entries: Vec<WindowListEntry>,
    pub touchscreen: bool,
}

pub fn paint_window_list(
    ui: &mut Ui,
    view: &WindowListView,
    density: Density,
    theme: Theme,
    out: &mut crate::UiOutput,
) {
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        out.actions.push(UiAction::CloseWindowList);
    }
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width.0, view.height.0));
    ui.painter().rect_filled(
        panel,
        CornerRadius::ZERO,
        egui::Color32::from_black_alpha(115),
    );
    let backdrop = ui.interact(panel, Id::unique("window-list-backdrop"), Sense::click());
    out.register(Widget {
        action: UiAction::CloseWindowList,
        action_label: "window-list.backdrop",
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
        out.register(Widget {
            action: UiAction::OpenLaunchpad,
            action_label: "window-list.open-launchpad",
            text: "打开 Launchpad".to_owned(),
            rect: open,
            icon_rect: None,
        });
        if response.clicked() {
            out.actions.push(UiAction::OpenLaunchpad);
        }
        if backdrop.clicked()
            && !ui.input(|input| {
                input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| open.contains(position))
            })
        {
            out.actions.push(UiAction::CloseWindowList);
        }
        return;
    }
    for entry in &view.entries {
        let entry_rect = entry.rect.0;
        let response = ui.interact(
            entry_rect,
            Id::unique(("window-list-card", entry.window)),
            Sense::click_and_drag(),
        );
        if response.hovered() {
            ui.painter().rect_stroke(
                entry_rect.expand(2.0),
                CornerRadius::same(14),
                Stroke::new(1.0, theme.outline),
                StrokeKind::Outside,
            );
        }
        let title_rect = Rect::from_min_max(
            Pos2::new(entry_rect.left() + 8.0, entry_rect.bottom() + 4.0),
            Pos2::new(
                entry_rect.right() - 8.0,
                (entry_rect.bottom() + 4.0 + metrics.bar_font * 1.6).min(panel.bottom()),
            ),
        );
        ui.scope_builder(UiBuilder::new().max_rect(title_rect), |ui| {
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&entry.title)
                            .color(theme.text)
                            .font(FontId::proportional(metrics.bar_font)),
                    )
                    .truncate(),
                );
            });
        });
        if view.touchscreen || response.hovered() {
            let close = Rect::from_center_size(
                Pos2::new(entry_rect.right() - 14.0, entry_rect.top() + 14.0),
                Vec2::splat(24.0),
            );
            let close_hit = touch_target(close, metrics.control_height, entry_rect);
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
            out.register(Widget {
                action: UiAction::CloseWindow(entry.window),
                action_label: "window-list.close",
                text: "关闭".to_owned(),
                rect: close_hit,
                icon_rect: None,
            });
            if close_response.clicked() {
                out.actions.push(UiAction::CloseWindow(entry.window));
            }
        }
        out.register(Widget {
            action: UiAction::OpenWindow(entry.window),
            action_label: "window-list.focus",
            text: entry.title.clone(),
            rect: entry_rect,
            icon_rect: None,
        });
        if response.clicked() {
            out.actions.push(UiAction::OpenWindow(entry.window));
        }
    }
    if backdrop.clicked()
        && !ui.input(|input| {
            input.pointer.interact_pos().is_some_and(|position| {
                view.entries
                    .iter()
                    .any(|entry| entry.rect.0.contains(position))
            })
        })
    {
        out.actions.push(UiAction::CloseWindowList);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{assert_layout_invariants, run_ui_frame_full};
    use nekoland_shell::bevy_ecs::prelude::Entity;

    #[test]
    fn empty_window_list_registers_the_launchpad_button() {
        let view = WindowListView {
            width: HashF32(800.0),
            height: HashF32(600.0),
            density: Density::Comfortable,
            entries: Vec::new(),
            touchscreen: true,
        };
        let (widgets, _) = crate::run_ui_frame(800.0, 600.0, |ui, widgets, clicked| {
            let mut out = crate::UiOutput::default();
            paint_window_list(
                ui,
                &view,
                view.density,
                Theme::resolve(&Default::default(), true),
                &mut out,
            );
            widgets.extend(out.widgets);
            clicked.extend(out.actions);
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
            width: HashF32(800.0),
            height: HashF32(600.0),
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window,
                rect: HashRect(Rect::from_min_size(
                    Pos2::new(60.0, 60.0),
                    Vec2::new(220.0, 150.0),
                )),
                title: "Editor".to_owned(),
            }],
            touchscreen: true,
        };
        let (widgets, _) = crate::run_ui_frame(800.0, 600.0, |ui, widgets, clicked| {
            let mut out = crate::UiOutput::default();
            paint_window_list(
                ui,
                &view,
                view.density,
                Theme::resolve(&Default::default(), true),
                &mut out,
            );
            widgets.extend(out.widgets);
            clicked.extend(out.actions);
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
            width: HashF32(800.0),
            height: HashF32(600.0),
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window: Entity::PLACEHOLDER,
                rect: HashRect(Rect::from_min_size(
                    Pos2::new(60.0, 60.0),
                    Vec2::new(220.0, 150.0),
                )),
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
                    Vec2::new(view.width.0, view.height.0),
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
            let mut ui_out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_window_list(
                    ui,
                    &view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut ui_out,
                );
            });
            clicks.extend(ui_out.actions.clone());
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
            width: HashF32(800.0),
            height: HashF32(600.0),
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window,
                rect: HashRect(card),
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
            width: HashF32(800.0),
            height: HashF32(600.0),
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

    #[test]
    fn long_cjk_titles_are_truncated_by_real_text_width() {
        let window = Entity::from_bits(7);
        let card = Rect::from_min_size(Pos2::new(60.0, 60.0), Vec2::new(220.0, 150.0));
        let view = WindowListView {
            width: HashF32(800.0),
            height: HashF32(600.0),
            density: Density::Comfortable,
            entries: vec![WindowListEntry {
                window,
                rect: HashRect(card),
                title: "这是一段非常非常长的中文窗口标题，用来验证真实字宽截断而不是按字符数盲截"
                    .repeat(3),
            }],
            touchscreen: false,
        };
        let theme = Theme::resolve(&Default::default(), true);
        let constraint = Vec2::new(view.width.0, view.height.0);
        let (out, _) = run_ui_frame_full(
            constraint,
            view.density,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                paint_window_list(ui, &view, view.density, theme, out);
            },
        );
        assert_layout_invariants(&out, constraint);
        assert!(
            out.widgets
                .iter()
                .all(|widget| widget.rect.max.x <= view.width.0 + 0.5),
            "long title escaped the window list"
        );
        assert!(
            out.widgets
                .iter()
                .filter(|widget| widget.action_label == "window-list.close")
                .count()
                == 0,
            "a non-touch output showed close buttons without hover"
        );
        let hovered = WindowListView {
            touchscreen: true,
            ..view
        };
        let (out, _) = run_ui_frame_full(
            constraint,
            hovered.density,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                paint_window_list(ui, &hovered, hovered.density, theme, out);
            },
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action_label == "window-list.close"),
            "a touch output hid the close button"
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
                    Vec2::new(view.width.0, view.height.0),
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
            let mut out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_window_list(
                    ui,
                    view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut out,
                );
            });
            clicks.extend(out.actions.clone());
            output.drop_without_applying_deltas();
        }
        clicks
    }
}
