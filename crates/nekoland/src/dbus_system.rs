//! System-bus services used by the status bar and quick settings (09 §2).

use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream::BoxStream};
use nekoland_shell::system::{
    BacklightInfo, BatteryInfo, BatteryState, BluetoothDevice, BluetoothInfo, NetworkInfo,
    VolumeInfo, WifiNetwork,
};
use smithay::reexports::calloop;
use zbus::{
    MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant, message::Type, proxy::Proxy,
    runtime::traits::TaskHandle,
};

use crate::dbus::{DbusEvent, SystemEvent, SystemRequest};

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
const LOGIND_SESSION_IFACE: &str = "org.freedesktop.login1.Session";
const LOGIND_AUTO_SESSION: &str = "/org/freedesktop/login1/session/auto";
const LOGIND_DISPLAY_SEAT: &str = "seat0";

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const UPOWER_IFACE: &str = "org.freedesktop.UPower.Device";

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_IFACE: &str = "org.freedesktop.NetworkManager";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_AP: &str = "org.freedesktop.NetworkManager.AccessPoint";

const BLUEZ: &str = "org.bluez";
const BLUEZ_OM: &str = "/";
const BLUEZ_OM_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const BLUEZ_ADAPTER: &str = "org.bluez.Adapter1";
const BLUEZ_DEVICE: &str = "org.bluez.Device1";

const SENSOR: &str = "net.hadess.SensorProxy";
const SENSOR_PATH: &str = "/net/hadess/SensorProxy";
const SENSOR_IFACE: &str = "net.hadess.SensorProxy";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);
const NETWORK_DEBOUNCE: Duration = Duration::from_millis(250);

struct CommandJob {
    program: &'static str,
    args: Vec<String>,
    capture_stdout: bool,
    reply: async_channel::Sender<CommandReply>,
}

struct CommandReply {
    success: bool,
    stdout: Vec<u8>,
}

static COMMAND_QUEUE: OnceLock<mpsc::Sender<CommandJob>> = OnceLock::new();
static BACKLIGHT: OnceLock<Option<(PathBuf, u64)>> = OnceLock::new();

#[derive(Default)]
pub struct StatusCache {
    battery: Option<BatteryInfo>,
    network: Option<NetworkInfo>,
    bluetooth: Option<BluetoothInfo>,
    volume: Option<VolumeInfo>,
    backlight: Option<BacklightInfo>,
}

#[derive(Default)]
pub struct SystemSignalState {
    network_refresh_at: Option<Instant>,
}

fn send_status(
    cache: &mut StatusCache,
    event: SystemEvent,
    events: &calloop::channel::Sender<DbusEvent>,
) {
    let changed = match &event {
        SystemEvent::Battery(info) => cache.battery.as_ref() != Some(info),
        SystemEvent::Network(info) => cache.network.as_ref() != Some(info),
        SystemEvent::Bluetooth(info) => cache.bluetooth.as_ref() != Some(info),
        SystemEvent::Volume(info) => cache.volume.as_ref() != Some(info),
        SystemEvent::Backlight(info) => cache.backlight.as_ref() != Some(info),
        _ => true,
    };
    if !changed {
        return;
    }
    match &event {
        SystemEvent::Battery(info) => cache.battery = Some(info.clone()),
        SystemEvent::Network(info) => cache.network = Some(info.clone()),
        SystemEvent::Bluetooth(info) => cache.bluetooth = Some(info.clone()),
        SystemEvent::Volume(info) => cache.volume = Some(info.clone()),
        SystemEvent::Backlight(info) => cache.backlight = Some(info.clone()),
        _ => {}
    }
    let _ = events.send(DbusEvent::System(event));
}

pub async fn start(connection: zbus::Connection, events: calloop::channel::Sender<DbusEvent>) {
    watch_logind_signals(connection, events);
}

pub async fn refresh_status_services(
    connection: Option<&zbus::Connection>,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
) {
    refresh_battery(connection, events, cache).await;
    let Some(connection) = connection else { return };
    send_status(
        cache,
        SystemEvent::Network(full_network_info(connection).await),
        events,
    );
    refresh_bluetooth(connection, events, cache).await;
    refresh_sensor(connection, events).await;
    refresh_volume(events, cache).await;
    send_status(cache, SystemEvent::Backlight(read_backlight()), events);
}

pub async fn status_signal_stream(
    connection: &zbus::Connection,
) -> Option<BoxStream<'static, zbus::Message>> {
    let mut streams = Vec::new();
    for rule in status_match_rules() {
        let Ok(rule) = rule else {
            continue;
        };
        if let Ok(stream) = MessageStream::for_match_rule(rule, connection, None).await {
            streams.push(
                stream
                    .filter_map(|message| async move { message.ok() })
                    .boxed(),
            );
        }
    }
    (!streams.is_empty()).then_some(futures_util::stream::select_all(streams).boxed())
}

fn status_match_rules() -> Vec<zbus::Result<MatchRule<'static>>> {
    let upower = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .path(UPOWER_PATH)
        .arg(0, UPOWER_IFACE)
        .build();
    let network = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .sender(NM)
        .build();
    let bluez = zbus::MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BLUEZ)
        .interface("org.freedesktop.DBus.Properties")
        .build();
    let bluez_objects = zbus::MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BLUEZ)
        .interface(BLUEZ_OM_IFACE)
        .build();
    let sensor = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .path(SENSOR_PATH)
        .arg(0, SENSOR_IFACE)
        .build();
    vec![upower, network, bluez, bluez_objects, sensor]
}

