use super::*;

pub(crate) fn refresh_osk_work_area(state: &mut Nekoland, output: Entity) {
    let Some(area) = desired_work_area(state, output) else {
        return;
    };
    let Some(osk) = state.shell.resource::<nekoland_shell::osk::Osk>() else {
        return;
    };
    let osk = osk.clone();
    let stage = stage_kind(state, output);
    let shrink = osk.shrinks_work_area() && matches!(stage, StageKind::Single | StageKind::Split);
    let area = if shrink {
        let screen_size = state
            .shell
            .world()
            .get::<OutputMode>(output)
            .map(|mode| mode.logical_size())
            .unwrap_or_default();
        let keyboard = nekoland_shell::osk::keyboard_rect(
            ShellRect::new(0.0, 0.0, screen_size.width, screen_size.height),
            &osk,
        );
        ShellRect::new(area.x, area.y, area.width, (keyboard.y - area.y).max(1.0))
    } else {
        area
    };
    if state
        .shell
        .world()
        .get::<WorkArea>(output)
        .is_some_and(|current| current.0 == area)
    {
        return;
    }
    crate::transaction::finish(state, "superseded by OSK");
    state.shell.set_work_area(output, area);
    state.shell.relayout();
    crate::transaction::begin(state, output, "osk resize", None);
    state.queue_redraw(output);
}

pub(crate) fn desired_work_area(state: &Nekoland, output: Entity) -> Option<ShellRect> {
    let mode = state.shell.world().get::<OutputMode>(output)?;
    let size = mode.logical_size();
    let status_height = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| {
            nekoland_shell::system::Density::resolve(
                &config.0,
                output_has_touchscreen(state, output),
                false,
            )
            .bar_height() as f64
        })
        .unwrap_or(28.0)
        .min(size.height);
    let zone = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output)
        .map(|(_, output)| layer_map_for_output(output).non_exclusive_zone())
        .map(|zone| {
            ShellRect::new(
                zone.loc.x as f64,
                zone.loc.y as f64,
                zone.size.w as f64,
                zone.size.h as f64,
            )
        })
        .or_else(|| {
            state
                .shell
                .world()
                .get::<ExclusiveZones>(output)
                .map(|zone| zone.0)
        })
        .unwrap_or_else(|| ShellRect::new(0.0, 0.0, size.width, size.height));
    let top = zone.y.max(status_height);
    let bottom = (zone.y + zone.height).min(size.height);
    Some(ShellRect::new(
        zone.x,
        top,
        zone.width,
        (bottom - top).max(1.0),
    ))
}

pub(super) fn output_has_touchscreen(state: &Nekoland, output: Entity) -> bool {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::components::InputDevices>()
        .is_some_and(|devices| {
            devices
                .touchscreens
                .values()
                .any(|mapped| *mapped == output)
        })
}

pub(crate) fn refresh_work_area(state: &mut Nekoland, output: Entity, reason: &str) {
    let Some(area) = desired_work_area(state, output) else {
        return;
    };
    if state
        .shell
        .world()
        .get::<WorkArea>(output)
        .is_some_and(|current| current.0 == area)
    {
        return;
    }
    crate::transaction::finish(state, "superseded by work area change");
    state.shell.set_work_area(output, area);
    state.shell.relayout();
    crate::transaction::begin(state, output, reason, None);
    state.queue_redraw(output);
}

pub(super) fn inject_text(state: &mut Nekoland, text: &str) {
    use smithay::input::keyboard::Keysym;
    for keysym in text.chars().map(Keysym::from_char) {
        inject_keysym(state, keysym);
    }
}

pub(super) fn inject_keysym_name(state: &mut Nekoland, name: &str) {
    use smithay::input::keyboard::xkb::keysym_from_name;
    let keysym = keysym_from_name(name, smithay::input::keyboard::xkb::KEYSYM_NO_FLAGS);
    if keysym == smithay::input::keyboard::Keysym::new(0) {
        return;
    }
    inject_keysym(state, keysym);
}

pub(super) fn inject_keysym(state: &mut Nekoland, keysym: smithay::input::keyboard::Keysym) {
    use smithay::input::{
        keyboard::FilterResult,
        keyboard::xkb::{Keycode, keysym_from_name},
    };
    let Some(keyboard) = state.seat.get_keyboard() else {
        return;
    };
    let Some((keycode, modifiers)) = resolve_keycode(state, &keyboard, keysym) else {
        tracing::debug!(?keysym, "keysym is not present in the active keymap");
        return;
    };
    let shift = modifiers & 1 != 0;
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let shift_key = shift
        .then(|| keysym_from_name("Shift_L", smithay::input::keyboard::xkb::KEYSYM_NO_FLAGS))
        .and_then(|keysym| resolve_keycode(state, &keyboard, keysym))
        .map(|(keycode, _)| keycode);
    if shift && shift_key.is_none() {
        tracing::debug!(?keysym, "keysym requires Shift but Shift_L is unavailable");
        return;
    }
    let mut send = |keycode: Keycode, key_state: KeyState| {
        let serial = smithay::utils::Serial::from(state.next_serial);
        state.next_serial = state.next_serial.saturating_add(1);
        state.last_input_serial = Some(serial);
        keyboard.input(state, keycode, key_state, serial, time, |_, _, _| {
            FilterResult::<()>::Forward
        });
    };
    if let Some(shift_key) = shift_key {
        send(shift_key, KeyState::Pressed);
    }
    send(keycode, KeyState::Pressed);
    send(keycode, KeyState::Released);
    if let Some(shift_key) = shift_key {
        send(shift_key, KeyState::Released);
    }
}

