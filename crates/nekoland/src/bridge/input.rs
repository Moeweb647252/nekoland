use super::*;

pub(crate) fn inject(state: &mut Nekoland, command: InjectCommand) -> Result<(), String> {
    process_input_event(state, command)
}

pub(crate) fn process_input_event(
    state: &mut Nekoland,
    command: InjectCommand,
) -> Result<(), String> {
    let off = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_some_and(|power| {
            matches!(
                power.state,
                nekoland_shell::system::PowerState::Off
                    | nekoland_shell::system::PowerState::Suspending
            )
        });
    if off && !matches!(&command, InjectCommand::PowerButton(_)) {
        return Ok(());
    }
    if !off {
        state.note_activity();
    }
    match command {
        InjectCommand::Touch(touch) => inject_touch(state, touch),
        InjectCommand::Pointer(pointer) => inject_pointer(state, pointer),
        InjectCommand::Key(key) => inject_key(state, key),
        InjectCommand::Tablet(tablet) => state.process_tablet_command(tablet),
        InjectCommand::Switch(switch) => inject_switch(state, switch),
        InjectCommand::Sensor(sensor) => inject_sensor(state, sensor),
        InjectCommand::PowerButton(command) => inject_power_button(state, command),
    }
}

pub(super) fn millis_u32(duration: Duration) -> u32 {
    duration.as_millis().min(u32::MAX as u128) as u32
}

fn inject_switch(state: &mut Nekoland, command: nekoland_ipc::SwitchCommand) -> Result<(), String> {
    let message = match command {
        nekoland_ipc::SwitchCommand::TabletMode { on } => {
            nekoland_shell::policy::SystemMsg::TabletMode(on)
        }
        nekoland_ipc::SwitchCommand::Lid { closed } => {
            nekoland_shell::policy::SystemMsg::Lid(closed)
        }
    };
    state.shell.send(message);
    Ok(())
}

pub(super) fn inject_sensor(
    state: &mut Nekoland,
    command: nekoland_ipc::SensorCommand,
) -> Result<(), String> {
    let nekoland_ipc::SensorCommand::Orientation { value } = command;
    let mut rotation = *state
        .shell
        .world()
        .get_resource::<nekoland_shell::Rotation>()
        .unwrap_or(&nekoland_shell::Rotation::default());
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.rotation.clone())
        .unwrap_or_default();
    let power_on = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_none_or(|power| {
            matches!(
                power.state,
                nekoland_shell::system::PowerState::Active
                    | nekoland_shell::system::PowerState::Dimmed
            )
        });
    if !config.applies_sensor() || rotation.locked || !power_on {
        return Ok(());
    }
    rotation.sensor = match value {
        nekoland_ipc::SensorOrientation::Normal => Some(nekoland_config::Transform::Normal),
        nekoland_ipc::SensorOrientation::BottomUp => Some(nekoland_config::Transform::Rotate180),
        nekoland_ipc::SensorOrientation::LeftUp => Some(nekoland_config::Transform::Rotate90),
        nekoland_ipc::SensorOrientation::RightUp => Some(nekoland_config::Transform::Rotate270),
        nekoland_ipc::SensorOrientation::Undefined => rotation.sensor,
    };
    if !rotation.locked
        && let Some(target) = rotation.sensor
    {
        rotation.target = Some(target);
        if let Some((name, _)) = state.outputs.output_entities.iter().next() {
            let name = name.clone();
            let transform = match target {
                nekoland_config::Transform::Normal => nekoland_ipc::TransformArg::Normal,
                nekoland_config::Transform::Rotate90 => nekoland_ipc::TransformArg::Rotate90,
                nekoland_config::Transform::Rotate180 => nekoland_ipc::TransformArg::Rotate180,
                nekoland_config::Transform::Rotate270 => nekoland_ipc::TransformArg::Rotate270,
                _ => nekoland_ipc::TransformArg::Normal,
            };
            rotate_output(state, &name, transform)?;
        }
    }
    if let Some(target) = rotation.target.or(rotation.sensor) {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::Rotation(target));
    }
    Ok(())
}

pub(super) fn inject_power_button(
    state: &mut Nekoland,
    command: nekoland_ipc::PowerButtonCommand,
) -> Result<(), String> {
    let tap = matches!(command, nekoland_ipc::PowerButtonCommand::Tap);
    let message = match command {
        nekoland_ipc::PowerButtonCommand::Press => {
            nekoland_shell::policy::SystemMsg::power_button(true)
        }
        nekoland_ipc::PowerButtonCommand::Release => {
            nekoland_shell::policy::SystemMsg::power_button(false)
        }
        nekoland_ipc::PowerButtonCommand::Tap => {
            nekoland_shell::policy::SystemMsg::power_button(true)
        }
    };
    state.shell.send(message);
    if tap {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::power_button(false));
    }
    Ok(())
}

