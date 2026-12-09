//! ECS data model and pure layout helpers for compositor-drawn UI (07).

mod menu;
mod metrics;

pub use menu::{
    MenuAnchor, MenuContext, MenuDetail, MenuModel, MenuRow, OutputMenuRow, WifiMenuRow,
    WifiMenuState, WindowMenuRow, control_center_visible, menu_model, menu_order,
    menu_order_for_output, menu_rows, top_bar_visible,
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
        Self::resolve_size(config.ui.size, touchscreen)
    }

    pub fn resolve_size(size: nekoland_config::UiSize, touchscreen: bool) -> Self {
        match size {
            nekoland_config::UiSize::Auto if touchscreen => Self::Comfortable,
            nekoland_config::UiSize::Auto => Self::Compact,
            nekoland_config::UiSize::Compact => Self::Compact,
            nekoland_config::UiSize::Comfortable => Self::Comfortable,
        }
    }

    pub fn resolve_popup(config: &nekoland_config::Config, opened_by_touch: bool) -> Self {
        Self::resolve_popup_size(config.ui.size, opened_by_touch)
    }

    pub fn resolve_popup_size(size: nekoland_config::UiSize, opened_by_touch: bool) -> Self {
        match size {
            nekoland_config::UiSize::Auto if opened_by_touch => Self::Comfortable,
            nekoland_config::UiSize::Auto => Self::Compact,
            nekoland_config::UiSize::Compact => Self::Compact,
            nekoland_config::UiSize::Comfortable => Self::Comfortable,
        }
    }

    pub fn bar_height(self) -> f32 {
        UiMetrics::of(self).bar_height
    }
}

/// Visual and hit rectangles for the two title-bar buttons.
///
/// The spec's comfortable hit target is 44 px wide, but the title bar itself
/// is only 40 px high. The only geometry that fits without leaking into the
/// client area is a 44 x 40 hit slot; keep both consumers on this one
/// definition so shell ownership and egui interaction cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleBarButtonRects {
    pub close_visual: Rect,
    pub maximize_visual: Rect,
    pub close_hit: Rect,
    pub maximize_hit: Rect,
}

pub fn title_bar_button_rects(width: f32, height: f32, density: Density) -> TitleBarButtonRects {
    let width = width.max(1.0) as f64;
    let height = height.max(1.0) as f64;
    let visual = (height - 8.0).max(16.0);
    let hit_width: f64 = match density {
        Density::Compact => 32.0,
        Density::Comfortable => 44.0,
    };
    let close_hit = Rect::new(width - hit_width, 0.0, hit_width, height);
    let maximize_hit = Rect::new((width - hit_width * 2.0).max(0.0), 0.0, hit_width, height);
    let visual_rect = |hit: Rect| {
        Rect::new(
            hit.x + (hit.width - visual) * 0.5,
            hit.y + (hit.height - visual) * 0.5,
            visual,
            visual,
        )
    };
    TitleBarButtonRects {
        close_visual: visual_rect(close_hit),
        maximize_visual: visual_rect(maximize_hit),
        close_hit,
        maximize_hit,
    }
}

pub fn title_bar_icon_rect(height: f32) -> Rect {
    let size = 18.0_f64.min(height.max(1.0) as f64);
    Rect::new(10.0, (height as f64 - size) * 0.5, size, size)
}

pub fn wifi_password_height(metrics: UiMetrics) -> f32 {
    metrics.control_height * 2.0 + 10.0
}

