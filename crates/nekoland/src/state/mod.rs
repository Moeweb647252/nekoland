use std::{ffi::OsString, os::unix::ffi::OsStrExt, path::PathBuf, time::Duration};

use bevy_ecs::prelude::Entity;

mod runtime_state;
pub use runtime_state::RuntimeState;

use smithay::{
    desktop::PopupManager,
    input::{Seat, SeatState},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode as CalloopMode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_server::{Display, DisplayHandle},
    },
    wayland::idle_notify::{IdleNotifierHandler, IdleNotifierState},
};

use crate::{
    backend::{Backend, headless::HeadlessBackend, tty::TtyBackend},
    bridge::{OutputsInit, create_outputs},
    cli::{ClockKind, Options},
    ipc::IpcServer,
    protocols::Protocols,
};

fn install_signals(
    handle: &LoopHandle<'static, Nekoland>,
    signal: &LoopSignal,
) -> anyhow::Result<()> {
    let signals = smithay::reexports::calloop::signals::Signals::new(&[
        smithay::reexports::calloop::signals::Signal::SIGINT,
        smithay::reexports::calloop::signals::Signal::SIGTERM,
    ])?;
    let signal = signal.clone();
    handle.insert_source(signals, move |_, _, _| {
        signal.stop();
    })?;
    Ok(())
}

fn report_config_error(state: &mut Nekoland) {
    // The old configuration stays in effect (10 §2); the prompt only tells the
    // user the file failed to parse, details go to the log.
    crate::bridge::show_system_prompt(state, "配置有误");
}

fn install_config_watcher(state: &mut Nekoland) -> anyhow::Result<()> {
    let Some(path) = state.paths.config.clone() else {
        return Ok(());
    };
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    let Some(file_name) = path.file_name().map(OsString::from) else {
        return Ok(());
    };
    if !parent.exists() {
        return Ok(());
    }
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    let inotify = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
    inotify::add_watch(
        &inotify,
        parent,
        WatchFlags::CLOSE_WRITE | WatchFlags::MOVED_TO | WatchFlags::CREATE | WatchFlags::DELETE,
    )?;
    state.lh.insert_source(
        Generic::new(inotify, Interest::READ, CalloopMode::Level),
        move |readiness, fd, state: &mut Nekoland| {
            if readiness.readable {
                let mut buffer = [std::mem::MaybeUninit::<u8>::uninit(); 4096];
                let mut reader = inotify::Reader::new(&*fd, &mut buffer);
                let mut dirty = false;
                loop {
                    match reader.next() {
                        Ok(event) => {
                            if event
                                .file_name()
                                .is_some_and(|name| name.to_bytes() == file_name.as_bytes())
                            {
                                dirty = true;
                            }
                        }
                        Err(rustix::io::Errno::AGAIN) => break,
                        Err(rustix::io::Errno::INTR) => continue,
                        Err(error) => {
                            tracing::warn!(%error, "failed to read config watcher");
                            break;
                        }
                    }
                }
                if dirty {
                    state.timers.arm(
                        nekoland_shell::ops::TimerKey::Debounce(
                            nekoland_shell::ops::Debounce::Config,
                        ),
                        state.clock_now() + Duration::from_millis(100),
                    );
                }
            }
            Ok(PostAction::Continue)
        },
    )?;
    Ok(())
}

fn install_app_watcher(state: &mut Nekoland) -> anyhow::Result<()> {
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    let inotify = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
    let mut watched = false;
    for root in crate::apps::application_roots()
        .into_iter()
        .filter(|root| root.is_dir())
    {
        inotify::add_watch(
            &inotify,
            &root,
            WatchFlags::CLOSE_WRITE
                | WatchFlags::MOVED_TO
                | WatchFlags::MOVED_FROM
                | WatchFlags::CREATE
                | WatchFlags::DELETE,
        )?;
        watched = true;
    }
    if !watched {
        return Ok(());
    }
    state.lh.insert_source(
        Generic::new(inotify, Interest::READ, CalloopMode::Level),
        |readiness, fd, state: &mut Nekoland| {
            if readiness.readable {
                let mut buffer = [std::mem::MaybeUninit::<u8>::uninit(); 4096];
                let mut reader = inotify::Reader::new(&*fd, &mut buffer);
                let mut dirty = false;
                loop {
                    match reader.next() {
                        Ok(event) => {
                            if event
                                .file_name()
                                .is_none_or(|name| name.to_bytes().ends_with(b".desktop"))
                            {
                                dirty = true;
                            }
                        }
                        Err(rustix::io::Errno::AGAIN) => break,
                        Err(rustix::io::Errno::INTR) => continue,
                        Err(error) => {
                            tracing::warn!(%error, "failed to read application watcher");
                            break;
                        }
                    }
                }
                if dirty {
                    state.timers.arm(
                        nekoland_shell::ops::TimerKey::Debounce(
                            nekoland_shell::ops::Debounce::Apps,
                        ),
                        state.clock_now() + Duration::from_millis(100),
                    );
                }
            }
            Ok(PostAction::Continue)
        },
    )?;
    Ok(())
}

