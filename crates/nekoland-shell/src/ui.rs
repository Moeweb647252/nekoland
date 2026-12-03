//! ECS data model and pure layout helpers for compositor-drawn UI (07).

mod menu;
mod metrics;

pub use menu::{
    MenuAnchor, MenuContext, MenuDetail, MenuModel, MenuRow, WifiMenuRow, WifiMenuState,
    WindowMenuRow, control_center_visible, menu_model, menu_order, menu_order_for_output,
    menu_rows, top_bar_visible,
};
pub use metrics::UiMetrics;

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    ControlCenter, InputDevices, ShellConfig,
    components::{
        LayoutRect, OnOutput, OutputMode, OutputStage, ParentWindow, TargetStates, Unmapped,
    },
    geometry::{Point, Rect, Size},
    stage::{Side, StageKind},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Density {
    Compact,
    Comfortable,
}

impl Density {
    pub fn resolve(
        config: &nekoland_config::Config,
        touchscreen: bool,
        _opened_by_touch: bool,
    ) -> Self {
        match config.ui.size {
            nekoland_config::UiSize::Auto if touchscreen => Self::Comfortable,
            nekoland_config::UiSize::Auto => Self::Compact,
            nekoland_config::UiSize::Compact => Self::Compact,
            nekoland_config::UiSize::Comfortable => Self::Comfortable,
        }
    }

    pub fn resolve_popup(config: &nekoland_config::Config, opened_by_touch: bool) -> Self {
        match config.ui.size {
            nekoland_config::UiSize::Auto if opened_by_touch => Self::Comfortable,
            nekoland_config::UiSize::Auto => Self::Compact,
            nekoland_config::UiSize::Compact => Self::Compact,
            nekoland_config::UiSize::Comfortable => Self::Comfortable,
        }
    }