fn watch_logind_signals(connection: zbus::Connection, events: calloop::channel::Sender<DbusEvent>) {
    let task = connection.clone().spawn("system-signals", async move {
        let Ok(rule) = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(LOGIND_MANAGER)
            .build()
        else {
            return;
        };
        let Ok(mut stream) = MessageStream::for_match_rule(rule, &connection, None).await else {
            return;
        };
        while let Some(message) = stream.next().await {
            let Ok(message) = message else {
                continue;
            };
            let header = message.header();
            let member = header.member().map(|member| member.as_str().to_owned());
            let interface = header
                .interface()
                .map(|interface| interface.as_str().to_owned());
            if let (Some("PrepareForSleep"), Some(LOGIND_MANAGER)) =
                (member.as_deref(), interface.as_deref())
                && let Ok((sleep,)) = message.body().deserialize::<(bool,)>()
            {
                let _ = events.send(DbusEvent::System(SystemEvent::PrepareForSleep(sleep)));
            }
        }
    });
    task.detach();
}

pub async fn handle_status_signal(
    connection: &zbus::Connection,
    message: zbus::Message,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
    signals: &mut SystemSignalState,
) {
    let header = message.header();
    let member = header.member().map(|member| member.as_str().to_owned());
    let interface = header
        .interface()
        .map(|interface| interface.as_str().to_owned());
    match (member.as_deref(), interface.as_deref()) {
        (Some("PropertiesChanged"), Some("org.freedesktop.DBus.Properties")) => {
            let Ok((iface, _, _)) =
                message
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
            else {
                return;
            };
            if iface == UPOWER_IFACE {
                refresh_battery(Some(connection), events, cache).await;
            } else if iface.starts_with("org.freedesktop.NetworkManager") {
                signals.network_refresh_at = Some(Instant::now() + NETWORK_DEBOUNCE);
            } else if iface.starts_with("org.bluez") {
                refresh_bluetooth(connection, events, cache).await;
            } else if iface == SENSOR_IFACE {
                refresh_sensor(connection, events).await;
            }
        }
        (Some("InterfacesAdded" | "InterfacesRemoved"), Some(BLUEZ_OM_IFACE)) => {
            refresh_bluetooth(connection, events, cache).await;
        }
        _ => {}
    }
}

pub fn network_refresh_deadline(signals: &SystemSignalState) -> Option<Instant> {
    signals.network_refresh_at
}

pub async fn flush_network_refresh(
    connection: &zbus::Connection,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
    signals: &mut SystemSignalState,
) {
    signals.network_refresh_at = None;
    refresh_network(connection, events, cache).await;
}

pub async fn handle_system_request(
    connection: &zbus::Connection,
    request: SystemRequest,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
    signals: &mut SystemSignalState,
) -> zbus::Result<()> {
    match request {
        SystemRequest::SetWifi(enabled) => {
            set_wifi(connection, enabled, events, cache, signals).await?
        }
        SystemRequest::SetBluetooth(enabled) => {
            if let Some(adapter) = find_adapter(connection).await {
                set_bool_property(
                    connection,
                    BLUEZ,
                    &adapter,
                    BLUEZ_ADAPTER,
                    "Powered",
                    enabled,
                )
                .await?;
            }
        }
        SystemRequest::ToggleMute => {
            run_wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]).await;
            refresh_volume(events, cache).await;
        }
        SystemRequest::SetVolume(value) => {
            let percent = format!("{:.0}%", value.clamp(0.0, 1.0) * 100.0);
            let _ = run_wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &percent]).await;
            refresh_volume(events, cache).await;
        }
        SystemRequest::ScanWifi => {
            if let Some(device) = find_wireless_device(connection).await {
                let proxy = Proxy::new(connection, NM, device.as_str(), NM_WIRELESS).await?;
                let options: HashMap<String, OwnedVariant> = HashMap::new();
                let _: () = proxy.call("RequestScan", &(options,)).await?;
                signals.network_refresh_at = None;
                let networks = network_access_points(connection).await;
                let mut info = network_summary(connection).await;
                info.networks = networks;
                send_status(cache, SystemEvent::Network(info), events);
            }
        }
        SystemRequest::SetWifiListVisible(visible) => {
            if visible {
                signals.network_refresh_at = None;
                let networks = network_access_points(connection).await;
                let mut info = network_summary(connection).await;
                info.networks = networks;
                send_status(cache, SystemEvent::Network(info), events);
            }
        }
        SystemRequest::ConnectWifi { ssid, password } => {
            connect_wifi(connection, &ssid, password.as_deref()).await?;
        }
        SystemRequest::ConnectBluetooth(address) => {
            connect_bluetooth(connection, &address).await?;
            refresh_bluetooth(connection, events, cache).await;
        }
        SystemRequest::SetBrightness(value) => {
            if let Err(error) = set_brightness(connection, value).await {
                let mut info = read_backlight();
                info.available = false;
                send_status(cache, SystemEvent::Backlight(info), events);
                tracing::warn!(%error, "backlight control unavailable");
                return Err(error);
            }
        }
        SystemRequest::Suspend => {
            call_logind(connection, "Suspend", &(false,)).await?;
        }
        SystemRequest::Logout => {
            let session_id = logind_session_id(connection).await?;
            call_logind(connection, "TerminateSession", &(session_id.as_str(),)).await?;
        }
        SystemRequest::PowerOff => {
            call_logind(connection, "PowerOff", &(false,)).await?;
        }
        SystemRequest::Reboot => {
            call_logind(connection, "Reboot", &(false,)).await?;
        }
        SystemRequest::RefreshVolume => refresh_volume(events, cache).await,
        SystemRequest::RefreshNetwork => {
            signals.network_refresh_at = None;
            refresh_network(connection, events, cache).await;
        }
        SystemRequest::ClaimAccelerometer(claim) => {
            let proxy = Proxy::new(connection, SENSOR, SENSOR_PATH, SENSOR_IFACE).await?;
            let method = if claim {
                "ClaimAccelerometer"
            } else {
                "ReleaseAccelerometer"
            };
            let _: () = proxy.call(method, &()).await?;
            if claim {
                refresh_sensor(connection, events).await;
            }
        }
        SystemRequest::SetStatusSubscriptions(_) | SystemRequest::RefreshBatteryEstimate => {}
    }
    Ok(())
}

