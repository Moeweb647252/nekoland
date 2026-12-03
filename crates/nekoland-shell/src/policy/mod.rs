//! Input-driven shell policy that does not depend on smithay (R-CRATE-1).

mod ingest;
mod input;
mod layout;
mod recognizer;
mod stage;
mod system;
mod ui_input;

pub use ingest::*;
pub use input::*;
pub use layout::*;
pub use recognizer::*;
pub use stage::*;
pub use system::*;
pub use ui_input::*;

use std::time::Duration;

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    ShellConfig,
    animation::{SpringConfig, VisualAnimation, VisualSpring},
    components::{
        CanvasRect, CanvasViewport, InputDevices, LayoutRect, OnOutput, OutputStage, SizeHints,
        SnapPreview, Stacking, TargetRect, TargetStates, Visual, WorkArea,
    },
    geometry::Point as ShellPoint,
    gesture::{TouchPhase, TouchSlot},
    ops::{Op, PendingOps, TimerKey},
    shell::TouchOwner,
    stage::{Side, StageMode, divider_hit, leaves_split, nearest_ratio},
    switcher::{Switcher, SwitcherModifier, SwitcherMsg},
    system::{Power, PowerState},
    time::{FrameClock, TimerFired},
    ui::{Density, InputKind, PowerMenu, UiAction, UiMetrics},
};

