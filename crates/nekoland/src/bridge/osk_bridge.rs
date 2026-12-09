use super::*;

pub(crate) fn osk_long_press(state: &mut Nekoland, slot_bits: u64) {
    let slot = TouchSlot(slot_bits.min(u32::MAX as u64) as u32);
    let Some((_, drag)) = state.ui.ui_touch(slot) else {
        return;
    };
    if !drag.valid {
        return;
    }
    let dx = drag.last.x - drag.start.x;
    let dy = drag.last.y - drag.start.y;
    if (dx * dx + dy * dy).sqrt() <= 10.0 {
        touch_long_press(
            state,
            drag.output,
            drag.entity,
            slot.0,
            drag.last.x,
            drag.last.y,
        );
        if let Some((_, drag)) = state.ui.ui_touch_mut(slot) {
            drag.valid = false;
            drag.action = ui::UiAction::Consume;
        }
    }
}

pub(crate) fn apply_osk_outcome(
    state: &mut Nekoland,
    output: Entity,
    outcome: nekoland_shell::osk::OskOutcome,
) {
    if apply_internal_osk_outcome(state, output, &outcome) {
        return;
    }
    if apply_fcitx_osk_outcome(state, output, &outcome) {
        return;
    }
    apply_direct_osk_outcome(state, outcome);
}

fn apply_internal_osk_outcome(
    state: &mut Nekoland,
    _output: Entity,
    outcome: &nekoland_shell::osk::OskOutcome,
) -> bool {
    use nekoland_shell::osk::OskOutcome;
    let internal = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::InternalFocus>()
        .and_then(|focus| focus.0);
    if internal.is_some() {
        match &outcome {
            OskOutcome::Commit(text) => {
                tracing::debug!(text, "internal OSK commit");
                edit_internal_field(state, InternalEdit::Insert(text.clone()));
                return true;
            }
            OskOutcome::KeyTap(name) if name == "BackSpace" => {
                tracing::debug!(name, "internal OSK backspace");
                edit_internal_field(state, InternalEdit::Backspace);
                return true;
            }
            OskOutcome::KeyboardShortcut { keysym, modifiers }
                if modifiers.control
                    && !modifiers.alt
                    && !modifiers.super_key
                    && keysym.eq_ignore_ascii_case("v") =>
            {
                return false;
            }
            OskOutcome::KeyboardShortcut { .. } => return false,
            OskOutcome::ModifiersChanged(_) => return true,
            _ => {}
        }
    }
    false
}

fn apply_fcitx_osk_outcome(
    state: &mut Nekoland,
    _output: Entity,
    outcome: &nekoland_shell::osk::OskOutcome,
) -> bool {
    use nekoland_shell::osk::OskOutcome;
    let (text_input_active, sensitive, fcitx) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .map(|osk| (osk.text_input_active, osk.sensitive, osk.fcitx_available))
        .unwrap_or((false, false, false));
    if fcitx && text_input_active && !sensitive {
        match outcome {
            OskOutcome::Commit(text) => {
                for ch in text.chars() {
                    send_fcitx_keysym(state, smithay::input::keyboard::Keysym::from_char(ch));
                }
                return true;
            }
            OskOutcome::KeyTap(name) => {
                use smithay::input::keyboard::xkb::keysym_from_name;
                let keysym = keysym_from_name(name, smithay::input::keyboard::xkb::KEYSYM_NO_FLAGS);
                if keysym != smithay::input::keyboard::Keysym::new(0) {
                    send_fcitx_keysym(state, keysym);
                }
                return true;
            }
            OskOutcome::KeyboardShortcut {
                keysym,
                modifiers: _,
            } => {
                if let Some(ch) = keysym.chars().next()
                    && keysym.chars().count() == 1
                {
                    apply_osk_modifiers(state, self_modifiers(outcome));
                    send_fcitx_keysym(state, smithay::input::keyboard::Keysym::from_char(ch));
                }
                return true;
            }
            OskOutcome::ModifiersChanged(_) => {
                apply_osk_modifiers(state, self_modifiers(outcome));
                return true;
            }
            OskOutcome::Ime => {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::Toggle),
                );
                return true;
            }
            _ => {}
        }
    }
    false
}