pub fn power_dialog_panel(output: Size, confirm: bool) -> Rect {
    let width = if confirm { 360.0_f64 } else { 420.0 }.min(output.width - 32.0);
    let height = 190.0_f64.min(output.height - 32.0);
    Rect::new(
        (output.width - width) * 0.5,
        (output.height - height) * 0.5,
        width,
        height,
    )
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
#[component(summary_tick)]
pub struct UiSurface {
    pub output: Entity,
    pub kind: SurfaceKind,
    pub rect: Rect,
    pub density: Density,
    pub opened_by: InputKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiComposite {
    pub offset: crate::components::UiOffset,
    pub opacity: crate::components::UiOpacity,
    pub scale: crate::components::UiScale,
}

impl UiComposite {
    pub fn of(world: &World, entity: Entity) -> Self {
        Self {
            offset: world
                .get::<crate::components::UiOffset>(entity)
                .copied()
                .unwrap_or_default(),
            opacity: world
                .get::<crate::components::UiOpacity>(entity)
                .copied()
                .unwrap_or_default(),
            scale: world
                .get::<crate::components::UiScale>(entity)
                .copied()
                .unwrap_or_default(),
        }
    }
}

impl Default for UiComposite {
    fn default() -> Self {
        Self {
            offset: crate::components::UiOffset::ZERO,
            opacity: crate::components::UiOpacity(1.0),
            scale: crate::components::UiScale(1.0),
        }
    }
}

/// Translate the shell-owned open/close progress of compositor-drawn blocks
/// into the presentation components the renderer consumes. The layout
/// rectangle stays the single geometry fact; these values only describe how
/// the finished texture is composited.
pub fn ui_presentation_needs_sync(
    launchpad: Res<crate::apps::Launchpad>,
    control: Res<ControlCenter>,
    notification: Res<crate::system::NotificationPanel>,
    window_list: Res<crate::components::WindowListState>,
    menu: Res<TopBarMenu>,
    surfaces: Query<&UiSurface, Changed<UiSurface>>,
) -> bool {
    launchpad.is_changed()
        || control.is_changed()
        || notification.is_changed()
        || window_list.is_changed()
        || menu.is_changed()
        || surfaces
            .iter()
            .any(|surface| !matches!(surface.kind, SurfaceKind::TitleBar(_) | SurfaceKind::TopBar))
}

pub fn sync_ui_presentation(
    launchpad: Res<crate::apps::Launchpad>,
    control: Res<ControlCenter>,
    notification: Res<crate::system::NotificationPanel>,
    menu: Res<TopBarMenu>,
    mut commands: Commands,
    mut surfaces: Query<(
        Entity,
        &UiSurface,
        Option<&mut crate::components::UiOffset>,
        Option<&mut crate::components::UiOpacity>,
        Option<&mut crate::components::UiScale>,
    )>,
) {
    for (entity, surface, offset, opacity, scale) in &mut surfaces {
        let missing = (offset.is_none(), opacity.is_none(), scale.is_none());
        let (next_offset, next_opacity, next_scale) = match surface.kind {
            SurfaceKind::Launchpad => (
                Point::ZERO,
                launchpad.motion.position(),
                1.1 - 0.1 * launchpad.motion.position(),
            ),
            SurfaceKind::WindowList => (Point::ZERO, 1.0, 1.0),
            SurfaceKind::ControlCenter => {
                let slide = -(1.0 - control.motion.position()) * surface.rect.height;
                (Point::new(0.0, slide), 1.0, 1.0)
            }
            SurfaceKind::NotificationCenter => {
                let slide = (1.0 - notification.motion.position()) * surface.rect.width;
                (Point::new(slide, 0.0), 1.0, 1.0)
            }
            SurfaceKind::Menu(_) => (Point::ZERO, f64::from(menu.fade.position()), 1.0),
            _ => (Point::ZERO, 1.0, 1.0),
        };
        if missing.0 {
            commands
                .entity(entity)
                .insert(crate::components::UiOffset(next_offset));
        } else if let Some(mut offset) = offset {
            offset.set_if_neq(crate::components::UiOffset(next_offset));
        }
        if missing.1 {
            commands
                .entity(entity)
                .insert(crate::components::UiOpacity(next_opacity as f32));
        } else if let Some(mut opacity) = opacity {
            opacity.set_if_neq(crate::components::UiOpacity(next_opacity as f32));
        }
        if missing.2 {
            commands
                .entity(entity)
                .insert(crate::components::UiScale(next_scale as f32));
        } else if let Some(mut scale) = scale {
            scale.set_if_neq(crate::components::UiScale(next_scale as f32));
        }
    }
}

impl UiSurface {
    pub fn composited_rect(self_rect: Rect, composite: UiComposite) -> Rect {
        let width = self_rect.width * f64::from(composite.scale.0);
        let height = self_rect.height * f64::from(composite.scale.0);
        Rect::new(
            self_rect.x - (width - self_rect.width) * 0.5 + composite.offset.0.x,
            self_rect.y - (height - self_rect.height) * 0.5 + composite.offset.0.y,
            width,
            height,
        )
    }

    pub fn composited_local(
        self_rect: Rect,
        point: crate::geometry::Point,
        composite: UiComposite,
    ) -> crate::geometry::Point {
        let scale = f64::from(composite.scale.0).max(0.0001);
        let transformed = Self::composited_rect(self_rect, composite);
        crate::geometry::Point::new(
            (point.x - transformed.x) / scale,
            (point.y - transformed.y) / scale,
        )
    }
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
    ToggleVirtualPad,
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
    NotificationAction(String),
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
    ControlCenterFocus(usize),
    ControlCenterFocusVisible(bool),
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
    MoveWindowToOutput {
        window: Entity,
        output: Entity,
    },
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

#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct TopBarMenu {
    pub open: Option<TopBarMenuKind>,
    pub opened_by: InputKind,
    pub target: Option<Entity>,
    pub anchor: Option<Point>,
    /// Menu that is fading out after `open` became `None`. It stays alive
    /// for one short transition so the renderer can multiply its opacity.
    pub closing: Option<TopBarMenuKind>,
    pub closing_for: Option<Entity>,
    pub fade: crate::animation::LinearFade,
}

impl TopBarMenu {
    pub fn toggle(&mut self, menu: TopBarMenuKind, opened_by: InputKind) {
        if self.open == Some(menu) {
            self.close();
            return;
        }
        self.open = Some(menu);
        self.target = None;
        self.anchor = None;
        self.closing = None;
        self.fade.snap(1.0);
        self.opened_by = opened_by;
    }

    pub fn set(&mut self, menu: Option<TopBarMenuKind>, opened_by: InputKind) {
        if menu.is_none() {
            self.close();
            return;
        }
        if menu != self.open && self.open.is_some() {
            self.begin_close();
        }
        if menu.is_some() {
            self.opened_by = opened_by;
        }
        self.open = menu;
        self.target = None;
        self.anchor = None;
        if menu.is_some() {
            self.closing = None;
        }
        self.fade.snap(1.0);
    }

    pub fn open_window(&mut self, opened_by: InputKind, target: Entity, anchor: Point) {
        self.closing = None;
        self.open = Some(TopBarMenuKind::Window);
        self.opened_by = opened_by;
        self.target = Some(target);
        self.anchor = Some(anchor);
        self.fade.snap(1.0);
    }

    pub fn close(&mut self) {
        self.begin_close();
        self.open = None;
        self.target = None;
        self.anchor = None;
    }

    fn begin_close(&mut self) {
        if let Some(kind) = self.open {
            self.closing = Some(kind);
            self.closing_for = self.target;
            self.fade.begin(0.0, std::time::Duration::from_millis(100));
        }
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
    pub output: Option<Entity>,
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

pub fn ui_surface_inputs_changed(
    state: UiSurfaceState,
    outputs: Query<Entity, Changed<OutputMode>>,
    stages: Query<Entity, Changed<OutputStage>>,
    windows: Query<
        Entity,
        Or<(
            Changed<OnOutput>,
            Changed<LayoutRect>,
            Changed<TargetStates>,
            Changed<ParentWindow>,
            Changed<crate::components::Decoration>,
        )>,
    >,
    unmapped: Query<Entity, Or<(Added<Unmapped>, Changed<Unmapped>)>>,
    removed_layouts: RemovedComponents<LayoutRect>,
    removed_outputs: RemovedComponents<OutputMode>,
    removed_parents: RemovedComponents<ParentWindow>,
    removed_windows: RemovedComponents<OnOutput>,
    removed_unmapped: RemovedComponents<Unmapped>,
) -> bool {
    state.config.is_changed()
        || state.devices.is_changed()
        || state.panel.is_changed()
        || state.notification_panel.is_changed()
        || state.launchpad.is_changed()
        || state.window_list.is_changed()
        || state.switcher.is_changed()
        || state.menu.is_changed()
        || state.osd.is_changed()
        || state.osk.is_changed()
        || state.system.is_changed()
        || state.password.is_changed()
        || state.power_menu.is_changed()
        || state.lock.is_changed()
        || state.power.is_changed()
        || state.reveal.is_changed()
        || state.banner.is_changed()
        || !outputs.is_empty()
        || !stages.is_empty()
        || !windows.is_empty()
        || !unmapped.is_empty()
        || !removed_layouts.is_empty()
        || !removed_outputs.is_empty()
        || !removed_parents.is_empty()
        || !removed_windows.is_empty()
        || !removed_unmapped.is_empty()
}

#[allow(clippy::type_complexity)]
pub fn sync_ui_surfaces(
    mut commands: Commands,
    state: UiSurfaceState,
    mut stats: ResMut<crate::ops::LayoutStats>,
    mut redraw: ResMut<crate::ops::RedrawRequest>,
    outputs: Query<(Entity, &OutputMode)>,
    stages: Query<&OutputStage>,
    title_windows: Query<
        (
            Entity,
            &OnOutput,
            &LayoutRect,
            Option<&ParentWindow>,
            &TargetStates,
            Option<&crate::components::Decoration>,
        ),
        (With<crate::components::Window>, Without<Unmapped>),
    >,
    mut surfaces: Query<(
        Entity,
        &mut UiSurface,
        Option<&crate::components::UiOffset>,
        Option<&crate::components::UiOpacity>,
        Option<&crate::components::UiScale>,
    )>,
) {
    stats.ui_surface_updates = stats.ui_surface_updates.saturating_add(1);
    let locked = state.lock.state != crate::system::LockState::Unlocked;
    let power_off = matches!(
        state.power.state,
        crate::system::PowerState::Off | crate::system::PowerState::Suspending
    );
    let reveal_visible = state.reveal.visible;
    let title_window_infos = collect_title_windows(&title_windows);
    let output_infos = collect_output_infos(&outputs, &state.devices, &stages, &title_window_infos);
    let mut desired: Vec<SurfaceSpec> = Vec::new();
    for info in &output_infos {
        push_output(
            &mut desired,
            info,
            &output_shared_state(&state),
            locked,
            power_off,
            reveal_visible,
            &title_window_infos,
        );
    }
    apply_surface_diff(&mut commands, &mut surfaces, &desired, &mut redraw);
}

fn collect_output_infos(
    outputs: &Query<(Entity, &OutputMode)>,
    devices: &InputDevices,
    stages: &Query<&OutputStage>,
    title_windows: &[TitleWindowInfo],
) -> Vec<OutputInfo> {
    let mut output_infos = Vec::new();
    for (output, mode) in outputs {
        let logical = mode.logical_size();
        let touchscreen = devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output);
        let (kind, recents) = stages
            .get(output)
            .ok()
            .map(|stage| (stage.0.mode.kind(), stage.0.switcher_candidate_count()))
            .unwrap_or((StageKind::Canvas, 0));
        let fullscreen = title_windows
            .iter()
            .any(|window| window.output == output && window.fullscreen);
        output_infos.push(OutputInfo {
            output,
            logical,
            touchscreen,
            overview: kind == StageKind::Overview,
            recents,
            fullscreen,
        });
    }
    output_infos
}

fn collect_title_windows(
    title_windows: &Query<
        (
            Entity,
            &OnOutput,
            &LayoutRect,
            Option<&ParentWindow>,
            &TargetStates,
            Option<&crate::components::Decoration>,
        ),
        (With<crate::components::Window>, Without<Unmapped>),
    >,
) -> Vec<TitleWindowInfo> {
    title_windows
        .iter()
        .map(
            |(window, on, rect, parent, states, decoration)| TitleWindowInfo {
                window,
                output: on.0,
                rect: rect.0,
                has_parent: parent.is_some(),
                fullscreen: states.fullscreen,
                decoration: decoration.copied().unwrap_or_default(),
            },
        )
        .collect()
}

struct SharedSurfaceState<'a> {
    config: &'a nekoland_config::Config,
    panel: &'a ControlCenter,
    notification_panel: &'a crate::system::NotificationPanel,
    launchpad: &'a crate::apps::Launchpad,
    window_list: &'a crate::components::WindowListState,
    switcher: &'a crate::switcher::Switcher,
    menu: &'a TopBarMenu,
    osd: &'a Osd,
    osk: &'a crate::osk::Osk,
    system: &'a crate::system::SystemStatus,
    password: &'a UiPasswordDraft,
    password_visible: bool,
    power_menu: &'a PowerMenu,
    banner: &'a crate::system::NotificationBanner,
}

fn output_shared_state<'a>(state: &'a UiSurfaceState<'a>) -> SharedSurfaceState<'a> {
    SharedSurfaceState {
        config: &state.config.0,
        panel: &state.panel,
        notification_panel: &state.notification_panel,
        launchpad: &state.launchpad,
        window_list: &state.window_list,
        switcher: &state.switcher,
        menu: &state.menu,
        osd: &state.osd,
        osk: &state.osk,
        system: &state.system,
        password: &state.password,
        password_visible: !state.password.key.is_empty(),
        power_menu: &state.power_menu,
        banner: &state.banner,
    }
}

fn push_output(
    desired: &mut Vec<SurfaceSpec>,
    info: &OutputInfo,
    shared: &SharedSurfaceState<'_>,
    locked: bool,
    power_off: bool,
    reveal_visible: bool,
    title_windows: &[TitleWindowInfo],
) {
    let bar_density = Density::resolve(shared.config, info.touchscreen, false);
    let bar_height = UiMetrics::of(bar_density).bar_height as f64;
    let ctx = OutputContext {
        output: info.output,
        logical: info.logical,
        touchscreen: info.touchscreen,
        bar_density,
        bar_height,
        locked,
        power_off,
        config: shared.config,
    };
    push_output_surfaces(
        desired,
        &ctx,
        &OutputSurfaces {
            panel: shared.panel,
            notification_panel: shared.notification_panel,
            launchpad: shared.launchpad,
            window_list: shared.window_list,
            switcher: shared.switcher,
            menu: shared.menu,
            osd: shared.osd,
            osk: shared.osk,
            system: shared.system,
            password: shared.password,
            password_visible: shared.password_visible,
            power_menu: shared.power_menu,
            reveal_visible,
            overview: info.overview,
            recents: info.recents,
            fullscreen: info.fullscreen,
            title_windows,
            banner: shared.banner,
        },
    );
}

struct OutputInfo {
    output: Entity,
    logical: Size,
    touchscreen: bool,
    overview: bool,
    recents: usize,
    fullscreen: bool,
}

struct TitleWindowInfo {
    window: Entity,
    output: Entity,
    rect: Rect,
    has_parent: bool,
    fullscreen: bool,
    decoration: crate::components::Decoration,
}

type SurfaceSpec = (Entity, SurfaceKind, Rect, Density, InputKind);

struct OutputContext<'a> {
    output: Entity,
    logical: Size,
    touchscreen: bool,
    bar_density: Density,
    bar_height: f64,
    locked: bool,
    power_off: bool,
    config: &'a nekoland_config::Config,
}

struct OutputSurfaces<'a> {
    panel: &'a ControlCenter,
    notification_panel: &'a crate::system::NotificationPanel,
    launchpad: &'a crate::apps::Launchpad,
    window_list: &'a crate::components::WindowListState,
    switcher: &'a crate::switcher::Switcher,
    menu: &'a TopBarMenu,
    osd: &'a Osd,
    osk: &'a crate::osk::Osk,
    system: &'a crate::system::SystemStatus,
    password: &'a UiPasswordDraft,
    password_visible: bool,
    power_menu: &'a PowerMenu,
    reveal_visible: bool,
    overview: bool,
    recents: usize,
    fullscreen: bool,
    title_windows: &'a [TitleWindowInfo],
    banner: &'a crate::system::NotificationBanner,
}

