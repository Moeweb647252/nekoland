use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::UiAction;
use nekoland_shell::system::Notification;
use nekoland_shell::ui::Density;

use crate::{Metrics, Theme, Widget};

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
    let _metrics = Metrics::of(density);
    let actions = if notification.actions.len() > 1 {
        44.0
    } else {
        0.0
    };
    (58.0_f32
        + if notification.body.is_empty() {
            0.0
        } else {
            30.0
        }
        + actions)
        .max(64.0)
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
        Pos2::new(14.0, 16.0 + metrics.bar_font * 0.5),
        Align2::LEFT_CENTER,
        summary,
        FontId::proportional(metrics.bar_font),
        theme.text,
    );
    if !view.notification.body.is_empty() {
        ui.painter().text(
            Pos2::new(14.0, 40.0),
            Align2::LEFT_TOP,
            &view.notification.body,
            FontId::proportional(metrics.bar_font - 2.0),
            theme.text_2,
        );
    }

    let close = Rect::from_min_size(Pos2::new(panel.right() - 38.0, 10.0), Vec2::splat(28.0));
    let close_response = ui.interact(close, Id::unique("banner.close"), Sense::click());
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
    });
    if close_response.clicked() {
        clicked.push(UiAction::DismissBanner);
    }

    let y = if view.notification.body.is_empty() {
        panel.bottom() - 8.0 - metrics.control_height
    } else {
        62.0
    };
    for (index, _action) in view.notification.actions.iter().skip(1).take(3).enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(panel.right() - 100.0 - index as f32 * 84.0, y),
            Vec2::new(80.0, metrics.control_height),
        );
        let action = UiAction::NotificationAction(index + 1);
        let response = ui.interact(rect, Id::unique(("banner-action", index)), Sense::click());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme.surface_2);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            action_label(&action, index),
            FontId::proportional(metrics.bar_font),
            theme.text,
        );
        widgets.push(Widget {
            action: action.clone(),
            action_label: "banner.action".to_owned(),
            text: action_label(&action, index),
            rect,
        });
        if response.clicked() {
            clicked.push(action);
        }
    }
    let _ = y;
    let body_rect = Rect::from_min_max(
        Pos2::new(12.0, 4.0),
        Pos2::new(panel.right() - 48.0, panel.bottom() - 4.0),
    );
    let response = ui.interact(body_rect, Id::unique("banner.body"), Sense::click());
    widgets.push(Widget {
        action: UiAction::NotificationDefault(view.notification.id),
        action_label: "banner.body".to_owned(),
        text: view.notification.summary.clone(),
        rect: body_rect,
    });
    if response.clicked() {
        clicked.push(UiAction::NotificationDefault(view.notification.id));
    }
}

fn action_label(action: &UiAction, index: usize) -> String {
    match action {
        UiAction::NotificationAction(_) => format!("操作{}", index + 1),
        _ => "操作".to_owned(),
    }
}
