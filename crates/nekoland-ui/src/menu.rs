//! Menus: system, app, window, IME, battery and Wi-Fi (07 §5, §2.9).

use egui::{Sense, Ui};
use nekoland_shell::{
    UiAction,
    ui::{Density, InputKind, MenuDetail, MenuModel, MenuRow, TopBarMenuKind, WifiMenuState},
};

use crate::{
    Theme, UiOutput, Widget, paint_wifi_password,
    widgets::{menu_row, panel_frame, sides_row, toggle_switch},
};

pub const MENU_DEFAULT_WIDTH: f32 = 232.0;
pub const MENU_MIN_WIDTH: f32 = 180.0;
pub const WIFI_MENU_WIDTH: f32 = 320.0;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MenuView {
    pub kind: TopBarMenuKind,
    pub density: Density,
    pub opened_by: InputKind,
    pub rows: Vec<MenuRow>,
    pub detail: Option<MenuDetail>,
}

impl From<&MenuModel> for MenuView {
    fn from(model: &MenuModel) -> Self {
        Self {
            kind: model.kind,
            density: model.density,
            opened_by: model.opened_by,
            rows: model.rows.clone(),
            detail: model.detail.clone(),
        }
    }
}

pub fn menu_intrinsic_width(model: &MenuModel, ui: &mut Ui) -> f32 {
    let metrics = crate::Metrics::of(model.density);
    let font = egui::FontId::proportional(metrics.bar_font);
    let shortcut_font = egui::FontId::proportional(metrics.bar_font - 2.0);
    let mut widest = MENU_MIN_WIDTH;
    for row in &model.rows {
        let label = ui
            .fonts_mut(|fonts| {
                fonts.layout_no_wrap(
                    row.label.clone(),
                    font.clone(),
                    Theme::resolve(&Default::default(), true).text,
                )
            })
            .size()
            .x;
        let shortcut = if row.shortcut.is_empty() {
            0.0
        } else {
            ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        row.shortcut.clone(),
                        shortcut_font.clone(),
                        Theme::resolve(&Default::default(), true).text_2,
                    )
                    .size()
                    .x
            })
        };
        widest = widest.max(label + shortcut + metrics.panel_padding * 2.0 + 32.0);
    }
    if matches!(model.detail, Some(MenuDetail::Wifi(_))) {
        widest = widest.max(WIFI_MENU_WIDTH);
    }
    widest.min(ui.available_width())
}

pub fn paint_menu(
    ui: &mut Ui,
    model: &MenuModel,
    theme: Theme,
    icons: &mut crate::IconCache,
    out: &mut UiOutput,
) {
    let _ = icons;
    let max_width = ui.available_width();
    let intrinsic = menu_intrinsic_width(model, ui).min(max_width);
    let min_width = if model.kind == TopBarMenuKind::Wifi {
        WIFI_MENU_WIDTH
    } else {
        MENU_MIN_WIDTH
    };
    let width = intrinsic.max(min_width).min(max_width);
    let width_id = egui::Id::unique(("menu-width", model.kind, model.density));
    let measured = ui.ctx().data_mut(|data| data.get_temp::<f32>(width_id));
    let applied = measured.map_or(width, |measured| measured.max(min_width).min(max_width));
    if model.kind != TopBarMenuKind::Wifi
        && measured.is_none_or(|measured| (measured - intrinsic).abs() > 0.5)
    {
        ui.ctx()
            .data_mut(|data| data.insert_temp(width_id, intrinsic));
        ui.ctx().request_discard("menu-width");
    }
    paint_menu_inner(ui, model, theme, out, applied, min_width, max_width);
}

fn paint_menu_inner(
    ui: &mut Ui,
    model: &MenuModel,
    theme: Theme,
    out: &mut UiOutput,
    width: f32,
    min_width: f32,
    max_width: f32,
) {
    let metrics = crate::Metrics::of(model.density);
    let padding = metrics.panel_padding;
    let requested_width = width.min(max_width).max(min_width);
    let inner_width = (requested_width - 2.0 * padding - 2.0).max(1.0);
    ui.set_max_width(requested_width);
    ui.set_min_width(requested_width);
    let panel = panel_frame(ui, theme, 10, padding, |ui| {
        ui.set_max_width(inner_width);
        ui.set_min_width(inner_width);
        ui.set_max_height(ui.available_height());
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            out.actions.push(UiAction::CloseTopBarMenu);
        }
        if ui.input(|input| input.key_pressed(egui::Key::ArrowRight)) {
            out.actions.push(UiAction::SwitchTopBarMenu(1));
        }
        if ui.input(|input| input.key_pressed(egui::Key::ArrowLeft)) {
            out.actions.push(UiAction::SwitchTopBarMenu(-1));
        }
        match &model.detail {
            Some(MenuDetail::Battery {
                percent,
                state,
                time,
            }) => {
                detail_row(ui, "电量", percent, theme);
                detail_row(ui, "状态", state, theme);
                if let Some(time) = time {
                    ui.label(egui::RichText::new(time).small().color(theme.text_2));
                }
            }
            Some(MenuDetail::Wifi(wifi)) => paint_wifi(ui, wifi, model.density, theme, out),
            _ => {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        paint_rows(ui, model, theme, out);
                    });
            }
        }
        out.content_rect = ui.min_rect();
    });
    out.content_rect = panel.response.rect;
}

