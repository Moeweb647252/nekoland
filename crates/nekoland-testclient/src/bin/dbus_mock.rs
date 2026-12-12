use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::{Connection, OwnedObjectPath, OwnedVariant, interface, object_server::SignalEmitter};

const UPOWER_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_DEVICE_PATH: &str = "/org/freedesktop/NetworkManager/Devices/2";
const NM_UNMANAGED_DEVICE_PATH: &str = "/org/freedesktop/NetworkManager/Devices/1";
const NM_AP_PATH: &str = "/org/freedesktop/NetworkManager/AccessPoint/1";
const SENSOR_PATH: &str = "/net/hadess/SensorProxy";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_AUTO_SESSION: &str = "/org/freedesktop/login1/session/auto";
const LOGIND_LOCAL_SESSION: &str = "/org/freedesktop/login1/session/_31";
const LOGIND_REMOTE_SESSION: &str = "/org/freedesktop/login1/session/_33";
const CONTROL_PATH: &str = "/net/nekoland/TestControl";
const FCITX_PATH: &str = "/controller";

type ImeInfo = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    bool,
    String,
    HashMap<String, OwnedVariant>,
);

#[derive(Debug)]
struct MockState {
    battery_present: bool,
    battery_percent: f64,
    battery_state: u32,
    wireless_enabled: bool,
    wifi_ssid: String,
    wifi_strength: u8,
    wifi_secured: bool,
    bluetooth_enabled: bool,
    bluetooth_connected: bool,
    orientation: String,
    accelerometer_claimed: bool,
    brightness: u32,
    suspended: bool,
    powered_off: bool,
    rebooted: bool,
    terminated_session: Option<String>,
    last_wifi_ssid: Option<String>,
    last_wifi_password: Option<String>,
    current_ime: String,
    last_set_ime: Option<String>,
    slow_scan_ms: u64,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            battery_present: true,
            battery_percent: 73.0,
            battery_state: 2,
            wireless_enabled: true,
            wifi_ssid: "Nekoland".to_owned(),
            wifi_strength: 74,
            wifi_secured: true,
            bluetooth_enabled: true,
            bluetooth_connected: false,
            orientation: "normal".to_owned(),
            accelerometer_claimed: false,
            brightness: 50,
            suspended: false,
            powered_off: false,
            rebooted: false,
            terminated_session: None,
            last_wifi_ssid: None,
            last_wifi_password: None,
            current_ime: "pinyin".to_owned(),
            last_set_ime: None,
            slow_scan_ms: 0,
        }
    }
}

#[derive(Clone)]
struct Shared(Arc<Mutex<MockState>>);

struct UPowerDevice(Shared);

#[interface(name = "org.freedesktop.UPower.Device")]
impl UPowerDevice {
    #[zbus(property)]
    fn is_present(&self) -> bool {
        self.0.0.lock().unwrap().battery_present
    }

    #[zbus(property)]
    fn percentage(&self) -> f64 {
        self.0.0.lock().unwrap().battery_percent
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.0.0.lock().unwrap().battery_state
    }

    #[zbus(property)]
    fn time_to_empty(&self) -> i64 {
        3600
    }

    #[zbus(property)]
    fn time_to_full(&self) -> i64 {
        0
    }

    #[zbus(property)]
    fn is_rechargeable(&self) -> bool {
        true
    }
}

struct NetworkManager(Shared);

