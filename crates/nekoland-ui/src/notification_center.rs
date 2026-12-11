//! Notification center (07 §7.2, R-UI-8).

use egui::{Layout, ScrollArea, Sense, Ui, UiBuilder};
use nekoland_shell::{UiAction, system::Notification, ui::Density};

use crate::{
    Theme, UiOutput, Widget,
    widgets::{card_frame, clickable_card, panel_frame, sides_row},
};

pub const NOTIFICATION_CENTER_WIDTH: f32 = 360.0;

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct NotificationCenterState {
    pub density: Density,
    pub items: Vec<Notification>,
    pub do_not_disturb: bool,
    pub calendar: Option<CalendarView>,
    pub expanded_app: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CalendarView {
    pub year: i16,
    pub month: i8,
    pub day: i8,
    pub first_weekday: i8,
    pub days: i8,
}

pub fn paint_notification_center(
    ui: &mut Ui,
    state: &NotificationCenterState,
    theme: Theme,
    out: &mut UiOutput,
) {
    let metrics = crate::Metrics::of(state.density);
    let padding = metrics.panel_padding;
    let viewport = ui.max_rect();
    panel_frame(ui, theme, 14, padding, |ui| {
        sides_row(
            ui,
            ui.spacing().interact_size.y,
            ui.spacing().item_spacing.x,
            |ui| {
                ui.add(egui::Label::new(
                    egui::RichText::new("通知").strong().color(theme.text),
                ));
            },
            |ui| {
                if !state.items.is_empty() {
                    let clear = ui.add(
                        egui::Button::new(egui::RichText::new("清除全部").color(theme.text_2))
                            .frame(false),
                    );
                    if clear.clicked() {
                        out.actions.push(UiAction::ClearNotifications);
                    }
                    out.register(Widget {
                        action: UiAction::ClearNotifications,
                        action_label: "notification-center.clear",
                        text: "清除全部".to_owned(),
                        rect: clear.rect,
                        icon_rect: None,
                    });
                }
            },
        );
        let dnd_label = if state.do_not_disturb {
            "勿扰模式：开"
        } else {
            "勿扰模式：关"
        };
        let dnd = ui.add(
            egui::Button::new(
                egui::RichText::new(dnd_label).color(if state.do_not_disturb {
                    theme.accent
                } else {
                    theme.text_2
                }),
            )
            .fill(theme.surface_2)
            .corner_radius(egui::CornerRadius::same(8)),
        );
        if dnd.clicked() {
            out.actions.push(UiAction::ToggleDoNotDisturb);
        }
        out.register(Widget {
            action: UiAction::ToggleDoNotDisturb,
            action_label: "notification-center.dnd",
            text: "勿扰模式".to_owned(),
            rect: dnd.rect,
            icon_rect: None,
        });

        let calendar_height = if state.calendar.is_some() {
            calendar_size(state.density).y
        } else {
            0.0
        };
        let available = (ui.available_height() - calendar_height).max(0.0);
        if state.items.is_empty() {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), available),
                Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.label(egui::RichText::new("没有通知").color(theme.text_3));
                },
            );
        } else {
            ui.allocate_ui(egui::vec2(ui.available_width(), available), |ui| {
                ScrollArea::vertical()
                    .max_height(available)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        paint_cards(ui, state, theme, out);
                    });
            });
        }
        if state.calendar.is_some() {
            ui.add_space(8.0);
            paint_calendar(ui, state, theme, out);
        }
    });
    out.content_rect = viewport;
}

pub fn notification_center_content_size(density: Density, calendar: bool) -> egui::Vec2 {
    let metrics = crate::Metrics::of(density);
    egui::vec2(
        NOTIFICATION_CENTER_WIDTH,
        metrics.panel_padding * 2.0
            + metrics.control_height * 2.0
            + if calendar {
                calendar_size(density).y + 8.0
            } else {
                0.0
            }
            + 120.0,
    )
}

pub fn calendar_size(density: Density) -> egui::Vec2 {
    let metrics = crate::Metrics::of(density);
    egui::vec2(
        NOTIFICATION_CENTER_WIDTH,
        metrics.control_height + 6.0 * metrics.control_height + 8.0,
    )
}