async fn set_wifi(
    connection: &zbus::Connection,
    enabled: bool,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
    signals: &mut SystemSignalState,
) -> zbus::Result<()> {
    if let Err(error) = set_bool_property(
        connection,
        NM,
        NM_PATH,
        NM_IFACE,
        "WirelessEnabled",
        enabled,
    )
    .await
    {
        tracing::warn!(%error, enabled, "NetworkManager rejected WirelessEnabled");
    }
    signals.network_refresh_at = None;
    if enabled {
        let networks = network_access_points(connection).await;
        let mut info = network_summary(connection).await;
        info.networks = networks;
        send_status(cache, SystemEvent::Network(info), events);
    } else {
        refresh_network(connection, events, cache).await;
    }
    Ok(())
}

pub async fn refresh_battery_estimate(
    connection: Option<&zbus::Connection>,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
) {
    if cache
        .battery
        .as_ref()
        .is_none_or(|info| !info.present || info.estimated)
    {
        refresh_battery(connection, events, cache).await;
    }
}

async fn refresh_battery(
    connection: Option<&zbus::Connection>,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
) {
    let battery = match connection {
        Some(connection) => upower_battery(connection).await,
        None if battery_helper().is_none() => return,
        None => None,
    };
    let battery = match battery {
        Some(info) => info,
        None => estimated_battery().await.unwrap_or_default(),
    };
    send_status(cache, SystemEvent::Battery(battery), events);
}

pub(crate) fn battery_helper() -> Option<&'static str> {
    static HELPER: OnceLock<Option<String>> = OnceLock::new();
    HELPER
        .get_or_init(|| {
            std::env::var("NEKOLAND_BATTERY_HELPER")
                .ok()
                .filter(|program| Path::new(program).is_absolute())
        })
        .as_deref()
}

async fn estimated_battery() -> Option<BatteryInfo> {
    let reply = run_command(battery_helper()?, &["-p"], true).await?;
    if !reply.success {
        return None;
    }
    let percent = std::str::from_utf8(&reply.stdout)
        .ok()?
        .trim()
        .parse::<u8>()
        .ok()?;
    (percent <= 100).then_some(BatteryInfo {
        present: true,
        estimated: true,
        percent: f64::from(percent),
        ..Default::default()
    })
}

async fn upower_battery(connection: &zbus::Connection) -> Option<BatteryInfo> {
    let values = get_all(connection, UPOWER, UPOWER_PATH, UPOWER_IFACE)
        .await
        .ok()?;
    let percent = values.get("Percentage").and_then(owned::<f64>)?;
    if !values.get("IsPresent").and_then(owned::<bool>)? || !(0.0..=100.0).contains(&percent) {
        return None;
    }
    let state = match values.get("State").and_then(owned::<u32>).unwrap_or(0) {
        1 | 5 => BatteryState::Charging,
        2 | 6 => BatteryState::Discharging,
        3 => BatteryState::Empty,
        4 => BatteryState::Full,
        _ => BatteryState::Unknown,
    };
    let time = |name: &str| {
        values
            .get(name)
            .and_then(owned::<i64>)
            .filter(|seconds| *seconds > 0)
            .map(|seconds| Duration::from_secs(seconds as u64))
    };
    Some(BatteryInfo {
        present: true,
        estimated: false,
        percent,
        state,
        time_to_empty: time("TimeToEmpty"),
        time_to_full: time("TimeToFull"),
    })
}

async fn refresh_network(
    connection: &zbus::Connection,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
) {
    let mut info = network_summary(connection).await;
    if info.enabled {
        info.networks = match cache.network.as_ref() {
            Some(previous) if !previous.networks.is_empty() => previous.networks.clone(),
            _ => network_access_points(connection).await,
        };
    }
    send_status(cache, SystemEvent::Network(info), events);
}

async fn full_network_info(connection: &zbus::Connection) -> NetworkInfo {
    let mut info = network_summary(connection).await;
    if info.enabled {
        info.networks = network_access_points(connection).await;
    }
    info
}