#[interface(name = "org.freedesktop.NetworkManager")]
impl NetworkManager {
    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        self.0.0.lock().unwrap().wireless_enabled
    }

    #[zbus(property)]
    fn set_wireless_enabled(&mut self, value: bool) {
        self.0.0.lock().unwrap().wireless_enabled = value;
    }

    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(NM_AP_PATH).unwrap()
    }

    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![
            OwnedObjectPath::try_from(NM_UNMANAGED_DEVICE_PATH).unwrap(),
            OwnedObjectPath::try_from(NM_DEVICE_PATH).unwrap(),
        ]
    }

    async fn activate_connection(
        &self,
        _connection: OwnedObjectPath,
        _device: OwnedObjectPath,
        _specific_object: OwnedObjectPath,
    ) -> OwnedObjectPath {
        self.0.0.lock().unwrap().wifi_ssid = "Connected".to_owned();
        OwnedObjectPath::try_from(NM_AP_PATH).unwrap()
    }

    async fn add_and_activate_connection(
        &self,
        settings: HashMap<String, HashMap<String, OwnedVariant>>,
        _device: OwnedObjectPath,
        _specific_object: OwnedObjectPath,
    ) -> (OwnedObjectPath, OwnedObjectPath) {
        let ssid = settings
            .get("802-11-wireless")
            .and_then(|wifi| wifi.get("ssid"))
            .and_then(|ssid| ssid.try_clone().ok())
            .and_then(|ssid| <Vec<u8>>::try_from(ssid).ok())
            .map(|ssid| String::from_utf8_lossy(&ssid).into_owned());
        let password = settings
            .get("802-11-wireless")
            .and_then(|wifi| wifi.get("psk"))
            .and_then(|psk| psk.try_clone().ok())
            .and_then(|psk| String::try_from(psk).ok());
        {
            let mut state = self.0.0.lock().unwrap();
            state.last_wifi_ssid = ssid.clone();
            state.last_wifi_password = password;
            state.wifi_ssid = ssid.unwrap_or_else(|| "Connected".to_owned());
        }
        (
            OwnedObjectPath::try_from("/org/freedesktop/NetworkManager/Settings/1").unwrap(),
            OwnedObjectPath::try_from(NM_AP_PATH).unwrap(),
        )
    }
}

struct NetworkDevice;

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl NetworkDevice {
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn interface(&self) -> String {
        "wlan0".to_owned()
    }

    #[zbus(property)]
    fn managed(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        100
    }
}

struct UnmanagedNetworkDevice;

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl UnmanagedNetworkDevice {
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn interface(&self) -> String {
        "ap0".to_owned()
    }

    #[zbus(property)]
    fn managed(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        10
    }
}

struct NetworkWireless(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl NetworkWireless {
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(NM_AP_PATH).unwrap()
    }

    async fn request_scan(&self, _options: HashMap<String, OwnedVariant>) {
        let delay = self.0.0.lock().unwrap().slow_scan_ms;
        if delay > 0
            && let Some(runtime) = zruntime::SharedRuntime::running()
        {
            runtime.sleep(std::time::Duration::from_millis(delay)).await;
        }
    }

    fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
        vec![
            OwnedObjectPath::try_from(NM_AP_PATH).unwrap(),
            OwnedObjectPath::try_from("/org/freedesktop/NetworkManager/AccessPoint/2").unwrap(),
        ]
    }
}

struct AccessPoint(Shared, &'static str);

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl AccessPoint {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        if self.1.is_empty() {
            self.0.0.lock().unwrap().wifi_ssid.as_bytes().to_vec()
        } else {
            self.1.as_bytes().to_vec()
        }
    }

    #[zbus(property)]
    fn strength(&self) -> u8 {
        if self.1.is_empty() {
            self.0.0.lock().unwrap().wifi_strength
        } else {
            42
        }
    }

    #[zbus(property)]
    fn flags(&self) -> u32 {
        if self.0.0.lock().unwrap().wifi_secured {
            1
        } else {
            0
        }
    }
}

struct BluetoothManager(Shared);

#[interface(name = "org.freedesktop.DBus.ObjectManager")]
impl BluetoothManager {
    fn get_managed_objects(
        &self,
    ) -> HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>> {
        let enabled = self.0.0.lock().unwrap().bluetooth_enabled;
        let connected = self.0.0.lock().unwrap().bluetooth_connected;
        let mut properties = HashMap::new();
        properties.insert(
            "Powered".to_owned(),
            OwnedVariant::try_from(zbus::Variant::Bool(enabled)).unwrap(),
        );
        properties.insert(
            "Address".to_owned(),
            OwnedVariant::try_from(zbus::Variant::Str("00:11:22:33:44:55".into())).unwrap(),
        );
        let mut interfaces = HashMap::new();
        interfaces.insert("org.bluez.Adapter1".to_owned(), properties);
        let mut device_properties = HashMap::new();
        device_properties.insert(
            "Address".to_owned(),
            OwnedVariant::try_from(zbus::Variant::Str("AA:BB:CC:DD:EE:FF".into())).unwrap(),
        );
        device_properties.insert(
            "Alias".to_owned(),
            OwnedVariant::try_from(zbus::Variant::Str("Neko Headset".into())).unwrap(),
        );
        device_properties.insert(
            "Connected".to_owned(),
            OwnedVariant::try_from(zbus::Variant::Bool(connected)).unwrap(),
        );
        let mut device_interfaces = HashMap::new();
        device_interfaces.insert("org.bluez.Device1".to_owned(), device_properties);
        let mut objects = HashMap::new();
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0").unwrap(),
            interfaces,
        );
        objects.insert(
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF").unwrap(),
            device_interfaces,
        );
        objects
    }
}

