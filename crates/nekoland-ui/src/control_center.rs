use std::hash::{Hash, Hasher};

use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{
    UiAction,
    config::OskMode,
    system::{QuickPage, SystemStatus},
    ui::Density,
};

use crate::{Metrics, Theme, Widget};

pub const CONTROL_CENTER_WIDTH: f32 = 320.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ControlCenterState {
    pub width: f32,
    pub height: f32,
    pub page: QuickPage,
    pub density: Density,
    pub system: SystemStatus,
    pub rotation_available: bool,
    pub rotation_locked: bool,
    pub touchscreen: bool,
    pub osk_mode: OskMode,
    pub password_ssid: Option<String>,
    pub password: String,
    pub focus: usize,
}

impl Hash for ControlCenterState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.page.hash(state);
        self.density.hash(state);
        self.rotation_available.hash(state);
        self.rotation_locked.hash(state);
        self.touchscreen.hash(state);
        self.osk_mode.hash(state);
        self.password_ssid.hash(state);
        self.password.hash(state);
        self.focus.hash(state);
        self.system.network.available.hash(state);
        self.system.network.enabled.hash(state);
        self.system.network.connected.hash(state);
        self.system.network.strength.hash(state);
        self.system.network.networks.hash(state);
        self.system.network.scanning.hash(state);
        self.system.network.connecting.hash(state);
        self.system.network.error.hash(state);
        self.system.bluetooth.available.hash(state);
        self.system.bluetooth.enabled.hash(state);
        self.system.bluetooth.connected.hash(state);
        self.system.volume.available.hash(state);
        self.system.volume.percent.to_bits().hash(state);
        self.system.volume.muted.hash(state);
        self.system.backlight.available.hash(state);
        self.system.backlight.percent.to_bits().hash(state);
        self.system.password_ssid.hash(state);
        self.system.do_not_disturb.hash(state);
    }
}

pub fn control_center_height(state: &ControlCenterState, density: Density) -> f32 {
    let _ = density;
    match state.page {
        QuickPage::Main => 280.0,
        QuickPage::Network => {
            let rows = state.system.network.networks.len().min(6) as f32;
            let password = if state.password_ssid.is_some() {
                96.0
            } else {
                0.0
            };
            12.0 + 36.0 + 44.0 + rows * 42.0 + password + 12.0
        }
        QuickPage::Bluetooth => 132.0,
    }
}

pub fn paint_control_center(
    ui: &mut Ui,
    state: &ControlCenterState,
    density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    track_hover: bool,
) {
    let _ = track_hover;
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseControlCenter);
    }
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    let swipe_id = Id::unique("control-center-swipe");
    let swipe = ui.interact(panel, swipe_id, Sense::drag());
    if swipe.drag_started()
        && let Some(position) = ui.input(|input| input.pointer.interact_pos())
    {
        ui.data_mut(|data| data.insert_temp(swipe_id, position));
    }
    if swipe.drag_stopped() {
        let start = ui.data(|data| data.get_temp::<Pos2>(swipe_id));
        let end = ui.input(|input| input.pointer.interact_pos());
        if let (Some(start), Some(end)) = (start, end) {
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            if dy < -80.0 && dx.abs() < dy.abs() * 0.7 {
                clicked.push(UiAction::CloseControlCenter);
            }
        }
        ui.data_mut(|data| data.remove_temp::<Pos2>(swipe_id));
    }
    ui.painter()
        .rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    match state.page {
        QuickPage::Main => paint_main(ui, state, metrics, theme, widgets, clicked),
        QuickPage::Network => paint_network(ui, state, metrics, theme, widgets, clicked),
        QuickPage::Bluetooth => paint_bluetooth(ui, state, metrics, theme, widgets, clicked),
    }
}