async fn network_summary(connection: &zbus::Connection) -> NetworkInfo {
    let Ok(manager) = get_all(connection, NM, NM_PATH, NM_IFACE).await else {
        return NetworkInfo::default();
    };
    let enabled = manager
        .get("WirelessEnabled")
        .and_then(owned::<bool>)
        .unwrap_or(false);
    let mut info = NetworkInfo {
        available: true,
        enabled,
        ..NetworkInfo::default()
    };
    if !enabled {
        return info;
    }
    let Some(device) = find_wireless_device(connection).await else {
        return info;
    };
    let Ok(values) = get_all(connection, NM, device.as_str(), NM_WIRELESS).await else {
        return info;
    };
    let Some(active) = values
        .get("ActiveAccessPoint")
        .and_then(owned::<OwnedObjectPath>)
        .filter(|active| active.as_str() != "/")
    else {
        return info;
    };
    if let Ok(ap) = get_all(connection, NM, active.as_str(), NM_AP).await {
        info.connected = ap
            .get("Ssid")
            .and_then(owned::<Vec<u8>>)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .filter(|ssid| !ssid.is_empty());
        info.strength = ap.get("Strength").and_then(owned::<u8>).unwrap_or(0);
    }
    info
}

async fn network_access_points(connection: &zbus::Connection) -> Vec<WifiNetwork> {
    let Some(device) = find_wireless_device(connection).await else {
        return Vec::new();
    };
    let mut networks: Vec<WifiNetwork> = Vec::new();
    if let Ok(aps) = call::<Vec<OwnedObjectPath>>(
        connection,
        NM,
        device.as_str(),
        NM_WIRELESS,
        "GetAllAccessPoints",
        &(),
    )
    .await
    {
        let properties = futures_util::future::join_all(aps.into_iter().map(|path| async move {
            get_all(connection, NM, path.as_str(), NM_AP)
                .await
                .ok()
                .map(|values| (path, values))
        }))
        .await;
        for (_, ap) in properties.into_iter().flatten() {
            let Some(ssid) = ap
                .get("Ssid")
                .and_then(owned::<Vec<u8>>)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .filter(|ssid| !ssid.is_empty())
            else {
                continue;
            };
            if networks.iter().any(|network| network.ssid == ssid) {
                continue;
            }
            let flags = ap.get("Flags").and_then(owned::<u32>).unwrap_or(0);
            networks.push(WifiNetwork {
                ssid,
                strength: ap.get("Strength").and_then(owned::<u8>).unwrap_or(0),
                secured: flags & 0x1 != 0,
                saved: false,
            });
        }
        networks.sort_by(|a, b| {
            b.strength
                .cmp(&a.strength)
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
    }
    networks
}

async fn refresh_bluetooth(
    connection: &zbus::Connection,
    events: &calloop::channel::Sender<DbusEvent>,
    cache: &mut StatusCache,
) {
    let Ok(objects) =
        call::<HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>>(
            connection,
            BLUEZ,
            BLUEZ_OM,
            BLUEZ_OM_IFACE,
            "GetManagedObjects",
            &(),
        )
        .await
    else {
        return;
    };
    let mut info = BluetoothInfo::default();
    for interfaces in objects.values() {
        if let Some(adapter) = interfaces.get(BLUEZ_ADAPTER) {
            info.available = true;
            info.enabled = adapter
                .get("Powered")
                .and_then(owned::<bool>)
                .unwrap_or(false);
        }
        let Some(device) = interfaces.get(BLUEZ_DEVICE) else {
            continue;
        };
        let address = device
            .get("Address")
            .and_then(owned::<String>)
            .unwrap_or_default();
        let name = device
            .get("Alias")
            .and_then(owned::<String>)
            .or_else(|| device.get("Name").and_then(owned::<String>))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| address.clone());
        let connected = device
            .get("Connected")
            .and_then(owned::<bool>)
            .unwrap_or(false);
        info.devices.push(BluetoothDevice {
            name,
            address,
            connected,
        });
    }
    info.devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    info.connected = info
        .devices
        .iter()
        .filter(|device| device.connected)
        .count();
    send_status(cache, SystemEvent::Bluetooth(info), events);
}

async fn refresh_volume(events: &calloop::channel::Sender<DbusEvent>, cache: &mut StatusCache) {
    let Some(reply) = run_command("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"], true).await
    else {
        send_status(cache, SystemEvent::Volume(VolumeInfo::default()), events);
        return;
    };
    if !reply.success {
        send_status(cache, SystemEvent::Volume(VolumeInfo::default()), events);
        return;
    }
    let text = String::from_utf8_lossy(&reply.stdout);
    let percent = text
        .split_whitespace()
        .find_map(|part| part.parse::<f64>().ok())
        .unwrap_or(0.0);
    let info = VolumeInfo {
        available: true,
        percent,
        muted: text.contains("[MUTED]"),
    };
    send_status(cache, SystemEvent::Volume(info), events);
}

fn read_backlight() -> BacklightInfo {
    let Some((device, max)) = backlight() else {
        return BacklightInfo::default();
    };
    let Some(raw) = read_number(&device.join("brightness")) else {
        return BacklightInfo::default();
    };
    BacklightInfo {
        available: true,
        percent: (raw as f64 / *max as f64).powf(1.0 / 2.2),
    }
}

