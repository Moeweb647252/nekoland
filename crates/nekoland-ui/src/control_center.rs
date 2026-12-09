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

use crate::{IconCache, Metrics, Theme, Widget, touch_target};

pub const CONTROL_CENTER_WIDTH: f32 = 320.0;

fn rect(rect: nekoland_shell::geometry::Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(rect.x as f32, rect.y as f32),
        Vec2::new(rect.width as f32, rect.height as f32),
    )
}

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
    pub virtual_pad_enabled: bool,
    pub password_ssid: Option<String>,
    pub password: String,
    pub focus: usize,
    pub focus_visible: bool,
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
        self.virtual_pad_enabled.hash(state);
        self.password_ssid.hash(state);
        self.password.hash(state);
        self.focus.hash(state);
        self.focus_visible.hash(state);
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

pub fn control_center_height(state: &ControlCenterState) -> f32 {
    nekoland_shell::ui::ControlCenterMetrics::of(
        state.page,
        state.system.network.networks.len(),
        state.password_ssid.is_some(),
        state.density,
    )
    .height
}

#[allow(clippy::too_many_arguments)]
pub fn paint_control_center(
    ui: &mut Ui,
    state: &ControlCenterState,
    density: Density,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    track_hover: bool,
    icons: &mut IconCache,
) {
    let _ = track_hover;
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseControlCenter);
    }
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    let swipe_id = Id::unique("control-center-swipe");
    let swipe = ui.interact(panel, swipe_id, Sense::drag());
    ui.painter()
        .rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    let focus_targets = match state.page {
        QuickPage::Main => paint_main(ui, state, metrics, theme, widgets, clicked, icons),
        QuickPage::Network => paint_network(ui, state, metrics, theme, widgets, clicked, icons),
        QuickPage::Bluetooth => paint_bluetooth(ui, state, metrics, theme, widgets, clicked, icons),
    };
    let text_edit_focused = ui.ctx().text_edit_focused();
    if !text_edit_focused {
        handle_keyboard_focus(ui, state, &focus_targets, clicked);
    }
    if !text_edit_focused
        && state.focus_visible
        && let Some(target) =
            focus_targets.get(state.focus.min(focus_targets.len().saturating_sub(1)))
    {
        paint_focus_ring(ui, target, theme);
    }
    if ui.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|position| panel.contains(position))
    }) && state.focus_visible
    {
        clicked.push(UiAction::ControlCenterFocusVisible(false));
    }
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
}

#[derive(Debug, Clone)]
struct FocusTarget {
    rect: Rect,
    radius: u8,
    action: UiAction,
}

fn handle_keyboard_focus(
    ui: &mut Ui,
    state: &ControlCenterState,
    targets: &[FocusTarget],
    clicked: &mut Vec<UiAction>,
) {
    if targets.is_empty() {
        return;
    }
    let index = state.focus.min(targets.len() - 1);
    let previous = ui.input(|input| {
        input.key_pressed(Key::ArrowLeft)
            || input.key_pressed(Key::ArrowUp)
            || (input.key_pressed(Key::Tab) && input.modifiers.shift)
    });
    let next = ui.input(|input| {
        input.key_pressed(Key::ArrowRight)
            || input.key_pressed(Key::ArrowDown)
            || (input.key_pressed(Key::Tab) && !input.modifiers.shift)
    });
    if previous {
        clicked.push(UiAction::ControlCenterFocus(
            (index + targets.len() - 1) % targets.len(),
        ));
    } else if next {
        clicked.push(UiAction::ControlCenterFocus((index + 1) % targets.len()));
    }
    if ui.input(|input| input.key_pressed(Key::Space) || input.key_pressed(Key::Enter)) {
        clicked.push(targets[index].action.clone());
    }
}

fn paint_focus_ring(ui: &mut Ui, target: &FocusTarget, theme: Theme) {
    let id = Id::unique(("control-center-focus", target.action_label()));
    let response = ui.interact(target.rect, id, Sense::focusable_noninteractive());
    if !response.has_focus() {
        response.request_focus();
    }
    ui.painter().rect_stroke(
        target.rect,
        CornerRadius::same(target.radius),
        Stroke::new(2.0, theme.accent),
        StrokeKind::Inside,
    );
}

