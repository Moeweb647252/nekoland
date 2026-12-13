use std::{os::unix::io::AsFd, time::Duration};

use anyhow::Context;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_display, wl_keyboard, wl_pointer, wl_registry,
        wl_seat, wl_shm, wl_shm_pool, wl_surface, wl_touch,
    },
};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2, zwp_tablet_pad_v2, zwp_tablet_seat_v2, zwp_tablet_tool_v2, zwp_tablet_v2,
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1,
};
use wayland_protocols::xdg::dialog::v1::client::{xdg_dialog_v1, xdg_wm_dialog_v1};
use wayland_protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base,
};
use wayland_protocols::xdg::toplevel_icon::v1::client::{
    xdg_toplevel_icon_manager_v1, xdg_toplevel_icon_v1,
};
use wayland_protocols_misc::server_decoration::client::{
    org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
    org_kde_kwin_server_decoration_manager::OrgKdeKwinServerDecorationManager,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorationRequest {
    None,
    Client,
    Server,
    Unset,
}

#[derive(Debug, Clone)]
pub struct ToplevelConfig {
    pub app_id: String,
    pub title: String,
    pub color: [u8; 4],
    pub icon_color: Option<[u8; 4]>,
    pub icon_name: Option<String>,
    pub icon_size: u32,
    pub width: u32,
    pub height: u32,
    pub idle: bool,
    pub animated: bool,
    pub report: Option<std::path::PathBuf>,
    pub touch_report: Option<std::path::PathBuf>,
    pub pointer_report: Option<std::path::PathBuf>,
    pub ignore_configure: bool,
    pub fixed_size: bool,
    pub min_size: Option<(i32, i32)>,
    pub dialog: bool,
    pub dialog_unparent_after_map: bool,
    pub modal: bool,
    pub dialog_size: (u32, u32),
    pub dialog_color: [u8; 4],
    pub popup: bool,
    pub popup_color: [u8; 4],
    pub fullscreen: bool,
    pub text_input: bool,
    pub text_input_password: bool,
    pub text_input_report: Option<std::path::PathBuf>,
    pub tablet_report: Option<std::path::PathBuf>,
    pub decoration_report: Option<std::path::PathBuf>,
    pub decoration: DecorationRequest,
    pub decoration_after_map: Option<DecorationRequest>,
    pub kde_decoration: Option<DecorationRequest>,
    pub kde_decoration_report: Option<std::path::PathBuf>,
    pub move_on_touch: bool,
    pub move_after_up: bool,
    pub resize_on_touch: Option<xdg_toplevel::ResizeEdge>,
    pub window_menu_on_touch: bool,
    pub set_maximized_after_map: bool,
    pub remap_after_map: bool,
}

impl Default for ToplevelConfig {
    fn default() -> Self {
        Self {
            app_id: "neko.test".to_owned(),
            title: "test window".to_owned(),
            color: [40, 180, 120, 255],
            icon_color: None,
            icon_name: None,
            icon_size: 64,
            width: 320,
            height: 240,
            idle: false,
            animated: false,
            report: None,
            touch_report: None,
            pointer_report: None,
            ignore_configure: false,
            fixed_size: false,
            min_size: None,
            dialog: false,
            dialog_unparent_after_map: false,
            modal: false,
            dialog_size: (320, 240),
            dialog_color: [40, 80, 220, 255],
            popup: false,
            popup_color: [240, 150, 20, 255],
            fullscreen: false,
            text_input: false,
            text_input_password: false,
            text_input_report: None,
            tablet_report: None,
            decoration_report: None,
            decoration: DecorationRequest::Server,
            decoration_after_map: None,
            kde_decoration: None,
            kde_decoration_report: None,
            move_on_touch: false,
            move_after_up: false,
            resize_on_touch: None,
            window_menu_on_touch: false,
            set_maximized_after_map: false,
            remap_after_map: false,
        }
    }
}

pub struct ToplevelClient {
    pub config: ToplevelConfig,
    pub running: bool,
    pub configured: bool,
}

struct FrameReport {
    path: std::path::PathBuf,
    last: std::time::Instant,
    frames: u64,
}

pub fn run_idle() -> anyhow::Result<()> {
    let config = ToplevelConfig {
        app_id: "neko.idle".to_owned(),
        title: "idle".to_owned(),
        idle: true,
        ..ToplevelConfig::default()
    };
    ToplevelClient::run(config)
}

pub fn run_animated() -> anyhow::Result<()> {
    let mut config = ToplevelConfig {
        app_id: "neko.animated".to_owned(),
        title: "animated".to_owned(),
        animated: true,
        ..ToplevelConfig::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--report" => {
                config.report = Some(args.next().context("--report")?.into());
            }
            "--size" => {
                let size = args.next().context("--size")?;
                let (width, height) = size.split_once('x').context("WxH")?;
                config.width = width.parse()?;
                config.height = height.parse()?;
                config.fixed_size = true;
            }
            "--app-id" => config.app_id = args.next().context("--app-id")?,
            "--title" => config.title = args.next().context("--title")?,
            "--animated" => config.animated = true,
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    if config.report.is_none() {
        anyhow::bail!("animated client needs --report PATH");
    }
    ToplevelClient::run(config)
}

struct State {
    running: bool,
    configured: bool,
    config: ToplevelConfig,
    base_surface: Option<wl_surface::WlSurface>,
    buffer: Option<wl_buffer::WlBuffer>,
    buffer_size: (u32, u32),
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    decoration_manager: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1>,
    decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,
    decoration_mode: Option<String>,
    kde_decoration_manager: Option<OrgKdeKwinServerDecorationManager>,
    kde_decoration: Option<OrgKdeKwinServerDecoration>,
    kde_decoration_mode: Option<String>,
    decoration_after_map_done: bool,
    initial_commit_sent: bool,
    wm_dialog: Option<xdg_wm_dialog_v1::XdgWmDialogV1>,
    xdg_surface: Option<(xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel)>,
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    last_touch_serial: Option<u32>,
    set_maximized_sent: bool,
    remap_sent: bool,
    remap_at: Option<std::time::Instant>,
    pressed_keys: Vec<u32>,
    globals: Vec<String>,
    idle: bool,
    protocol_error: Option<String>,
    report: Option<std::path::PathBuf>,
    touch_report: Option<std::path::PathBuf>,
    pointer_report: Option<std::path::PathBuf>,
    frame_report: Option<FrameReport>,
    dialog_surface: Option<wl_surface::WlSurface>,
    dialog_xdg: Option<(xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel)>,
    dialog_buffer: Option<wl_buffer::WlBuffer>,
    dialog_configured: bool,
    dialog_unparented: bool,
    modal_dialog: Option<xdg_dialog_v1::XdgDialogV1>,
    popup_surface: Option<wl_surface::WlSurface>,
    popup_xdg: Option<(xdg_surface::XdgSurface, xdg_popup::XdgPopup)>,
    popup_buffer: Option<wl_buffer::WlBuffer>,
    popup_configured: bool,
    toplevel_icon_manager: Option<xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1>,
    toplevel_icon: Option<xdg_toplevel_icon_v1::XdgToplevelIconV1>,
    toplevel_icon_buffer: Option<wl_buffer::WlBuffer>,
    text_input_manager: Option<zwp_text_input_manager_v3::ZwpTextInputManagerV3>,
    text_input: Option<zwp_text_input_v3::ZwpTextInputV3>,
    text_input_enabled: bool,
    tablet_manager: Option<zwp_tablet_manager_v2::ZwpTabletManagerV2>,
    tablet_seat: Option<zwp_tablet_seat_v2::ZwpTabletSeatV2>,
    tablets: Vec<zwp_tablet_v2::ZwpTabletV2>,
    tablet_tools: Vec<zwp_tablet_tool_v2::ZwpTabletToolV2>,
}

impl ToplevelClient {
    pub fn run(config: ToplevelConfig) -> anyhow::Result<()> {
        let connection = Connection::connect_to_env().context("connect to Wayland")?;
        let mut queue = connection.new_event_queue();
        let qh = queue.handle();
        let display = connection.display();
        display.get_registry(&qh, ());

        let mut state = State {
            running: true,
            configured: false,
            config: config.clone(),
            base_surface: None,
            buffer: None,
            buffer_size: (config.width, config.height),
            compositor: None,
            shm: None,
            wm_base: None,
            decoration_manager: None,
            decoration: None,
            decoration_mode: None,
            kde_decoration_manager: None,
            kde_decoration: None,
            kde_decoration_mode: None,
            decoration_after_map_done: false,
            initial_commit_sent: false,
            wm_dialog: None,
            xdg_surface: None,
            seat: None,
            keyboard: None,
            pointer: None,
            touch: None,
            last_touch_serial: None,
            set_maximized_sent: false,
            remap_sent: false,
            remap_at: None,
            pressed_keys: Vec::new(),
            globals: Vec::new(),
            idle: config.idle,
            frame_report: config
                .animated
                .then(|| config.report.clone())
                .flatten()
                .map(|path| FrameReport {
                    path,
                    last: std::time::Instant::now(),
                    frames: 0,
                }),
            protocol_error: None,
            report: config.report.clone(),
            touch_report: config.touch_report.clone(),
            pointer_report: config.pointer_report.clone(),
            dialog_surface: None,
            dialog_xdg: None,
            dialog_buffer: None,
            dialog_configured: false,
            dialog_unparented: false,
            modal_dialog: None,
            popup_surface: None,
            popup_xdg: None,
            popup_buffer: None,
            popup_configured: false,
            toplevel_icon_manager: None,
            toplevel_icon: None,
            toplevel_icon_buffer: None,
            text_input_manager: None,
            text_input: None,
            text_input_enabled: false,
            tablet_manager: None,
            tablet_seat: None,
            tablets: Vec::new(),
            tablet_tools: Vec::new(),
        };
        for _ in 0..4 {
            queue.roundtrip(&mut state)?;
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while state.running && !state.configured && std::time::Instant::now() < deadline {
            queue.blocking_dispatch(&mut state)?;
        }
        if !state.configured {
            anyhow::bail!("client did not receive an initial configure");
        }
        eprintln!("globals: {}", state.globals.join(","));
        if let Some(error) = &state.protocol_error {
            anyhow::bail!("server protocol error: {error}");
        }
        let base = state.base_surface.clone().unwrap();
        let buffer = state.buffer.clone().unwrap();
        state.init_toplevel_icon(&qh)?;
        base.attach(Some(&buffer), 0, 0);
        base.commit();
        if state.config.fullscreen
            && let Some((_, toplevel)) = &state.xdg_surface
        {
            toplevel.set_fullscreen(None);
        }
        connection.flush()?;
        if state.config.dialog {
            state.init_dialog(&qh)?;
            connection.flush()?;
        }
        if state.config.popup {
            state.init_popup(&qh)?;
            connection.flush()?;
        }
        while state.running {
            if let Some(at) = state.remap_at {
                if std::time::Instant::now() >= at {
                    state.remap_at = None;
                    state.remap_sent = true;
                    if let Some(surface) = &state.base_surface {
                        surface.attach(None, 0, 0);
                        surface.commit();
                        connection.flush()?;
                    }
                } else {
                    queue.dispatch_pending(&mut state)?;
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
            }
            if state.frame_report.is_some() {
                if let Some(surface) = &state.base_surface {
                    surface.frame(&qh, ());
                    if let Some(buffer) = &state.buffer {
                        surface.attach(Some(buffer), 0, 0);
                        surface.damage(0, 0, 1, 1);
                    }
                    surface.commit();
                }
                connection.flush()?;
                queue.blocking_dispatch(&mut state)?;
            } else if state.idle {
                std::thread::sleep(Duration::from_secs(1));
                queue.dispatch_pending(&mut state)?;
            } else {
                queue.blocking_dispatch(&mut state)?;
            }
        }
        eprintln!("keys: {:?}", state.pressed_keys);
        Ok(())
    }

    pub fn spawn(config: ToplevelConfig) -> anyhow::Result<std::process::Child> {
        let exe = std::env::current_exe()?;
        let mut command = std::process::Command::new(exe);
        command
            .arg("__toplevel")
            .arg("--app-id")
            .arg(&config.app_id)
            .arg("--title")
            .arg(&config.title)
            .arg("--size")
            .arg(format!("{}x{}", config.width, config.height))
            .arg("--color")
            .arg(format!(
                "{},{},{},{}",
                config.color[0], config.color[1], config.color[2], config.color[3]
            ));
        Ok(command.spawn()?)
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            state.globals.push(interface.clone());
            match interface.as_str() {
                "wl_compositor" => {
                    let compositor =
                        registry.bind::<wl_compositor::WlCompositor, _, _>(name, 1, qh, ());
                    state.base_surface = Some(compositor.create_surface(qh, ()));
                    state.compositor = Some(compositor);
                    state.init_xdg_surface(qh);
                }
                "wl_shm" => {
                    let shm = registry.bind::<wl_shm::WlShm, _, _>(name, 1, qh, ());
                    if let Some(buffer) = make_buffer(&shm, qh, &state.config) {
                        state.buffer = Some(buffer);
                    }
                    state.shm = Some(shm);
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind::<wl_seat::WlSeat, _, _>(name, 1, qh, ()));
                    state.init_tablet_seat(qh);
                }
                "xdg_wm_base" => {
                    state.wm_base =
                        Some(registry.bind::<xdg_wm_base::XdgWmBase, _, _>(name, 1, qh, ()));
                    state.init_xdg_surface(qh);
                }
                "zxdg_decoration_manager_v1"
                    if state.config.decoration != DecorationRequest::None =>
                {
                    state.decoration_manager = Some(
                        registry.bind::<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1, _, _>(
                            name,
                            1,
                            qh,
                            (),
                        ),
                    );
                    state.init_decoration(qh);
                }
                "org_kde_kwin_server_decoration_manager"
                    if state.config.kde_decoration.is_some() =>
                {
                    state.kde_decoration_manager = Some(
                        registry.bind::<OrgKdeKwinServerDecorationManager, _, _>(name, 1, qh, ()),
                    );
                    state.init_kde_decoration(qh);
                }
                "xdg_wm_dialog_v1" => {
                    state.wm_dialog = Some(registry.bind::<xdg_wm_dialog_v1::XdgWmDialogV1, _, _>(
                        name,
                        1,
                        qh,
                        (),
                    ));
                }
                "xdg_toplevel_icon_manager_v1"
                    if state.config.icon_color.is_some() || state.config.icon_name.is_some() =>
                {
                    state.toplevel_icon_manager = Some(
                        registry
                            .bind::<xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1, _, _>(
                                name,
                                1,
                                qh,
                                (),
                            ),
                    );
                }
                "zwp_text_input_manager_v3" if state.config.text_input => {
                    state.text_input_manager = Some(
                        registry.bind::<zwp_text_input_manager_v3::ZwpTextInputManagerV3, _, _>(
                            name,
                            1,
                            qh,
                            (),
                        ),
                    );
                }
                "zwp_tablet_manager_v2" if state.config.tablet_report.is_some() => {
                    state.tablet_manager = Some(
                        registry.bind::<zwp_tablet_manager_v2::ZwpTabletManagerV2, _, _>(
                            name,
                            1,
                            qh,
                            (),
                        ),
                    );
                    state.init_tablet_seat(qh);
                }
                _ => {}
            }
        }
    }
}

fn make_buffer(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<State>,
    config: &ToplevelConfig,
) -> Option<wl_buffer::WlBuffer> {
    let width = config.width;
    let height = config.height;
    let stride = width * 4;
    let size = stride * height;
    let mut file = tempfile::tempfile().ok()?;
    {
        use std::io::{Seek, SeekFrom, Write};
        file.seek(SeekFrom::Start(0)).ok()?;
        let mut writer = std::io::BufWriter::new(&mut file);
        for _ in 0..width * height {
            writer
                .write_all(&[
                    config.color[2],
                    config.color[1],
                    config.color[0],
                    config.color[3],
                ])
                .ok()?;
        }
        writer.flush().ok()?;
    }
    let pool = shm.create_pool(file.as_fd(), size as i32, qh, ());
    Some(pool.create_buffer(
        0,
        width as i32,
        height as i32,
        stride as i32,
        wl_shm::Format::Argb8888,
        qh,
        (),
    ))
}

fn make_icon_buffer(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<State>,
    color: [u8; 4],
    size: u32,
) -> Option<wl_buffer::WlBuffer> {
    let size = size.max(1);
    let stride = size * 4;
    let len = stride * size;
    let mut file = tempfile::tempfile().ok()?;
    {
        use std::io::{Seek, SeekFrom, Write};
        file.seek(SeekFrom::Start(0)).ok()?;
        let mut writer = std::io::BufWriter::new(&mut file);
        for _ in 0..size * size {
            writer
                .write_all(&[color[2], color[1], color[0], color[3]])
                .ok()?;
        }
        writer.flush().ok()?;
    }
    let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
    Some(pool.create_buffer(
        0,
        size as i32,
        size as i32,
        stride as i32,
        wl_shm::Format::Argb8888,
        qh,
        (),
    ))
}

impl State {
    fn init_toplevel_icon(&mut self, qh: &QueueHandle<Self>) -> anyhow::Result<()> {
        if self.config.icon_color.is_none() && self.config.icon_name.is_none() {
            return Ok(());
        }
        if self.toplevel_icon.is_some() {
            return Ok(());
        }
        let manager = self
            .toplevel_icon_manager
            .clone()
            .context("xdg_toplevel_icon_manager_v1 missing")?;
        let toplevel = self
            .xdg_surface
            .as_ref()
            .map(|(_, toplevel)| toplevel.clone())
            .context("toplevel missing for icon")?;
        let icon = manager.create_icon(qh, ());
        if let Some(name) = &self.config.icon_name {
            icon.set_name(name.clone());
        }
        if let Some(color) = self.config.icon_color {
            let shm = self.shm.clone().context("wl_shm missing for icon")?;
            let buffer = make_icon_buffer(&shm, qh, color, self.config.icon_size)
                .context("failed to create the icon buffer")?;
            icon.add_buffer(&buffer, 1);
            self.toplevel_icon_buffer = Some(buffer);
        }
        manager.set_icon(&toplevel, Some(&icon));
        self.toplevel_icon = Some(icon);
        Ok(())
    }

    fn init_tablet_seat(&mut self, qh: &QueueHandle<Self>) {
        if self.tablet_seat.is_some() || self.config.tablet_report.is_none() {
            return;
        }
        let (Some(manager), Some(seat)) = (self.tablet_manager.as_ref(), self.seat.as_ref()) else {
            return;
        };
        self.tablet_seat = Some(manager.get_tablet_seat(seat, qh, ()));
        self.write_tablet_event("seat");
    }

    fn write_tablet_event(&self, line: &str) {
        let Some(path) = &self.config.tablet_report else {
            return;
        };
        use std::io::Write;
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| writeln!(file, "{line}"));
    }

    fn init_xdg_surface(&mut self, qh: &QueueHandle<Self>) {
        let Some(wm_base) = self.wm_base.as_ref() else {
            return;
        };
        let Some(base_surface) = self.base_surface.as_ref() else {
            return;
        };
        let xdg_surface = wm_base.get_xdg_surface(base_surface, qh, ());
        let toplevel = xdg_surface.get_toplevel(qh, ());
        toplevel.set_title(self.config.title.clone());
        toplevel.set_app_id(self.config.app_id.clone());
        if let Some((width, height)) = self.config.min_size {
            toplevel.set_min_size(width, height);
        }
        self.xdg_surface = Some((xdg_surface, toplevel));
        if self.config.decoration != DecorationRequest::None {
            self.init_decoration(qh);
        } else {
            self.init_kde_decoration(qh);
            self.commit_initial_surface();
        }
    }

    fn init_decoration(&mut self, qh: &QueueHandle<Self>) {
        if self.decoration.is_some() {
            return;
        }
        let (Some(manager), Some((_, toplevel))) =
            (self.decoration_manager.as_ref(), self.xdg_surface.as_ref())
        else {
            return;
        };
        self.decoration = Some(manager.get_toplevel_decoration(toplevel, qh, ()));
        self.apply_decoration_request(self.config.decoration);
        self.commit_initial_surface();
    }

    fn init_kde_decoration(&mut self, qh: &QueueHandle<Self>) {
        if self.kde_decoration.is_some() {
            return;
        }
        let (Some(manager), Some(base_surface), Some(_)) = (
            self.kde_decoration_manager.as_ref(),
            self.base_surface.as_ref(),
            self.xdg_surface.as_ref(),
        ) else {
            return;
        };
        let decoration = manager.create(base_surface, qh, ());
        match self.config.kde_decoration {
            Some(DecorationRequest::Client) => {
                decoration.request_mode(wayland_protocols_misc::server_decoration::client::org_kde_kwin_server_decoration::Mode::Client);
            }
            Some(DecorationRequest::Server) => {
                decoration.request_mode(wayland_protocols_misc::server_decoration::client::org_kde_kwin_server_decoration::Mode::Server);
            }
            _ => {}
        }
        self.kde_decoration = Some(decoration);
    }

    fn apply_decoration_request(&mut self, request: DecorationRequest) {
        let Some(decoration) = self.decoration.as_ref() else {
            return;
        };
        match request {
            DecorationRequest::None => {
                decoration.destroy();
                self.decoration = None;
                self.decoration_mode = Some("none".to_owned());
            }
            DecorationRequest::Client => {
                decoration.set_mode(zxdg_toplevel_decoration_v1::Mode::ClientSide);
            }
            DecorationRequest::Server => {
                decoration.set_mode(zxdg_toplevel_decoration_v1::Mode::ServerSide);
            }
            DecorationRequest::Unset => decoration.unset_mode(),
        }
    }

    fn commit_initial_surface(&mut self) {
        if self.initial_commit_sent {
            return;
        }
        if let Some(surface) = &self.base_surface {
            surface.commit();
            self.initial_commit_sent = true;
        }
    }

    fn init_dialog(&mut self, qh: &QueueHandle<Self>) -> anyhow::Result<()> {
        let compositor = self
            .compositor
            .clone()
            .context("wl_compositor missing for dialog")?;
        let shm = self.shm.clone().context("wl_shm missing for dialog")?;
        let wm_base = self
            .wm_base
            .clone()
            .context("xdg_wm_base missing for dialog")?;
        let parent = self
            .xdg_surface
            .as_ref()
            .map(|(_, toplevel)| toplevel.clone())
            .context("parent toplevel missing")?;
        let surface = compositor.create_surface(qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, qh, ());
        let dialog = xdg_surface.get_toplevel(qh, ());
        dialog.set_parent(Some(&parent));
        dialog.set_title("dialog".to_owned());
        dialog.set_app_id(format!("{}.dialog", self.config.app_id));
        if self.config.modal {
            let manager = self
                .wm_dialog
                .as_ref()
                .context("xdg_wm_dialog_v1 missing for modal dialog")?;
            let xdg_dialog = manager.get_xdg_dialog(&dialog, qh, ());
            xdg_dialog.set_modal();
            self.modal_dialog = Some(xdg_dialog);
        }
        let mut config = self.config.clone();
        config.width = self.config.dialog_size.0;
        config.height = self.config.dialog_size.1;
        config.color = self.config.dialog_color;
        self.dialog_buffer = make_buffer(&shm, qh, &config);
        surface.commit();
        self.dialog_surface = Some(surface);
        self.dialog_xdg = Some((xdg_surface, dialog));
        Ok(())
    }

    fn init_popup(&mut self, qh: &QueueHandle<Self>) -> anyhow::Result<()> {
        let compositor = self
            .compositor
            .clone()
            .context("wl_compositor missing for popup")?;
        let shm = self.shm.clone().context("wl_shm missing for popup")?;
        let wm_base = self
            .wm_base
            .clone()
            .context("xdg_wm_base missing for popup")?;
        let parent = self
            .xdg_surface
            .as_ref()
            .map(|(surface, _)| surface.clone())
            .context("parent xdg_surface missing")?;
        let surface = compositor.create_surface(qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, qh, ());
        let positioner = wm_base.create_positioner(qh, ());
        positioner.set_size(120, 90);
        positioner.set_anchor_rect(20, 30, 1, 1);
        positioner.set_anchor(xdg_positioner::Anchor::BottomRight);
        positioner.set_gravity(xdg_positioner::Gravity::TopLeft);
        let popup = xdg_surface.get_popup(Some(&parent), &positioner, qh, ());
        positioner.destroy();
        let mut config = self.config.clone();
        config.color = self.config.popup_color;
        self.popup_buffer = make_buffer(&shm, qh, &config);
        surface.commit();
        self.popup_surface = Some(surface);
        self.popup_xdg = Some((xdg_surface, popup));
        Ok(())
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            let is_dialog = state
                .dialog_xdg
                .as_ref()
                .is_some_and(|(dialog, _)| dialog == xdg_surface);
            let is_popup = state
                .popup_xdg
                .as_ref()
                .is_some_and(|(popup_surface, _)| popup_surface == xdg_surface);
            if !is_dialog && !is_popup && state.configured && state.config.ignore_configure {
                return;
            }
            xdg_surface.ack_configure(serial);
            if is_popup {
                state.popup_configured = true;
                if let (Some(surface), Some(buffer)) =
                    (state.popup_surface.as_ref(), state.popup_buffer.as_ref())
                {
                    surface.attach(Some(buffer), 0, 0);
                    surface.commit();
                }
            } else if is_dialog {
                state.dialog_configured = true;
                if let (Some(surface), Some(buffer)) =
                    (state.dialog_surface.as_ref(), state.dialog_buffer.as_ref())
                {
                    surface.attach(Some(buffer), 0, 0);
                    surface.commit();
                }
                if state.config.dialog_unparent_after_map
                    && !state.dialog_unparented
                    && let Some((_, dialog)) = state.dialog_xdg.as_ref()
                {
                    state.dialog_unparented = true;
                    dialog.set_parent(None);
                }
            } else {
                state.configured = true;
                let size = (state.config.width, state.config.height);
                if !state.config.fixed_size
                    && state.buffer_size != size
                    && let Some(shm) = state.shm.as_ref()
                {
                    state.buffer = make_buffer(shm, qh, &state.config);
                    state.buffer_size = size;
                }
                if let (Some(surface), Some(buffer)) =
                    (state.base_surface.as_ref(), state.buffer.as_ref())
                {
                    surface.attach(Some(buffer), 0, 0);
                    surface.commit();
                }
                if !state.decoration_after_map_done
                    && let Some(request) = state.config.decoration_after_map
                {
                    state.decoration_after_map_done = true;
                    state.apply_decoration_request(request);
                }
                if state.config.set_maximized_after_map && !state.set_maximized_sent {
                    state.set_maximized_sent = true;
                    if let Some((_, toplevel)) = &state.xdg_surface {
                        toplevel.set_maximized();
                    }
                }
                if state.config.remap_after_map && !state.remap_sent {
                    state.remap_at = Some(std::time::Instant::now() + Duration::from_millis(300));
                }
            }
        }
    }
}