fn inject_key(state: &mut Nekoland, command: nekoland_ipc::KeyCommand) -> Result<(), String> {
    let (keysym, release, tap) = match &command {
        nekoland_ipc::KeyCommand::Press { key } => (key.clone(), false, false),
        nekoland_ipc::KeyCommand::Release { key } => (key.clone(), true, false),
        nekoland_ipc::KeyCommand::Tap { key } => (key.clone(), false, true),
    };
    let sym = if keysym.chars().count() == 1 {
        smithay::input::keyboard::Keysym::from_char(keysym.chars().next().unwrap())
    } else {
        use smithay::input::keyboard::xkb::keysym_from_name;
        let value = keysym_from_name(&keysym, smithay::input::keyboard::xkb::KEYSYM_NO_FLAGS);
        if value == smithay::input::keyboard::Keysym::new(0) {
            return Err(format!("unknown keysym {keysym}"));
        }
        value
    };
    let keyboard = state.seat.get_keyboard().ok_or("no keyboard")?;
    let code = keyboard
        .keycode_for_keysym(sym)
        .ok_or_else(|| format!("no keycode for {keysym}"))?;
    tracing::debug!(%keysym, code = code.raw(), release, tap, "injecting key");
    let serial = Serial::from(state.next_serial);
    state.next_serial += 1;
    state.last_input_serial = Some(serial);
    keyboard.input(
        state,
        code,
        if release {
            KeyState::Released
        } else {
            KeyState::Pressed
        },
        serial,
        InputTime::from_millis(millis_u32(state.clock_now())),
        |state, modifiers, keysym| {
            if handle_key_binding(
                state,
                modifiers,
                &keysym,
                if release {
                    KeyState::Released
                } else {
                    KeyState::Pressed
                },
            ) {
                smithay::input::keyboard::FilterResult::Intercept(())
            } else {
                smithay::input::keyboard::FilterResult::Forward
            }
        },
    );
    if tap {
        let serial = Serial::from(state.next_serial);
        state.next_serial += 1;
        keyboard.input(
            state,
            code,
            KeyState::Released,
            serial,
            InputTime::from_millis(millis_u32(state.clock_now())),
            |state, modifiers, keysym| {
                if handle_key_binding(state, modifiers, &keysym, KeyState::Released) {
                    smithay::input::keyboard::FilterResult::Intercept(())
                } else {
                    smithay::input::keyboard::FilterResult::Forward
                }
            },
        );
    }
    Ok(())
}

fn adjust_volume(state: &mut Nekoland, delta: f64) {
    let (available, percent) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .map(|system| (system.volume.available, system.volume.percent))
        .unwrap_or((false, 0.0));
    let value = (percent + delta).clamp(0.0, 1.0);
    if let Some(output) = state.outputs.first().map(|(entity, _)| *entity) {
        super::ui_actions::perform_ui_action(
            state,
            output,
            ui::UiAction::SetVolume((value * 100.0).round() as u8),
        );
    }
    if available {
        crate::dbus::send(
            state,
            crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetVolume(value as f32)),
        );
    }
}

fn adjust_brightness(state: &mut Nekoland, delta: f64) {
    let (available, percent) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .map(|system| (system.backlight.available, system.backlight.percent))
        .unwrap_or((false, 0.0));
    let value = (percent + delta).clamp(0.0, 1.0);
    state.power.backlight_base = value;
    if let Some(output) = state.outputs.first().map(|(entity, _)| *entity) {
        super::ui_actions::perform_ui_action(
            state,
            output,
            ui::UiAction::SetBrightness((value * 100.0).round() as u8),
        );
    }
    if available {
        crate::dbus::send(
            state,
            crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetBrightness(
                value as f32,
            )),
        );
    }
}

fn toggle_mute(state: &mut Nekoland) {
    if let Some(output) = state.outputs.first().map(|(entity, _)| *entity) {
        super::ui_actions::perform_ui_action(state, output, ui::UiAction::ToggleMute);
    }
}