impl FocusTarget {
    fn action_label(&self) -> &'static str {
        match &self.action {
            UiAction::ToggleWifi => "wifi",
            UiAction::ToggleBluetooth => "bluetooth",
            UiAction::ToggleDoNotDisturb => "do-not-disturb",
            UiAction::ToggleRotationLock => "rotation",
            UiAction::CycleOsk => "osk",
            UiAction::ToggleVirtualPad => "virtual-pad",
            UiAction::ToggleMute => "mute",
            UiAction::NetworkBack => "back",
            UiAction::ConnectNetwork(_) => "network",
            UiAction::SetBrightness(_) => "brightness",
            UiAction::SetVolume(_) => "volume",
            _ => "control",
        }
    }
}

fn paint_main(
    ui: &mut Ui,
    state: &ControlCenterState,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
) -> Vec<FocusTarget> {
    let layout = nekoland_shell::ui::ControlCenterMetrics::of(
        state.page,
        state.system.network.networks.len(),
        state.password_ssid.is_some(),
        state.density,
    );
    let rects = layout.main_rects_with_availability(state.rotation_available, state.touchscreen);
    let network = rect(rects.network);
    let dnd = rect(rects.dnd);
    let rotation = rect(rects.rotation);
    let osk = rect(rects.osk);
    let display = rect(rects.display);
    let sound = rect(rects.sound);
    let virtual_pad = rect(rects.virtual_pad);

    module(ui, network, theme);
    module(ui, dnd, theme);
    if state.rotation_available {
        module(ui, rotation, theme);
    }
    if state.touchscreen {
        module(ui, osk, theme);
        module(ui, virtual_pad, theme);
    }
    module(ui, display, theme);
    module(ui, sound, theme);

    let mut focus_targets = Vec::new();
    let first_row = rect(layout.network_module_row_rect());
    let network_row = first_row;
    let wifi_toggle = paint_network_row(
        ui,
        network_row,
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
        if state.system.network.enabled {
            "wifi"
        } else {
            "wifi_off"
        },
        metrics,
        theme,
        widgets,
        clicked,
        icons,
    );
    if state.system.network.available {
        focus_targets.push(FocusTarget {
            rect: wifi_toggle,
            radius: (wifi_toggle.height() * 0.5) as u8,
            action: UiAction::ToggleWifi,
        });
    }
    let bluetooth_row = Rect::from_min_size(
        Pos2::new(first_row.left(), first_row.top() + layout.row_height),
        first_row.size(),
    );
    widgets.push(Widget {
        action: UiAction::NetworkPage,
        action_label: "control-center.page".to_owned(),
        text: "网络列表".to_owned(),
        rect: Rect::from_min_max(
            Pos2::new(first_row.left() + 48.0, first_row.top()),
            Pos2::new(first_row.right(), first_row.bottom()),
        ),
        icon_rect: None,
    });
    let bluetooth_toggle = paint_network_row(
        ui,
        bluetooth_row,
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
        if state.system.bluetooth.enabled {
            "bluetooth"
        } else {
            "bluetooth_disabled"
        },
        metrics,
        theme,
        widgets,
        clicked,
        icons,
    );
    if state.system.bluetooth.available {
        focus_targets.push(FocusTarget {
            rect: bluetooth_toggle,
            radius: (bluetooth_toggle.height() * 0.5) as u8,
            action: UiAction::ToggleBluetooth,
        });
    }

    toggle_tile(
        ui,
        dnd,
        "勿扰",
        state.system.do_not_disturb,
        true,
        UiAction::ToggleDoNotDisturb,
        "bedtime",
        metrics,
        theme,
        widgets,
        clicked,
        icons,
    );
    focus_targets.push(FocusTarget {
        rect: dnd,
        radius: 12,
        action: UiAction::ToggleDoNotDisturb,
    });
    if state.rotation_available {
        toggle_tile(
            ui,
            rotation,
            "旋转",
            state.rotation_locked,
            true,
            UiAction::ToggleRotationLock,
            "screen_lock_rotation",
            metrics,
            theme,
            widgets,
            clicked,
            icons,
        );
        focus_targets.push(FocusTarget {
            rect: rotation,
            radius: 12,
            action: UiAction::ToggleRotationLock,
        });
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
            "keyboard",
            metrics,
            theme,
            widgets,
            clicked,
            icons,
        );
        focus_targets.push(FocusTarget {
            rect: osk,
            radius: 12,
            action: UiAction::CycleOsk,
        });
    }

    paint_slider(
        ui,
        display,
        "亮度",
        state.system.backlight.percent,
        state.system.backlight.available,
        UiAction::SetBrightness(0),
        "brightness",
        "light_mode",
        metrics,
        theme,
        widgets,
        clicked,
        icons,
    );
    let line_y = sound.top() + metrics.bar_font + 24.0;
    let mute = Rect::from_center_size(
        Pos2::new(sound.left() + 12.0 + 14.0, line_y),
        Vec2::splat(28.0),
    );
    let mute_hit = touch_target(mute, metrics.control_height, sound);
    let mute_response = ui.interact(
        mute_hit,
        Id::unique(("control-center", "mute")),
        Sense::click(),
    );
    ui.painter().circle_filled(
        mute.center(),
        13.0,
        if state.system.volume.muted {
            theme.surface_3
        } else {
            theme.accent
        },
    );
    paint_centered_icon(
        ui,
        icons,
        if state.system.volume.muted {
            "volume_off"
        } else {
            "volume_up"
        },
        mute.center(),
        18.0,
        if state.system.volume.muted {
            theme.text_2
        } else {
            theme.contrast_text()
        },
    );
    if mute_response.clicked() && state.system.volume.available {
        clicked.push(UiAction::ToggleMute);
    }
    widgets.push(Widget {
        action: UiAction::ToggleMute,
        action_label: "control-center.mute".to_owned(),
        text: "静音".to_owned(),
        rect: mute,
        icon_rect: Some(Rect::from_center_size(mute.center(), Vec2::splat(18.0))),
    });
    if state.system.volume.available {
        focus_targets.push(FocusTarget {
            rect: mute,
            radius: (mute.height() * 0.5) as u8,
            action: UiAction::ToggleMute,
        });
    }
    let header = Rect::from_min_size(
        Pos2::new(sound.left() + 12.0, sound.top() + 8.0),
        Vec2::new(sound.width() - 24.0, metrics.bar_font + 4.0),
    );
    let slider_rect = Rect::from_center_size(
        Pos2::new(
            (mute.right() + 12.0 + sound.right() - 12.0) * 0.5,
            sound.top() + metrics.bar_font + 24.0,
        ),
        Vec2::new(sound.right() - 12.0 - mute.right() - 12.0, 30.0),
    );
    paint_slider_rect(
        ui,
        header,
        slider_rect,
        "声音",
        state.system.volume.percent,
        state.system.volume.available,
        "volume",
        "volume_up",
        metrics,
        theme,
        widgets,
        clicked,
        icons,
        |value| UiAction::SetVolume((value * 100.0).round() as u8),
    );
    if state.touchscreen {
        let label = if state.virtual_pad_enabled {
            "虚拟键鼠 已开启"
        } else {
            "虚拟键鼠"
        };
        toggle_tile(
            ui,
            virtual_pad,
            label,
            state.virtual_pad_enabled,
            true,
            UiAction::ToggleVirtualPad,
            "keyboard",
            metrics,
            theme,
            widgets,
            clicked,
            icons,
        );
        focus_targets.push(FocusTarget {
            rect: virtual_pad,
            radius: 12,
            action: UiAction::ToggleVirtualPad,
        });
    }
    focus_targets
}

