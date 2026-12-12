use super::*;

pub(super) fn show_osd(state: &mut Nekoland, text: &str, value: Option<f32>, kind: ui::OsdKind) {
    let _ = (value, kind);
    show_system_prompt(state, text);
}

/// System prompts (07 §8) share the notification banner's look, are labelled
/// "系统" and never enter the notification center.
pub(crate) fn show_system_prompt(state: &mut Nekoland, text: &str) {
    let notification = nekoland_shell::system::Notification::system_prompt(text, state.clock_now());
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::NotificationReceived(
            notification,
        ));
}

pub(crate) fn handle_dbus_event(state: &mut Nekoland, event: crate::dbus::DbusEvent) {
    match event {
        crate::dbus::DbusEvent::Fcitx(event) => handle_fcitx_event(state, event),
        crate::dbus::DbusEvent::System(event) => handle_system_event(state, event),
        crate::dbus::DbusEvent::Notification(notification) => {
            apply_notification(state, notification);
        }
        crate::dbus::DbusEvent::NotificationClosed { id, reason: _ } => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::NotificationClosed(id));
        }
    }
    refresh_fcitx_availability(state);
}

fn handle_fcitx_event(state: &mut Nekoland, event: crate::dbus::FcitxEvent) {
    match event {
        crate::dbus::FcitxEvent::Online(online) => {
            state.ime.fcitx_online = online;
            if online && state.ime.fcitx_service_owned {
                request_input_methods(state);
            }
        }
        crate::dbus::FcitxEvent::ServiceOwned(owned) => {
            state.ime.fcitx_service_owned = owned;
            if owned && state.ime.fcitx_online {
                request_input_methods(state);
            }
        }
        crate::dbus::FcitxEvent::ShowRequested => {
            state.ime.fcitx_osk_mode_requested = Some(true);
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::ShowRequested,
            ));
        }
        crate::dbus::FcitxEvent::HideRequested => {
            state.ime.fcitx_osk_mode_requested = Some(false);
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::HideRequested,
            ));
        }
        crate::dbus::FcitxEvent::PreeditText(text) => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::Preedit(text),
            ));
        }
        crate::dbus::FcitxEvent::PreeditCaret(caret) => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::PreeditCaret(caret),
            ));
        }
        crate::dbus::FcitxEvent::Candidates {
            items,
            has_previous,
            has_next,
            page,
            selected,
        } => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::Candidates {
                    items,
                    has_previous,
                    has_next,
                    page,
                    selected,
                },
            ));
        }
        crate::dbus::FcitxEvent::Activated(name) => {
            update_current_ime(state, name);
        }
        crate::dbus::FcitxEvent::Deactivated(_) => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::Deactivated,
            ));
        }
        crate::dbus::FcitxEvent::ListChanged => request_input_methods(state),
        crate::dbus::FcitxEvent::InputMethods { entries, current } => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
                nekoland_shell::policy::FcitxMsg::InputMethods { entries, current },
            ));
        }
    }
}

fn request_input_methods(state: &mut Nekoland) {
    crate::dbus::send(
        state,
        crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::RefreshInputMethods),
    );
}

fn update_current_ime(state: &mut Nekoland, name: String) {
    let current = state
        .shell
        .resource::<nekoland_shell::osk::Osk>()
        .map(|osk| osk.current_ime.clone())
        .unwrap_or_default();
    if current == name {
        return;
    }
    state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
        nekoland_shell::policy::FcitxMsg::CurrentIme(name),
    ));
}