fn push_output_surfaces(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    push_top_bar(
        desired,
        ctx,
        top_bar_visible(
            ctx.locked,
            ctx.power_off,
            state.fullscreen,
            state.reveal_visible,
        ),
    );
    push_title_bars(desired, ctx, state);
    push_control_center(desired, ctx, state);
    push_notification_center(desired, ctx, state);
    push_launchpad(desired, ctx, state);
    push_window_list(desired, ctx, state);
    push_switcher(desired, ctx, state);
    push_osd(desired, ctx, state);
    push_osk(desired, ctx, state);
    push_power_dialog(desired, ctx, state);
    push_banner(desired, ctx, state);
    push_menu(desired, ctx, state);
}

fn push_top_bar(desired: &mut Vec<SurfaceSpec>, ctx: &OutputContext<'_>, visible: bool) {
    if !visible {
        return;
    }
    let rect = Rect::new(
        0.0,
        0.0,
        ctx.logical.width,
        ctx.bar_height.min(ctx.logical.height).max(1.0),
    );
    desired.push((
        ctx.output,
        SurfaceKind::TopBar,
        rect,
        ctx.bar_density,
        InputKind::Touch,
    ));
}

fn push_title_bars(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    if ctx.locked || ctx.power_off || state.overview {
        return;
    }
    let metrics = UiMetrics::of(ctx.bar_density);
    for window in state.title_windows {
        if window.output != ctx.output
            || window.has_parent
            || window.fullscreen
            || window.decoration != crate::components::Decoration::Server
        {
            continue;
        }
        if window.rect.width <= 1.0 {
            continue;
        }
        let rect = Rect::new(
            window.rect.x,
            window.rect.y,
            window.rect.width,
            (metrics.title_bar_height as f64).min(window.rect.height),
        );
        desired.push((
            ctx.output,
            SurfaceKind::TitleBar(window.window),
            rect,
            ctx.bar_density,
            if ctx.touchscreen {
                InputKind::Touch
            } else {
                InputKind::Pointer
            },
        ));
    }
}