fn paint_bluetooth(
    ui: &mut Ui,
    state: &ControlCenterState,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
) -> Vec<FocusTarget> {
    let layout = nekoland_shell::ui::ControlCenterMetrics::of(
        state.page,
        state.system.network.networks.len(),
        state.password_ssid.is_some(),
        state.density,
    );
    let back = rect(layout.back_rect());
    let header_bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, layout.row_height));
    let back_hit = touch_target(back, metrics.control_height, header_bounds);
    let response = ui.interact(
        back_hit,
        Id::unique(("control-center", "bt-back")),
        Sense::click(),
    );
    paint_centered_icon(ui, icons, "chevron_left", back.center(), 20.0, theme.text);
    if response.clicked() {
        clicked.push(UiAction::NetworkBack);
    }
    widgets.push(Widget {
        action: UiAction::NetworkBack,
        action_label: "control-center.back".to_owned(),
        text: "返回".to_owned(),
        rect: back,
        icon_rect: None,
    });
    ui.painter().text(
        Pos2::new(72.0, back.center().y),
        Align2::LEFT_CENTER,
        "蓝牙",
        FontId::proportional(15.0),
        theme.text,
    );
    let toggle = rect(layout.header_toggle_rect());
    let toggle_hit = touch_target(toggle, metrics.control_height, header_bounds);
    paint_toggle(
        ui,
        toggle,
        state.system.bluetooth.enabled,
        state.system.bluetooth.available,
        theme,
    );
    let toggle_response = ui.interact(
        toggle_hit,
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
        icon_rect: None,
    });
    let status = if !state.system.bluetooth.available {
        "BlueZ 不可用".to_owned()
    } else if state.system.bluetooth.enabled {
        format!("已连接 {} 台设备", state.system.bluetooth.connected)
    } else {
        "蓝牙已关闭".to_owned()
    };
    ui.painter().text(
        Pos2::new(
            layout.padding,
            (layout.back_rect().y + layout.back_rect().height) as f32 + layout.padding,
        ),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(metrics.bar_font),
        if state.system.bluetooth.available {
            theme.text_2
        } else {
            theme.text_3
        },
    );
    let mut focus_targets = vec![FocusTarget {
        rect: back,
        radius: 8,
        action: UiAction::NetworkBack,
    }];
    if state.system.bluetooth.available {
        focus_targets.push(FocusTarget {
            rect: toggle,
            radius: 12,
            action: UiAction::ToggleBluetooth,
        });
    }
    focus_targets
}