fn handle_system_event(state: &mut Nekoland, event: crate::dbus::SystemEvent) {
    match event {
        crate::dbus::SystemEvent::Battery(battery) => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::Battery(battery));
        }
        crate::dbus::SystemEvent::Network(network) => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::Network(network));
        }
        crate::dbus::SystemEvent::Bluetooth(bluetooth) => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::Bluetooth(bluetooth));
        }
        crate::dbus::SystemEvent::Volume(volume) => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::Volume(volume));
        }
        crate::dbus::SystemEvent::Backlight(mut backlight) => {
            let power_state = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::Power>()
                .map(|power| power.state);
            let output_off = crate::power::output_power_level(state)
                == nekoland_shell::components::PowerLevel::Off;
            let active = backlight.available
                && matches!(
                    power_state,
                    Some(nekoland_shell::system::PowerState::Active)
                )
                && !output_off;
            if active {
                if backlight.percent <= 0.0 {
                    backlight.percent = if state.power.backlight_base > 0.0 {
                        state.power.backlight_base
                    } else {
                        state
                            .shell
                            .resource::<nekoland_shell::ShellConfig>()
                            .map_or(0.8, |config| config.0.power.brightness.clamp(0.0, 1.0))
                    };
                    crate::dbus::send(
                        state,
                        crate::dbus::DbusRequest::System(
                            crate::dbus::SystemRequest::SetBrightness(backlight.percent as f32),
                        ),
                    );
                }
                state.power.backlight_base = backlight.percent;
            } else if matches!(
                power_state,
                Some(nekoland_shell::system::PowerState::Dimmed)
            ) && state.power.backlight_base > 0.0
            {
                // While dimmed the hardware reports `base × dim_level` (09 §3).
                // Keep reporting the user's level so the slider does not move.
                backlight.percent = state.power.backlight_base;
            }
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::Backlight(backlight));
        }
        crate::dbus::SystemEvent::Orientation(orientation) => {
            let _ = inject_sensor(
                state,
                nekoland_ipc::SensorCommand::Orientation { value: orientation },
            );
        }
        crate::dbus::SystemEvent::PrepareForSleep(sleep) => {
            crate::power::prepare_for_sleep(state, sleep);
        }
    }
}

pub(crate) fn refresh_fcitx_availability(state: &mut Nekoland) {
    use smithay::wayland::input_method::InputMethodSeat;
    let connected = state.seat.input_method().has_instance();
    let available = state.ime.fcitx_online && state.ime.fcitx_service_owned && connected;
    let changed = state
        .shell
        .resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| osk.fcitx_available != available);
    if changed {
        state.shell.send(nekoland_shell::policy::SystemMsg::Fcitx(
            nekoland_shell::policy::FcitxMsg::Available(available),
        ));
    }
}

pub(crate) fn sync_fcitx_osk_mode(state: &mut Nekoland) {
    let (available, visible) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .map(|osk| (osk.fcitx_available, osk.visible && osk.fcitx_available))
        .unwrap_or((false, false));
    if !available {
        state.ime.fcitx_osk_mode_requested = None;
        return;
    }
    if state.ime.fcitx_osk_mode_requested == Some(visible) {
        return;
    }
    state.ime.fcitx_osk_mode_requested = Some(visible);
    crate::dbus::send(
        state,
        crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::SetVirtualKeyboardVisible(
            visible,
        )),
    );
}

pub(crate) fn sync_accelerometer(state: &mut Nekoland) {
    let rotation = state
        .shell
        .world()
        .get_resource::<nekoland_shell::Rotation>()
        .copied()
        .unwrap_or_default();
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
    let want = power_on && config.applies_sensor() && !rotation.locked;
    if want != state.system.accelerometer_claimed {
        state.system.accelerometer_claimed = want;
        crate::dbus::send(
            state,
            crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ClaimAccelerometer(want)),
        );
    }
}

pub(super) enum InternalEdit {
    Insert(String),
    Backspace,
}

pub(super) fn edit_internal_field(state: &mut Nekoland, operation: InternalEdit) {
    let Some(entity) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::InternalFocus>()
        .and_then(|focus| focus.0)
    else {
        return;
    };
    let edit = match operation {
        InternalEdit::Insert(text) => ui::TextFieldEdit::Insert(text),
        InternalEdit::Backspace => ui::TextFieldEdit::Backspace,
    };
    if state.shell.world().get::<ui::UiTextField>(entity).is_none() {
        return;
    }
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::TextInput(
            nekoland_shell::policy::TextInputMsg::EditField { entity, edit },
        ));
}