fn detail_row(ui: &mut Ui, label: &str, value: &str, theme: Theme) {
    sides_row(
        ui,
        ui.spacing().interact_size.y,
        8.0,
        |ui| ui.label(egui::RichText::new(label).color(theme.text_2)),
        |ui| ui.label(egui::RichText::new(value).color(theme.text)),
    );
}

fn paint_rows(ui: &mut Ui, model: &MenuModel, theme: Theme, out: &mut UiOutput) {
    let metrics = crate::Metrics::of(model.density);
    for row in &model.rows {
        menu_row(
            ui,
            out,
            theme,
            crate::widgets::MenuRowSpec {
                label: &row.label,
                shortcut: &row.shortcut,
                enabled: row.enabled,
                action: row.action.clone(),
                action_label: menu_action_label(model.kind),
            },
        );
    }
    let _ = metrics;
}

fn menu_action_label(kind: TopBarMenuKind) -> &'static str {
    match kind {
        TopBarMenuKind::System => "menu:system",
        TopBarMenuKind::App => "menu:app",
        TopBarMenuKind::Window => "menu:window",
        TopBarMenuKind::Ime => "menu:ime",
        TopBarMenuKind::Battery => "menu:battery",
        TopBarMenuKind::Wifi => "menu:wifi",
    }
}