fn paint_cards(ui: &mut Ui, state: &NotificationCenterState, theme: Theme, out: &mut UiOutput) {
    let mut groups: Vec<(String, Vec<&Notification>)> = Vec::new();
    for notification in &state.items {
        if let Some((_, group)) = groups
            .iter_mut()
            .find(|(app, _)| app == &notification.app_name)
        {
            group.push(notification);
        } else {
            groups.push((notification.app_name.clone(), vec![notification]));
        }
    }
    for (app, group) in groups {
        let collapsed = group.len() > 1 && state.expanded_app.as_deref() != Some(app.as_str());
        if collapsed {
            let latest = group.last().expect("notification group is non-empty");
            let action = UiAction::ToggleNotificationGroup(app.clone());
            let summary = latest.summary.clone();
            card_frame(ui, theme, 8.0, |ui| {
                let card = clickable_card(
                    ui,
                    ("notification-stack", app.clone()),
                    Sense::click(),
                    |ui| {
                        sides_row(
                            ui,
                            ui.spacing().interact_size.y,
                            8.0,
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("{app} · {summary}"))
                                            .color(theme.text),
                                    )
                                    .truncate(),
                                );
                            },
                            |ui| {
                                ui.label(
                                    egui::RichText::new(group.len().to_string())
                                        .small()
                                        .color(theme.text_2),
                                );
                            },
                        )
                    },
                );
                if card.response.clicked() {
                    out.actions.push(action.clone());
                }
                out.register(Widget {
                    action,
                    action_label: "notification-center.expand",
                    text: app.clone(),
                    rect: card.response.rect,
                    icon_rect: None,
                });
            });
            ui.add_space(ui.spacing().item_spacing.y);
        } else {
            for notification in group {
                paint_notification_card(ui, notification, theme, out);
                ui.add_space(ui.spacing().item_spacing.y);
            }
        }
    }
}

fn paint_notification_card(
    ui: &mut Ui,
    notification: &Notification,
    theme: Theme,
    out: &mut UiOutput,
) {
    card_frame(ui, theme, 8.0, |ui| {
        let close_action = UiAction::ClearNotification(notification.id);
        let (_, _close_response) = sides_row(
            ui,
            ui.spacing().interact_size.y,
            8.0,
            |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&notification.app_name)
                            .small()
                            .color(theme.text_2),
                    )
                    .truncate(),
                );
            },
            |ui| {
                let close = ui.add(
                    egui::Button::new(egui::RichText::new("×").color(theme.text_2)).frame(false),
                );
                if close.clicked() {
                    out.actions.push(close_action.clone());
                }
                out.register(Widget {
                    action: close_action.clone(),
                    action_label: "notification-center.close",
                    text: "关闭".to_owned(),
                    rect: close.rect,
                    icon_rect: None,
                });
            },
        );
        let body_id = egui::Id::unique(("notification-card", notification.id));
        let card = ui.scope_builder(
            UiBuilder::new().id_salt(body_id).sense(Sense::click()),
            |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(&notification.summary).color(theme.text))
                        .truncate(),
                );
                if !notification.body.is_empty() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&notification.body).color(theme.text_2),
                        )
                        .wrap(),
                    );
                }
                ui.min_rect()
            },
        );
        if card.response.clicked() {
            out.actions
                .push(UiAction::NotificationDefault(notification.id));
        }
        out.register(Widget {
            action: UiAction::NotificationDefault(notification.id),
            action_label: "notification-center.card",
            text: notification.summary.clone(),
            rect: card.inner,
            icon_rect: None,
        });
    });
}

