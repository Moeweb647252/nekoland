//! Control center: main, Wi-Fi, and Bluetooth pages (07 §6, R-UI-8).

use egui::{CornerRadius, Sense, Ui};
use nekoland_shell::{
    UiAction,
    components::TouchMode,
    config::OskMode,
    system::{QuickPage, SystemStatus},
    ui::Density,
};

use crate::{
    IconCache, Theme, UiOutput, Widget, paint_wifi_password,
    widgets::{
        SliderKind, SliderSpec, card_frame, paint_focus_ring, paint_icon, panel_frame, pill_slider,
        split_columns,
    },
};

pub const CONTROL_CENTER_WIDTH: f32 = 320.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ControlCenterState {
    pub page: QuickPage,
    pub density: Density,
    pub system: SystemStatus,
    pub rotation_available: bool,
    pub rotation_locked: bool,
    pub touchscreen: bool,
    pub osk_mode: OskMode,
    pub touch_mode: TouchMode,
    pub virtual_pad_enabled: bool,
    pub password_ssid: Option<String>,
    pub password: String,
    pub focus: usize,
    pub focus_visible: bool,
}

pub fn control_center_content_size(state: &ControlCenterState) -> egui::Vec2 {
    let metrics = crate::Metrics::of(state.density);
    let padding = metrics.panel_padding;
    let controls = metrics.control_height;
    let module_gap = 8.0;
    let inner = padding * 2.0;
    let tile_pair = controls * 2.0 + module_gap;
    let slider_module = controls * 2.0 + metrics.bar_font * 2.0 + module_gap + 16.0;
    let height = match state.page {
        QuickPage::Main => {
            inner
                + tile_pair
                + slider_module * 2.0
                + module_gap * 3.0
                + if state.touchscreen {
                    controls * 2.0 + module_gap * 2.0
                } else {
                    0.0
                }
        }
        QuickPage::Network => {
            inner
                + controls
                + state.system.network.networks.len().min(5) as f32 * controls
                + if state.password_ssid.is_some() {
                    controls * 2.0 + module_gap
                } else {
                    0.0
                }
        }
        QuickPage::Bluetooth => {
            inner
                + controls
                + metrics.bar_font
                + state.system.bluetooth.devices.len().min(6) as f32 * controls
        }
    };
    egui::vec2(CONTROL_CENTER_WIDTH, height.max(180.0))
}

pub fn control_center_height(state: &ControlCenterState) -> f32 {
    control_center_content_size(state).y
}

pub fn paint_control_center(
    ui: &mut Ui,
    view: &ControlCenterState,
    icons: &mut IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        out.actions.push(UiAction::CloseControlCenter);
    }
    if ui.input(|input| input.key_pressed(egui::Key::Tab)) {
        let count = focusable_action_count(view);
        if count > 0 {
            let backwards = ui.input(|input| input.modifiers.shift);
            let delta = if backwards { -1 } else { 1 };
            out.actions.push(UiAction::ControlCenterFocus(
                (view.focus as isize + delta).rem_euclid(count as isize) as usize,
            ));
        }
    }
    let metrics = crate::Metrics::of(view.density);
    let padding = metrics.panel_padding;
    panel_frame(ui, theme, 14, padding, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        match view.page {
            QuickPage::Main => paint_main(ui, view, icons, theme, out),
            QuickPage::Network => paint_network(ui, view, icons, theme, out),
            QuickPage::Bluetooth => paint_bluetooth(ui, view, icons, theme, out),
        }
    });
    out.content_rect = ui.min_rect();
    if view.focus_visible && !ui.ctx().memory(|memory| memory.focused().is_some()) {
        paint_focused_widget(ui, view, theme, out);
    }
    keyboard_activate_focused(ui, view, out);
}

fn focusable_action_count(view: &ControlCenterState) -> usize {
    match view.page {
        QuickPage::Main => 5 + usize::from(view.touchscreen),
        QuickPage::Network => 2,
        QuickPage::Bluetooth => 2,
    }
}

