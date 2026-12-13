use smithay::input::pointer::RelativeMotionEvent;

use super::*;

/// R-CFG-4: keysym names need xkbcommon, so the binary is the second
/// validation layer. `nekoland-config` has already checked the syntax.
pub(crate) fn validate_runtime_bindings(config: &nekoland_config::Config) -> Result<(), String> {
    use nekoland_config::ParsedKeySpec;
    for binding in config.bindings.keys() {
        let spec =
            nekoland_config::parse_binding_key(binding).map_err(|error| error.to_string())?;
        if let ParsedKeySpec::Combo { key, .. } = spec
            && keysym_for_name(key).is_none()
        {
            return Err(format!("unknown keysym \"{key}\" in binding \"{binding}\""));
        }
    }
    Ok(())
}

pub(crate) fn parse_bindings(config: &nekoland_config::Config) -> Vec<ParsedBinding> {
    use nekoland_config::ParsedKeySpec;
    config
        .bindings
        .iter()
        .filter_map(|(binding, action)| {
            let ParsedKeySpec::Combo {
                logo,
                alt,
                ctrl,
                shift,
                key,
            } = nekoland_config::parse_binding_key(binding).ok()?
            else {
                // A bare Super is dispatched by `SystemMsg::SuperReleased`.
                return None;
            };
            Some(ParsedBinding {
                key: keysym_for_name(key)?,
                modifiers: nekoland_shell::KeyModifiers {
                    shift,
                    alt,
                    ctrl,
                    logo,
                },
                action: action.clone(),
            })
        })
        .collect()
}

fn keysym_for_name(name: &str) -> Option<smithay::input::keyboard::Keysym> {
    use smithay::input::keyboard::{Keysym, xkb};
    if name.chars().count() == 1 {
        return Some(Keysym::from_char(
            name.chars().next().unwrap().to_ascii_lowercase(),
        ));
    }
    // Keysym names are case-sensitive in xkbcommon ("space" is valid,
    // "Space" is not), so try the common spellings a config author writes.
    for candidate in [name.to_owned(), name.to_lowercase()] {
        let value = xkb::keysym_from_name(&candidate, xkb::KEYSYM_NO_FLAGS);
        if value != Keysym::new(0) {
            return Some(value);
        }
    }
    None
}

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
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::Orientation(
            match value {
                nekoland_ipc::SensorOrientation::Normal => {
                    nekoland_shell::policy::SensorOrientation::Normal
                }
                nekoland_ipc::SensorOrientation::BottomUp => {
                    nekoland_shell::policy::SensorOrientation::BottomUp
                }
                nekoland_ipc::SensorOrientation::LeftUp => {
                    nekoland_shell::policy::SensorOrientation::LeftUp
                }
                nekoland_ipc::SensorOrientation::RightUp => {
                    nekoland_shell::policy::SensorOrientation::RightUp
                }
                nekoland_ipc::SensorOrientation::Undefined => {
                    nekoland_shell::policy::SensorOrientation::Undefined
                }
            },
        ));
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

fn handle_system_key(
    state: &mut Nekoland,
    keysym: smithay::input::keyboard::Keysym,
    key_state: KeyState,
) -> bool {
    use smithay::input::keyboard::Keysym;
    use smithay::input::keyboard::keysyms::{
        KEY_XF86AudioLowerVolume, KEY_XF86AudioMute, KEY_XF86AudioRaiseVolume,
        KEY_XF86MonBrightnessDown, KEY_XF86MonBrightnessUp, KEY_XF86PowerOff,
    };
    let power = Keysym::new(KEY_XF86PowerOff);
    let volume_up = Keysym::new(KEY_XF86AudioRaiseVolume);
    let volume_down = Keysym::new(KEY_XF86AudioLowerVolume);
    let mute = Keysym::new(KEY_XF86AudioMute);
    let brightness_up = Keysym::new(KEY_XF86MonBrightnessUp);
    let brightness_down = Keysym::new(KEY_XF86MonBrightnessDown);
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
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::VolumeKey {
                up: keysym == volume_up,
                pressed: key_state == KeyState::Pressed,
            });
        return true;
    }
    if keysym == mute {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::MuteKey {
                pressed: key_state == KeyState::Pressed,
            });
        return true;
    }
    if keysym == brightness_up || keysym == brightness_down {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::BrightnessKey {
                up: keysym == brightness_up,
                pressed: key_state == KeyState::Pressed,
            });
        return true;
    }
    false
}