fn handle_system_key(
    state: &mut Nekoland,
    keysym: smithay::input::keyboard::Keysym,
    key_state: KeyState,
) -> bool {
    use smithay::input::keyboard::xkb::{KEYSYM_NO_FLAGS, keysym_from_name};
    let named = |name: &str| keysym_from_name(name, KEYSYM_NO_FLAGS);
    let power = named("XF86PowerOff");
    let volume_up = named("XF86AudioRaiseVolume");
    let volume_down = named("XF86AudioLowerVolume");
    let mute = named("XF86AudioMute");
    let brightness_up = named("XF86MonBrightnessUp");
    let brightness_down = named("XF86MonBrightnessDown");
    if keysym == power {
        let _ = inject_power_button(
            state,
            match key_state {
                KeyState::Pressed => nekoland_ipc::PowerButtonCommand::Press,
                KeyState::Released => nekoland_ipc::PowerButtonCommand::Release,
            },
        );
        return true;
    }
    if keysym == volume_up || keysym == volume_down {
        if key_state == KeyState::Pressed {
            let direction = if keysym == volume_up { 1 } else { -1 };
            state.volume_key_held = Some(direction);
            adjust_volume(state, direction as f64 * 0.05);
            let delay = state
                .shell
                .world()
                .get_resource::<nekoland_shell::ShellConfig>()
                .map(|config| config.0.input.keyboard.repeat_delay as u64)
                .unwrap_or(400);
            state.shell.arm_timer(
                nekoland_shell::ops::TimerKey::VolumeRepeat,
                Duration::from_millis(delay),
            );
        } else {
            state.volume_key_held = None;
            state
                .shell
                .timer_mut()
                .disarm(&nekoland_shell::ops::TimerKey::VolumeRepeat);
        }
        return true;
    }
    if keysym == mute {
        if key_state == KeyState::Pressed {
            toggle_mute(state);
        }
        return true;
    }
    if keysym == brightness_up || keysym == brightness_down {
        if key_state == KeyState::Pressed {
            adjust_brightness(state, if keysym == brightness_up { 0.05 } else { -0.05 });
        }
        return true;
    }
    false
}

pub(crate) fn volume_repeat(state: &mut Nekoland) {
    let Some(direction) = state.volume_key_held else {
        return;
    };
    adjust_volume(state, direction as f64 * 0.05);
    let rate = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.input.keyboard.repeat_rate.max(1) as u64)
        .unwrap_or(30);
    state.shell.arm_timer(
        nekoland_shell::ops::TimerKey::VolumeRepeat,
        Duration::from_millis((1000 / rate).max(16)),
    );
}

pub(crate) fn handle_key_binding(
    state: &mut Nekoland,
    modifiers: &smithay::input::keyboard::ModifiersState,
    keysym: &smithay::input::keyboard::KeysymHandle<'_>,
    key_state: KeyState,
) -> bool {
    use smithay::input::keyboard::{
        Keysym,
        keysyms::{KEY_Escape, KEY_Super_L, KEY_Super_R},
    };
    let raw = keysym
        .raw_latin_sym_or_raw_current_sym()
        .unwrap_or_else(|| keysym.modified_sym());
    if handle_system_key(state, raw, key_state) {
        return true;
    }
    use smithay::input::keyboard::keysyms::{KEY_Alt_L, KEY_Alt_R, KEY_Tab};
    let switcher_active = state
        .shell
        .world()
        .get_resource::<nekoland_shell::switcher::Switcher>()
        .is_some_and(|switcher| switcher.active);
    if raw == Keysym::new(KEY_Tab) && (modifiers.alt || modifiers.logo) {
        if key_state == KeyState::Pressed {
            state
                .shell
                .send(nekoland_shell::switcher::SwitcherMsg::Step {
                    modifier: if modifiers.alt {
                        nekoland_shell::switcher::SwitcherModifier::Alt
                    } else {
                        nekoland_shell::switcher::SwitcherModifier::Super
                    },
                    backwards: modifiers.shift,
                });
        }
        return true;
    }
    if switcher_active && key_state == KeyState::Released && raw == Keysym::new(KEY_Tab) {
        return true;
    }
    if raw == Keysym::new(KEY_Alt_L) || raw == Keysym::new(KEY_Alt_R) {
        if key_state == KeyState::Released && switcher_active {
            state
                .shell
                .send(nekoland_shell::switcher::SwitcherMsg::Release {
                    modifier: nekoland_shell::switcher::SwitcherModifier::Alt,
                });
            return true;
        }
        return false;
    }
    if raw == Keysym::new(KEY_Escape)
        && key_state == KeyState::Pressed
        && process_internal_escape(state)
    {
        return true;
    }
    if handle_internal_key(state, raw, key_state, modifiers) {
        return true;
    }
    if raw == Keysym::new(KEY_Escape) && key_state == KeyState::Pressed {
        let open = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ui::TopBarMenu>()
            .is_some_and(|menu| menu.open.is_some());
        if open {
            let opened_by = state.ui.last_input(
                state
                    .outputs
                    .first()
                    .map_or(Entity::PLACEHOLDER, |(entity, _)| *entity),
            );
            let output = state
                .outputs
                .first()
                .map(|(entity, _)| *entity)
                .unwrap_or(Entity::PLACEHOLDER);
            state.shell.send(nekoland_shell::policy::UiActionMsg {
                output,
                surface: None,
                opened_by,
                action: ui::UiAction::CloseTopBarMenu,
            });
            state.queue_all_outputs();
            return true;
        }
        let panel_open = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ControlCenter>()
            .is_some_and(|panel| panel.open || panel.progress > 0.0);
        if panel_open {
            let opened_by = state.ui.last_input(
                state
                    .outputs
                    .first()
                    .map_or(Entity::PLACEHOLDER, |(entity, _)| *entity),
            );
            let output = state
                .outputs
                .first()
                .map(|(entity, _)| *entity)
                .unwrap_or(Entity::PLACEHOLDER);
            state.shell.send(nekoland_shell::policy::UiActionMsg {
                output,
                surface: None,
                opened_by,
                action: ui::UiAction::CloseControlCenter,
            });
            state.queue_all_outputs();
            return true;
        }
    }
    if state.shortcuts_inhibited {
        return false;
    }
    let is_super = raw == Keysym::new(KEY_Super_L) || raw == Keysym::new(KEY_Super_R);
    if is_super {
        let message = match key_state {
            KeyState::Pressed => nekoland_shell::policy::SystemMsg::SuperPressed,
            KeyState::Released => nekoland_shell::policy::SystemMsg::SuperReleased,
        };
        state.shell.send(message);
        return true;
    }

    let action = configured_binding(state, modifiers, raw);
    if key_state == KeyState::Pressed {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::KeyPressed);
    }
    if key_state == KeyState::Pressed
        && let Some(action) = action
    {
        dispatch_binding(state, action);
    }
    action.is_some()
}