struct BluetoothAdapter(Shared);

#[interface(name = "org.bluez.Adapter1")]
impl BluetoothAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.0.0.lock().unwrap().bluetooth_enabled
    }

    #[zbus(property)]
    fn set_powered(&mut self, value: bool) {
        self.0.0.lock().unwrap().bluetooth_enabled = value;
    }
}

struct BluetoothDevice(Shared);

#[interface(name = "org.bluez.Device1")]
impl BluetoothDevice {
    #[zbus(property)]
    fn address(&self) -> String {
        "AA:BB:CC:DD:EE:FF".to_owned()
    }

    #[zbus(property)]
    fn alias(&self) -> String {
        "Neko Headset".to_owned()
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.0.0.lock().unwrap().bluetooth_connected
    }

    async fn connect(&self) {
        self.0.0.lock().unwrap().bluetooth_connected = true;
    }
}

struct SensorProxy(Shared);

#[interface(name = "net.hadess.SensorProxy")]
impl SensorProxy {
    #[zbus(property)]
    fn has_accelerometer(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn accelerometer_orientation(&self) -> String {
        self.0.0.lock().unwrap().orientation.clone()
    }

    fn claim_accelerometer(&self) {
        self.0.0.lock().unwrap().accelerometer_claimed = true;
    }

    fn release_accelerometer(&self) {
        self.0.0.lock().unwrap().accelerometer_claimed = false;
    }
}

struct LoginManager(Shared);

#[interface(name = "org.freedesktop.login1.Manager")]
impl LoginManager {
    #[zbus(name = "GetSession")]
    async fn get_session(&self, id: &str) -> zbus::fdo::Result<OwnedObjectPath> {
        if id == "1" {
            return Ok(OwnedObjectPath::try_from(LOGIND_LOCAL_SESSION).unwrap());
        }
        Err(zbus::fdo::Error::UnknownObject(
            "unknown session".to_owned(),
        ))
    }

    #[zbus(name = "ListSessions")]
    async fn list_sessions(&self) -> Vec<(String, u32, String, String, OwnedObjectPath)> {
        vec![
            (
                "1".to_owned(),
                unsafe { libc::getuid() },
                "misaka".to_owned(),
                "seat0".to_owned(),
                OwnedObjectPath::try_from(LOGIND_LOCAL_SESSION).unwrap(),
            ),
            (
                "3".to_owned(),
                1000,
                "misaka".to_owned(),
                String::new(),
                OwnedObjectPath::try_from(LOGIND_REMOTE_SESSION).unwrap(),
            ),
        ]
    }

    #[zbus(name = "TerminateSession")]
    async fn terminate_session(&self, id: String) {
        self.0.0.lock().unwrap().terminated_session = Some(id);
    }

    async fn suspend(&self, _interactive: bool) {
        self.0.0.lock().unwrap().suspended = true;
    }

    async fn power_off(&self, _interactive: bool) {
        self.0.0.lock().unwrap().powered_off = true;
    }

    async fn reboot(&self, _interactive: bool) {
        self.0.0.lock().unwrap().rebooted = true;
    }
}

struct LoginSession(Shared);

#[interface(name = "org.freedesktop.login1.Session")]
impl LoginSession {
    #[zbus(property)]
    fn seat(&self) -> (String, OwnedObjectPath) {
        (
            "seat0".to_owned(),
            OwnedObjectPath::try_from("/org/freedesktop/login1/seat/seat0").unwrap(),
        )
    }

    #[zbus(property)]
    fn class(&self) -> String {
        "user".to_owned()
    }

