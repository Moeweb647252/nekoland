//! D-Bus integration on one dedicated thread (01 §1).
//!
//! zbus 6 defaults to its own zruntime. We keep both buses on one named thread
//! and hand results to the main loop through a calloop channel.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use smithay::reexports::calloop;
use zbus::{
    OwnedVariant,
    fdo::{DBusProxy, RequestNameFlags, RequestNameReply},
    names::BusName,
    proxy::Proxy,
    runtime::traits::TaskHandle,
};

use crate::state::Nekoland;
use nekoland_shell::{
    osk::ImeEntry,
    system::{BacklightInfo, BatteryInfo, BluetoothInfo, NetworkInfo, VolumeInfo},
};

pub const FCITX_SERVICE: &str = "org.fcitx.Fcitx5";
pub const FCITX_VIRTUAL_KEYBOARD: &str = "org.fcitx.Fcitx5.VirtualKeyboard";
pub const FCITX_VIRTUAL_KEYBOARD_PATH: &str = "/org/fcitx/virtualkeyboard/impanel";
pub const FCITX_VIRTUAL_KEYBOARD_INTERFACE: &str = "org.fcitx.Fcitx5.VirtualKeyboard1";
pub const FCITX_BACKEND_SERVICE: &str = "org.fcitx.Fcitx5.VirtualKeyboardBackend";
pub const FCITX_BACKEND_PATH: &str = "/virtualkeyboard";
pub const FCITX_BACKEND_INTERFACE: &str = "org.fcitx.Fcitx5.VirtualKeyboardBackend1";
pub const FCITX_VIRTUAL_KEYBOARD_CONTROL_PATH: &str = "/virtualkeyboard";
pub const FCITX_VIRTUAL_KEYBOARD_CONTROL_INTERFACE: &str = "org.fcitx.Fcitx.VirtualKeyboard1";
pub const FCITX_CONTROLLER_PATH: &str = "/controller";
pub const FCITX_CONTROLLER_INTERFACE: &str = "org.fcitx.Fcitx.Controller1";
pub const NOTIFICATIONS_SERVICE: &str = "org.freedesktop.Notifications";
pub const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
pub const NOTIFICATIONS_INTERFACE: &str = "org.freedesktop.Notifications";