fn keyboard_activate_focused(ui: &mut Ui, view: &ControlCenterState, out: &mut UiOutput) {
    if !view.focus_visible {
        return;
    }
    let enter = ui
        .input(|input| input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space));
    let previous = ui.input(|input| {
        input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowLeft)
    });
    let next = ui.input(|input| {
        input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowRight)
    });
    if !(enter || previous || next) {
        return;
    }
    let Some(widget) = out
        .widgets
        .iter()
        .filter(|widget| focusable_label(widget.action_label))
        .nth(view.focus)
        .cloned()
    else {
        return;
    };
    if enter {
        out.actions.push(widget.action.clone());
    } else {
        let count = focusable_action_count(view);
        if count > 0 {
            let delta = if next { 1 } else { -1 };
            out.actions.push(UiAction::ControlCenterFocus(
                (view.focus as isize + delta).rem_euclid(count as isize) as usize,
            ));
        }
    }
}

fn focusable_label(label: &'static str) -> bool {
    matches!(
        label,
        "control-center.toggle"
            | "control-center.tile"
            | "control-center.slider.brightness"
            | "control-center.slider.volume"
            | "control-center.mute"
            | "control-center.header-toggle"
            | "control-center.network"
            | "control-center.bluetooth-device"
    )
}

fn paint_focused_widget(ui: &mut Ui, view: &ControlCenterState, theme: Theme, out: &UiOutput) {
    let Some(widget) = out
        .widgets
        .iter()
        .filter(|widget| focusable_label(widget.action_label))
        .nth(view.focus)
    else {
        return;
    };
    paint_focus_ring(ui, widget.rect.expand(2.0), 8, theme, true);
}

fn module(ui: &mut Ui, theme: Theme, add_contents: impl FnOnce(&mut Ui)) {
    card_frame(ui, theme, 8.0, add_contents);
}