fn process_internal_escape(state: &mut Nekoland) -> bool {
    let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
        return false;
    };
    if state
        .shell
        .world()
        .get_resource::<nekoland_shell::switcher::Switcher>()
        .is_some_and(|switcher| switcher.active)
    {
        state
            .shell
            .send(nekoland_shell::switcher::SwitcherMsg::Cancel);
        state.queue_redraw(output);
        return true;
    }
    let opened_by = state.ui.last_input(output);
    let launchpad = state
        .shell
        .world()
        .get_resource::<nekoland_shell::apps::Launchpad>()
        .is_some_and(|launchpad| launchpad.open || launchpad.progress > 0.0);
    if launchpad {
        state.shell.send(nekoland_shell::policy::UiActionMsg {
            output,
            surface: None,
            opened_by,
            action: ui::UiAction::CloseLaunchpad,
        });
        state.queue_redraw(output);
        return true;
    }
    let window_list = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .is_some_and(|stage| stage.0.mode.kind() == nekoland_shell::stage::StageKind::Overview);
    if window_list {
        state.shell.send(nekoland_shell::policy::UiActionMsg {
            output,
            surface: None,
            opened_by,
            action: ui::UiAction::CloseWindowList,
        });
        state.queue_redraw(output);
        return true;
    }
    false
}

fn handle_internal_key(
    state: &mut Nekoland,
    raw: smithay::input::keyboard::Keysym,
    key_state: KeyState,
    modifiers: &smithay::input::keyboard::ModifiersState,
) -> bool {
    use smithay::input::keyboard::{
        Keysym,
        keysyms::{KEY_Escape, KEY_KP_Enter, KEY_Left, KEY_Return, KEY_Right, KEY_Tab},
        xkb::keysym_get_name,
    };
    let focus = state
        .shell
        .world()
        .get_resource::<nekoland_shell::KeyboardFocus>()
        .copied()
        .unwrap_or_default()
        .0;
    if focus != nekoland_shell::focus::FocusTarget::Internal {
        return false;
    }
    if raw == Keysym::new(KEY_Escape) && key_state == KeyState::Pressed {
        let open = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ui::TopBarMenu>()
            .is_some_and(|menu| menu.open.is_some());
        if open {
            let output = state
                .outputs
                .first()
                .map_or(Entity::PLACEHOLDER, |(entity, _)| *entity);
            let opened_by = state.ui.last_input(output);
            state.shell.send(nekoland_shell::policy::UiActionMsg {
                output,
                surface: None,
                opened_by,
                action: ui::UiAction::CloseTopBarMenu,
            });
            state.queue_all_outputs();
            return true;
        }
    }
    let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
        return false;
    };
    if let Some(menu) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::PowerMenu>()
        .cloned()
        .filter(|menu| menu.open)
    {
        if key_state == KeyState::Pressed {
            let action = if raw == Keysym::new(KEY_Escape) {
                Some(ui::UiAction::CancelPower)
            } else if raw == Keysym::new(KEY_Left) || raw == Keysym::new(KEY_Tab) {
                state.shell.send(nekoland_shell::policy::UiActionMsg {
                    output,
                    surface: None,
                    opened_by: ui::InputKind::Keyboard,
                    action: ui::UiAction::PowerMenuFocus(-1),
                });
                state.queue_redraw(output);
                None
            } else if raw == Keysym::new(KEY_Right) {
                state.shell.send(nekoland_shell::policy::UiActionMsg {
                    output,
                    surface: None,
                    opened_by: ui::InputKind::Keyboard,
                    action: ui::UiAction::PowerMenuFocus(1),
                });
                state.queue_redraw(output);
                None
            } else if raw == Keysym::new(KEY_Return) || raw == Keysym::new(KEY_KP_Enter) {
                if let Some(confirm) = menu.confirm {
                    Some(if menu.focus == 0 {
                        ui::UiAction::CancelPower
                    } else {
                        ui::UiAction::ConfirmPower(confirm)
                    })
                } else {
                    Some(ui::UiAction::ActivatePower(
                        nekoland_shell::ui::PowerAction::ALL[menu
                            .focus
                            .min(nekoland_shell::ui::PowerAction::ALL.len() - 1)],
                    ))
                }
            } else {
                None
            };
            if let Some(action) = action {
                state.ui.push_action(output, action);
                state.queue_redraw(output);
            }
        }
        return true;
    }
    let egui_modifiers = egui::Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        mac_cmd: modifiers.logo,
        command: modifiers.logo,
    };
    let name = keysym_get_name(raw);
    let egui_key = egui::Key::from_name(&name);
    if let Some(key) = egui_key {
        key_event(
            state,
            output,
            key,
            key_state == KeyState::Pressed,
            false,
            egui_modifiers,
        );
        if key_state == KeyState::Pressed
            && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)
        {
            switch_top_bar_menu(
                state,
                output,
                if key == egui::Key::ArrowLeft { -1 } else { 1 },
            );
        }
        return true;
    }
    if key_state == KeyState::Pressed
        && let Some(text) = raw.key_char()
        && !text.is_control()
    {
        if state
            .shell
            .world()
            .get_resource::<nekoland_shell::system::InternalFocus>()
            .and_then(|focus| focus.0)
            .is_some()
            && text == '\u{8}'
        {
            edit_internal_field(state, InternalEdit::Backspace);
            return true;
        }
        text_event(state, output, text.to_string());
        return true;
    }
    false
}

