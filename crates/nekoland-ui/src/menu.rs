use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{
    UiAction,
    ui::{MenuDetail, MenuModel, TopBarMenuKind, WifiMenuState},
};

use crate::{Metrics, Theme, Widget, touch_target};

pub fn paint_menu(
    ui: &mut Ui,
    model: &MenuModel,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseTopBarMenu);
    }
    if ui.input(|input| input.key_pressed(Key::ArrowRight)) {
        clicked.push(UiAction::SwitchTopBarMenu(1));
    }
    if ui.input(|input| input.key_pressed(Key::ArrowLeft)) {
        clicked.push(UiAction::SwitchTopBarMenu(-1));
    }
    let metrics = Metrics::of(model.density);
    let panel = Rect::from_min_size(
        Pos2::ZERO,
        Vec2::new(model.width(), model.height().max(1.0)),
    );
    let painter = ui.painter().clone();
    painter.rect_filled(panel, CornerRadius::same(10), theme.surface_1);
    painter.rect_stroke(
        panel,
        CornerRadius::same(10),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    ui.interact(
        panel,
        Id::unique(("menu-panel", menu_name(model.kind))),
        Sense::click(),
    );

    if let Some(MenuDetail::Battery {
        percent,
        state,
        time,
    }) = &model.detail
    {
        let mut y = panel.top() + 8.0;
        for (label, value) in [("电量", percent.clone()), ("状态", state.clone())] {
            painter.text(
                Pos2::new(panel.left() + 16.0, y + metrics.row_height * 0.5),
                Align2::LEFT_CENTER,
                label,
                regular_font(metrics.bar_font),
                theme.text_2,
            );
            painter.text(
                Pos2::new(panel.right() - 16.0, y + metrics.row_height * 0.5),
                Align2::RIGHT_CENTER,
                value,
                regular_font(metrics.bar_font),
                theme.text,
            );
            y += metrics.row_height;
        }
        if let Some(time) = time {
            painter.text(
                Pos2::new(panel.left() + 16.0, panel.bottom() - 12.0),
                Align2::LEFT_BOTTOM,
                time,
                regular_font(metrics.bar_font - 1.0),
                theme.text_2,
            );
        }
        return;
    }
    if let Some(MenuDetail::Wifi(wifi)) = &model.detail {
        paint_wifi(ui, model, wifi, theme, metrics, widgets, clicked, &panel);
        return;
    }

    for (index, row) in model.rows.iter().enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(
                panel.left() + 6.0,
                panel.top() + 6.0 + index as f32 * metrics.row_height,
            ),
            Vec2::new(panel.width() - 12.0, metrics.row_height),
        );
        let response = ui.interact(
            rect,
            Id::unique(("menu-row", menu_name(model.kind), index)),
            Sense::click(),
        );
        if response.hovered() && row.enabled {
            painter.rect_filled(rect, CornerRadius::same(6), theme.surface_3);
        }
        let color = if row.enabled {
            theme.text
        } else {
            theme.text_3
        };
        painter.text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            &row.label,
            regular_font(metrics.bar_font),
            color,
        );
        if !row.shortcut.is_empty() {
            painter.text(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                &row.shortcut,
                regular_font(metrics.bar_font - 2.0),
                theme.text_2,
            );
        }
        widgets.push(Widget {
            action_label: match model.kind {
                TopBarMenuKind::System => "menu:system",
                TopBarMenuKind::App => "menu:app",
                TopBarMenuKind::Window => "menu:window",
                TopBarMenuKind::Ime => "menu:ime",
                TopBarMenuKind::Battery => "menu:battery",
                TopBarMenuKind::Wifi => "menu:wifi",
            },
            action: row.action.clone(),
            text: row.label.clone(),
            rect,
            icon_rect: None,
        });
        if (response.clicked() || response.secondary_clicked()) && row.enabled {
            clicked.push(row.action.clone());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_wifi(
    ui: &mut Ui,
    model: &MenuModel,
    wifi: &WifiMenuState,
    theme: Theme,
    metrics: Metrics,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    panel: &Rect,
) {
    let painter = ui.painter().clone();
    let toggle = Rect::from_min_size(
        Pos2::new(panel.left() + 14.0, panel.top() + 12.0),
        Vec2::new(44.0, 24.0),
    );
    let toggle_hit = touch_target(
        toggle,
        metrics.control_height,
        Rect::from_min_size(panel.min, Vec2::new(panel.width(), 48.0)),
    );
    painter.rect_filled(
        toggle,
        CornerRadius::same(12),
        if wifi.enabled && wifi.available {
            theme.accent
        } else {
            theme.surface_3
        },
    );
    painter.circle_filled(
        Pos2::new(
            if wifi.enabled {
                toggle.right() - 12.0
            } else {
                toggle.left() + 12.0
            },
            toggle.center().y,
        ),
        9.0,
        if wifi.available {
            theme.text
        } else {
            theme.text_3
        },
    );
    let toggle_response = ui.interact(
        toggle_hit,
        Id::unique(("wifi-menu", "toggle")),
        Sense::click(),
    );
    widgets.push(Widget {
        action: UiAction::ToggleWifi,
        action_label: "wifi.toggle",
        text: "Wi-Fi".to_owned(),
        rect: toggle,
        icon_rect: None,
    });
    if toggle_response.clicked() && wifi.available {
        clicked.push(UiAction::ToggleWifi);
    }
    painter.text(
        Pos2::new(toggle.right() + 12.0, panel.top() + 24.0),
        Align2::LEFT_CENTER,
        if !wifi.available {
            "NetworkManager 不可用"
        } else if !wifi.enabled {
            "Wi-Fi 已关闭"
        } else if wifi.scanning {
            "正在扫描…"
        } else if let Some(error) = &wifi.error {
            error
        } else {
            "Wi-Fi"
        },
        regular_font(metrics.bar_font),
        if wifi.available {
            theme.text
        } else {
            theme.text_3
        },
    );

    let mut y = panel.top() + model.wifi_rows_top();
    for row in wifi.rows.iter().take(6) {
        let rect = Rect::from_min_size(
            Pos2::new(panel.left() + 8.0, y),
            Vec2::new(panel.width() - 16.0, model.wifi_row_height()),
        );
        let response = ui.interact(
            rect,
            Id::unique(("wifi-menu", row.ssid.as_str())),
            Sense::click(),
        );
        if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(7), theme.surface_3);
        }
        painter.text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            &row.ssid,
            regular_font(metrics.bar_font),
            theme.text,
        );
        let mut detail = format!("{}", row.strength);
        if row.secured && !row.saved {
            detail.push_str(" 锁");
        }
        if row.connected {
            detail.push_str(" ✓");
        } else if wifi.connecting.as_deref() == Some(row.ssid.as_str()) {
            detail.push_str(" …");
        }
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            detail,
            regular_font(metrics.bar_font - 2.0),
            theme.text_2,
        );
        widgets.push(Widget {
            action: UiAction::ConnectNetwork(row.ssid.clone()),
            action_label: "wifi.network",
            text: row.ssid.clone(),
            rect,
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(UiAction::ConnectNetwork(row.ssid.clone()));
        }
        y += model.wifi_row_step();
    }

    if let Some(ssid) = &wifi.password_ssid {
        crate::wifi_password_legacy::paint_wifi_password(
            ui,
            ssid,
            &wifi.password,
            Pos2::new(panel.left() + 12.0, y + 2.0),
            panel.width() - 24.0,
            metrics,
            theme,
            "wifi-menu",
            "wifi",
            widgets,
            clicked,
        );
    }
    let _ = model;
}

