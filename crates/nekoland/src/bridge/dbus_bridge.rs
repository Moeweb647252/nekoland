use super::*;

pub(super) fn show_osd(state: &mut Nekoland, text: &str, value: Option<f32>, kind: ui::OsdKind) {
    if !matches!(kind, ui::OsdKind::Volume | ui::OsdKind::Brightness) {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::SystemNotice(
                text.to_owned(),
            ));
        state.queue_all_outputs();
        return;
    }
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::ShowOsd {
            text: text.to_owned(),
            value,
            kind,
        });
    state.queue_all_outputs();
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
            hide_banner_if_matches(state, id);
        }
    }
    refresh_fcitx_availability(state);
    state.queue_all_outputs();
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
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::ShowRequested,
            ));
        }
        crate::dbus::FcitxEvent::HideRequested => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::HideRequested,
            ));
        }
        crate::dbus::FcitxEvent::PreeditText(text) => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::Preedit(text),
            ));
        }
        crate::dbus::FcitxEvent::PreeditCaret(caret) => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::PreeditCaret(caret),
            ));
        }
        crate::dbus::FcitxEvent::Candidates {
            items,
            has_previous,
            has_next,
            page,
            selected,
        } => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::Candidates {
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
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::Deactivated,
            ));
        }
        crate::dbus::FcitxEvent::ListChanged => request_input_methods(state),
        crate::dbus::FcitxEvent::InputMethods { entries, current } => {
            state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
                nekoland_shell::policy::OskMsg::InputMethods { entries, current },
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
    state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
        nekoland_shell::policy::OskMsg::CurrentIme(name),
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
        crate::dbus::SystemEvent::Backlight(backlight) => {
            let power_state = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::Power>()
                .map(|power| power.state);
            let output_off = crate::power::output_power_level(state)
                == nekoland_shell::components::PowerLevel::Off;
            let configured = state
                .shell
                .world()
                .get_resource::<nekoland_shell::ShellConfig>()
                .map(|config| config.0.power.brightness.clamp(0.0, 1.0))
                .unwrap_or(0.8);
            let base = if state.power.backlight_base <= 0.0 {
                configured
            } else {
                state.power.backlight_base
            };
            state.power.backlight_base = base;
            let available = backlight.available;
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::Backlight(backlight));
            let apply = available
                && matches!(
                    power_state,
                    Some(nekoland_shell::system::PowerState::Active)
                )
                && !output_off;
            if apply {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetBrightness(
                        base as f32,
                    )),
                );
            }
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
        state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
            nekoland_shell::policy::OskMsg::FcitxAvailable(available),
        ));
        state.queue_all_outputs();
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
        state.ime.fcitx_osk_mode_requested = false;
        return;
    }
    if state.ime.fcitx_osk_mode_requested == visible {
        return;
    }
    state.ime.fcitx_osk_mode_requested = visible;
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

pub(crate) fn focus_network_password(state: &mut Nekoland) {
    let password_entity = {
        let world = state.shell.world();
        world
            .try_query::<(Entity, &ui::UiTextField)>()
            .and_then(|mut query| {
                query.iter(world).find_map(|(entity, field)| {
                    field.key.starts_with("network-password:").then_some(entity)
                })
            })
    };
    let Some(entity) = password_entity else {
        state.ime.password_focus_pending = true;
        return;
    };
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::InternalFocus(Some(
            entity,
        )));
    let secret = state
        .shell
        .world()
        .get::<ui::UiTextField>(entity)
        .is_some_and(|field| field.secret);
    state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
        nekoland_shell::policy::OskMsg::InternalActivated(secret),
    ));
    state.shell.dispatch();
    if let Some(output) = state.outputs.first().map(|(entity, _)| *entity) {
        refresh_osk_work_area(state, output);
        state.queue_redraw(output);
    }
}

pub(super) fn ensure_network_password_field(state: &mut Nekoland, ssid: &str) -> Entity {
    let key = format!("network-password:{ssid}");
    let existing = state
        .shell
        .find_text_field(&key)
        .filter(|(_, field)| field.key == key)
        .map(|(entity, _)| entity);
    if let Some(entity) = existing {
        return entity;
    }
    state.shell.spawn_text_field(ui::UiTextField {
        key,
        value: String::new(),
        secret: true,
        placeholder: format!("{ssid} 的密码"),
    })
}

pub(super) fn submit_network_password(state: &mut Nekoland) -> (Option<String>, Option<String>) {
    let field = state
        .shell
        .find_text_field("network-password:")
        .map(|(entity, field)| (entity, field.value));
    let Some((entity, password)) = field else {
        return (None, None);
    };
    let ssid = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .and_then(|system| system.password_ssid.clone());
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::NetworkConnecting { ssid: ssid.clone() });
    state
        .shell
        .clear_text_field(entity, field_placeholder(ssid.as_deref().unwrap_or("网络")));
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::InternalFocus(None));
    state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
        nekoland_shell::policy::OskMsg::InternalDeactivated,
    ));
    state.shell.dispatch();
    if let Some(output) = state.outputs.first().map(|(entity, _)| *entity) {
        refresh_osk_work_area(state, output);
        state.queue_redraw(output);
    }
    (ssid, Some(password))
}

pub(super) fn field_placeholder(ssid: &str) -> String {
    format!("{ssid} 的密码")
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
    if state.shell.edit_text_field(entity, edit).is_none() {
        return;
    }
    let password = state
        .shell
        .world()
        .get::<ui::UiTextField>(entity)
        .map(|field| field.value.clone());
    if let Some(password) = password
        && let Some(ssid) = state
            .shell
            .world()
            .get_resource::<nekoland_shell::system::SystemStatus>()
            .and_then(|system| system.password_ssid.clone())
    {
        let key = format!("network-password:{ssid}");
        state.shell.set_password_draft(key, password);
    }
    state.queue_all_outputs();
}