fn configured_binding(
    state: &Nekoland,
    modifiers: &smithay::input::keyboard::ModifiersState,
    raw: smithay::input::keyboard::Keysym,
) -> Option<nekoland_config::BindingAction> {
    use smithay::input::keyboard::{Keysym, xkb};
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()?;
    config.0.bindings.iter().find_map(|(binding, action)| {
        let mut parts = binding.split('+').map(str::trim);
        let mut wants_logo = false;
        let mut wants_alt = false;
        let mut wants_ctrl = false;
        let mut wants_shift = false;
        let mut key = None;
        for part in parts.by_ref() {
            match part {
                "Super" | "Logo" => wants_logo = true,
                "Alt" => wants_alt = true,
                "Ctrl" | "Control" => wants_ctrl = true,
                "Shift" => wants_shift = true,
                key_name => key = Some(key_name),
            }
        }
        let key = key?;
        if wants_logo != modifiers.logo
            || wants_alt != modifiers.alt
            || wants_ctrl != modifiers.ctrl
            || wants_shift != modifiers.shift
        {
            return None;
        }
        let wanted = if key.chars().count() == 1 {
            Keysym::from_char(key.chars().next().unwrap().to_ascii_lowercase())
        } else {
            let value = xkb::keysym_from_name(key, xkb::KEYSYM_NO_FLAGS);
            if value == Keysym::new(0) {
                return None;
            }
            value
        };
        (raw == wanted).then_some(*action)
    })
}

fn focused_window(state: &Nekoland, output: Entity) -> Option<Entity> {
    state
        .shell
        .world()
        .get::<nekoland_shell::components::OutputStage>(output)
        .and_then(|stage| stage.0.mode.focused())
}