fn paint_wifi(
    ui: &mut Ui,
    wifi: &WifiMenuState,
    density: Density,
    theme: Theme,
    out: &mut UiOutput,
) {
    let metrics = crate::Metrics::of(density);
    sides_row(
        ui,
        ui.spacing().interact_size.y,
        8.0,
        |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(if !wifi.available {
                        "NetworkManager 不可用"
                    } else if !wifi.enabled {
                        "Wi-Fi 已关闭"
                    } else if wifi.scanning {
                        "正在扫描…"
                    } else if let Some(error) = &wifi.error {
                        error
                    } else {
                        "Wi-Fi"
                    })
                    .color(if wifi.available {
                        theme.text
                    } else {
                        theme.text_3
                    }),
                )
                .truncate(),
            );
        },
        |ui| {
            let response = toggle_switch(ui, wifi.enabled, wifi.available, theme);
            if response.clicked() && wifi.available {
                let action = UiAction::ToggleWifi;
                out.actions.push(action.clone());
            }
            out.register(Widget {
                action: UiAction::ToggleWifi,
                action_label: "wifi.toggle",
                text: "Wi-Fi".to_owned(),
                rect: response.rect,
                icon_rect: None,
            });
        },
    );
    for row in wifi.rows.iter().take(6) {
        let height = ui.spacing().interact_size.y;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(7), theme.surface_3);
        }
        let mut detail = format!("{}", row.strength);
        if row.secured && !row.saved {
            detail.push_str(" 锁");
        }
        if row.connected {
            detail.push_str(" ✓");
        } else if wifi.connecting.as_deref() == Some(row.ssid.as_str()) {
            detail.push_str(" …");
        }
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            &row.ssid,
            egui::FontId::proportional(metrics.bar_font),
            theme.text,
        );
        ui.painter().text(
            rect.right_center(),
            egui::Align2::RIGHT_CENTER,
            detail,
            egui::FontId::proportional(metrics.bar_font - 2.0),
            theme.text_2,
        );
        let action = UiAction::ConnectNetwork(row.ssid.clone());
        if response.clicked() {
            out.actions.push(action.clone());
        }
        out.register(Widget {
            action,
            action_label: "wifi.network",
            text: row.ssid.clone(),
            rect,
            icon_rect: None,
        });
    }
    if let Some(ssid) = &wifi.password_ssid {
        paint_wifi_password(ui, ssid, &wifi.password, "menu-wifi", theme, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{
        assert_idle_no_repaint, assert_layout_invariants, assert_multipass_idempotent,
        click_widget, run_ui_frame_full, test_viewport,
    };
    use nekoland_shell::ui::{MenuAnchor, PowerAction, WifiMenuRow};

    fn system_model() -> MenuModel {
        MenuModel {
            kind: TopBarMenuKind::System,
            density: Density::Comfortable,
            opened_by: InputKind::Touch,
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
        }
    }

    fn wifi_model() -> MenuModel {
        MenuModel {
            kind: TopBarMenuKind::Wifi,
            density: Density::Comfortable,
            opened_by: InputKind::Touch,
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
        }
    }

    #[test]
    fn system_menu_rows_stay_inside_the_panel() {
        let theme = Theme::resolve(&Default::default(), true);
        let model = system_model();
        let constraint = egui::vec2(240.0, 400.0);
        let (out, full) = run_ui_frame_full(
            constraint,
            model.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        assert_layout_invariants(&out, constraint);
        assert_eq!(
            out.widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::ActivatePower(_)))
                .count(),
            2
        );
        assert_idle_no_repaint(&full, test_viewport());
    }

    #[test]
    fn system_menu_has_every_action_and_content_sized_width() {
        let theme = Theme::resolve(&Default::default(), true);
        let model = MenuModel {
            rows: vec![
                MenuRow::new("关于 nekoland", "", UiAction::AboutSystem, true),
                MenuRow::new(
                    "锁定屏幕",
                    "",
                    UiAction::ActivatePower(PowerAction::Lock),
                    true,
                ),
                MenuRow::new(
                    "睡眠",
                    "",
                    UiAction::ActivatePower(PowerAction::Suspend),
                    true,
                ),
                MenuRow::new("Launchpad", "", UiAction::OpenLaunchpad, true),
                MenuRow::new("窗口列表", "", UiAction::Overview, true),
                MenuRow::new(
                    "重新启动…",
                    "",
                    UiAction::ActivatePower(PowerAction::Reboot),
                    true,
                ),
                MenuRow::new(
                    "关机…",
                    "",
                    UiAction::ActivatePower(PowerAction::PowerOff),
                    true,
                ),
                MenuRow::new(
                    "退出登录…",
                    "",
                    UiAction::ActivatePower(PowerAction::Logout),
                    true,
                ),
            ],
            ..system_model()
        };
        let constraint = egui::vec2(400.0, 400.0);
        let (out, _) = run_ui_frame_full(
            constraint,
            model.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, constraint).expand(0.5);
        assert!(
            bounds.contains_rect(out.content_rect),
            "menu content {:?} escaped constraint {bounds:?}",
            out.content_rect
        );
        assert!(
            out.widgets
                .iter()
                .filter(|widget| bounds.contains_rect(widget.rect))
                .all(|widget| widget.rect.bottom() <= out.content_rect.bottom() + 0.5),
            "a visible menu row escaped the panel"
        );
        assert_eq!(out.widgets.len(), model.rows.len());
        assert!(
            out.content_rect.width() >= MENU_MIN_WIDTH,
            "content-sized menu is below its minimum width"
        );
        assert!(
            out.content_rect.width() < 400.0,
            "content-sized menu expanded to the whole constraint"
        );
    }

    #[test]
    fn wifi_menu_registers_network_rows_and_password() {
        let theme = Theme::resolve(&Default::default(), true);
        let model = wifi_model();
        let constraint = egui::vec2(320.0, 400.0);
        let (out, _) = run_ui_frame_full(
            constraint,
            model.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        assert_layout_invariants(&out, constraint);
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action == UiAction::ToggleWifi)
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action == UiAction::ConnectNetwork("NekoNet".to_owned()))
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action == UiAction::FocusPassword)
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action == UiAction::SubmitNetworkPassword)
        );
    }

    #[test]
    fn long_shortcut_rows_do_not_escape_the_menu() {
        let theme = Theme::resolve(&Default::default(), true);
        let model = MenuModel {
            rows: vec![
                MenuRow::new(
                    "非常非常非常长的窗口标题".repeat(4),
                    "Super+Shift+Ctrl+Alt+Q",
                    UiAction::Consume,
                    true,
                ),
                MenuRow::new("Short", "", UiAction::Consume, false),
            ],
            ..system_model()
        };
        let constraint = egui::vec2(232.0, 300.0);
        let (out, _) = run_ui_frame_full(
            constraint,
            model.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        assert_layout_invariants(&out, constraint);
    }

    #[test]
    fn clicking_a_menu_row_emits_the_row_action() {
        let theme = Theme::resolve(&Default::default(), true);
        let model = system_model();
        let constraint = egui::vec2(240.0, 400.0);
        let (out, _) = run_ui_frame_full(
            constraint,
            model.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        let row = out
            .widgets
            .iter()
            .find(|widget| matches!(widget.action, UiAction::ActivatePower(_)))
            .expect("menu row");
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            model.density,
            theme,
            row,
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        assert!(clicked.actions.contains(&row.action));
    }

    #[test]
    fn measuring_a_wide_menu_is_same_frame_and_idempotent() {
        let theme = Theme::resolve(&Default::default(), true);
        let model = MenuModel {
            rows: vec![
                MenuRow::new(
                    "一个很长很长的菜单项",
                    "Super+Shift+Ctrl+Alt+Q",
                    UiAction::Consume,
                    true,
                ),
                MenuRow::new("设置", "Super", UiAction::Consume, true),
                MenuRow::new("关于", "", UiAction::Consume, true),
            ],
            ..system_model()
        };
        let constraint = egui::vec2(400.0, 400.0);
        assert_multipass_idempotent(constraint, model.density, theme, |ui, icons, out| {
            paint_menu(ui, &model, theme, icons, out);
        });
        let (out, _) = run_ui_frame_full(
            constraint,
            model.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_menu(ui, &model, theme, icons, out),
        );
        assert_layout_invariants(&out, constraint);
        assert!(out.content_rect.width() <= constraint.x);
    }
}