impl Dispatch<xdg_popup::XdgPopup, ()> for State {
    fn event(
        state: &mut Self,
        _popup: &xdg_popup::XdgPopup,
        event: xdg_popup::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_popup::Event::PopupDone = event {
            state.running = false;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Close => state.running = false,
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                state.record_configure(width, height, &states);
                if !state.config.fixed_size && width > 0 && height > 0 {
                    state.config.width = width as u32;
                    state.config.height = height as u32;
                }
            }
            _ => {}
        }
    }
}

impl State {
    fn record_configure(&self, width: i32, height: i32, states: &[u8]) {
        let Some(path) = &self.config.decoration_report else {
            return;
        };
        let mode = self.decoration_mode.as_deref().unwrap_or("none");
        // xdg_toplevel.configure carries the states as an array of native-endian
        // u32; report the interesting ones so tests can assert what the
        // compositor advertised from the very first configure.
        let mut flags = Vec::new();
        for chunk in states.as_chunks::<4>().0 {
            let state = u32::from_ne_bytes(*chunk);
            match xdg_toplevel::State::try_from(state) {
                Ok(xdg_toplevel::State::Maximized) => flags.push("maximized"),
                Ok(xdg_toplevel::State::Fullscreen) => flags.push("fullscreen"),
                Ok(xdg_toplevel::State::Activated) => flags.push("activated"),
                Ok(xdg_toplevel::State::TiledLeft) => flags.push("tiled-left"),
                Ok(xdg_toplevel::State::TiledRight) => flags.push("tiled-right"),
                Ok(xdg_toplevel::State::TiledTop) => flags.push("tiled-top"),
                Ok(xdg_toplevel::State::TiledBottom) => flags.push("tiled-bottom"),
                _ => {}
            }
        }
        use std::io::Write;
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| {
                writeln!(
                    file,
                    "{width}x{height} {mode} {}",
                    if flags.is_empty() {
                        "-".to_owned()
                    } else {
                        flags.join(",")
                    }
                )
            });
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
            && capabilities.contains(wl_seat::Capability::Keyboard)
            && state.keyboard.is_none()
        {
            state.keyboard = Some(seat.get_keyboard(qh, ()));
        }
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
            && capabilities.contains(wl_seat::Capability::Pointer)
            && state.pointer.is_none()
        {
            state.pointer = Some(seat.get_pointer(qh, ()));
        }
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
            && capabilities.contains(wl_seat::Capability::Touch)
            && state.touch.is_none()
        {
            state.touch = Some(seat.get_touch(qh, ()));
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                state.pressed_keys.push(key);
                eprintln!("key {}", key);
                if let Some(path) = &state.report {
                    use std::io::Write;
                    let _ = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                        .and_then(|mut file| writeln!(file, "{key}"));
                }
            }
            wl_keyboard::Event::Enter { .. } => {
                eprintln!("keyboard enter");
                if state.config.text_input
                    && !state.text_input_enabled
                    && let (Some(manager), Some(seat)) =
                        (state.text_input_manager.as_ref(), state.seat.as_ref())
                {
                    let input = manager.get_text_input(seat, qh, ());
                    use zwp_text_input_v3::{ContentHint, ContentPurpose};
                    input.set_content_type(
                        if state.config.text_input_password {
                            ContentHint::SensitiveData | ContentHint::HiddenText
                        } else {
                            ContentHint::None
                        },
                        if state.config.text_input_password {
                            ContentPurpose::Password
                        } else {
                            ContentPurpose::Normal
                        },
                    );
                    input.enable();
                    input.commit();
                    state.text_input = Some(input);
                    state.text_input_enabled = true;
                    if let Some(path) = &state.config.text_input_report {
                        use std::io::Write;
                        let _ = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(path)
                            .and_then(|mut file| writeln!(file, "enable"));
                    }
                }
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(State: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);

impl Dispatch<zwp_tablet_seat_v2::ZwpTabletSeatV2, ()> for State {
    fn event(
        state: &mut Self,
        _seat: &zwp_tablet_seat_v2::ZwpTabletSeatV2,
        event: zwp_tablet_seat_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_tablet_seat_v2::Event::TabletAdded { id } => {
                state.tablets.push(id);
                state.write_tablet_event("tablet-added");
            }
            zwp_tablet_seat_v2::Event::ToolAdded { id } => {
                state.tablet_tools.push(id);
                state.write_tablet_event("tool-added");
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, zwp_tablet_seat_v2::ZwpTabletSeatV2, [
        0 => (zwp_tablet_v2::ZwpTabletV2, ()),
        1 => (zwp_tablet_tool_v2::ZwpTabletToolV2, ()),
        2 => (zwp_tablet_pad_v2::ZwpTabletPadV2, ()),
    ]);
}

impl Dispatch<zwp_tablet_tool_v2::ZwpTabletToolV2, ()> for State {
    fn event(
        state: &mut Self,
        _tool: &zwp_tablet_tool_v2::ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let line = match event {
            zwp_tablet_tool_v2::Event::ProximityIn { .. } => "proximity-in".to_owned(),
            zwp_tablet_tool_v2::Event::ProximityOut => "proximity-out".to_owned(),
            zwp_tablet_tool_v2::Event::Down { .. } => "down".to_owned(),
            zwp_tablet_tool_v2::Event::Up => "up".to_owned(),
            zwp_tablet_tool_v2::Event::Motion { x, y } => format!("motion {x:.3} {y:.3}"),
            zwp_tablet_tool_v2::Event::Pressure { pressure } => {
                format!("pressure {pressure}")
            }
            zwp_tablet_tool_v2::Event::Tilt { tilt_x, tilt_y } => {
                format!("tilt {tilt_x:.3} {tilt_y:.3}")
            }
            zwp_tablet_tool_v2::Event::Button { button, state, .. } => {
                format!("button {button} {state:?}")
            }
            zwp_tablet_tool_v2::Event::Frame { .. } => "frame".to_owned(),
            _ => return,
        };
        state.write_tablet_event(&line);
    }
}

wayland_client::delegate_noop!(State: ignore zwp_tablet_manager_v2::ZwpTabletManagerV2);
wayland_client::delegate_noop!(State: ignore zwp_tablet_v2::ZwpTabletV2);
wayland_client::delegate_noop!(State: ignore zwp_tablet_pad_v2::ZwpTabletPadV2);

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &zwp_text_input_v3::ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let line = match event {
            zwp_text_input_v3::Event::CommitString { text } => {
                Some(format!("commit:{}", text.unwrap_or_default()))
            }
            zwp_text_input_v3::Event::PreeditString { text, .. } => {
                Some(format!("preedit:{}", text.unwrap_or_default()))
            }
            zwp_text_input_v3::Event::Done { .. } => Some("done".to_owned()),
            _ => None,
        };
        if let Some(line) = line {
            if line.starts_with("commit:") {
                eprintln!("{line}");
            }
            if let Some(path) = &state.config.text_input_report {
                use std::io::Write;
                let _ = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .and_then(|mut file| writeln!(file, "{line}"));
            }
        }
    }
}

impl Dispatch<wl_display::WlDisplay, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_display::WlDisplay,
        event: wl_display::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_display::Event::Error { message, .. } = event {
            state.protocol_error = Some(message);
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(path) = &state.pointer_report else {
            return;
        };
        let line = match event {
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            } => format!("enter {surface_x:.2} {surface_y:.2}"),
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => format!("motion {surface_x:.2} {surface_y:.2}"),
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(btn_state),
                ..
            } => {
                let kind = match btn_state {
                    wl_pointer::ButtonState::Pressed => "pressed",
                    wl_pointer::ButtonState::Released => "released",
                    _ => "unknown",
                };
                format!("button {button} {kind}")
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                let axis = match axis {
                    wl_pointer::Axis::VerticalScroll => "v",
                    wl_pointer::Axis::HorizontalScroll => "h",
                    _ => "?",
                };
                format!("axis {axis} {value:.2}")
            }
            _ => return,
        };
        use std::io::Write;
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| writeln!(file, "{line}"));
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(
        state: &mut Self,
        _touch: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let (kind, x, y) = match event {
            wl_touch::Event::Down { serial, x, y, .. } => {
                state.last_touch_serial = Some(serial);
                if let (Some(seat), Some((_, toplevel))) =
                    (state.seat.as_ref(), state.xdg_surface.as_ref())
                {
                    if state.config.move_on_touch {
                        toplevel._move(seat, serial);
                    }
                    if let Some(edge) = state.config.resize_on_touch {
                        toplevel.resize(seat, serial, edge);
                    }
                    if state.config.window_menu_on_touch {
                        toplevel.show_window_menu(seat, serial, x as i32, y as i32);
                    }
                }
                ("down", x, y)
            }
            wl_touch::Event::Motion { x, y, .. } => ("motion", x, y),
            wl_touch::Event::Up { .. } => {
                if state.config.move_after_up
                    && let (Some(serial), Some(seat), Some((_, toplevel))) = (
                        state.last_touch_serial,
                        state.seat.as_ref(),
                        state.xdg_surface.as_ref(),
                    )
                {
                    toplevel._move(seat, serial);
                }
                ("up", 0.0, 0.0)
            }
            wl_touch::Event::Cancel => ("cancel", 0.0, 0.0),
            _ => return,
        };
        if let Some(path) = &state.touch_report {
            use std::io::Write;
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut file| writeln!(file, "{kind} {x} {y}"));
        }
    }
}