fn create_backend(
    config: &nekoland_config::Config,
    options: &Options,
    dh: &DisplayHandle,
) -> anyhow::Result<Backend> {
    let backend = match crate::cli::resolve_backend(options.backend).map_err(anyhow::Error::msg)? {
        crate::cli::BackendKind::Headless => Backend::Headless(Box::new(HeadlessBackend::new(
            &options.outputs,
            options.clock,
        )?)),
        crate::cli::BackendKind::Tty | crate::cli::BackendKind::Auto => {
            Backend::Tty(Box::new(TtyBackend::new(config, dh)?))
        }
    };
    Ok(backend)
}

fn configure_graphics_protocols(
    dh: &DisplayHandle,
    backend: &Backend,
    mut protocols: Protocols,
) -> anyhow::Result<Protocols> {
    if let Backend::Tty(tty) = backend {
        use smithay::{
            backend::renderer::{ImportDma, ImportMemWl},
            wayland::{
                dmabuf::DmabufState,
                drm_syncobj::{DrmSyncobjState, supports_syncobj_eventfd},
            },
        };
        let node = tty
            .render_node
            .or_else(|| smithay::backend::drm::DrmNode::from_path(&tty.node_path).ok())
            .ok_or_else(|| anyhow::anyhow!("DRM device has no usable node"))?;
        let feedback = crate::protocols::DmabufFeedbackPair::build(
            node.dev_id(),
            tty.renderer.dmabuf_formats(),
            tty.dev_id,
            tty.outputs
                .iter()
                .flat_map(|output| output.scanout_formats.iter().copied())
                .collect::<Vec<_>>(),
        )
        .map_err(|error| anyhow::anyhow!("failed to build dmabuf feedback: {error}"))?;
        let mut dmabuf_state = DmabufState::new();
        let global =
            dmabuf_state.create_global_with_default_feedback::<Nekoland>(dh, &feedback.render);
        protocols.dmabuf = Some((dmabuf_state, global));
        protocols.dmabuf_feedback = Some(feedback);
        if supports_syncobj_eventfd(tty.drm.device_fd()) {
            protocols.drm_syncobj = Some(DrmSyncobjState::new::<Nekoland>(
                dh,
                tty.drm.device_fd().clone(),
            ));
        }
        protocols.shm.update_formats(tty.renderer.shm_formats());
    }
    Ok(protocols)
}

struct NekolandInit {
    shell: nekoland_shell::Shell,
    proto: Protocols,
    seat: Seat<Nekoland>,
    seat_state: SeatState<Nekoland>,
    backend: Backend,
    dh: DisplayHandle,
    lh: LoopHandle<'static, Nekoland>,
    loop_signal: LoopSignal,
    ipc: IpcServer,
    outputs: OutputsInit,
    wayland_socket: std::ffi::OsString,
    clock_kind: ClockKind,
    output_config_path: Option<PathBuf>,
    config_path: Option<PathBuf>,
}

pub(crate) fn xkb_config_for(
    config: &nekoland_config::KeyboardConfig,
) -> smithay::input::keyboard::XkbConfig<'_> {
    smithay::input::keyboard::XkbConfig {
        rules: &config.rules,
        model: &config.model,
        layout: &config.layout,
        variant: &config.variant,
        options: Some(config.options.clone()),
    }
}

fn create_seat(
    config: &nekoland_config::Config,
    dh: &DisplayHandle,
) -> anyhow::Result<(SeatState<Nekoland>, Seat<Nekoland>)> {
    let mut seat_state = SeatState::<Nekoland>::new();
    let mut seat: Seat<Nekoland> = seat_state.new_wl_seat(dh, "seat0");
    seat.add_keyboard(
        xkb_config_for(&config.input.keyboard),
        config.input.keyboard.repeat_delay as i32,
        config.input.keyboard.repeat_rate as i32,
    )?;
    seat.add_pointer();
    seat.add_touch();
    {
        use smithay::wayland::text_input::TextInputSeat;
        seat.text_input().set_compositor_input_method(true);
    }
    Ok((seat_state, seat))
}