fn paint_main(
    ui: &mut Ui,
    view: &ControlCenterState,
    icons: &mut IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    let metrics = crate::Metrics::of(view.density);
    let row = metrics.control_height;
    let tile_height = (row * 2.0 + 8.0).max(row * 2.0);
    split_columns(ui, &[1.0, 1.0], 8.0, |column, ui| {
        if column == 0 {
            module(ui, theme, |ui| {
                ui.set_min_height(tile_height);
                network_row(
                    ui,
                    NetworkRowSpec {
                        title: "Wi-Fi",
                        detail: view.system.network.connected.as_deref().unwrap_or(
                            if view.system.network.enabled {
                                "已开启"
                            } else {
                                "已关闭"
                            },
                        ),
                        available: view.system.network.available,
                        enabled: view.system.network.enabled,
                        toggle_action: UiAction::ToggleWifi,
                        page_action: UiAction::NetworkPage,
                    },
                    icons,
                    theme,
                    out,
                );
                network_row(
                    ui,
                    NetworkRowSpec {
                        title: "蓝牙",
                        detail: if view.system.bluetooth.enabled {
                            "已开启"
                        } else {
                            "已关闭"
                        },
                        available: view.system.bluetooth.available,
                        enabled: view.system.bluetooth.enabled,
                        toggle_action: UiAction::ToggleBluetooth,
                        page_action: UiAction::BluetoothPage,
                    },
                    icons,
                    theme,
                    out,
                );
            });
        } else {
            module(ui, theme, |ui| {
                ui.set_min_height(tile_height);
                tile(
                    ui,
                    TileSpec {
                        label: "勿扰",
                        enabled: view.system.do_not_disturb,
                        available: true,
                        action: UiAction::ToggleDoNotDisturb,
                        icon: "bedtime",
                    },
                    theme,
                    out,
                );
                let small = (tile_height - 8.0) * 0.5;
                let mut small_tiles: Vec<(&str, bool, UiAction, &'static str)> = Vec::new();
                if view.rotation_available {
                    small_tiles.push((
                        "旋转",
                        view.rotation_locked,
                        UiAction::ToggleRotationLock,
                        "screen_lock_rotation",
                    ));
                }
                if view.touchscreen {
                    let label = match view.osk_mode {
                        OskMode::Auto => "键盘 自动",
                        OskMode::Always => "键盘 总是",
                        OskMode::Never => "键盘 关闭",
                    };
                    small_tiles.push((
                        label,
                        view.osk_mode != OskMode::Never,
                        UiAction::CycleOsk,
                        "keyboard",
                    ));
                }
                match small_tiles.as_slice() {
                    [] => {}
                    [only] => {
                        tile(
                            ui,
                            TileSpec {
                                label: only.0,
                                enabled: only.1,
                                available: true,
                                action: only.2.clone(),
                                icon: only.3,
                            },
                            theme,
                            out,
                        );
                    }
                    [first, second] => {
                        split_columns(ui, &[1.0, 1.0], 8.0, |index, ui| {
                            let item = if index == 0 { first } else { second };
                            ui.set_min_height(small);
                            tile(
                                ui,
                                TileSpec {
                                    label: item.0,
                                    enabled: item.1,
                                    available: true,
                                    action: item.2.clone(),
                                    icon: item.3,
                                },
                                theme,
                                out,
                            );
                        });
                    }
                    _ => {}
                }
            });
        }
    });
    let muted = view.system.volume.muted;
    for (icon, slider) in [
        (
            "light_mode",
            SliderSpec {
                label: "亮度",
                value: view.system.backlight.percent as f32,
                available: view.system.backlight.available,
                kind: SliderKind::Brightness,
                action_label: "control-center.slider.brightness",
            },
        ),
        (
            if muted { "volume_off" } else { "volume_up" },
            SliderSpec {
                label: "声音",
                value: view.system.volume.percent as f32,
                available: view.system.volume.available,
                kind: SliderKind::Volume,
                action_label: "control-center.slider.volume",
            },
        ),
    ] {
        module(ui, theme, |ui| {
            ui.horizontal(|ui| {
                let volume = slider.kind == SliderKind::Volume;
                let sense = if volume && slider.available {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let size = egui::Vec2::splat(ui.spacing().interact_size.y);
                let (_, response) = ui.allocate_exact_size(size, sense);
                let active = slider.available && !(volume && muted);
                let fill = if active {
                    theme.accent
                } else {
                    theme.surface_3
                };
                let tint = if active {
                    theme.contrast_text()
                } else if slider.available {
                    theme.text
                } else {
                    theme.text_3
                };
                ui.painter()
                    .rect_filled(response.rect, CornerRadius::same(14), fill);
                let icon_rect = response.rect.shrink(8.0);
                paint_icon(ui, icons, icon, icon_rect, tint);
                if volume {
                    if slider.available && response.clicked() {
                        out.actions.push(UiAction::ToggleMute);
                    }
                    out.register(Widget {
                        action: UiAction::ToggleMute,
                        action_label: "control-center.mute",
                        text: "静音".to_owned(),
                        rect: response.rect,
                        icon_rect: Some(icon_rect),
                    });
                }
                ui.label(egui::RichText::new(slider.label).color(theme.text_2));
            });
            pill_slider(ui, out, theme, slider);
        });
    }
    if view.touchscreen {
        module(ui, theme, |ui| {
            tile(
                ui,
                TileSpec {
                    label: if view.virtual_pad_enabled {
                        "虚拟键鼠 已开启"
                    } else {
                        "虚拟键鼠"
                    },
                    enabled: view.virtual_pad_enabled,
                    available: true,
                    action: UiAction::ToggleVirtualPad,
                    icon: "keyboard",
                },
                theme,
                out,
            );
        });
        module(ui, theme, |ui| {
            tile(
                ui,
                TileSpec {
                    label: match view.touch_mode {
                        TouchMode::Mixed => "触控 窗口原生",
                        TouchMode::Touchpad => "触控 整屏触控板",
                    },
                    enabled: view.touch_mode == TouchMode::Touchpad,
                    available: true,
                    action: UiAction::ToggleTouchMode,
                    icon: "grip",
                },
                theme,
                out,
            );
        });
    }
}

struct NetworkRowSpec<'a> {
    title: &'a str,
    detail: &'a str,
    available: bool,
    enabled: bool,
    toggle_action: UiAction,
    page_action: UiAction,
}

fn network_row(
    ui: &mut Ui,
    spec: NetworkRowSpec<'_>,
    icons: &mut IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    let NetworkRowSpec {
        title,
        detail,
        available,
        enabled,
        toggle_action,
        page_action,
    } = spec;
    let height = ui.spacing().interact_size.y;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let toggle = egui::Rect::from_center_size(
        egui::pos2(rect.left() + height * 0.5, rect.center().y),
        egui::Vec2::splat(height * 0.8),
    );
    ui.painter().circle_filled(
        toggle.center(),
        toggle.width() * 0.5,
        if !available {
            theme.surface_3
        } else if enabled {
            theme.accent
        } else {
            theme.surface_3
        },
    );
    paint_icon(
        ui,
        icons,
        if title == "Wi-Fi" {
            if enabled { "wifi" } else { "wifi_off" }
        } else if enabled {
            "bluetooth"
        } else {
            "bluetooth_disabled"
        },
        toggle.shrink(4.0),
        if available {
            theme.contrast_text()
        } else {
            theme.text_3
        },
    );
    let title_rect = egui::Rect::from_min_max(
        egui::pos2(toggle.right() + 8.0, rect.top() + 2.0),
        egui::pos2(rect.right(), rect.center().y),
    );
    let detail_rect =
        egui::Rect::from_min_max(egui::pos2(toggle.right() + 8.0, rect.center().y), rect.max);
    let toggle_response = ui.interact(toggle, egui::Id::unique((title, "toggle")), Sense::click());
    let row_response = ui.interact(
        egui::Rect::from_min_max(egui::pos2(toggle.right() + 4.0, rect.top()), rect.max),
        egui::Id::unique((title, "row-page")),
        Sense::click(),
    );
    ui.painter().text(
        title_rect.left_center(),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size),
        if available { theme.text } else { theme.text_3 },
    );
    ui.painter().text(
        detail_rect.left_center(),
        egui::Align2::LEFT_CENTER,
        detail,
        egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Small].size),
        theme.text_2,
    );
    if row_response.clicked() {
        out.actions.push(page_action.clone());
    }
    let page_rect =
        egui::Rect::from_min_max(egui::pos2(toggle.right() + 4.0, rect.top()), rect.max);
    out.register(Widget {
        action: page_action,
        action_label: "control-center.page",
        text: title.to_owned(),
        rect: page_rect,
        icon_rect: None,
    });
    if toggle_response.clicked() {
        out.actions.push(toggle_action.clone());
    }
    out.register(Widget {
        action: toggle_action,
        action_label: "control-center.toggle",
        text: title.to_owned(),
        rect: toggle,
        icon_rect: Some(toggle),
    });
    let _ = (title_rect, detail_rect);
}

