use super::*;

pub(super) fn set_backlight(state: &mut Nekoland, value: f64) {
    state.power.backlight_base = value;
}

pub(super) fn apply_slider(state: &mut Nekoland, output: Entity, brightness: bool, value: f64) {
    let value = value.clamp(0.0, 1.0);
    if brightness {
        state.power.backlight_base = value;
    }
    crate::bridge::perform_ui_action(
        state,
        output,
        if brightness {
            nekoland_shell::ui::UiAction::SetBrightness((value * 100.0).round() as u8)
        } else {
            nekoland_shell::ui::UiAction::SetVolume((value * 100.0).round() as u8)
        },
    );
    state.queue_redraw(output);
}

pub(crate) fn start_locker(state: &mut Nekoland) {
    if state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SessionLock>()
        .is_some_and(|lock| {
            matches!(
                lock.state,
                nekoland_shell::system::LockState::Locking
                    | nekoland_shell::system::LockState::Locked
            )
        })
    {
        return;
    }
    let command = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.lock.command.clone())
        .unwrap_or_default();
    let Some((program, args)) = command.split_first() else {
        show_osd(state, "没有配置锁屏程序", None, ui::OsdKind::Error);
        return;
    };
    if let Some(token) = state.lock.pidfd.take() {
        state.lh.remove(token);
    }
    match crate::spawn::spawn_tracked(program, args, &[]) {
        Ok(child) => {
            watch_locker(state, &child);
            state.lock.process = Some(child);
            state.shell.send(nekoland_shell::policy::SystemMsg::Lock(
                nekoland_shell::policy::LockMsg::Locking,
            ));
        }
        Err(error) => {
            show_osd(state, "锁屏程序启动失败", None, ui::OsdKind::Error);
            tracing::warn!(%error, "failed to start locker");
        }
    }
}

fn watch_locker(state: &mut Nekoland, child: &std::process::Child) {
    use rustix::process::{Pid, PidfdFlags};
    let Ok(pid) = Pid::from_raw(child.id() as i32).ok_or(()) else {
        return;
    };
    let Ok(pidfd) = rustix::process::pidfd_open(pid, PidfdFlags::empty()) else {
        tracing::warn!("failed to open locker pidfd");
        return;
    };
    let result = state.lh.insert_source(
        smithay::reexports::calloop::generic::Generic::new(
            pidfd,
            smithay::reexports::calloop::Interest::READ,
            smithay::reexports::calloop::Mode::Level,
        ),
        |_, _, state: &mut Nekoland| {
            let was_locked = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::SessionLock>()
                .is_some_and(|lock| {
                    matches!(
                        lock.state,
                        nekoland_shell::system::LockState::Locking
                            | nekoland_shell::system::LockState::Locked
                    )
                });
            if let Some(mut child) = state.lock.process.take() {
                let _ = child.wait();
            }
            state.lock.pidfd = None;
            if was_locked {
                state.lock.surfaces.clear();
                state.shell.send(nekoland_shell::policy::SystemMsg::Lock(
                    nekoland_shell::policy::LockMsg::LockerDied,
                ));
                crate::runtime::sync_keyboard_focus(state);
                state.queue_all_outputs();
            }
            Ok(smithay::reexports::calloop::PostAction::Remove)
        },
    );
    match result {
        Ok(token) => state.lock.pidfd = Some(token),
        Err(error) => tracing::warn!(%error, "failed to watch locker process"),
    }
}

pub(super) fn confirm_lock_after_render(state: &mut Nekoland, output: Entity, had_damage: bool) {
    if !had_damage
        || !state
            .shell
            .world()
            .get_resource::<nekoland_shell::system::SessionLock>()
            .is_some_and(|lock| lock.state == nekoland_shell::system::LockState::Locking)
    {
        return;
    }
    let Some(locker) = state.lock.pending.take() else {
        return;
    };
    let _ = output;
    locker.lock();
    state.shell.send(nekoland_shell::policy::SystemMsg::Lock(
        nekoland_shell::policy::LockMsg::Locked,
    ));
}

pub(crate) fn locker_configured(state: &Nekoland) -> bool {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .is_some_and(|config| !config.0.lock.command.is_empty())
}