fn initialize_ui(state: &mut Nekoland) -> anyhow::Result<()> {
    let (dh, lh) = (state.dh.clone(), state.lh.clone());
    state.idle_notifier = Some(IdleNotifierState::new(&dh, lh));
    state.ui.effects = Some(crate::ui_effects::UiEffects::new(state.backend.renderer())?);
    Ok(())
}

fn install_event_sources(state: &mut Nekoland, display: Display<Nekoland>) -> anyhow::Result<()> {
    let handle = state.lh.clone();
    handle.insert_source(
        Generic::new(display, Interest::READ, CalloopMode::Level),
        |readiness, display, state: &mut Nekoland| {
            if readiness.readable {
                unsafe {
                    display.get_mut().dispatch_clients(state)?;
                }
            }
            Ok(PostAction::Continue)
        },
    )?;
    let listener = state.ipc.listener_clone()?;
    handle.insert_source(
        Generic::new(listener, Interest::READ, CalloopMode::Level),
        |readiness, _, state: &mut Nekoland| {
            if readiness.readable
                && let Err(error) = state.accept_ipc()
            {
                tracing::warn!(%error, "failed to accept IPC client");
            }
            Ok(PostAction::Continue)
        },
    )?;
    Ok(())
}

fn start_services(state: &mut Nekoland, config: &nekoland_config::Config) -> anyhow::Result<()> {
    let loop_handle = state.lh.clone();
    if let Some(tty) = state.backend.tty_mut() {
        tty.install_sources(&loop_handle)?;
    }
    state.ui.cache.set_limit_mb(config.debug.icon_cache_mb);
    state.ui.set_text_cache_limit_mb(config.debug.text_cache_mb);
    crate::spawn::configure_child_log(Some(config.debug.child_log.clone()));
    crate::loader::start(
        state,
        config.ui.font.clone(),
        config.ui.font_cjk.clone(),
        config.ui.icon_theme.clone(),
    )?;
    crate::dbus::start(state)?;
    crate::xwayland::start(state);
    state.power.last_activity = state.clock_now();
    crate::power::arm_idle(state);
    crate::bridge::run_startup_services(state);
    Ok(())
}

pub struct Nekoland {
    pub shell: nekoland_shell::Shell,
    pub timers: nekoland_shell::time::TimerService,
    pub handles: crate::handles::Handles,
    pub proto: Protocols,
    pub seat: Seat<Self>,
    pub seat_state: SeatState<Self>,
    pub backend: Backend,
    pub shell_out: nekoland_shell::UpdateOutput,
    pub frame_input: nekoland_shell::FrameInput,
    pub dh: DisplayHandle,
    pub lh: LoopHandle<'static, Nekoland>,
    pub loop_signal: LoopSignal,
    pub popups: PopupManager,
    pub idle_notifier: Option<IdleNotifierState<Nekoland>>,
    pub runtime: RuntimeState,
}

impl std::ops::Deref for Nekoland {
    type Target = RuntimeState;

    fn deref(&self) -> &Self::Target {
        &self.runtime
    }
}

impl std::ops::DerefMut for Nekoland {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.runtime
    }
}

