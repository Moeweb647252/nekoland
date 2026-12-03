//! Shared Wi-Fi password field and connect button (07 §2.7).

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Ui, Vec2};
use nekoland_shell::UiAction;

use crate::{Metrics, Theme, Widget};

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
    let field = Rect::from_min_size(origin, Vec2::new(width, 36.0));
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
        action_label: format!("{action_prefix}.password"),
        text: "密码".to_owned(),
        rect: field,
    });
    if response.clicked() {
        clicked.push(UiAction::FocusPassword);
    }
    let connect = Rect::from_min_size(
        Pos2::new(origin.x + width - 88.0, field.bottom() + 10.0),
        Vec2::new(88.0, 34.0),
    );
    let connect_response = ui.interact(connect, Id::unique((id_prefix, "connect")), Sense::click());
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
        action_label: format!("{action_prefix}.connect"),
        text: "连接".to_owned(),
        rect: connect,
    });
    if connect_response.clicked() {
        clicked.push(UiAction::SubmitNetworkPassword);
    }
    field.height() + 10.0 + connect.height()
}
