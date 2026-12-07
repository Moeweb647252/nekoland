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

#[derive(Debug, Clone, PartialEq, Default)]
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BluetoothInfo {
    pub available: bool,
    pub enabled: bool,
    pub connected: usize,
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
    pub last_activity: Duration,
}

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
    pub progress: f64,
    pub motion: crate::animation::ProgressSpring,
    pub opened_by: crate::ui::InputKind,
    pub calendar_month_offset: i32,
    pub expanded_app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub urgency: u8,
    pub actions: Vec<String>,
    pub received: Duration,
}

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct NotificationBanner {
    pub visible: bool,
    pub notification: Option<Notification>,
    pub hovered: bool,
    pub output: Option<Entity>,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct InternalFocus(pub Option<Entity>);

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusBarReveal {
    pub visible: bool,
}