impl Nekoland {
    pub fn new(
        event_loop: &mut EventLoop<'static, Nekoland>,
        options: &Options,
    ) -> anyhow::Result<Self> {
        let config = nekoland_config::load(options.config.as_deref())?;
        crate::bridge::validate_runtime_bindings(&config).map_err(anyhow::Error::msg)?;
        let display: Display<Self> = Display::new()?;
        let dh = display.handle();

        let (seat_state, seat) = create_seat(&config, &dh)?;

        let backend = create_backend(&config, options, &dh)?;
        let proto = configure_graphics_protocols(&dh, &backend, Protocols::new(&dh))?;
        let saved_osk = crate::osk_state::state_path()
            .and_then(|path| crate::osk_state::load_state(&path).ok())
            .unwrap_or_default();
        let user_layouts = crate::osk_state::load_user_layouts()
            .into_values()
            .collect();
        let clock_mode = match options.clock {
            ClockKind::Real => nekoland_shell::time::ClockMode::Real,
            ClockKind::Manual => nekoland_shell::time::ClockMode::Manual,
        };
        let mut shell =
            nekoland_shell::Shell::new(config.clone(), saved_osk, user_layouts, clock_mode);

        let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let wayland_name =
            crate::protocols::initialize_socket(event_loop, options.socket.as_deref())?;
        let wayland_socket_name = wayland_name.to_string_lossy().into_owned();
        let ipc = IpcServer::bind(&runtime_dir, &wayland_socket_name)?;

        let OutputsInit {
            outputs,
            output_entities,
            output_globals,
            redraw,
        } = create_outputs(&mut shell, &backend, &dh, &config);

        let loop_signal = event_loop.get_signal();
        let handle = event_loop.handle();
        let mut state = Self::from_init(NekolandInit {
            shell,
            proto,
            seat,
            seat_state,
            backend,
            dh: dh.clone(),
            lh: handle.clone(),
            loop_signal,
            ipc,
            outputs: OutputsInit {
                outputs,
                output_entities,
                output_globals,
                redraw,
            },
            wayland_socket: wayland_name,
            clock_kind: options.clock,
            output_config_path: options.config.clone(),
            config_path: options
                .config
                .clone()
                .or_else(nekoland_config::default_path),
        });

        initialize_ui(&mut state)?;
        state.input.parsed_bindings = crate::bridge::parse_bindings(&config);
        install_signals(&state.lh, &state.loop_signal)?;
        install_config_watcher(&mut state)?;
        install_app_watcher(&mut state)?;
        install_event_sources(&mut state, display)?;
        state
            .apply_output_config(&config)
            .map_err(anyhow::Error::msg)?;
        start_services(&mut state, &config)?;
        Ok(state)
    }

    fn from_init(init: NekolandInit) -> Self {
        Self {
            shell: init.shell,
            timers: nekoland_shell::time::TimerService::default(),
            handles: crate::handles::Handles::default(),
            proto: init.proto,
            seat: init.seat,
            seat_state: init.seat_state,
            backend: init.backend,
            shell_out: nekoland_shell::UpdateOutput::default(),
            frame_input: nekoland_shell::FrameInput::default(),
            dh: init.dh,
            lh: init.lh,
            loop_signal: init.loop_signal,
            popups: PopupManager::default(),
            idle_notifier: None,
            runtime: RuntimeState {
                ipc: crate::ipc_runtime::IpcRuntime::new(init.ipc, init.wayland_socket),
                loop_timer: crate::loop_timer::LoopTimer::default(),
                outputs: crate::bridge::OutputRuntime {
                    outputs: init.outputs.outputs,
                    output_entities: init.outputs.output_entities,
                    output_globals: init.outputs.output_globals,
                    redraw: init.outputs.redraw,
                    ..Default::default()
                },
                clock: crate::runtime_config::ClockRuntime {
                    kind: init.clock_kind,
                    manual: Duration::ZERO,
                },
                debug: crate::bridge::DebugRuntime::default(),
                paths: crate::runtime_config::RuntimePaths {
                    config: init.config_path,
                    output_config: init.output_config_path,
                },
                power: crate::bridge::PowerState::default(),
                input: crate::bridge::InputState::default(),
                decorations: crate::state::runtime_state::DecorationRuntime::default(),
                transaction: crate::bridge::TransactionRuntime::default(),
                rotation_animation: crate::bridge::RotationAnimation::default(),
                session: crate::bridge::SessionRuntime::default(),
                services: crate::services::ServiceHandles::default(),
                ui: crate::ui_runtime::UiRuntime::default(),
                ime: crate::bridge::ImeRuntime::default(),
                lock: crate::bridge::LockRuntime::default(),
                system: crate::bridge::SystemRuntime::default(),
            },
        }
    }

    pub fn after_dispatch(&mut self) {
        crate::bridge::process_activity(self);
        crate::bridge::process_pending_ui_actions(self);
        let now = self.clock_now();
        for key in self.timers.remove_due(now) {
            self.dispatch_backend_timer(key);
        }
        let next_present = self.frame_next_present(now);
        self.frame_input.now = now;
        self.frame_input.next_present.clear();
        self.frame_input.next_present.extend(next_present);
        let frame_input = std::mem::take(&mut self.frame_input);
        self.shell.update(&frame_input, &mut self.shell_out);
        self.frame_input = frame_input;
        crate::runtime::focus(self);
        crate::bridge::log_keyboard_focus(self);
        crate::bridge::apply_update(self);
        crate::bridge::refresh_fcitx_availability(self);
        crate::bridge::sync_fcitx_osk_mode(self);
        crate::bridge::sync_accelerometer(self);
        self.arm_clock_timer();
        self.rearm_timer();
        let _ = self.dh.flush_clients();
        self.debug.stats.loop_iterations = self.debug.stats.loop_iterations.saturating_add(1);
    }