wayland_client::delegate_noop!(State: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(State: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(State: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(State: ignore wl_buffer::WlBuffer);
wayland_client::delegate_noop!(State: ignore xdg_wm_dialog_v1::XdgWmDialogV1);
wayland_client::delegate_noop!(State: ignore xdg_dialog_v1::XdgDialogV1);
wayland_client::delegate_noop!(
    State: ignore xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1
);
wayland_client::delegate_noop!(State: ignore xdg_toplevel_icon_v1::XdgToplevelIconV1);
wayland_client::delegate_noop!(State: ignore xdg_positioner::XdgPositioner);
wayland_client::delegate_noop!(State: ignore zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);
wayland_client::delegate_noop!(State: ignore OrgKdeKwinServerDecorationManager);

impl Dispatch<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1, ()> for State {
    fn event(
        state: &mut Self,
        _decoration: &zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event
            && let WEnum::Value(mode) = mode
        {
            state.decoration_mode = Some(
                match mode {
                    zxdg_toplevel_decoration_v1::Mode::ClientSide => "client",
                    zxdg_toplevel_decoration_v1::Mode::ServerSide => "server",
                    _ => "unknown",
                }
                .to_owned(),
            );
        }
    }
}

impl Dispatch<OrgKdeKwinServerDecoration, ()> for State {
    fn event(
        state: &mut Self,
        _decoration: &OrgKdeKwinServerDecoration,
        event: wayland_protocols_misc::server_decoration::client::org_kde_kwin_server_decoration::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wayland_protocols_misc::server_decoration::client::org_kde_kwin_server_decoration::Event::Mode { mode } = event
            && let WEnum::Value(mode) = mode
        {
            let mode = match mode {
                wayland_protocols_misc::server_decoration::client::org_kde_kwin_server_decoration::Mode::Client => "client",
                wayland_protocols_misc::server_decoration::client::org_kde_kwin_server_decoration::Mode::Server => "server",
                _ => "unknown",
            };
            state.kde_decoration_mode = Some(mode.to_owned());
            if let Some(path) = &state.config.kde_decoration_report {
                use std::io::Write;
                let _ = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .and_then(|mut file| writeln!(file, "{mode}"));
            }
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _callback: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event
            && let Some(frame) = state.frame_report.as_mut()
        {
            let now = std::time::Instant::now();
            let interval = now.saturating_duration_since(frame.last);
            frame.last = now;
            frame.frames = frame.frames.saturating_add(1);
            use std::io::Write;
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&frame.path)
                .and_then(|mut file| writeln!(file, "{} {}", frame.frames, interval.as_micros()));
        }
    }
}

fn parse_decoration(value: &str) -> anyhow::Result<DecorationRequest> {
    Ok(match value {
        "none" => DecorationRequest::None,
        "client" => DecorationRequest::Client,
        "server" => DecorationRequest::Server,
        "unset" => DecorationRequest::Unset,
        other => anyhow::bail!("unknown decoration mode {other}"),
    })
}

fn parse_resize_edge(value: &str) -> anyhow::Result<xdg_toplevel::ResizeEdge> {
    Ok(match value {
        "top" => xdg_toplevel::ResizeEdge::Top,
        "bottom" => xdg_toplevel::ResizeEdge::Bottom,
        "left" => xdg_toplevel::ResizeEdge::Left,
        "top-left" => xdg_toplevel::ResizeEdge::TopLeft,
        "bottom-left" => xdg_toplevel::ResizeEdge::BottomLeft,
        "right" => xdg_toplevel::ResizeEdge::Right,
        "top-right" => xdg_toplevel::ResizeEdge::TopRight,
        "bottom-right" => xdg_toplevel::ResizeEdge::BottomRight,
        other => anyhow::bail!("unknown resize edge {other}"),
    })
}

pub fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut config = ToplevelConfig::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--app-id" => config.app_id = args.next().context("--app-id")?,
            "--title" => config.title = args.next().context("--title")?,
            "--size" => {
                let size = args.next().context("--size")?;
                let (width, height) = size.split_once('x').context("WxH")?;
                config.width = width.parse()?;
                config.height = height.parse()?;
                config.fixed_size = true;
            }
            "--color" => {
                let color = args.next().context("--color")?;
                let parts: Vec<u8> = color
                    .split(',')
                    .map(|part| part.parse::<u8>().map_err(anyhow::Error::from))
                    .collect::<Result<_, _>>()?;
                config.color = [parts[0], parts[1], parts[2], parts[3]];
            }
            "--icon-color" => {
                let color = args.next().context("--icon-color")?;
                let parts: Vec<u8> = color
                    .split(',')
                    .map(|part| part.parse::<u8>().map_err(anyhow::Error::from))
                    .collect::<Result<_, _>>()?;
                config.icon_color = Some([parts[0], parts[1], parts[2], parts[3]]);
            }
            "--icon-name" => {
                config.icon_name = Some(args.next().context("--icon-name")?);
            }
            "--icon-size" => {
                config.icon_size = args.next().context("--icon-size")?.parse()?;
            }
            "--idle" => config.idle = true,
            "--animated" => config.animated = true,
            "--report" => {
                config.report = Some(args.next().context("--report")?.into());
            }
            "--touch-report" => {
                config.touch_report = Some(args.next().context("--touch-report")?.into());
            }
            "--pointer-report" => {
                config.pointer_report = Some(args.next().context("--pointer-report")?.into());
            }
            "--ignore-configure" => config.ignore_configure = true,
            "--min-size" => {
                let size = args.next().context("--min-size")?;
                let (width, height) = size.split_once('x').context("WxH")?;
                config.min_size = Some((width.parse()?, height.parse()?));
            }
            "--dialog" => config.dialog = true,
            "--dialog-unparent-after-map" => config.dialog_unparent_after_map = true,
            "--dialog-size" => {
                let size = args.next().context("--dialog-size")?;
                let (width, height) = size.split_once('x').context("WxH")?;
                config.dialog_size = (width.parse()?, height.parse()?);
            }
            "--modal" => config.modal = true,
            "--popup" => config.popup = true,
            "--fullscreen" => config.fullscreen = true,
            "--dialog-color" => {
                let color = args.next().context("--dialog-color")?;
                let parts: Vec<u8> = color
                    .split(',')
                    .map(|part| part.parse::<u8>().map_err(anyhow::Error::from))
                    .collect::<Result<_, _>>()?;
                config.dialog_color = [parts[0], parts[1], parts[2], parts[3]];
            }
            "--popup-color" => {
                let color = args.next().context("--popup-color")?;
                let parts: Vec<u8> = color
                    .split(',')
                    .map(|part| part.parse::<u8>().map_err(anyhow::Error::from))
                    .collect::<Result<_, _>>()?;
                config.popup_color = [parts[0], parts[1], parts[2], parts[3]];
            }
            "--text-input" => config.text_input = true,
            "--text-input-password" => {
                config.text_input = true;
                config.text_input_password = true;
            }
            "--text-input-report" => {
                config.text_input = true;
                config.text_input_report = Some(args.next().context("--text-input-report")?.into());
            }
            "--tablet-report" => {
                config.tablet_report = Some(args.next().context("--tablet-report")?.into());
            }
            "--decoration-report" => {
                config.decoration_report = Some(args.next().context("--decoration-report")?.into());
            }
            "--decoration" => {
                config.decoration = parse_decoration(&args.next().context("--decoration")?)?;
            }
            "--decoration-after-map" => {
                config.decoration_after_map = Some(parse_decoration(
                    &args.next().context("--decoration-after-map")?,
                )?);
            }
            "--kde-decoration" => {
                let request = parse_decoration(&args.next().context("--kde-decoration")?)?;
                if !matches!(
                    request,
                    DecorationRequest::None | DecorationRequest::Client | DecorationRequest::Server
                ) {
                    anyhow::bail!("KDE decoration only accepts none, client or server");
                }
                config.kde_decoration = (request != DecorationRequest::None).then_some(request);
            }
            "--kde-decoration-report" => {
                config.kde_decoration_report =
                    Some(args.next().context("--kde-decoration-report")?.into());
            }
            "--move" => config.move_on_touch = true,
            "--move-after-up" => config.move_after_up = true,
            "--resize" => {
                config.resize_on_touch =
                    Some(parse_resize_edge(&args.next().context("--resize")?)?);
            }
            "--window-menu" => config.window_menu_on_touch = true,
            "--set-maximized" => config.set_maximized_after_map = true,
            "--remap" => config.remap_after_map = true,
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    ToplevelClient::run(config)
}
