//! Wi-Fi password field and connect button (07 §2.7, R-UI-8).

use egui::{CornerRadius, Id, TextEdit, Ui};
use nekoland_shell::UiAction;

use crate::{Theme, UiOutput, Widget};

pub fn paint_wifi_password(
    ui: &mut Ui,
    ssid: &str,
    password: &str,
    id_salt: &'static str,
    theme: Theme,
    out: &mut UiOutput,
) {
    let mut value = password.to_owned();
    ui.horizontal(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        let connect_width = 64.0;
        let field_width = (ui.available_width() - connect_width - spacing).max(96.0);
        let response = ui.add_sized(
            [field_width, ui.spacing().interact_size.y],
            TextEdit::singleline(&mut value)
                .password(true)
                .hint_text(format!("{ssid} 的密码"))
                .id(Id::unique((id_salt, "password", ssid))),
        );
        if response.changed() {
            out.actions.push(UiAction::SetNetworkPassword(value));
        }
        if response.clicked() {
            out.actions.push(UiAction::FocusPassword);
        }
        out.register(Widget {
            action: UiAction::FocusPassword,
            action_label: "wifi.password",
            text: "密码".to_owned(),
            rect: response.rect,
            icon_rect: None,
        });
        let connect = ui.add_sized(
            [connect_width, ui.spacing().interact_size.y],
            egui::Button::new(egui::RichText::new("连接").color(theme.contrast_text()))
                .fill(theme.accent)
                .corner_radius(CornerRadius::same(8)),
        );
        if connect.clicked() {
            out.actions.push(UiAction::SubmitNetworkPassword);
        }
        out.register(Widget {
            action: UiAction::SubmitNetworkPassword,
            action_label: "wifi.connect",
            text: "连接".to_owned(),
            rect: connect.rect,
            icon_rect: None,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::ui::Density;

    #[test]
    fn password_controls_register_focus_and_connect() {
        let theme = Theme::resolve(&Default::default(), true);
        let (out, full) = crate::test_util::run_ui_frame_full(
            egui::vec2(320.0, 160.0),
            Density::Comfortable,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                paint_wifi_password(ui, "NekoNet", "", "wifi-test", theme, out);
            },
        );
        crate::test_util::assert_layout_invariants(&out, egui::vec2(320.0, 160.0));
        assert!(out.widgets.iter().any(|widget| {
            widget.action == UiAction::FocusPassword && widget.action_label == "wifi.password"
        }));
        assert!(out.widgets.iter().any(|widget| {
            widget.action == UiAction::SubmitNetworkPassword
                && widget.action_label == "wifi.connect"
        }));
        crate::test_util::assert_idle_no_repaint(&full, crate::test_util::test_viewport());
    }
}