    fn dispatch_backend_timer(&mut self, key: nekoland_shell::ops::TimerKey) {
        tracing::debug!(timer = %key.name(), "timer fired");
        match key {
            nekoland_shell::ops::TimerKey::HeadlessVBlank(id) => {
                self.on_headless_vblank(id);
            }
            nekoland_shell::ops::TimerKey::EstimatedVBlank(id) => {
                self.on_estimated_vblank(nekoland_shell::ops::TimerKey::EstimatedVBlank(id));
            }
            nekoland_shell::ops::TimerKey::TransactionDeadline(id) => {
                crate::transaction::deadline(self, id);
            }
            nekoland_shell::ops::TimerKey::Debounce(nekoland_shell::ops::Debounce::Config) => {
                if let Err(error) = self.reload_config() {
                    tracing::warn!(%error, "config reload failed");
                    report_config_error(self);
                }
            }
            nekoland_shell::ops::TimerKey::Debounce(nekoland_shell::ops::Debounce::Apps) => {
                let icon_theme = self
                    .shell
                    .world()
                    .get_resource::<nekoland_shell::ShellConfig>()
                    .map(|config| config.0.ui.icon_theme.clone())
                    .unwrap_or_default();
                crate::loader::request_app_scan(self, &icon_theme);
            }
            other => {
                if other == nekoland_shell::ops::TimerKey::Clock
                    && crate::dbus_system::battery_helper().is_some()
                {
                    crate::dbus::send(
                        self,
                        crate::dbus::DbusRequest::System(
                            crate::dbus::SystemRequest::RefreshBatteryEstimate,
                        ),
                    );
                }
                self.shell.send(nekoland_shell::time::TimerFired(other));
            }
        }
    }

    pub(crate) fn arm_clock_timer(&mut self) {
        crate::bridge::arm_clock_timer(self);
    }

    pub fn clock_now(&self) -> Duration {
        match self.clock.kind {
            ClockKind::Manual => self.clock.manual,
            ClockKind::Real => nekoland_shell::time::monotonic_now(),
        }
    }

    pub fn note_activity(&mut self) {
        self.power.last_activity = self.clock_now();
        self.power.activity_pending = true;
    }

    pub(crate) fn arm_timer_after(&mut self, key: nekoland_shell::ops::TimerKey, delay: Duration) {
        let at = self.clock_now() + delay;
        self.timers.arm(key, at);
    }

    fn frame_next_present(&self, now: Duration) -> Vec<(Entity, Duration)> {
        self.outputs
            .iter()
            .filter_map(|(entity, output)| {
                self.backend
                    .output_refresh(&output.name())
                    .map(|refresh| (*entity, now + refresh))
            })
            .collect()
    }

    fn rearm_timer(&mut self) {
        if self.clock.kind == ClockKind::Manual {
            return;
        }
        let next = self.timers.next_deadline();
        if next.is_none() {
            self.cancel_timer_registration();
            return;
        }
        let next = next.expect("deadline checked above");
        if let Some(timer) = self.loop_timer.current() {
            if timer == next {
                return;
            }
            let token = self.loop_timer.take();
            if let Some(token) = token {
                self.lh.remove(token);
            }
        }
        let now = self.clock_now();
        let timer = if next <= now {
            Timer::immediate()
        } else {
            Timer::from_duration(next.saturating_sub(now))
        };
        let token = self.lh.insert_source(timer, |_, _, state: &mut Nekoland| {
            state.on_loop_timer();
            TimeoutAction::Drop
        });
        if let Ok(token) = token {
            self.loop_timer.register(token, next);
        } else if let Err(error) = token {
            tracing::warn!(%error, "failed to register loop timer");
            self.loop_timer.clear();
        }
    }

    fn on_loop_timer(&mut self) {
        self.loop_timer.take();
    }

    fn cancel_timer_registration(&mut self) {
        if let Some(token) = self.loop_timer.take() {
            self.lh.remove(token);
        }
    }
}

impl IdleNotifierHandler for Nekoland {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        self.idle_notifier
            .as_mut()
            .expect("idle notifier initialized")
    }
}

impl Nekoland {
    pub(crate) fn update_idle_inhibition(&mut self) {
        crate::bridge::update_idle_inhibition(self);
    }
}