fn push_control_center(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    let panel = state.panel;
    if !control_center_visible(*panel, ctx.locked, ctx.power_off) {
        return;
    }
    let density = Density::resolve_popup(ctx.config, panel.opened_by == InputKind::Touch);
    let height = crate::ui::control_center_height(
        panel.page,
        state.system.network.networks.len(),
        state.password_visible,
        density,
    );
    let rect = Rect::new(
        (ctx.logical.width - 320.0 - 8.0).max(0.0),
        (ctx.bar_height + 4.0).min(ctx.logical.height),
        320.0,
        height,
    );
    desired.push((
        ctx.output,
        SurfaceKind::ControlCenter,
        rect,
        density,
        panel.opened_by,
    ));
}

pub fn control_center_height(
    page: crate::system::QuickPage,
    network_rows: usize,
    password_visible: bool,
    density: Density,
) -> f64 {
    f64::from(ControlCenterMetrics::of(page, network_rows, password_visible, density).height)
}

/// One layout definition shared by the shell surface and the UI painter.
/// Visual colors, radii and font sizes stay in `nekoland-ui`; every rectangle
/// that affects the panel boundary or hit testing lives here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlCenterMetrics {
    pub width: f32,
    pub padding: f32,
    pub gap: f32,
    pub row_height: f32,
    pub network_rows: usize,
    pub back_width: f32,
    pub back_height: f32,
    pub toggle_width: f32,
    pub toggle_height: f32,
    pub network_width: f32,
    pub network_height: f32,
    pub header_height: f32,
    pub small_height: f32,
    pub module_height: f32,
    pub slider_height: f32,
    pub password_height: f32,
    pub height: f32,
}

impl ControlCenterMetrics {
    pub fn of(
        page: crate::system::QuickPage,
        network_rows: usize,
        password_visible: bool,
        density: Density,
    ) -> Self {
        let metrics = UiMetrics::of(density);
        let padding = metrics.popup_padding;
        let gap = 8.0;
        let row_height = metrics.control_height;
        let back_width = 48.0;
        let back_height = 32.0;
        let toggle_width = 44.0;
        let toggle_height = 24.0;
        let network_width = 190.0;
        let header_height = row_height;
        let module_height = padding * 2.0 + metrics.bar_font + row_height;
        let slider_height = metrics.control_height * 0.5;
        let password_height = if password_visible {
            wifi_password_height(metrics)
        } else {
            0.0
        };
        let height = match page {
            crate::system::QuickPage::Main => {
                let network = padding * 2.0 + gap + row_height * 2.0;
                let display = padding * 2.0 + metrics.bar_font + row_height;
                let vpad = row_height + 8.0;
                padding + network + gap + display + gap + display + gap + vpad + padding
            }
            crate::system::QuickPage::Network => {
                let rows = network_rows.min(6) as f32;
                padding + header_height + rows * row_height + password_height + padding
            }
            crate::system::QuickPage::Bluetooth => {
                padding + row_height + gap + metrics.bar_font + padding
            }
        };
        Self {
            width: 320.0,
            padding,
            gap,
            row_height,
            network_rows: network_rows.min(6),
            back_width,
            back_height,
            toggle_width,
            toggle_height,
            network_width,
            network_height: padding * 2.0 + gap + row_height * 2.0,
            header_height,
            small_height: (padding * 2.0 + gap + row_height * 2.0 - gap) * 0.5,
            module_height,
            slider_height,
            password_height,
            height,
        }
    }