struct TileSpec<'a> {
    label: &'a str,
    enabled: bool,
    available: bool,
    action: UiAction,
    icon: &'static str,
}

fn tile(ui: &mut Ui, spec: TileSpec<'_>, theme: Theme, out: &mut UiOutput) {
    let TileSpec {
        label,
        enabled,
        available,
        action,
        icon,
    } = spec;
    let height = ui.spacing().interact_size.y;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
    if response.hovered() && available {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme.surface_3);
    }
    let icon_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 6.0, rect.center().y - 10.0),
        egui::Vec2::splat(20.0),
    );
    crate::widgets::paint_icon_slot(ui, icon_rect, icon, theme, enabled && available);
    ui.painter().text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Button].size),
        if available { theme.text } else { theme.text_3 },
    );
    let switch = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 20.0, rect.center().y),
        egui::vec2(34.0, 20.0),
    );
    paint_switch_pub(ui, switch, enabled, available, theme);
    if response.clicked() && available {
        out.actions.push(action.clone());
    }
    out.register(Widget {
        action,
        action_label: "control-center.tile",
        text: label.to_owned(),
        rect,
        icon_rect: Some(icon_rect),
    });
}

fn paint_switch_pub(ui: &Ui, rect: egui::Rect, on: bool, available: bool, theme: Theme) {
    ui.painter().rect_filled(
        rect,
        CornerRadius::same((rect.height() * 0.5) as u8),
        if !available {
            theme.surface_3
        } else if on {
            theme.accent
        } else {
            theme.surface_3
        },
    );
    let knob = if on {
        rect.right() - rect.height() * 0.5
    } else {
        rect.left() + rect.height() * 0.5
    };
    ui.painter().circle_filled(
        egui::pos2(knob, rect.center().y),
        rect.height() * 0.36,
        if available { theme.text } else { theme.text_3 },
    );
}