fn dispatch_binding(state: &mut Nekoland, action: nekoland_config::BindingAction) {
    use nekoland_config::BindingAction;
    match action {
        BindingAction::Close => {
            let target = state
                .shell
                .world()
                .get_resource::<nekoland_shell::KeyboardFocus>()
                .copied()
                .unwrap_or_default();
            if let FocusTarget::Window(window) = target.0 {
                close_window(state, window);
            }
        }
        BindingAction::Launchpad => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let opened_by = state.ui.last_input(output);
            state.shell.send(nekoland_shell::policy::UiActionMsg {
                output,
                surface: None,
                opened_by,
                action: ui::UiAction::OpenLaunchpad,
            });
            state.queue_redraw(output);
        }
        BindingAction::WindowList => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let opened_by = state.ui.last_input(output);
            state.shell.send(nekoland_shell::policy::UiActionMsg {
                output,
                surface: None,
                opened_by,
                action: ui::UiAction::Overview,
            });
            state.queue_redraw(output);
        }
        BindingAction::Switcher => {
            // Tab is handled before the generic binding table so Shift+Tab
            // and modifier release work while the switcher is held open.
        }
        BindingAction::Maximize => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let Some(window) = focused_window(state, output) else {
                return;
            };
            state
                .shell
                .send(nekoland_shell::policy::StageCmd::Maximize { output, window });
            state.queue_redraw(output);
        }
        BindingAction::Restore => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let Some(window) = focused_window(state, output) else {
                return;
            };
            state
                .shell
                .send(nekoland_shell::policy::StageCmd::Restore { output, window });
            state.queue_redraw(output);
        }
        BindingAction::SnapLeft | BindingAction::SnapRight => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let Some(window) = focused_window(state, output) else {
                return;
            };
            state.shell.send(nekoland_shell::policy::StageCmd::Snap {
                output,
                window,
                side: if matches!(action, BindingAction::SnapLeft) {
                    Side::First
                } else {
                    Side::Second
                },
            });
            state.queue_redraw(output);
        }
        BindingAction::Center => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let Some(window) = focused_window(state, output) else {
                return;
            };
            state
                .shell
                .send(nekoland_shell::policy::StageCmd::CenterWindow { output, window });
            state.queue_redraw(output);
        }
        BindingAction::PanLeft
        | BindingAction::PanRight
        | BindingAction::PanUp
        | BindingAction::PanDown => {
            let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
                return;
            };
            let screen = state
                .shell
                .world()
                .get::<OutputMode>(output)
                .map(|mode| mode.logical_size())
                .unwrap_or_default();
            let (dx, dy) = match action {
                BindingAction::PanLeft => (-screen.width, 0.0),
                BindingAction::PanRight => (screen.width, 0.0),
                BindingAction::PanUp => (0.0, -screen.height),
                BindingAction::PanDown => (0.0, screen.height),
                _ => (0.0, 0.0),
            };
            state
                .shell
                .send(nekoland_shell::policy::OwnedPointer::Axis {
                    output,
                    delta: ShellPoint::new(-dx, -dy),
                });
        }
    }
}

pub(crate) fn inject_pointer(
    state: &mut Nekoland,
    command: nekoland_ipc::PointerCommand,
) -> Result<(), String> {
    let output = state.outputs.first().ok_or("no outputs")?.0;
    match command {
        nekoland_ipc::PointerCommand::SwipeBegin { fingers } => {
            state
                .shell
                .send(nekoland_shell::policy::SwipeMsg::Begin { output, fingers });
        }
        nekoland_ipc::PointerCommand::SwipeUpdate { dx, dy } => {
            state.shell.send(nekoland_shell::policy::SwipeMsg::Update {
                dx,
                dy,
                time: state.clock_now(),
            });
        }
        nekoland_ipc::PointerCommand::SwipeEnd => {
            state
                .shell
                .send(nekoland_shell::policy::SwipeMsg::End { cancelled: false });
        }
        nekoland_ipc::PointerCommand::SwipeCancel => {
            state
                .shell
                .send(nekoland_shell::policy::SwipeMsg::End { cancelled: true });
        }
        other => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            inject_pointer_device(state, &pointer, output, other)?;
        }
    }
    Ok(())
}

fn inject_pointer_device(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    command: nekoland_ipc::PointerCommand,
) -> Result<(), String> {
    match command {
        nekoland_ipc::PointerCommand::Motion { x, y } => {
            inject_pointer_motion(state, pointer, output, x, y);
        }
        nekoland_ipc::PointerCommand::Button { button, action } => {
            inject_pointer_button(state, pointer, output, &button, action)?;
        }
        nekoland_ipc::PointerCommand::Axis { dx, dy } => {
            inject_pointer_axis(state, pointer, output, dx, dy);
        }
        nekoland_ipc::PointerCommand::SwipeBegin { .. }
        | nekoland_ipc::PointerCommand::SwipeUpdate { .. }
        | nekoland_ipc::PointerCommand::SwipeEnd
        | nekoland_ipc::PointerCommand::SwipeCancel => {}
    }
    Ok(())
}