pub(crate) fn handle_key_binding(
    state: &mut Nekoland,
    modifiers: &smithay::input::keyboard::ModifiersState,
    keysym: &smithay::input::keyboard::KeysymHandle<'_>,
    key_state: KeyState,
) -> bool {
    use smithay::input::keyboard::{
        Keysym,
        keysyms::{KEY_Super_L, KEY_Super_R},
    };
    let raw = keysym
        .raw_latin_sym_or_raw_current_sym()
        .unwrap_or_else(|| keysym.modified_sym());
    if handle_system_key(state, raw, key_state) {
        return true;
    }
    let owner = state.shell.key_owner(raw.into(), key_modifiers(modifiers));
    if owner == nekoland_shell::KeyOwner::LockSurface {
        return false;
    }
    if owner == nekoland_shell::KeyOwner::Switcher {
        if key_state == KeyState::Pressed {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::KeyPressed);
        }
        state.shell.send(nekoland_shell::policy::KeyPress {
            keysym: raw.into(),
            pressed: key_state == KeyState::Pressed,
            shift: modifiers.shift,
            alt: modifiers.alt,
            ctrl: modifiers.ctrl,
            logo: modifiers.logo,
        });
        return true;
    }
    if handle_internal_key(state, owner, keysym, key_state, modifiers) {
        return true;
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
    let has_action = action.is_some();
    if key_state == KeyState::Pressed
        && let Some(action) = action
    {
        dispatch_binding(state, action);
    }
    has_action
}

fn key_modifiers(
    modifiers: &smithay::input::keyboard::ModifiersState,
) -> nekoland_shell::KeyModifiers {
    nekoland_shell::KeyModifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        logo: modifiers.logo,
    }
}

fn handle_internal_key(
    state: &mut Nekoland,
    owner: nekoland_shell::KeyOwner,
    keysym: &smithay::input::keyboard::KeysymHandle<'_>,
    key_state: KeyState,
    modifiers: &smithay::input::keyboard::ModifiersState,
) -> bool {
    use smithay::input::keyboard::xkb::keysym_get_name;
    let nekoland_shell::KeyOwner::Ui(entity) = owner else {
        return false;
    };
    let Some(output) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::components::ActiveOutput>()
        .and_then(|active| active.0)
        .or_else(|| state.outputs.first().map(|(entity, _)| *entity))
    else {
        return false;
    };
    let egui_modifiers = egui::Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        mac_cmd: modifiers.logo,
        command: modifiers.logo,
    };
    let modified = keysym.modified_sym();
    let name = keysym_get_name(modified);
    let field_focused = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::InternalFocus>()
        .and_then(|focus| focus.0)
        .is_some();
    if field_focused && key_state == KeyState::Pressed {
        if matches!(name.as_str(), "BackSpace" | "Backspace") {
            edit_internal_field(state, InternalEdit::Backspace);
            return true;
        }
        if let Some(text) = modified.key_char()
            && !text.is_control()
        {
            text_event_to(state, output, entity, text.to_string());
            return true;
        }
    }
    if key_state == KeyState::Pressed
        && !egui_modifiers.ctrl
        && !egui_modifiers.alt
        && !egui_modifiers.command
        && let Some(text) = modified.key_char()
        && !text.is_control()
    {
        text_event_to(state, output, entity, text.to_string());
        return true;
    }
    let egui_key = egui::Key::from_name(&name);
    if let Some(key) = egui_key {
        key_event_to(
            state,
            entity,
            key,
            key_state == KeyState::Pressed,
            false,
            egui_modifiers,
        );
        return true;
    }
    if key_state == KeyState::Pressed
        && let Some(text) = modified.key_char()
        && !text.is_control()
    {
        text_event_to(state, output, entity, text.to_string());
        return true;
    }
    false
}