fn paint_main(
    ui: &mut Ui,
    state: &ControlCenterState,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    let padding = 12.0;
    let gap = 8.0;
    let left_width = 190.0;
    let right_width = panel.width() - padding * 2.0 - left_width - gap;
    let network = Rect::from_min_size(Pos2::new(padding, padding), Vec2::new(left_width, 112.0));
    let dnd = Rect::from_min_size(
        Pos2::new(network.right() + gap, padding),
        Vec2::new(right_width, 54.0),
    );
    let small_y = dnd.bottom() + gap;
    let small_w = (right_width - gap) * 0.5;
    let rotation = Rect::from_min_size(Pos2::new(dnd.left(), small_y), Vec2::new(small_w, 50.0));
    let osk = Rect::from_min_size(
        Pos2::new(rotation.right() + gap, small_y),
        Vec2::new(small_w, 50.0),
    );
    let display = Rect::from_min_size(
        Pos2::new(padding, network.bottom() + gap),
        Vec2::new(panel.width() - padding * 2.0, 64.0),
    );
    let sound = Rect::from_min_size(
        Pos2::new(padding, display.bottom() + gap),
        Vec2::new(panel.width() - padding * 2.0, 64.0),
    );

    module(ui, network, theme);
    module(ui, dnd, theme);
    if state.rotation_available {
        module(ui, rotation, theme);
    }
    if state.touchscreen {
        module(ui, osk, theme);
    }
    module(ui, display, theme);
    module(ui, sound, theme);

    let row_h = 44.0;
    paint_network_row(
        ui,
        Rect::from_min_size(
            Pos2::new(network.left() + 8.0, network.top() + 8.0),
            Vec2::new(network.width() - 16.0, row_h),
        ),
        "Wi-Fi",
        state
            .system
            .network
            .connected
            .as_deref()
            .unwrap_or(if state.system.network.enabled {
                "已开启"
            } else {
                "已关闭"
            }),
        state.system.network.available,
        state.system.network.enabled,
        UiAction::ToggleWifi,
        UiAction::NetworkPage,
        "wifi",
        metrics,
        theme,
        widgets,
        clicked,
    );
    widgets.push(Widget {
        action: UiAction::NetworkPage,
        action_label: "control-center.page".to_owned(),
        text: "网络列表".to_owned(),
        rect: network,
    });
    paint_network_row(
        ui,
        Rect::from_min_size(
            Pos2::new(network.left() + 8.0, network.top() + 8.0 + row_h),
            Vec2::new(network.width() - 16.0, row_h),
        ),
        "蓝牙",
        if state.system.bluetooth.enabled {
            "已开启"
        } else {
            "已关闭"
        },
        state.system.bluetooth.available,
        state.system.bluetooth.enabled,
        UiAction::ToggleBluetooth,
        UiAction::BluetoothPage,
        "bluetooth",
        metrics,
        theme,
        widgets,
        clicked,
    );

    toggle_tile(
        ui,
        dnd,
        "勿扰",
        state.system.do_not_disturb,
        true,
        UiAction::ToggleDoNotDisturb,
        metrics,
        theme,
        widgets,
        clicked,
    );
    if state.rotation_available {
        toggle_tile(
            ui,
            rotation,
            "旋转",
            state.rotation_locked,
            true,
            UiAction::ToggleRotationLock,
            metrics,
            theme,
            widgets,
            clicked,
        );
    }
    if state.touchscreen {
        let label = match state.osk_mode {
            OskMode::Auto => "键盘 自动",
            OskMode::Always => "键盘 总是",
            OskMode::Never => "键盘 关闭",
        };
        toggle_tile(
            ui,
            osk,
            label,
            state.osk_mode != OskMode::Never,
            true,
            UiAction::CycleOsk,
            metrics,
            theme,
            widgets,
            clicked,
        );
    }

    paint_slider(
        ui,
        display,
        "显示",
        state.system.backlight.percent,
        state.system.backlight.available,
        UiAction::SetBrightness(0),
        "brightness",
        metrics,
        theme,
        widgets,
        clicked,
    );
    let mute = Rect::from_min_size(
        Pos2::new(sound.left() + 12.0, sound.center().y - 14.0),
        Vec2::splat(28.0),
    );
    let mute_response = ui.interact(mute, Id::unique(("control-center", "mute")), Sense::click());
    ui.painter().circle_filled(
        mute.center(),
        13.0,
        if state.system.volume.muted {
            theme.surface_3
        } else {
            theme.accent
        },
    );
    ui.painter().text(
        mute.center(),
        Align2::CENTER_CENTER,
        if state.system.volume.muted {
            "×"
        } else {
            "声"
        },
        FontId::proportional(13.0),
        if state.system.volume.muted {
            theme.text_2
        } else {
            theme.contrast_text()
        },
    );
    if mute_response.clicked() {
        clicked.push(UiAction::ToggleMute);
    }
    widgets.push(Widget {
        action: UiAction::ToggleMute,
        action_label: "control-center.mute".to_owned(),
        text: "静音".to_owned(),
        rect: mute,
    });
    let slider_rect = Rect::from_min_size(
        Pos2::new(mute.right() + 12.0, sound.top() + 18.0),
        Vec2::new(sound.right() - mute.right() - 24.0, 30.0),
    );
    paint_slider_rect(
        ui,
        slider_rect,
        "声音",
        state.system.volume.percent,
        state.system.volume.available,
        "volume",
        metrics,
        theme,
        widgets,
        clicked,
        |value| UiAction::SetVolume((value * 100.0).round() as u8),
    );
}

