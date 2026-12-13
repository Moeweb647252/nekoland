use crate::cli::ClockKind;
use bevy_ecs::prelude::*;
use nekoland_ipc::{Command, OutputInfo, Rect, ScreenshotCommand, StageCommand, Stats, WindowInfo};
use smithay::reexports::calloop::{Interest, Mode as CalloopMode, PostAction, generic::Generic};

use super::*;

trait Pipe: Sized {
    fn pipe<T>(self, function: impl FnOnce(Self) -> T) -> T {
        function(self)
    }
}

impl<T> Pipe for T {}

#[derive(Clone, Copy)]
enum EntityArg {
    Valid(Entity),
    Invalid,
}

fn entity_arg(bits: u64) -> EntityArg {
    crate::bridge::entity_from_bits(bits).map_or(EntityArg::Invalid, EntityArg::Valid)
}

type WorldDump = (
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
);

fn dump_world_state(state: &mut Nekoland) -> WorldDump {
    let Nekoland { shell, runtime, .. } = state;
    let world = shell.world();
    let windows = dump_windows(world);
    let outputs = dump_outputs(world, &state.backend.disabled_outputs());
    let ui_nodes = dump_ui(world, runtime.ui.widgets());
    let snap_previews = dump_snap_previews(world);
    let visuals = dump_visuals(world);
    (windows, outputs, ui_nodes, snap_previews, visuals)
}