    pub fn main_rects(self) -> ControlCenterMainRects {
        self.main_rects_with_availability(true, true)
    }

    /// The right column has one full-height tile on top and two half-height
    /// tiles below. When only one of the small tiles exists it spans the row,
    /// so the label has the same width as the do-not-disturb tile above it.
    pub fn main_rects_with_availability(
        self,
        rotation_available: bool,
        touchscreen: bool,
    ) -> ControlCenterMainRects {
        let network = Rect::new(
            self.padding as f64,
            self.padding as f64,
            self.network_width as f64,
            self.network_height as f64,
        );
        let right_width = self.width - self.padding * 2.0 - self.network_width - self.gap;
        let dnd = Rect::new(
            network.x + network.width + self.gap as f64,
            self.padding as f64,
            right_width as f64,
            self.small_height as f64,
        );
        let small_y = dnd.y + dnd.height + self.gap as f64;
        let small_width = (right_width - self.gap) * 0.5;
        let (rotation, osk) = match (rotation_available, touchscreen) {
            (true, true) => (
                Rect::new(dnd.x, small_y, small_width as f64, self.small_height as f64),
                Rect::new(
                    dnd.x + small_width as f64 + self.gap as f64,
                    small_y,
                    small_width as f64,
                    self.small_height as f64,
                ),
            ),
            (true, false) => (
                Rect::new(dnd.x, small_y, right_width as f64, self.small_height as f64),
                Rect::new(dnd.x, small_y, 0.0, 0.0),
            ),
            (false, true) => (
                Rect::new(dnd.x, small_y, 0.0, 0.0),
                Rect::new(dnd.x, small_y, right_width as f64, self.small_height as f64),
            ),
            (false, false) => (
                Rect::new(dnd.x, small_y, 0.0, 0.0),
                Rect::new(dnd.x, small_y, 0.0, 0.0),
            ),
        };
        let display = Rect::new(
            self.padding as f64,
            network.y + network.height + self.gap as f64,
            (self.width - self.padding * 2.0) as f64,
            self.module_height as f64,
        );
        let sound = Rect::new(
            display.x,
            display.y + display.height + self.gap as f64,
            display.width,
            display.height,
        );
        let virtual_pad = if touchscreen {
            Rect::new(
                sound.x,
                sound.y + sound.height + self.gap as f64,
                sound.width,
                f64::from(self.row_height + 8.0),
            )
        } else {
            Rect::new(sound.x, sound.y + sound.height + self.gap as f64, 0.0, 0.0)
        };
        ControlCenterMainRects {
            network,
            dnd,
            rotation,
            osk,
            display,
            sound,
            virtual_pad,
        }
    }

    /// Rows inside the Main page's network module. They share the same
    /// inset as the network tile (8 px), not the 12 px detail-page rows.
    pub fn network_module_row_rect(self) -> Rect {
        let network = self.main_rects().network;
        Rect::new(
            network.x + 8.0,
            network.y + 8.0,
            (network.width - 16.0).max(0.0),
            self.row_height as f64,
        )
    }

    pub fn back_rect(self) -> Rect {
        Rect::new(12.0, 10.0, self.back_width as f64, self.back_height as f64)
    }

    pub fn header_toggle_rect(self) -> Rect {
        let back = self.back_rect();
        Rect::new(
            self.width as f64 - self.toggle_width as f64 - 14.0,
            back.y + 4.0,
            self.toggle_width as f64,
            self.toggle_height as f64,
        )
    }

    pub fn network_rows_top(self) -> f64 {
        self.back_rect().y + self.row_height as f64
    }

    pub fn network_row_rect(self, index: usize) -> Rect {
        Rect::new(
            12.0,
            self.network_rows_top() + index as f64 * self.row_height as f64,
            (self.width - 24.0) as f64,
            self.row_height as f64,
        )
    }