fn paint_bluetooth(
    ui: &mut Ui,
    state: &ControlCenterState,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    let back = Rect::from_min_size(Pos2::new(12.0, 10.0), Vec2::new(48.0, 32.0));
    let response = ui.interact(
        back,
        Id::unique(("control-center", "bt-back")),
        Sense::click(),
    );
    ui.painter().text(
        Pos2::new(back.left() + 4.0, back.center().y),
        Align2::LEFT_CENTER,
        "‹",
        FontId::proportional(24.0),
        theme.text,
    );
    if response.clicked() {
        clicked.push(UiAction::NetworkBack);
    }
    widgets.push(Widget {
        action: UiAction::NetworkBack,
        action_label: "control-center.back".to_owned(),
        text: "返回".to_owned(),
        rect: back,
    });
    ui.painter().text(
        Pos2::new(72.0, back.center().y),
        Align2::LEFT_CENTER,
        "蓝牙",
        FontId::proportional(15.0),
        theme.text,
    );
    let toggle = Rect::from_min_size(
        Pos2::new(panel.right() - 58.0, back.top() + 4.0),
        Vec2::new(44.0, 24.0),
    );
    paint_toggle(
        ui,
        toggle,
        state.system.bluetooth.enabled,
        state.system.bluetooth.available,
        theme,
    );
    let toggle_response = ui.interact(
        toggle,
        Id::unique(("control-center", "bluetooth-toggle")),
        Sense::click(),
    );
    if toggle_response.clicked() && state.system.bluetooth.available {
        clicked.push(UiAction::ToggleBluetooth);
    }
    widgets.push(Widget {
        action: UiAction::ToggleBluetooth,
        action_label: "control-center.bluetooth-toggle".to_owned(),
        text: "蓝牙".to_owned(),
        rect: toggle,
    });
    let status = if !state.system.bluetooth.available {
        "BlueZ 不可用".to_owned()
    } else if state.system.bluetooth.enabled {
        format!("已连接 {} 台设备", state.system.bluetooth.connected)
    } else {
        "蓝牙已关闭".to_owned()
    };
    ui.painter().text(
        Pos2::new(16.0, 78.0),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(metrics.bar_font),
        if state.system.bluetooth.available {
            theme.text_2
        } else {
            theme.text_3
        },
    );
}

