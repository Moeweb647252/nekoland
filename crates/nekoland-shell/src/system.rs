//! System status and power state shared by the shell UI (09).

use std::time::Duration;

use bevy_ecs::prelude::*;
use serde::Serialize;

pub use crate::ui::Density;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BatteryState {
    #[default]
    Unknown,
    Charging,
    Discharging,
    Empty,
    Full,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BatteryInfo {
    pub present: bool,
    pub estimated: bool,
    pub percent: f64,
    pub state: BatteryState,
    pub time_to_empty: Option<Duration>,
    pub time_to_full: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize)]
pub struct WifiNetwork {
    pub ssid: String,
    pub strength: u8,
    pub secured: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, PartialEq, Hash, Default)]
pub struct NetworkInfo {
    pub available: bool,
    pub enabled: bool,
    pub connected: Option<String>,
    pub strength: u8,
    pub networks: Vec<WifiNetwork>,
    pub scanning: bool,
    pub connecting: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct BluetoothInfo {
    pub available: bool,
    pub enabled: bool,
    pub connected: usize,
    pub devices: Vec<BluetoothDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize)]
pub struct BluetoothDevice {
    pub name: String,
    pub address: String,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VolumeInfo {
    pub available: bool,
    pub percent: f64,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BacklightInfo {
    pub available: bool,
    pub percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuickPage {
    #[default]
    Main,
    Network,
    Bluetooth,
}

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct SystemStatus {
    pub battery: BatteryInfo,
    pub network: NetworkInfo,
    pub bluetooth: BluetoothInfo,
    pub volume: VolumeInfo,
    pub backlight: BacklightInfo,
    pub password_ssid: Option<String>,
    pub do_not_disturb: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PowerState {
    #[default]
    Active,
    Dimmed,
    Off,
    Suspending,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Power {
    pub state: PowerState,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LastActivity(pub Duration);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LockState {
    #[default]
    Unlocked,
    Locking,
    Locked,
    LockerDied,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionLock {
    pub state: LockState,
    pub locker_pid: Option<u32>,
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct NotificationCenter {
    pub items: Vec<Notification>,
}

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct NotificationPanel {
    pub open: bool,
    pub opened_by: crate::ui::InputKind,
    pub calendar_month_offset: i32,
    pub expanded_app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Hash, Default)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub urgency: u8,
    pub actions: Vec<String>,
    pub received: Duration,
}

impl Notification {
    pub fn action_pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.actions
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| (pair[0].as_str(), pair[1].as_str()))
    }

    pub fn visible_actions(&self) -> impl Iterator<Item = (&str, &str)> {
        self.action_pairs().filter(|(key, _)| *key != "default")
    }

    pub fn default_action(&self) -> Option<&str> {
        self.action_pairs()
            .find_map(|(key, _)| (key == "default").then_some(key))
    }

    pub fn action_label(&self, key: &str) -> Option<&str> {
        self.action_pairs()
            .find_map(|(action_key, label)| (action_key == key).then_some(label))
    }

    /// System prompts (07 §8) reuse the banner's look and are labelled
    /// "系统"; they never enter the notification center.
    pub fn is_system_prompt(&self) -> bool {
        self.app_name == "系统"
    }

    pub fn system_prompt(summary: impl Into<String>, received: Duration) -> Self {
        Self {
            id: 0,
            app_name: "系统".to_owned(),
            summary: summary.into(),
            body: String::new(),
            urgency: 1,
            actions: Vec::new(),
            received,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(actions: &[&str]) -> Notification {
        Notification {
            id: 1,
            app_name: "Test".to_owned(),
            summary: "Summary".to_owned(),
            body: String::new(),
            urgency: 1,
            actions: actions.iter().map(|action| (*action).to_owned()).collect(),
            received: Duration::ZERO,
        }
    }

    #[test]
    fn notification_actions_are_parsed_as_key_label_pairs() {
        let notification = notification(&["Open", "打开", "default", "忽略", "B", "Bell", "odd"]);
        assert_eq!(
            notification.action_pairs().collect::<Vec<_>>(),
            vec![("Open", "打开"), ("default", "忽略"), ("B", "Bell"),]
        );
        assert_eq!(
            notification.visible_actions().collect::<Vec<_>>(),
            vec![("Open", "打开"), ("B", "Bell")]
        );
        assert_eq!(notification.default_action(), Some("default"));
        assert_eq!(notification.action_label("B"), Some("Bell"));
        assert_eq!(notification.action_label("default"), Some("忽略"));
        assert_eq!(notification.action_label("missing"), None);
    }
}

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct NotificationBanner {
    pub visible: bool,
    pub notification: Option<Notification>,
    pub hovered: bool,
    pub output: Option<Entity>,
}

impl NotificationBanner {
    pub fn visible_on(&self, output: Entity) -> bool {
        self.visible && self.output == Some(output)
    }
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct InternalFocus(pub Option<Entity>);

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusBarReveal {
    pub visible: bool,
}
