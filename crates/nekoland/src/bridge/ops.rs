use nekoland_shell::ops::Op::{PointerAxis, PointerButton, PointerClick, PointerMotion};

use super::*;

pub(crate) fn apply_update(state: &mut Nekoland) {
    if let Some(transaction) = state.shell_out.transaction.as_ref()
        && let Some(output) = transaction.output
        && transaction.output_transform.is_some()
    {
        for change in &mut state.shell_out.outputs {
            if change.entity == output {
                change.transform = None;
            }
        }
    }
    if let Some(transaction) = state.shell_out.transaction.take()
        && let Some(output) = transaction.output
    {
        crate::transaction::begin(
            state,
            output,
            transaction
                .reason
                .clone()
                .unwrap_or_else(|| "layout".to_owned()),
            transaction.output_transform,
        );
    }
    apply_configures(state);
    apply_outputs(state);
    apply_ops(state);
    redraw_queued(state);
}

fn apply_configures(state: &mut Nekoland) {
    let configures = std::mem::take(&mut state.shell_out.configures);
    let mut sent = Vec::new();
    let mut acknowledged = Vec::new();
    for configure in configures {
        let Some(toplevel) = state.handles.toplevels.get(&configure.entity).cloned() else {
            continue;
        };
        toplevel.with_pending_state(|pending| {
            apply_configure_state(pending, &configure);
        });
        if let Some(serial) = toplevel.send_pending_configure() {
            sent.push((configure.entity, Some(serial)));
        }
        acknowledged.push((configure.entity, configure.size, configure.states));
    }
    for (entity, _, states) in acknowledged {
        let Some(rect) = state
            .shell
            .world()
            .get::<nekoland_shell::components::TargetRect>(entity)
            .map(|rect| rect.0)
        else {
            continue;
        };
        state.shell.mark_configured(entity, rect, states);
    }
    crate::transaction::record_configures(state, &sent);
}

fn apply_configure_state(
    pending: &mut smithay::wayland::shell::xdg::ToplevelState,
    configure: &nekoland_shell::Configure,
) {
    use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;
    use smithay::utils::{Logical, Size};

    pending.size = Some(Size::<i32, Logical>::from((
        configure.size.width.max(1.0) as i32,
        configure.size.height.max(1.0) as i32,
    )));
    pending.bounds = Some(Size::<i32, Logical>::from((
        configure.bounds.width.max(1.0) as i32,
        configure.bounds.height.max(1.0) as i32,
    )));
    pending.decoration_mode = Some(super::decoration_mode(configure.decoration));
    set_state(pending, State::Activated, configure.states.activated);
    set_state(pending, State::Maximized, configure.states.maximized);
    set_state(pending, State::Fullscreen, configure.states.fullscreen);
    set_state(pending, State::Suspended, configure.states.suspended);
    set_state(pending, State::TiledTop, configure.states.tiled.top);
    set_state(pending, State::TiledBottom, configure.states.tiled.bottom);
    set_state(pending, State::TiledLeft, configure.states.tiled.left);
    set_state(pending, State::TiledRight, configure.states.tiled.right);
}

fn set_state(
    pending: &mut smithay::wayland::shell::xdg::ToplevelState,
    state: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State,
    enabled: bool,
) {
    if enabled {
        pending.states.set(state);
    } else {
        pending.states.unset(state);
    }
}

fn apply_outputs(state: &mut Nekoland) {
    let outputs = std::mem::take(&mut state.shell_out.outputs);
    for change in outputs {
        state.apply_output_change(change);
    }
}

pub(crate) fn apply_ops(state: &mut Nekoland) {
    let ops = std::mem::take(&mut state.shell_out.ops);
    apply_op_list(state, ops);
}

