use super::*;

pub(crate) fn apply_update(state: &mut Nekoland) {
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
        let size = smithay::utils::Size::<i32, smithay::utils::Logical>::from((
            configure.size.width.max(1.0) as i32,
            configure.size.height.max(1.0) as i32,
        ));
        toplevel.with_pending_state(|pending| {
            pending.size = Some(size);
            pending.decoration_mode = Some(
                smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode::ServerSide,
            );
            if configure.states.activated {
                pending.states.set(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Activated);
            } else {
                pending.states.unset(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Activated);
            }
            if configure.states.maximized {
                pending.states.set(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Maximized);
            }
            if configure.states.fullscreen {
                pending.states.set(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Fullscreen);
            }
            if configure.states.suspended {
                pending.states.set(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Suspended);
            } else {
                pending.states.unset(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Suspended);
            }
        });
        if let Some(serial) = toplevel.send_pending_configure() {
            sent.push((configure.entity, Some(serial)));
            acknowledged.push((configure.entity, configure.size, configure.states));
        }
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
            nekoland_shell::ops::Op::FocusKeyboard(target) => set_keyboard_focus(state, target),
            nekoland_shell::ops::Op::FocusWindow(window) => {
                crate::bridge::focus_window(state, window);
            }
            nekoland_shell::ops::Op::CloseWindow(entity) => close_window(state, entity),
            nekoland_shell::ops::Op::Spawn(nekoland_shell::ops::SpawnRequest::Command {
                argv,
                activation_token,
            }) => {
                if let Some((program, args)) = argv.split_first() {
                    let mut environment = application_environment(state);
                    if let Some(token) = &activation_token {
                        environment.push(("XDG_ACTIVATION_TOKEN", token.clone()));
                        environment.push(("DESKTOP_STARTUP_ID", token.clone()));
                    }
                    let refs: Vec<(&str, &str)> = environment
                        .iter()
                        .map(|(key, value)| (*key, value.as_str()))
                        .collect();
                    if let Err(error) = crate::spawn::spawn_detached(program, args, &refs) {
                        tracing::warn!(%error, "failed to spawn child");
                        show_osd(state, "应用启动失败", None, ui::OsdKind::Error);
                    }
                }
            }
            nekoland_shell::ops::Op::ArmTimer(key, duration) => {
                state.shell.arm_timer(key, duration);
            }
            nekoland_shell::ops::Op::DisarmTimer(key) => state.shell.timer_mut().disarm(&key),
            nekoland_shell::ops::Op::GesturePause(slot) => {
                crate::bridge::gesture_pause(state, slot);
            }
            nekoland_shell::ops::Op::LongPress(slot) => {
                crate::bridge::osk_long_press(state, slot);
            }
            nekoland_shell::ops::Op::UiRepaint(entity) => {
                let Some(output) = state.ui.surface(entity).map(|surface| surface.output) else {
                    continue;
                };
                if let Some(surface) = state.ui.surface_mut(entity) {
                    surface.rendered.dirty = true;
                }
                state.queue_redraw(output);
            }
            nekoland_shell::ops::Op::KeyRepeat => {
                crate::bridge::osk_key_repeat(state);
            }
            nekoland_shell::ops::Op::VolumeRepeat => {
                crate::bridge::volume_repeat(state);
            }
            nekoland_shell::ops::Op::SetOutputPower(entity, on) => {
                set_output_power(state, entity, on)
            }
            nekoland_shell::ops::Op::SetBacklight(value) => {
                set_backlight(state, value.clamp(0.0, 1.0) as f64);
            }
            nekoland_shell::ops::Op::SetPower(next) => {
                crate::power::set_state(state, next);
            }
            nekoland_shell::ops::Op::PowerTap => toggle_power(state),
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
            nekoland_shell::ops::Op::PanCanvas { output, dx, dy } => {
                crate::bridge::pan_canvas(state, output, dx, dy);
            }
            nekoland_shell::ops::Op::GestureFinished(kind) => {
                if let Some(output) = state.outputs.first().map(|(entity, _)| *entity) {
                    crate::bridge::apply_gesture(state, output, kind);
                }
            }
            nekoland_shell::ops::Op::GestureProgress(_progress) => {}
            nekoland_shell::ops::Op::ControlCenterProgress(progress) => {
                state.shell.set_control_center_progress(progress);
                state.queue_all_outputs();
            }
            nekoland_shell::ops::Op::PointerMotion { output, dx, dy } => {
                crate::bridge::pointer_motion_from_touchpad(state, output, dx, dy);
            }
            nekoland_shell::ops::Op::PointerClick { output } => {
                crate::bridge::pointer_click_from_touchpad(state, output);
            }
            _ => {}
        }
    }
}

pub(crate) fn redraw_queued(state: &mut Nekoland) {
    if state.backend.tty().is_some_and(|tty| tty.paused) {
        return;
    }
    for output in std::mem::take(&mut state.shell_out.redraw) {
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
