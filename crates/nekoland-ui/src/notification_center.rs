use std::hash::{Hash, Hasher};

use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{
    UiAction,
    system::Notification,
    ui::{Density, NotificationCenterMetrics},
};

use crate::{Metrics, Theme, Widget, touch_target};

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
    let layout = NotificationCenterMetrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    ui.painter()
        .rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );

    let title_pos = Pos2::new(layout.padding, layout.padding * 0.75);
    ui.painter().text(
        title_pos,
        Align2::LEFT_TOP,
        "通知",
        FontId::proportional(metrics.bar_font + 1.0),
        theme.text,
    );

    let clear = Rect::from_min_size(
        Pos2::new(
            state.width - layout.padding - layout.clear_width,
            layout.padding * 0.5,
        ),
        Vec2::new(layout.clear_width, layout.clear_height),
    );
    let clear_hit = touch_target(clear, metrics.control_height, panel);
    let clear_response = ui.interact(
        clear_hit,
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
            icon_rect: None,
        });
        if clear_response.clicked() {
            clicked.push(UiAction::ClearNotifications);
        }
    }

    let dnd = Rect::from_min_size(
        Pos2::new(layout.padding, layout.padding + layout.header_height),
        Vec2::new(state.width - layout.padding * 2.0, metrics.control_height),
    );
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
        icon_rect: None,
    });
    if dnd_response.clicked() {
        clicked.push(UiAction::ToggleDoNotDisturb);
    }

    let cards_top = layout.cards_top;
    let (viewport_x, viewport_y, viewport_width, viewport_height) =
        layout.cards_viewport(state.width, state.height);
    let cards_viewport = Rect::from_min_size(
        Pos2::new(viewport_x, viewport_y),
        Vec2::new(viewport_width, viewport_height),
    );
    let scroll_id = Id::unique(("notification-center-scroll", state.expanded_app.as_deref()));
    let mut scroll = ui
        .ctx()
        .data(|data| data.get_temp(scroll_id))
        .unwrap_or(0.0);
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
    let scroll_response = ui.interact(cards_viewport, scroll_id.with("drag"), Sense::drag());
    if scroll_response.dragged() {
        scroll -= scroll_response.drag_delta().y;
        ui.ctx().request_repaint();
    }
    let wheel = ui.input(|input| {
        input
            .raw
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                _ => None,
            })
            .sum::<f32>()
    });
    let pointer_over_cards = ui
        .input(|input| input.pointer.interact_pos())
        .is_some_and(|pointer| cards_viewport.contains(pointer));
    if pointer_over_cards {
        scroll -= wheel;
        if wheel != 0.0 {
            ui.ctx().request_repaint();
        }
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
    let card_step = layout.card_step;
    let card_height = layout.card_height;
    let content_height = groups
        .iter()
        .map(|(app, group)| {
            let collapsed = group.len() > 1 && state.expanded_app.as_deref() != Some(app.as_str());
            if collapsed { 1.0 } else { group.len() as f32 }
        })
        .sum::<f32>()
        * card_step;
    let max_scroll = (content_height - cards_viewport.height()).max(0.0);
    scroll = scroll.clamp(0.0, max_scroll);
    ui.ctx()
        .data_mut(|data| data.insert_temp(scroll_id, scroll));
    let clip = ui.clip_rect();
    ui.shrink_clip_rect(cards_viewport);
    let mut content_y = 0.0;
    for (app, group) in groups {
        let collapsed = group.len() > 1 && state.expanded_app.as_deref() != Some(app.as_str());
        if collapsed {
            let latest = group.last().expect("notification group is non-empty");
            let card = Rect::from_min_size(
                Pos2::new(layout.padding, cards_top + content_y - scroll),
                Vec2::new(state.width - layout.padding * 2.0, card_height),
            );
            content_y += card_step;
            if !card.intersects(cards_viewport) {
                continue;
            }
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
                icon_rect: None,
            });
            if response.clicked() {
                clicked.push(UiAction::ToggleNotificationGroup(app));
            }
        } else {
            for notification in group {
                let card = Rect::from_min_size(
                    Pos2::new(layout.padding, cards_top + content_y - scroll),
                    Vec2::new(state.width - layout.padding * 2.0, card_height),
                );
                content_y += card_step;
                if !card.intersects(cards_viewport) {
                    continue;
                }
                paint_notification_card(ui, notification, card, metrics, theme, widgets, clicked);
            }
        }
    }
    ui.set_clip_rect(clip);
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
    let close_hit = touch_target(close, metrics.control_height, card);
    let close_response = ui.interact(
        close_hit,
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
        icon_rect: None,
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
    let layout = NotificationCenterMetrics::of(state.density);
    let top = (panel_height - layout.calendar_height).max(layout.cards_top);
    let previous = Rect::from_min_size(Pos2::new(16.0, top - 14.0), Vec2::new(32.0, 28.0));
    let next = Rect::from_min_size(
        Pos2::new(state.width - 48.0, top - 14.0),
        Vec2::new(32.0, 28.0),
    );
    let calendar_bounds = Rect::from_min_max(
        Pos2::new(0.0, top - 22.0),
        Pos2::new(state.width, panel_height),
    );
    let previous_hit = touch_target(previous, metrics.control_height, calendar_bounds);
    let next_hit = touch_target(next, metrics.control_height, calendar_bounds);
    let previous_response = ui.interact(
        previous_hit,
        Id::unique("notification-center-calendar-previous"),
        Sense::click(),
    );
    let next_response = ui.interact(
        next_hit,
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
        icon_rect: None,
    });
    widgets.push(Widget {
        action: UiAction::CalendarNext,
        action_label: "notification-center.calendar-next".to_owned(),
        text: "下个月".to_owned(),
        rect: next,
        icon_rect: None,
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
            Pos2::new(
                16.0 + cell * index as f32 + cell * 0.5,
                top + layout.calendar_weekday_top,
            ),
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
        let y = top + layout.calendar_days_top + row as f32 * layout.calendar_day_step;
        if day == calendar.day as u32 {
            ui.painter()
                .circle_filled(Pos2::new(x, y), layout.calendar_day_radius, theme.accent);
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

#[cfg(test)]
mod tests {
    use super::*;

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
            width: NOTIFICATION_CENTER_WIDTH,
            height: 480.0,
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

    fn run(state: &NotificationCenterState, events: Vec<egui::Event>, frame: usize) -> Vec<Widget> {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("notification-center-test");
        let mut widgets = Vec::new();
        let mut clicked = Vec::new();
        for current in 0..=frame {
            let events = if current == frame {
                events.clone()
            } else {
                Vec::new()
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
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
            widgets.clear();
            clicked.clear();
            let output = ctx.run_ui(input, |ui| {
                paint_notification_center(
                    ui,
                    state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicked,
                    false,
                );
            });
            output.drop_without_applying_deltas();
        }
        widgets
    }

    #[test]
    fn cards_stop_above_the_calendar_reserved_area() {
        let widgets = run(
            &state(vec![notification(1, "Mail"), notification(2, "Chat")]),
            Vec::new(),
            0,
        );
        let cards = widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::ClearNotification(_)))
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), 2);
        assert!(
            cards
                .iter()
                .all(|widget| widget.rect.bottom() <= 480.0 - 176.0),
            "notification cards overlap the reserved calendar area: {cards:?}"
        );
    }

    #[test]
    fn wheel_scrolls_cards_inside_the_viewport() {
        let state = state(vec![
            notification(1, "Mail"),
            notification(2, "Chat"),
            notification(3, "Music"),
            notification(4, "Calendar"),
            notification(5, "Notes"),
            notification(6, "Photos"),
        ]);
        let pointer = Pos2::new(100.0, 200.0);
        let widgets = run(
            &state,
            vec![
                egui::Event::PointerMoved(pointer),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -400.0),
                    modifiers: egui::Modifiers::default(),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
            1,
        );
        let cards = widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::ClearNotification(_)))
            .collect::<Vec<_>>();
        assert!(
            cards
                .iter()
                .any(|widget| widget.action == UiAction::ClearNotification(6)),
            "the last notification was not reachable by scrolling: {cards:?}"
        );
        assert!(
            cards
                .iter()
                .all(|widget| widget.rect.bottom() <= 480.0 - 176.0),
            "scrolled cards escaped the reserved area: {cards:?}"
        );
    }
}