pub(crate) fn apply_op_list(state: &mut Nekoland, ops: Vec<nekoland_shell::ops::Op>) {
    for op in ops {
        match op {
            nekoland_shell::ops::Op::FocusKeyboard(_) => crate::runtime::sync_keyboard_focus(state),
            nekoland_shell::ops::Op::CloseWindow(entity) => close_window(state, entity),
            nekoland_shell::ops::Op::Spawn(nekoland_shell::ops::SpawnRequest::Command {
                argv,
                activation_token,
                request_activation,
            }) => spawn_op(state, argv, activation_token, request_activation),
            nekoland_shell::ops::Op::ArmTimer(key, duration) => {
                state.arm_timer_after(key, duration);
            }
            nekoland_shell::ops::Op::ArmTimerAt(key, deadline) => {
                state.timers.arm(key, deadline);
            }
            nekoland_shell::ops::Op::DisarmTimer(key) => state.timers.disarm(&key),
            nekoland_shell::ops::Op::GesturePause(_) => {}
            nekoland_shell::ops::Op::LongPress(slot) => {
                crate::bridge::osk_long_press(state, slot);
            }
            nekoland_shell::ops::Op::UiRepaint(entity) => {
                let Some(_output) = state.ui.surface(entity).map(|surface| surface.output) else {
                    continue;
                };
                if let Some(surface) = state.ui.surface_mut(entity) {
                    surface.rendered.dirty = true;
                }
                state.ui.request_redraw(entity);
            }
            nekoland_shell::ops::Op::SetOutputPower { output, on, was_on } => {
                set_output_power(state, output, on, was_on)
            }
            nekoland_shell::ops::Op::SetBacklight(value) => {
                set_backlight(state, value.clamp(0.0, 1.0) as f64);
            }
            nekoland_shell::ops::Op::Dbus(request) => {
                crate::dbus::send(state, dbus_request(request));
            }
            nekoland_shell::ops::Op::Osk(output, op) => match op {
                nekoland_shell::ops::OskOp::Outcome(outcome) => {
                    crate::bridge::apply_osk_outcome(state, output, outcome);
                }
                nekoland_shell::ops::OskOp::SaveState(saved) => {
                    if let Some(path) = crate::osk_state::state_path()
                        && let Err(error) = crate::osk_state::save_state(&path, saved)
                    {
                        tracing::warn!(%error, "failed to save OSK state");
                    }
                }
            },
            nekoland_shell::ops::Op::VirtualPad(output, event) => {
                crate::bridge::inject_virtual_pad_event(state, output, event);
            }
            nekoland_shell::ops::Op::SetPower(next) => {
                crate::power::set_state(state, next);
            }
            nekoland_shell::ops::Op::StartLocker => start_locker(state),
            nekoland_shell::ops::Op::Screenshot { output, path } => {
                let output_name = state
                    .outputs
                    .output_entities
                    .iter()
                    .find_map(|(name, entity)| (*entity == output).then(|| name.clone()));
                if let Err(error) = screenshot(state, output_name.as_deref(), &path) {
                    tracing::warn!(%error, "screenshot failed");
                }
            }
            nekoland_shell::ops::Op::SystemPrompt(text) => {
                crate::bridge::show_system_prompt(state, &text);
            }
            nekoland_shell::ops::Op::OpenPath(path) => {
                let directory = path.parent().unwrap_or(&path);
                let args = vec![directory.to_string_lossy().into_owned()];
                if let Err(error) = crate::spawn::spawn_detached("xdg-open", &args, &[]) {
                    tracing::warn!(%error, path = %path.display(), "failed to open path");
                }
            }
            nekoland_shell::ops::Op::SaveLaunchpadState { order, hidden } => {
                if let Err(error) = crate::apps::save_state(order, hidden) {
                    tracing::warn!(%error, "failed to save launchpad state");
                }
            }
            nekoland_shell::ops::Op::Quit => state.loop_signal.stop(),
            nekoland_shell::ops::Op::GestureFinished(_) => {}
            nekoland_shell::ops::Op::GestureProgress(_progress) => {}
            nekoland_shell::ops::Op::ControlCenterProgress(_progress) => {}
            PointerMotion { output, dx, dy } => pointer_motion_from_touchpad(state, output, dx, dy),
            PointerClick { output, x, y } => pointer_click_from_touchpad(state, output, x, y),
            PointerButton {
                output,
                button,
                pressed,
            } => pointer_button_from_touchpad(state, output, button, pressed),
            PointerAxis { output, dx, dy } => pointer_axis_from_touchpad(state, output, dx, dy),
            _ => {}
        }
    }
}

fn spawn_op(
    state: &mut Nekoland,
    argv: Vec<String>,
    mut activation_token: Option<String>,
    request_activation: bool,
) {
    if activation_token.is_none() && request_activation {
        // 05 §5 / 09 §7: compositor-initiated launches carry an external
        // xdg-activation token so the client can take focus when it maps.
        activation_token = Some(
            state
                .proto
                .activation
                .create_external_token(None)
                .0
                .as_str()
                .to_owned(),
        );
    }
    spawn_command(state, argv, activation_token);
}

fn spawn_command(state: &mut Nekoland, argv: Vec<String>, activation_token: Option<String>) {
    let Some((program, args)) = argv.split_first() else {
        return;
    };
    let mut environment = application_environment(state);
    if let Some(token) = &activation_token {
        environment.push(("XDG_ACTIVATION_TOKEN".to_owned(), token.clone()));
        environment.push(("DESKTOP_STARTUP_ID".to_owned(), token.clone()));
    }
    let refs: Vec<(&str, &str)> = environment
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    if let Err(error) = crate::spawn::spawn_detached(program, args, &refs) {
        tracing::warn!(%error, "failed to spawn child");
        show_osd(state, "应用启动失败", None, ui::OsdKind::Error);
    }
}