    #[zbus(property)]
    fn remote(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn active(&self) -> bool {
        true
    }

    async fn set_brightness(&self, _subsystem: String, _name: String, brightness: u32) {
        self.0.0.lock().unwrap().brightness = brightness;
    }
}

struct FcitxController(Shared);

#[interface(name = "org.fcitx.Fcitx.Controller1")]
impl FcitxController {
    #[zbus(name = "FullInputMethodGroupInfo")]
    fn full_input_method_group_info(
        &self,
        _group: String,
    ) -> (
        String,
        String,
        String,
        HashMap<String, OwnedVariant>,
        Vec<ImeInfo>,
    ) {
        let entries = vec![
            (
                "pinyin".to_owned(),
                "拼音".to_owned(),
                "拼音".to_owned(),
                String::new(),
                "中".to_owned(),
                "zh_CN".to_owned(),
                "fcitx".to_owned(),
                true,
                String::new(),
                HashMap::new(),
            ),
            (
                "keyboard-us".to_owned(),
                "英语（美国）".to_owned(),
                "English (US)".to_owned(),
                String::new(),
                "英".to_owned(),
                "en_US".to_owned(),
                "fcitx".to_owned(),
                true,
                String::new(),
                HashMap::new(),
            ),
        ];
        (
            String::new(),
            "默认".to_owned(),
            "Default".to_owned(),
            HashMap::new(),
            entries,
        )
    }

    #[zbus(name = "CurrentInputMethod")]
    fn current_input_method(&self) -> String {
        self.0.0.lock().unwrap().current_ime.clone()
    }

    #[zbus(name = "SetCurrentIM")]
    fn set_current_im(&self, name: String) {
        let mut state = self.0.0.lock().unwrap();
        state.current_ime = name.clone();
        state.last_set_ime = Some(name);
    }
}

struct Control(Shared);

#[interface(name = "net.nekoland.TestControl")]
impl Control {
    async fn set_slow_scan(&self, milliseconds: u64) {
        self.0.0.lock().unwrap().slow_scan_ms = milliseconds;
    }

    async fn emit_noise(&self, count: u32) {
        let Ok(connection) = Connection::session().await else {
            return;
        };
        for _ in 0..count {
            let _: zbus::Result<()> = connection
                .emit_signal(
                    None::<&str>,
                    "/net/nekoland/Noise",
                    "org.freedesktop.DBus.Properties",
                    "PropertiesChanged",
                    &(
                        "org.example.Unrelated",
                        HashMap::<String, OwnedVariant>::new(),
                        Vec::<String>::new(),
                    ),
                )
                .await;
        }
    }

    async fn set_battery(
        &self,
        percent: f64,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.0.0.lock().unwrap().battery_percent = percent;
        emit_properties(
            connection,
            emitter,
            UPOWER_PATH,
            "org.freedesktop.UPower.Device",
        )
        .await;
    }

    async fn set_battery_status(
        &self,
        present: bool,
        state: u32,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        {
            let mut mock = self.0.0.lock().unwrap();
            mock.battery_present = present;
            mock.battery_state = state;
        }
        emit_properties(
            connection,
            emitter,
            UPOWER_PATH,
            "org.freedesktop.UPower.Device",
        )
        .await;
    }

    async fn set_wifi_enabled(
        &self,
        enabled: bool,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.0.0.lock().unwrap().wireless_enabled = enabled;
        emit_properties(
            connection,
            emitter,
            NM_PATH,
            "org.freedesktop.NetworkManager",
        )
        .await;
    }

    async fn set_wifi_connected(
        &self,
        ssid: String,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        {
            let mut state = self.0.0.lock().unwrap();
            state.wifi_ssid = ssid;
            state.wifi_strength = 81;
        }
        emit_properties(
            connection,
            emitter,
            NM_AP_PATH,
            "org.freedesktop.NetworkManager.AccessPoint",
        )
        .await;
    }

    async fn set_bluetooth(
        &self,
        enabled: bool,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.0.0.lock().unwrap().bluetooth_enabled = enabled;
        emit_properties(connection, emitter, "/org/bluez/hci0", "org.bluez.Adapter1").await;
    }

    async fn set_bluetooth_connected(
        &self,
        connected: bool,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.0.0.lock().unwrap().bluetooth_connected = connected;
        emit_properties(
            connection,
            emitter,
            "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF",
            "org.bluez.Device1",
        )
        .await;
    }

    async fn set_orientation(
        &self,
        orientation: String,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.0.0.lock().unwrap().orientation = orientation;
        emit_properties(connection, emitter, SENSOR_PATH, "net.hadess.SensorProxy").await;
    }