    pub fn bar_height(self) -> f32 {
        match self {
            Self::Compact => 28.0,
            Self::Comfortable => 36.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceKind {
    TopBar,
    ControlCenter,
    NotificationCenter,
    Banner,
    PowerDialog,
    TitleBar(Entity),
    Launchpad,
    WindowList,
    Switcher,
    Osd,
    Osk,
    Menu(TopBarMenuKind),
}

impl SurfaceKind {
    pub fn layer(self) -> &'static str {
        match self {
            Self::TopBar => "TopBar",
            Self::ControlCenter => "ControlCenter",
            Self::NotificationCenter => "NotificationCenter",
            Self::Banner => "Banner",
            Self::PowerDialog => "PowerDialog",
            Self::TitleBar(_) => "TitleBar",
            Self::Launchpad => "Launchpad",
            Self::WindowList => "WindowList",
            Self::Switcher => "Switcher",
            Self::Osd => "Osd",
            Self::Osk => "Osk",
            Self::Menu(kind) => match kind {
                TopBarMenuKind::System => "Menu(System)",
                TopBarMenuKind::App => "Menu(App)",
                TopBarMenuKind::Window => "Menu(Window)",
                TopBarMenuKind::Ime => "Menu(Ime)",
                TopBarMenuKind::Battery => "Menu(Battery)",
                TopBarMenuKind::Wifi => "Menu(Wifi)",
            },
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::TopBar => "TopBar",
            Self::ControlCenter => "ControlCenter",
            Self::NotificationCenter => "NotificationCenter",
            Self::Banner => "Banner",
            Self::PowerDialog => "PowerDialog",
            Self::TitleBar(_) => "TitleBar",
            Self::Launchpad => "Launchpad",
            Self::WindowList => "WindowList",
            Self::Switcher => "Switcher",
            Self::Osd => "Osd",
            Self::Osk => "Osk",
            Self::Menu(_) => "Menu",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InputKind {
    #[default]
    Touch,
    Pointer,
    Keyboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
}

#[derive(Component, Debug, Clone, PartialEq)]
pub struct UiSurface {
    pub output: Entity,
    pub kind: SurfaceKind,
    pub rect: Rect,
    pub density: Density,
    pub opened_by: InputKind,
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct UiPasswordDraft {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(input: &str) -> Option<Self> {
        let input = input.strip_prefix('#').unwrap_or(input);
        let value = u32::from_str_radix(input, 16).ok()?;
        match input.len() {
            6 => Some(Self::new(
                ((value >> 16) & 0xff) as u8,
                ((value >> 8) & 0xff) as u8,
                (value & 0xff) as u8,
                255,
            )),
            8 => Some(Self::new(
                ((value >> 24) & 0xff) as u8,
                ((value >> 16) & 0xff) as u8,
                ((value >> 8) & 0xff) as u8,
                (value & 0xff) as u8,
            )),
            _ => None,
        }
    }

    pub fn with_alpha(mut self, alpha: u8) -> Self {
        self.a = alpha;
        self
    }

    pub fn as_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Tap,
    LongPress,
    DragX,
    DragY,
    Slider,
    Scroll,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UiAction {
    OpenWindow(Entity),
    RestoreSplit {
        first: Entity,
        second: Entity,
        ratio: crate::stage::Ratio,
        focused: Side,
    },
    Overview,
    CloseControlCenter,
    ToggleControlCenter,
    ToggleRotationLock,
    SetRotationLock(bool),
    ToggleWifi,
    ToggleBluetooth,
    ToggleMute,
    ToggleDoNotDisturb,
    CycleOsk,
    NetworkPage,
    BluetoothPage,
    NetworkBack,
    NetworkScan,
    ConnectNetwork(String),
    SubmitNetworkPassword,
    FocusPassword,
    SliderBrightness,
    SliderVolume,
    SetBrightness(u8),
    SetVolume(u8),
    SetNetworkPassword(String),
    ClearNotification(u32),
    ClearNotifications,
    NotificationDefault(u32),
    NotificationAction(usize),
    DismissNotification,
    Lock,
    Suspend,
    Logout,
    PowerOff,
    Reboot,
    ActivatePower(PowerAction),
    ConfirmPower(PowerAction),
    CancelPower,
    PowerMenuFocus(isize),
    OskKey(crate::osk::OskKeyId),
    OskAlternate(usize),
    OskCandidate(usize),
    OskPagePrevious,
    OskPageNext,
    OskDrag,
    OskForm(crate::osk::OskForm),
    OskFormMenu,
    FocusWindow(Entity),
    MaximizeWindow(Entity),
    SnapWindow(Entity, bool),
    CenterWindow(Entity),
    CloseWindow(Entity),
    Consume,
    CloseOsd,
    ClosePowerMenu,
    OpenSystemMenu,
    OpenAppMenu,
    OpenWindowMenu,
    OpenImeMenu,
    OpenWifiMenu,
    OpenBatteryMenu,
    SwitchTopBarMenu(isize),
    OpenNotificationCenter,
    CloseNotificationCenter,
    CalendarPrevious,
    CalendarNext,
    ToggleNotificationGroup(String),
    OpenLaunchpad,
    CloseLaunchpad,
    SetLaunchpadQuery(String),
    SetLaunchpadPage(u32),
    NextLaunchpadPage,
    PreviousLaunchpadPage,
    OpenLaunchpadContext(String),
    CloseLaunchpadContext,
    ReorderLaunchpadApp {
        id: String,
        before: Option<String>,
    },
    HideLaunchpadApp(String),
    OpenDesktopFile(String),
    LaunchApp(String),
    CloseWindowList,
    SwitcherSelect(Entity),
    CloseSwitcher,
    SetInputMethod(String),
    RevealStatusBar,
    HideStatusBar,
    DismissBanner,
    CloseTopBarMenu,
    AboutSystem,
    AboutApp,
    QuitApp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TopBarMenuKind {
    #[default]
    System,
    App,
    Window,
    Ime,
    Battery,
    Wifi,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TopBarMenu {
    pub open: Option<TopBarMenuKind>,
    pub opened_by: InputKind,
}

impl TopBarMenu {
    pub fn toggle(&mut self, menu: TopBarMenuKind, opened_by: InputKind) {
        let next = (self.open != Some(menu)).then_some(menu);
        self.open = next;
        if next.is_some() {
            self.opened_by = opened_by;
        }
    }

    pub fn set(&mut self, menu: Option<TopBarMenuKind>, opened_by: InputKind) {
        if menu.is_some() {
            self.opened_by = opened_by;
        }
        self.open = menu;
    }

    pub fn close(&mut self) {
        self.open = None;
    }
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct UiTextField {
    pub key: String,
    pub value: String,
    pub secret: bool,
    pub placeholder: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextFieldEdit {
    Insert(String),
    Backspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerAction {
    Lock,
    Suspend,
    Reboot,
    PowerOff,
    Logout,
}

impl PowerAction {
    pub const ALL: [Self; 4] = [Self::Lock, Self::Suspend, Self::Reboot, Self::PowerOff];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "锁定",
            Self::Suspend => "睡眠",
            Self::Reboot => "重新启动",
            Self::PowerOff => "关机",
            Self::Logout => "退出登录",
        }
    }

    pub fn needs_confirmation(self) -> bool {
        matches!(self, Self::Reboot | Self::PowerOff | Self::Logout)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct PowerMenu {
    pub open: bool,
    pub confirm: Option<PowerAction>,
    pub focus: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    #[default]
    Info,
    Volume,
    Brightness,
    Error,
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct Osd {
    pub visible: bool,
    pub text: String,
    pub value: Option<f32>,
    pub kind: OsdKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiHitResult {
    pub entity: Entity,
    pub action: UiAction,
    pub kind: HitKind,
    pub local: Point,
}

/// Creates, updates and destroys the compositor-drawn UI surfaces owned by
/// shell. The bin only attaches its egui runtime to these entities.
#[derive(SystemParam)]
pub struct UiSurfaceState<'w> {
    config: Res<'w, ShellConfig>,
    devices: Res<'w, InputDevices>,
    panel: Res<'w, ControlCenter>,
    notification_panel: Res<'w, crate::system::NotificationPanel>,
    launchpad: Res<'w, crate::apps::Launchpad>,
    window_list: Res<'w, crate::components::WindowListState>,
    switcher: Res<'w, crate::switcher::Switcher>,
    menu: Res<'w, TopBarMenu>,
    osd: Res<'w, Osd>,
    osk: Res<'w, crate::osk::Osk>,
    system: Res<'w, crate::system::SystemStatus>,
    password: Res<'w, UiPasswordDraft>,
    power_menu: Res<'w, PowerMenu>,
    lock: Res<'w, crate::system::SessionLock>,
    power: Res<'w, crate::system::Power>,
    reveal: Res<'w, crate::system::StatusBarReveal>,
    banner: Res<'w, crate::system::NotificationBanner>,
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_lines)]
pub fn sync_ui_surfaces(
    mut commands: Commands,
    state: UiSurfaceState,
    outputs: Query<(Entity, &OutputMode)>,
    stages: Query<&OutputStage>,
    windows: Query<&TargetStates>,
    title_windows: Query<
        (
            Entity,
            &OnOutput,
            &LayoutRect,
            Option<&ParentWindow>,
            &TargetStates,
        ),
        (With<crate::components::Window>, Without<Unmapped>),
    >,
    surfaces: Query<(Entity, &UiSurface)>,
) {
    let UiSurfaceState {
        config,
        devices,
        panel,
        notification_panel,
        launchpad,
        window_list,
        switcher,
        menu,
        osd,
        osk,
        system,
        password,
        power_menu,
        lock,
        power,
        reveal,
        banner,
    } = state;
    let locked = lock.state != crate::system::LockState::Unlocked;
    let power_off = matches!(
        power.state,
        crate::system::PowerState::Off | crate::system::PowerState::Suspending
    );
    let reveal_visible = reveal.visible;
    let active_output = outputs.iter().map(|(entity, _)| entity).next();
    let mut desired: Vec<(Entity, SurfaceKind, Rect, Density, InputKind)> = Vec::new();
    for (output, mode) in &outputs {
        let logical = mode.logical_size();
        let touchscreen = devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output);
        let bar_density = Density::resolve(&config.0, touchscreen, false);
        let bar_height = UiMetrics::of(bar_density).bar_height as f64;
        let fullscreen = stages.get(output).ok().is_some_and(|stage| {
            stage
                .0
                .mode
                .windows()
                .iter()
                .any(|window| windows.get(*window).is_ok_and(|states| states.fullscreen))
        });
        if top_bar_visible(locked, power_off, fullscreen, reveal_visible) {
            desired.push((
                output,
                SurfaceKind::TopBar,
                Rect::new(
                    0.0,
                    0.0,
                    logical.width,
                    bar_height.min(logical.height).max(1.0),
                ),
                bar_density,
                InputKind::Touch,
            ));
        }
        if !locked
            && !power_off
            && stages
                .get(output)
                .is_ok_and(|stage| stage.0.mode.kind() != StageKind::Overview)
        {
            let metrics = UiMetrics::of(bar_density);
            for (window, on, rect, parent, states) in &title_windows {
                if on.0 != output || parent.is_some() || states.fullscreen {
                    continue;
                }
                let rect = rect.0;
                if rect.width <= 1.0 {
                    continue;
                }
                desired.push((
                    output,
                    SurfaceKind::TitleBar(window),
                    Rect::new(
                        rect.x,
                        rect.y,
                        rect.width,
                        (metrics.title_bar_height as f64).min(rect.height),
                    ),
                    bar_density,
                    if touchscreen {
                        InputKind::Touch
                    } else {
                        InputKind::Pointer
                    },
                ));
            }
        }
        if control_center_visible(*panel, locked, power_off) {
            let density = Density::resolve_popup(&config.0, panel.opened_by == InputKind::Touch);
            let height = match panel.page {
                crate::system::QuickPage::Main => 280.0,
                crate::system::QuickPage::Network => 300.0,
                crate::system::QuickPage::Bluetooth => 132.0,
            };
            desired.push((
                output,
                SurfaceKind::ControlCenter,
                Rect::new(
                    (logical.width - 320.0 - 8.0).max(0.0),
                    (bar_height + 4.0).min(logical.height),
                    320.0,
                    height,
                ),
                density,
                panel.opened_by,
            ));
        }
        if notification_panel.open || notification_panel.progress > 0.0 {
            let density =
                Density::resolve_popup(&config.0, notification_panel.opened_by == InputKind::Touch);
            let height = (logical.height - bar_height - 16.0).max(180.0);
            let width = 360.0_f64.min((logical.width - 16.0).max(1.0));
            desired.push((
                output,
                SurfaceKind::NotificationCenter,
                Rect::new(
                    (logical.width - width - 8.0).max(0.0),
                    bar_height + 8.0,
                    width,
                    height,
                ),
                density,
                notification_panel.opened_by,
            ));
        }
        if launchpad.open || launchpad.progress > 0.0 {
            desired.push((
                output,
                SurfaceKind::Launchpad,
                Rect::new(0.0, 0.0, logical.width, logical.height),
                Density::resolve_popup(&config.0, launchpad.opened_by == InputKind::Touch),
                launchpad.opened_by,
            ));
        }
        if !locked
            && !power_off
            && stages
                .get(output)
                .is_ok_and(|stage| stage.0.mode.kind() == StageKind::Overview)
        {
            desired.push((
                output,
                SurfaceKind::WindowList,
                Rect::new(
                    0.0,
                    bar_height.min(logical.height),
                    logical.width,
                    (logical.height - bar_height).max(1.0),
                ),
                Density::resolve_popup(&config.0, window_list.opened_by == InputKind::Touch),
                window_list.opened_by,
            ));
        }
        if switcher.visible && !locked && !power_off {
            let cards = stages
                .get(output)
                .map(|stage| stage.0.recents.len().max(1))
                .unwrap_or(1);
            let width = (cards as f64 * 184.0 + 16.0)
                .min((logical.width - 32.0).max(240.0))
                .max(240.0);
            let height = 190.0_f64.min((logical.height - bar_height - 24.0).max(120.0));
            desired.push((
                output,
                SurfaceKind::Switcher,
                Rect::new(
                    (logical.width - width) * 0.5,
                    (bar_height + (logical.height - bar_height - height) * 0.38).max(bar_height),
                    width,
                    height,
                ),
                Density::resolve_popup(&config.0, switcher.opened_by == InputKind::Touch),
                switcher.opened_by,
            ));
        }
        if osd.visible && !locked && !power_off {
            let touch = devices
                .touchscreens
                .values()
                .any(|mapped| *mapped == output);
            let height: f64 = if osd.value.is_some() { 78.0 } else { 52.0 };
            desired.push((
                output,
                SurfaceKind::Osd,
                Rect::new(
                    (logical.width - 288.0).max(0.0),
                    (bar_height + 8.0).min(logical.height),
                    280.0,
                    height.min(logical.height),
                ),
                Density::resolve_popup(&config.0, touch),
                if touch {
                    InputKind::Touch
                } else {
                    InputKind::Pointer
                },
            ));
        }
        if osk.visible && !locked && !power_off {
            desired.push((
                output,
                SurfaceKind::Osk,
                Rect::new(0.0, 0.0, logical.width, logical.height),
                Density::resolve(&config.0, touchscreen, true),
                InputKind::Touch,
            ));
        }
        if power_menu.open && active_output == Some(output) && !locked && !power_off {
            desired.push((
                output,
                SurfaceKind::PowerDialog,
                Rect::new(0.0, 0.0, logical.width, logical.height),
                Density::resolve_popup(&config.0, true),
                InputKind::Touch,
            ));
        }
        if banner.visible
            && active_output == Some(output)
            && !locked
            && !power_off
            && let Some(notification) = &banner.notification
        {
            let density = Density::resolve(&config.0, touchscreen, notification.urgency < 2);
            let width = 360.0_f64.min((logical.width - 16.0).max(1.0));
            let height = if notification.body.is_empty() {
                58.0_f64
            } else {
                88.0
            }
            .min(logical.height);
            desired.push((
                output,
                SurfaceKind::Banner,
                Rect::new(
                    (logical.width - width - 8.0).max(0.0),
                    (bar_height + 8.0).min(logical.height),
                    width,
                    height,
                ),
                density,
                if touchscreen {
                    InputKind::Touch
                } else {
                    InputKind::Pointer
                },
            ));
        }
        if !locked && let Some(kind) = menu.open {
            let density = Density::resolve_popup(&config.0, menu.opened_by == InputKind::Touch);
            let row_height = UiMetrics::of(density).menu_row_height as f64;
            let (width, height, x) = match kind {
                TopBarMenuKind::Wifi => {
                    let rows = system.network.networks.len().min(6) as f64;
                    let password_active = system
                        .password_ssid
                        .as_ref()
                        .is_some_and(|ssid| password.key == format!("network-password:{ssid}"));
                    let password = if password_active { 96.0 } else { 0.0 };
                    (
                        320.0,
                        48.0 + rows * 42.0 + password + UiMetrics::of(density).popup_padding as f64,
                        (logical.width - 328.0).max(0.0),
                    )
                }
                TopBarMenuKind::System => (232.0, 8.0 * row_height + 16.0, 8.0),
                TopBarMenuKind::App => (232.0, 2.0 * row_height + 16.0, 8.0),
                TopBarMenuKind::Window => {
                    let windows = title_windows
                        .iter()
                        .filter(|(_, on, ..)| on.0 == output)
                        .count() as f64;
                    (232.0, (5.0 + windows).max(2.0) * row_height + 16.0, 8.0)
                }
                TopBarMenuKind::Ime => (232.0, 2.0 * row_height + 16.0, 8.0),
                TopBarMenuKind::Battery => (232.0, 2.0 * row_height + 28.0, 8.0),
            };
            desired.push((
                output,
                SurfaceKind::Menu(kind),
                Rect::new(x, bar_height + 4.0, width, height),
                density,
                menu.opened_by,
            ));
        }
    }

    let mut existing: Vec<(Entity, Entity, SurfaceKind)> = surfaces
        .iter()
        .map(|(entity, surface)| (surface.output, entity, surface.kind))
        .collect();
    for (output, kind, rect, density, opened_by) in &desired {
        if let Some((_, entity, _)) = existing
            .iter()
            .find(|(surface_output, _, surface_kind)| {
                *surface_output == *output && *surface_kind == *kind
            })
            .copied()
        {
            if let Some(surface) = surfaces
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map(|(_, surface)| surface)
                && (surface.rect != *rect
                    || surface.density != *density
                    || surface.opened_by != *opened_by)
            {
                commands.entity(entity).insert(UiSurface {
                    output: *output,
                    kind: *kind,
                    rect: *rect,
                    density: *density,
                    opened_by: *opened_by,
                });
            }
            existing.retain(|(_, candidate, _)| *candidate != entity);
        } else {
            commands.spawn(UiSurface {
                output: *output,
                kind: *kind,
                rect: *rect,
                density: *density,
                opened_by: *opened_by,
            });
        }
    }
    for (_, entity, _) in existing {
        commands.entity(entity).despawn();
    }
}

pub fn output_size(world: &World, output: Entity) -> Size {
    world
        .get::<OutputMode>(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_default()
}

pub fn window_output(world: &World, window: Entity) -> Option<Entity> {
    world.get::<OnOutput>(window).map(|output| output.0)
}

pub fn suspended(world: &World, window: Entity) -> bool {
    world
        .get::<TargetStates>(window)
        .is_some_and(|states| states.suspended)
}

pub fn layout_rect(world: &World, window: Entity) -> Option<Rect> {
    world.get::<LayoutRect>(window).map(|rect| rect.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_parser_accepts_css_hex() {
        assert_eq!(Rgba::from_hex("#112233"), Some(Rgba::new(17, 34, 51, 255)));
        assert_eq!(Rgba::from_hex("11223380"), Some(Rgba::new(17, 34, 51, 128)));
        assert_eq!(Rgba::from_hex("oops"), None);
    }
}