fn paint_network(
    ui: &mut Ui,
    state: &ControlCenterState,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    let back = Rect::from_min_size(Pos2::new(12.0, 10.0), Vec2::new(48.0, 32.0));
    let back_response = ui.interact(back, Id::unique(("control-center", "back")), Sense::click());
    ui.painter().text(
        Pos2::new(back.left() + 4.0, back.center().y),
        Align2::LEFT_CENTER,
        "‹",
        FontId::proportional(24.0),
        theme.text,
    );
    if back_response.clicked() {
        clicked.push(UiAction::NetworkBack);
    }
    widgets.push(Widget {
        action: UiAction::NetworkBack,
        action_label: "control-center.back".to_owned(),
        text: "返回".to_owned(),
        rect: back,
    });
    ui.painter().text(
        Pos2::new(72.0, back.center().y),
        Align2::LEFT_CENTER,
        "网络",
        FontId::proportional(15.0),
        theme.text,
    );
    let toggle = Rect::from_min_size(
        Pos2::new(panel.right() - 58.0, back.top() + 4.0),
        Vec2::new(44.0, 24.0),
    );
    paint_toggle(
        ui,
        toggle,
        state.system.network.enabled,
        state.system.network.available,
        theme,
    );
    let toggle_response = ui.interact(
        toggle,
        Id::unique(("control-center", "wifi-toggle")),
        Sense::click(),
    );
    if toggle_response.clicked() && state.system.network.available {
        clicked.push(UiAction::ToggleWifi);
    }
    widgets.push(Widget {
        action: UiAction::ToggleWifi,
        action_label: "control-center.network-toggle".to_owned(),
        text: "Wi-Fi".to_owned(),
        rect: toggle,
    });

    let mut y = 50.0;
    let row_h = 42.0;
    let max_rows = ((panel.bottom() - y - 12.0) / row_h).floor().max(1.0) as usize;
    for network in state.system.network.networks.iter().take(max_rows.min(6)) {
        let row = Rect::from_min_size(
            Pos2::new(12.0, y),
            Vec2::new(panel.width() - 24.0, row_h - 4.0),
        );
        let response = ui.interact(
            row,
            Id::unique(("control-center", "network", &network.ssid)),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter()
                .rect_filled(row, CornerRadius::same(8), theme.surface_3);
        }
        let connected = state.system.network.connected.as_deref() == Some(&network.ssid);
        ui.painter().text(
            Pos2::new(row.left() + 10.0, row.center().y),
            Align2::LEFT_CENTER,
            &network.ssid,
            FontId::proportional(metrics.bar_font),
            theme.text,
        );
        let mut suffix = format!("{}", network.strength);
        if network.secured && !network.saved {
            suffix.push_str(" 锁");
        }
        if connected {
            suffix.push_str(" ✓");
        }
        ui.painter().text(
            Pos2::new(row.right() - 10.0, row.center().y),
            Align2::RIGHT_CENTER,
            suffix,
            FontId::proportional(metrics.bar_font - 2.0),
            theme.text_2,
        );
        widgets.push(Widget {
            action: UiAction::ConnectNetwork(network.ssid.clone()),
            action_label: "control-center.network".to_owned(),
            text: network.ssid.clone(),
            rect: row,
        });
        if response.clicked() {
            clicked.push(UiAction::ConnectNetwork(network.ssid.clone()));
        }
        y += row_h;
    }
    if let Some(ssid) = &state.password_ssid {
        crate::paint_wifi_password(
            ui,
            ssid,
            &state.password,
            Pos2::new(12.0, y + 4.0),
            panel.width() - 24.0,
            metrics,
            theme,
            "control-center",
            "control-center",
            widgets,
            clicked,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_network_row(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    detail: &str,
    available: bool,
    enabled: bool,
    toggle_action: UiAction,
    page_action: UiAction,
    _name: &str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let toggle = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 18.0),
        Vec2::new(36.0, 36.0),
    );
    paint_toggle(ui, toggle, enabled, available, theme);
    let toggle_response = ui.interact(
        toggle,
        Id::unique(("control-center-row-toggle", title)),
        Sense::click(),
    );
    if toggle_response.clicked() && available {
        clicked.push(toggle_action.clone());
    }
    widgets.push(Widget {
        action: toggle_action,
        action_label: "control-center.toggle".to_owned(),
        text: title.to_owned(),
        rect: toggle,
    });
    let text_rect = Rect::from_min_max(
        Pos2::new(toggle.right() + 10.0, rect.top()),
        rect.right_bottom(),
    );
    let response = ui.interact(
        text_rect,
        Id::unique(("control-center-row-page", title)),
        Sense::click(),
    );
    ui.painter().text(
        Pos2::new(text_rect.left(), rect.center().y - 7.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(metrics.bar_font),
        if available { theme.text } else { theme.text_3 },
    );
    ui.painter().text(
        Pos2::new(text_rect.left(), rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        detail,
        FontId::proportional(metrics.bar_font - 2.0),
        theme.text_2,
    );
    if !matches!(page_action, UiAction::Consume) {
        widgets.push(Widget {
            action: page_action.clone(),
            action_label: "control-center.page".to_owned(),
            text: title.to_owned(),
            rect: text_rect,
        });
        if response.clicked() {
            clicked.push(page_action);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_slider(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    value: f64,
    available: bool,
    _action: UiAction,
    name: &'static str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let slider = Rect::from_min_size(
        Pos2::new(rect.left() + 12.0, rect.top() + 30.0),
        Vec2::new(rect.width() - 24.0, 20.0),
    );
    paint_slider_rect(
        ui,
        slider,
        label,
        value,
        available,
        name,
        metrics,
        theme,
        widgets,
        clicked,
        |value| UiAction::SetBrightness((value * 100.0).round() as u8),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_slider_rect(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    value: f64,
    available: bool,
    name: &'static str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    action: impl Fn(f32) -> UiAction,
) {
    ui.painter().text(
        Pos2::new(rect.left(), rect.top() - 8.0),
        Align2::LEFT_BOTTOM,
        label,
        FontId::proportional(metrics.bar_font - 1.0),
        if available {
            theme.text_2
        } else {
            theme.text_3
        },
    );
    let track = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y + 4.0),
        Vec2::new(rect.width(), 6.0),
    );
    ui.painter().rect_filled(
        track,
        CornerRadius::same(3),
        if available {
            theme.surface_3
        } else {
            theme.surface_2
        },
    );
    let filled = (track.width() * value.clamp(0.0, 1.0) as f32).max(0.0);
    ui.painter().rect_filled(
        Rect::from_min_size(track.min, Vec2::new(filled, track.height())),
        CornerRadius::same(3),
        if available {
            theme.accent
        } else {
            theme.text_3
        },
    );
    if available {
        ui.painter().circle_filled(
            Pos2::new(track.left() + filled, track.center().y),
            7.0,
            theme.text,
        );
    }
    let response = ui.interact(
        rect,
        Id::unique(("control-center-slider", name)),
        Sense::click_and_drag(),
    );
    if available && (response.dragged() || response.clicked()) {
        let pointer = ui.input(|input| input.pointer.interact_pos());
        if let Some(pointer) = pointer {
            let value = ((pointer.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
            clicked.push(action(value));
        }
    }
    widgets.push(Widget {
        action: action(value.clamp(0.0, 1.0) as f32),
        action_label: format!("control-center.slider.{name}"),
        text: label.to_owned(),
        rect: track,
    });
}

#[allow(clippy::too_many_arguments)]
fn toggle_tile(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    enabled: bool,
    available: bool,
    action: UiAction,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let response = ui.interact(
        rect,
        Id::unique(("control-center-tile", label)),
        Sense::click(),
    );
    if response.hovered() && available {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), theme.surface_3);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 10.0, rect.bottom() - 12.0),
        Align2::LEFT_BOTTOM,
        label,
        FontId::proportional(metrics.bar_font - 1.0),
        if available { theme.text } else { theme.text_3 },
    );
    let dot = Pos2::new(rect.left() + 18.0, rect.top() + 18.0);
    ui.painter().circle_filled(
        dot,
        6.0,
        if enabled && available {
            theme.accent
        } else {
            theme.text_3
        },
    );
    widgets.push(Widget {
        action: action.clone(),
        action_label: "control-center.tile".to_owned(),
        text: label.to_owned(),
        rect,
    });
    if response.clicked() && available {
        clicked.push(action);
    }
}

fn paint_toggle(ui: &mut Ui, rect: Rect, on: bool, available: bool, theme: Theme) {
    let bg = if !available {
        theme.surface_2
    } else if on {
        theme.accent
    } else {
        theme.surface_3
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(rect.height() as u8 / 2), bg);
    let knob_x = if on {
        rect.right() - rect.height() * 0.5
    } else {
        rect.left() + rect.height() * 0.5
    };
    ui.painter().circle_filled(
        Pos2::new(knob_x, rect.center().y),
        rect.height() * 0.38,
        if available { theme.text } else { theme.text_3 },
    );
}

fn module(ui: &mut Ui, rect: Rect, theme: Theme) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(12), theme.surface_2);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_visuals;

    fn state() -> ControlCenterState {
        ControlCenterState {
            width: CONTROL_CENTER_WIDTH,
            height: 280.0,
            page: QuickPage::Main,
            density: Density::Comfortable,
            system: SystemStatus::default(),
            rotation_available: false,
            rotation_locked: false,
            touchscreen: true,
            osk_mode: OskMode::Auto,
            password_ssid: None,
            password: String::new(),
            focus: 0,
        }
    }

    #[test]
    fn pointer_down_and_up_on_do_not_disturb_tile_clicks_it() {
        let ctx = egui::Context::default();
        ctx.memory_mut(|memory| memory.set_everything_is_visible(true));
        ctx.set_visuals(theme_visuals(
            Theme::resolve(&Default::default(), true),
            Density::Comfortable,
        ));
        let view = state();
        let point = egui::pos2(236.0, 39.0);
        assert!(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height)).contains(point)
        );
        let mut clicks = Vec::new();
        let viewport = egui::ViewportId::from_hash_of("control-center-test");
        for frame in 0..3 {
            let events = if frame == 0 {
                Vec::new()
            } else if frame == 1 {
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ]
            } else {
                vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }]
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(view.width, view.height),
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
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_control_center(
                    ui,
                    &view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicks,
                    false,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicks
                .iter()
                .any(|action| matches!(action, UiAction::ToggleDoNotDisturb)),
            "tile was not clicked: {clicks:?}"
        );
    }
}