pub(super) fn resolve_keycode(
    state: &mut Nekoland,
    keyboard: &smithay::input::keyboard::KeyboardHandle<Nekoland>,
    target: smithay::input::keyboard::Keysym,
) -> Option<(smithay::input::keyboard::xkb::Keycode, u32)> {
    use smithay::input::keyboard::xkb;
    keyboard.with_xkb_state(state, |context| {
        let xkb = context.xkb().lock().ok()?;
        // SAFETY: the keymap is kept alive by the locked Xkb while we inspect it.
        let keymap = unsafe { xkb.keymap() };
        for raw in keymap.min_keycode().raw()..=keymap.max_keycode().raw() {
            let keycode = xkb::Keycode::new(raw);
            if keymap.key_get_name(keycode).is_none() {
                continue;
            }
            for layout in 0..keymap.num_layouts_for_key(keycode) {
                for level in 0..keymap.num_levels_for_key(keycode, layout) {
                    if !keymap
                        .key_get_syms_by_level(keycode, layout, level)
                        .contains(&target)
                    {
                        continue;
                    }
                    let mut masks = [0u32; 32];
                    let count = keymap.key_get_mods_for_level(keycode, layout, level, &mut masks);
                    let mask = masks[..count]
                        .iter()
                        .copied()
                        .min_by_key(|mask| mask.count_ones())
                        .unwrap_or(0);
                    return Some((keycode, mask));
                }
            }
        }
        None
    })
}

pub(crate) fn mapped_window(state: &mut Nekoland, output: Entity) {
    state.queue_redraw(output);
}

fn child_environment(state: &Nekoland) -> Vec<(&'static str, String)> {
    vec![
        (
            "WAYLAND_DISPLAY",
            state.ipc.wayland_socket.to_string_lossy().into_owned(),
        ),
        ("XDG_CURRENT_DESKTOP", "nekoland".to_owned()),
        ("XDG_SESSION_TYPE", "wayland".to_owned()),
        (
            "NEKOLAND_SOCKET",
            state.ipc.server.path.to_string_lossy().into_owned(),
        ),
    ]
}

pub(crate) fn application_environment(state: &Nekoland) -> Vec<(&'static str, String)> {
    let mut environment = child_environment(state);
    if let Some(display) = crate::xwayland::display_name(state) {
        environment.push(("DISPLAY", display));
    }
    environment
}

pub(crate) fn run_startup_services(state: &mut Nekoland) {
    let environment = child_environment(state);
    let refs: Vec<(&str, &str)> = environment
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    let names = [
        "WAYLAND_DISPLAY",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
        "NEKOLAND_SOCKET",
    ];
    // As nekoland.service (Type=notify), READY=1 lets graphical-session.target
    // and the units behind it start, so the environment must be published
    // before that rather than racing it (09 §9).
    let notify_socket = crate::systemd::notify_socket();
    let publish = |program: &str, args: &[String], env: &[(&str, &str)]| {
        if notify_socket.is_some() {
            let status = crate::spawn::run_to_completion(program, args, env, &["DISPLAY"])?;
            if !status.success() {
                tracing::warn!(program, %status, "session environment helper failed");
            }
            Ok(())
        } else {
            crate::spawn::spawn_detached_with_unset(program, args, env, &["DISPLAY"])
        }
    };
    let mut systemctl = vec!["--user".to_owned(), "import-environment".to_owned()];
    systemctl.extend(names.iter().map(|name| (*name).to_owned()));
    if let Err(error) = publish("systemctl", &systemctl, &refs) {
        tracing::debug!(%error, "systemctl user import-environment unavailable");
    }
    let clear_systemd_display = vec![
        "--user".to_owned(),
        "unset-environment".to_owned(),
        "DISPLAY".to_owned(),
    ];
    if let Err(error) = publish("systemctl", &clear_systemd_display, &[]) {
        tracing::debug!(%error, "systemctl user unset-environment unavailable");
    }
    let mut dbus_update = vec!["--systemd".to_owned(), "DISPLAY=".to_owned()];
    dbus_update.extend(names.iter().map(|name| (*name).to_owned()));
    if let Err(error) = publish("dbus-update-activation-environment", &dbus_update, &refs) {
        tracing::debug!(%error, "dbus-update-activation-environment unavailable");
    }
    if let Some(socket) = &notify_socket
        && let Err(error) = crate::systemd::notify_ready(socket)
    {
        tracing::warn!(%error, "failed to send READY=1 to the service manager");
    }
    let autostart = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.autostart.clone())
        .unwrap_or_default();
    for entry in autostart {
        if let Some((program, args)) = entry.command.split_first()
            && let Err(error) =
                crate::spawn::spawn_detached_with_unset(program, args, &refs, &["DISPLAY"])
        {
            tracing::debug!(%error, program, "autostart failed");
        }
    }
}