fn paint_network(
    ui: &mut Ui,
    view: &ControlCenterState,
    icons: &mut IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    let toggle = view.system.network.enabled;
    detail_header(
        ui,
        "网络",
        toggle,
        view.system.network.available,
        UiAction::ToggleWifi,
        theme,
        out,
    );
    for network in view.system.network.networks.iter().take(5) {
        let connected = view.system.network.connected.as_deref() == Some(&network.ssid);
        let mut detail = format!("{}", network.strength);
        if network.secured && !network.saved {
            detail.push_str(" 锁");
        }
        if connected {
            detail.push_str(" ✓");
        }
        let action = UiAction::ConnectNetwork(network.ssid.clone());
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme.surface_3);
        }
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            &network.ssid,
            egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size),
            theme.text,
        );
        ui.painter().text(
            rect.right_center(),
            egui::Align2::RIGHT_CENTER,
            detail,
            egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Small].size),
            theme.text_2,
        );
        if response.clicked() {
            out.actions.push(action.clone());
        }
        out.register(Widget {
            action,
            action_label: "control-center.network",
            text: network.ssid.clone(),
            rect,
            icon_rect: None,
        });
    }
    if let Some(ssid) = &view.password_ssid {
        paint_wifi_password(ui, ssid, &view.password, "control-center-wifi", theme, out);
    }
    let _ = icons;
}

fn paint_bluetooth(
    ui: &mut Ui,
    view: &ControlCenterState,
    icons: &mut IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    detail_header(
        ui,
        "蓝牙",
        view.system.bluetooth.enabled,
        view.system.bluetooth.available,
        UiAction::ToggleBluetooth,
        theme,
        out,
    );
    let status = if !view.system.bluetooth.available {
        "BlueZ 不可用".to_owned()
    } else if !view.system.bluetooth.enabled {
        "蓝牙已关闭".to_owned()
    } else if view.system.bluetooth.devices.is_empty() {
        "未发现设备".to_owned()
    } else {
        format!(
            "已连接 {} / {} 台设备",
            view.system.bluetooth.connected,
            view.system.bluetooth.devices.len()
        )
    };
    ui.label(egui::RichText::new(status).small().color(theme.text_2));
    if view.system.bluetooth.available && view.system.bluetooth.enabled {
        for device in view.system.bluetooth.devices.iter().take(6) {
            let action = UiAction::ConnectBluetooth(device.address.clone());
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                Sense::click(),
            );
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), theme.surface_3);
            }
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                &device.name,
                egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size),
                theme.text,
            );
            ui.painter().text(
                rect.right_center(),
                egui::Align2::RIGHT_CENTER,
                if device.connected {
                    "已连接"
                } else {
                    &device.address
                },
                egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Small].size),
                if device.connected {
                    theme.accent
                } else {
                    theme.text_2
                },
            );
            if response.clicked() {
                out.actions.push(action.clone());
            }
            out.register(Widget {
                action,
                action_label: "control-center.bluetooth-device",
                text: device.name.clone(),
                rect,
                icon_rect: None,
            });
        }
    }
    let _ = icons;
}