    async fn emit_prepare_for_sleep(
        &self,
        sleeping: bool,
        #[zbus(connection)] connection: &Connection,
    ) {
        let _: zbus::Result<()> = connection
            .emit_signal(
                None::<&str>,
                LOGIND_PATH,
                "org.freedesktop.login1.Manager",
                "PrepareForSleep",
                &(sleeping,),
            )
            .await;
    }

    fn brightness(&self) -> u32 {
        self.0.0.lock().unwrap().brightness
    }

    fn suspended(&self) -> bool {
        self.0.0.lock().unwrap().suspended
    }

    fn powered_off(&self) -> bool {
        self.0.0.lock().unwrap().powered_off
    }

    fn rebooted(&self) -> bool {
        self.0.0.lock().unwrap().rebooted
    }

    fn terminated_session(&self) -> String {
        self.0
            .0
            .lock()
            .unwrap()
            .terminated_session
            .clone()
            .unwrap_or_default()
    }

    fn accelerometer_claimed(&self) -> bool {
        self.0.0.lock().unwrap().accelerometer_claimed
    }

    fn wifi_ssid(&self) -> String {
        self.0
            .0
            .lock()
            .unwrap()
            .last_wifi_ssid
            .clone()
            .unwrap_or_default()
    }

    fn wifi_password(&self) -> String {
        self.0
            .0
            .lock()
            .unwrap()
            .last_wifi_password
            .clone()
            .unwrap_or_default()
    }

    fn current_ime(&self) -> String {
        self.0.0.lock().unwrap().current_ime.clone()
    }

    fn last_set_ime(&self) -> String {
        self.0
            .0
            .lock()
            .unwrap()
            .last_set_ime
            .clone()
            .unwrap_or_default()
    }
}

async fn emit_properties(
    connection: &Connection,
    emitter: SignalEmitter<'_>,
    path: &str,
    interface: &str,
) {
    let _ = connection;
    let _ = emitter;
    let _: zbus::Result<()> = connection
        .emit_signal(
            None::<&str>,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(
                interface,
                HashMap::<String, OwnedVariant>::new(),
                Vec::<String>::new(),
            ),
        )
        .await;
}

fn main() -> anyhow::Result<()> {
    zbus::block_on(async {
        let shared = Shared(Arc::new(Mutex::new(MockState::default())));
        let connection = zbus::connection::Builder::session()
            .serve_at(UPOWER_PATH, UPowerDevice(shared.clone()))
            .serve_at(NM_PATH, NetworkManager(shared.clone()))
            .serve_at(NM_DEVICE_PATH, NetworkDevice)
            .serve_at(NM_UNMANAGED_DEVICE_PATH, UnmanagedNetworkDevice)
            .serve_at(NM_DEVICE_PATH, NetworkWireless(shared.clone()))
            .serve_at(NM_AP_PATH, AccessPoint(shared.clone(), ""))
            .serve_at(
                "/org/freedesktop/NetworkManager/AccessPoint/2",
                AccessPoint(shared.clone(), "Other"),
            )
            .serve_at("/", BluetoothManager(shared.clone()))
            .serve_at("/org/bluez/hci0", BluetoothAdapter(shared.clone()))
            .serve_at(
                "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF",
                BluetoothDevice(shared.clone()),
            )
            .serve_at(SENSOR_PATH, SensorProxy(shared.clone()))
            .serve_at(LOGIND_PATH, LoginManager(shared.clone()))
            .serve_at(LOGIND_AUTO_SESSION, LoginSession(shared.clone()))
            .serve_at(LOGIND_LOCAL_SESSION, LoginSession(shared.clone()))
            .serve_at(FCITX_PATH, FcitxController(shared.clone()))
            .serve_at(CONTROL_PATH, Control(shared))
            .build()
            .await?;
        for name in [
            "org.freedesktop.UPower",
            "org.freedesktop.NetworkManager",
            "org.bluez",
            "net.hadess.SensorProxy",
            "org.freedesktop.login1",
            "org.fcitx.Fcitx5",
            "net.nekoland.TestControl",
        ] {
            connection.request_name(name).await?;
        }
        println!("ready");
        use std::io::Write;
        std::io::stdout().flush()?;
        std::future::pending::<()>().await;
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(())
}