fn menu_name(menu: TopBarMenuKind) -> &'static str {
    match menu {
        TopBarMenuKind::System => "system",
        TopBarMenuKind::App => "app",
        TopBarMenuKind::Window => "window",
        TopBarMenuKind::Ime => "ime",
        TopBarMenuKind::Battery => "battery",
        TopBarMenuKind::Wifi => "wifi",
    }
}

fn regular_font(size: f32) -> FontId {
    FontId::proportional(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::ui::{
        MenuAnchor, MenuModel, MenuRow, PowerAction, TopBarMenuKind, WifiMenuRow, WifiMenuState,
    };

    #[test]
    fn menu_rows_register_within_the_model_size() {
        let model = MenuModel {
            kind: TopBarMenuKind::System,
            density: nekoland_shell::ui::Density::Comfortable,
            opened_by: nekoland_shell::ui::InputKind::Touch,
            anchor: MenuAnchor { x: 0.0, y: 0.0 },
            rows: vec![
                MenuRow::new(
                    "锁定屏幕",
                    "",
                    UiAction::ActivatePower(PowerAction::Lock),
                    true,
                ),
                MenuRow::new(
                    "重启",
                    "",
                    UiAction::ActivatePower(PowerAction::Reboot),
                    true,
                ),
            ],
            detail: None,
        };
        let (widgets, _) =
            crate::run_ui_frame(model.width(), model.height(), |ui, widgets, clicked| {
                paint_menu(
                    ui,
                    &model,
                    Theme::resolve(&Default::default(), true),
                    widgets,
                    clicked,
                );
            });
        assert_eq!(
            widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::ActivatePower(_)))
                .count(),
            2
        );
        assert!(
            widgets.iter().all(|widget| {
                widget.rect.max.x <= model.width() && widget.rect.max.y <= model.height()
            }),
            "menu rows escaped the panel: {widgets:?}"
        );
    }

    #[test]
    fn wifi_menu_registers_network_rows_and_password_entry() {
        let model = MenuModel {
            kind: TopBarMenuKind::Wifi,
            density: nekoland_shell::ui::Density::Comfortable,
            opened_by: nekoland_shell::ui::InputKind::Touch,
            anchor: MenuAnchor { x: 0.0, y: 0.0 },
            rows: Vec::new(),
            detail: Some(MenuDetail::Wifi(WifiMenuState {
                available: true,
                enabled: true,
                scanning: false,
                connecting: None,
                error: None,
                rows: vec![WifiMenuRow {
                    ssid: "NekoNet".to_owned(),
                    strength: 80,
                    connected: false,
                    secured: true,
                    saved: false,
                }],
                password_ssid: Some("NekoNet".to_owned()),
                password: String::new(),
            })),
        };
        let (widgets, _) =
            crate::run_ui_frame(model.width(), model.height(), |ui, widgets, clicked| {
                paint_menu(
                    ui,
                    &model,
                    Theme::resolve(&Default::default(), true),
                    widgets,
                    clicked,
                );
            });
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::ToggleWifi)
        );
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::ConnectNetwork("NekoNet".to_owned()))
        );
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
    }

    #[test]
    fn wifi_menu_height_covers_six_rows_and_the_password_field() {
        let model = MenuModel {
            kind: TopBarMenuKind::Wifi,
            density: nekoland_shell::ui::Density::Compact,
            opened_by: nekoland_shell::ui::InputKind::Touch,
            anchor: MenuAnchor { x: 0.0, y: 0.0 },
            rows: Vec::new(),
            detail: Some(MenuDetail::Wifi(WifiMenuState {
                available: true,
                enabled: true,
                scanning: false,
                connecting: None,
                error: None,
                rows: (0..6)
                    .map(|index| WifiMenuRow {
                        ssid: format!("NekoNet-{index}"),
                        strength: 80,
                        connected: false,
                        secured: true,
                        saved: false,
                    })
                    .collect(),
                password_ssid: Some("NekoNet-0".to_owned()),
                password: String::new(),
            })),
        };
        let (widgets, _) =
            crate::run_ui_frame(model.width(), model.height(), |ui, widgets, clicked| {
                paint_menu(
                    ui,
                    &model,
                    Theme::resolve(&Default::default(), true),
                    widgets,
                    clicked,
                );
            });
        assert!(
            widgets.iter().all(|widget| {
                widget.rect.max.x <= model.width() && widget.rect.max.y <= model.height()
            }),
            "Wi-Fi rows or password field escaped the reserved menu height: {widgets:?}"
        );
    }
}
