//! Input-driven shell policy that does not depend on smithay (R-CRATE-1).

mod active_output;
mod decorations;
mod ingest;
mod input;
mod key;
mod layout;
mod osk_touch;
mod recognizer;
mod screen_touchpad;
mod stage;
mod system;
mod top_edge;
mod ui_input;
mod virtual_pad;
mod window_rule;

pub use active_output::*;
pub use decorations::*;
pub use ingest::*;
pub use input::*;
pub use key::*;
pub use layout::*;
pub use osk_touch::*;
pub use recognizer::*;
pub use screen_touchpad::update_screen_touchpad;
pub use stage::*;
pub use system::*;
pub use top_edge::*;
pub use ui_input::*;
pub use virtual_pad::*;
pub use window_rule::*;

use std::time::Duration;

use bevy_ecs::prelude::*;

use crate::{
    geometry::Point as ShellPoint,
    gesture::{TouchPhase, TouchSlot},
    shell::TouchOwner,
    stage::Side,
    ui::{InputKind, UiAction},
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
        side: Side,
    },
    Split {
        output: Entity,
        first: Entity,
        second: Entity,
        ratio: crate::stage::Ratio,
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
    /// Toggle fullscreen on the focused root window (05 §5).
    ToggleFullscreen {
        output: Entity,
        window: Entity,
    },
    /// Applies the `[window]`/`[[window_rule]]` mode when a window is first
    /// mapped, including windows that only learn their app_id or title after
    /// the initial configure (06 §2). Consumes `WindowModePending`.
    AdoptWindowMode {
        window: Entity,
        mode: nekoland_config::WindowRuleMode,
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
    MoveToOutput {
        window: Entity,
        output: Entity,
    },
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum SystemCmd {
    SetVolume(f32),
    ToggleMute,
    SetBacklight(f32),
    SetWifi(bool),
    ConnectWifi {
        ssid: String,
        password: Option<String>,
    },
    SetBluetooth(bool),
    Power(crate::ui::PowerAction),
    Lock,
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum OskCmd {
    Show,
    Hide,
    Toggle,
    SetForm(crate::osk::OskForm),
    ToggleFormPicker,
    ScrollCandidates(i32),
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum ClientMsg {
    Mapped(Entity),
    Unmapped(Entity),
    LayerMapped(Entity),
    LayerDestroyed(Entity),
    Destroyed(Entity),
    FullscreenRequest(Entity, bool),
    MinimizeRequest(Entity),
    ActivateRequest(Entity),
    Modal(Entity, bool),
    TransactionFinished,
    InteractedWith(Entity),
    MaximizeRequest(Entity, bool),
    MoveRequest {
        window: Entity,
        source: GestureSource,
    },
    ResizeRequest {
        window: Entity,
        source: GestureSource,
        edges: ResizeEdges,
    },
    WindowMenuRequest {
        window: Entity,
        pos: ShellPoint,
    },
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

#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct OutputGesture {
    pub active: Vec<OwnedTouch>,
    pub kind: OutputGestureKind,
    pub pending: Option<PendingClientGesture>,
    pub(crate) motion: Option<crate::ui::SurfaceKind>,
}

impl OutputGesture {
    pub fn is_busy(&self) -> bool {
        !matches!(self.kind, OutputGestureKind::Idle)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum OutputGestureKind {
    #[default]
    Idle,
    Edge(EdgeGesture),
    MultiFinger(MultiFingerDrag),
    CanvasPan(CanvasPan),
    Divider(DividerDrag),
    WindowDrag(WindowDrag),
    Thumbnail(ThumbnailDrag),
}

#[derive(Debug, Clone, PartialEq)]
pub enum EdgeGesture {
    Bottom {
        slot: TouchSlot,
        gesture: crate::gesture::BottomEdgeGesture,
    },
    Top {
        slot: TouchSlot,
        gesture: crate::gesture::TopEdgeGesture,
    },
    Right {
        slot: TouchSlot,
        gesture: crate::gesture::RightEdgeGesture,
    },
}

impl EdgeGesture {
    pub fn slot(&self) -> TouchSlot {
        match self {
            Self::Bottom { slot, .. } | Self::Top { slot, .. } | Self::Right { slot, .. } => *slot,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MultiFingerDrag {
    pub slots: Vec<TouchSlot>,
    pub gesture: crate::gesture::FourFingerGesture,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThumbnailDrag {
    pub slot: TouchSlot,
    pub window: Entity,
    pub start: ShellPoint,
    pub started: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailAction {
    Open(Entity),
    Close(Entity),
    Split { side: Side },
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct PointerGestures {
    pub window_drag: Option<WindowDrag>,
    pub divider: Option<DividerDrag>,
    pub pointer_button: Option<crate::ui::PointerButton>,
    pub last_title_click: Option<(Entity, ShellPoint, Duration)>,
    pub pointer: Option<(Entity, ShellPoint)>,
    pub touchpad: Option<TouchpadState>,
    pub(crate) screen_touchpad: Option<(Entity, crate::virtual_pad::TouchpadState)>,
    pub touchpad_fingers: u32,
    pub swipe: Option<crate::gesture::FourFingerGesture>,
    pub swipe_pos: ShellPoint,
    pub swipe_output: Option<Entity>,
    pub(crate) swipe_motion: Option<crate::ui::SurfaceKind>,
    pub pending_client_gesture: Option<PendingClientGesture>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingClientGesture {
    pub window: Entity,
    pub source: GestureSource,
    pub kind: ClientGestureKind,
}

#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub enum UiMotionCmd {
    Track {
        output: Entity,
        kind: crate::ui::SurfaceKind,
        progress: f64,
    },
    Commit {
        output: Entity,
        kind: crate::ui::SurfaceKind,
        open: bool,
        velocity: f64,
    },
    Cancel {
        output: Entity,
        kind: crate::ui::SurfaceKind,
    },
}

impl UiMotionCmd {
    pub fn surface(self) -> (Entity, crate::ui::SurfaceKind) {
        match self {
            Self::Track { output, kind, .. }
            | Self::Commit { output, kind, .. }
            | Self::Cancel { output, kind } => (output, kind),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientGestureKind {
    Move,
    Resize(ResizeEdges),
}

#[derive(Message, Debug, Clone, PartialEq)]
pub struct KeyPress {
    pub keysym: u32,
    pub pressed: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub logo: bool,
}

#[derive(Message, Debug, Clone, PartialEq)]
pub struct PointerAt {
    pub output: Entity,
    pub pos: ShellPoint,
}

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TopEdgeDwellArmed(pub bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureSource {
    Touch(TouchSlot),
    Pointer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdges {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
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
pub struct KeyAction(pub nekoland_config::BindingAction);

#[derive(Message, Debug, Clone, PartialEq)]
pub enum SystemMsg {
    ConfigReloaded(nekoland_config::Config),
    PowerButton { pressed: bool },
    VolumeKey { up: bool, pressed: bool },
    MuteKey { pressed: bool },
    BrightnessKey { up: bool, pressed: bool },
    TabletMode(bool),
    Lid(bool),
    SuperPressed,
    SuperReleased,
    KeyPressed,
    NotificationReceived(crate::system::Notification),
    InputDevice(InputDeviceMsg),
    Battery(crate::system::BatteryInfo),
    Network(crate::system::NetworkInfo),
    Bluetooth(crate::system::BluetoothInfo),
    Volume(crate::system::VolumeInfo),
    Backlight(crate::system::BacklightInfo),
    PrepareForSleep(bool),
    SessionActive(bool),
    Fcitx(FcitxMsg),
    TextInput(TextInputMsg),
    Lock(LockMsg),
    Orientation(SensorOrientation),
    NotificationClosed(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorOrientation {
    Normal,
    BottomUp,
    LeftUp,
    RightUp,
    Undefined,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FcitxMsg {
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
    Available(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextInputMsg {
    Activated {
        content: crate::osk::OskContentType,
        physical_keyboard: bool,
        tablet_mode: bool,
    },
    Deactivated,
    InternalActivated(bool),
    InternalDeactivated,
    EditField {
        entity: Entity,
        edit: crate::ui::TextFieldEdit,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockMsg {
    Locking,
    Locked,
    Unlocked,
    LockerDied,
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
    pub volume_key: Option<bool>,
    pub session_active: bool,
    pub super_pressed: bool,
    pub super_used: bool,
    pub super_taps: u64,
}

impl SystemMsg {
    pub fn power_button(pressed: bool) -> Self {
        Self::PowerButton { pressed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_app;
    use crate::{
        PowerMenu,
        components::InputDevices,
        ops::{Op, PendingOps, TimerKey},
        switcher::{Switcher, SwitcherModifier, SwitcherMsg},
        system::PowerState,
        time::TimerFired,
    };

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
        app.world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(output)));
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
    fn super_tab_release_selects_previous_window() {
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
        app.world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(output)));
        app.world_mut().write_message(KeyPress {
            keysym: 0xff09,
            pressed: true,
            shift: false,
            alt: false,
            ctrl: false,
            logo: true,
        });
        app.update();
        assert!(app.world().resource::<Switcher>().active);
        app.world_mut().write_message(KeyPress {
            keysym: 0xffeb,
            pressed: false,
            shift: false,
            alt: false,
            ctrl: false,
            logo: false,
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
    }

    #[test]
    fn gesture_timers_raise_backend_ops() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        for key in [
            TimerFired(TimerKey::LongPress(9)),
            TimerFired(TimerKey::KeyRepeat),
        ] {
            app.world_mut().write_message(key);
        }
        app.update();
        let ops = app.world().resource::<PendingOps>();
        assert!(ops.0.contains(&Op::LongPress(9)));
        assert!(ops.0.contains(&Op::KeyRepeat));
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
        let output = app
            .world_mut()
            .spawn(OutputGesture {
                active: Vec::new(),
                kind: OutputGestureKind::Edge(EdgeGesture::Bottom {
                    slot: TouchSlot(7),
                    gesture,
                }),
                pending: None,
                motion: None,
            })
            .id();
        app.world_mut()
            .write_message(TimerFired(TimerKey::GesturePause(7)));
        app.update();
        assert!(
            app.world()
                .get::<OutputGesture>(output)
                .is_some_and(|gesture| matches!(
                    &gesture.kind,
                    OutputGestureKind::Edge(EdgeGesture::Bottom { gesture, .. }) if gesture.paused()
                ))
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
    fn idle_and_activity_write_the_shell_power_state() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        {
            let mut config = app.world_mut().resource_mut::<crate::ShellConfig>();
            config.0.power.dim_after = 10;
            config.0.power.off_after = 50;
            let mut power = app.world_mut().resource_mut::<crate::system::Power>();
            power.state = PowerState::Active;
            app.world_mut()
                .resource_mut::<crate::system::LastActivity>()
                .0 = Duration::ZERO;
            app.world_mut()
                .resource_mut::<crate::time::FrameClock>()
                .now = Duration::from_secs(20);
        }
        app.world_mut().write_message(TimerFired(TimerKey::Idle));
        app.update();
        assert_eq!(
            app.world().resource::<crate::system::Power>().state,
            PowerState::Dimmed
        );
        assert!(
            app.world()
                .resource::<PendingOps>()
                .0
                .contains(&Op::SetPower(PowerState::Dimmed))
        );

        app.world_mut()
            .resource_mut::<crate::time::FrameClock>()
            .now = Duration::from_secs(70);
        app.world_mut().write_message(TimerFired(TimerKey::Idle));
        app.update();
        let power = *app.world().resource::<crate::system::Power>();
        assert_eq!(power.state, PowerState::Off);
        assert_eq!(
            app.world().resource::<crate::system::LastActivity>().0,
            Duration::from_secs(70)
        );

        app.world_mut()
            .write_message(UserActivity(Duration::from_secs(71)));
        app.update();
        assert_eq!(
            app.world().resource::<crate::system::Power>().state,
            PowerState::Off
        );
    }

    #[test]
    fn activity_clears_dimmed_but_not_off() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        {
            let mut power = app.world_mut().resource_mut::<crate::system::Power>();
            power.state = PowerState::Dimmed;
            app.world_mut()
                .resource_mut::<crate::system::LastActivity>()
                .0 = Duration::from_secs(100);
            app.world_mut()
                .resource_mut::<crate::time::FrameClock>()
                .now = Duration::from_secs(101);
        }
        app.world_mut()
            .write_message(UserActivity(Duration::from_secs(101)));
        app.update();
        assert_eq!(
            app.world().resource::<crate::system::Power>().state,
            PowerState::Active
        );
        assert!(
            app.world()
                .resource::<PendingOps>()
                .0
                .contains(&Op::SetPower(PowerState::Active))
        );

        app.world_mut().resource_mut::<crate::system::Power>().state = PowerState::Off;
        app.world_mut()
            .write_message(UserActivity(Duration::from_secs(102)));
        app.update();
        assert_eq!(
            app.world().resource::<crate::system::Power>().state,
            PowerState::Off
        );
    }

    #[test]
    fn user_activity_at_90hz_does_not_rerun_layout_or_touch_power() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        let output = app
            .world_mut()
            .spawn(crate::components::OutputMode {
                size_px: crate::geometry::Size::new(2000.0, 1200.0),
                refresh_mhz: 90_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            })
            .id();
        for index in 0..40 {
            app.world_mut().spawn((
                crate::components::Window,
                crate::components::OnOutput(output),
                crate::components::LayoutRect(crate::geometry::Rect::new(
                    20.0 + f64::from(index % 8) * 240.0,
                    40.0 + f64::from(index / 8) * 160.0,
                    220.0,
                    140.0,
                )),
                crate::components::TargetStates::default(),
            ));
        }
        app.update();
        app.cleanup();
        app.update();
        app.cleanup();
        app.world_mut()
            .resource_mut::<crate::ops::LayoutStats>()
            .last_work_area_updates = 0;
        app.world_mut()
            .resource_mut::<crate::ops::LayoutStats>()
            .last_updates = 0;
        let before = *app.world().resource::<crate::system::Power>();
        let before_last = app.world().resource::<crate::system::LastActivity>().0;
        app.world_mut()
            .resource_mut::<crate::time::FrameClock>()
            .now = Duration::from_millis(11);
        app.world_mut()
            .write_message(UserActivity(Duration::from_millis(11)));
        app.update();
        let stats = app.world().resource::<crate::ops::LayoutStats>();
        assert_eq!(
            stats.last_work_area_updates, 0,
            "UserActivity must not rerun layout_work_areas"
        );
        assert_eq!(
            stats.last_updates, 0,
            "UserActivity must not rerun layout_windows via Power changes"
        );
        assert_eq!(
            *app.world().resource::<crate::system::Power>(),
            before,
            "UserActivity must not touch Power while active"
        );
        assert_eq!(
            app.world().resource::<crate::system::LastActivity>().0,
            Duration::from_millis(11)
        );
        assert!(app.world().resource::<crate::system::LastActivity>().0 > before_last);
    }

    #[test]
    fn osd_banner_and_reveal_expire_in_shell() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        app.world_mut().write_message(SystemCmd::SetVolume(0.5));
        app.world_mut()
            .write_message(TimerFired(TimerKey::TopEdgeDwell));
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
            crate::osk::OskState::default(),
            Vec::new(),
            crate::time::ClockMode::Manual,
        );
        let output = shell.spawn_output(
            crate::components::OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
                enabled: true,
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

    #[test]
    fn duplicate_status_and_app_list_do_not_advance_change_ticks() {
        let mut shell = crate::Shell::new(
            crate::config::Config::default(),
            crate::osk::OskState::default(),
            Vec::new(),
            crate::time::ClockMode::Manual,
        );
        let battery = shell
            .world()
            .resource::<crate::system::SystemStatus>()
            .battery
            .clone();
        shell.send(SystemMsg::Battery(battery));
        shell.update(
            &crate::FrameInput::default(),
            &mut crate::UpdateOutput::default(),
        );
        let entries = shell
            .world()
            .resource::<crate::apps::AppList>()
            .entries
            .clone();
        shell.send(crate::apps::AppListMsg(entries));
        shell.update(
            &crate::FrameInput::default(),
            &mut crate::UpdateOutput::default(),
        );
        let status_tick = shell
            .world()
            .get_resource_change_ticks::<crate::system::SystemStatus>()
            .map(|ticks| ticks.changed);
        let app_tick = shell
            .world()
            .get_resource_change_ticks::<crate::apps::AppList>()
            .map(|ticks| ticks.changed);

        shell.send(SystemMsg::Battery(
            shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .battery
                .clone(),
        ));
        shell.send(crate::apps::AppListMsg(
            shell
                .world()
                .resource::<crate::apps::AppList>()
                .entries
                .clone(),
        ));
        shell.update(
            &crate::FrameInput::default(),
            &mut crate::UpdateOutput::default(),
        );

        assert_eq!(
            shell
                .world()
                .get_resource_change_ticks::<crate::system::SystemStatus>()
                .map(|ticks| ticks.changed),
            status_tick
        );
        assert_eq!(
            shell
                .world()
                .get_resource_change_ticks::<crate::apps::AppList>()
                .map(|ticks| ticks.changed),
            app_tick
        );
    }
}
