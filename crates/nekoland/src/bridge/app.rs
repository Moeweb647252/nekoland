use super::*;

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

fn session_config(state: &Nekoland) -> nekoland_config::Config {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.clone())
        .unwrap_or_default()
}

/// 09 §7: inherited process environment < `[env]` < explicit cursor settings
/// (only when `[env]` does not already set them) < compositor-forced values.
fn child_environment(state: &Nekoland) -> Vec<(String, String)> {
    let config = session_config(state);
    let mut environment = Vec::new();
    let mut set = |name: &str, value: String| {
        if let Some(entry) = environment
            .iter_mut()
            .find(|(existing, _)| *existing == name)
        {
            entry.1 = value;
        } else {
            environment.push((name.to_owned(), value));
        }
    };
    let has_pageant = |name: &str| config.env.contains_key(name);
    for (name, value) in &config.env {
        set(name, value.clone());
    }
    if !config.ui.cursor_theme.is_empty() && !has_pageant("XCURSOR_THEME") {
        set("XCURSOR_THEME", config.ui.cursor_theme.clone());
    }
    if let Some(size) = config.ui.cursor_size
        && !has_pageant("XCURSOR_SIZE")
    {
        set("XCURSOR_SIZE", size.to_string());
    }
    // 09 §3: the compositor owns these and `[env]` cannot override them.
    set(
        "WAYLAND_DISPLAY",
        state.ipc.wayland_socket.to_string_lossy().into_owned(),
    );
    set("XDG_CURRENT_DESKTOP", "nekoland".to_owned());
    set("XDG_SESSION_TYPE", "wayland".to_owned());
    set(
        "NEKOLAND_SOCKET",
        state.ipc.server.path.to_string_lossy().into_owned(),
    );
    environment
}

pub(crate) fn application_environment(state: &Nekoland) -> Vec<(String, String)> {
    let mut environment = child_environment(state);
    if let Some(display) = crate::xwayland::display_name(state) {
        match environment.iter_mut().find(|(name, _)| name == "DISPLAY") {
            Some(entry) => entry.1 = display,
            None => environment.push(("DISPLAY".to_owned(), display)),
        }
    }
    environment
}

pub(crate) fn run_startup_services(state: &mut Nekoland) {
    let environment = child_environment(state);
    let refs: Vec<(&str, &str)> = environment
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let config = session_config(state);
    let mut names: Vec<String> = [
        "WAYLAND_DISPLAY",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
        "NEKOLAND_SOCKET",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    // 09 §7: publish the user's `[env]` alongside the compositor variables.
    for name in config.env.keys() {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    // As nekoland.service (Type=notify), READY=1 lets graphical-session.target
    // and the units behind it start, so the environment must be published
    // before that rather than racing it (09 §9).
    let notify_socket = crate::systemd::notify_socket();
    let mut systemctl = vec!["--user".to_owned(), "import-environment".to_owned()];
    systemctl.extend(names.iter().cloned());
    let mut dbus_update = vec!["--systemd".to_owned(), "DISPLAY=".to_owned()];
    dbus_update.extend(names.iter().cloned());
    let clear_systemd_display = vec![
        "--user".to_owned(),
        "unset-environment".to_owned(),
        "DISPLAY".to_owned(),
    ];
    if let Err(error) = crate::spawn::spawn_detached_with_unset(
        "systemctl",
        &clear_systemd_display,
        &[],
        &["DISPLAY"],
    ) {
        tracing::debug!(%error, "systemctl user unset-environment unavailable");
    }
    let helpers = [
        ("systemctl", systemctl),
        ("dbus-update-activation-environment", dbus_update),
    ];
    // The helpers are independent; start them together, then wait once before
    // READY=1 so the serialized startup path only blocks for the slowest.
    let mut children = Vec::new();
    for (program, args) in helpers {
        match if notify_socket.is_some() {
            crate::spawn::spawn_waitable(program, &args, &refs, &["DISPLAY"]).map(Some)
        } else {
            crate::spawn::spawn_detached_with_unset(program, &args, &refs, &["DISPLAY"])
                .map(|()| None)
        } {
            Ok(child) => children.extend(child),
            Err(error) => {
                tracing::debug!(%error, program, "session environment helper unavailable")
            }
        }
    }
    for mut child in children {
        match child.wait() {
            Ok(status) if !status.success() => {
                tracing::warn!(%status, "session environment helper failed");
            }
            Err(error) => tracing::debug!(%error, "failed to wait for session environment helper"),
            Ok(_) => {}
        }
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
        // 09 §7: a per-entry `env` layers on top of the session environment.
        let mut entry_refs = refs.clone();
        entry_refs.extend(
            entry
                .env
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        if let Some((program, args)) = entry.command.split_first()
            && let Err(error) =
                crate::spawn::spawn_detached_with_unset(program, args, &entry_refs, &["DISPLAY"])
        {
            tracing::debug!(%error, program, "autostart failed");
        }
    }
}