    pub fn network_password_rect(self) -> Rect {
        let rows_top = self.network_rows_top();
        let password_top = rows_top + self.network_rows as f64 * self.row_height as f64 + 4.0;
        Rect::new(
            12.0,
            password_top,
            (self.width - 24.0) as f64,
            self.password_height as f64,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlCenterMainRects {
    pub network: Rect,
    pub dnd: Rect,
    pub rotation: Rect,
    pub osk: Rect,
    pub display: Rect,
    pub sound: Rect,
    pub virtual_pad: Rect,
}

fn push_notification_center(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    let panel = state.notification_panel;
    if !panel.open && panel.progress <= 0.0 {
        return;
    }
    let density = Density::resolve_popup(ctx.config, panel.opened_by == InputKind::Touch);
    let height =
        crate::ui::notification_center_surface_height(ctx.logical.height, ctx.bar_height, density);
    let width = 360.0_f64.min((ctx.logical.width - 16.0).max(1.0));
    desired.push((
        ctx.output,
        SurfaceKind::NotificationCenter,
        Rect::new(
            (ctx.logical.width - width - 8.0).max(0.0),
            ctx.bar_height + 8.0,
            width,
            height,
        ),
        density,
        panel.opened_by,
    ));
}

/// Height of the notification-center surface on a given output. The top is
/// anchored under the bar; the bottom keeps the spec's 8 px inset.
pub fn notification_center_surface_height(
    logical_height: f64,
    bar_height: f64,
    _density: Density,
) -> f64 {
    (logical_height - bar_height - 8.0).max(180.0)
}

fn push_launchpad(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    let launchpad = state.launchpad;
    if !launchpad.open && launchpad.progress <= 0.0 {
        return;
    }
    desired.push((
        ctx.output,
        SurfaceKind::Launchpad,
        Rect::new(0.0, 0.0, ctx.logical.width, ctx.logical.height),
        Density::resolve_popup(ctx.config, launchpad.opened_by == InputKind::Touch),
        launchpad.opened_by,
    ));
}

fn push_window_list(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    let window_list = state.window_list;
    if ctx.locked || ctx.power_off || (!window_list.open && window_list.motion.position() <= 0.0) {
        return;
    }
    desired.push((
        ctx.output,
        SurfaceKind::WindowList,
        Rect::new(
            0.0,
            ctx.bar_height.min(ctx.logical.height),
            ctx.logical.width,
            (ctx.logical.height - ctx.bar_height).max(1.0),
        ),
        Density::resolve_popup(ctx.config, window_list.opened_by == InputKind::Touch),
        window_list.opened_by,
    ));
}

fn push_switcher(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    let switcher = state.switcher;
    if !switcher.visible || ctx.locked || ctx.power_off || switcher.output != Some(ctx.output) {
        return;
    }
    let cards = state.recents.max(1);
    let width = (cards as f64 * 184.0 + 16.0)
        .min((ctx.logical.width - 32.0).max(240.0))
        .max(240.0);
    let height = 190.0_f64.min((ctx.logical.height - ctx.bar_height - 24.0).max(120.0));
    desired.push((
        ctx.output,
        SurfaceKind::Switcher,
        Rect::new(
            (ctx.logical.width - width) * 0.5,
            (ctx.bar_height + (ctx.logical.height - ctx.bar_height - height) * 0.38)
                .max(ctx.bar_height),
            width,
            height,
        ),
        Density::resolve_popup(ctx.config, switcher.opened_by == InputKind::Touch),
        switcher.opened_by,
    ));
}

fn push_osd(desired: &mut Vec<SurfaceSpec>, ctx: &OutputContext<'_>, state: &OutputSurfaces<'_>) {
    let osd = state.osd;
    if !osd.visible || ctx.locked || ctx.power_off {
        return;
    }
    let density = Density::resolve_popup(ctx.config, ctx.touchscreen);
    let layout = crate::ui::OsdMetrics::of(osd.value.is_some(), density);
    desired.push((
        ctx.output,
        SurfaceKind::Osd,
        Rect::new(
            (ctx.logical.width - layout.width as f64 - 8.0).max(0.0),
            (ctx.bar_height + 8.0).min(ctx.logical.height),
            layout.width as f64,
            layout.height.min(ctx.logical.height as f32) as f64,
        ),
        density,
        if ctx.touchscreen {
            InputKind::Touch
        } else {
            InputKind::Pointer
        },
    ));
}

pub fn osd_height(osd: &Osd, density: Density) -> f64 {
    f64::from(OsdMetrics::of(osd.value.is_some(), density).height)
}

/// OSD layout geometry shared by the shell surface and the UI painter.
/// Icon and slider rectangles affect the panel boundary and hit testing;
/// colors, radii and font sizes stay in `nekoland-ui`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsdMetrics {
    pub width: f32,
    pub height: f32,
    pub padding: f32,
    pub icon_size: f32,
    pub icon_center_radius: f32,
    pub text_left: f32,
    pub value_right: f32,
    pub value_top: f32,
    pub slider: Option<OsdSliderMetrics>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsdSliderMetrics {
    pub rect: Rect,
    pub track_height: f32,
}

impl OsdMetrics {
    pub fn of(has_value: bool, density: Density) -> Self {
        let metrics = UiMetrics::of(density);
        let width = 280.0;
        let padding = metrics.popup_padding * 0.875;
        let icon_size = metrics.control_height * 0.64;
        let text_top = padding + metrics.bar_font * 0.47;
        let height = if has_value {
            padding + metrics.control_height + padding
        } else {
            (metrics.bar_font + padding * 2.0).max(44.0)
        };
        let slider = has_value.then(|| {
            let top = (height - padding - metrics.control_height).max(text_top);
            OsdSliderMetrics {
                rect: Rect::new(
                    padding as f64,
                    top as f64,
                    (width - padding * 2.0) as f64,
                    (height - padding - top).max(0.0) as f64,
                ),
                track_height: 6.0,
            }
        });
        Self {
            width,
            height,
            padding,
            icon_size,
            icon_center_radius: icon_size * 0.464_285_7,
            text_left: padding + icon_size + 12.0,
            value_right: width - 16.0,
            value_top: text_top,
            slider,
        }
    }
}

#[cfg(test)]
mod metrics_tests {
    use super::*;

    #[test]
    fn osd_geometry_changes_with_density_and_contains_its_controls() {
        for density in [Density::Compact, Density::Comfortable] {
            let info = OsdMetrics::of(false, density);
            let volume = OsdMetrics::of(true, density);
            assert!(volume.height > info.height);
            assert!(volume.padding + volume.icon_size < volume.height);
            if let Some(slider) = volume.slider {
                assert!(slider.rect.y >= 0.0);
                assert!(
                    slider.rect.y + slider.rect.height <= f64::from(volume.height),
                    "{density:?}: slider escaped the OSD panel"
                );
                assert!(slider.rect.x >= 0.0);
                assert!(slider.rect.x + slider.rect.width <= f64::from(volume.width));
            }
        }
        assert!(
            OsdMetrics::of(true, Density::Comfortable).height
                > OsdMetrics::of(true, Density::Compact).height
        );
    }

    #[test]
    fn title_bar_hit_slots_and_icon_stay_inside_the_surface() {
        for density in [Density::Compact, Density::Comfortable] {
            let metrics = UiMetrics::of(density);
            let height = metrics.title_bar_height;
            let buttons = title_bar_button_rects(640.0, height, density);
            let icon = title_bar_icon_rect(height);
            let surface = Rect::new(0.0, 0.0, 640.0, height as f64);
            assert!(surface.contains(buttons.close_hit.loc()));
            assert!(surface.contains(buttons.maximize_hit.loc()));
            assert!(
                buttons.close_hit.x + buttons.close_hit.width <= 640.0
                    && buttons.maximize_hit.x + buttons.maximize_hit.width <= 640.0
            );
            assert!(buttons.close_hit.y + buttons.close_hit.height <= height as f64);
            assert!(surface.contains(icon.loc()));
            assert!(icon.y + icon.height <= height as f64);
        }
    }

    #[test]
    fn notification_calendar_reserves_six_week_rows() {
        for density in [Density::Compact, Density::Comfortable] {
            let metrics = NotificationCenterMetrics::of(density);
            let last_row_bottom = metrics.calendar_days_top
                + 5.0 * metrics.calendar_day_step
                + metrics.calendar_day_radius;
            assert!(
                last_row_bottom <= metrics.calendar_height + f32::EPSILON,
                "{density:?}: six-week calendar escapes its reserved height"
            );
        }
    }
}

/// Layout geometry for the notification center. The panel height is driven by
/// the output, but the calendar reserve, card step, and viewport top are the
/// same facts the UI uses to place and clip cards; keep one definition here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NotificationCenterMetrics {
    pub padding: f32,
    pub header_height: f32,
    pub clear_width: f32,
    pub clear_height: f32,
    pub cards_top: f32,
    pub card_step: f32,
    pub card_height: f32,
    pub calendar_height: f32,
    pub calendar_weekday_top: f32,
    pub calendar_days_top: f32,
    pub calendar_day_step: f32,
    pub calendar_day_radius: f32,
}

impl NotificationCenterMetrics {
    pub fn of(density: Density) -> Self {
        let metrics = UiMetrics::of(density);
        let padding = metrics.popup_padding;
        let header_height = metrics.control_height + padding;
        let cards_top = header_height + padding;
        let card_step = metrics.control_height + metrics.bar_font + 20.0;
        let card_height = (card_step - 8.0).max(1.0);
        let calendar_weekday_top = 30.0;
        let calendar_days_top = 54.0;
        let calendar_day_step = 28.0;
        let calendar_day_radius = 12.0;
        // A month can start on Saturday and need six week rows. Reserve the
        // last row's full radius so the calendar cannot paint past the panel.
        let calendar_height = calendar_days_top + 5.0 * calendar_day_step + calendar_day_radius;
        Self {
            padding,
            header_height,
            clear_width: metrics.control_height * 2.0 + metrics.bar_font,
            clear_height: metrics.control_height,
            cards_top,
            card_step,
            card_height,
            calendar_height,
            calendar_weekday_top,
            calendar_days_top,
            calendar_day_step,
            calendar_day_radius,
        }
    }

    /// Returns `(x, y, width, height)` for the scrollable cards region.
    pub fn cards_viewport(self, width: f32, height: f32) -> (f32, f32, f32, f32) {
        let calendar_top = (height - self.calendar_height).max(self.cards_top);
        let bottom = (calendar_top - 8.0).max(self.cards_top);
        (0.0, self.cards_top, width, bottom - self.cards_top)
    }
}

fn push_osk(desired: &mut Vec<SurfaceSpec>, ctx: &OutputContext<'_>, state: &OutputSurfaces<'_>) {
    if !state.osk.visible || ctx.locked || ctx.power_off {
        return;
    }
    desired.push((
        ctx.output,
        SurfaceKind::Osk,
        Rect::new(0.0, 0.0, ctx.logical.width, ctx.logical.height),
        Density::resolve(ctx.config, ctx.touchscreen, true),
        InputKind::Touch,
    ));
}

fn push_power_dialog(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    if !state.power_menu.open
        || state.power_menu.output != Some(ctx.output)
        || ctx.locked
        || ctx.power_off
    {
        return;
    }
    desired.push((
        ctx.output,
        SurfaceKind::PowerDialog,
        power_dialog_panel(ctx.logical, state.power_menu.confirm.is_some()),
        Density::resolve_popup(ctx.config, true),
        InputKind::Touch,
    ));
}

fn push_banner(
    desired: &mut Vec<SurfaceSpec>,
    ctx: &OutputContext<'_>,
    state: &OutputSurfaces<'_>,
) {
    let banner = state.banner;
    if !banner.visible || banner.output != Some(ctx.output) || ctx.locked || ctx.power_off {
        return;
    }
    let Some(notification) = banner.notification.as_ref() else {
        return;
    };
    let density = Density::resolve_popup(ctx.config, ctx.touchscreen);
    let width = 360.0_f64.min((ctx.logical.width - 16.0).max(1.0));
    let height = crate::ui::banner_height(notification, density);
    desired.push((
        ctx.output,
        SurfaceKind::Banner,
        Rect::new(
            (ctx.logical.width - width - 8.0).max(0.0),
            (ctx.bar_height + 8.0).min(ctx.logical.height),
            width,
            height,
        ),
        density,
        if ctx.touchscreen {
            InputKind::Touch
        } else {
            InputKind::Pointer
        },
    ));
}

/// Layout facts for a notification banner. The banner is a popup; its control
/// row follows the density selected from the input that opened it, while the
/// summary/body rows are fixed single-line heights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BannerMetrics {
    pub width: f32,
    pub summary_top: f32,
    pub body_top: f32,
    pub control_height: f32,
    pub actions_height: f32,
    pub height: f32,
    pub close_size: f32,
}

impl BannerMetrics {
    pub fn of(notification: &crate::system::Notification, density: Density) -> Self {
        let metrics = UiMetrics::of(density);
        let actions = if notification.visible_actions().next().is_some() {
            metrics.control_height
        } else {
            0.0
        };
        let height = (58.0
            + if notification.body.is_empty() {
                0.0
            } else {
                30.0
            }
            + actions)
            .max(64.0);
        Self {
            width: 360.0,
            summary_top: 16.0,
            body_top: 40.0,
            control_height: metrics.control_height,
            actions_height: actions,
            height,
            close_size: 28.0,
        }
    }
}

pub fn banner_height(notification: &crate::system::Notification, density: Density) -> f64 {
    f64::from(BannerMetrics::of(notification, density).height)
}

fn push_menu(desired: &mut Vec<SurfaceSpec>, ctx: &OutputContext<'_>, state: &OutputSurfaces<'_>) {
    let menu = state.menu;
    if ctx.locked {
        return;
    }
    let Some(kind) = menu.open.or(menu.closing) else {
        return;
    };
    let density = Density::resolve_popup(ctx.config, menu.opened_by == InputKind::Touch);
    let row_height = UiMetrics::of(density).menu_row_height as f64;
    let (width, height, x) = match kind {
        TopBarMenuKind::Wifi => {
            let rows = state.system.network.networks.len().min(6) as f64;
            let password_active = state
                .system
                .password_ssid
                .as_ref()
                .is_some_and(|ssid| state.password.key == format!("network-password:{ssid}"));
            let password = if password_active {
                wifi_password_height(UiMetrics::of(density)) + 8.0
            } else {
                0.0
            };
            (
                320.0,
                48.0 + rows * 42.0
                    + f64::from(password)
                    + UiMetrics::of(density).popup_padding as f64,
                (ctx.logical.width - 328.0).max(0.0),
            )
        }
        TopBarMenuKind::System => (232.0, 8.0 * row_height + 16.0, 8.0),
        TopBarMenuKind::App => (232.0, 2.0 * row_height + 16.0, 8.0),
        TopBarMenuKind::Window => {
            let windows = state
                .title_windows
                .iter()
                .filter(|window| window.output == ctx.output)
                .count() as f64;
            (232.0, (5.0 + windows).max(2.0) * row_height + 16.0, 8.0)
        }
        TopBarMenuKind::Ime => (232.0, 2.0 * row_height + 16.0, 8.0),
        TopBarMenuKind::Battery => (232.0, 2.0 * row_height + 28.0, 8.0),
    };
    desired.push((
        ctx.output,
        SurfaceKind::Menu(kind),
        Rect::new(x, ctx.bar_height + 4.0, width, height),
        density,
        menu.opened_by,
    ));
}

fn apply_surface_diff(
    commands: &mut Commands,
    surfaces: &mut Query<(
        Entity,
        &mut UiSurface,
        Option<&crate::components::UiOffset>,
        Option<&crate::components::UiOpacity>,
        Option<&crate::components::UiScale>,
    )>,
    desired: &[SurfaceSpec],
    redraw: &mut ResMut<crate::ops::RedrawRequest>,
) {
    let mut existing: std::collections::HashMap<(Entity, SurfaceKind), Entity> =
        std::collections::HashMap::with_capacity(surfaces.iter().len());
    let mut duplicates: Vec<(Entity, Entity)> = Vec::new();
    for (entity, surface, _, _, _) in surfaces.iter() {
        if let Some(previous) = existing.insert((surface.output, surface.kind), entity) {
            duplicates.push((surface.output, previous));
        }
    }
    for (output, kind, rect, density, opened_by) in desired {
        if let Some(entity) = existing.remove(&(*output, *kind)) {
            if let Ok((_, mut surface, offset, opacity, scale)) = surfaces.get_mut(entity) {
                let next_rect = if matches!(kind, SurfaceKind::Menu(_)) {
                    surface.rect
                } else {
                    *rect
                };
                let updated = UiSurface {
                    rect: next_rect,
                    density: *density,
                    opened_by: *opened_by,
                    ..*surface
                };
                surface.set_if_neq(updated);
                if offset.is_none() {
                    commands
                        .entity(entity)
                        .insert(crate::components::UiOffset::default());
                }
                if opacity.is_none() {
                    commands
                        .entity(entity)
                        .insert(crate::components::UiOpacity::default());
                }
                if scale.is_none() {
                    commands
                        .entity(entity)
                        .insert(crate::components::UiScale::default());
                }
            }
        } else {
            commands.spawn((
                UiSurface {
                    output: *output,
                    kind: *kind,
                    rect: *rect,
                    density: *density,
                    opened_by: *opened_by,
                },
                crate::components::UiOffset::default(),
                crate::components::UiOpacity::default(),
                crate::components::UiScale::default(),
            ));
        }
    }
    for ((output, _), entity) in existing {
        redraw.queue(output);
        commands.entity(entity).despawn();
    }
    for (output, entity) in duplicates {
        redraw.queue(output);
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
    use crate::components::{UiOffset, UiOpacity, UiScale};

    #[test]
    fn color_parser_accepts_css_hex() {
        assert_eq!(Rgba::from_hex("#112233"), Some(Rgba::new(17, 34, 51, 255)));
        assert_eq!(Rgba::from_hex("11223380"), Some(Rgba::new(17, 34, 51, 128)));
        assert_eq!(Rgba::from_hex("oops"), None);
    }

    #[test]
    fn default_composite_keeps_the_layout_rect() {
        let rect = Rect::new(10.0, 20.0, 300.0, 200.0);
        assert_eq!(
            UiSurface::composited_rect(rect, UiComposite::default()),
            rect
        );
    }

    #[test]
    fn ui_scale_expands_the_hit_box_around_its_center() {
        let rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        let composite = UiComposite {
            scale: UiScale(1.1),
            ..UiComposite::default()
        };
        let scaled = UiSurface::composited_rect(rect, composite);
        assert!((scaled.x - -10.0).abs() < 1e-4);
        assert!((scaled.y - -5.0).abs() < 1e-4);
        assert!((scaled.width - 220.0).abs() < 1e-4);
        assert!((scaled.height - 110.0).abs() < 1e-4);
        assert!(scaled.contains(Point::new(-9.0, -4.0)));
        assert!(!rect.contains(Point::new(-9.0, -4.0)));
    }

    #[test]
    fn ui_opacity_does_not_change_geometry() {
        let rect = Rect::new(10.0, 20.0, 300.0, 200.0);
        let with_opacity = UiComposite {
            opacity: UiOpacity(0.3),
            ..UiComposite::default()
        };
        assert_eq!(UiSurface::composited_rect(rect, with_opacity), rect);
    }

    #[test]
    fn offset_moves_the_hit_box_without_touching_the_layout_rect() {
        let rect = Rect::new(10.0, 20.0, 300.0, 200.0);
        let composite = UiComposite {
            offset: UiOffset(Point::new(5.0, -8.0)),
            ..UiComposite::default()
        };
        let moved = UiSurface::composited_rect(rect, composite);
        assert_eq!(moved.x, 15.0);
        assert_eq!(moved.y, 12.0);
        assert_eq!(moved.width, rect.width);
        assert_eq!(moved.height, rect.height);
    }
}