fn paint_calendar(ui: &mut Ui, state: &NotificationCenterState, theme: Theme, out: &mut UiOutput) {
    let Some(calendar) = state.calendar else {
        return;
    };
    let metrics = crate::Metrics::of(state.density);
    let (previous, next) = sides_row(
        ui,
        ui.spacing().interact_size.y,
        8.0,
        |ui| {
            let previous = ui.add(egui::Button::new("‹").frame(false).fill(theme.surface_3));
            (previous.rect, previous.clicked())
        },
        |ui| {
            let next = ui.add(egui::Button::new("›").frame(false).fill(theme.surface_3));
            (next.rect, next.clicked())
        },
    );
    if previous.1 {
        out.actions.push(UiAction::CalendarPrevious);
    }
    out.register(Widget {
        action: UiAction::CalendarPrevious,
        action_label: "notification-center.calendar-previous",
        text: "上个月".to_owned(),
        rect: previous.0,
        icon_rect: None,
    });
    if next.1 {
        out.actions.push(UiAction::CalendarNext);
    }
    out.register(Widget {
        action: UiAction::CalendarNext,
        action_label: "notification-center.calendar-next",
        text: "下个月".to_owned(),
        rect: next.0,
        icon_rect: None,
    });
    let _ = (previous, next);
    ui.label(
        egui::RichText::new(format!("{} 年 {} 月", calendar.year, calendar.month))
            .strong()
            .color(theme.text),
    );
    let week = ["一", "二", "三", "四", "五", "六", "日"];
    let cell = (ui.available_width() - metrics.panel_padding) / 7.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for label in week {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(cell, metrics.bar_font * 1.4), Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(metrics.bar_font - 3.0),
                theme.text_3,
            );
        }
    });
    let first = calendar.first_weekday.clamp(0, 6) as u32;
    let days = calendar.days.clamp(1, 31) as u32;
    let mut day = 1;
    for row in 0..6 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for column in 0..7 {
                let cell_index = row * 7 + column;
                let (rect, _) = ui
                    .allocate_exact_size(egui::vec2(cell, metrics.bar_font * 1.8), Sense::hover());
                if cell_index >= first && day <= days {
                    let today = day == calendar.day as u32;
                    if today {
                        ui.painter().circle_filled(
                            rect.center(),
                            rect.height() * 0.45,
                            theme.accent,
                        );
                    }
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        day.to_string(),
                        egui::FontId::proportional(metrics.bar_font - 2.0),
                        if today {
                            theme.contrast_text()
                        } else {
                            theme.text_2
                        },
                    );
                    day += 1;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{
        assert_idle_no_repaint, assert_layout_invariants, click_widget, run_ui_frame_full,
        test_viewport,
    };

    fn notification(id: u32, app_name: &str) -> Notification {
        Notification {
            id,
            app_name: app_name.to_owned(),
            summary: format!("Summary {id}"),
            body: "Body".to_owned(),
            urgency: 1,
            actions: Vec::new(),
            received: std::time::Duration::ZERO,
        }
    }

    fn state(items: Vec<Notification>) -> NotificationCenterState {
        NotificationCenterState {
            density: Density::Comfortable,
            items,
            do_not_disturb: false,
            calendar: Some(CalendarView {
                year: 2026,
                month: 12,
                day: 8,
                first_weekday: 1,
                days: 31,
            }),
            expanded_app: None,
        }
    }

    #[test]
    fn empty_state_and_groups_fit_and_stay_idle() {
        let theme = Theme::resolve(&Default::default(), true);
        for density in [Density::Compact, Density::Comfortable] {
            let mut state = state(Vec::new());
            state.density = density;
            let constraint = egui::vec2(NOTIFICATION_CENTER_WIDTH, 748.0);
            let (out, full) =
                run_ui_frame_full(constraint, density, theme, Vec::new(), |ui, _icons, out| {
                    paint_notification_center(ui, &state, theme, out)
                });
            assert_layout_invariants(&out, constraint);
            assert_idle_no_repaint(&full, test_viewport());
        }
    }

    #[test]
    fn twenty_notifications_scroll_without_covering_the_calendar() {
        let theme = Theme::resolve(&Default::default(), true);
        let mut state = state(
            (0..20)
                .map(|id| notification(id, if id % 2 == 0 { "Mail" } else { "Chat" }))
                .collect(),
        );
        let constraint = egui::vec2(
            NOTIFICATION_CENTER_WIDTH,
            notification_center_content_size(state.density, true).y,
        );
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_notification_center(ui, &state, theme, out),
        );
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, constraint).expand(0.5);
        assert!(
            out.content_rect.is_positive() && bounds.contains_rect(out.content_rect),
            "content_rect {:?} is outside constraint {bounds:?}",
            out.content_rect
        );
        for widget in out.widgets.iter().filter(|widget| {
            widget.action_label != "notification-center.card"
                && widget.action_label != "notification-center.expand"
        }) {
            assert!(
                bounds.contains_rect(widget.rect),
                "widget {:?} is outside constraint {bounds:?}",
                widget
            );
        }
        let calendar_prev = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::CalendarPrevious)
            .expect("calendar previous");
        assert!(
            out.widgets
                .iter()
                .filter(|widget| {
                    widget.action_label == "notification-center.card"
                        && bounds.contains_rect(widget.rect)
                })
                .all(|widget| widget.rect.bottom() <= calendar_prev.rect.top()),
            "cards overlapped the calendar"
        );
        let stacked = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::ToggleNotificationGroup("Mail".to_owned()))
            .expect("collapsed Mail group");
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            state.density,
            theme,
            stacked,
            |ui, _icons, out| paint_notification_center(ui, &state, theme, out),
        );
        assert!(
            clicked
                .actions
                .contains(&UiAction::ToggleNotificationGroup("Mail".to_owned())),
            "stacked group click did not toggle the group: {:?}",
            clicked.actions
        );
        state.expanded_app = Some("Mail".to_owned());
        let (expanded, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_notification_center(ui, &state, theme, out),
        );
        assert!(
            bounds.contains_rect(expanded.content_rect),
            "expanded content_rect {:?} is outside constraint {bounds:?}",
            expanded.content_rect
        );
        assert!(
            expanded
                .widgets
                .iter()
                .filter(|widget| widget.action_label == "notification-center.card")
                .count()
                >= 10,
            "expanded group did not reveal its cards"
        );
        let previous = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::CalendarPrevious)
            .expect("calendar previous");
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            state.density,
            theme,
            previous,
            |ui, _icons, out| paint_notification_center(ui, &state, theme, out),
        );
        assert!(
            clicked.actions.contains(&UiAction::CalendarPrevious),
            "calendar previous click did not switch month: {:?}",
            clicked.actions
        );
    }
}
