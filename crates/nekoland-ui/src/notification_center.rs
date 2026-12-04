use std::hash::{Hash, Hasher};

use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{UiAction, system::Notification, ui::Density};

use crate::{Metrics, Theme, Widget};

pub const NOTIFICATION_CENTER_WIDTH: f32 = 360.0;

#[derive(Debug, Clone, PartialEq)]
pub struct NotificationCenterState {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub items: Vec<Notification>,
    pub do_not_disturb: bool,
    pub calendar: Option<CalendarView>,
    pub expanded_app: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarView {
    pub year: i16,
    pub month: i8,
    pub day: i8,
    pub first_weekday: i8,
    pub days: i8,
}

impl Hash for CalendarView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (
            self.year,
            self.month,
            self.day,
            self.first_weekday,
            self.days,
        )
            .hash(state);
    }
}

impl Hash for NotificationCenterState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
        self.do_not_disturb.hash(state);
        self.items.hash(state);
        self.calendar.hash(state);
        self.expanded_app.hash(state);
    }
}

pub fn notification_center_height(items: usize, density: Density) -> f32 {
    let metrics = Metrics::of(density);
    let header = 48.0;
    let card = 88.0;
    (header + items.max(1) as f32 * card + 190.0 + metrics.panel_padding * 2.0).max(340.0)
}

#[allow(clippy::too_many_arguments)]
pub fn paint_notification_center(
    ui: &mut Ui,
    state: &NotificationCenterState,
    density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    track_hover: bool,
) {
    let _ = track_hover;
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseNotificationCenter);
    }
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    ui.painter()
        .rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );

    let title_pos = Pos2::new(16.0, 14.0);
    ui.painter().text(
        title_pos,
        Align2::LEFT_TOP,
        "通知",
        FontId::proportional(metrics.bar_font + 1.0),
        theme.text,
    );

    let clear = Rect::from_min_size(Pos2::new(state.width - 104.0, 8.0), Vec2::new(88.0, 32.0));
    let clear_response = ui.interact(
        clear,
        Id::unique("notification-center-clear"),
        Sense::click(),
    );
    if !state.items.is_empty() {
        ui.painter().text(
            clear.center(),
            Align2::CENTER_CENTER,
            "清除全部",
            FontId::proportional(metrics.bar_font - 1.0),
            theme.text_2,
        );
        widgets.push(Widget {
            action: UiAction::ClearNotifications,
            action_label: "notification-center.clear".to_owned(),
            text: "清除全部".to_owned(),
            rect: clear,
        });
        if clear_response.clicked() {
            clicked.push(UiAction::ClearNotifications);
        }
    }

    let dnd = Rect::from_min_size(Pos2::new(16.0, 48.0), Vec2::new(state.width - 32.0, 36.0));
    let dnd_response = ui.interact(dnd, Id::unique("notification-center-dnd"), Sense::click());
    ui.painter()
        .rect_filled(dnd, CornerRadius::same(8), theme.surface_2);
    ui.painter().text(
        Pos2::new(dnd.left() + 10.0, dnd.center().y),
        Align2::LEFT_CENTER,
        if state.do_not_disturb {
            "勿扰模式：开"
        } else {
            "勿扰模式：关"
        },
        FontId::proportional(metrics.bar_font - 2.0),
        if state.do_not_disturb {
            theme.accent
        } else {
            theme.text_2
        },
    );
    widgets.push(Widget {
        action: UiAction::ToggleDoNotDisturb,
        action_label: "notification-center.dnd".to_owned(),
        text: "勿扰模式".to_owned(),
        rect: dnd,
    });
    if dnd_response.clicked() {
        clicked.push(UiAction::ToggleDoNotDisturb);
    }

    let mut y = 96.0;
    if state.items.is_empty() {
        ui.painter().text(
            Pos2::new(state.width * 0.5, state.height * 0.5),
            Align2::CENTER_CENTER,
            "没有通知",
            FontId::proportional(metrics.bar_font),
            theme.text_3,
        );
        return;
    }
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
        if y + 80.0 > state.height {
            break;
        }
        let collapsed = group.len() > 1 && state.expanded_app.as_deref() != Some(app.as_str());
        if collapsed {
            let latest = group.last().expect("notification group is non-empty");
            let card = Rect::from_min_size(Pos2::new(16.0, y), Vec2::new(state.width - 32.0, 80.0));
            let response = ui.interact(
                card,
                Id::unique(("notification-stack", app.as_str())),
                Sense::click(),
            );
            ui.painter()
                .rect_filled(card, CornerRadius::same(12), theme.surface_2);
            ui.painter().text(
                Pos2::new(card.left() + 12.0, card.top() + 12.0),
                Align2::LEFT_TOP,
                &latest.app_name,
                FontId::proportional(metrics.bar_font - 2.0),
                theme.text_2,
            );
            ui.painter().text(
                Pos2::new(card.left() + 12.0, card.top() + 32.0),
                Align2::LEFT_TOP,
                &latest.summary,
                FontId::proportional(metrics.bar_font),
                theme.text,
            );
            ui.painter().text(
                Pos2::new(card.right() - 14.0, card.top() + 12.0),
                Align2::RIGHT_TOP,
                format!("{}", group.len()),
                FontId::proportional(metrics.bar_font - 2.0),
                theme.text_2,
            );
            widgets.push(Widget {
                action: UiAction::ToggleNotificationGroup(app.clone()),
                action_label: "notification-center.expand".to_owned(),
                text: app.clone(),
                rect: card,
            });
            if response.clicked() {
                clicked.push(UiAction::ToggleNotificationGroup(app));
            }
            y += 88.0;
        } else {
            for notification in group {
                if y + 80.0 > state.height {
                    break;
                }
                let card =
                    Rect::from_min_size(Pos2::new(16.0, y), Vec2::new(state.width - 32.0, 80.0));
                paint_notification_card(ui, notification, card, metrics, theme, widgets, clicked);
                y += 88.0;
            }
        }
    }
    paint_calendar(ui, state, theme, metrics, state.height, widgets, clicked);
}

