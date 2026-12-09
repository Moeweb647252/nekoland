use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::UiAction;
use nekoland_shell::system::Notification;
use nekoland_shell::ui::Density;

use crate::{Metrics, Theme, Widget, touch_target};

pub const BANNER_WIDTH: f32 = 360.0;

#[derive(Debug, Clone, PartialEq)]
pub struct BannerView {
    pub width: f32,
    pub height: f32,
    pub notification: Notification,
    pub hovered: bool,
}

impl Hash for BannerView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.notification.hash(state);
        self.hovered.hash(state);
    }
}

pub fn banner_height(notification: &Notification, density: Density) -> f32 {
    nekoland_shell::ui::BannerMetrics::of(notification, density).height
}

pub fn paint_banner(
    ui: &mut Ui,
    view: &BannerView,
    density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let metrics = Metrics::of(density);
    let layout = nekoland_shell::ui::BannerMetrics::of(&view.notification, density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    let critical = view.notification.urgency >= 2;
    ui.painter()
        .rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    if view.hovered {
        ui.painter().rect_stroke(
            panel.shrink(1.0),
            CornerRadius::same(13),
            Stroke::new(1.0, theme.outline),
            StrokeKind::Inside,
        );
    }
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(
            if critical { 2.0 } else { 1.0 },
            if critical {
                theme.accent
            } else {
                theme.outline
            },
        ),
        StrokeKind::Inside,
    );

    let summary = if view.notification.app_name.is_empty() {
        view.notification.summary.clone()
    } else {
        format!(
            "{} · {}",
            view.notification.app_name, view.notification.summary
        )
    };
    ui.painter().text(
        Pos2::new(14.0, layout.summary_top + metrics.bar_font * 0.5),
        Align2::LEFT_CENTER,
        summary,
        FontId::proportional(metrics.bar_font),
        theme.text,
    );
    if !view.notification.body.is_empty() {
        ui.painter().text(
            Pos2::new(14.0, layout.body_top),
            Align2::LEFT_TOP,
            &view.notification.body,
            FontId::proportional(metrics.bar_font - 2.0),
            theme.text_2,
        );
    }

    let body_rect = Rect::from_min_max(
        Pos2::new(12.0, 4.0),
        Pos2::new(panel.right() - 48.0, panel.bottom() - 4.0),
    );
    let body_response = ui.interact(body_rect, Id::unique("banner.body"), Sense::click());
    widgets.push(Widget {
        action: UiAction::NotificationDefault(view.notification.id),
        action_label: "banner.body".to_owned(),
        text: view.notification.summary.clone(),
        rect: body_rect,
        icon_rect: None,
    });
    if body_response.clicked() {
        clicked.push(UiAction::NotificationDefault(view.notification.id));
    }

    let close = Rect::from_min_size(
        Pos2::new(panel.right() - 38.0, 10.0),
        Vec2::splat(layout.close_size),
    );
    let close_hit = touch_target(close, metrics.control_height, panel);
    let close_response = ui.interact(close_hit, Id::unique("banner.close"), Sense::click());
    ui.painter()
        .circle_filled(close.center(), 14.0, theme.surface_2);
    ui.painter().text(
        close.center(),
        Align2::CENTER_CENTER,
        "×",
        FontId::proportional(metrics.bar_font + 2.0),
        theme.text,
    );
    widgets.push(Widget {
        action: UiAction::DismissBanner,
        action_label: "banner.close".to_owned(),
        text: "关闭".to_owned(),
        rect: close,
        icon_rect: None,
    });
    if close_response.clicked() {
        clicked.push(UiAction::DismissBanner);
    }

    let y = if view.notification.body.is_empty() {
        panel.bottom() - 8.0 - layout.control_height
    } else {
        62.0
    };
    for (index, (key, label)) in view.notification.visible_actions().take(3).enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(panel.right() - 100.0 - index as f32 * 84.0, y),
            Vec2::new(80.0, metrics.control_height),
        );
        let action = UiAction::NotificationAction(key.to_owned());
        let response = ui.interact(rect, Id::unique(("banner-action", index)), Sense::click());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme.surface_2);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(metrics.bar_font),
            theme.text,
        );
        widgets.push(Widget {
            action: action.clone(),
            action_label: "banner.action".to_owned(),
            text: label.to_owned(),
            rect,
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(actions: Vec<&str>) -> Notification {
        Notification {
            id: 7,
            app_name: "Test".to_owned(),
            summary: "Summary".to_owned(),
            body: "Body".to_owned(),
            urgency: 1,
            actions: actions.into_iter().map(str::to_owned).collect(),
            received: std::time::Duration::ZERO,
        }
    }

    fn run_banner(notification: Notification, point: Option<Pos2>) -> Vec<UiAction> {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("banner-test");
        let width = BANNER_WIDTH;
        let density = Density::Comfortable;
        let height = banner_height(&notification, density);
        let view = BannerView {
            width,
            height,
            notification,
            hovered: true,
        };
        let mut clicks = Vec::new();
        for frame in 0..3 {
            let events = match point {
                _ if frame == 0 => Vec::new(),
                Some(point) if frame == 1 => vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                Some(point) if frame == 2 => vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
                _ => Vec::new(),
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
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
                paint_banner(
                    ui,
                    &view,
                    density,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicks,
                );
            });
            output.drop_without_applying_deltas();
        }
        clicks
    }

    #[test]
    fn action_button_center_is_not_covered_by_the_body() {
        let clicks = run_banner(
            notification(vec!["default", "Open", "B", "Bell"]),
            Some(Pos2::new(
                BANNER_WIDTH - 100.0 + 40.0,
                62.0 + Metrics::of(Density::Comfortable).control_height * 0.5,
            )),
        );
        assert_eq!(
            clicks,
            vec![UiAction::NotificationAction("B".to_owned())],
            "the body interaction must be created before the action buttons",
        );
    }

    #[test]
    fn only_non_default_action_pairs_are_shown_and_default_uses_the_default_key() {
        let notification = notification(vec!["Open", "打开", "default", "忽略", "B", "Bell"]);
        assert_eq!(
            notification.visible_actions().collect::<Vec<_>>(),
            vec![("Open", "打开"), ("B", "Bell")]
        );
        assert_eq!(notification.default_action(), Some("default"));
        assert_eq!(banner_height(&notification, Density::Comfortable), 132.0);
        assert_eq!(
            run_banner(notification, Some(Pos2::new(20.0, 20.0))),
            vec![UiAction::NotificationDefault(7)]
        );
    }

    #[test]
    fn close_uses_the_full_touch_target_outside_the_visual_circle() {
        let clicks = run_banner(notification(Vec::new()), Some(Pos2::new(315.0, 44.0)));
        assert_eq!(
            clicks,
            vec![UiAction::DismissBanner],
            "the close hit target must extend beyond the 28 px visual circle"
        );
    }
}