async fn refresh_sensor(
    connection: &zbus::Connection,
    events: &calloop::channel::Sender<DbusEvent>,
) {
    let Some(has) = get_property::<bool>(
        connection,
        SENSOR,
        SENSOR_PATH,
        SENSOR_IFACE,
        "HasAccelerometer",
    )
    .await
    else {
        return;
    };
    if !has {
        return;
    }
    let Some(value) = get_property::<String>(
        connection,
        SENSOR,
        SENSOR_PATH,
        SENSOR_IFACE,
        "AccelerometerOrientation",
    )
    .await
    else {
        return;
    };
    let orientation = match value.as_str() {
        "normal" => nekoland_ipc::SensorOrientation::Normal,
        "bottom-up" => nekoland_ipc::SensorOrientation::BottomUp,
        "left-up" => nekoland_ipc::SensorOrientation::LeftUp,
        "right-up" => nekoland_ipc::SensorOrientation::RightUp,
        _ => nekoland_ipc::SensorOrientation::Undefined,
    };
    let _ = events.send(DbusEvent::System(SystemEvent::Orientation(orientation)));
}

async fn connect_wifi(
    connection: &zbus::Connection,
    ssid: &str,
    password: Option<&str>,
) -> zbus::Result<()> {
    let Some(device) = find_wireless_device(connection).await else {
        return Ok(());
    };
    let aps: Vec<OwnedObjectPath> = call(
        connection,
        NM,
        device.as_str(),
        NM_WIRELESS,
        "GetAllAccessPoints",
        &(),
    )
    .await?;
    let mut target = None;
    for ap in aps {
        let values = get_all(connection, NM, ap.as_str(), NM_AP).await?;
        let candidate = values
            .get("Ssid")
            .and_then(owned::<Vec<u8>>)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        if candidate.as_deref() == Some(ssid) {
            target = Some(ap);
            break;
        }
    }
    let Some(ap) = target else {
        return Ok(());
    };
    let proxy = Proxy::new(connection, NM, NM_PATH, NM_IFACE).await?;
    if let Some(password) = password {
        let mut connection_settings: HashMap<String, OwnedVariant> = HashMap::new();
        connection_settings.insert("id".to_owned(), variant(ssid.to_owned()));
        connection_settings.insert("type".to_owned(), variant("802-11-wireless".to_owned()));
        let mut wifi: HashMap<String, OwnedVariant> = HashMap::new();
        wifi.insert("ssid".to_owned(), variant(ssid.as_bytes().to_vec()));
        wifi.insert("key-mgmt".to_owned(), variant("wpa-psk".to_owned()));
        wifi.insert("psk".to_owned(), variant(password.to_owned()));
        let mut ipv4: HashMap<String, OwnedVariant> = HashMap::new();
        ipv4.insert("method".to_owned(), variant("auto".to_owned()));
        let mut ipv6: HashMap<String, OwnedVariant> = HashMap::new();
        ipv6.insert("method".to_owned(), variant("auto".to_owned()));
        let mut settings: HashMap<String, HashMap<String, OwnedVariant>> = HashMap::new();
        settings.insert("connection".to_owned(), connection_settings);
        settings.insert("802-11-wireless".to_owned(), wifi);
        settings.insert("ipv4".to_owned(), ipv4);
        settings.insert("ipv6".to_owned(), ipv6);
        let _: (OwnedObjectPath, OwnedObjectPath) = proxy
            .call(
                "AddAndActivateConnection",
                &(
                    settings,
                    device.clone(),
                    OwnedObjectPath::try_from("/").expect("static object path"),
                ),
            )
            .await?;
    } else {
        let _: OwnedObjectPath = proxy
            .call(
                "ActivateConnection",
                &(
                    OwnedObjectPath::try_from("/").expect("static object path"),
                    device,
                    ap,
                ),
            )
            .await?;
    }
    Ok(())
}

async fn find_wireless_device(connection: &zbus::Connection) -> Option<OwnedObjectPath> {
    let devices: Vec<OwnedObjectPath> = call(connection, NM, NM_PATH, NM_IFACE, "GetDevices", &())
        .await
        .ok()?;
    let mut candidates = Vec::new();
    for device in devices {
        let Ok(values) = get_all(connection, NM, device.as_str(), NM_DEVICE).await else {
            continue;
        };
        if values.get("DeviceType").and_then(owned::<u32>) != Some(2) {
            continue;
        }
        let managed = values
            .get("Managed")
            .and_then(owned::<bool>)
            .unwrap_or(false);
        if !managed {
            continue;
        }
        // Prefer the device that already carries an active connection. Several
        // Wi-Fi devices can exist (`ap0`, `wlan1`, ...) and the first one is not
        // necessarily the one that is actually associated.
        let state = values
            .get("State")
            .and_then(owned::<u32>)
            .unwrap_or_default();
        let active = get_all(connection, NM, device.as_str(), NM_WIRELESS)
            .await
            .ok()
            .and_then(|wireless| wireless.get("ActiveAccessPoint").cloned())
            .and_then(|active| owned::<OwnedObjectPath>(&active))
            .is_some_and(|path| path.as_str() != "/");
        candidates.push((active, state, device));
    }
    candidates
        .into_iter()
        .max_by_key(|(active, state, _)| (*active, *state))
        .map(|(_, _, device)| device)
}

