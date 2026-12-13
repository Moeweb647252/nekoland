use std::time::Duration;

use bevy_ecs::prelude::*;

use crate::focus::FocusTarget;
use crate::system::PowerState;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TimerKey {
    Idle,
    Clock,
    LongPress(u64),
    GesturePause(u64),
    PowerButtonHold,
    VolumeRepeat,
    KeyRepeat,
    OsdHide,
    NotificationHide,
    StatusBarReveal,
    TopEdgeDwell,
    SwitcherShow,
    UiRepaint(Entity),
    VirtualPadTick,
    TouchpadLongPress,
    Debounce(Debounce),
    EstimatedVBlank(u64),
    HeadlessVBlank(u64),
    TransactionDeadline(u64),
}

impl TimerKey {
    pub fn name(&self) -> String {
        match self {
            Self::Idle => "Idle".to_owned(),
            Self::Clock => "Clock".to_owned(),
            Self::LongPress(slot) => format!("LongPress({slot})"),
            Self::GesturePause(slot) => format!("GesturePause({slot})"),
            Self::PowerButtonHold => "PowerButtonHold".to_owned(),
            Self::VolumeRepeat => "VolumeRepeat".to_owned(),
            Self::KeyRepeat => "KeyRepeat".to_owned(),
            Self::OsdHide => "OsdHide".to_owned(),
            Self::NotificationHide => "NotificationHide".to_owned(),
            Self::StatusBarReveal => "StatusBarReveal".to_owned(),
            Self::TopEdgeDwell => "TopEdgeDwell".to_owned(),
            Self::SwitcherShow => "SwitcherShow".to_owned(),
            Self::UiRepaint(entity) => format!("UiRepaint({entity})"),
            Self::VirtualPadTick => "VirtualPadTick".to_owned(),
            Self::TouchpadLongPress => "TouchpadLongPress".to_owned(),
            Self::Debounce(kind) => format!("Debounce({})", kind.name()),
            Self::EstimatedVBlank(id) => format!("EstimatedVBlank({id})"),
            Self::HeadlessVBlank(id) => format!("HeadlessVBlank({id})"),
            Self::TransactionDeadline(id) => format!("TransactionDeadline({id})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Debounce {
    Config,
    Apps,
}

impl Debounce {
    pub fn name(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Apps => "apps",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitRequest {
    First,
    Second,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpawnRequest {
    Command {
        argv: Vec<String>,
        activation_token: Option<String>,
        /// 05 §5: `spawn` from a binding gets an xdg-activation token from
        /// the bin so the new window can take focus.
        request_activation: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FcitxOp {
    SelectCandidate(i32),
    PreviousPage,
    NextPage,
    Toggle,
    SetVirtualKeyboardVisible(bool),
    RefreshInputMethods,
    SetInputMethod(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum DbusRequest {
    Fcitx(FcitxOp),
    SetWifi(bool),
    SetBluetooth(bool),
    ToggleMute,
    ScanWifi,
    SetWifiListVisible(bool),
    RefreshNetwork,
    ConnectWifi {
        ssid: String,
        password: Option<String>,
    },
    ConnectBluetooth(String),
    SetBrightness(f32),
    SetVolume(f32),
    Suspend,
    Logout,
    PowerOff,
    Reboot,
    NotificationClose {
        id: u32,
        reason: u32,
    },
    NotificationAction {
        id: u32,
        action: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    FocusKeyboard(FocusTarget),
    CloseWindow(Entity),
    Spawn(SpawnRequest),
    ArmTimer(TimerKey, Duration),
    /// Arm a timer at the absolute monotonic deadline carried by the shell.
    ArmTimerAt(TimerKey, Duration),
    DisarmTimer(TimerKey),
    GesturePause(u64),
    LongPress(u64),
    UiRepaint(Entity),
    KeyRepeat,
    SetOutputPower {
        output: Entity,
        on: bool,
        was_on: bool,
    },
    SetBacklight(f32),
    SetVolume(f64),
    Dbus(DbusRequest),
    Osk(Entity, OskOp),
    VirtualPad(Entity, crate::virtual_pad::VirtualPadEvent),
    SetPower(PowerState),
    StartLocker,
    RotateOutput {
        output: Entity,
        transform: crate::config::Transform,
    },
    Screenshot {
        output: Entity,
        path: String,
    },
    /// Show a neutral system prompt through the notification banner (07 §8).
    SystemPrompt(String),
    OpenPath(std::path::PathBuf),
    SaveLaunchpadState {
        order: Vec<String>,
        hidden: Vec<String>,
    },
    GestureFinished(crate::gesture::GestureKind),
    GestureProgress(crate::gesture::GestureProgress),
    ControlCenterProgress(f64),
    PointerMotion {
        output: Entity,
        dx: f64,
        dy: f64,
    },
    PointerClick {
        output: Entity,
        x: f64,
        y: f64,
    },
    PointerButton {
        output: Entity,
        button: crate::ui::PointerButton,
        pressed: bool,
    },
    PointerAxis {
        output: Entity,
        dx: f64,
        dy: f64,
    },
    ReloadConfig,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OskOp {
    Outcome(crate::osk::OskOutcome),
    SaveState(crate::osk::OskState),
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct PendingOps(pub Vec<Op>);

impl PendingOps {
    pub fn push(&mut self, op: Op) {
        self.0.push(op);
    }

    pub fn take(&mut self) -> Vec<Op> {
        std::mem::take(&mut self.0)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct RedrawRequest(pub Vec<Entity>);

impl RedrawRequest {
    pub fn queue(&mut self, output: Entity) {
        if !self.0.contains(&output) {
            self.0.push(output);
        }
    }

    pub fn take(&mut self) -> Vec<Entity> {
        std::mem::take(&mut self.0)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct PendingConfigures(pub Vec<crate::shell::Configure>);

impl PendingConfigures {
    pub fn take(&mut self) -> Vec<crate::shell::Configure> {
        std::mem::take(&mut self.0)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct PendingOutputChanges(pub Vec<crate::shell::OutputChange>);

impl PendingOutputChanges {
    pub fn take(&mut self) -> Vec<crate::shell::OutputChange> {
        std::mem::take(&mut self.0)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct PendingTransaction {
    pub reason: Option<String>,
    pub output: Option<Entity>,
    pub output_transform: Option<crate::config::Transform>,
}

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutStats {
    pub last_updates: u64,
    pub max_updates: u64,
    pub last_thumbnail_updates: u64,
    pub thumbnail_updates: u64,
    pub last_work_area_updates: u64,
    pub ui_surface_updates: u64,
    pub focus_updates: u64,
}

impl PendingTransaction {
    pub fn active_for(&self, output: Entity) -> bool {
        self.output == Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraw_requests_deduplicate() {
        let mut output = Entity::from_bits(42);
        let mut redraw = RedrawRequest::default();
        redraw.queue(output);
        redraw.queue(output);
        assert_eq!(redraw.take().len(), 1);
        output = Entity::from_bits(43);
        redraw.queue(output);
        assert_eq!(redraw.take(), vec![output]);
    }

    #[test]
    fn timer_names_are_stable_for_stats() {
        assert_eq!(TimerKey::Idle.name(), "Idle");
        assert_eq!(TimerKey::HeadlessVBlank(7).name(), "HeadlessVBlank(7)");
        let entity = Entity::from_bits(7);
        assert_eq!(
            TimerKey::UiRepaint(entity).name(),
            format!("UiRepaint({entity})")
        );
    }
}