fn configured_binding(
    state: &Nekoland,
    modifiers: &smithay::input::keyboard::ModifiersState,
    raw: smithay::input::keyboard::Keysym,
) -> Option<nekoland_config::BindingAction> {
    state
        .parsed_bindings
        .iter()
        .find_map(|binding| binding.matches(modifiers, raw))
}

fn dispatch_binding(state: &mut Nekoland, action: nekoland_config::BindingAction) {
    state.shell.send(nekoland_shell::policy::KeyAction(action));
}

pub(crate) fn inject_pointer(
    state: &mut Nekoland,
    command: nekoland_ipc::PointerCommand,
) -> Result<(), String> {
    match command {
        nekoland_ipc::PointerCommand::SwipeBegin { fingers } => {
            let output = current_pointer_output(state).ok_or("no outputs")?;
            state
                .shell
                .send(nekoland_shell::policy::SwipeMsg::Begin { output, fingers });
        }
        nekoland_ipc::PointerCommand::SwipeBeginOn { output, fingers } => {
            let output = resolve_ipc_output(state, output.as_deref())?;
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
        nekoland_ipc::PointerCommand::Motion { x, y } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            let output = current_pointer_output(state).ok_or("no outputs")?;
            inject_pointer_motion(state, &pointer, output, x, y);
        }
        nekoland_ipc::PointerCommand::Button { button, action } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            let output = current_pointer_output(state).ok_or("no outputs")?;
            inject_pointer_button(state, &pointer, output, &button, action)?;
        }
        nekoland_ipc::PointerCommand::Axis { dx, dy } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            let output = current_pointer_output(state).ok_or("no outputs")?;
            inject_pointer_axis(state, &pointer, output, dx, dy);
        }
        nekoland_ipc::PointerCommand::MotionOn { output, x, y } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            let output = resolve_ipc_output(state, output.as_deref())?;
            inject_pointer_motion(state, &pointer, output, x, y);
        }
        nekoland_ipc::PointerCommand::ButtonOn {
            output,
            button,
            action,
        } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            let output = resolve_ipc_output(state, output.as_deref())?;
            inject_pointer_button(state, &pointer, output, &button, action)?;
        }
        nekoland_ipc::PointerCommand::AxisOn { output, dx, dy } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return Err("no pointer".to_owned());
            };
            let output = resolve_ipc_output(state, output.as_deref())?;
            inject_pointer_axis(state, &pointer, output, dx, dy);
        }
    }
    Ok(())
}

fn current_pointer_output(state: &Nekoland) -> Option<Entity> {
    state
        .pointer_output
        .filter(|output| state.outputs.iter().any(|(entity, _)| *entity == *output))
        .or_else(|| {
            state
                .shell
                .world()
                .get_resource::<nekoland_shell::components::ActiveOutput>()
                .and_then(|active| active.0)
        })
        .or_else(|| state.outputs.first().map(|(entity, _)| *entity))
}

fn resolve_ipc_output(state: &Nekoland, name: Option<&str>) -> Result<Entity, String> {
    let Some(name) = name else {
        return current_pointer_output(state).ok_or_else(|| "no outputs".to_owned());
    };
    state
        .outputs
        .iter()
        .find_map(|(entity, _)| {
            state
                .shell
                .world()
                .get::<nekoland_shell::components::OutputInfo>(*entity)
                .filter(|info| info.name == name)
                .map(|_| *entity)
        })
        .ok_or_else(|| format!("unknown output {name}"))
}

pub(crate) fn inject_pointer_motion(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    x: f64,
    y: f64,
) {
    route_pointer_motion(state, pointer, output, ShellPoint::new(x, y), None);
}