fn inject_pointer_motion(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    x: f64,
    y: f64,
) {
    state.pointer_location = ShellPoint::new(x, y);
    let banner_hovered = state
        .ui
        .surface_for(output, ui::SurfaceKind::Banner)
        .is_some_and(|surface| surface.contains(x, y));
    if banner_hovered != state.banner_hovered {
        state.banner_hovered = banner_hovered;
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::BannerHover(
                banner_hovered,
            ));
        state.queue_redraw(output);
    }
    if pointer_gesture_active(state) || state.pointer_shell_down {
        send_owned_pointer(
            state,
            nekoland_shell::policy::OwnedPointer::Move {
                output,
                pos: ShellPoint::new(x, y),
            },
        );
        return;
    }
    let target = state
        .pointer_ui
        .or_else(|| state.ui.surface_at(output, x, y));
    if let Some(entity) = target {
        if let Some(local) = state.ui.surface(entity).map(|surface| surface.local(x, y)) {
            state.ui.queue_events(
                entity,
                [egui::Event::PointerMoved(local)],
                ui::InputKind::Pointer,
            );
            state.queue_redraw(output);
        }
        return;
    }
    if state.shell.touch_owner(output, ShellPoint::new(x, y))
        == nekoland_shell::TouchOwner::Compositor
    {
        send_owned_pointer(
            state,
            nekoland_shell::policy::OwnedPointer::Move {
                output,
                pos: ShellPoint::new(x, y),
            },
        );
        return;
    }
    pointer_moved(state, output, x, y);
    pointer_top_edge_dwell(state, output, y);
    let focus = focus_under(state, output, x, y);
    pointer.motion(
        state,
        focus,
        &MotionEvent {
            location: Point::<f64, Logical>::from((x, y)),
            serial: Serial::from(state.next_serial),
            time: InputTime::from_millis(millis_u32(state.clock_now())),
        },
    );
    state.last_input_serial = Some(Serial::from(state.next_serial));
    state.next_serial += 1;
    pointer.frame(state);
}

fn pointer_top_edge_dwell(state: &mut Nekoland, output: Entity, y: f64) {
    let reveal_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::StatusBarReveal>()
        .is_some_and(|reveal| reveal.visible);
    let fullscreen = {
        let world = state.shell.world();
        world
            .try_query::<(&TargetStates, &OnOutput)>()
            .is_some_and(|mut query| {
                query
                    .iter(world)
                    .any(|(states, on)| on.0 == output && states.fullscreen)
            })
    };
    let in_top_edge = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .is_some_and(|config| y <= config.0.gestures.top_edge as f64);
    if !fullscreen || reveal_visible || !in_top_edge {
        if state.top_edge_dwell_armed {
            state
                .shell
                .timer_mut()
                .disarm(&nekoland_shell::ops::TimerKey::TopEdgeDwell);
            state.top_edge_dwell_armed = false;
        }
        return;
    }
    if !state.top_edge_dwell_armed {
        state.top_edge_dwell_armed = true;
        state.shell.arm_timer(
            nekoland_shell::ops::TimerKey::TopEdgeDwell,
            Duration::from_millis(500),
        );
    }
}

fn pointer_gesture_active(state: &Nekoland) -> bool {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::policy::PointerGestures>()
        .is_some_and(|gestures| {
            gestures
                .window_drag
                .is_some_and(|drag| drag.source == nekoland_shell::policy::GestureSource::Pointer)
                || gestures.divider.is_some_and(|drag| {
                    drag.source == nekoland_shell::policy::GestureSource::Pointer
                })
        })
}

fn send_owned_pointer(state: &mut Nekoland, pointer: nekoland_shell::policy::OwnedPointer) {
    state.shell.send(pointer);
}

fn pointer_button_kind(button: &str) -> Result<ui::PointerButton, String> {
    match button {
        "left" => Ok(ui::PointerButton::Primary),
        "right" => Ok(ui::PointerButton::Secondary),
        "middle" => Ok(ui::PointerButton::Middle),
        other => Err(format!("unknown button {other}")),
    }
}

fn send_pointer_button_action(
    state: &mut Nekoland,
    output: Entity,
    point: ShellPoint,
    button: &str,
    action: nekoland_ipc::ButtonAction,
) -> Result<(), String> {
    let button = pointer_button_kind(button)?;
    let pressed = matches!(
        action,
        nekoland_ipc::ButtonAction::Press | nekoland_ipc::ButtonAction::Tap
    );
    send_owned_pointer(
        state,
        nekoland_shell::policy::OwnedPointer::Button {
            output,
            pos: point,
            button,
            pressed,
        },
    );
    if matches!(action, nekoland_ipc::ButtonAction::Tap) {
        send_owned_pointer(
            state,
            nekoland_shell::policy::OwnedPointer::Button {
                output,
                pos: point,
                button,
                pressed: false,
            },
        );
    }
    Ok(())
}