fn dbus_request(request: nekoland_shell::ops::DbusRequest) -> crate::dbus::DbusRequest {
    use crate::dbus::{DbusRequest, FcitxRequest, SystemRequest};
    use nekoland_shell::ops::{DbusRequest as Shell, FcitxOp as ShellFcitx};

    match request {
        Shell::Fcitx(op) => DbusRequest::Fcitx(match op {
            ShellFcitx::SelectCandidate(index) => FcitxRequest::SelectCandidate(index),
            ShellFcitx::PreviousPage => FcitxRequest::PreviousPage,
            ShellFcitx::NextPage => FcitxRequest::NextPage,
            ShellFcitx::Toggle => FcitxRequest::Toggle,
            ShellFcitx::SetVirtualKeyboardVisible(visible) => {
                FcitxRequest::SetVirtualKeyboardVisible(visible)
            }
            ShellFcitx::RefreshInputMethods => FcitxRequest::RefreshInputMethods,
            ShellFcitx::SetInputMethod(name) => FcitxRequest::SetInputMethod(name),
        }),
        Shell::SetWifi(enabled) => DbusRequest::System(SystemRequest::SetWifi(enabled)),
        Shell::SetBluetooth(enabled) => DbusRequest::System(SystemRequest::SetBluetooth(enabled)),
        Shell::ToggleMute => DbusRequest::System(SystemRequest::ToggleMute),
        Shell::ScanWifi => DbusRequest::System(SystemRequest::ScanWifi),
        Shell::SetWifiListVisible(visible) => {
            DbusRequest::System(SystemRequest::SetWifiListVisible(visible))
        }
        Shell::RefreshNetwork => DbusRequest::System(SystemRequest::RefreshNetwork),
        Shell::ConnectWifi { ssid, password } => {
            DbusRequest::System(SystemRequest::ConnectWifi { ssid, password })
        }
        Shell::ConnectBluetooth(address) => {
            DbusRequest::System(SystemRequest::ConnectBluetooth(address))
        }
        Shell::SetBrightness(value) => DbusRequest::System(SystemRequest::SetBrightness(value)),
        Shell::SetVolume(value) => DbusRequest::System(SystemRequest::SetVolume(value)),
        Shell::Suspend => DbusRequest::System(SystemRequest::Suspend),
        Shell::Logout => DbusRequest::System(SystemRequest::Logout),
        Shell::PowerOff => DbusRequest::System(SystemRequest::PowerOff),
        Shell::Reboot => DbusRequest::System(SystemRequest::Reboot),
        Shell::NotificationClose { id, reason } => DbusRequest::NotificationClose { id, reason },
        Shell::NotificationAction { id, action } => DbusRequest::NotificationAction { id, action },
    }
}

pub(crate) fn redraw_queued(state: &mut Nekoland) {
    if state.backend.tty().is_some_and(|tty| tty.paused) {
        return;
    }
    for output in std::mem::take(&mut state.shell_out.redraw) {
        state.queue_redraw(output);
    }
    for output in state.ui.take_dirty_outputs() {
        state.queue_redraw(output);
    }
    if state.debug.stats.loop_iterations == 0 {
        let outputs: Vec<Entity> = state.outputs.iter().map(|(entity, _)| *entity).collect();
        for output in outputs {
            state.queue_redraw(output);
        }
    }
    let queued: Vec<Entity> = state
        .outputs
        .redraw
        .iter()
        .filter_map(|(entity, redraw)| redraw.should_render().then_some(*entity))
        .collect();
    for output in queued {
        if let Err(error) = render_output(state, output, None) {
            tracing::warn!(%error, "render failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::{
        components::{Decoration, TargetStates, TiledEdges},
        geometry::Size as ShellSize,
    };

    fn configure(states: TargetStates) -> nekoland_shell::Configure {
        nekoland_shell::Configure {
            entity: Entity::PLACEHOLDER,
            size: ShellSize::new(600.0, 400.0),
            states,
            decoration: Decoration::default(),
            bounds: ShellSize::new(640.0, 480.0),
        }
    }

    #[test]
    fn configure_states_are_set_and_unset_together_with_bounds() {
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;

        let mut pending = smithay::wayland::shell::xdg::ToplevelState::default();
        apply_configure_state(
            &mut pending,
            &configure(TargetStates {
                activated: true,
                fullscreen: true,
                maximized: true,
                tiled: TiledEdges {
                    top: true,
                    bottom: true,
                    left: true,
                    right: true,
                },
                suspended: true,
            }),
        );
        assert!(pending.states.contains(State::Maximized));
        assert!(pending.states.contains(State::Fullscreen));
        assert!(pending.states.contains(State::TiledTop));
        assert!(pending.states.contains(State::TiledBottom));
        assert!(pending.states.contains(State::TiledLeft));
        assert!(pending.states.contains(State::TiledRight));
        assert!(pending.states.contains(State::Suspended));
        let bounds = pending.bounds.expect("bounds");
        assert_eq!((bounds.w, bounds.h), (640, 480));

        apply_configure_state(
            &mut pending,
            &configure(TargetStates {
                activated: true,
                ..TargetStates::default()
            }),
        );
        assert!(!pending.states.contains(State::Fullscreen));
        assert!(!pending.states.contains(State::Maximized));
        assert!(!pending.states.contains(State::TiledTop));
        assert!(!pending.states.contains(State::TiledBottom));
        assert!(!pending.states.contains(State::TiledLeft));
        assert!(!pending.states.contains(State::TiledRight));
        assert!(!pending.states.contains(State::Suspended));
    }
}