pub(super) fn route_pointer_motion(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    point: ShellPoint,
    relative: Option<(f64, f64)>,
) {
    state.pointer_location = point;
    state.pointer_output = Some(output);
    // 05 §6: pointer movement shows the cursor again after a touch hid it.
    state.pointer_visible = true;
    state
        .shell
        .send(nekoland_shell::policy::PointerAt { output, pos: point });
    let owner = state
        .pointer_owner_down
        .unwrap_or_else(|| state.shell.pointer_owner(output, point));
    match owner {
        nekoland_shell::TouchOwner::Ui(entity) => {
            let _ = ui_pointer_moved(state, entity, point.x, point.y);
        }
        nekoland_shell::TouchOwner::Client | nekoland_shell::TouchOwner::LockSurface => {
            let focus = focus_under(state, output, point.x, point.y);
            pointer_client_motion(state, pointer, point, focus, relative);
        }
        nekoland_shell::TouchOwner::Stage
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Osk => {
            send_owned_pointer(
                state,
                nekoland_shell::policy::OwnedPointer::Move { output, pos: point },
            );
        }
        nekoland_shell::TouchOwner::Dismiss(_)
        | nekoland_shell::TouchOwner::TakeOver
        | nekoland_shell::TouchOwner::VirtualPad => {}
    }
}

pub(super) fn refresh_touchpad_focus(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
) {
    let point = state.pointer_location;
    if pointer.is_grabbed()
        || state.pointer_owner_down.is_some()
        || state.shell.pointer_owner(output, point) != nekoland_shell::TouchOwner::Client
    {
        return;
    }
    let focus = focus_under(state, output, point.x, point.y);
    if pointer.current_focus().as_ref() != focus.as_ref().map(|(surface, _)| surface)
        || pointer.current_location() != Point::from((point.x, point.y))
    {
        pointer_client_motion(state, pointer, point, focus, None);
    }
}