#[derive(Debug, Clone)]
pub struct NotificationData {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub urgency: u8,
    pub actions: Vec<String>,
    pub expire_timeout: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FcitxRequest {
    ProcessKey {
        keyval: u32,
        keycode: u32,
        state: u32,
        is_release: bool,
        time: u32,
    },
    SelectCandidate(i32),
    PreviousPage,
    NextPage,
    Toggle,
    SetVirtualKeyboardVisible(bool),
    RefreshInputMethods,
    SetInputMethod(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FcitxEvent {
    Online(bool),
    ServiceOwned(bool),
    ShowRequested,
    HideRequested,
    PreeditText(String),
    PreeditCaret(i32),
    Candidates {
        items: Vec<String>,
        has_previous: bool,
        has_next: bool,
        page: i32,
        selected: i32,
    },
    Activated(String),
    Deactivated(String),
    ListChanged,
    InputMethods {
        entries: Vec<ImeEntry>,
        current: String,
    },
}

#[derive(Debug, Clone)]
pub enum DbusRequest {
    Fcitx(FcitxRequest),
    System(SystemRequest),
    NotificationClose { id: u32, reason: u32 },
    NotificationAction { id: u32, action: String },
}

impl DbusRequest {
    fn session_request(&self) -> Option<SessionRequest> {
        match self {
            DbusRequest::Fcitx(request) => Some(SessionRequest::Fcitx(request.clone())),
            DbusRequest::NotificationClose { id, reason } => {
                Some(SessionRequest::NotificationClose {
                    id: *id,
                    reason: *reason,
                })
            }
            DbusRequest::NotificationAction { id, action } => {
                Some(SessionRequest::NotificationAction {
                    id: *id,
                    action: action.clone(),
                })
            }
            DbusRequest::System(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
enum SessionRequest {
    Fcitx(FcitxRequest),
    NotificationClose { id: u32, reason: u32 },
    NotificationAction { id: u32, action: String },
}

#[derive(Debug, Clone)]
pub enum SystemRequest {
    SetWifi(bool),
    SetBluetooth(bool),
    ToggleMute,
    ScanWifi,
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
    RefreshVolume,
    RefreshBatteryEstimate,
    RefreshNetwork,
    ClaimAccelerometer(bool),
    SetStatusSubscriptions(bool),
    SetWifiListVisible(bool),
}

#[derive(Debug, Clone)]
pub enum DbusEvent {
    Fcitx(FcitxEvent),
    System(SystemEvent),
    Notification(NotificationData),
    NotificationClosed { id: u32, reason: u32 },
}

#[derive(Debug, Clone)]
pub enum SystemEvent {
    Battery(BatteryInfo),
    Network(NetworkInfo),
    Bluetooth(BluetoothInfo),
    Volume(VolumeInfo),
    Backlight(BacklightInfo),
    Orientation(nekoland_ipc::SensorOrientation),
    PrepareForSleep(bool),
}

struct FcitxService {
    events: calloop::channel::Sender<DbusEvent>,
}

struct NotificationsService {
    events: calloop::channel::Sender<DbusEvent>,
    next_id: Arc<AtomicU32>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl NotificationsService {
    #[zbus(name = "GetCapabilities")]
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".to_owned(),
            "actions".to_owned(),
            "persistence".to_owned(),
        ]
    }

    #[allow(clippy::too_many_arguments)]
    #[zbus(name = "Notify")]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id == 0 {
            self.next_id.fetch_add(1, Ordering::Relaxed).max(1)
        } else {
            replaces_id
        };
        let urgency = hints
            .get("urgency")
            .and_then(|value| {
                u8::try_from(value)
                    .ok()
                    .or_else(|| u32::try_from(value).ok().map(|value| value.min(2) as u8))
                    .or_else(|| {
                        i32::try_from(value)
                            .ok()
                            .map(|value| value.clamp(0, 2) as u8)
                    })
            })
            .unwrap_or(1);
        let _ = self.events.send(DbusEvent::Notification(NotificationData {
            id,
            app_name,
            summary,
            body,
            urgency,
            actions,
            expire_timeout,
        }));
        id
    }

    #[zbus(name = "CloseNotification")]
    async fn close_notification(&self, id: u32, #[zbus(connection)] connection: &zbus::Connection) {
        let _ = self
            .events
            .send(DbusEvent::NotificationClosed { id, reason: 3 });
        emit_notification_closed(connection, id, 3).await;
    }

    #[zbus(name = "GetServerInformation")]
    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "nekoland".to_owned(),
            "nekoland".to_owned(),
            "0.1".to_owned(),
            "1.2".to_owned(),
        )
    }
}

impl FcitxService {
    fn send(&self, event: FcitxEvent) {
        let _ = self.events.send(DbusEvent::Fcitx(event));
    }
}

#[zbus::interface(name = "org.fcitx.Fcitx5.VirtualKeyboard1")]
impl FcitxService {
    #[zbus(name = "ShowVirtualKeyboard")]
    async fn show_virtual_keyboard(&self) {
        self.send(FcitxEvent::ShowRequested);
    }

    #[zbus(name = "HideVirtualKeyboard")]
    async fn hide_virtual_keyboard(&self) {
        self.send(FcitxEvent::HideRequested);
    }

    #[zbus(name = "UpdatePreeditArea")]
    async fn update_preedit_area(&self, text: String) {
        self.send(FcitxEvent::PreeditText(text));
    }

    #[zbus(name = "UpdatePreeditCaret")]
    async fn update_preedit_caret(&self, caret: i32) {
        self.send(FcitxEvent::PreeditCaret(caret));
    }

    #[zbus(name = "UpdateCandidateArea")]
    async fn update_candidate_area(
        &self,
        items: Vec<String>,
        has_previous: bool,
        has_next: bool,
        page: i32,
        selected: i32,
    ) {
        self.send(FcitxEvent::Candidates {
            items,
            has_previous,
            has_next,
            page,
            selected,
        });
    }

    #[zbus(name = "NotifyIMActivated")]
    async fn notify_im_activated(&self, name: String) {
        self.send(FcitxEvent::Activated(name));
    }

    #[zbus(name = "NotifyIMDeactivated")]
    async fn notify_im_deactivated(&self, name: String) {
        self.send(FcitxEvent::Deactivated(name));
    }

    #[zbus(name = "NotifyIMListChanged")]
    async fn notify_im_list_changed(&self) {
        self.send(FcitxEvent::ListChanged);
    }
}

pub fn start(state: &mut Nekoland) -> anyhow::Result<()> {
    let (request_tx, request_rx) = async_channel::unbounded::<DbusRequest>();
    let (event_tx, event_rx) = calloop::channel::channel::<DbusEvent>();
    let (session_tx, session_rx) = async_channel::unbounded::<SessionRequest>();
    let (system_tx, system_rx) = async_channel::unbounded::<DbusRequest>();
    std::thread::Builder::new()
        .name("dbus".to_owned())
        .spawn(move || {
            zbus::block_on(async move {
                let session_events = event_tx.clone();
                let session_task = async {
                    run_session(session_rx, session_events).await;
                };
                let system_task = run_system(system_rx, event_tx);
                let router = async {
                    while let Ok(request) = request_rx.recv().await {
                        if let Some(session) = request.session_request() {
                            let _ = session_tx.send(session).await;
                        } else {
                            let _ = system_tx.send(request).await;
                        }
                    }
                };
                futures_util::future::join3(session_task, system_task, router).await;
            });
        })?;
    state.services.dbus = Some(request_tx);
    state
        .lh
        .insert_source(event_rx, |event, _, state: &mut Nekoland| {
            let calloop::channel::Event::Msg(event) = event else {
                return;
            };
            crate::bridge::handle_dbus_event(state, event);
        })
        .map_err(|error| anyhow::anyhow!("failed to install D-Bus channel: {error:?}"))?;
    Ok(())
}

pub fn send(state: &Nekoland, request: DbusRequest) {
    if let Some(sender) = &state.services.dbus {
        let _ = sender.try_send(request);
    }
}

async fn run_session(
    requests: async_channel::Receiver<SessionRequest>,
    events: calloop::channel::Sender<DbusEvent>,
) {
    let session = match build_session(&events).await {
        Ok(connection) => Some(connection),
        Err(error) => {
            tracing::debug!(%error, "session D-Bus unavailable");
            None
        }
    };
    while let Ok(request) = requests.recv().await {
        match request {
            SessionRequest::Fcitx(request) => {
                if let Some(connection) = &session
                    && let Err(error) = handle_fcitx_request(connection, request, &events).await
                {
                    tracing::debug!(%error, "fcitx D-Bus request failed");
                }
            }
            SessionRequest::NotificationClose { id, reason } => {
                if let Some(connection) = &session {
                    emit_notification_closed(connection, id, reason).await;
                }
            }
            SessionRequest::NotificationAction { id, action } => {
                if let Some(connection) = &session {
                    let _: zbus::Result<()> = connection
                        .emit_signal(
                            None::<&str>,
                            NOTIFICATIONS_PATH,
                            NOTIFICATIONS_INTERFACE,
                            "ActionInvoked",
                            &(id, action),
                        )
                        .await;
                }
            }
        }
    }
}

async fn run_system(
    requests: async_channel::Receiver<DbusRequest>,
    events: calloop::channel::Sender<DbusEvent>,
) {
    let mut cache = crate::dbus_system::StatusCache::default();
    let mut signal_state = crate::dbus_system::SystemSignalState::default();
    let system = match build_system(&events).await {
        Ok(connection) => Some(connection),
        Err(error) => {
            tracing::debug!(%error, "system D-Bus unavailable");
            None
        }
    };
    let mut status_stream = match &system {
        Some(connection) => crate::dbus_system::status_signal_stream(connection).await,
        None => None,
    };
    crate::dbus_system::refresh_status_services(system.as_ref(), &events, &mut cache).await;
    loop {
        let deadline = crate::dbus_system::network_refresh_deadline(&signal_state);
        let incoming = next_system_incoming(&requests, &mut status_stream, deadline).await;
        let SystemIncoming::Request(request) = &incoming else {
            match incoming {
                SystemIncoming::Signal(message) => {
                    if let Some(connection) = &system {
                        crate::dbus_system::handle_status_signal(
                            connection,
                            message,
                            &events,
                            &mut cache,
                            &mut signal_state,
                        )
                        .await;
                    }
                }
                SystemIncoming::SignalClosed => status_stream = None,
                SystemIncoming::NetworkRefresh => {
                    if let Some(connection) = &system {
                        crate::dbus_system::flush_network_refresh(
                            connection,
                            &events,
                            &mut cache,
                            &mut signal_state,
                        )
                        .await;
                    }
                }
                SystemIncoming::RequestClosed => break,
                SystemIncoming::Request(_) => unreachable!(),
            }
            continue;
        };
        let DbusRequest::System(request) = request.clone() else {
            continue;
        };
        if let SystemRequest::RefreshBatteryEstimate = request {
            crate::dbus_system::refresh_battery_estimate(system.as_ref(), &events, &mut cache)
                .await;
            continue;
        }
        if let SystemRequest::SetStatusSubscriptions(enabled) = request {
            if enabled && status_stream.is_none() {
                if let Some(connection) = &system {
                    status_stream = crate::dbus_system::status_signal_stream(connection).await;
                }
                crate::dbus_system::refresh_status_services(system.as_ref(), &events, &mut cache)
                    .await;
            } else if !enabled {
                // Drop removes the match rules (zbus queues their removal).
                status_stream = None;
            }
            continue;
        }
        if let Some(connection) = &system
            && let Err(error) = crate::dbus_system::handle_system_request(
                connection,
                request,
                &events,
                &mut cache,
                &mut signal_state,
            )
            .await
        {
            tracing::debug!(%error, "system D-Bus request failed");
        }
    }
}

enum SystemIncoming {
    Request(DbusRequest),
    Signal(zbus::Message),
    SignalClosed,
    NetworkRefresh,
    RequestClosed,
}

async fn next_system_incoming(
    requests: &async_channel::Receiver<DbusRequest>,
    status_stream: &mut Option<futures_util::stream::BoxStream<'static, zbus::Message>>,
    network_refresh_at: Option<Instant>,
) -> SystemIncoming {
    use futures_util::future::{BoxFuture, FutureExt, select_all};

    let mut incoming: Vec<BoxFuture<'_, SystemIncoming>> = Vec::new();
    incoming.push(
        async {
            match requests.recv().await {
                Ok(request) => SystemIncoming::Request(request),
                Err(_) => SystemIncoming::RequestClosed,
            }
        }
        .boxed(),
    );
    if let Some(stream) = status_stream.as_mut() {
        incoming.push(
            async {
                match stream.next().await {
                    Some(message) => SystemIncoming::Signal(message),
                    None => SystemIncoming::SignalClosed,
                }
            }
            .boxed(),
        );
    }
    if let Some(deadline) = network_refresh_at {
        incoming.push(
            async move {
                let runtime =
                    zruntime::SharedRuntime::running().expect("system D-Bus task runs on zruntime");
                runtime
                    .sleep(deadline.saturating_duration_since(Instant::now()))
                    .await;
                SystemIncoming::NetworkRefresh
            }
            .boxed(),
        );
    }
    select_all(incoming).await.0
}

async fn build_system(
    events: &calloop::channel::Sender<DbusEvent>,
) -> zbus::Result<zbus::Connection> {
    let connection = zbus::connection::Builder::system().build().await?;
    crate::dbus_system::start(connection.clone(), events.clone()).await;
    Ok(connection)
}

async fn build_session(
    events: &calloop::channel::Sender<DbusEvent>,
) -> zbus::Result<zbus::Connection> {
    let service = FcitxService {
        events: events.clone(),
    };
    let notifications = NotificationsService {
        events: events.clone(),
        next_id: Arc::new(AtomicU32::new(1)),
    };
    let connection = zbus::connection::Builder::session()
        .serve_at(FCITX_VIRTUAL_KEYBOARD_PATH, service)
        .serve_at(NOTIFICATIONS_PATH, notifications)
        .build()
        .await?;
    let owned = match connection
        .request_name_with_flags(FCITX_VIRTUAL_KEYBOARD, RequestNameFlags::DO_NOT_QUEUE)
        .await
    {
        Ok(reply) => reply == RequestNameReply::PrimaryOwner,
        Err(error) => {
            tracing::warn!(%error, "failed to request {FCITX_VIRTUAL_KEYBOARD}");
            false
        }
    };
    let _ = events.send(DbusEvent::Fcitx(FcitxEvent::ServiceOwned(owned)));
    if !owned {
        tracing::warn!("org.fcitx.Fcitx5.VirtualKeyboard is already owned");
    }
    let notification_owned = match connection
        .request_name_with_flags(NOTIFICATIONS_SERVICE, RequestNameFlags::DO_NOT_QUEUE)
        .await
    {
        Ok(reply) => reply == RequestNameReply::PrimaryOwner,
        Err(error) => {
            tracing::warn!(%error, "failed to request {NOTIFICATIONS_SERVICE}");
            false
        }
    };
    if !notification_owned {
        tracing::warn!("{NOTIFICATIONS_SERVICE} is already owned");
    }
    watch_fcitx(connection.clone(), events.clone());
    Ok(connection)
}

async fn emit_notification_closed(connection: &zbus::Connection, id: u32, reason: u32) {
    let _: zbus::Result<()> = connection
        .emit_signal(
            None::<&str>,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS_INTERFACE,
            "NotificationClosed",
            &(id, reason),
        )
        .await;
}

fn watch_fcitx(connection: zbus::Connection, events: calloop::channel::Sender<DbusEvent>) {
    let task = connection.clone().spawn("fcitx-name-watch", async move {
        let Ok(proxy) = DBusProxy::new(&connection).await else {
            return;
        };
        let name = match BusName::try_from(FCITX_SERVICE) {
            Ok(name) => name,
            Err(_) => return,
        };
        let initial = proxy.name_has_owner(name).await.unwrap_or(false);
        let _ = events.send(DbusEvent::Fcitx(FcitxEvent::Online(initial)));
        let Ok(mut stream) = proxy.receive_name_owner_changed().await else {
            return;
        };
        while let Some(signal) = stream.next().await {
            let Ok(args) = signal.args() else {
                continue;
            };
            if args.name().as_str() != FCITX_SERVICE {
                continue;
            }
            let online = !args.new_owner().is_none();
            let _ = events.send(DbusEvent::Fcitx(FcitxEvent::Online(online)));
        }
    });
    task.detach();
}

async fn handle_fcitx_request(
    connection: &zbus::Connection,
    request: FcitxRequest,
    events: &calloop::channel::Sender<DbusEvent>,
) -> zbus::Result<()> {
    match request {
        FcitxRequest::ProcessKey {
            keyval,
            keycode,
            state,
            is_release,
            time,
        } => {
            let proxy = Proxy::new(
                connection,
                FCITX_BACKEND_SERVICE,
                FCITX_BACKEND_PATH,
                FCITX_BACKEND_INTERFACE,
            )
            .await?;
            let _: () = proxy
                .call(
                    "ProcessKeyEvent",
                    &(keyval, keycode, state, is_release, time),
                )
                .await?;
        }
        FcitxRequest::SelectCandidate(index) => {
            let proxy = Proxy::new(
                connection,
                FCITX_BACKEND_SERVICE,
                FCITX_BACKEND_PATH,
                FCITX_BACKEND_INTERFACE,
            )
            .await?;
            let _: () = proxy.call("SelectCandidate", &(index,)).await?;
        }
        FcitxRequest::PreviousPage | FcitxRequest::NextPage => {
            let proxy = Proxy::new(
                connection,
                FCITX_BACKEND_SERVICE,
                FCITX_BACKEND_PATH,
                FCITX_BACKEND_INTERFACE,
            )
            .await?;
            let method = if request == FcitxRequest::PreviousPage {
                "PrevPage"
            } else {
                "NextPage"
            };
            let _: () = proxy.call(method, &()).await?;
        }
        FcitxRequest::Toggle => {
            let proxy = Proxy::new(
                connection,
                FCITX_SERVICE,
                FCITX_CONTROLLER_PATH,
                FCITX_CONTROLLER_INTERFACE,
            )
            .await?;
            let _: () = proxy.call("Toggle", &()).await?;
        }
        FcitxRequest::SetVirtualKeyboardVisible(visible) => {
            let proxy = Proxy::new(
                connection,
                FCITX_SERVICE,
                FCITX_VIRTUAL_KEYBOARD_CONTROL_PATH,
                FCITX_VIRTUAL_KEYBOARD_CONTROL_INTERFACE,
            )
            .await?;
            let method = if visible {
                "ShowVirtualKeyboard"
            } else {
                "HideVirtualKeyboard"
            };
            let _: () = proxy.call(method, &()).await?;
        }
        FcitxRequest::RefreshInputMethods => {
            refresh_input_methods(connection, events).await?;
        }
        FcitxRequest::SetInputMethod(unique_name) => {
            let proxy = Proxy::new(
                connection,
                FCITX_SERVICE,
                FCITX_CONTROLLER_PATH,
                FCITX_CONTROLLER_INTERFACE,
            )
            .await?;
            let _: () = proxy.call("SetCurrentIM", &(unique_name,)).await?;
            refresh_input_methods(connection, events).await?;
        }
    }
    Ok(())
}

async fn refresh_input_methods(
    connection: &zbus::Connection,
    events: &calloop::channel::Sender<DbusEvent>,
) -> zbus::Result<()> {
    type Entry = (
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
    let proxy = Proxy::new(
        connection,
        FCITX_SERVICE,
        FCITX_CONTROLLER_PATH,
        FCITX_CONTROLLER_INTERFACE,
    )
    .await?;
    let (_, _, _, _, raw_entries): (
        String,
        String,
        String,
        HashMap<String, OwnedVariant>,
        Vec<Entry>,
    ) = proxy.call("FullInputMethodGroupInfo", &("",)).await?;
    let current: String = proxy.call("CurrentInputMethod", &()).await?;
    let entries = raw_entries
        .into_iter()
        .map(
            |(unique_name, display_name, local_name, _, short_label, language, _, _, _, _)| {
                ImeEntry {
                    unique_name,
                    display_name: if display_name.is_empty() {
                        local_name
                    } else {
                        display_name
                    },
                    short_label,
                    language,
                }
            },
        )
        .collect();
    let _ = events.send(DbusEvent::Fcitx(FcitxEvent::InputMethods {
        entries,
        current,
    }));
    Ok(())
}

pub fn frame_time(state: &Nekoland) -> u32 {
    state
        .clock_now()
        .as_millis()
        .min(Duration::from_secs(u32::MAX as u64 / 1000).as_millis()) as u32
}