fn detail_header(
    ui: &mut Ui,
    title: &str,
    on: bool,
    available: bool,
    toggle_action: UiAction,
    theme: Theme,
    out: &mut UiOutput,
) {
    let height = ui.spacing().interact_size.y;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let back = egui::Rect::from_min_size(rect.min, egui::vec2(height, height));
    let back_response = ui.interact(back, egui::Id::unique((title, "back")), Sense::click());
    ui.painter().text(
        back.center(),
        egui::Align2::CENTER_CENTER,
        "‹",
        egui::FontId::proportional(height * 0.7),
        theme.text_2,
    );
    if back_response.clicked() {
        out.actions.push(UiAction::NetworkBack);
    }
    out.register(Widget {
        action: UiAction::NetworkBack,
        action_label: "control-center.back",
        text: "返回".to_owned(),
        rect: back,
        icon_rect: None,
    });
    ui.painter().text(
        egui::pos2(back.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(height * 0.5),
        theme.text,
    );
    let switch = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 20.0, rect.center().y),
        egui::vec2(34.0, 20.0),
    );
    let switch_response = ui.interact(
        switch.expand(6.0),
        egui::Id::unique((title, "toggle")),
        Sense::click(),
    );
    paint_switch_pub(ui, switch, on, available, theme);
    if switch_response.clicked() && available {
        out.actions.push(toggle_action.clone());
    }
    out.register(Widget {
        action: toggle_action,
        action_label: "control-center.header-toggle",
        text: title.to_owned(),
        rect: switch,
        icon_rect: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{
        assert_idle_no_repaint, assert_layout_invariants, click_widget, run_ui_frame_full,
        test_viewport,
    };
    use nekoland_shell::system::{BluetoothDevice, WifiNetwork};

    fn state(page: QuickPage) -> ControlCenterState {
        let mut system = SystemStatus::default();
        system.network.available = true;
        system.bluetooth.available = true;
        system.volume.available = true;
        system.backlight.available = true;
        ControlCenterState {
            page,
            density: Density::Comfortable,
            system,
            rotation_available: true,
            rotation_locked: false,
            touchscreen: true,
            osk_mode: OskMode::Auto,
            touch_mode: TouchMode::Mixed,
            virtual_pad_enabled: false,
            password_ssid: None,
            password: String::new(),
            focus: 0,
            focus_visible: false,
        }
    }

    #[test]
    fn pages_fit_and_are_idle() {
        let theme = Theme::resolve(&Default::default(), true);
        for page in [QuickPage::Main, QuickPage::Network, QuickPage::Bluetooth] {
            let state = state(page);
            let constraint = control_center_content_size(&state);
            let (out, full) = run_ui_frame_full(
                constraint,
                state.density,
                theme,
                Vec::new(),
                |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
            );
            assert_layout_invariants(&out, constraint);
            assert_idle_no_repaint(&full, test_viewport());
        }
    }

    #[test]
    fn unavailable_slider_track_is_visible() {
        let theme = Theme::resolve(&Default::default(), true);
        let mut state = state(QuickPage::Main);
        state.system.backlight.available = false;
        state.system.volume.available = false;
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action_label == "control-center.slider.brightness"),
            "unavailable brightness slider missing"
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action == UiAction::SliderBrightness)
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.action == UiAction::SliderVolume)
        );
    }

    #[test]
    fn left_and_right_columns_are_equal() {
        let theme = Theme::resolve(&Default::default(), true);
        let state = state(QuickPage::Main);
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        let pages = out
            .widgets
            .iter()
            .filter(|widget| widget.action_label == "control-center.page")
            .collect::<Vec<_>>();
        assert_eq!(pages.len(), 2, "expected Wi-Fi and Bluetooth rows");
        assert!(
            (pages[0].rect.width() - pages[1].rect.width()).abs() <= 1.0,
            "columns differ: {:?} vs {:?}",
            pages[0].rect,
            pages[1].rect
        );
    }

    #[test]
    fn touch_mode_tile_is_the_sixth_focus_target_on_touchscreens() {
        let theme = Theme::resolve(&Default::default(), true);
        let state = state(QuickPage::Main);
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        let mode = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::ToggleTouchMode)
            .expect("touch mode tile");
        assert!(focusable_label(mode.action_label));
        assert_eq!(focusable_action_count(&state), 6);
    }

    #[test]
    fn touch_mode_tile_fields_reflect_the_shell_mode() {
        let theme = Theme::resolve(&Default::default(), true);
        let mut state = state(QuickPage::Main);
        state.touch_mode = TouchMode::Touchpad;
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        assert_eq!(
            out.widgets
                .iter()
                .filter(|widget| widget.action == UiAction::ToggleTouchMode)
                .count(),
            1,
            "the mode tile must be registered"
        );
        assert!(
            out.widgets
                .iter()
                .any(|widget| widget.text == "触控 整屏触控板")
        );
    }

    #[test]
    fn touch_mode_press_alone_does_not_emit_an_action() {
        let theme = Theme::resolve(&Default::default(), true);
        let state = state(QuickPage::Main);
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        let mode = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::ToggleTouchMode)
            .expect("touch mode tile")
            .rect;
        let press = egui::Event::PointerButton {
            pos: mode.center(),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        };
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            vec![press],
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        assert!(
            !out.actions.contains(&UiAction::ToggleTouchMode),
            "a press must not toggle the mode before release: {:?}",
            out.actions
        );
    }

    #[test]
    fn every_page_density_and_hardware_combination_fits() {
        let theme = Theme::resolve(&Default::default(), true);
        for page in [QuickPage::Main, QuickPage::Network, QuickPage::Bluetooth] {
            for density in [Density::Compact, Density::Comfortable] {
                for touchscreen in [false, true] {
                    for rotation_available in [false, true] {
                        let mut state = state(page);
                        state.density = density;
                        state.touchscreen = touchscreen;
                        state.rotation_available = rotation_available;
                        if page == QuickPage::Network {
                            state.password_ssid = Some("一个很长很长的网络名称".to_owned());
                            state.system.password_ssid = Some("一个很长很长的网络名称".to_owned());
                            state.system.network.connected =
                                Some("一个很长很长的网络名称".to_owned());
                            state.system.network.networks = vec![
                                WifiNetwork {
                                    ssid: "一个很长很长的网络名称".to_owned(),
                                    strength: 88,
                                    secured: true,
                                    saved: false,
                                },
                                WifiNetwork {
                                    ssid: "Other".to_owned(),
                                    strength: 42,
                                    secured: false,
                                    saved: true,
                                },
                            ];
                        }
                        if page == QuickPage::Bluetooth {
                            state.system.bluetooth.devices = vec![BluetoothDevice {
                                name: "很长很长的蓝牙设备名称".to_owned(),
                                address: "00:11:22:33:44:55".to_owned(),
                                connected: false,
                            }];
                        }
                        for available in [true, false] {
                            state.system.network.available = available;
                            state.system.bluetooth.available = available;
                            state.system.backlight.available = available;
                            state.system.volume.available = available;
                            let constraint = control_center_content_size(&state);
                            let (out, full) = run_ui_frame_full(
                                constraint,
                                density,
                                theme,
                                Vec::new(),
                                |ui, icons, out| {
                                    paint_control_center(ui, &state, icons, theme, out)
                                },
                            );
                            assert_layout_invariants(&out, constraint);
                            assert_idle_no_repaint(&full, test_viewport());
                            if page == QuickPage::Main {
                                let pages = out
                                    .widgets
                                    .iter()
                                    .filter(|widget| widget.action_label == "control-center.page")
                                    .collect::<Vec<_>>();
                                assert_eq!(pages.len(), 2);
                                assert!(
                                    (pages[0].rect.width() - pages[1].rect.width()).abs() <= 1.0,
                                    "columns differ: {:?} vs {:?}",
                                    pages[0].rect,
                                    pages[1].rect
                                );
                                assert!(out.widgets.iter().any(|widget| {
                                    widget.action_label == "control-center.slider.brightness"
                                }));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn unavailable_slider_track_differs_from_its_module_surface() {
        let theme = Theme::resolve(&Default::default(), true);
        let mut state = state(QuickPage::Main);
        state.system.backlight.available = false;
        state.system.volume.available = false;
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        for label in [
            "control-center.slider.brightness",
            "control-center.slider.volume",
        ] {
            let slider = out
                .widgets
                .iter()
                .find(|widget| widget.action_label == label)
                .unwrap_or_else(|| panic!("missing {label}"));
            assert!(
                slider.rect.height() >= crate::Metrics::of(state.density).control_height,
                "disabled {label} has too small a hit target: {:?}",
                slider.rect
            );
        }
        assert_ne!(theme.surface_2, theme.surface_3);
    }

    #[test]
    fn real_clicks_emit_wifi_network_and_password_actions() {
        let theme = Theme::resolve(&Default::default(), true);
        let mut state = state(QuickPage::Main);
        state.system.network.networks = vec![WifiNetwork {
            ssid: "NekoNet".to_owned(),
            strength: 88,
            secured: true,
            saved: false,
        }];
        state.system.network.enabled = true;
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        let toggle = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::ToggleWifi)
            .expect("Wi-Fi toggle");
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            state.density,
            theme,
            toggle,
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        assert!(
            clicked.actions.contains(&UiAction::ToggleWifi),
            "Wi-Fi toggle did not emit ToggleWifi: {:?}",
            clicked.actions
        );

        state.page = QuickPage::Network;
        state.password_ssid = Some("NekoNet".to_owned());
        state.system.network.networks = vec![WifiNetwork {
            ssid: "NekoNet".to_owned(),
            strength: 88,
            secured: true,
            saved: false,
        }];
        let constraint = control_center_content_size(&state);
        let (out, _) = run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
        );
        for (widget, expected) in [
            (
                out.widgets
                    .iter()
                    .find(|widget| widget.action == UiAction::ConnectNetwork("NekoNet".to_owned()))
                    .expect("network row"),
                "ConnectNetwork",
            ),
            (
                out.widgets
                    .iter()
                    .find(|widget| widget.action == UiAction::FocusPassword)
                    .expect("password field"),
                "FocusPassword",
            ),
        ] {
            let clicked = click_widget(
                &egui::Context::default(),
                test_viewport(),
                constraint,
                state.density,
                theme,
                widget,
                |ui, icons, out| paint_control_center(ui, &state, icons, theme, out),
            );
            let emitted = match expected {
                "ConnectNetwork" => clicked.actions.iter().any(
                    |action| matches!(action, UiAction::ConnectNetwork(ssid) if ssid == "NekoNet"),
                ),
                "FocusPassword" => clicked.actions.contains(&UiAction::FocusPassword),
                _ => unreachable!(),
            };
            assert!(
                emitted,
                "clicking {expected} did not emit the expected action: {:?}",
                clicked.actions
            );
        }
    }
}
