use std::hash::{Hash, Hasher};

use bevy_ecs::entity::Entity;

use super::{Density, InputKind, PowerAction, TopBarMenuKind, UiAction, UiMetrics};
use crate::osk::ImeEntry;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MenuRow {
    pub label: String,
    pub shortcut: String,
    pub action: UiAction,
    pub enabled: bool,
}

impl MenuRow {
    pub fn new(
        label: impl Into<String>,
        shortcut: impl Into<String>,
        action: UiAction,
        enabled: bool,
    ) -> Self {
        Self {
            label: label.into(),
            shortcut: shortcut.into(),
            action,
            enabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MenuContext {
    pub app_name: Option<String>,
    pub locker_available: bool,
    pub ime_items: Vec<ImeEntry>,
    pub current_ime: Option<String>,
    pub touchscreen: bool,
    pub battery_present: bool,
    pub battery_percent: Option<u8>,
    pub battery_state: Option<String>,
    pub battery_time: Option<String>,
    pub wifi: WifiMenuState,
    pub focused_window: Option<Entity>,
    pub windows: Vec<WindowMenuRow>,
    pub other_outputs: Vec<OutputMenuRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OutputMenuRow {
    pub output: Entity,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowMenuRow {
    pub window: Entity,
    pub title: String,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WifiMenuRow {
    pub ssid: String,
    pub strength: u8,
    pub secured: bool,
    pub saved: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct WifiMenuState {
    pub available: bool,
    pub enabled: bool,
    pub scanning: bool,
    pub connecting: Option<String>,
    pub error: Option<String>,
    pub rows: Vec<WifiMenuRow>,
    pub password_ssid: Option<String>,
    pub password: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuAnchor {
    pub x: f32,
    pub y: f32,
}

impl Hash for MenuAnchor {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.x.to_bits().hash(state);
        self.y.to_bits().hash(state);
    }
}

impl Eq for MenuAnchor {}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MenuModel {
    pub kind: TopBarMenuKind,
    pub density: Density,
    pub opened_by: InputKind,
    pub anchor: MenuAnchor,
    pub rows: Vec<MenuRow>,
    pub detail: Option<MenuDetail>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MenuDetail {
    Battery {
        percent: String,
        state: String,
        time: Option<String>,
    },
    AboutApp {
        app_id: String,
        desktop_file: Option<String>,
        pid: Option<u32>,
    },
    Wifi(WifiMenuState),
}

impl MenuModel {
    pub fn width(&self) -> f32 {
        match self.kind {
            TopBarMenuKind::Wifi => 320.0,
            _ => 232.0,
        }
    }

    /// Wi-Fi rows are not the same height as ordinary menu rows: the signal
    /// detail needs a little more room, and the visual row is separated from
    /// the next one. Keep the step here so the surface reservation and the UI
    /// painter cannot drift apart.
    pub fn wifi_rows_top(&self) -> f32 {
        48.0
    }

    pub fn wifi_row_height(&self) -> f32 {
        38.0
    }

    pub fn wifi_row_step(&self) -> f32 {
        42.0
    }

    pub fn height(&self) -> f32 {
        let metrics = UiMetrics::of(self.density);
        match &self.detail {
            Some(MenuDetail::Battery { time, .. }) => {
                metrics.menu_row_height * 2.0 + if time.is_some() { 28.0 } else { 16.0 }
            }
            Some(MenuDetail::Wifi(wifi)) => {
                self.wifi_rows_top()
                    + wifi.rows.len().min(6) as f32 * self.wifi_row_step()
                    + if wifi.password_ssid.is_some() {
                        super::wifi_password_height(metrics) + 8.0
                    } else {
                        0.0
                    }
                    + metrics.popup_padding
            }
            _ => self.rows.len() as f32 * metrics.menu_row_height + metrics.popup_padding,
        }
    }
}

pub fn menu_rows(kind: TopBarMenuKind, context: &MenuContext) -> Vec<MenuRow> {
    match kind {
        TopBarMenuKind::System => system_menu_rows(context),
        TopBarMenuKind::App => app_menu_rows(context),
        TopBarMenuKind::Ime => ime_menu_rows(context),
        TopBarMenuKind::Window => window_menu_rows(context),
        TopBarMenuKind::Battery | TopBarMenuKind::Wifi => Vec::new(),
    }
}

fn system_menu_rows(context: &MenuContext) -> Vec<MenuRow> {
    vec![
        MenuRow::new("关于 nekoland", "", UiAction::AboutSystem, true),
        MenuRow::new(
            "锁定屏幕",
            "",
            UiAction::ActivatePower(PowerAction::Lock),
            context.locker_available,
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
    ]
}

fn app_menu_rows(context: &MenuContext) -> Vec<MenuRow> {
    vec![
        MenuRow::new(
            "关于应用",
            "",
            UiAction::AboutApp,
            context.app_name.is_some(),
        ),
        MenuRow::new(
            "退出应用",
            "",
            UiAction::QuitApp,
            context.app_name.is_some(),
        ),
    ]
}

fn ime_menu_rows(context: &MenuContext) -> Vec<MenuRow> {
    let mut rows: Vec<MenuRow> = context
        .ime_items
        .iter()
        .map(|entry| {
            let label = if context.current_ime.as_deref() == Some(&entry.unique_name) {
                format!("✓ {}", entry.display_name)
            } else {
                entry.display_name.clone()
            };
            MenuRow::new(
                label,
                entry.short_label.clone(),
                UiAction::SetInputMethod(entry.unique_name.clone()),
                true,
            )
        })
        .collect();
    if rows.is_empty() {
        rows.push(MenuRow::new("没有可用输入法", "", UiAction::Consume, false));
    }
    if context.touchscreen {
        rows.push(MenuRow::new(
            "显示屏幕键盘",
            "Super+Space",
            UiAction::CycleOsk,
            true,
        ));
    }
    rows
}

fn window_menu_rows(context: &MenuContext) -> Vec<MenuRow> {
    let Some(window) = context.focused_window else {
        return Vec::new();
    };
    let mut rows = vec![
        MenuRow::new("最大化 / 还原", "", UiAction::MaximizeWindow(window), true),
        MenuRow::new("左半屏", "", UiAction::SnapWindow(window, true), true),
        MenuRow::new("右半屏", "", UiAction::SnapWindow(window, false), true),
        MenuRow::new("居中", "", UiAction::CenterWindow(window), true),
    ];
    for output in &context.other_outputs {
        rows.push(MenuRow::new(
            format!("移到 {}", output.name),
            "",
            UiAction::MoveWindowToOutput {
                window,
                output: output.output,
            },
            true,
        ));
    }
    rows.push(MenuRow::new(
        "关闭窗口",
        "Super+Q",
        UiAction::CloseWindow(window),
        true,
    ));
    for entry in &context.windows {
        rows.push(MenuRow::new(
            if entry.focused {
                format!("✓ {}", entry.title)
            } else {
                entry.title.clone()
            },
            "",
            UiAction::FocusWindow(entry.window),
            true,
        ));
    }
    rows
}

pub fn menu_model(
    kind: TopBarMenuKind,
    context: &MenuContext,
    anchor: MenuAnchor,
    density: Density,
    opened_by: InputKind,
) -> MenuModel {
    let detail = match kind {
        TopBarMenuKind::Battery if context.battery_present => Some(MenuDetail::Battery {
            percent: context
                .battery_percent
                .map(|value| format!("{value}%"))
                .unwrap_or_else(|| "不可用".to_owned()),
            state: context
                .battery_state
                .clone()
                .unwrap_or_else(|| "不可用".to_owned()),
            time: context.battery_time.clone(),
        }),
        TopBarMenuKind::Wifi => Some(MenuDetail::Wifi(context.wifi.clone())),
        _ => None,
    };
    MenuModel {
        kind,
        density,
        opened_by,
        anchor,
        rows: menu_rows(kind, context),
        detail,
    }
}

pub fn menu_order(
    has_app: bool,
    ime_available: bool,
    battery_present: bool,
) -> Vec<TopBarMenuKind> {
    let mut menus = vec![TopBarMenuKind::System];
    if has_app {
        menus.push(TopBarMenuKind::App);
        menus.push(TopBarMenuKind::Window);
    }
    if ime_available {
        menus.push(TopBarMenuKind::Ime);
    }
    if battery_present {
        menus.push(TopBarMenuKind::Battery);
    }
    menus
}

pub fn top_bar_visible(locked: bool, power_off: bool, fullscreen: bool, reveal: bool) -> bool {
    !locked && !power_off && (!fullscreen || reveal)
}

pub fn menu_order_for_output(
    world: &bevy_ecs::prelude::World,
    output: bevy_ecs::prelude::Entity,
) -> Vec<TopBarMenuKind> {
    let has_app = world
        .get::<crate::components::OutputStage>(output)
        .is_some_and(|stage| {
            stage.0.mode.windows().iter().any(|window| {
                world
                    .get::<crate::components::TargetStates>(*window)
                    .is_some_and(|states| states.activated)
            })
        });
    let battery_present = world
        .get_resource::<crate::system::SystemStatus>()
        .is_some_and(|system| system.battery.present);
    let ime_available = world
        .get_resource::<crate::osk::Osk>()
        .is_some_and(|osk| osk.fcitx_available || !osk.ime_group.is_empty());
    menu_order(has_app, ime_available, battery_present)
}

pub fn control_center_visible(panel: crate::ControlCenter, locked: bool, power_off: bool) -> bool {
    (panel.open || panel.progress > 0.0) && !locked && !power_off
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_order_follows_available_items() {
        assert_eq!(
            menu_order(false, false, false),
            vec![TopBarMenuKind::System]
        );
        assert_eq!(
            menu_order(true, true, true),
            vec![
                TopBarMenuKind::System,
                TopBarMenuKind::App,
                TopBarMenuKind::Window,
                TopBarMenuKind::Ime,
                TopBarMenuKind::Battery,
            ]
        );
    }

    #[test]
    fn top_bar_visibility_is_shell_policy() {
        assert!(top_bar_visible(false, false, false, false));
        assert!(!top_bar_visible(false, false, true, false));
        assert!(top_bar_visible(false, false, true, true));
        assert!(!top_bar_visible(true, false, false, true));
        assert!(!top_bar_visible(false, true, false, true));
    }

    #[test]
    fn window_menu_lists_the_other_outputs() {
        let window = Entity::PLACEHOLDER;
        let target = Entity::PLACEHOLDER;
        let context = MenuContext {
            app_name: Some("test".to_owned()),
            locker_available: false,
            ime_items: Vec::new(),
            current_ime: None,
            touchscreen: false,
            battery_present: false,
            battery_percent: None,
            battery_state: None,
            battery_time: None,
            wifi: WifiMenuState::default(),
            focused_window: Some(window),
            windows: Vec::new(),
            other_outputs: vec![OutputMenuRow {
                output: target,
                name: "second".to_owned(),
            }],
        };
        let rows = menu_rows(TopBarMenuKind::Window, &context);
        assert!(rows.iter().any(|row| matches!(
            row.action,
            UiAction::MoveWindowToOutput { window: candidate, output }
                if candidate == window && output == target
        )));
        assert!(rows.iter().any(|row| row.label == "移到 second"));
    }
}