#[derive(Message, Debug, Clone, PartialEq)]
pub enum StageCmd {
    FocusFloating {
        output: Entity,
        window: Entity,
    },
    FocusSide {
        output: Entity,
        side: Side,
    },
    Snap {
        output: Entity,
        window: Entity,
        left: bool,
    },
    Split {
        output: Entity,
        first: Entity,
        second: Entity,
        ratio: crate::stage::Ratio,
        focus: Option<Side>,
    },
    SetSplitRatio {
        output: Entity,
        ratio: crate::stage::Ratio,
    },
    LeaveSplit {
        output: Entity,
        keep: Entity,
    },
    ShowOverview {
        output: Entity,
    },
    ExitOverview {
        output: Entity,
    },
    Maximize {
        output: Entity,
        window: Entity,
    },
    Restore {
        output: Entity,
        window: Entity,
    },
    ToggleMaximize {
        output: Entity,
        window: Entity,
    },
    OpenFromOverview {
        output: Entity,
        window: Entity,
    },
    RestoreSplitFromOverview {
        output: Entity,
        first: Entity,
        second: Entity,
        ratio: crate::stage::Ratio,
        focused: Side,
    },
    SwitcherSelect {
        output: Entity,
        window: Entity,
    },
    SwitchRelative {
        output: Entity,
        next: bool,
    },
    SelectRecent {
        output: Entity,
        index: usize,
    },
    PanCanvas {
        output: Entity,
        delta: ShellPoint,
    },
    CenterWindow {
        output: Entity,
        window: Entity,
    },
    Raise {
        output: Entity,
        window: Entity,
    },
    Preview {
        output: Entity,
        window: Entity,
        preview: Option<SnapPreview>,
    },
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum SystemCmd {
    ClosePopups,
    CloseControlCenter,
    ToggleControlCenter {
        opened_by: InputKind,
    },
    SetControlCenter {
        open: bool,
        progress: f64,
        opened_by: InputKind,
    },
    SetNotificationCenter {
        open: bool,
        progress: f64,
        opened_by: InputKind,
    },
    SetLaunchpadProgress(f64),
    SetWindowListProgress(f64),
    ToggleNotificationGroup(String),
    CalendarDelta(i32),
    CloseNotificationCenter,
    NotificationDefault(u32),
    NotificationAction(usize),
    ConnectNetwork(String),
    SubmitNetworkPassword,
    FocusPassword,
    SetNetworkPassword(String),
    LaunchApp(String),
    OpenDesktopFile(String),
    QuitApp,
    AboutSystem,
    AboutApp,
    SetInputMethod(String),
    PowerActivate(crate::ui::PowerAction),
    PowerConfirm(crate::ui::PowerAction),
    ClearText,
    SetOskTextInputPresence(bool),
    OskKey(crate::osk::OskKeyId),
    OskAlternate(usize),
    OskHighlightAlternate(usize),
    OskCandidate(usize),
    OskPagePrevious,
    OskPageNext,
    DismissBanner,
    OpenControlCenter {
        page: crate::system::QuickPage,
        opened_by: InputKind,
    },
    ToggleMenu {
        kind: crate::ui::TopBarMenuKind,
        opened_by: InputKind,
    },
    CloseMenu,
    ClosePowerMenu,
    ConfirmPower(crate::ui::PowerAction),
    CancelPower,
    MoveOsk {
        position: ShellPoint,
    },
    SetOskForm(crate::osk::OskForm),
    ToggleOskFormPicker,
    CloseOskFormPicker,
    OskHide,
    OskManualShow,
    OskManualHide,
    OskManualToggle,
    OskPress {
        key: crate::osk::OskKeyId,
        screen: crate::geometry::Rect,
    },
    OskRelease {
        key: crate::osk::OskKeyId,
        time: Duration,
    },
    OskClearPressed,
    OskScrollCandidates {
        delta: isize,
        window: usize,
    },
    ToggleRotationLock,
    CycleOsk,
    ToggleDoNotDisturb,
    ClearNotifications,
    ClearNotification(u32),
    ClearTextField {
        entity: Entity,
    },
    SetTextField {
        entity: Entity,
        value: String,
    },
    EditTextField {
        entity: Entity,
        edit: crate::ui::TextFieldEdit,
    },
    SpawnTextField {
        field: crate::ui::UiTextField,
    },
    SetPasswordDraft {
        key: String,
        value: String,
    },
    CloseOsd,
    RevealStatusBar,
    HideStatusBar,
    Launchpad(crate::apps::LaunchpadCmd),
    NetworkPage,
    BluetoothPage,
    NetworkBack,
    NetworkScan {
        scanning: bool,
    },
    SetNetworkPasswordSsid(Option<String>),
    SetNetworkError(Option<String>),
    SetVolumePercent(f64),
    ToggleVolumeMuted,
    SetVolumeMuted(bool),
    ToggleWifi,
    ToggleBluetooth,
    SetBacklightPercent(f64),
    CloseWindowList,
    SwitcherSelect(Entity),
    CloseSwitcher,
    NotificationClosed(u32),
    ArmTimer(TimerKey, Duration),
    DisarmTimer(TimerKey),
    SaveOskState,
}

#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub enum ClientMsg {
    Mapped(Entity),
    Unmapped(Entity),
    Destroyed(Entity),
    FullscreenRequest(Entity, bool),
    MinimizeRequest(Entity),
    MoveToOutput(Entity, Entity),
    InteractedWith(Entity),
    Focus(Entity),
    Raised(Entity),
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimateForeground(pub Entity);

#[derive(Message, Debug, Clone, PartialEq)]
pub struct OwnedTouch {
    pub slot: TouchSlot,
    pub phase: TouchPhase,
    pub pos: ShellPoint,
    pub output: Entity,
    pub time: Duration,
    pub owner: TouchOwner,
}

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct EdgeGestureStart {
    pub output: Option<Entity>,
    pub open: bool,
    pub progress: f64,
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum OwnedPointer {
    Move {
        output: Entity,
        pos: ShellPoint,
    },
    Button {
        output: Entity,
        pos: ShellPoint,
        button: crate::ui::PointerButton,
        pressed: bool,
    },
    Axis {
        output: Entity,
        delta: ShellPoint,
    },
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct Gestures {
    pub active: Vec<OwnedTouch>,
    pub canvas: Option<CanvasPan>,
    pub touchpad: Option<TouchpadState>,
    pub bottom: Option<(TouchSlot, crate::gesture::BottomEdgeGesture)>,
    pub top: Option<(TouchSlot, crate::gesture::TopEdgeGesture)>,
    pub right: Option<(TouchSlot, crate::gesture::RightEdgeGesture)>,
    pub swipe: Option<crate::gesture::FourFingerGesture>,
    pub swipe_from_touch: bool,
    pub touchpad_fingers: u32,
    pub swipe_pos: ShellPoint,
    pub window_drag: Option<WindowDrag>,
    pub divider: Option<DividerDrag>,
    pub last_title_click: Option<(Entity, ShellPoint, Duration)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureSource {
    Touch(TouchSlot),
    Pointer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowDragKind {
    Move,
    ResizeLeft,
    ResizeRight,
    ResizeTop,
    ResizeBottom,
    ResizeTopLeft,
    ResizeTopRight,
    ResizeBottomLeft,
    ResizeBottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowDrag {
    pub source: GestureSource,
    pub output: Entity,
    pub window: Entity,
    pub start: ShellPoint,
    pub origin: crate::geometry::Rect,
    pub kind: WindowDragKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DividerDrag {
    pub source: GestureSource,
    pub output: Entity,
    pub vertical: bool,
    pub position: ShellPoint,
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum SwipeMsg {
    Begin { output: Entity, fingers: u32 },
    Update { dx: f64, dy: f64, time: Duration },
    End { cancelled: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasPan {
    pub slots: Vec<TouchSlot>,
    pub start: ShellPoint,
    pub last: ShellPoint,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TouchpadState {
    pub slot: TouchSlot,
    pub start: ShellPoint,
    pub last: ShellPoint,
    pub started: Duration,
    pub moved: bool,
}

#[derive(Message, Debug, Clone, PartialEq)]
pub struct UiActionMsg {
    pub output: Entity,
    pub surface: Option<Entity>,
    pub opened_by: InputKind,
    pub action: UiAction,
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum SystemMsg {
    PowerButton {
        pressed: bool,
    },
    PowerButtonTap,
    TabletMode(bool),
    Lid(bool),
    SuperPressed,
    SuperReleased,
    KeyPressed,
    ShowOsd {
        text: String,
        value: Option<f32>,
        kind: crate::ui::OsdKind,
    },
    ShowNotification(crate::system::Notification),
    NotificationReceived(crate::system::Notification),
    SystemNotice(String),
    HideNotification,
    BannerHover(bool),
    RevealStatusBar,
    HideStatusBar,
    InputDevice(InputDeviceMsg),
    Battery(crate::system::BatteryInfo),
    Network(crate::system::NetworkInfo),
    Bluetooth(crate::system::BluetoothInfo),
    Volume(crate::system::VolumeInfo),
    Backlight(crate::system::BacklightInfo),
    NetworkConnecting {
        ssid: Option<String>,
    },
    Osk(OskMsg),
    InternalFocus(Option<Entity>),
    NotificationClosed(u32),
    Split {
        output: Entity,
        first: Entity,
        second: Entity,
        ratio: crate::stage::Ratio,
        focus: Option<Side>,
    },
    SnapWindow {
        output: Entity,
        window: Entity,
        left: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum OskMsg {
    ShowRequested,
    HideRequested,
    Preedit(String),
    PreeditCaret(i32),
    Candidates {
        items: Vec<String>,
        has_previous: bool,
        has_next: bool,
        page: i32,
        selected: i32,
    },
    Deactivated,
    InputMethods {
        entries: Vec<crate::osk::ImeEntry>,
        current: String,
    },
    CurrentIme(String),
    InternalActivated(bool),
    InternalDeactivated,
    ContentActivated {
        content: crate::osk::OskContentType,
        physical_keyboard: bool,
        tablet_mode: bool,
    },
    ContentDeactivated,
    FcitxAvailable(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputDeviceMsg {
    KeyboardAdded(String),
    PointerAdded,
    TouchscreenAdded {
        device: String,
        output: Entity,
    },
    TabletToolAdded(String),
    Removed {
        device: String,
        was_touchscreen: Option<Entity>,
    },
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserActivity(pub Duration);

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemInput {
    pub power_button_down: bool,
    pub power_hold_fired: bool,
    pub super_pressed: bool,
    pub super_used: bool,
    pub super_taps: u64,
}

impl SystemMsg {
    pub fn power_button(pressed: bool) -> Self {
        Self::PowerButton { pressed }
    }
}

#[derive(SystemParam)]
pub struct MessageParams<'w, 's> {
    messages: MessageReader<'w, 's, SystemMsg>,
    activity: MessageReader<'w, 's, UserActivity>,
    config: Res<'w, ShellConfig>,
    clock: Res<'w, FrameClock>,
    input: ResMut<'w, SystemInput>,
    power: ResMut<'w, Power>,
    devices: ResMut<'w, InputDevices>,
    menu: Res<'w, PowerMenu>,
    osd: ResMut<'w, crate::ui::Osd>,
    banner: ResMut<'w, crate::system::NotificationBanner>,
    reveal: ResMut<'w, crate::system::StatusBarReveal>,
    system: ResMut<'w, crate::system::SystemStatus>,
    ui_actions: MessageReader<'w, 's, UiActionMsg>,
    app_msgs: MessageReader<'w, 's, crate::apps::AppListMsg>,
    app_list: ResMut<'w, crate::apps::AppList>,
    launchpad: ResMut<'w, crate::apps::Launchpad>,
    control_center: ResMut<'w, crate::ControlCenter>,
    notification_panel: ResMut<'w, crate::system::NotificationPanel>,
    notifications: ResMut<'w, crate::system::NotificationCenter>,
    top_bar_menu: ResMut<'w, crate::ui::TopBarMenu>,
    switcher: ResMut<'w, Switcher>,
    window_list: ResMut<'w, crate::components::WindowListState>,
    rotation: ResMut<'w, crate::components::Rotation>,
    osk: ResMut<'w, crate::osk::Osk>,
    internal_focus: ResMut<'w, crate::system::InternalFocus>,
    ops: ResMut<'w, PendingOps>,
    outputs: Query<'w, 's, &'static mut crate::components::OutputStage>,
    areas: Query<'w, 's, &'static WorkArea>,
    hints: Query<'w, 's, (Entity, &'static SizeHints)>,
    states: Query<'w, 's, &'static mut TargetStates>,
    viewports: Query<'w, 's, &'static mut CanvasViewport>,
    canvas: Query<'w, 's, &'static CanvasRect>,
    switcher_msgs: MessageReader<'w, 's, SwitcherMsg>,
}

pub fn handle_messages(params: MessageParams) {
    let MessageParams {
        mut messages,
        mut activity,
        config,
        clock,
        mut input,
        mut power,
        mut devices,
        menu,
        mut osd,
        mut banner,
        mut reveal,
        mut system,
        mut ui_actions,
        mut app_msgs,
        mut app_list,
        mut launchpad,
        mut control_center,
        mut notification_panel,
        mut notifications,
        mut top_bar_menu,
        mut switcher,
        mut window_list,
        mut rotation,
        mut osk,
        mut internal_focus,
        mut ops,
        mut outputs,
        areas,
        hints,
        mut states,
        mut viewports,
        canvas,
        mut switcher_msgs,
    } = params;
    for event in messages.read() {
        match *event {
            SystemMsg::PowerButton { pressed: true } => {
                input.power_button_down = true;
                input.power_hold_fired = false;
                ops.push(Op::ArmTimer(
                    TimerKey::PowerButtonHold,
                    Duration::from_millis(config.0.power.menu_hold_ms as u64),
                ));
            }
            SystemMsg::PowerButton { pressed: false } => {
                if input.power_button_down && !input.power_hold_fired {
                    ops.push(Op::PowerTap);
                }
                input.power_button_down = false;
                input.power_hold_fired = false;
                ops.push(Op::DisarmTimer(TimerKey::PowerButtonHold));
            }
            SystemMsg::PowerButtonTap => {
                if !menu.open {
                    ops.push(Op::PowerTap);
                }
            }
            SystemMsg::TabletMode(on) => devices.tablet_mode = on,
            SystemMsg::Lid(closed) => {
                devices.lid_closed = closed;
                if closed {
                    ops.push(Op::SetPower(PowerState::Off));
                } else if power.state == PowerState::Off {
                    ops.push(Op::SetPower(PowerState::Active));
                }
            }
            SystemMsg::SuperPressed => {
                input.super_pressed = true;
                input.super_used = false;
            }
            SystemMsg::SuperReleased => {
                if switcher.active {
                    if let Some(index) = switcher.release(SwitcherModifier::Super) {
                        apply_switcher_selection(&mut outputs, index, &mut ops);
                    }
                    ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
                } else if input.super_pressed && !input.super_used {
                    input.super_taps = input.super_taps.saturating_add(1);
                    launchpad.open = true;
                    launchpad.set_progress(1.0);
                    launchpad.opened_by = InputKind::Keyboard;
                    launchpad.search_focus = true;
                    launchpad.page = 0;
                    launchpad.context_app = None;
                    control_center.open = false;
                    control_center.progress = 0.0;
                    notification_panel.open = false;
                    notification_panel.progress = 0.0;
                    top_bar_menu.close();
                    window_list.progress = 0.0;
                }
                input.super_pressed = false;
                input.super_used = false;
            }
            SystemMsg::KeyPressed if input.super_pressed => input.super_used = true,
            SystemMsg::KeyPressed => {}
            SystemMsg::ShowOsd {
                ref text,
                value,
                kind,
            } => {
                osd.visible = true;
                osd.text = text.clone();
                osd.value = value;
                osd.kind = kind;
                ops.push(Op::ArmTimer(TimerKey::OsdHide, Duration::from_millis(1500)));
            }
            SystemMsg::ShowNotification(ref notification) => {
                banner.visible = true;
                banner.notification = Some(notification.clone());
                if notification.urgency < 2 {
                    ops.push(Op::ArmTimer(
                        TimerKey::NotificationHide,
                        Duration::from_millis(5000),
                    ));
                } else {
                    ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
                }
            }
            SystemMsg::NotificationReceived(ref notification) => {
                if let Some(existing) = notifications
                    .items
                    .iter_mut()
                    .find(|existing| existing.id == notification.id)
                {
                    *existing = notification.clone();
                } else {
                    notifications.items.insert(0, notification.clone());
                    notifications.items.truncate(50);
                }
                if !system.do_not_disturb {
                    banner.visible = true;
                    banner.notification = Some(notification.clone());
                    if notification.urgency < 2 {
                        ops.push(Op::ArmTimer(
                            TimerKey::NotificationHide,
                            Duration::from_millis(5000),
                        ));
                    } else {
                        ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
                    }
                }
            }
            SystemMsg::SystemNotice(ref text) => {
                banner.visible = true;
                banner.notification = Some(crate::system::Notification {
                    id: 0,
                    app_name: "系统".to_owned(),
                    summary: text.clone(),
                    body: String::new(),
                    urgency: 1,
                    actions: Vec::new(),
                    received: clock.now,
                });
                ops.push(Op::ArmTimer(
                    TimerKey::NotificationHide,
                    Duration::from_secs(3),
                ));
            }
            SystemMsg::HideNotification => {
                banner.visible = false;
                banner.notification = None;
                ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            }
            SystemMsg::BannerHover(hovered) => {
                banner.hovered = hovered;
                if !banner.visible {
                    continue;
                }
                if hovered
                    && banner
                        .notification
                        .as_ref()
                        .is_some_and(|notification| notification.urgency < 2)
                {
                    ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
                } else if banner
                    .notification
                    .as_ref()
                    .is_some_and(|notification| notification.urgency < 2)
                {
                    ops.push(Op::ArmTimer(
                        TimerKey::NotificationHide,
                        Duration::from_millis(5000),
                    ));
                }
            }
            SystemMsg::RevealStatusBar => {
                reveal.visible = true;
                ops.push(Op::ArmTimer(
                    TimerKey::StatusBarReveal,
                    Duration::from_secs(3),
                ));
            }
            SystemMsg::HideStatusBar => {
                reveal.visible = false;
                ops.push(Op::DisarmTimer(TimerKey::StatusBarReveal));
            }
            SystemMsg::InputDevice(InputDeviceMsg::KeyboardAdded(ref id)) => {
                devices.keyboards.insert(id.clone());
            }
            SystemMsg::InputDevice(InputDeviceMsg::PointerAdded) => {
                devices.pointer = true;
            }
            SystemMsg::InputDevice(InputDeviceMsg::TouchscreenAdded { ref device, output }) => {
                devices.touchscreens.insert(device.clone(), output);
            }
            SystemMsg::InputDevice(InputDeviceMsg::TabletToolAdded(ref id)) => {
                devices.tablet_tools.insert(id.clone());
            }
            SystemMsg::InputDevice(InputDeviceMsg::Removed {
                ref device,
                was_touchscreen,
            }) => {
                devices.keyboards.remove(device);
                devices.touchscreens.remove(device);
                devices.tablet_tools.remove(device);
                let _ = was_touchscreen;
            }
            SystemMsg::Battery(ref battery) => {
                system.battery = battery.clone();
            }
            SystemMsg::Network(ref network) => {
                system.network = network.clone();
            }
            SystemMsg::Bluetooth(ref bluetooth) => {
                system.bluetooth = bluetooth.clone();
            }
            SystemMsg::Volume(ref volume) => {
                system.volume = volume.clone();
            }
            SystemMsg::Backlight(ref backlight) => {
                system.backlight = backlight.clone();
            }
            SystemMsg::NetworkConnecting { ref ssid } => {
                system.password_ssid = None;
                system.network.connecting = ssid.clone();
                system.network.error = None;
            }
            SystemMsg::Osk(ref message) => match message {
                OskMsg::ShowRequested => {
                    if osk.text_input_active {
                        osk.visible = true;
                        osk.reason = Some(crate::osk::OskReason::Auto);
                    }
                }
                OskMsg::HideRequested => {
                    osk.visible = false;
                    osk.reason = None;
                    osk.clear_candidates();
                }
                OskMsg::Preedit(text) => osk.preedit = text.clone(),
                OskMsg::PreeditCaret(caret) => osk.preedit_caret = *caret,
                OskMsg::Candidates {
                    items,
                    has_previous,
                    has_next,
                    page,
                    selected,
                } => {
                    osk.candidates = items.clone();
                    osk.candidates_have_previous = *has_previous;
                    osk.candidates_have_next = *has_next;
                    osk.candidate_page = *page;
                    osk.candidate_selected = *selected;
                    osk.candidate_offset = 0;
                }
                OskMsg::Deactivated => {
                    osk.ime_name.clear();
                    osk.preedit.clear();
                }
                OskMsg::InputMethods { entries, current } => {
                    osk.ime_group = entries.clone();
                    osk.apply_current_ime(current);
                }
                OskMsg::CurrentIme(name) => osk.apply_current_ime(name),
                OskMsg::InternalActivated(secret) => osk.internal_activated(*secret),
                OskMsg::InternalDeactivated => osk.internal_deactivated(),
                OskMsg::ContentActivated {
                    content,
                    physical_keyboard,
                    tablet_mode,
                } => {
                    osk.focused_has_text_input = true;
                    osk.content_activated(*content, *physical_keyboard, *tablet_mode);
                }
                OskMsg::ContentDeactivated => {
                    osk.focused_has_text_input = false;
                    osk.content_deactivated();
                }
                OskMsg::FcitxAvailable(available) => {
                    if osk.fcitx_available != *available {
                        osk.fcitx_available = *available;
                        if !available {
                            osk.clear_candidates();
                        }
                    }
                }
            },
            SystemMsg::InternalFocus(entity) => internal_focus.0 = entity,
            SystemMsg::NotificationClosed(id) => {
                notifications
                    .items
                    .retain(|notification| notification.id != id);
            }
            SystemMsg::Split {
                output,
                first,
                second,
                ratio,
                focus,
            } => {
                eprintln!(
                    "shell split msg output={output:?} first={first:?} second={second:?} ratio={ratio:?} focus={focus:?}"
                );
                let area = areas.get(output).map(|area| area.0).unwrap_or_default();
                let minima: Vec<(Entity, f64)> = hints
                    .iter()
                    .map(|(entity, hints)| {
                        (
                            entity,
                            if area.height > area.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            },
                        )
                    })
                    .collect();
                let minimum = |entity| {
                    minima
                        .iter()
                        .find(|(candidate, _)| *candidate == entity)
                        .map_or(0.0, |(_, minimum)| *minimum)
                };
                if let Ok(mut stage) = outputs.get_mut(output)
                    && stage
                        .0
                        .enter_split(first, second, ratio, true, area, minimum)
                        .is_ok()
                {
                    eprintln!("shell split entered");
                    if let Some(focus) = focus {
                        stage.0.focus_side(focus);
                    }
                    for window in [first, second] {
                        if let Ok(mut states) = states.get_mut(window) {
                            states.tiled = true;
                            states.maximized = false;
                            states.activated = window == first;
                        }
                    }
                    ops.push(Op::FocusWindow(first));
                }
            }
            SystemMsg::SnapWindow {
                output,
                window,
                left,
            } => {
                let area = areas.get(output).map(|area| area.0).unwrap_or_default();
                let minima: Vec<(Entity, f64)> = hints
                    .iter()
                    .map(|(entity, hints)| {
                        (
                            entity,
                            if area.height > area.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            },
                        )
                    })
                    .collect();
                let minimum = |entity| {
                    minima
                        .iter()
                        .find(|(candidate, _)| *candidate == entity)
                        .map_or(0.0, |(_, minimum)| *minimum)
                };
                if let Ok(mut stage) = outputs.get_mut(output)
                    && stage.0.snap(window, left, area, minimum).is_some()
                    && let Ok(mut states) = states.get_mut(window)
                {
                    states.activated = true;
                    states.tiled = true;
                    states.maximized = false;
                }
            }
        }
    }
    for UserActivity(at) in activity.read() {
        power.last_activity = power.last_activity.max(*at);
        if power.state == PowerState::Dimmed && !clock.now.is_zero() {
            ops.push(Op::SetPower(PowerState::Active));
        }
    }
    for crate::apps::AppListMsg(entries) in app_msgs.read() {
        app_list.entries = entries.clone();
    }
    for message in switcher_msgs.read() {
        match *message {
            SwitcherMsg::Step {
                modifier,
                backwards,
            } => {
                let Some((output, count)) = outputs
                    .iter_mut()
                    .next()
                    .map(|stage| (stage.0.recents.len(), stage.0.recents.len()))
                else {
                    continue;
                };
                let _ = output;
                let was_active = switcher.active;
                if switcher.step(modifier, backwards, count, InputKind::Keyboard) && !was_active {
                    ops.push(Op::ArmTimer(
                        TimerKey::SwitcherShow,
                        Switcher::quick_press_delay(),
                    ));
                }
            }
            SwitcherMsg::Release { modifier } => {
                if let Some(index) = switcher.release(modifier) {
                    apply_switcher_selection(&mut outputs, index, &mut ops);
                }
                ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            }
            SwitcherMsg::Cancel => {
                if switcher.cancel() {
                    ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
                }
            }
        }
    }
    for msg in ui_actions.read() {
        match msg.action {
            UiAction::CloseControlCenter => {
                control_center.open = false;
                control_center.progress = 0.0;
            }
            UiAction::CloseTopBarMenu => {
                top_bar_menu.close();
            }
            UiAction::ToggleControlCenter => {
                control_center.open = !control_center.open;
                control_center.progress = if control_center.open { 1.0 } else { 0.0 };
                if control_center.open {
                    control_center.opened_by = msg.opened_by;
                    control_center.focus = 0;
                    notification_panel.open = false;
                    notification_panel.progress = 0.0;
                    top_bar_menu.close();
                }
            }
            UiAction::OpenNotificationCenter => {
                notification_panel.open = !notification_panel.open;
                notification_panel.progress = if notification_panel.open { 1.0 } else { 0.0 };
                if notification_panel.open {
                    notification_panel.opened_by = msg.opened_by;
                    control_center.open = false;
                    control_center.progress = 0.0;
                    top_bar_menu.close();
                }
            }
            UiAction::CloseNotificationCenter => {
                notification_panel.open = false;
                notification_panel.progress = 0.0;
            }
            UiAction::CalendarPrevious | UiAction::CalendarNext => {
                let delta = if matches!(msg.action, UiAction::CalendarPrevious) {
                    -1
                } else {
                    1
                };
                notification_panel.calendar_month_offset =
                    (notification_panel.calendar_month_offset + delta).clamp(-120, 120);
            }
            UiAction::ToggleNotificationGroup(ref app) => {
                notification_panel.expanded_app =
                    if notification_panel.expanded_app.as_deref() == Some(app.as_str()) {
                        None
                    } else {
                        Some(app.clone())
                    };
            }
            UiAction::OpenLaunchpad => {
                launchpad.open = !launchpad.open;
                let progress = if launchpad.open { 1.0 } else { 0.0 };
                launchpad.set_progress(progress);
                if launchpad.open {
                    launchpad.opened_by = msg.opened_by;
                    launchpad.search_focus = true;
                    launchpad.page = 0;
                    launchpad.context_app = None;
                    control_center.open = false;
                    control_center.progress = 0.0;
                    notification_panel.open = false;
                    notification_panel.progress = 0.0;
                    top_bar_menu.close();
                    window_list.progress = 0.0;
                } else {
                    launchpad.search_focus = false;
                    launchpad.context_app = None;
                }
            }
            UiAction::CloseLaunchpad => {
                launchpad.open = false;
                launchpad.set_progress(0.0);
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
            UiAction::SetLaunchpadQuery(ref query) => {
                launchpad.query = query.clone();
                launchpad.page = 0;
            }
            UiAction::SetLaunchpadPage(page) => {
                launchpad.page = page;
            }
            UiAction::NextLaunchpadPage => {
                launchpad.page = launchpad.page.saturating_add(1);
            }
            UiAction::PreviousLaunchpadPage => {
                launchpad.page = launchpad.page.saturating_sub(1);
            }
            UiAction::OpenLaunchpadContext(ref id) => {
                launchpad.context_app = Some(id.clone());
            }
            UiAction::CloseLaunchpadContext => {
                launchpad.context_app = None;
            }
            UiAction::ReorderLaunchpadApp { ref id, ref before } => {
                if launchpad.move_app(&mut app_list, id, before.as_deref()) {
                    push_launchpad_state(&app_list, &mut ops);
                }
            }
            UiAction::HideLaunchpadApp(ref id) => {
                if launchpad.hide_app(&mut app_list, id) {
                    push_launchpad_state(&app_list, &mut ops);
                }
            }
            UiAction::OpenDesktopFile(ref id) => {
                if let Some(path) = app_list
                    .entries
                    .iter()
                    .find(|entry| &entry.id == id)
                    .and_then(|entry| entry.desktop_path.clone())
                {
                    ops.push(Op::OpenPath(path));
                }
                launchpad.context_app = None;
            }
            UiAction::LaunchApp(ref id) => {
                if let Some(app) = app_list.entries.iter().find(|app| &app.id == id)
                    && !app.exec.is_empty()
                {
                    ops.push(Op::Spawn(crate::ops::SpawnRequest::Command {
                        argv: app.exec.clone(),
                        activation_token: None,
                    }));
                }
                launchpad.open = false;
                launchpad.set_progress(0.0);
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
            UiAction::Overview => {
                window_list.opened_by = msg.opened_by;
                if let Some(mut stage) = outputs.iter_mut().next() {
                    stage.0.show_overview();
                    window_list.progress = 1.0;
                }
                launchpad.open = false;
                launchpad.set_progress(0.0);
                control_center.open = false;
                notification_panel.open = false;
                top_bar_menu.close();
            }
            UiAction::CloseWindowList => {
                if let Some(mut stage) = outputs.iter_mut().next() {
                    stage.0.return_from_overview();
                }
                window_list.progress = 0.0;
            }
            UiAction::FocusWindow(window) | UiAction::OpenWindow(window) => {
                if let Ok(mut stage) = outputs.get_mut(msg.output) {
                    stage.0.focus_floating(window);
                }
                if let Ok(mut states) = states.get_mut(window) {
                    states.activated = true;
                }
                ops.push(Op::FocusWindow(window));
            }
            UiAction::MaximizeWindow(window) => {
                let changed = outputs
                    .get_mut(msg.output)
                    .is_ok_and(|mut stage| stage.0.maximize(window));
                if changed && let Ok(mut states) = states.get_mut(window) {
                    states.activated = true;
                    states.maximized = true;
                    states.tiled = false;
                }
            }
            UiAction::SnapWindow(window, left) => {
                let area = areas.get(msg.output).map(|area| area.0).unwrap_or_default();
                let minima: Vec<(Entity, f64)> = hints
                    .iter()
                    .map(|(entity, hints)| {
                        (
                            entity,
                            if area.height > area.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            },
                        )
                    })
                    .collect();
                let minimum = |entity| {
                    minima
                        .iter()
                        .find(|(candidate, _)| *candidate == entity)
                        .map_or(0.0, |(_, minimum)| *minimum)
                };
                if let Ok(mut stage) = outputs.get_mut(msg.output)
                    && stage.0.snap(window, left, area, minimum).is_some()
                    && let Ok(mut states) = states.get_mut(window)
                {
                    states.activated = true;
                    states.tiled = true;
                    states.maximized = false;
                }
            }
            UiAction::RestoreSplit {
                first,
                second,
                ratio,
                focused,
            } => {
                let area = areas.get(msg.output).map(|area| area.0).unwrap_or_default();
                let minima: Vec<(Entity, f64)> = hints
                    .iter()
                    .map(|(entity, hints)| {
                        (
                            entity,
                            if area.height > area.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            },
                        )
                    })
                    .collect();
                let minimum = |entity| {
                    minima
                        .iter()
                        .find(|(candidate, _)| *candidate == entity)
                        .map_or(0.0, |(_, minimum)| *minimum)
                };
                if let Ok(mut stage) = outputs.get_mut(msg.output)
                    && stage
                        .0
                        .enter_split(first, second, ratio, true, area, minimum)
                        .is_ok()
                {
                    stage.0.focus_side(focused);
                    for window in [first, second] {
                        if let Ok(mut states) = states.get_mut(window) {
                            states.tiled = true;
                            states.maximized = false;
                            states.activated = window == first;
                        }
                    }
                }
            }
            UiAction::CenterWindow(window) => {
                let area = areas.get(msg.output).map(|area| area.0).unwrap_or_default();
                let canvas = canvas.get(window).map(|canvas| canvas.0).ok();
                if let Ok(mut viewport) = viewports.get_mut(msg.output)
                    && let Some(canvas) = canvas
                {
                    viewport.x = canvas.x + canvas.width * 0.5 - area.width * 0.5;
                    viewport.y = canvas.y + canvas.height * 0.5 - area.height * 0.5;
                }
            }
            UiAction::CloseWindow(window) => ops.push(Op::CloseWindow(window)),
            UiAction::SwitcherSelect(window) => {
                if let Some(mut stage) = outputs.iter_mut().next() {
                    stage.0.focus_floating(window);
                }
                if let Some(mut stage) = outputs.iter_mut().next()
                    && let Some(index) = stage
                        .0
                        .recents
                        .iter()
                        .position(|item| item.contains(window))
                {
                    stage.0.select_recent(index);
                }
                switcher.reset();
                ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            }
            UiAction::CloseSwitcher => {
                switcher.reset();
                ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            }
            UiAction::ClearNotifications => notifications.items.clear(),
            UiAction::ClearNotification(id) => {
                notifications.items.retain(|item| item.id != id);
            }
            UiAction::DismissBanner => {
                banner.visible = false;
                banner.notification = None;
                ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            }
            UiAction::NetworkPage => {
                control_center.page = crate::system::QuickPage::Network;
            }
            UiAction::BluetoothPage => {
                control_center.page = crate::system::QuickPage::Bluetooth;
            }
            UiAction::NetworkBack => {
                control_center.page = crate::system::QuickPage::Main;
                system.password_ssid = None;
                system.network.error = None;
            }
            UiAction::ToggleDoNotDisturb => {
                system.do_not_disturb = !system.do_not_disturb;
                banner.visible = false;
                banner.notification = None;
                ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            }
            UiAction::ToggleRotationLock => {
                rotation.locked = !rotation.locked;
            }
            UiAction::CycleOsk => {
                osk.cycle_mode();
            }
            _ => {}
        }
    }
}

#[derive(SystemParam)]
pub struct GestureParams<'w, 's> {
    touches: MessageReader<'w, 's, OwnedTouch>,
    pointers: MessageReader<'w, 's, OwnedPointer>,
    gestures: ResMut<'w, Gestures>,
    config: Res<'w, ShellConfig>,
    devices: Res<'w, InputDevices>,
    clock: Res<'w, FrameClock>,
    ops: ResMut<'w, PendingOps>,
    outputs: Query<'w, 's, Entity, With<OutputStage>>,
    sizes: Query<'w, 's, &'static crate::components::OutputMode>,
    stages: Query<'w, 's, &'static mut crate::components::OutputStage>,
    windows: Query<'w, 's, (Entity, &'static LayoutRect, Option<&'static OnOutput>)>,
    geometry: Query<
        'w,
        's,
        (
            &'static mut CanvasRect,
            &'static mut TargetRect,
            Option<&'static mut TargetStates>,
        ),
    >,
    viewports: Query<'w, 's, &'static mut CanvasViewport>,
    hints: Query<'w, 's, &'static SizeHints>,
    areas: Query<'w, 's, &'static WorkArea>,
    stacking: Query<'w, 's, (Entity, &'static mut Stacking)>,
    commands: Commands<'w, 's>,
    panel: ResMut<'w, crate::ControlCenter>,
    notification_panel: ResMut<'w, crate::system::NotificationPanel>,
    launchpad: ResMut<'w, crate::apps::Launchpad>,
    window_list: ResMut<'w, crate::components::WindowListState>,
    edge: ResMut<'w, EdgeGestureStart>,
    system: MessageWriter<'w, SystemMsg>,
    redraw: ResMut<'w, crate::ops::RedrawRequest>,
    swipes: MessageReader<'w, 's, SwipeMsg>,
}

pub fn ingest_input(params: GestureParams) {
    let GestureParams {
        mut touches,
        mut pointers,
        mut gestures,
        config,
        devices,
        clock,
        mut ops,
        outputs,
        sizes,
        mut stages,
        windows,
        mut geometry,
        mut viewports,
        hints,
        areas,
        mut stacking,
        mut commands,
        mut panel,
        mut notification_panel,
        mut launchpad,
        mut window_list,
        mut edge,
        mut system,
        mut redraw,
        mut swipes,
    } = params;
    let output = outputs.iter().next();
    for touch in touches.read() {
        let display = sizes
            .get(touch.output)
            .map(|mode| mode.logical_size())
            .unwrap_or_else(|_| {
                output
                    .and_then(|output| sizes.get(output).ok())
                    .map(|mode| mode.logical_size())
                    .unwrap_or(crate::geometry::Size::new(800.0, 600.0))
            });
        match touch.phase {
            crate::gesture::TouchPhase::Down => {
                gestures.active.retain(|entry| entry.slot != touch.slot);
                gestures.active.push(touch.clone());
                if gestures.window_drag.is_some()
                    || gestures.divider.is_some()
                    || gestures.bottom.is_some()
                    || gestures.top.is_some()
                    || gestures.right.is_some()
                    || gestures.swipe.is_some()
                    || gestures.canvas.is_some()
                {
                    continue;
                }
                let input = crate::gesture::TouchSample {
                    slot: touch.slot,
                    phase: touch.phase,
                    pos: touch.pos,
                    time: touch.time,
                };
                let only_pointer = gestures.active.len() == 1;
                if only_pointer
                    && touch.pos.y >= display.height - config.0.gestures.bottom_edge as f64
                {
                    let mut gesture =
                        crate::gesture::BottomEdgeGesture::new(display, &config.0.gestures);
                    gesture.begin(input);
                    gestures.bottom = Some((touch.slot, gesture));
                    gestures.touchpad = None;
                } else if only_pointer
                    && touch.pos.x >= display.width - config.0.gestures.right_edge as f64
                {
                    let mut gesture = crate::gesture::RightEdgeGesture::new(360.0);
                    gesture.begin(input, notification_panel.open, notification_panel.progress);
                    gestures.right = Some((touch.slot, gesture));
                    gestures.touchpad = None;
                } else if only_pointer && touch.pos.y < config.0.gestures.top_edge as f64 {
                    let mut gesture = crate::gesture::TopEdgeGesture::new(display.height * 0.7);
                    let start = if edge.output == Some(touch.output) {
                        (edge.open, edge.progress)
                    } else {
                        (panel.open, panel.progress)
                    };
                    if !start.0 {
                        let fullscreen = windows.iter().any(|(window, _, on)| {
                            on.is_some_and(|on| on.0 == touch.output)
                                && geometry.get(window).is_ok_and(|(_, _, states)| {
                                    states.is_some_and(|states| states.fullscreen)
                                })
                        });
                        if fullscreen {
                            system.write(SystemMsg::RevealStatusBar);
                        }
                    }
                    *edge = EdgeGestureStart {
                        output: Some(touch.output),
                        open: start.0,
                        progress: start.1,
                    };
                    gesture.begin_at(input, start.0, start.1);
                    gestures.top = Some((touch.slot, gesture));
                    gestures.touchpad = None;
                    if !start.0 {
                        panel.progress = 0.0;
                    }
                } else if only_pointer && gestures.window_drag.is_none() {
                    let metrics = UiMetrics::of(Density::resolve(
                        &config.0,
                        devices
                            .touchscreens
                            .values()
                            .any(|mapped| *mapped == touch.output),
                        false,
                    ));
                    let area = areas.get(touch.output).map(|area| area.0);
                    if let Some(drag) = begin_divider_drag(
                        &gestures,
                        &stages,
                        &areas,
                        touch.output,
                        GestureSource::Touch(touch.slot),
                        touch.pos,
                    ) {
                        gestures.divider = Some(drag);
                        gestures.touchpad = None;
                        redraw.queue(touch.output);
                    } else if let Some(drag) = window_drag_at(
                        &windows,
                        &mut stages,
                        &mut geometry,
                        &mut stacking,
                        metrics,
                        touch.output,
                        GestureSource::Touch(touch.slot),
                        touch.pos,
                    ) {
                        let _ = area;
                        gestures.window_drag = Some(drag);
                        gestures.touchpad = None;
                        redraw.queue(touch.output);
                    } else if gestures.canvas.is_none() {
                        gestures.touchpad = Some(TouchpadState {
                            slot: touch.slot,
                            start: touch.pos,
                            last: touch.pos,
                            started: touch.time,
                            moved: false,
                        });
                    }
                } else if gestures.active.len() >= 4 && gestures.swipe.is_none() {
                    let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
                    let can_upgrade = gestures.canvas.as_ref().is_none_or(|canvas| {
                        let delta = centroid_now - canvas.start;
                        (delta.x * delta.x + delta.y * delta.y).sqrt() <= 10.0
                    });
                    if can_upgrade {
                        gestures.canvas = None;
                        gestures.swipe = Some(crate::gesture::FourFingerGesture::begin(
                            crate::gesture::TouchSample {
                                slot: touch.slot,
                                phase: touch.phase,
                                pos: centroid_now,
                                time: touch.time,
                            },
                            gestures.active.len() as u32,
                            display,
                            &config.0.gestures,
                        ));
                        gestures.swipe_from_touch = true;
                        gestures.touchpad = None;
                    }
                } else if gestures.active.len() >= 3 {
                    let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
                    gestures.canvas = Some(CanvasPan {
                        slots: gestures.active.iter().map(|entry| entry.slot).collect(),
                        start: centroid_now,
                        last: centroid_now,
                    });
                    gestures.touchpad = None;
                } else if gestures.canvas.is_none() {
                    gestures.touchpad = Some(TouchpadState {
                        slot: touch.slot,
                        start: touch.pos,
                        last: touch.pos,
                        started: touch.time,
                        moved: false,
                    });
                }
            }
            crate::gesture::TouchPhase::Motion => {
                if let Some(entry) = gestures
                    .active
                    .iter_mut()
                    .find(|entry| entry.slot == touch.slot)
                {
                    entry.pos = touch.pos;
                    entry.time = touch.time;
                }
                if let Some(drag) = gestures
                    .window_drag
                    .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
                {
                    update_window_drag(
                        drag,
                        touch.pos,
                        &mut geometry,
                        &viewports,
                        &stages,
                        &areas,
                        &hints,
                        &mut commands,
                        &mut redraw,
                    );
                    continue;
                }
                if let Some(mut drag) = gestures
                    .divider
                    .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
                {
                    drag.position = touch.pos;
                    gestures.divider = Some(drag);
                    continue;
                }
                if gestures.swipe_from_touch
                    && gestures.swipe.is_some()
                    && gestures.active.len() >= 3
                {
                    let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
                    let sample = crate::gesture::TouchSample {
                        slot: gestures
                            .active
                            .first()
                            .map(|entry| entry.slot)
                            .unwrap_or(touch.slot),
                        phase: touch.phase,
                        pos: centroid_now,
                        time: touch.time,
                    };
                    if let Some(gesture) = gestures.swipe.as_mut()
                        && let Some(progress) = gesture.update(sample)
                    {
                        match progress.kind {
                            crate::gesture::GestureKind::Launchpad => {
                                launchpad.set_progress(progress.progress);
                            }
                            crate::gesture::GestureKind::WindowList => {
                                window_list.progress = progress.progress;
                            }
                            _ => {}
                        }
                        ops.push(Op::GestureProgress(progress));
                    }
                } else if let Some((slot, _)) = gestures.bottom.as_ref()
                    && *slot == touch.slot
                {
                    let sample = crate::gesture::TouchSample {
                        slot: touch.slot,
                        phase: touch.phase,
                        pos: touch.pos,
                        time: touch.time,
                    };
                    if let Some((_, gesture)) = gestures.bottom.as_mut()
                        && let Some(progress) = gesture.update(sample)
                    {
                        if progress.kind == crate::gesture::GestureKind::WindowList {
                            window_list.progress = progress.progress;
                        } else {
                            launchpad.set_progress(progress.progress);
                        }
                        ops.push(Op::GestureProgress(progress));
                    }
                    if gestures
                        .bottom
                        .as_ref()
                        .is_some_and(|(_, gesture)| gesture.should_arm_pause())
                    {
                        ops.push(Op::ArmTimer(
                            TimerKey::GesturePause(touch.slot.0 as u64),
                            Duration::from_millis(config.0.gestures.pause_time_ms as u64),
                        ));
                    }
                } else if let Some((slot, _)) = gestures.top.as_ref()
                    && *slot == touch.slot
                {
                    let sample = crate::gesture::TouchSample {
                        slot: touch.slot,
                        phase: touch.phase,
                        pos: touch.pos,
                        time: touch.time,
                    };
                    if let Some((_, gesture)) = gestures.top.as_mut()
                        && let Some(progress) = gesture.update(sample)
                    {
                        ops.push(Op::GestureProgress(progress));
                    }
                } else if let Some((slot, _)) = gestures.right.as_ref()
                    && *slot == touch.slot
                {
                    let sample = crate::gesture::TouchSample {
                        slot: touch.slot,
                        phase: touch.phase,
                        pos: touch.pos,
                        time: touch.time,
                    };
                    if let Some((_, gesture)) = gestures.right.as_mut()
                        && let Some(progress) = gesture.update(sample)
                    {
                        notification_panel.progress = progress.progress;
                    }
                } else if gestures
                    .canvas
                    .as_ref()
                    .is_some_and(|canvas| canvas.slots.contains(&touch.slot))
                {
                    let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
                    let Some(canvas) = gestures.canvas.as_mut() else {
                        return;
                    };
                    let delta = centroid_now - canvas.last;
                    canvas.last = centroid_now;
                    if delta.x.abs() > 0.01 || delta.y.abs() > 0.01 {
                        if let Ok(mut viewport) = viewports.get_mut(touch.output) {
                            viewport.x -= delta.x;
                            viewport.y -= delta.y;
                        }
                        redraw.queue(touch.output);
                    }
                } else if let Some(pad) = gestures.touchpad.as_mut()
                    && pad.slot == touch.slot
                {
                    let total = ((touch.pos.x - pad.start.x).powi(2)
                        + (touch.pos.y - pad.start.y).powi(2))
                    .sqrt();
                    if total > 8.0 {
                        pad.moved = true;
                    }
                    if pad.moved {
                        ops.push(Op::PointerMotion {
                            output: touch.output,
                            dx: touch.pos.x - pad.last.x,
                            dy: touch.pos.y - pad.last.y,
                        });
                    }
                    pad.last = touch.pos;
                }
            }
            crate::gesture::TouchPhase::Up => {
                if let Some(drag) = gestures
                    .window_drag
                    .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
                {
                    gestures.window_drag = None;
                    gestures.last_title_click = finish_window_drag(
                        drag,
                        touch.pos,
                        touch.time,
                        gestures.last_title_click,
                        &mut stages,
                        &mut geometry,
                        &viewports,
                        &areas,
                        &hints,
                        &mut stacking,
                        &mut commands,
                        &mut redraw,
                    );
                    gestures.active.retain(|entry| entry.slot != touch.slot);
                    continue;
                }
                if let Some(drag) = gestures
                    .divider
                    .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
                {
                    gestures.divider = None;
                    finish_divider_drag(drag, &mut stages, &areas, &mut redraw);
                    gestures.active.retain(|entry| entry.slot != touch.slot);
                    continue;
                }
                gestures.active.retain(|entry| entry.slot != touch.slot);
                if gestures.swipe_from_touch {
                    if let Some(gesture) = gestures.swipe.take() {
                        let kind = gesture.finish(
                            &config.0.gestures,
                            launchpad.open,
                            matches!(
                                stages.get(touch.output).map(|stage| stage.0.mode.kind()),
                                Ok(crate::stage::StageKind::Overview)
                            ),
                        );
                        finish_gesture_action(
                            kind,
                            touch.output,
                            &mut stages,
                            &mut launchpad,
                            &mut window_list,
                        );
                        if matches!(
                            kind,
                            crate::gesture::GestureKind::NextApp
                                | crate::gesture::GestureKind::PreviousApp
                        ) {
                            animate_foreground(
                                &mut commands,
                                &stages,
                                &config,
                                &clock,
                                touch.output,
                            );
                        }
                    }
                    gestures.swipe_from_touch = false;
                    gestures.canvas = None;
                }
                if let Some((slot, mut gesture)) = gestures.bottom.take() {
                    if slot == touch.slot {
                        let stage = stages
                            .get(touch.output)
                            .map(|stage| stage.0.mode.kind())
                            .unwrap_or(crate::stage::StageKind::Canvas);
                        let kind = gesture.finish(&config.0.gestures, stage);
                        finish_gesture_action(
                            kind,
                            touch.output,
                            &mut stages,
                            &mut launchpad,
                            &mut window_list,
                        );
                        if matches!(
                            kind,
                            crate::gesture::GestureKind::NextApp
                                | crate::gesture::GestureKind::PreviousApp
                        ) {
                            animate_foreground(
                                &mut commands,
                                &stages,
                                &config,
                                &clock,
                                touch.output,
                            );
                        }
                    } else {
                        gestures.bottom = Some((slot, gesture));
                    }
                }
                if let Some((slot, mut gesture)) = gestures.top.take() {
                    if slot == touch.slot {
                        let open = gesture.finish(&config.0.gestures, display.height * 0.7);
                        panel.open = open;
                        panel.progress = if open { 1.0 } else { 0.0 };
                        if open {
                            panel.opened_by = InputKind::Touch;
                        }
                        redraw.queue(touch.output);
                    } else {
                        gestures.top = Some((slot, gesture));
                    }
                }
                if let Some((slot, mut gesture)) = gestures.right.take() {
                    if slot == touch.slot {
                        let open = gesture.finish(&config.0.gestures, 360.0);
                        notification_panel.open = open;
                        notification_panel.progress = if open { 1.0 } else { 0.0 };
                        if open {
                            notification_panel.opened_by = InputKind::Touch;
                            panel.open = false;
                            panel.progress = 0.0;
                        }
                        redraw.queue(touch.output);
                    } else {
                        gestures.right = Some((slot, gesture));
                    }
                }
                if let Some(pad) = gestures.touchpad.take()
                    && pad.slot == touch.slot
                    && !pad.moved
                    && clock.now.saturating_sub(pad.started) <= Duration::from_millis(450)
                {
                    ops.push(Op::PointerClick {
                        output: touch.output,
                    });
                }
                if let Some(canvas) = gestures.canvas.as_mut() {
                    canvas.slots.retain(|slot| *slot != touch.slot);
                    if canvas.slots.is_empty() {
                        gestures.canvas = None;
                    }
                }
                ops.push(Op::DisarmTimer(TimerKey::GesturePause(touch.slot.0 as u64)));
                redraw.queue(touch.output);
            }
            crate::gesture::TouchPhase::Cancel => {
                if let Some(drag) = gestures
                    .window_drag
                    .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
                {
                    gestures.window_drag = None;
                    commands.entity(drag.window).remove::<SnapPreview>();
                }
                if gestures
                    .divider
                    .is_some_and(|drag| drag.source == GestureSource::Touch(touch.slot))
                {
                    gestures.divider = None;
                }
                gestures.active.retain(|entry| entry.slot != touch.slot);
                if let Some(canvas) = gestures.canvas.as_mut() {
                    canvas.slots.retain(|slot| *slot != touch.slot);
                    if canvas.slots.is_empty() {
                        gestures.canvas = None;
                    }
                }
                if gestures
                    .touchpad
                    .as_ref()
                    .is_some_and(|pad| pad.slot == touch.slot)
                {
                    gestures.touchpad = None;
                }
                if gestures
                    .right
                    .as_ref()
                    .is_some_and(|(active, _)| *active == touch.slot)
                {
                    gestures.right = None;
                }
                if gestures.swipe_from_touch {
                    gestures.swipe = None;
                    gestures.swipe_from_touch = false;
                    let launchpad_open = launchpad.open;
                    launchpad.set_progress(if launchpad_open { 1.0 } else { 0.0 });
                    window_list.progress = if matches!(
                        stages.get(touch.output).map(|stage| stage.0.mode.kind()),
                        Ok(crate::stage::StageKind::Overview)
                    ) {
                        1.0
                    } else {
                        0.0
                    };
                }
            }
        }
    }
    for pointer in pointers.read() {
        match *pointer {
            OwnedPointer::Move { output, pos } => {
                if let Some(drag) = gestures
                    .window_drag
                    .filter(|drag| drag.source == GestureSource::Pointer)
                {
                    update_window_drag(
                        drag,
                        pos,
                        &mut geometry,
                        &viewports,
                        &stages,
                        &areas,
                        &hints,
                        &mut commands,
                        &mut redraw,
                    );
                } else if let Some(mut drag) = gestures
                    .divider
                    .filter(|drag| drag.source == GestureSource::Pointer)
                {
                    drag.position = pos;
                    gestures.divider = Some(drag);
                }
                let _ = output;
            }
            OwnedPointer::Button {
                output,
                pos,
                button,
                pressed,
            } => {
                if pressed {
                    if gestures.window_drag.is_none() && gestures.divider.is_none() {
                        let metrics = UiMetrics::of(Density::resolve(
                            &config.0,
                            devices
                                .touchscreens
                                .values()
                                .any(|mapped| *mapped == output),
                            false,
                        ));
                        if let Some(drag) = begin_divider_drag(
                            &gestures,
                            &stages,
                            &areas,
                            output,
                            GestureSource::Pointer,
                            pos,
                        ) {
                            gestures.divider = Some(drag);
                            redraw.queue(output);
                        } else if let Some(drag) = window_drag_at(
                            &windows,
                            &mut stages,
                            &mut geometry,
                            &mut stacking,
                            metrics,
                            output,
                            GestureSource::Pointer,
                            pos,
                        ) {
                            gestures.window_drag = Some(drag);
                            redraw.queue(output);
                        }
                    }
                } else {
                    if let Some(drag) = gestures
                        .window_drag
                        .filter(|drag| drag.source == GestureSource::Pointer)
                    {
                        gestures.window_drag = None;
                        gestures.last_title_click = finish_window_drag(
                            drag,
                            pos,
                            clock.now,
                            gestures.last_title_click,
                            &mut stages,
                            &mut geometry,
                            &viewports,
                            &areas,
                            &hints,
                            &mut stacking,
                            &mut commands,
                            &mut redraw,
                        );
                    }
                    if let Some(drag) = gestures
                        .divider
                        .filter(|drag| drag.source == GestureSource::Pointer)
                    {
                        gestures.divider = None;
                        finish_divider_drag(drag, &mut stages, &areas, &mut redraw);
                    }
                }
                let _ = button;
            }
            OwnedPointer::Axis { output, delta } => {
                if let Ok(mut viewport) = viewports.get_mut(output) {
                    viewport.x -= delta.x;
                    viewport.y -= delta.y;
                }
                redraw.queue(output);
            }
        }
    }
    for message in swipes.read() {
        match *message {
            SwipeMsg::Begin { output, fingers } => {
                gestures.touchpad_fingers = fingers;
                gestures.swipe_pos = ShellPoint::ZERO;
                gestures.swipe_from_touch = false;
                if fingers >= 4 {
                    let display = sizes
                        .get(output)
                        .map(|mode| mode.logical_size())
                        .unwrap_or_else(|_| crate::geometry::Size::new(800.0, 600.0));
                    gestures.swipe = Some(crate::gesture::FourFingerGesture::begin(
                        crate::gesture::TouchSample {
                            slot: TouchSlot(0),
                            phase: crate::gesture::TouchPhase::Down,
                            pos: ShellPoint::ZERO,
                            time: clock.now,
                        },
                        fingers,
                        display,
                        &config.0.gestures,
                    ));
                } else {
                    gestures.swipe = None;
                }
            }
            SwipeMsg::Update { dx, dy, time } => {
                gestures.swipe_pos.x += dx;
                gestures.swipe_pos.y += dy;
                if gestures.touchpad_fingers == 3 {
                    let output = outputs.iter().next().unwrap_or(Entity::PLACEHOLDER);
                    if let Ok(mut viewport) = viewports.get_mut(output) {
                        viewport.x -= dx;
                        viewport.y -= dy;
                    }
                    redraw.queue(output);
                } else if gestures.touchpad_fingers >= 4 {
                    let swipe_pos = gestures.swipe_pos;
                    if let Some(gesture) = gestures.swipe.as_mut() {
                        let progress = gesture.update(crate::gesture::TouchSample {
                            slot: TouchSlot(0),
                            phase: crate::gesture::TouchPhase::Motion,
                            pos: swipe_pos,
                            time,
                        });
                        if let Some(progress) = progress {
                            match progress.kind {
                                crate::gesture::GestureKind::Launchpad => {
                                    launchpad.set_progress(progress.progress);
                                }
                                crate::gesture::GestureKind::WindowList => {
                                    window_list.progress = progress.progress;
                                }
                                _ => {}
                            }
                            ops.push(Op::GestureProgress(progress));
                        }
                    }
                }
            }
            SwipeMsg::End { cancelled } => {
                let fingers = gestures.touchpad_fingers;
                gestures.touchpad_fingers = 0;
                if fingers >= 4 && !cancelled {
                    if let Some(gesture) = gestures.swipe.take() {
                        let output = outputs.iter().next().unwrap_or(Entity::PLACEHOLDER);
                        let overview = stages.get(output).map(|stage| stage.0.mode.kind())
                            == Ok(crate::stage::StageKind::Overview);
                        let kind = gesture.finish(&config.0.gestures, launchpad.open, overview);
                        finish_gesture_action(
                            kind,
                            output,
                            &mut stages,
                            &mut launchpad,
                            &mut window_list,
                        );
                        if matches!(
                            kind,
                            crate::gesture::GestureKind::NextApp
                                | crate::gesture::GestureKind::PreviousApp
                        ) {
                            animate_foreground(&mut commands, &stages, &config, &clock, output);
                        }
                    }
                } else if cancelled {
                    gestures.swipe = None;
                }
                if gestures.swipe.is_none() {
                    let launchpad_open = launchpad.open;
                    launchpad.set_progress(if launchpad_open { 1.0 } else { 0.0 });
                    if stages
                        .get(outputs.iter().next().unwrap_or(Entity::PLACEHOLDER))
                        .is_ok_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview)
                    {
                        window_list.progress = 1.0;
                    } else {
                        window_list.progress = 0.0;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod gesture_tests {
    use super::*;
    use crate::{
        geometry::Point,
        gesture::{TouchPhase, TouchSlot},
        shell::TouchOwner,
    };
    use bevy_app::App;
    use std::time::Duration;

    fn touch(slot: u32, phase: TouchPhase, x: f64, y: f64, ms: u64) -> OwnedTouch {
        OwnedTouch {
            slot: TouchSlot(slot),
            phase,
            pos: Point::new(x, y),
            output: Entity::PLACEHOLDER,
            time: Duration::from_millis(ms),
            owner: TouchOwner::Compositor,
        }
    }

    fn gesture_app() -> (App, Entity) {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let output = app
            .world_mut()
            .spawn((
                crate::components::OutputStage(crate::stage::Stage::new()),
                CanvasViewport::default(),
                WorkArea(crate::geometry::Rect::new(0.0, 0.0, 800.0, 600.0)),
            ))
            .id();
        (app, output)
    }

    fn spawn_window(app: &mut App, output: Entity, rect: crate::geometry::Rect) -> Entity {
        app.world_mut()
            .spawn((
                crate::components::Window,
                OnOutput(output),
                LayoutRect(rect),
                CanvasRect(rect),
                TargetRect(rect),
                TargetStates::default(),
                Stacking(1),
            ))
            .id()
    }

    #[test]
    fn three_finger_pan_uses_centroid_delta() {
        let (mut app, output) = gesture_app();
        for slot in 0..3 {
            let mut down = touch(slot, TouchPhase::Down, 100.0 + slot as f64 * 40.0, 400.0, 0);
            down.output = output;
            app.world_mut().write_message(down);
        }
        app.update();
        let mut motion = touch(0, TouchPhase::Motion, 110.0, 410.0, 16);
        motion.output = output;
        app.world_mut().write_message(motion);
        app.update();
        let viewport = app.world().get::<CanvasViewport>(output).unwrap();
        assert!(viewport.x != 0.0 || viewport.y != 0.0);
    }

    #[test]
    fn title_drag_moves_the_window_and_shows_a_snap_preview() {
        let (mut app, output) = gesture_app();
        let rect = crate::geometry::Rect::new(100.0, 100.0, 400.0, 300.0);
        let window = spawn_window(&mut app, output, rect);
        let other = spawn_window(
            &mut app,
            output,
            crate::geometry::Rect::new(540.0, 100.0, 240.0, 300.0),
        );
        let stage = &mut app
            .world_mut()
            .get_mut::<crate::components::OutputStage>(output)
            .unwrap()
            .0;
        stage.recents = vec![
            crate::stage::RecentItem::Single(window),
            crate::stage::RecentItem::Single(other),
        ];

        let mut down = touch(0, TouchPhase::Down, 120.0, 110.0, 0);
        down.output = output;
        app.world_mut().write_message(down);
        app.update();
        assert!(
            app.world()
                .resource::<Gestures>()
                .window_drag
                .is_some_and(|drag| drag.window == window)
        );

        let mut motion = touch(0, TouchPhase::Motion, 6.0, 110.0, 16);
        motion.output = output;
        app.world_mut().write_message(motion);
        app.update();
        assert!(app.world().get::<SnapPreview>(window).is_some());

        let mut up = touch(0, TouchPhase::Up, 6.0, 110.0, 32);
        up.output = output;
        app.world_mut().write_message(up);
        app.update();
        assert!(app.world().get::<SnapPreview>(window).is_none());
    }

    #[test]
    fn divider_drag_snaps_the_split_ratio() {
        let (mut app, output) = gesture_app();
        let first = spawn_window(
            &mut app,
            output,
            crate::geometry::Rect::new(0.0, 0.0, 400.0, 600.0),
        );
        let second = spawn_window(
            &mut app,
            output,
            crate::geometry::Rect::new(400.0, 0.0, 400.0, 600.0),
        );
        app.world_mut()
            .get_mut::<crate::components::OutputStage>(output)
            .unwrap()
            .0
            .mode = StageMode::Split {
            first,
            second,
            ratio: crate::stage::Ratio::ONE_HALF,
            focused: Side::First,
        };

        let mut down = touch(0, TouchPhase::Down, 400.0, 300.0, 0);
        down.output = output;
        app.world_mut().write_message(down);
        app.update();
        assert!(app.world().resource::<Gestures>().divider.is_some());

        let mut motion = touch(0, TouchPhase::Motion, 520.0, 300.0, 16);
        motion.output = output;
        app.world_mut().write_message(motion);
        app.update();
        let mut up = touch(0, TouchPhase::Up, 520.0, 300.0, 32);
        up.output = output;
        app.world_mut().write_message(up);
        app.update();
        let stage = app
            .world()
            .get::<crate::components::OutputStage>(output)
            .unwrap();
        assert!(matches!(
            stage.0.mode,
            StageMode::Split {
                ratio: crate::stage::Ratio::TWO_THIRDS,
                ..
            }
        ));
    }

    #[test]
    fn background_tap_emits_pointer_click() {
        let (mut app, _) = gesture_app();
        app.world_mut()
            .write_message(touch(0, TouchPhase::Down, 320.0, 240.0, 0));
        app.update();
        app.world_mut()
            .write_message(touch(0, TouchPhase::Up, 320.0, 240.0, 100));
        app.update();
        let ops = app.world().resource::<PendingOps>();
        assert!(ops.0.iter().any(|op| matches!(op, Op::PointerClick { .. })));
    }
}

fn centroid(touches: &[OwnedTouch]) -> Option<ShellPoint> {
    if touches.is_empty() {
        return None;
    }
    let mut sum = ShellPoint::ZERO;
    for touch in touches {
        sum.x += touch.pos.x;
        sum.y += touch.pos.y;
    }
    Some(ShellPoint::new(
        sum.x / touches.len() as f64,
        sum.y / touches.len() as f64,
    ))
}

fn begin_divider_drag(
    _gestures: &Gestures,
    stages: &Query<&mut OutputStage>,
    areas: &Query<&WorkArea>,
    output: Entity,
    source: GestureSource,
    point: ShellPoint,
) -> Option<DividerDrag> {
    let area = areas.get(output).ok()?.0;
    let mode = stages.get(output).ok()?.0.mode.clone();
    let StageMode::Split { ratio, .. } = mode else {
        return None;
    };
    let vertical = area.height > area.width;
    divider_hit(area, ratio, vertical, point).then_some(DividerDrag {
        source,
        output,
        vertical,
        position: point,
    })
}

#[allow(clippy::too_many_arguments)]
fn window_drag_at(
    windows: &Query<(Entity, &LayoutRect, Option<&OnOutput>)>,
    stages: &mut Query<&mut OutputStage>,
    geometry: &mut Query<(&mut CanvasRect, &mut TargetRect, Option<&mut TargetStates>)>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    metrics: UiMetrics,
    output: Entity,
    source: GestureSource,
    point: ShellPoint,
) -> Option<WindowDrag> {
    let stacks: Vec<(Entity, u32)> = stacking
        .iter()
        .map(|(entity, stack)| (entity, stack.0))
        .collect();
    let mut candidates: Vec<(Entity, crate::geometry::Rect, u32, bool)> = windows
        .iter()
        .filter_map(|(entity, rect, on)| {
            if on.is_none_or(|on| on.0 != output) {
                return None;
            }
            let stack = stacks
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map_or(0, |(_, stack)| *stack);
            let fullscreen = geometry
                .get(entity)
                .ok()
                .and_then(|(_, _, states)| states.map(|states| states.fullscreen))
                .unwrap_or(false);
            Some((entity, rect.0, stack, fullscreen))
        })
        .collect();
    candidates.sort_by_key(|(entity, _, stack, _)| (*stack, *entity));
    for (window, rect, _, fullscreen) in candidates.into_iter().rev() {
        let local = ShellPoint::new(point.x - rect.x, point.y - rect.y);
        let title_height = metrics.title_bar_height as f64;
        let resize_edge = metrics.resize_edge as f64;
        let in_title = local.x >= 0.0
            && local.x < rect.width - 48.0
            && local.y >= -title_height
            && local.y <= title_height;
        let in_resize_band = local.x >= -resize_edge
            && local.x <= rect.width + resize_edge
            && local.y >= -resize_edge
            && local.y <= rect.height + resize_edge;
        let kind = if !fullscreen && in_title {
            WindowDragKind::Move
        } else if !fullscreen && in_resize_band {
            let left = local.x <= resize_edge;
            let right = local.x >= rect.width - resize_edge;
            let top = local.y <= resize_edge;
            let bottom = local.y >= rect.height - resize_edge;
            if top && left {
                WindowDragKind::ResizeTopLeft
            } else if top && right {
                WindowDragKind::ResizeTopRight
            } else if bottom && left {
                WindowDragKind::ResizeBottomLeft
            } else if bottom && right {
                WindowDragKind::ResizeBottomRight
            } else if left {
                WindowDragKind::ResizeLeft
            } else if right {
                WindowDragKind::ResizeRight
            } else if top {
                WindowDragKind::ResizeTop
            } else if bottom {
                WindowDragKind::ResizeBottom
            } else {
                continue;
            }
        } else {
            continue;
        };
        if kind == WindowDragKind::Move
            && let Ok(mut stage) = stages.get_mut(output)
        {
            stage.0.focus_floating(window);
        }
        if let Ok((_, _, states)) = geometry.get_mut(window)
            && let Some(mut states) = states
        {
            states.activated = true;
        }
        let max = stacking.iter().map(|(_, stack)| stack.0).max().unwrap_or(0);
        if let Ok((_, mut stack)) = stacking.get_mut(window) {
            stack.0 = max.saturating_add(1);
        }
        return Some(WindowDrag {
            source,
            output,
            window,
            start: point,
            origin: rect,
            kind,
        });
    }
    None
}

fn snap_preview_for(
    stages: &Query<&mut OutputStage>,
    hints: &Query<&SizeHints>,
    output: Entity,
    window: Entity,
    point: ShellPoint,
    area: crate::geometry::Rect,
) -> Option<SnapPreview> {
    let stage = stages.get(output).ok()?;
    let minimum = |candidate| {
        hints
            .get(candidate)
            .map(|hints| {
                if area.height > area.width {
                    hints.min.height
                } else {
                    hints.min.width
                }
            })
            .unwrap_or(0.0)
    };
    const EDGE: f64 = 24.0;
    if point.x <= area.x + EDGE && stage.0.snap_fits(window, true, area, minimum) {
        Some(SnapPreview {
            window,
            left: true,
            maximized: false,
        })
    } else if point.x >= area.x + area.width - EDGE
        && stage.0.snap_fits(window, false, area, minimum)
    {
        Some(SnapPreview {
            window,
            left: false,
            maximized: false,
        })
    } else if point.y <= area.y + EDGE {
        Some(SnapPreview {
            window,
            left: false,
            maximized: true,
        })
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn update_window_drag(
    drag: WindowDrag,
    point: ShellPoint,
    geometry: &mut Query<(&mut CanvasRect, &mut TargetRect, Option<&mut TargetStates>)>,
    viewports: &Query<&mut CanvasViewport>,
    stages: &Query<&mut OutputStage>,
    areas: &Query<&WorkArea>,
    hints: &Query<&SizeHints>,
    commands: &mut Commands,
    redraw: &mut crate::ops::RedrawRequest,
) {
    if drag.kind == WindowDragKind::Move
        && stages.get(drag.output).is_ok_and(|stage| {
            matches!(
                stage.0.mode,
                StageMode::Single(window) if window == drag.window
            )
        })
    {
        return;
    }
    let viewport = viewports.get(drag.output).copied().unwrap_or_default();
    let delta = ShellPoint::new(point.x - drag.start.x, point.y - drag.start.y);
    if drag.kind == WindowDragKind::Move
        && let Ok(area) = areas.get(drag.output).map(|area| area.0)
    {
        match snap_preview_for(stages, hints, drag.output, drag.window, point, area) {
            Some(preview) => {
                commands.entity(drag.window).insert(preview);
            }
            None => {
                commands.entity(drag.window).remove::<SnapPreview>();
            }
        }
    }
    let (mut x, mut y, mut width, mut height) = (
        drag.origin.x,
        drag.origin.y,
        drag.origin.width,
        drag.origin.height,
    );
    use WindowDragKind::*;
    if matches!(
        drag.kind,
        Move | ResizeLeft | ResizeTopLeft | ResizeBottomLeft
    ) {
        x += delta.x;
    }
    if matches!(drag.kind, Move | ResizeTop | ResizeTopLeft | ResizeTopRight) {
        y += delta.y;
    }
    if matches!(drag.kind, ResizeLeft | ResizeTopLeft | ResizeBottomLeft) {
        width -= delta.x;
    }
    if matches!(drag.kind, ResizeRight | ResizeTopRight | ResizeBottomRight) {
        width += delta.x;
    }
    if matches!(drag.kind, ResizeTop | ResizeTopLeft | ResizeTopRight) {
        height -= delta.y;
    }
    if matches!(
        drag.kind,
        ResizeBottom | ResizeBottomLeft | ResizeBottomRight
    ) {
        height += delta.y;
    }
    const MIN_WIDTH: f64 = 240.0;
    const MIN_HEIGHT: f64 = 160.0;
    if width < MIN_WIDTH {
        if matches!(drag.kind, ResizeLeft | ResizeTopLeft | ResizeBottomLeft) {
            x -= MIN_WIDTH - width;
        }
        width = MIN_WIDTH;
    }
    if height < MIN_HEIGHT {
        if matches!(drag.kind, ResizeTop | ResizeTopLeft | ResizeTopRight) {
            y -= MIN_HEIGHT - height;
        }
        height = MIN_HEIGHT;
    }
    if let Ok((mut canvas, mut target, _)) = geometry.get_mut(drag.window) {
        canvas.0 = crate::geometry::Rect::new(viewport.x + x, viewport.y + y, width, height);
        target.0 = crate::geometry::Rect::new(x, y, width, height);
    }
    redraw.queue(drag.output);
}

#[allow(clippy::too_many_arguments)]
fn finish_window_drag(
    drag: WindowDrag,
    end: ShellPoint,
    now: Duration,
    last_title_click: Option<(Entity, ShellPoint, Duration)>,
    stages: &mut Query<&mut OutputStage>,
    geometry: &mut Query<(&mut CanvasRect, &mut TargetRect, Option<&mut TargetStates>)>,
    viewports: &Query<&mut CanvasViewport>,
    areas: &Query<&WorkArea>,
    hints: &Query<&SizeHints>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    commands: &mut Commands,
    redraw: &mut crate::ops::RedrawRequest,
) -> Option<(Entity, ShellPoint, Duration)> {
    let _ = stacking;
    commands.entity(drag.window).remove::<SnapPreview>();
    let dx = end.x - drag.start.x;
    let dy = end.y - drag.start.y;
    let distance = (dx * dx + dy * dy).sqrt();
    if drag.kind == WindowDragKind::Move && distance <= 10.0 {
        let double = last_title_click.is_some_and(|(window, pos, at)| {
            window == drag.window
                && now.saturating_sub(at) <= Duration::from_millis(300)
                && (pos.x - drag.start.x).abs() < 16.0
                && (pos.y - drag.start.y).abs() < 16.0
        });
        if let Ok(mut stage) = stages.get_mut(drag.output) {
            if double {
                let maximized = matches!(
                    stage.0.mode,
                    StageMode::Single(window) if window == drag.window
                );
                if maximized {
                    stage.0.restore_floating(drag.window);
                } else {
                    stage.0.maximize(drag.window);
                }
                if let Ok((_, _, states)) = geometry.get_mut(drag.window)
                    && let Some(mut states) = states
                {
                    states.activated = true;
                    states.maximized = !maximized;
                    states.tiled = false;
                }
                redraw.queue(drag.output);
                return None;
            }
            stage.0.focus_floating(drag.window);
        }
        redraw.queue(drag.output);
        return Some((drag.window, drag.start, now));
    }
    if drag.kind == WindowDragKind::Move && dy > 24.0 {
        if let Ok(mut stage) = stages.get_mut(drag.output)
            && stage.0.mode.contains(drag.window)
        {
            stage.0.restore_floating(drag.window);
        }
        if let Ok((_, _, states)) = geometry.get_mut(drag.window)
            && let Some(mut states) = states
        {
            states.activated = true;
            states.maximized = false;
            states.tiled = false;
        }
        let viewport = viewports.get(drag.output).copied().unwrap_or_default();
        let canvas = geometry
            .get(drag.window)
            .map(|(canvas, _, _)| canvas.0)
            .unwrap_or(drag.origin);
        let x = end.x - viewport.x - canvas.width * 0.5;
        let y = end.y - viewport.y - 20.0;
        if let Ok((mut canvas_rect, mut target, _)) = geometry.get_mut(drag.window) {
            canvas_rect.0 = crate::geometry::Rect::new(
                viewport.x + x,
                viewport.y + y,
                canvas.width,
                canvas.height,
            );
            target.0 = crate::geometry::Rect::new(x, y, canvas.width, canvas.height);
        }
        redraw.queue(drag.output);
        return None;
    }
    if drag.kind != WindowDragKind::Move {
        redraw.queue(drag.output);
        return None;
    }
    let Ok(area) = areas.get(drag.output).map(|area| area.0) else {
        return None;
    };
    const EDGE: f64 = 24.0;
    let left = end.x <= area.x + EDGE;
    let right = end.x >= area.x + area.width - EDGE;
    let top = end.y <= area.y + EDGE;
    let maximized = stages.get(drag.output).is_ok_and(|stage| {
        matches!(
            stage.0.mode,
            StageMode::Single(window) if window == drag.window
        )
    });
    if !left && !right {
        redraw.queue(drag.output);
        return None;
    }
    if top && !maximized {
        if let Ok(mut stage) = stages.get_mut(drag.output) {
            stage.0.maximize(drag.window);
        }
        if let Ok((_, _, states)) = geometry.get_mut(drag.window)
            && let Some(mut states) = states
        {
            states.activated = true;
            states.maximized = true;
            states.tiled = false;
        }
        redraw.queue(drag.output);
        return None;
    }
    if maximized
        && (left || right)
        && let Ok(mut stage) = stages.get_mut(drag.output)
    {
        stage.0.restore_floating(drag.window);
    }
    if left || right {
        let other = stages
            .get(drag.output)
            .ok()
            .and_then(|stage| stage.0.next_mru_window(drag.window));
        if let Some(other) = other {
            let (first, second) = if left {
                (drag.window, other)
            } else {
                (other, drag.window)
            };
            let minimum = |candidate| {
                hints
                    .get(candidate)
                    .map(|hints| {
                        if area.height > area.width {
                            hints.min.height
                        } else {
                            hints.min.width
                        }
                    })
                    .unwrap_or(0.0)
            };
            let split = stages.get_mut(drag.output).ok().is_some_and(|mut stage| {
                stage
                    .0
                    .enter_split(
                        first,
                        second,
                        crate::stage::Ratio::ONE_HALF,
                        true,
                        area,
                        minimum,
                    )
                    .is_ok()
            });
            if split {
                for window in [first, second] {
                    if let Ok((_, _, states)) = geometry.get_mut(window)
                        && let Some(mut states) = states
                    {
                        states.tiled = true;
                        states.maximized = false;
                        states.activated = window == drag.window;
                    }
                }
                redraw.queue(drag.output);
                return None;
            }
        }
    }
    let viewport = viewports.get(drag.output).copied().unwrap_or_default();
    if let Ok((mut canvas, mut target, _)) = geometry.get_mut(drag.window) {
        canvas.0 = crate::geometry::Rect::new(
            viewport.x + drag.origin.x,
            viewport.y + drag.origin.y,
            drag.origin.width,
            drag.origin.height,
        );
        target.0 = drag.origin;
    }
    redraw.queue(drag.output);
    None
}

fn finish_divider_drag(
    drag: DividerDrag,
    stages: &mut Query<&mut OutputStage>,
    areas: &Query<&WorkArea>,
    redraw: &mut crate::ops::RedrawRequest,
) {
    let Ok(area) = areas.get(drag.output).map(|area| area.0) else {
        return;
    };
    let Ok(mut stage) = stages.get_mut(drag.output) else {
        return;
    };
    let StageMode::Split { first, second, .. } = stage.0.mode.clone() else {
        return;
    };
    let position = if drag.vertical {
        drag.position.y
    } else {
        drag.position.x
    };
    if let Some(keep) = leaves_split(area, position, drag.vertical) {
        let keep = match keep {
            Side::First => first,
            Side::Second => second,
        };
        stage.0.leave_split(keep);
    } else {
        stage
            .0
            .set_split_ratio(nearest_ratio(area, position, drag.vertical));
    }
    redraw.queue(drag.output);
}

fn animate_foreground(
    commands: &mut Commands,
    stages: &Query<&mut OutputStage>,
    config: &ShellConfig,
    clock: &FrameClock,
    output: Entity,
) {
    let Some(window) = stages
        .get(output)
        .ok()
        .and_then(|stage| stage.0.mode.focused())
    else {
        return;
    };
    let start = Visual {
        offset: ShellPoint::new(0.0, 24.0),
        scale: 1.0,
        alpha: 0.55,
        corner_radius: 0.0,
    };
    let spring = SpringConfig {
        stiffness: config.0.animation.stiffness,
        damping_ratio: config.0.animation.damping_ratio,
        slowdown: config.0.animation.slowdown,
    };
    commands.entity(window).insert((
        start,
        VisualAnimation {
            spring: VisualSpring::from_visual(start, Visual::default(), spring),
            last: clock.now,
        },
    ));
}

fn finish_gesture_action(
    kind: crate::gesture::GestureKind,
    output: Entity,
    stages: &mut Query<&mut crate::components::OutputStage>,
    launchpad: &mut crate::apps::Launchpad,
    window_list: &mut crate::components::WindowListState,
) {
    let Ok(mut stage) = stages.get_mut(output) else {
        return;
    };
    let overview = stage.0.mode.kind() == crate::stage::StageKind::Overview;
    match kind {
        crate::gesture::GestureKind::Launchpad => {
            if launchpad.open {
                launchpad.open = false;
                launchpad.set_progress(0.0);
                launchpad.search_focus = false;
            } else {
                launchpad.open = true;
                launchpad.set_progress(1.0);
                launchpad.page = 0;
                launchpad.search_focus = true;
                launchpad.opened_by = InputKind::Touch;
                window_list.progress = 0.0;
                if overview {
                    stage.0.return_from_overview();
                }
            }
        }
        crate::gesture::GestureKind::WindowList => {
            if overview {
                stage.0.return_from_overview();
                window_list.progress = 0.0;
            } else {
                stage.0.show_overview();
                window_list.progress = 1.0;
                window_list.opened_by = InputKind::Touch;
                launchpad.open = false;
                launchpad.set_progress(0.0);
            }
        }
        crate::gesture::GestureKind::NextApp => stage.0.switch_relative(true),
        crate::gesture::GestureKind::PreviousApp => stage.0.switch_relative(false),
        _ => {}
    }
}

fn apply_switcher_selection(
    outputs: &mut Query<&mut crate::components::OutputStage>,
    index: usize,
    ops: &mut PendingOps,
) {
    if let Some(mut stage) = outputs.iter_mut().next()
        && let Some(window) = stage.0.select_recent(index)
    {
        ops.push(Op::FocusWindow(window));
    }
}

fn push_launchpad_state(list: &crate::apps::AppList, ops: &mut PendingOps) {
    ops.push(Op::SaveLaunchpadState {
        order: list.entries.iter().map(|entry| entry.id.clone()).collect(),
        hidden: list
            .entries
            .iter()
            .filter(|entry| entry.hidden)
            .map(|entry| entry.id.clone())
            .collect(),
    });
}

#[derive(SystemParam)]
pub struct TimerParams<'w, 's> {
    timers: MessageReader<'w, 's, TimerFired>,
    config: Res<'w, ShellConfig>,
    clock: Res<'w, FrameClock>,
    input: ResMut<'w, SystemInput>,
    power: ResMut<'w, Power>,
    menu: ResMut<'w, PowerMenu>,
    osd: ResMut<'w, crate::ui::Osd>,
    banner: ResMut<'w, crate::system::NotificationBanner>,
    reveal: ResMut<'w, crate::system::StatusBarReveal>,
    ops: ResMut<'w, PendingOps>,
    redraw: ResMut<'w, crate::ops::RedrawRequest>,
    outputs: Query<'w, 's, Entity, With<OutputStage>>,
    gestures: ResMut<'w, Gestures>,
    switcher: ResMut<'w, Switcher>,
}

pub fn handle_timers(params: TimerParams) {
    let TimerParams {
        mut timers,
        config,
        clock,
        mut input,
        mut power,
        mut menu,
        mut osd,
        mut banner,
        mut reveal,
        mut ops,
        mut redraw,
        outputs,
        mut gestures,
        mut switcher,
    } = params;
    for TimerFired(key) in timers.read() {
        match key {
            TimerKey::PowerButtonHold if input.power_button_down => {
                input.power_hold_fired = true;
                menu.open = true;
                for output in &outputs {
                    redraw.queue(output);
                }
            }
            TimerKey::GesturePause(slot) => {
                if let Some((active, gesture)) = gestures.bottom.as_mut()
                    && active.0 as u64 == *slot
                {
                    gesture.mark_paused();
                }
                continue;
            }
            TimerKey::LongPress(slot) => {
                ops.push(Op::LongPress(*slot));
                continue;
            }
            TimerKey::KeyRepeat => {
                ops.push(Op::KeyRepeat);
                continue;
            }
            TimerKey::VolumeRepeat => {
                ops.push(Op::VolumeRepeat);
                continue;
            }
            TimerKey::UiRepaint(entity) => {
                ops.push(Op::UiRepaint(*entity));
                continue;
            }
            TimerKey::OsdHide => osd.visible = false,
            TimerKey::NotificationHide => {
                banner.visible = false;
                banner.notification = None;
            }
            TimerKey::StatusBarReveal => reveal.visible = false,
            TimerKey::SwitcherShow => {
                if switcher.show() {
                    for output in &outputs {
                        redraw.queue(output);
                    }
                }
                continue;
            }
            TimerKey::Clock => {}
            TimerKey::Idle => handle_idle(&config, &clock, &mut power, &mut ops),
            TimerKey::TopEdgeDwell => {
                reveal.visible = true;
                ops.push(Op::ArmTimer(
                    TimerKey::StatusBarReveal,
                    Duration::from_secs(3),
                ));
            }
            _ => continue,
        }
        queue_all_redraws(&outputs, &mut redraw);
    }
}

fn queue_all_redraws(
    outputs: &Query<Entity, With<OutputStage>>,
    redraw: &mut crate::ops::RedrawRequest,
) {
    for output in outputs.iter() {
        redraw.queue(output);
    }
}

fn handle_idle(config: &ShellConfig, clock: &FrameClock, power: &mut Power, ops: &mut PendingOps) {
    let idle_for = clock.now.saturating_sub(power.last_activity);
    let next = match power.state {
        PowerState::Active
            if config.0.power.dim_after > 0
                && idle_for >= Duration::from_secs(config.0.power.dim_after as u64) =>
        {
            Some(PowerState::Dimmed)
        }
        PowerState::Dimmed
            if config.0.power.off_after > 0
                && idle_for >= Duration::from_secs(config.0.power.off_after as u64) =>
        {
            Some(PowerState::Off)
        }
        PowerState::Off
            if config.0.power.suspend_after > 0
                && idle_for >= Duration::from_secs(config.0.power.suspend_after as u64) =>
        {
            Some(PowerState::Suspending)
        }
        _ => None,
    };
    let next = next.unwrap_or(power.state);
    if next == PowerState::Off && power.state != PowerState::Off {
        power.last_activity = clock.now;
    }
    ops.push(Op::SetPower(next));
    if next == PowerState::Off && config.0.power.lock_on_off && !config.0.lock.command.is_empty() {
        ops.push(Op::StartLocker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_app;

    #[test]
    fn super_tap_is_distinguished_from_super_plus_key() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        app.world_mut().write_message(SystemMsg::SuperPressed);
        app.world_mut().write_message(SystemMsg::KeyPressed);
        app.world_mut().write_message(SystemMsg::SuperReleased);
        app.update();
        assert_eq!(app.world().resource::<SystemInput>().super_taps, 0);

        app.world_mut().write_message(SystemMsg::SuperPressed);
        app.world_mut().write_message(SystemMsg::SuperReleased);
        app.update();
        assert_eq!(app.world().resource::<SystemInput>().super_taps, 1);
    }

    #[test]
    fn quick_switcher_step_release_selects_previous_window() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        let output = app
            .world_mut()
            .spawn(crate::components::OutputStage(crate::stage::Stage::new()))
            .id();
        let first = app.world_mut().spawn_empty().id();
        let second = app.world_mut().spawn_empty().id();
        app.world_mut()
            .get_mut::<crate::components::OutputStage>(output)
            .unwrap()
            .0
            .activate_single(first);
        app.world_mut()
            .get_mut::<crate::components::OutputStage>(output)
            .unwrap()
            .0
            .activate_single(second);
        app.world_mut().write_message(SwitcherMsg::Step {
            modifier: SwitcherModifier::Alt,
            backwards: false,
        });
        app.update();
        let switcher = *app.world().resource::<Switcher>();
        assert!(switcher.active);
        assert!(!switcher.visible);
        app.world_mut().write_message(SwitcherMsg::Release {
            modifier: SwitcherModifier::Alt,
        });
        app.update();
        let stage = app
            .world()
            .get::<crate::components::OutputStage>(output)
            .unwrap();
        assert_eq!(stage.0.mode.focused(), Some(first));
        assert!(!app.world().resource::<Switcher>().active);
    }

    #[test]
    fn power_hold_opens_menu_and_release_does_not_toggle() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        app.world_mut()
            .write_message(SystemMsg::PowerButton { pressed: true });
        app.update();
        assert!(
            app.world()
                .resource::<PendingOps>()
                .0
                .iter()
                .any(|op| matches!(op, Op::ArmTimer(TimerKey::PowerButtonHold, _)))
        );
        app.world_mut()
            .write_message(TimerFired(TimerKey::PowerButtonHold));
        app.update();
        assert!(app.world().resource::<PowerMenu>().open);
        assert!(
            !app.world()
                .resource::<PendingOps>()
                .0
                .iter()
                .any(|op| matches!(op, Op::PowerTap))
        );
    }

    #[test]
    fn gesture_timers_raise_backend_ops() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        for key in [
            TimerFired(TimerKey::LongPress(9)),
            TimerFired(TimerKey::KeyRepeat),
            TimerFired(TimerKey::VolumeRepeat),
        ] {
            app.world_mut().write_message(key);
        }
        app.update();
        let ops = app.world().resource::<PendingOps>();
        assert!(ops.0.contains(&Op::LongPress(9)));
        assert!(ops.0.contains(&Op::KeyRepeat));
        assert!(ops.0.contains(&Op::VolumeRepeat));
    }

    #[test]
    fn gesture_pause_timer_marks_shell_gesture() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        let mut gesture = crate::gesture::BottomEdgeGesture::new(
            crate::geometry::Size::new(400.0, 800.0),
            &Default::default(),
        );
        gesture.begin(crate::gesture::TouchSample {
            slot: TouchSlot(7),
            phase: TouchPhase::Down,
            pos: crate::geometry::Point::new(200.0, 790.0),
            time: Duration::from_millis(0),
        });
        app.world_mut().resource_mut::<Gestures>().bottom = Some((TouchSlot(7), gesture));
        app.world_mut()
            .write_message(TimerFired(TimerKey::GesturePause(7)));
        app.update();
        assert!(
            app.world()
                .resource::<Gestures>()
                .bottom
                .as_ref()
                .is_some_and(|(_, gesture)| gesture.paused())
        );
    }

    #[test]
    fn lid_and_tablet_mode_are_shell_state() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        app.world_mut().write_message(SystemMsg::Lid(true));
        app.world_mut().write_message(SystemMsg::TabletMode(true));
        app.update();
        assert!(app.world().resource::<InputDevices>().lid_closed);
        assert!(app.world().resource::<InputDevices>().tablet_mode);
        assert!(
            app.world()
                .resource::<PendingOps>()
                .0
                .contains(&Op::SetPower(PowerState::Off))
        );
    }

    #[test]
    fn osd_banner_and_reveal_expire_in_shell() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        app.world_mut().write_message(SystemMsg::ShowOsd {
            text: "test".to_owned(),
            value: None,
            kind: crate::ui::OsdKind::Info,
        });
        app.world_mut().write_message(SystemMsg::RevealStatusBar);
        app.update();
        assert!(app.world().resource::<crate::ui::Osd>().visible);
        assert!(
            app.world()
                .resource::<crate::system::StatusBarReveal>()
                .visible
        );
        app.world_mut().write_message(TimerFired(TimerKey::OsdHide));
        app.world_mut()
            .write_message(TimerFired(TimerKey::StatusBarReveal));
        app.update();
        assert!(!app.world().resource::<crate::ui::Osd>().visible);
        assert!(
            !app.world()
                .resource::<crate::system::StatusBarReveal>()
                .visible
        );
    }

    #[test]
    fn input_device_messages_update_capabilities() {
        let mut shell = crate::Shell::new(
            crate::config::Config::default(),
            crate::time::ClockMode::Manual,
        );
        let output = shell.spawn_output(
            crate::components::OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
            },
            crate::components::OutputMode {
                size_px: crate::geometry::Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: crate::config::Transform::Normal,
            },
            crate::geometry::Point::ZERO,
        );
        shell.send(SystemMsg::InputDevice(InputDeviceMsg::KeyboardAdded(
            "keyboard".to_owned(),
        )));
        shell.send(SystemMsg::InputDevice(InputDeviceMsg::PointerAdded));
        shell.send(SystemMsg::InputDevice(InputDeviceMsg::TouchscreenAdded {
            device: "touch".to_owned(),
            output,
        }));
        let mut out = crate::UpdateOutput::default();
        shell.update(&crate::FrameInput::default(), &mut out);
        let devices = shell.world().resource::<InputDevices>();
        assert!(devices.keyboards.contains("keyboard"));
        assert!(devices.pointer);
        assert_eq!(devices.touchscreens.get("touch"), Some(&output));
        shell.send(SystemMsg::InputDevice(InputDeviceMsg::Removed {
            device: "keyboard".to_owned(),
            was_touchscreen: None,
        }));
        shell.update(&crate::FrameInput::default(), &mut out);
        assert!(
            !shell
                .world()
                .resource::<InputDevices>()
                .keyboards
                .contains("keyboard")
        );
    }
}