fn dump_snap_previews(world: &World) -> Vec<serde_json::Value> {
    world
        .try_query::<(Entity, &nekoland_shell::components::SnapPreview)>()
        .map(|mut query| {
            query
                .iter(world)
                .map(|(entity, preview)| {
                    serde_json::json!({
                        "window": entity.to_bits(),
                        "left": preview.left,
                        "maximized": preview.maximized,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

fn dump_visuals(world: &World) -> Vec<serde_json::Value> {
    world
        .try_query::<(Entity, &nekoland_shell::components::Visual)>()
        .map(|mut query| {
            query
                .iter(world)
                .map(|(entity, visual)| {
                    serde_json::json!({
                        "window": entity.to_bits(),
                        "offset": [visual.offset.x, visual.offset.y],
                        "scale": visual.scale,
                        "alpha": visual.alpha,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

fn rotation_snapshots(
    snapshots: &[crate::bridge::transaction_state::RotationSnapshot],
) -> serde_json::Value {
    serde_json::json!(
        snapshots
            .iter()
            .map(|snapshot| {
                serde_json::json!({
                    "output": snapshot.output.to_bits(),
                    "angle": snapshot.angle(),
                    "opacity": snapshot.opacity(),
                    "animating": snapshot.is_animating(),
                    "progress": snapshot
                        .driver
                        .as_ref()
                        .map_or(0.0, nekoland_shell::animation::MotionDriver::position),
                    "sampled": snapshot.sampled.as_millis(),
                })
            })
            .collect::<Vec<_>>()
    )
}

struct WorldSnapshot {
    config: nekoland_shell::config::Config,
    control_center: nekoland_shell::ControlCenter,
    notification_center: nekoland_shell::system::NotificationPanel,
    launchpad: nekoland_shell::apps::Launchpad,
    app_list: nekoland_shell::apps::AppList,
    switcher: nekoland_shell::switcher::Switcher,
    input: serde_json::Value,
    ui_stats: serde_json::Value,
    transaction: serde_json::Value,
    windows: Vec<serde_json::Value>,
    outputs: Vec<serde_json::Value>,
    ui_nodes: Vec<serde_json::Value>,
    snap_previews: Vec<serde_json::Value>,
    visuals: Vec<serde_json::Value>,
}

impl Nekoland {
    pub fn accept_ipc(&mut self) -> anyhow::Result<()> {
        if let Some(id) = self.ipc.accept()? {
            let stream = self
                .ipc
                .connection_stream(id)?
                .ok_or_else(|| anyhow::anyhow!("ipc client missing"))?;
            let token = self.lh.insert_source(
                Generic::new(stream, Interest::READ, CalloopMode::Level),
                move |readiness, _, state: &mut Nekoland| {
                    if readiness.readable {
                        state.handle_ipc_connection(id);
                    }
                    Ok(PostAction::Continue)
                },
            )?;
            self.ipc.sources.insert(id, token);
        }
        Ok(())
    }

    pub fn handle_ipc_connection(&mut self, id: u64) {
        let (requests, eof) = match self.ipc.read_requests(id) {
            Ok(result) => result,
            Err(error) => {
                tracing::debug!(%error, "ipc read failed");
                self.remove_ipc_client(id);
                return;
            }
        };
        for request in requests {
            let response = self.handle_command(request.id, request.cmd);
            self.ipc.respond(id, response);
        }
        if eof {
            self.remove_ipc_client(id);
        }
    }

    fn remove_ipc_client(&mut self, id: u64) {
        if let Some(token) = self.ipc.sources.remove(&id) {
            self.lh.remove(token);
        }
        self.ipc.remove(id);
    }

    pub fn handle_command(&mut self, id: u64, command: Command) -> nekoland_ipc::Response {
        match command {
            Command::Version => nekoland_ipc::Response::ok(
                id,
                serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "smithay": "54cf9c10fe214066f2e69f43784aafde0d921682",
                    "protocol": nekoland_ipc::PROTOCOL_VERSION,
                }),
            ),
            Command::Outputs => nekoland_ipc::Response::ok(id, self.outputs_info()),
            Command::Windows => nekoland_ipc::Response::ok(id, self.windows_info()),
            Command::Screenshot(ScreenshotCommand { output, path }) => {
                match crate::bridge::screenshot(self, output.as_deref(), &path) {
                    Ok(()) => nekoland_ipc::Response::empty(id),
                    Err(error) => nekoland_ipc::Response::err(id, error.to_string()),
                }
            }
            Command::Stats => nekoland_ipc::Response::ok(id, self.stats_json()),
            Command::Quit => {
                self.loop_signal.stop();
                nekoland_ipc::Response::empty(id)
            }
            Command::ClockAdvance { ms } => self.clock_advance(id, ms),
            Command::Close { id: window_id } => match entity_arg(window_id) {
                EntityArg::Valid(entity) => {
                    crate::bridge::close_window(self, entity);
                    nekoland_ipc::Response::empty(id)
                }
                EntityArg::Invalid => nekoland_ipc::Response::err(id, "no such window"),
            },
            Command::Spawn { argv } => self.spawn(id, argv),
            Command::Stage(command) => self.handle_stage_command(id, command),
            Command::Launchpad { action } => {
                let request = match action {
                    nekoland_ipc::LaunchpadCommand::Show => {
                        nekoland_shell::policy::LaunchpadRequest::Show
                    }
                    nekoland_ipc::LaunchpadCommand::Hide => {
                        nekoland_shell::policy::LaunchpadRequest::Hide
                    }
                    nekoland_ipc::LaunchpadCommand::Toggle => {
                        nekoland_shell::policy::LaunchpadRequest::Toggle
                    }
                };
                self.shell
                    .send(nekoland_shell::policy::InputCmd::Launchpad(request));
                nekoland_ipc::Response::empty(id)
            }
            Command::Inject(inject) => match crate::bridge::inject(self, inject) {
                Ok(()) => nekoland_ipc::Response::empty(id),
                Err(error) => nekoland_ipc::Response::err(id, error),
            },
            Command::Osk(command) => self.handle_osk_command(id, command),
            Command::VirtualPad(command) => self.handle_virtual_pad_command(id, command),
            Command::ReloadConfig => match self.reload_config() {
                Ok(()) => nekoland_ipc::Response::empty(id),
                Err(error) => nekoland_ipc::Response::err(id, error),
            },
            Command::Focus { id: window_id } => match entity_arg(window_id) {
                EntityArg::Valid(entity) if self.shell.world().get_entity(entity).is_ok() => {
                    crate::bridge::focus_window(self, entity);
                    nekoland_ipc::Response::empty(id)
                }
                _ => nekoland_ipc::Response::err(id, "no such window"),
            },
            Command::MoveWindow {
                id: window_id,
                output,
            } => match entity_arg(window_id) {
                EntityArg::Valid(entity) => crate::bridge::move_window(self, entity, &output),
                EntityArg::Invalid => Err("no such window".to_owned()),
            }
            .map(|()| nekoland_ipc::Response::empty(id))
            .unwrap_or_else(|error| nekoland_ipc::Response::err(id, error)),
            Command::Rotate { output, transform } => {
                crate::bridge::rotate_output(self, &output, transform)
                    .map(|()| nekoland_ipc::Response::empty(id))
                    .unwrap_or_else(|error| nekoland_ipc::Response::err(id, error))
            }
            Command::RotationLock { on } => {
                self.shell
                    .send(nekoland_shell::policy::InputCmd::SetRotationLock(on));
                nekoland_ipc::Response::empty(id)
            }
            Command::Dump => nekoland_ipc::Response::ok(id, self.dump_world()),
        }
    }

    fn clock_advance(&mut self, id: u64, ms: u64) -> nekoland_ipc::Response {
        if self.clock.kind != ClockKind::Manual {
            return nekoland_ipc::Response::err(id, "clock advance requires manual clock");
        }
        self.clock.manual += Duration::from_millis(ms);
        nekoland_ipc::Response::empty(id)
    }

    fn spawn(&mut self, id: u64, argv: Vec<String>) -> nekoland_ipc::Response {
        let Some((program, args)) = argv.split_first() else {
            return nekoland_ipc::Response::err(id, "empty argv");
        };
        let environment = crate::bridge::application_environment(self);
        let refs: Vec<(&str, &str)> = environment
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        match crate::spawn::spawn_detached(program, args, &refs) {
            Ok(()) => nekoland_ipc::Response::empty(id),
            Err(error) => nekoland_ipc::Response::err(id, error.to_string()),
        }
    }

    fn handle_osk_command(
        &mut self,
        id: u64,
        command: nekoland_ipc::OskCommand,
    ) -> nekoland_ipc::Response {
        if self.outputs.is_empty() {
            return nekoland_ipc::Response::err(id, "no outputs");
        }
        match command {
            nekoland_ipc::OskCommand::Show => {
                self.shell.send(nekoland_shell::policy::OskCmd::Show);
            }
            nekoland_ipc::OskCommand::Hide => {
                self.shell.send(nekoland_shell::policy::OskCmd::Hide);
            }
            nekoland_ipc::OskCommand::Toggle => {
                self.shell.send(nekoland_shell::policy::OskCmd::Toggle);
            }
        }
        nekoland_ipc::Response::empty(id)
    }

    fn handle_virtual_pad_command(
        &mut self,
        id: u64,
        command: nekoland_ipc::VirtualPadCommand,
    ) -> nekoland_ipc::Response {
        let current = self
            .shell
            .world()
            .get_resource::<nekoland_shell::virtual_pad::VirtualPad>()
            .is_some_and(|pad| pad.enabled);
        let next = match command {
            nekoland_ipc::VirtualPadCommand::Show => {
                self.shell
                    .send(nekoland_shell::policy::VirtualPadCmd::Enable);
                true
            }
            nekoland_ipc::VirtualPadCommand::Hide => {
                self.shell
                    .send(nekoland_shell::policy::VirtualPadCmd::Disable);
                false
            }
            nekoland_ipc::VirtualPadCommand::Toggle => {
                self.shell
                    .send(nekoland_shell::policy::VirtualPadCmd::Toggle);
                !current
            }
            nekoland_ipc::VirtualPadCommand::Status => current,
        };
        let atlas_gen = self
            .outputs
            .first()
            .and_then(|(entity, _)| self.ui.virtual_pad(*entity))
            .map_or(0, |cache| cache.atlas_gen);
        nekoland_ipc::Response::ok(
            id,
            serde_json::json!({
                "enabled": next,
                "atlas_gen": atlas_gen,
            }),
        )
    }

    fn outputs_info(&mut self) -> Vec<OutputInfo> {
        let mut infos: Vec<OutputInfo> = self
            .outputs
            .iter()
            .filter_map(|(entity, output)| {
                let info = self
                    .shell
                    .world()
                    .get::<nekoland_shell::components::OutputInfo>(*entity)?;
                let mode = self
                    .shell
                    .world()
                    .get::<nekoland_shell::components::OutputMode>(*entity)?;
                let area = self.shell.world().get::<WorkArea>(*entity)?;
                let stage = self.shell.world().get::<OutputStage>(*entity)?;
                Some(OutputInfo {
                    name: info.name.clone(),
                    make: info.make.clone(),
                    model: info.model.clone(),
                    size_mm: info.size_mm,
                    internal: info.internal,
                    enabled: true,
                    mode: format!(
                        "{}x{}@{}",
                        mode.size_px.width,
                        mode.size_px.height,
                        mode.refresh_mhz / 1000
                    ),
                    scale: mode.scale.to_f64(),
                    transform: transform_name(output.current_transform()).to_owned(),
                    work_area: Rect::new(
                        area.0.x as i32,
                        area.0.y as i32,
                        area.0.width as i32,
                        area.0.height as i32,
                    ),
                    stage: stage_name(stage.0.mode.kind()).to_owned(),
                })
            })
            .collect();
        // 06 §10: a disabled output keeps its connector/headless spec and
        // still shows up here, so `msg outputs` explains why it is missing.
        for cached in self.backend.disabled_outputs() {
            infos.push(OutputInfo {
                name: cached.name,
                make: cached.make,
                model: cached.model,
                size_mm: cached.size_mm,
                internal: cached.internal,
                enabled: false,
                mode: format!(
                    "{}x{}@{}",
                    cached.mode.size.w,
                    cached.mode.size.h,
                    cached.mode.refresh / 1000
                ),
                scale: cached.scale,
                transform: transform_name(cached.transform).to_owned(),
                work_area: Rect::new(0, 0, 0, 0),
                stage: "disabled".to_owned(),
            });
        }
        infos
    }

    pub(crate) fn reload_config(&mut self) -> Result<(), String> {
        let config = nekoland_config::load(self.paths.output_config.as_deref())
            .map_err(|error| error.to_string())?;
        crate::bridge::validate_runtime_bindings(&config)?;
        self.runtime.rotation_animation.set_config(
            nekoland_shell::animation::SpringConfig::from_config(&config.animation),
        );
        self.shell
            .send(nekoland_shell::policy::SystemMsg::ConfigReloaded(
                config.clone(),
            ));
        crate::loader::reload_fonts(self, config.ui.font.clone(), config.ui.font_cjk.clone());
        crate::loader::request_app_scan(self, &config.ui.icon_theme);
        self.ui.cache.clear_icon_paths();
        self.ui.cache.set_limit_mb(config.debug.icon_cache_mb);
        self.ui.set_text_cache_limit_mb(config.debug.text_cache_mb);
        self.ui.cache.trim_to_limit();
        self.reload_keyboard(&config);
        self.apply_libinput_config(&config.input);
        self.input.parsed_bindings = crate::bridge::parse_bindings(&config);
        self.apply_output_config(&config)?;
        self.queue_all_outputs();
        Ok(())
    }

    fn reload_keyboard(&mut self, config: &nekoland_config::Config) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let xkb = crate::state::xkb_config_for(&config.input.keyboard);
        if let Err(error) = keyboard.set_xkb_config(self, xkb) {
            tracing::warn!(%error, "failed to apply keyboard config");
        }
        keyboard.change_repeat_info(
            config.input.keyboard.repeat_rate as i32,
            config.input.keyboard.repeat_delay as i32,
        );
    }

    fn handle_stage_command(&mut self, id: u64, command: StageCommand) -> nekoland_ipc::Response {
        match command {
            StageCommand::Canvas => {
                for entity in self
                    .outputs
                    .iter()
                    .map(|(entity, _)| *entity)
                    .collect::<Vec<_>>()
                {
                    self.shell
                        .send(nekoland_shell::policy::StageCmd::ExitOverview { output: entity });
                }
                nekoland_ipc::Response::empty(id)
            }
            StageCommand::Overview => {
                self.stage_overview();
                nekoland_ipc::Response::empty(id)
            }
            StageCommand::Single { id: window_id } => self.stage_single(id, window_id),
            StageCommand::Split {
                first,
                second,
                ratio,
            } => self.stage_split(id, first, second, ratio),
        }
    }

    fn stage_overview(&mut self) {
        let outputs: Vec<Entity> = self.outputs.iter().map(|(entity, _)| *entity).collect();
        for entity in outputs {
            self.shell
                .send(nekoland_shell::policy::StageCmd::ShowOverview { output: entity });
        }
    }

    fn stage_single(&mut self, id: u64, window_id: u64) -> nekoland_ipc::Response {
        let EntityArg::Valid(entity) = entity_arg(window_id) else {
            return nekoland_ipc::Response::err(id, "no such window");
        };
        let Some(output) = self.shell.world().get::<OnOutput>(entity).map(|on| on.0) else {
            return nekoland_ipc::Response::err(id, "window has no output");
        };
        crate::transaction::finish(self, "superseded by single");
        self.shell.send(nekoland_shell::policy::StageCmd::Maximize {
            output,
            window: entity,
        });
        nekoland_ipc::Response::empty(id)
    }

    fn stage_split(
        &mut self,
        id: u64,
        first: u64,
        second: u64,
        ratio: Option<nekoland_ipc::SplitRatio>,
    ) -> nekoland_ipc::Response {
        let (EntityArg::Valid(first), EntityArg::Valid(second)) =
            (entity_arg(first), entity_arg(second))
        else {
            return nekoland_ipc::Response::err(id, "no such window");
        };
        let Some(output) = self.shell.world().get::<OnOutput>(first).map(|on| on.0) else {
            return nekoland_ipc::Response::err(id, "window has no output");
        };
        crate::transaction::finish(self, "superseded by split");
        let ratio = match ratio {
            Some(nekoland_ipc::SplitRatio::Third) => nekoland_shell::stage::Ratio::ONE_THIRD,
            Some(nekoland_ipc::SplitRatio::TwoThirds) => nekoland_shell::stage::Ratio::TWO_THIRDS,
            Some(nekoland_ipc::SplitRatio::Half) | None => nekoland_shell::stage::Ratio::ONE_HALF,
        };
        self.shell.send(nekoland_shell::policy::StageCmd::Split {
            output,
            first,
            second,
            ratio,
        });
        nekoland_ipc::Response::empty(id)
    }

    fn dump_world(&mut self) -> serde_json::Value {
        let mut value = self.dump_status();
        self.insert_world_state(value.as_object_mut().expect("dump object"));
        value
    }

    fn dump_status(&mut self) -> serde_json::Value {
        let osd = self
            .shell
            .world()
            .get_resource::<nekoland_shell::ui::Osd>()
            .cloned()
            .unwrap_or_default();
        let power_menu = self
            .shell
            .world()
            .get_resource::<nekoland_shell::ui::PowerMenu>()
            .cloned()
            .unwrap_or_default();
        let osk = self
            .shell
            .world()
            .get_resource::<nekoland_shell::osk::Osk>()
            .cloned()
            .unwrap_or_default();
        let notifications = self
            .shell
            .world()
            .get_resource::<nekoland_shell::system::NotificationCenter>()
            .cloned()
            .unwrap_or_default();
        let notification_banner = self
            .shell
            .world()
            .get_resource::<nekoland_shell::system::NotificationBanner>()
            .cloned()
            .unwrap_or_default();
        let system = self
            .shell
            .world()
            .get_resource::<nekoland_shell::system::SystemStatus>()
            .cloned()
            .unwrap_or_default();
        let control_center = self
            .shell
            .world()
            .get_resource::<nekoland_shell::ControlCenter>()
            .cloned()
            .unwrap_or_default();
        let power = self
            .shell
            .world()
            .get_resource::<nekoland_shell::system::Power>()
            .copied()
            .unwrap_or_default();
        let lock = self
            .shell
            .world()
            .get_resource::<nekoland_shell::system::SessionLock>()
            .copied()
            .unwrap_or_default();
        let xwayland = self.session.xwayland.as_ref().map(|xwayland| {
            serde_json::json!({
                "display": xwayland.display,
                "running": xwayland.running,
                "satellite": xwayland.satellite,
            })
        });
        let osk_json = self.dump_osk(&osk);
        let internal_field = self.dump_internal_field();
        dump_system(DumpSystemInput {
            system: &system,
            control_center,
            power,
            idle_inhibited: !self.idle_inhibitors.is_empty(),
            lock,
            locker_pid: self.lock.process.as_ref().map(|locker| locker.id()),
            osd: &osd,
            power_menu: &power_menu,
            notifications: &notifications,
            banner: &notification_banner,
            xwayland,
            osk: osk_json,
            internal_field,
        })
    }

    fn insert_world_state(&mut self, object: &mut serde_json::Map<String, serde_json::Value>) {
        let snapshot = self.world_snapshot();
        self.insert_ui_sections(object, &snapshot);
        self.insert_render_sections(object, &snapshot);
    }

    fn world_snapshot(&mut self) -> WorldSnapshot {
        let config = self
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.clone())
            .unwrap_or_default();
        let input_devices = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::InputDevices>()
            .cloned()
            .unwrap_or_default();
        let control_center = *self
            .shell
            .world()
            .get_resource::<nekoland_shell::ControlCenter>()
            .unwrap_or(&nekoland_shell::ControlCenter::default());
        let notification_center = self
            .shell
            .world()
            .get_resource::<nekoland_shell::system::NotificationPanel>()
            .cloned()
            .unwrap_or_default();
        let (windows, outputs, ui_nodes, snap_previews, visuals) = dump_world_state(self);
        let launchpad = self
            .shell
            .world()
            .get_resource::<nekoland_shell::apps::Launchpad>()
            .cloned()
            .unwrap_or_default();
        let app_list = self
            .shell
            .world()
            .get_resource::<nekoland_shell::apps::AppList>()
            .cloned()
            .unwrap_or_default();
        let switcher = self
            .shell
            .world()
            .get_resource::<nekoland_shell::switcher::Switcher>()
            .copied()
            .unwrap_or_default();
        let input =
            self.augment_input_dump(dump_input(&input_devices, &self.outputs.output_entities));
        let ui_stats = self.dump_ui_stats();
        let transaction = self.dump_transaction();
        WorldSnapshot {
            config,
            control_center,
            notification_center,
            launchpad,
            app_list,
            switcher,
            input,
            ui_stats,
            transaction,
            windows,
            outputs,
            ui_nodes,
            snap_previews,
            visuals,
        }
    }

    fn augment_input_dump(&self, mut input: serde_json::Value) -> serde_json::Value {
        let active_output = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::ActiveOutput>()
            .and_then(|active| active.0)
            .and_then(|entity| {
                self.shell
                    .world()
                    .get::<nekoland_shell::components::OutputInfo>(entity)
                    .map(|info| info.name.clone())
            });
        let pointer_output = self.pointer_output.and_then(|entity| {
            self.shell
                .world()
                .get::<nekoland_shell::components::OutputInfo>(entity)
                .map(|info| info.name.clone())
        });
        let touches: Vec<serde_json::Value> = self
            .touch_outputs
            .iter()
            .map(|(slot, output)| {
                serde_json::json!({
                    "slot": slot,
                    "output": self
                        .shell
                        .world()
                        .get::<nekoland_shell::components::OutputInfo>(*output)
                        .map(|info| info.name.clone()),
                })
            })
            .collect();
        let tablet_output = self.tablet_output.and_then(|entity| {
            self.shell
                .world()
                .get::<nekoland_shell::components::OutputInfo>(entity)
                .map(|info| info.name.clone())
        });
        if let Some(object) = input.as_object_mut() {
            object.insert("active_output".to_owned(), serde_json::json!(active_output));
            object.insert(
                "pointer_output".to_owned(),
                serde_json::json!(pointer_output),
            );
            object.insert("touches".to_owned(), serde_json::json!(touches));
            object.insert("tablet_output".to_owned(), serde_json::json!(tablet_output));
        }
        input
    }

    fn insert_ui_sections(
        &self,
        object: &mut serde_json::Map<String, serde_json::Value>,
        snapshot: &WorldSnapshot,
    ) {
        use nekoland_shell::ui::{SurfaceKind, UiTransition, surface_on_output};
        let world = self.shell.world();
        let active = world
            .resource::<nekoland_shell::components::ActiveOutput>()
            .0;
        let progress = |kind| {
            active
                .and_then(|output| surface_on_output(world, output, kind))
                .and_then(|entity| world.get::<UiTransition>(entity))
                .map_or(0.0, |transition| transition.driver.position())
        };
        let WorldSnapshot {
            control_center,
            notification_center,
            launchpad,
            app_list,
            switcher,
            windows,
            ..
        } = snapshot;
        object.insert(
            "control_center".to_owned(),
            serde_json::json!({
                "open": control_center.open,
                "progress": progress(SurfaceKind::ControlCenter),
            }),
        );
        object.insert(
            "launchpad".to_owned(),
            serde_json::json!({
                "open": launchpad.open,
                "progress": progress(SurfaceKind::Launchpad),
                "page": launchpad.page,
                "query": launchpad.query,
                "context": launchpad.context_app,
                "apps": app_list.entries.iter().map(|entry| serde_json::json!({
                    "id": entry.id,
                    "name": entry.name,
                    "icon": entry.icon,
                    "icon_path": entry.icon_path,
                    "hidden": entry.hidden,
                })).collect::<Vec<_>>(),
            }),
        );
        object.insert(
            "window_list".to_owned(),
            serde_json::json!({
                "progress": progress(SurfaceKind::WindowList),
                "thumbnails": windows.iter().filter_map(|window| {
                    let id = window["id"].as_u64()?;
                    let entity = crate::bridge::entity_from_bits(id)?;
                    self.shell
                        .world()
                        .get::<nekoland_shell::components::ThumbnailRect>(entity)
                        .map(|rect| serde_json::json!({
                            "window": id,
                            "rect": [rect.0.x, rect.0.y, rect.0.width, rect.0.height],
                        }))
                }).collect::<Vec<_>>(),
            }),
        );
        object.insert(
            "switcher".to_owned(),
            serde_json::json!({
                "active": switcher.active,
                "visible": switcher.visible,
                "selected": switcher.selected,
            }),
        );
        object.insert(
            "notification_center".to_owned(),
            serde_json::json!({
                "open": notification_center.open,
                "progress": progress(SurfaceKind::NotificationCenter),
            }),
        );
    }

    #[allow(clippy::too_many_lines)]
    fn insert_render_sections(
        &self,
        object: &mut serde_json::Map<String, serde_json::Value>,
        snapshot: &WorldSnapshot,
    ) {
        let snapshots = &self.runtime.rotation_animation.snapshots;
        let WorldSnapshot {
            config,
            input,
            ui_stats,
            transaction,
            windows,
            outputs,
            ui_nodes,
            snap_previews,
            visuals,
            ..
        } = snapshot;
        object.insert("windows".to_owned(), serde_json::json!(windows));
        object.insert("snap_previews".to_owned(), serde_json::json!(snap_previews));
        object.insert("visuals".to_owned(), serde_json::json!(visuals));
        object.insert("outputs".to_owned(), serde_json::json!(outputs));
        object.insert("ui".to_owned(), serde_json::json!(ui_nodes));
        object.insert("input".to_owned(), input.clone());
        object.insert("ui_stats".to_owned(), ui_stats.clone());
        object.insert("transaction".to_owned(), transaction.clone());
        object.insert(
            "rotation_snapshot".to_owned(),
            rotation_snapshots(snapshots),
        );
        object.insert(
            "keyboard_focus".to_owned(),
            serde_json::json!(format!(
                "{:?}",
                self.shell
                    .world()
                    .get_resource::<nekoland_shell::KeyboardFocus>()
                    .copied()
                    .unwrap_or_default()
                    .0
            )),
        );
        object.insert(
            "top_bar_menu".to_owned(),
            serde_json::json!({
                "open": self
                    .shell.world()
                    .get_resource::<nekoland_shell::ui::TopBarMenu>()
                    .and_then(|menu| menu.open)
                    .map(|menu| format!("{menu:?}")),
                "opened_by": self
                    .shell.world()
                    .get_resource::<nekoland_shell::ui::TopBarMenu>()
                    .map(|menu| format!("{:?}", menu.opened_by)),
                "target": self
                    .shell.world()
                    .get_resource::<nekoland_shell::ui::TopBarMenu>()
                    .and_then(|menu| menu.target)
                    .map(|entity| entity.to_bits()),
            }),
        );
        object.insert(
            "config".to_owned(),
            serde_json::json!({
                "gestures": {
                    "bottom_edge": config.gestures.bottom_edge,
                    "top_edge": config.gestures.top_edge,
                },
                "bindings": config.bindings,
                "env": config.env,
                "ui": {
                    "wallpaper_mode": config.ui.wallpaper_mode,
                    "wallpaper_color": config.ui.wallpaper_color,
                    "notification_timeout_ms": config.ui.notification_timeout_ms,
                    "dnd": config.ui.dnd,
                    "cursor_size": config.ui.cursor_size,
                    "cursor_theme": config.ui.cursor_theme,
                },
                "touchpad_speed": config.input.touchscreen.touchpad_speed,
                "touchscreen_mode": match config.input.touchscreen.mode {
                    nekoland_config::TouchscreenMode::Mixed => "mixed",
                    nekoland_config::TouchscreenMode::Touchpad => "touchpad",
                },
                "pointer_scroll_factor": config.input.pointer.scroll_factor,
                "touchpad_scroll_factor": config.input.touchpad.scroll_factor,
                "volume_step": config.power.volume_step,
                "brightness_step": config.power.brightness_step,
            }),
        );
        object.insert(
            "ui_cache".to_owned(),
            serde_json::json!({
                "icon_bytes": self.ui.cache.icon_bytes(),
                "wallpaper_bytes": self.ui.cache.wallpaper_bytes(),
                "current_iteration": self.debug.stats.loop_iterations,
            }),
        );
        let virtual_pad_enabled = self
            .shell
            .world()
            .get_resource::<nekoland_shell::virtual_pad::VirtualPad>()
            .is_some_and(|pad| pad.enabled);
        let virtual_pad_atlas_gen = self
            .outputs
            .first()
            .and_then(|(entity, _)| self.ui.virtual_pad(*entity))
            .map_or(0, |cache| cache.atlas_gen);
        object.insert(
            "virtual_pad".to_owned(),
            serde_json::json!({
                "enabled": virtual_pad_enabled,
                "atlas_gen": virtual_pad_atlas_gen,
            }),
        );
    }

    fn dump_osk(&self, osk: &nekoland_shell::osk::Osk) -> serde_json::Value {
        let geometry = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::ActiveOutput>()
            .and_then(|active| active.0)
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
            .and_then(|entity| {
                self.shell.world().get::<OutputMode>(entity).map(|mode| {
                    nekoland_shell::osk::geometry(
                        ShellRect::new(
                            0.0,
                            0.0,
                            mode.logical_size().width,
                            mode.logical_size().height,
                        ),
                        osk,
                    )
                })
            });
        serde_json::json!({
            "visible": osk.visible,
            "mode": format!("{:?}", osk.mode),
            "form": format!("{:?}", osk.form),
            "position": osk.position.map(|position| [position.x, position.y]),
            "purpose": format!("{:?}", osk.purpose),
            "sensitive": osk.sensitive,
            "text_input_active": osk.text_input_active,
            "focused_has_text_input": osk.focused_has_text_input,
            "fcitx_available": osk.fcitx_available,
            "preedit": osk.preedit,
            "preedit_caret": osk.preedit_caret,
            "candidates": osk.candidates,
            "candidate_page": osk.candidate_page,
            "candidate_selected": osk.candidate_selected,
            "ime_name": osk.ime_name,
            "ime_group": osk.ime_group,
            "current_ime": osk.current_ime,
            "layout": osk.layout.name,
            "layer": osk.layer,
            "shift": osk.shift,
            "caps_lock": osk.caps_lock,
            "preview": if osk.sensitive {
                None
            } else {
                osk.pressed.and_then(|key| osk.label(key))
            },
            "alternate": osk.alternate.as_ref().map(|popup| {
                serde_json::json!({
                    "selected": popup.selected,
                    "options": popup.options,
                })
            }),
            "keys": geometry.map(|geometry| {
                geometry.keys.into_iter().map(|key| {
                    serde_json::json!({
                        "label": key.label,
                        "rect": Rect::new(
                            key.rect.x as i32,
                            key.rect.y as i32,
                            key.rect.width as i32,
                            key.rect.height as i32,
                        ),
                        "action": format!("{:?}", osk.action(key.id)),
                    })
                }).collect::<Vec<_>>()
            }),
        })
    }

    fn dump_internal_field(&self) -> serde_json::Value {
        self.shell
            .world()
            .get_resource::<nekoland_shell::system::InternalFocus>()
            .and_then(|focus| focus.0)
            .and_then(|entity| {
                self.shell
                    .world()
                    .get::<nekoland_shell::ui::UiTextField>(entity)
                    .map(|field| {
                        serde_json::json!({
                            "focused": true,
                            "length": field.value.chars().count(),
                            "secret": field.secret,
                        })
                    })
            })
            .unwrap_or_else(|| serde_json::json!({ "focused": false }))
    }

    fn dump_transaction(&self) -> serde_json::Value {
        self.transaction
            .transactions
            .active()
            .map(|active| {
                serde_json::json!({
                    "id": active.id,
                    "output": active.output.to_bits(),
                    "reason": active.reason,
                    "transform": active.transform.map(|transform| format!("{transform:?}")),
                })
            })
            .unwrap_or(serde_json::Value::Null)
    }

    fn dump_ui_stats(&self) -> serde_json::Value {
        let pixels: HashMap<Entity, (u32, u32)> = self.ui.top_bar_pixels().into_iter().collect();
        let texture_sizes: HashMap<Entity, (u32, u32)> =
            self.ui.top_bar_texture_sizes().into_iter().collect();
        let world = self.shell.world();
        let mut surfaces = self.ui.surface_stats();
        surfaces.sort_by_key(|surface| {
            let exiting = world
                .get::<nekoland_shell::ui::UiSurface>(surface.entity)
                .is_none()
                || world
                    .get::<nekoland_shell::ui::UiTransition>(surface.entity)
                    .is_some_and(|motion| !motion.logical_open);
            (exiting, surface.entity.to_bits())
        });
        serde_json::json!({
            "fonts_loaded": self.ui.fonts_loaded,
            "top_bar_registered": self.ui.widget_count(),
            "top_bars": self.ui.top_bar_rects().into_iter().map(|(output, rect)| {
                serde_json::json!({
                    "output": output.to_bits(),
                    "rect": Rect::new(
                        rect.x as i32,
                        rect.y as i32,
                        rect.width as i32,
                        rect.height as i32,
                    ),
                    "pixels": pixels.get(&output).map(|pixels| [pixels.0, pixels.1]),
                    "texture": texture_sizes.get(&output).map(|size| [size.0, size.1]),
                })
            }).collect::<Vec<_>>(),
            "surfaces": surfaces.into_iter().map(
                |surface| {
                    serde_json::json!({
                        "id": surface.entity.to_bits(),
                        "output": surface.output.to_bits(),
                        "kind": surface.kind.name(),
                        "rect": Rect::new(
                            surface.rect.x as i32,
                            surface.rect.y as i32,
                            surface.rect.width as i32,
                            surface.rect.height as i32,
                        ),
                        "pixels": [surface.pixels.0, surface.pixels.1],
                    })
                }
            ).collect::<Vec<_>>(),
            "egui_paints": self.ui.paint_stats().into_iter().map(
                |(output, kind, paints, total_us, max_us, last_iteration)| {
                    serde_json::json!({
                        "output": output.to_bits(),
                        "kind": kind.name(),
                        "paints": paints,
                        "total_us": total_us,
                        "max_us": max_us,
                        "last_iteration": last_iteration,
                    })
                }
            ).collect::<Vec<_>>(),
        })
    }

    fn windows_info(&mut self) -> Vec<WindowInfo> {
        let Nekoland { shell, runtime, .. } = self;
        let world = shell.world();
        let windows: Vec<_> = world
            .try_query_filtered::<
                (Entity, &AppInfo, &OnOutput, &LayoutRect, &TargetStates),
                (With<nekoland_shell::components::Window>, Without<Unmapped>),
            >()
            .map(|mut query| query.iter(world).collect())
            .unwrap_or_default();
        let output_names: HashMap<Entity, String> = runtime
            .outputs
            .iter()
            .filter_map(|(entity, _)| {
                world
                    .get::<nekoland_shell::components::OutputInfo>(*entity)
                    .map(|info| (*entity, info.name.clone()))
            })
            .collect();
        windows
            .into_iter()
            .map(|(entity, app, output, layout, states)| WindowInfo {
                id: entity.to_bits(),
                app_id: app.app_id.clone(),
                title: app.title.clone(),
                output: output_names.get(&output.0).cloned().unwrap_or_default(),
                rect: Rect::new(
                    layout.0.x as i32,
                    layout.0.y as i32,
                    layout.0.width as i32,
                    layout.0.height as i32,
                ),
                states: state_list(*states),
            })
            .collect()
    }

    fn stats_json(&mut self) -> Stats {
        let mut result = self.debug.stats.clone();
        result.armed_timers = self.timers.armed_names();
        result.registered_timers = self.loop_timer.registered();
        result.timer_registration_total = self.loop_timer.registration_total();
        result.layout_updates = self.shell.layout_updates();
        result.rss_kb = rss_kb();
        result.threads = thread_stats();
        result.frames = frame_stats(&self.backend);
        result
    }
}

struct DumpSystemInput<'a> {
    system: &'a nekoland_shell::system::SystemStatus,
    control_center: nekoland_shell::ControlCenter,
    power: nekoland_shell::system::Power,
    idle_inhibited: bool,
    lock: nekoland_shell::system::SessionLock,
    locker_pid: Option<u32>,
    osd: &'a nekoland_shell::ui::Osd,
    power_menu: &'a nekoland_shell::ui::PowerMenu,
    notifications: &'a nekoland_shell::system::NotificationCenter,
    banner: &'a nekoland_shell::system::NotificationBanner,
    xwayland: Option<serde_json::Value>,
    osk: serde_json::Value,
    internal_field: serde_json::Value,
}

fn dump_system(input: DumpSystemInput<'_>) -> serde_json::Value {
    let DumpSystemInput {
        system,
        control_center,
        power,
        idle_inhibited,
        lock,
        locker_pid,
        osd,
        power_menu,
        notifications,
        banner,
        xwayland,
        osk,
        internal_field,
    } = input;
    serde_json::json!({
        "system": {
            "battery": {
                "present": system.battery.present,
                "estimated": system.battery.estimated,
                "percent": system.battery.percent,
                "state": format!("{:?}", system.battery.state),
            },
            "network": {
                "available": system.network.available,
                "enabled": system.network.enabled,
                "connected": system.network.connected,
                "strength": system.network.strength,
                "scanning": system.network.scanning,
                "connecting": system.network.connecting,
                "networks": system.network.networks,
                "error": system.network.error,
            },
            "bluetooth": {
                "available": system.bluetooth.available,
                "enabled": system.bluetooth.enabled,
                "connected": system.bluetooth.connected,
                "devices": system.bluetooth.devices,
            },
            "volume": {
                "available": system.volume.available,
                "percent": system.volume.percent,
                "muted": system.volume.muted,
            },
            "backlight": {
                "available": system.backlight.available,
                "percent": system.backlight.percent,
            },
            "page": format!("{:?}", control_center.page),
            "password_ssid": system.password_ssid,
            "do_not_disturb": system.do_not_disturb,
        },
        "power": {
            "state": format!("{:?}", power.state),
            "inhibited": idle_inhibited,
        },
        "lock": {
            "state": format!("{:?}", lock.state),
            "pid": locker_pid,
        },
        "osd": {
            "visible": osd.visible,
            "text": osd.text,
            "value": osd.value,
        },
        "power_menu": {
            "open": power_menu.open,
        },
        "notifications": {
            "items": notifications.items.iter().map(|notification| serde_json::json!({
                "id": notification.id,
                "app_name": notification.app_name,
                "summary": notification.summary,
                "body": notification.body,
                "urgency": notification.urgency,
                "actions": notification.actions,
            })).collect::<Vec<_>>(),
            "banner": banner.visible,
            "banner_id": banner.notification.as_ref().map(|notification| notification.id),
        },
        "xwayland": xwayland,
        "osk": osk,
        "internal_field": internal_field,
    })
}

fn dump_windows(world: &bevy_ecs::prelude::World) -> Vec<serde_json::Value> {
    world
        .try_query_filtered::<(
            Entity,
            &AppInfo,
            &OnOutput,
            Option<&TargetRect>,
            Option<&LayoutRect>,
            Option<&nekoland_shell::components::ParentWindow>,
            &TargetStates,
        ), (With<nekoland_shell::components::Window>, Without<Unmapped>)>()
        .map(|mut query| {
            query
                .iter(world)
                .map(|(entity, app, output, target, layout, parent, states)| {
                    serde_json::json!({
                        "id": entity.to_bits(),
                        "app_id": app.app_id,
                        "title": app.title,
                        "output": output.0.to_bits(),
                        "parent": parent.map(|parent| parent.0.to_bits()),
                        "target": target.map(|rect| Rect::new(
                            rect.0.x as i32,
                            rect.0.y as i32,
                            rect.0.width as i32,
                            rect.0.height as i32,
                        )),
                        "layout": layout.map(|rect| Rect::new(
                            rect.0.x as i32,
                            rect.0.y as i32,
                            rect.0.width as i32,
                            rect.0.height as i32,
                        )),
                        "layout_exact": layout.map(|rect| [
                            rect.0.x,
                            rect.0.y,
                            rect.0.width,
                            rect.0.height,
                        ]),
                        "states": state_list(*states),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn dump_outputs(
    world: &bevy_ecs::prelude::World,
    disabled: &[crate::backend::DisabledOutput],
) -> Vec<serde_json::Value> {
    let mut outputs: Vec<serde_json::Value> = world
        .try_query::<(
            Entity,
            &OutputStage,
            &WorkArea,
            Option<&nekoland_shell::components::OutputInfo>,
        )>()
        .map(|mut query| {
            query
                .iter(world)
                .map(|(entity, stage, area, info)| {
                    serde_json::json!({
                    "id": entity.to_bits(),
                    "name": info.map(|info| info.name.clone()),
                    "enabled": true,
                    "stage": stage_name(stage.0.mode.kind()),
                    // 06 §10: MRU order lets tests verify that migrated
                    // windows enter at the tail rather than the foreground.
                    "mru": stage.0.recent_windows().iter().map(|window| window.to_bits()).collect::<Vec<_>>(),
                    "work_area": Rect::new(
                        area.0.x as i32,
                        area.0.y as i32,
                        area.0.width as i32,
                        area.0.height as i32,
                    ),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    for cached in disabled {
        outputs.push(serde_json::json!({
            "id": null,
            "name": cached.name,
            "enabled": false,
            "stage": "disabled",
            "work_area": Rect::new(0, 0, 0, 0),
        }));
    }
    outputs
}

fn dump_ui<'a>(
    world: &bevy_ecs::prelude::World,
    widgets: impl Iterator<Item = (nekoland_shell::ui::SurfaceKind, &'a nekoland_ui::Widget)>,
) -> Vec<serde_json::Value> {
    let _ = world;
    widgets
        .map(|(kind, widget)| {
            serde_json::json!({
                "id": 0,
                "layer": kind.layer(),
                "z": 0,
                "rect": Rect::new(
                    widget.rect.min.x as i32,
                    widget.rect.min.y as i32,
                    widget.rect.width() as i32,
                    widget.rect.height() as i32,
                ),
                "icon_rect": widget.icon_rect.map(|rect| Rect::new(
                    rect.min.x as i32,
                    rect.min.y as i32,
                    rect.width() as i32,
                    rect.height() as i32,
                )),
                "visible": true,
                "fill": null,
                "text": widget.text,
                "image": null,
                "action": widget.action_label,
            })
        })
        .collect()
}

fn dump_input(
    devices: &nekoland_shell::components::InputDevices,
    output_entities: &HashMap<String, Entity>,
) -> serde_json::Value {
    serde_json::json!({
        "physical_keyboard": devices.has_physical_keyboard(),
        "touchscreens": devices.touchscreens.iter().map(|(device, output)| {
            serde_json::json!({
                "device": device,
                "output": output_entities.iter().find_map(|(name, entity)| {
                    (*entity == *output).then_some(name.clone())
                }),
            })
        }).collect::<Vec<_>>(),
        "pointer": devices.pointer,
        "tablet_tools": devices.tablet_tools.len(),
        "touch_mode": match devices.touch_mode {
            nekoland_shell::components::TouchMode::Mixed => "mixed",
            nekoland_shell::components::TouchMode::Touchpad => "touchpad",
        },
    })
}

fn frame_stats(backend: &Backend) -> std::collections::BTreeMap<String, nekoland_ipc::FrameStats> {
    match backend {
        Backend::Headless(backend) => backend
            .outputs
            .iter()
            .map(|output| {
                (
                    output.name.clone(),
                    nekoland_ipc::FrameStats {
                        rendered: output.frames_rendered,
                        skipped: output.frames_skipped,
                        cpu_us_avg: output.cpu_us_avg(),
                        cpu_us_max: output.cpu_us_max,
                    },
                )
            })
            .collect(),
        Backend::Tty(backend) => backend
            .outputs
            .iter()
            .map(|output| {
                (
                    output.name.clone(),
                    nekoland_ipc::FrameStats {
                        rendered: output.frames_rendered,
                        skipped: output.frames_skipped,
                        cpu_us_avg: output.cpu_us_avg(),
                        cpu_us_max: output.cpu_us_max,
                    },
                )
            })
            .collect(),
    }
}

fn transform_name(transform: Transform) -> &'static str {
    match transform {
        Transform::Normal => "normal",
        Transform::_90 => "90",
        Transform::_180 => "180",
        Transform::_270 => "270",
        Transform::Flipped => "flipped",
        Transform::Flipped90 => "flipped-90",
        Transform::Flipped180 => "flipped-180",
        Transform::Flipped270 => "flipped-270",
    }
}

fn stage_name(kind: nekoland_shell::stage::StageKind) -> &'static str {
    match kind {
        nekoland_shell::stage::StageKind::Canvas => "canvas",
        nekoland_shell::stage::StageKind::Single => "single",
        nekoland_shell::stage::StageKind::Split => "split",
        nekoland_shell::stage::StageKind::Overview => "overview",
    }
}

fn state_list(states: TargetStates) -> Vec<String> {
    let mut result = Vec::new();
    if states.activated {
        result.push("activated".to_owned());
    }
    if states.fullscreen {
        result.push("fullscreen".to_owned());
    }
    if states.maximized {
        result.push("maximized".to_owned());
    }
    if states.tiled.any() {
        result.push("tiled".to_owned());
    }
    if states.suspended {
        result.push("suspended".to_owned());
    }
    result
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|text| {
            text.split_whitespace()
                .nth(1)
                .and_then(|value| value.parse::<u64>().ok())
                .map(|pages| pages * 4)
        })
        .unwrap_or(0)
}

fn thread_stats() -> Vec<nekoland_ipc::ThreadStats> {
    let mut stats = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc/self/task") else {
        return stats;
    };
    for entry in entries.flatten() {
        let tid = entry
            .file_name()
            .to_string_lossy()
            .parse::<u32>()
            .unwrap_or(0);
        let name = entry
            .path()
            .join("comm")
            .pipe(std::fs::read_to_string)
            .ok()
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
        let ctxt = entry
            .path()
            .join("status")
            .pipe(std::fs::read_to_string)
            .ok()
            .and_then(|text| {
                text.lines()
                    .find(|line| line.starts_with("voluntary_ctxt_switches:"))
                    .and_then(|line| line.split_whitespace().nth(1))
                    .and_then(|value| value.parse().ok())
            })
            .unwrap_or(0);
        stats.push(nekoland_ipc::ThreadStats {
            tid,
            name,
            voluntary_ctxt_switches: ctxt,
        });
    }
    stats
}