async fn find_adapter(connection: &zbus::Connection) -> Option<String> {
    let objects = call::<HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>>(
        connection,
        BLUEZ,
        BLUEZ_OM,
        BLUEZ_OM_IFACE,
        "GetManagedObjects",
        &(),
    )
    .await
    .ok()?;
    objects.into_iter().find_map(|(path, interfaces)| {
        interfaces
            .contains_key(BLUEZ_ADAPTER)
            .then(|| path.to_string())
    })
}

async fn connect_bluetooth(connection: &zbus::Connection, address: &str) -> zbus::Result<()> {
    let objects = call::<HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>>(
        connection,
        BLUEZ,
        BLUEZ_OM,
        BLUEZ_OM_IFACE,
        "GetManagedObjects",
        &(),
    )
    .await?;
    let device = objects.into_iter().find_map(|(path, interfaces)| {
        interfaces
            .get(BLUEZ_DEVICE)
            .filter(|properties| {
                properties
                    .get("Address")
                    .and_then(owned::<String>)
                    .is_some_and(|candidate| candidate == address)
            })
            .map(|_| path)
    });
    let Some(device) = device else {
        return Ok(());
    };
    let proxy = Proxy::new(connection, BLUEZ, device.as_str(), BLUEZ_DEVICE).await?;
    let _: () = proxy.call("Connect", &()).await?;
    Ok(())
}

fn brightness_raw(max: u64, value: f32) -> u64 {
    let perceptual = f64::from(value.clamp(0.0, 1.0));
    ((max as f64 * perceptual.powf(2.2)).round() as u64).max(max.div_ceil(100))
}

async fn set_brightness(connection: &zbus::Connection, value: f32) -> zbus::Result<()> {
    let Some((device, max)) = backlight() else {
        return Ok(());
    };
    let name = device
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("backlight");
    let raw = brightness_raw(*max, value);
    let path = login_session_path(connection).await;
    if let Ok(proxy) = Proxy::new(connection, LOGIND, path.as_str(), LOGIND_SESSION_IFACE).await {
        let call: zbus::Result<()> = proxy
            .call("SetBrightness", &("backlight", name, raw as u32))
            .await;
        if call.is_ok() {
            return Ok(());
        }
    }
    std::fs::write(device.join("brightness"), raw.to_string()).map_err(|error| {
        zbus::Error::Failure(format!(
            "logind and sysfs could not set brightness: {error}"
        ))
    })
}

/// The login session to act on (09 §9). nekoland.service runs in the user
/// manager, outside the login session, so our PID does not identify it. Use
/// the already removed `XDG_SESSION_ID` only if logind still knows it; otherwise
/// find the current user's local display session on the configured seat, and
/// fall back to logind's `auto` path only for calls that tolerate that.
async fn login_session_path(connection: &zbus::Connection) -> String {
    let env_id = std::env::var("XDG_SESSION_ID").ok();
    if let Some(path) = xdg_session_path(connection, env_id.as_deref()).await {
        return path;
    }
    if let Some(path) = current_local_session_path(connection).await {
        return path;
    }
    LOGIND_AUTO_SESSION.to_owned()
}

async fn logind_session_id(connection: &zbus::Connection) -> zbus::Result<String> {
    let env_id = std::env::var("XDG_SESSION_ID").ok();
    logind_session_id_from(connection, env_id.as_deref()).await
}

async fn logind_session_id_from(
    connection: &zbus::Connection,
    env_id: Option<&str>,
) -> zbus::Result<String> {
    if let Some(id) = xdg_session_id(connection, env_id).await {
        return Ok(id);
    }
    if let Some(id) = current_local_session_id(connection).await {
        return Ok(id);
    }
    Err(zbus::Error::Failure(
        "logind has no session for this user".to_owned(),
    ))
}

async fn xdg_session_path(connection: &zbus::Connection, id: Option<&str>) -> Option<String> {
    let id = id.filter(|id| !id.is_empty())?;
    let path = match call::<OwnedObjectPath>(
        connection,
        LOGIND,
        LOGIND_PATH,
        LOGIND_MANAGER,
        "GetSession",
        &(id,),
    )
    .await
    {
        Ok(path) => path.as_str().to_owned(),
        Err(error) => {
            tracing::debug!(%error, id, "logind XDG_SESSION_ID is stale");
            return None;
        }
    };
    let seat: Option<(String, OwnedObjectPath)> =
        get_property(connection, LOGIND, &path, LOGIND_SESSION_IFACE, "Seat").await;
    let class: Option<String> =
        get_property(connection, LOGIND, &path, LOGIND_SESSION_IFACE, "Class").await;
    let remote: Option<bool> =
        get_property(connection, LOGIND, &path, LOGIND_SESSION_IFACE, "Remote").await;
    let seat = seat.as_ref().map(|(name, _)| name.as_str());
    if seat != Some(LOGIND_DISPLAY_SEAT)
        || class.as_deref() != Some("user")
        || remote != Some(false)
    {
        tracing::debug!(
            id,
            seat = seat.unwrap_or(""),
            class = class.as_deref().unwrap_or(""),
            remote = remote.unwrap_or(true),
            "logind XDG_SESSION_ID is not a local user session"
        );
        return None;
    }
    Some(path)
}

async fn xdg_session_id(connection: &zbus::Connection, id: Option<&str>) -> Option<String> {
    let id = id.filter(|id| !id.is_empty())?;
    xdg_session_path(connection, Some(id))
        .await
        .map(|_| id.to_owned())
}