fn apply_direct_osk_outcome(state: &mut Nekoland, outcome: nekoland_shell::osk::OskOutcome) {
    use nekoland_shell::osk::OskOutcome;
    let text_input_active = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| osk.text_input_active);
    match outcome {
        OskOutcome::Commit(text) => {
            if text.is_empty() {
                return;
            }
            if text_input_active {
                use smithay::wayland::text_input::TextInputSeat;
                let handle = state.seat.text_input();
                let commit = text.clone();
                handle.with_active_text_input(|input, _| {
                    input.commit_string(Some(commit.clone()));
                });
                handle.done(false);
            } else {
                inject_text(state, &text);
            }
        }
        OskOutcome::KeyTap(name) => {
            inject_keysym_name(state, &name);
        }
        OskOutcome::KeyboardShortcut { keysym, modifiers } => {
            apply_osk_modifiers(state, modifiers);
            if keysym.chars().count() == 1
                && let Some(ch) = keysym.chars().next()
            {
                crate::bridge::app::inject_keysym(
                    state,
                    smithay::input::keyboard::Keysym::from_char(ch),
                );
            } else {
                inject_keysym_name(state, &keysym);
            }
            clear_osk_modifiers(state);
        }
        OskOutcome::ModifiersChanged(modifiers) => {
            apply_osk_modifiers(state, modifiers);
        }
        OskOutcome::Ime => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::Toggle),
            );
        }
        OskOutcome::Candidate(index) => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::SelectCandidate(
                    index as i32,
                )),
            );
        }
        OskOutcome::CandidatePagePrevious => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::PreviousPage),
            );
        }
        OskOutcome::CandidatePageNext => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::NextPage),
            );
        }
        OskOutcome::Hide => {}
        OskOutcome::Nothing => {}
    }
}

fn self_modifiers(outcome: &nekoland_shell::osk::OskOutcome) -> nekoland_shell::osk::OskModifiers {
    match outcome {
        nekoland_shell::osk::OskOutcome::KeyboardShortcut { modifiers, .. }
        | nekoland_shell::osk::OskOutcome::ModifiersChanged(modifiers) => *modifiers,
        _ => Default::default(),
    }
}

fn apply_osk_modifiers(state: &mut Nekoland, modifiers: nekoland_shell::osk::OskModifiers) {
    let Some(keyboard) = state.seat.get_keyboard() else {
        return;
    };
    let mut current = keyboard.modifier_state();
    current.ctrl = modifiers.control;
    current.alt = modifiers.alt;
    current.logo = modifiers.super_key;
    current.shift = modifiers.shift;
    current.caps_lock = modifiers.caps_lock;
    keyboard.set_modifier_state(current);
    keyboard.advertise_modifier_state(state);
}

fn clear_osk_modifiers(state: &mut Nekoland) {
    let Some(keyboard) = state.seat.get_keyboard() else {
        return;
    };
    let mut current = keyboard.modifier_state();
    current.ctrl = false;
    current.alt = false;
    current.logo = false;
    current.shift = false;
    current.caps_lock = false;
    keyboard.set_modifier_state(current);
    keyboard.advertise_modifier_state(state);
}

pub(super) fn send_fcitx_keysym(state: &mut Nekoland, keysym: smithay::input::keyboard::Keysym) {
    let Some(keyboard) = state.seat.get_keyboard() else {
        return;
    };
    let Some((keycode, modifiers)) = resolve_keycode(state, &keyboard, keysym) else {
        tracing::debug!(?keysym, "keysym is absent from the keymap");
        return;
    };
    let time = crate::dbus::frame_time(state);
    let keyval = keysym.raw();
    for is_release in [false, true] {
        crate::dbus::send(
            state,
            crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::ProcessKey {
                keyval,
                keycode: keycode.raw(),
                state: modifiers,
                is_release,
                time,
            }),
        );
    }
}
