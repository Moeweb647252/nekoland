//! Shared Wi-Fi password field and connect button (07 §2.7).

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Ui, Vec2};
use nekoland_shell::UiAction;

use crate::{Metrics, Theme, Widget, touch_target};

/// Draws the password field and its connect button. Returns the height used.
#[allow(clippy::too_many_arguments)]
pub fn paint_wifi_password(
    ui: &mut Ui,
    ssid: &str,
    password: &str,
    origin: Pos2,
    width: f32,
    metrics: Metrics,
    theme: Theme,
    id_prefix: &str,
    action_prefix: &str,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) -> f32 {
    let height = metrics.control_height * 2.0 + 10.0;
    paint_wifi_password_in(
        ui,
        ssid,
        password,
        Rect::from_min_size(origin, Vec2::new(width, height)),
        metrics,
        theme,
        id_prefix,
        action_prefix,
        widgets,
        clicked,
    );
    height
}

#[allow(clippy::too_many_arguments)]
pub fn paint_wifi_password_in(
    ui: &mut Ui,
    ssid: &str,
    password: &str,
    rect: Rect,
    metrics: Metrics,
    theme: Theme,
    id_prefix: &str,
    action_prefix: &str,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let field = Rect::from_min_size(
        rect.min,
        Vec2::new(rect.width(), metrics.control_height.min(rect.height())),
    );
    let mut value = password.to_owned();
    let response = ui.put(
        field,
        egui::TextEdit::singleline(&mut value)
            .password(true)
            .hint_text(format!("{ssid} 的密码"))
            .id(Id::unique((id_prefix, "password", ssid))),
    );
    if response.changed() {
        clicked.push(UiAction::SetNetworkPassword(value));
    }
    widgets.push(Widget {
        action: UiAction::FocusPassword,
        action_label: if action_prefix == "control-center" {
            "control-center.password"
        } else {
            "menu.password"
        },
        text: "密码".to_owned(),
        rect: field,
        icon_rect: None,
    });
    if response.clicked() {
        clicked.push(UiAction::FocusPassword);
    }
    let connect = Rect::from_min_size(
        Pos2::new(rect.right() - 88.0, field.bottom() + 10.0),
        Vec2::new(
            88.0,
            metrics
                .control_height
                .min((rect.bottom() - field.bottom() - 10.0).max(1.0)),
        ),
    );
    let connect_hit = touch_target(connect, metrics.control_height, rect);
    let connect_response = ui.interact(
        connect_hit,
        Id::unique((id_prefix, "connect")),
        Sense::click(),
    );
    ui.painter()
        .rect_filled(connect, CornerRadius::same(8), theme.accent);
    ui.painter().text(
        connect.center(),
        Align2::CENTER_CENTER,
        "连接",
        FontId::proportional(metrics.bar_font),
        theme.contrast_text(),
    );
    widgets.push(Widget {
        action: UiAction::SubmitNetworkPassword,
        action_label: if action_prefix == "control-center" {
            "control-center.connect"
        } else {
            "menu.connect"
        },
        text: "连接".to_owned(),
        rect: connect,
        icon_rect: None,
    });
    if connect_response.clicked() {
        clicked.push(UiAction::SubmitNetworkPassword);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_controls_register_focus_and_connect() {
        let (widgets, _) = crate::run_ui_frame(320.0, 120.0, |ui, widgets, clicked| {
            paint_wifi_password(
                ui,
                "NekoNet",
                "",
                Pos2::new(16.0, 8.0),
                288.0,
                Metrics::of(nekoland_shell::ui::Density::Comfortable),
                Theme::resolve(&Default::default(), true),
                "menu",
                "menu",
                widgets,
                clicked,
            );
        });
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::FocusPassword)
        );
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::SubmitNetworkPassword)
        );
        assert!(
            widgets
                .iter()
                .all(|widget| widget.rect.max.x <= 320.0 && widget.rect.max.y <= 120.0),
            "password controls escaped the menu: {widgets:?}"
        );
    }
}