fn paint_network(
    ui: &mut Ui,
    state: &ControlCenterState,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
) -> Vec<FocusTarget> {
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    let layout = nekoland_shell::ui::ControlCenterMetrics::of(
        state.page,
        state.system.network.networks.len(),
        state.password_ssid.is_some(),
        state.density,
    );
    let back = rect(layout.back_rect());
    let header_bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, layout.row_height));
    let back_hit = touch_target(back, metrics.control_height, header_bounds);
    let back_response = ui.interact(
        back_hit,
        Id::unique(("control-center", "back")),
        Sense::click(),
    );
    paint_centered_icon(ui, icons, "chevron_left", back.center(), 20.0, theme.text);
    if back_response.clicked() {
        clicked.push(UiAction::NetworkBack);
    }
    widgets.push(Widget {
        action: UiAction::NetworkBack,
        action_label: "control-center.back".to_owned(),
        text: "返回".to_owned(),
        rect: back,
        icon_rect: None,
    });
    ui.painter().text(
        Pos2::new(72.0, back.center().y),
        Align2::LEFT_CENTER,
        "网络",
        FontId::proportional(15.0),
        theme.text,
    );
    let toggle = rect(layout.header_toggle_rect());
    let toggle_hit = touch_target(toggle, metrics.control_height, header_bounds);
    paint_toggle(
        ui,
        toggle,
        state.system.network.enabled,
        state.system.network.available,
        theme,
    );
    let toggle_response = ui.interact(
        toggle_hit,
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
        icon_rect: None,
    });

    let rows_top = layout.network_rows_top();
    let mut focus_targets = vec![FocusTarget {
        rect: back,
        radius: 8,
        action: UiAction::NetworkBack,
    }];
    if state.system.network.available {
        focus_targets.push(FocusTarget {
            rect: toggle,
            radius: 12,
            action: UiAction::ToggleWifi,
        });
    }
    let row_h = layout.row_height;
    let password = layout.password_height;
    let max_rows = ((panel.bottom() - rows_top as f32 - password - layout.padding - 4.0) / row_h)
        .floor()
        .max(1.0) as usize;
    for (index, network) in state
        .system
        .network
        .networks
        .iter()
        .take(max_rows.min(6))
        .enumerate()
    {
        let row = rect(layout.network_row_rect(index));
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
            icon_rect: None,
        });
        focus_targets.push(FocusTarget {
            rect: row,
            radius: 8,
            action: UiAction::ConnectNetwork(network.ssid.clone()),
        });
        if response.clicked() {
            clicked.push(UiAction::ConnectNetwork(network.ssid.clone()));
        }
    }
    if let Some(ssid) = &state.password_ssid {
        crate::paint_wifi_password_in(
            ui,
            ssid,
            &state.password,
            rect(layout.network_password_rect()),
            metrics,
            theme,
            "control-center",
            "control-center",
            widgets,
            clicked,
        );
    }
    focus_targets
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
    name: &'static str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
) -> Rect {
    let toggle = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 18.0),
        Vec2::new(36.0, 36.0),
    );
    let toggle_hit = touch_target(toggle, metrics.control_height, rect);
    ui.painter().circle_filled(
        toggle.center(),
        toggle.width() * 0.5,
        if !available {
            theme.surface_2
        } else if enabled {
            theme.accent
        } else {
            theme.surface_3
        },
    );
    paint_centered_icon(
        ui,
        icons,
        name,
        toggle.center(),
        22.0,
        if available && enabled {
            theme.contrast_text()
        } else if available {
            theme.text
        } else {
            theme.text_3
        },
    );
    let toggle_response = ui.interact(
        toggle_hit,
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
        icon_rect: Some(Rect::from_center_size(toggle.center(), Vec2::splat(20.0))),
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
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(page_action);
        }
    }
    toggle_hit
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
    icon_name: &'static str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
) {
    let header = Rect::from_min_size(
        Pos2::new(rect.left() + 12.0, rect.top() + 8.0),
        Vec2::new(rect.width() - 24.0, metrics.bar_font + 4.0),
    );
    let slider = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + metrics.bar_font + 24.0),
        Vec2::new(rect.width() - 24.0, 30.0),
    );
    paint_slider_rect(
        ui,
        header,
        slider,
        label,
        value,
        available,
        name,
        icon_name,
        metrics,
        theme,
        widgets,
        clicked,
        icons,
        |value| UiAction::SetBrightness((value * 100.0).round() as u8),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_slider_rect(
    ui: &mut Ui,
    header: Rect,
    rect: Rect,
    label: &str,
    value: f64,
    available: bool,
    name: &'static str,
    icon_name: &'static str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
    action: impl Fn(f32) -> UiAction,
) {
    let icon_rect = Rect::from_center_size(
        Pos2::new(header.left() + 9.0, header.center().y),
        Vec2::splat(16.0),
    );
    paint_centered_icon(
        ui,
        icons,
        if icon_name == "volume_up" {
            if value <= 0.0 {
                "volume_off"
            } else {
                "volume_up"
            }
        } else {
            icon_name
        },
        icon_rect.center(),
        icon_rect.width(),
        if available {
            theme.text_2
        } else {
            theme.text_3
        },
    );
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, header.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(metrics.bar_font - 1.0),
        if available {
            theme.text_2
        } else {
            theme.text_3
        },
    );
    let track = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y),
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
        rect: response.rect,
        icon_rect: Some(icon_rect),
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
    icon_name: &'static str,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    icons: &mut IconCache,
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
    let icon_center = Pos2::new(rect.left() + 18.0, rect.top() + 18.0);
    let icon_rect = Rect::from_center_size(icon_center, Vec2::splat(20.0));
    paint_centered_icon(
        ui,
        icons,
        icon_name,
        icon_center,
        20.0,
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
        icon_rect: Some(icon_rect),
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

fn paint_centered_icon(
    ui: &mut Ui,
    icons: &mut IconCache,
    name: &'static str,
    center: Pos2,
    size: f32,
    color: egui::Color32,
) {
    let pixels = (size * ui.ctx().pixels_per_point()).ceil().max(8.0) as u32;
    if let Some(texture) = icons.texture(ui.ctx(), name, pixels) {
        ui.painter().image(
            texture,
            Rect::from_center_size(center, Vec2::splat(size)),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_visuals;

    fn state() -> ControlCenterState {
        let mut system = SystemStatus::default();
        system.network.available = true;
        system.bluetooth.available = true;
        system.volume.available = true;
        system.backlight.available = true;
        ControlCenterState {
            width: CONTROL_CENTER_WIDTH,
            height: 280.0,
            page: QuickPage::Main,
            density: Density::Comfortable,
            system,
            rotation_available: false,
            rotation_locked: false,
            touchscreen: true,
            osk_mode: OskMode::Auto,
            virtual_pad_enabled: false,
            password_ssid: None,
            password: String::new(),
            focus: 0,
            focus_visible: false,
        }
    }

    #[test]
    fn height_uses_the_view_density_not_the_painter_argument() {
        let mut view = state();
        view.density = Density::Compact;
        let compact = control_center_height(&view);
        view.density = Density::Comfortable;
        let comfortable = control_center_height(&view);
        assert!(
            comfortable > compact,
            "control-center height must follow the View density: {compact} vs {comfortable}"
        );
    }

    #[test]
    fn every_page_fits_the_shell_reserved_height() {
        for density in [Density::Compact, Density::Comfortable] {
            for (page, networks, password) in [
                (QuickPage::Main, 0, false),
                (QuickPage::Network, 3, false),
                (QuickPage::Network, 6, true),
                (QuickPage::Bluetooth, 0, false),
            ] {
                let layout =
                    nekoland_shell::ui::ControlCenterMetrics::of(page, networks, password, density);
                let mut view = state();
                view.page = page;
                view.density = density;
                view.system.network.networks = (0..networks)
                    .map(|index| nekoland_shell::system::WifiNetwork {
                        ssid: format!("network-{index}"),
                        strength: 80,
                        secured: false,
                        saved: false,
                    })
                    .collect();
                view.password_ssid = password.then(|| "network-0".to_owned());
                view.height = layout.height;
                let (widgets, _) =
                    crate::run_ui_frame(layout.width, layout.height, |ui, widgets, clicked| {
                        let mut icons = IconCache::default();
                        paint_control_center(
                            ui,
                            &view,
                            density,
                            Theme::resolve(&Default::default(), true),
                            widgets,
                            clicked,
                            false,
                            &mut icons,
                        );
                    });
                assert!(
                    widgets
                        .iter()
                        .all(|widget| widget.icon_rect.unwrap_or(widget.rect).max.y
                            <= layout.height + 0.01),
                    "{page:?}/{density:?}: controls escaped {height}: {widgets:?}",
                    height = layout.height
                );
            }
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
            let mut icons = IconCache::default();
            let output = ctx.run_ui(input, |ui| {
                paint_control_center(
                    ui,
                    &view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicks,
                    false,
                    &mut icons,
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

    #[test]
    fn a_single_small_tile_spans_the_right_column() {
        let layout = nekoland_shell::ui::ControlCenterMetrics::of(
            QuickPage::Main,
            0,
            false,
            Density::Comfortable,
        );
        let rects = layout.main_rects_with_availability(false, true);
        assert_eq!(rects.osk.width, rects.dnd.width);
        assert_eq!(rects.osk.x, rects.dnd.x);
        assert_eq!((rects.rotation.width, rects.rotation.height), (0.0, 0.0));

        let rects = layout.main_rects_with_availability(true, false);
        assert_eq!(rects.rotation.width, rects.dnd.width);
        assert_eq!(rects.rotation.x, rects.dnd.x);
        assert_eq!((rects.osk.width, rects.osk.height), (0.0, 0.0));
    }

    #[test]
    fn module_icons_have_geometry_and_follow_availability() {
        let view = state();
        let ctx = egui::Context::default();
        let mut widgets = Vec::new();
        let mut icons = IconCache::default();
        let viewport = egui::ViewportId::from_hash_of("control-center-icons");
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(view.width, 280.0),
            )),
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                inner_rect: input.screen_rect,
                ..Default::default()
            },
        );
        let output = ctx.run_ui(input, |ui| {
            paint_control_center(
                ui,
                &view,
                view.density,
                Theme::resolve(&Default::default(), true),
                &mut widgets,
                &mut Vec::new(),
                false,
                &mut icons,
            );
        });
        output.drop_without_applying_deltas();
        for action in [
            UiAction::ToggleWifi,
            UiAction::ToggleBluetooth,
            UiAction::ToggleDoNotDisturb,
            UiAction::ToggleMute,
            UiAction::SetBrightness(0),
            UiAction::SetVolume(0),
        ] {
            let widget = widgets
                .iter()
                .find(|widget| widget.action == action)
                .unwrap_or_else(|| panic!("missing widget for {action:?}"));
            assert!(
                widget.icon_rect.is_some(),
                "missing icon rectangle for {action:?}"
            );
        }
        let brightness = widgets
            .iter()
            .find(|widget| widget.text == "亮度")
            .expect("brightness label");
        let volume = widgets
            .iter()
            .find(|widget| widget.text == "声音")
            .expect("volume label");
        assert!(
            brightness.rect.left() <= volume.rect.left() + 24.0,
            "slider headers should share the module inset: {brightness:?} vs {volume:?}"
        );
        assert!(brightness.icon_rect.unwrap().center().x < brightness.rect.left() + 20.0);
    }

    fn key_actions(state: &ControlCenterState, events: &[egui::Event]) -> Vec<UiAction> {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("control-center-keys");
        let mut clicked = Vec::new();
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(state.width, state.height),
            )),
            events: events.to_vec(),
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                inner_rect: input.screen_rect,
                ..Default::default()
            },
        );
        let mut icons = IconCache::default();
        let output = ctx.run_ui(input, |ui| {
            paint_control_center(
                ui,
                state,
                state.density,
                Theme::resolve(&Default::default(), true),
                &mut Vec::new(),
                &mut clicked,
                false,
                &mut icons,
            );
        });
        output.drop_without_applying_deltas();
        clicked
    }

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn arrows_move_between_visible_modules_and_space_activates_the_selected_one() {
        let mut view = state();
        view.rotation_available = true;
        view.focus_visible = true;
        assert_eq!(
            key_actions(&view, &[key(Key::ArrowRight)]),
            vec![UiAction::ControlCenterFocus(1)]
        );
        // Wi-Fi, Bluetooth, DND, rotation, OSK, mute, virtual_pad
        view.focus = 2;
        assert_eq!(
            key_actions(&view, &[key(Key::Space)]),
            vec![UiAction::ToggleDoNotDisturb]
        );
        view.focus = 6;
        assert_eq!(
            key_actions(&view, &[key(Key::ArrowRight)]),
            vec![UiAction::ControlCenterFocus(0)]
        );
    }

    #[test]
    fn unavailable_services_are_omitted_from_the_focus_list() {
        let mut view = state();
        view.system.network.available = false;
        view.system.bluetooth.available = false;
        view.system.volume.available = false;
        view.touchscreen = false;
        assert_eq!(
            key_actions(&view, &[key(Key::ArrowRight)]),
            vec![UiAction::ControlCenterFocus(0)]
        );
    }

    #[test]
    fn pointer_press_requests_that_the_keyboard_focus_ring_not_be_painted() {
        let mut view = state();
        view.focus_visible = true;
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("control-center-pointer-focus");
        let point = egui::pos2(236.0, 39.0);
        let mut clicked = Vec::new();
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(view.width, view.height),
            )),
            events: vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                inner_rect: input.screen_rect,
                ..Default::default()
            },
        );
        let mut icons = IconCache::default();
        let output = ctx.run_ui(input, |ui| {
            paint_control_center(
                ui,
                &view,
                view.density,
                Theme::resolve(&Default::default(), true),
                &mut Vec::new(),
                &mut clicked,
                false,
                &mut icons,
            );
        });
        output.drop_without_applying_deltas();
        assert!(
            clicked
                .iter()
                .any(|action| matches!(action, UiAction::ControlCenterFocusVisible(false)))
        );
    }

    #[test]
    fn background_swipe_up_closes_the_panel() {
        let view = state();
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("control-center-swipe-test");
        let start = egui::pos2(8.0, 268.0);
        let end = egui::pos2(8.0, 108.0);
        let mut clicked = Vec::new();
        for frame in 0..4 {
            let events = match frame {
                0 => Vec::new(),
                1 => vec![
                    egui::Event::PointerMoved(start),
                    egui::Event::PointerButton {
                        pos: start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                2 => vec![egui::Event::PointerMoved(end)],
                _ => vec![
                    egui::Event::PointerButton {
                        pos: end,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::default(),
                    },
                    egui::Event::PointerGone,
                ],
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
            let mut icons = IconCache::default();
            let output = ctx.run_ui(input, |ui| {
                paint_control_center(
                    ui,
                    &view,
                    view.density,
                    Theme::resolve(&Default::default(), true),
                    &mut Vec::new(),
                    &mut clicked,
                    false,
                    &mut icons,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicked
                .iter()
                .any(|action| matches!(action, UiAction::CloseControlCenter)),
            "swipe did not close the panel: {clicked:?}"
        );
    }
}