fn inject_pointer_button(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    button: &str,
    action: nekoland_ipc::ButtonAction,
) -> Result<(), String> {
    let point = state.pointer_location;
    let pressed = matches!(
        action,
        nekoland_ipc::ButtonAction::Press | nekoland_ipc::ButtonAction::Tap
    );
    if pointer_gesture_active(state) || state.pointer_shell_down {
        send_pointer_button_action(state, output, point, button, action)?;
        state.pointer_shell_down = pressed;
        return Ok(());
    }
    let inside_top_bar = state.ui.contains(output, point.x, point.y);
    let egui_button = match button {
        "left" => egui::PointerButton::Primary,
        "right" => egui::PointerButton::Secondary,
        "middle" => egui::PointerButton::Middle,
        other => return Err(format!("unknown button {other}")),
    };
    if inside_top_bar {
        pointer_button(state, output, point.x, point.y, egui_button, pressed);
        if matches!(action, nekoland_ipc::ButtonAction::Tap) {
            pointer_button(state, output, point.x, point.y, egui_button, false);
        }
        return Ok(());
    }
    if let Some(entity) = super::ui_surface::hit_popup(state, output, point.x, point.y) {
        super::ui_surface::pointer_button(
            state,
            output,
            entity,
            point.x,
            point.y,
            egui_button,
            pressed,
        );
        if matches!(action, nekoland_ipc::ButtonAction::Tap) {
            super::ui_surface::pointer_button(
                state,
                output,
                entity,
                point.x,
                point.y,
                egui_button,
                false,
            );
        }
        return Ok(());
    }
    if button == "left"
        && pressed
        && (dismiss_top_bar_menu(state, output)
            || super::control_center::dismiss_control_center(state, output))
    {
        return Ok(());
    }
    if button == "left" && pressed && dismiss_top_bar_menu(state, output) {
        return Ok(());
    }
    if button == "left"
        && pressed
        && let Some(entity) = state.ui.surface_at(output, point.x, point.y)
        && state
            .ui
            .surface(entity)
            .is_some_and(|surface| matches!(surface.key.kind, ui::SurfaceKind::TitleBar(_)))
        && !matches!(
            state.ui.widget_at(entity, point.x, point.y),
            Some(ui::UiAction::CloseWindow(_) | ui::UiAction::MaximizeWindow(_))
        )
    {
        send_pointer_button_action(state, output, point, button, action)?;
        state.pointer_shell_down = pressed;
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::KeyPressed);
        return Ok(());
    }
    if let Some(entity) = state
        .pointer_ui
        .or_else(|| state.ui.surface_at(output, point.x, point.y))
    {
        if let Some(local) = state
            .ui
            .surface(entity)
            .map(|surface| surface.local(point.x, point.y))
        {
            state.ui.queue_events(
                entity,
                [egui::Event::PointerButton {
                    pos: local,
                    button: egui_button,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                }],
                ui::InputKind::Pointer,
            );
            state.queue_redraw(output);
        }
        state.pointer_ui = pressed.then_some(entity);
        return Ok(());
    }
    if button == "left"
        && pressed
        && state.shell.touch_owner(output, point) == nekoland_shell::TouchOwner::Compositor
    {
        send_pointer_button_action(state, output, point, button, action)?;
        state.pointer_shell_down = pressed;
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::KeyPressed);
        return Ok(());
    }
    state.pointer_ui = None;
    let code = match button {
        "left" => 0x110,
        "right" => 0x111,
        "middle" => 0x112,
        other => return Err(format!("unknown button {other}")),
    };
    let state_for_button = match action {
        nekoland_ipc::ButtonAction::Press => ButtonState::Pressed,
        nekoland_ipc::ButtonAction::Release => ButtonState::Released,
        nekoland_ipc::ButtonAction::Tap => ButtonState::Pressed,
    };
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let serial = Serial::from(state.next_serial);
    state.next_serial += 1;
    state.last_input_serial = Some(serial);
    pointer.button(
        state,
        &ButtonEvent {
            serial,
            time,
            button: code,
            state: state_for_button,
        },
    );
    if matches!(
        action,
        nekoland_ipc::ButtonAction::Press | nekoland_ipc::ButtonAction::Tap
    ) {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::KeyPressed);
    }
    if matches!(action, nekoland_ipc::ButtonAction::Tap) {
        let serial = Serial::from(state.next_serial);
        state.next_serial += 1;
        pointer.button(
            state,
            &ButtonEvent {
                serial,
                time,
                button: code,
                state: ButtonState::Released,
            },
        );
    }
    pointer.frame(state);
    Ok(())
}

fn inject_pointer_axis(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    dx: f64,
    dy: f64,
) {
    if let Some(entity) = super::ui_surface::hit_popup(
        state,
        output,
        state.pointer_location.x,
        state.pointer_location.y,
    ) {
        super::ui_surface::pointer_axis(state, output, entity, dx, dy);
        return;
    }
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::KeyPressed);
    let point = state.pointer_location;
    if state.ui.contains(output, point.x, point.y) {
        pointer_axis(state, output, dx, dy);
        return;
    }
    let hit = state.ui.surface_at(output, point.x, point.y);
    let over_window = window_at_point(state, output, point).is_some();
    if hit.is_none() && !over_window {
        send_owned_pointer(
            state,
            nekoland_shell::policy::OwnedPointer::Axis {
                output,
                delta: ShellPoint::new(dx, dy),
            },
        );
        return;
    }
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let mut frame = AxisFrame::new(time);
    frame.axis = (dx, dy);
    pointer.axis(state, frame);
    pointer.frame(state);
}