#[allow(clippy::too_many_arguments)]
fn paint_notification_card(
    ui: &mut Ui,
    notification: &Notification,
    card: Rect,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    ui.painter()
        .rect_filled(card, CornerRadius::same(12), theme.surface_2);
    let close = Rect::from_min_size(
        Pos2::new(card.right() - 32.0, card.top() + 8.0),
        Vec2::new(24.0, 24.0),
    );
    let close_response = ui.interact(
        close,
        Id::unique(("notification-close", notification.id)),
        Sense::click(),
    );
    if close_response.clicked() {
        clicked.push(UiAction::ClearNotification(notification.id));
    }
    ui.painter().text(
        close.center(),
        Align2::CENTER_CENTER,
        "×",
        FontId::proportional(metrics.bar_font + 2.0),
        theme.text_2,
    );
    widgets.push(Widget {
        action: UiAction::ClearNotification(notification.id),
        action_label: "notification-center.close".to_owned(),
        text: "关闭".to_owned(),
        rect: close,
    });
    ui.painter().text(
        Pos2::new(card.left() + 12.0, card.top() + 12.0),
        Align2::LEFT_TOP,
        &notification.app_name,
        FontId::proportional(metrics.bar_font - 2.0),
        theme.text_2,
    );
    ui.painter().text(
        Pos2::new(card.left() + 12.0, card.top() + 32.0),
        Align2::LEFT_TOP,
        &notification.summary,
        FontId::proportional(metrics.bar_font),
        theme.text,
    );
    ui.painter().text(
        Pos2::new(card.left() + 12.0, card.top() + 52.0),
        Align2::LEFT_TOP,
        &notification.body,
        FontId::proportional(metrics.bar_font - 2.0),
        theme.text_2,
    );
}

fn paint_calendar(
    ui: &mut Ui,
    state: &NotificationCenterState,
    theme: Theme,
    metrics: Metrics,
    panel_height: f32,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let Some(calendar) = state.calendar else {
        return;
    };
    let top = (panel_height - 176.0).max(96.0);
    let previous = Rect::from_min_size(Pos2::new(16.0, top - 14.0), Vec2::new(32.0, 28.0));
    let next = Rect::from_min_size(
        Pos2::new(state.width - 48.0, top - 14.0),
        Vec2::new(32.0, 28.0),
    );
    let previous_response = ui.interact(
        previous,
        Id::unique("notification-center-calendar-previous"),
        Sense::click(),
    );
    let next_response = ui.interact(
        next,
        Id::unique("notification-center-calendar-next"),
        Sense::click(),
    );
    ui.painter().text(
        previous.center(),
        Align2::CENTER_CENTER,
        "‹",
        FontId::proportional(metrics.bar_font + 4.0),
        theme.text_2,
    );
    ui.painter().text(
        next.center(),
        Align2::CENTER_CENTER,
        "›",
        FontId::proportional(metrics.bar_font + 4.0),
        theme.text_2,
    );
    widgets.push(Widget {
        action: UiAction::CalendarPrevious,
        action_label: "notification-center.calendar-previous".to_owned(),
        text: "上个月".to_owned(),
        rect: previous,
    });
    widgets.push(Widget {
        action: UiAction::CalendarNext,
        action_label: "notification-center.calendar-next".to_owned(),
        text: "下个月".to_owned(),
        rect: next,
    });
    if previous_response.clicked() {
        clicked.push(UiAction::CalendarPrevious);
    }
    if next_response.clicked() {
        clicked.push(UiAction::CalendarNext);
    }
    ui.painter().text(
        Pos2::new(16.0, top),
        Align2::LEFT_CENTER,
        format!("{} 年 {} 月", calendar.year, calendar.month),
        FontId::proportional(metrics.bar_font + 1.0),
        theme.text,
    );
    let week = ["一", "二", "三", "四", "五", "六", "日"];
    let cell = (state.width - 32.0) / 7.0;
    for (index, label) in week.iter().enumerate() {
        ui.painter().text(
            Pos2::new(16.0 + cell * index as f32 + cell * 0.5, top + 30.0),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(metrics.bar_font - 3.0),
            theme.text_3,
        );
    }
    let first = calendar.first_weekday.clamp(0, 6) as u32;
    let days = calendar.days.clamp(1, 31) as u32;
    for day in 1..=days {
        let cell_index = first + day - 1;
        let col = cell_index % 7;
        let row = cell_index / 7;
        let x = 16.0 + cell * col as f32 + cell * 0.5;
        let y = top + 54.0 + row as f32 * 28.0;
        if day == calendar.day as u32 {
            ui.painter()
                .circle_filled(Pos2::new(x, y), 12.0, theme.accent);
        }
        ui.painter().text(
            Pos2::new(x, y),
            Align2::CENTER_CENTER,
            day.to_string(),
            FontId::proportional(metrics.bar_font - 2.0),
            if day == calendar.day as u32 {
                theme.contrast_text()
            } else {
                theme.text_2
            },
        );
    }
}