async fn current_local_session_path(connection: &zbus::Connection) -> Option<String> {
    current_local_session(connection)
        .await
        .map(|(_, path)| path)
}

async fn current_local_session_id(connection: &zbus::Connection) -> Option<String> {
    current_local_session(connection).await.map(|(id, _)| id)
}

async fn current_local_session(connection: &zbus::Connection) -> Option<(String, String)> {
    let uid = rustix::process::getuid().as_raw();
    let sessions: Vec<(String, u32, String, String, OwnedObjectPath)> = call(
        connection,
        LOGIND,
        LOGIND_PATH,
        LOGIND_MANAGER,
        "ListSessions",
        &(),
    )
    .await
    .ok()?;
    let mut fallback = None;
    for (id, session_uid, _, seat, path) in sessions {
        if session_uid != uid || seat != LOGIND_DISPLAY_SEAT {
            continue;
        }
        let path = path.as_str();
        let class: Option<String> =
            get_property(connection, LOGIND, path, LOGIND_SESSION_IFACE, "Class").await;
        if class.as_deref() != Some("user") {
            continue;
        }
        let active: Option<bool> =
            get_property(connection, LOGIND, path, LOGIND_SESSION_IFACE, "Active").await;
        let candidate = (id, path.to_owned());
        if active == Some(true) {
            return Some(candidate);
        }
        fallback.get_or_insert(candidate);
    }
    fallback
}

async fn call_logind<T>(connection: &zbus::Connection, method: &str, body: &T) -> zbus::Result<()>
where
    T: serde::Serialize + zbus::DynamicType,
{
    let proxy = Proxy::new(connection, LOGIND, LOGIND_PATH, LOGIND_MANAGER).await?;
    let _: () = proxy.call(method, body).await?;
    Ok(())
}

async fn set_bool_property(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
    interface: &str,
    property: &str,
    value: bool,
) -> zbus::Result<()> {
    let proxy = Proxy::new(
        connection,
        destination,
        path,
        "org.freedesktop.DBus.Properties",
    )
    .await?;
    let _: () = proxy
        .call("Set", &(interface, property, Variant::Bool(value)))
        .await?;
    Ok(())
}

async fn get_all(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
    interface: &str,
) -> zbus::Result<HashMap<String, OwnedVariant>> {
    let proxy = Proxy::new(
        connection,
        destination,
        path,
        "org.freedesktop.DBus.Properties",
    )
    .await?;
    proxy.call("GetAll", &(interface,)).await
}

async fn get_property<T>(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
    interface: &str,
    property: &str,
) -> Option<T>
where
    T: TryFrom<OwnedVariant>,
{
    let proxy = Proxy::new(
        connection,
        destination,
        path,
        "org.freedesktop.DBus.Properties",
    )
    .await
    .ok()?;
    let value: OwnedVariant = proxy.call("Get", &(interface, property)).await.ok()?;
    T::try_from(value).ok()
}

async fn call<R>(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    body: &(impl serde::Serialize + zbus::Type),
) -> zbus::Result<R>
where
    R: serde::de::DeserializeOwned + zbus::Type,
{
    let proxy = Proxy::new(connection, destination, path, interface).await?;
    proxy.call(method, body).await
}

async fn run_wpctl(args: &[&str]) -> bool {
    run_command("wpctl", args, false)
        .await
        .is_some_and(|reply| reply.success)
}

async fn run_command(
    program: &'static str,
    args: &[&str],
    capture_stdout: bool,
) -> Option<CommandReply> {
    let (reply, response) = async_channel::bounded(1);
    let queue = COMMAND_QUEUE.get_or_init(|| {
        let (queue, jobs) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("system-command".to_owned())
            .spawn(move || command_worker(jobs));
        queue
    });
    queue
        .send(CommandJob {
            program,
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            capture_stdout,
            reply,
        })
        .ok()?;
    response.recv().await.ok()
}

fn command_worker(jobs: mpsc::Receiver<CommandJob>) {
    while let Ok(job) = jobs.recv() {
        let reply =
            command_with_timeout(job.program, &job.args, job.capture_stdout, COMMAND_TIMEOUT);
        let _ = job.reply.send_blocking(reply);
    }
}

fn command_with_timeout(
    program: &str,
    args: &[String],
    capture_stdout: bool,
    timeout: Duration,
) -> CommandReply {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(if capture_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return CommandReply {
            success: false,
            stdout: Vec::new(),
        };
    };
    let pid = rustix::process::Pid::from_raw(child.id() as i32);
    let stdout = child.stdout.take();
    let (stdout_tx, stdout_rx) = mpsc::channel();
    let stdout_reader = std::thread::Builder::new()
        .name("command-stdout".to_owned())
        .spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut stdout) = stdout {
                let _ = stdout.read_to_end(&mut bytes);
            }
            let _ = stdout_tx.send(bytes);
        });
    let (done_tx, done_rx) = mpsc::channel();
    let waiter = std::thread::Builder::new()
        .name("command-wait".to_owned())
        .spawn(move || {
            let status = child.wait();
            let _ = done_tx.send(status);
        });
    let success = match done_rx.recv_timeout(timeout) {
        Ok(status) => status.is_ok_and(|status| status.success()),
        Err(_) => {
            if let Some(pid) = pid {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            }
            false
        }
    };
    if let Ok(waiter) = waiter {
        let _ = waiter.join();
    }
    if let Ok(reader) = stdout_reader {
        let _ = reader.join();
    }
    let stdout = stdout_rx.recv().unwrap_or_default();
    CommandReply { success, stdout }
}