fn pointer_client_motion(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    point: ShellPoint,
    focus: Option<(WlSurface, Point<f64, Logical>)>,
    relative: Option<(f64, f64)>,
) {
    let relative = relative.and_then(|delta| focus.clone().map(|focus| (delta, focus)));
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let serial = Serial::from(state.next_serial);
    pointer.motion(
        state,
        focus,
        &MotionEvent {
            location: Point::<f64, Logical>::from((point.x, point.y)),
            serial,
            time,
        },
    );
    state.last_input_serial = Some(serial);
    state.next_serial += 1;
    if let Some((delta, focus)) = relative {
        let delta = Point::from(delta);
        pointer.relative_motion(
            state,
            Some(focus),
            &RelativeMotionEvent {
                delta,
                delta_unaccel: delta,
                time,
            },
        );
    }
    pointer.frame(state);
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

pub(crate) fn inject_pointer_button(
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
    let owner = state
        .pointer_owner_down
        .unwrap_or_else(|| state.shell.pointer_owner(output, point));
    if pressed {
        state.pointer_owner_down = Some(owner);
    }
    match owner {
        nekoland_shell::TouchOwner::Ui(entity) => {
            ui_pointer_button(state, entity, point, button, pressed)?;
            if matches!(action, nekoland_ipc::ButtonAction::Tap) {
                ui_pointer_button(state, entity, point, button, false)?;
            }
        }
        nekoland_shell::TouchOwner::Client | nekoland_shell::TouchOwner::LockSurface => {
            forward_pointer_button(state, pointer, button, action)?;
        }
        nekoland_shell::TouchOwner::Stage
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Osk => {
            send_pointer_button_action(state, output, point, button, action)?;
        }
        nekoland_shell::TouchOwner::Dismiss(entity) => {
            if pressed {
                state.shell.send(nekoland_shell::policy::Dismiss {
                    output,
                    surface: entity,
                    opened_by: state.ui.last_input(output),
                });
            }
        }
        nekoland_shell::TouchOwner::TakeOver | nekoland_shell::TouchOwner::VirtualPad => {}
    }
    if matches!(action, nekoland_ipc::ButtonAction::Tap) || !pressed {
        state.pointer_owner_down = None;
    }
    if !pressed && state.client_pointer_handover {
        state.client_pointer_handover = false;
        forward_pointer_button(state, pointer, button, nekoland_ipc::ButtonAction::Release)?;
    }
    Ok(())
}

fn ui_pointer_moved(state: &mut Nekoland, entity: Entity, x: f64, y: f64) -> bool {
    let Some(local) = state.ui.surface(entity).map(|surface| {
        surface.local(
            nekoland_shell::ui::UiComposite::of(state.shell.world(), entity),
            x,
            y,
        )
    }) else {
        return false;
    };
    state.ui.queue_events(
        entity,
        [egui::Event::PointerMoved(local)],
        ui::InputKind::Pointer,
    )
}

fn ui_pointer_button(
    state: &mut Nekoland,
    entity: Entity,
    point: ShellPoint,
    button: &str,
    pressed: bool,
) -> Result<(), String> {
    let egui_button = match button {
        "left" => egui::PointerButton::Primary,
        "right" => egui::PointerButton::Secondary,
        "middle" => egui::PointerButton::Middle,
        other => return Err(format!("unknown button {other}")),
    };
    let Some(local) = state.ui.surface(entity).map(|surface| {
        surface.local(
            nekoland_shell::ui::UiComposite::of(state.shell.world(), entity),
            point.x,
            point.y,
        )
    }) else {
        return Ok(());
    };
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
    Ok(())
}

fn pointer_button_code(button: &str) -> Result<u32, String> {
    match button {
        "left" => Ok(0x110),
        "right" => Ok(0x111),
        "middle" => Ok(0x112),
        other => Err(format!("unknown button {other}")),
    }
}

fn forward_pointer_button(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    button: &str,
    action: nekoland_ipc::ButtonAction,
) -> Result<(), String> {
    let code = pointer_button_code(button)?;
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

pub(crate) fn inject_pointer_axis(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    output: Entity,
    dx: f64,
    dy: f64,
) {
    let point = state.pointer_location;
    let owner = state.shell.pointer_owner(output, point);
    match owner {
        nekoland_shell::TouchOwner::Ui(entity) => {
            super::ui_surface::pointer_axis(state, output, entity, dx, dy);
            return;
        }
        nekoland_shell::TouchOwner::Stage
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Osk => {
            send_owned_pointer(
                state,
                nekoland_shell::policy::OwnedPointer::Axis {
                    output,
                    delta: ShellPoint::new(dx, dy),
                },
            );
            return;
        }
        nekoland_shell::TouchOwner::Dismiss(_)
        | nekoland_shell::TouchOwner::TakeOver
        | nekoland_shell::TouchOwner::VirtualPad => return,
        nekoland_shell::TouchOwner::Client | nekoland_shell::TouchOwner::LockSurface => {}
    }
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::KeyPressed);
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let mut frame = AxisFrame::new(time);
    frame.axis = (dx, dy);
    pointer.axis(state, frame);
    pointer.frame(state);
}

#[cfg(test)]
mod parsed_binding_tests {
    use super::parse_bindings;
    use smithay::input::keyboard::{Keysym, ModifiersState, keysyms::KEY_Left};

    #[test]
    fn bindings_parse_once_and_match_modifier_order_independently() {
        let mut config = nekoland_config::Config::default();
        config.bindings.clear();
        config.bindings.insert(
            "Shift+Super+Left".to_owned(),
            nekoland_config::BuiltinBinding::SnapLeft.into(),
        );
        config.bindings.insert(
            "Super+a".to_owned(),
            nekoland_config::BuiltinBinding::Launchpad.into(),
        );
        let parsed = parse_bindings(&config);
        assert_eq!(parsed.len(), 2);
        let modifiers = ModifiersState {
            logo: true,
            shift: true,
            ..ModifiersState::default()
        };
        assert_eq!(
            parsed[0].matches(&modifiers, Keysym::new(KEY_Left)),
            Some(nekoland_config::BuiltinBinding::SnapLeft.into())
        );
        let modifiers = ModifiersState {
            logo: true,
            ..ModifiersState::default()
        };
        assert_eq!(
            parsed[1].matches(&modifiers, Keysym::from_char('a')),
            Some(nekoland_config::BuiltinBinding::Launchpad.into())
        );
        assert_eq!(parsed[1].matches(&modifiers, Keysym::from_char('b')), None);
    }
}