fn backlight() -> Option<&'static (PathBuf, u64)> {
    BACKLIGHT
        .get_or_init(|| {
            backlight_device().map(|device| {
                let max = read_number(&device.join("max_brightness"))
                    .unwrap_or(1)
                    .max(1);
                (device, max)
            })
        })
        .as_ref()
}

fn backlight_device() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("NEKOLAND_TEST_BACKLIGHT") {
        return backlight_path(Path::new(&path));
    }
    backlight_device_in(Path::new("/sys/class/backlight"))
}

fn backlight_path(path: &Path) -> Option<PathBuf> {
    path.is_dir().then(|| path.to_owned())
}

fn backlight_device_in(root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut best: Option<(u8, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = std::fs::read_to_string(path.join("type")).unwrap_or_default();
        let rank = match kind.trim() {
            "firmware" => 3,
            "platform" => 2,
            "raw" => 1,
            _ => 0,
        };
        if best.as_ref().is_none_or(|(current, _)| rank > *current) {
            best = Some((rank, path));
        }
    }
    best.map(|(_, path)| path)
}

fn read_number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn owned<T>(value: &OwnedVariant) -> Option<T>
where
    T: TryFrom<OwnedVariant>,
{
    T::try_from(value.try_clone().ok()?).ok()
}

fn variant<T>(value: T) -> OwnedVariant
where
    T: zbus::Type + serde::Serialize,
{
    zbus::as_variant::to_owned_variant(&value).expect("serializable D-Bus variant")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use std::{io::BufRead, io::BufReader, process::Command, process::Stdio};

    struct MockBus {
        bus: std::process::Child,
        mock: std::process::Child,
        address: String,
    }

    impl MockBus {
        fn start() -> std::io::Result<Self> {
            let mut bus = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let stdout = bus.stdout.take().ok_or(std::io::ErrorKind::Other)?;
            let address = BufReader::new(stdout)
                .lines()
                .next()
                .transpose()?
                .ok_or(std::io::ErrorKind::Other)?;
            let target = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join("target/debug");
            let mock_path = target.join("dbus-mock");
            if !mock_path.exists() {
                let status =
                    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
                        .args([
                            "build",
                            "-q",
                            "-p",
                            "nekoland-testclient",
                            "--bin",
                            "dbus-mock",
                        ])
                        .status()?;
                if !status.success() {
                    return Err(std::io::Error::other("failed to build dbus-mock"));
                }
            }
            let mut mock = Command::new(mock_path)
                .env("DBUS_SESSION_BUS_ADDRESS", &address)
                .env("DBUS_SYSTEM_BUS_ADDRESS", &address)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut ready = String::new();
            let stdout = mock.stdout.take().ok_or(std::io::ErrorKind::Other)?;
            BufReader::new(stdout).read_line(&mut ready)?;
            Ok(Self { bus, mock, address })
        }
    }

    impl Drop for MockBus {
        fn drop(&mut self) {
            let _ = self.mock.kill();
            let _ = self.mock.wait();
            let _ = self.bus.kill();
            let _ = self.bus.wait();
        }
    }

    #[test]
    fn wpctl_command_timeout_kills_the_child() {
        let started = Instant::now();
        let reply = command_with_timeout(
            "sh",
            &["-c".to_owned(), "sleep 5".to_owned()],
            false,
            Duration::from_millis(50),
        );
        assert!(!reply.success);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn backlight_device_prefers_firmware_over_platform_and_raw() {
        let root = tempfile::tempdir().unwrap();
        for (name, kind) in [
            ("raw", "raw"),
            ("platform", "platform"),
            ("firmware", "firmware"),
        ] {
            let device = root.path().join(name);
            std::fs::create_dir_all(&device).unwrap();
            std::fs::write(device.join("type"), kind).unwrap();
        }
        assert_eq!(
            backlight_device_in(root.path()).unwrap(),
            root.path().join("firmware")
        );
    }

    #[test]
    fn active_brightness_preserves_the_device_floor_and_perceptual_curve() {
        assert_eq!(brightness_raw(2047, 0.0), 21);
        assert_eq!(brightness_raw(2047, 0.75), 1087);
        assert_eq!(brightness_raw(2047, 1.0), 2047);
    }

    #[test]
    fn logout_uses_a_concrete_local_session_id() {
        let bus = MockBus::start().expect("private bus");
        let address: zbus::Address = bus.address.parse().expect("bus address");
        let connection = zbus::block_on(zbus::connection::Builder::address(address).build())
            .expect("system connection");
        zbus::block_on(async {
            assert!(xdg_session_path(&connection, Some("1")).await.is_some());
            let session_id = logind_session_id_from(&connection, Some("999"))
                .await
                .expect("session id");
            call_logind(&connection, "TerminateSession", &(session_id.as_str(),))
                .await
                .expect("logout");
        });
        let value: String = zbus::block_on(call(
            &connection,
            "net.nekoland.TestControl",
            "/net/nekoland/TestControl",
            "net.nekoland.TestControl",
            "TerminatedSession",
            &(),
        ))
        .expect("terminated session");
        assert_eq!(value, "1");
    }
}
