use super::*;

pub(super) fn begin_osk_key_press(
    state: &mut Nekoland,
    slot: TouchSlot,
    key: nekoland_shell::osk::OskKeyId,
    now: Duration,
) {
    let repeat_delay = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.input.keyboard.repeat_delay as u64)
        .unwrap_or(400);
    let Some((alternates, long_press_ms, backspace)) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .map(|osk| {
            (
                osk.alternates_for(key),
                osk.long_press_ms,
                matches!(
                    osk.action(key),
                    Some(nekoland_shell::osk::OskKeyAction::Backspace)
                ),
            )
        })
    else {
        return;
    };
    state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
        nekoland_shell::policy::OskMsg::KeyPress {
            key,
            screen: ShellRect::default(),
        },
    ));
    if !alternates.is_empty() {
        state.shell.timer_mut().arm(
            nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64),
            now + Duration::from_millis(long_press_ms as u64),
        );
    }
    if backspace {
        state.shell.timer_mut().arm(
            nekoland_shell::ops::TimerKey::KeyRepeat,
            now + Duration::from_millis(repeat_delay),
        );
    }
}

pub(crate) fn osk_long_press(state: &mut Nekoland, slot_bits: u64) {
    let slot = TouchSlot(slot_bits.min(u32::MAX as u64) as u32);
    let Some(drag) = state.touch_gestures.ui.get(&slot) else {
        return;
    };
    if !drag.valid {
        return;
    }
    let output = drag.output;
    if drag.entity == Entity::PLACEHOLDER {
        let drag = drag.clone();
        let dx = drag.last.x - drag.start.x;
        let dy = drag.last.y - drag.start.y;
        if (dx * dx + dy * dy).sqrt() <= 10.0 {
            touch_long_press(state, drag.output, slot.0, drag.last.x, drag.last.y);
            if let Some(drag) = state.touch_gestures.ui.get_mut(&slot) {
                drag.valid = false;
                drag.action = ui::UiAction::Consume;
            }
        }
        return;
    }
    if matches!(
        drag.action,
        ui::UiAction::OskDrag | ui::UiAction::OskFormMenu
    ) {
        let dx = drag.last.x - drag.start.x;
        let dy = drag.last.y - drag.start.y;
        if (dx * dx + dy * dy).sqrt() <= 10.0 {
            let opened = state
                .shell
                .world()
                .get_resource::<nekoland_shell::osk::Osk>()
                .is_some_and(|osk| !osk.form_picker_open);
            state
                .shell
                .send(nekoland_shell::policy::OskCmd::ToggleFormPicker);
            if !opened {
                perform_ui_action(state, output, ui::UiAction::Consume);
            }
            state.queue_redraw(output);
        }
        return;
    }
    let ui::UiAction::OskKey(key) = drag.action else {
        return;
    };
    let screen = state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| {
            let size = mode.logical_size();
            ShellRect::new(0.0, 0.0, size.width, size.height)
        })
        .unwrap_or_default();
    let changed = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| !osk.alternates_for(key).is_empty());
    if changed {
        state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
            nekoland_shell::policy::OskMsg::ShowAlternates { key, screen },
        ));
        state.queue_redraw(output);
    }
}

pub(crate) fn osk_key_repeat(state: &mut Nekoland) {
    let now = state.clock_now();
    let repeat = state.touch_gestures.ui.iter().find_map(|(_, drag)| {
        if !drag.valid {
            return None;
        }
        let ui::UiAction::OskKey(key) = drag.action else {
            return None;
        };
        let osk = state
            .shell
            .world()
            .get_resource::<nekoland_shell::osk::Osk>()?;
        matches!(
            osk.action(key),
            Some(nekoland_shell::osk::OskKeyAction::Backspace)
        )
        .then_some(())
    });
    if repeat.is_none() {
        return;
    }
    let delay = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| 1000 / config.0.input.keyboard.repeat_rate.max(1) as u64)
        .unwrap_or(60);
    state.shell.timer_mut().arm(
        nekoland_shell::ops::TimerKey::KeyRepeat,
        now + Duration::from_millis(delay.max(16)),
    );
    let Some(output) = state.outputs.first().map(|(entity, _)| *entity) else {
        return;
    };
    apply_osk_outcome(
        state,
        output,
        nekoland_shell::osk::OskOutcome::KeyTap("BackSpace".to_owned()),
    );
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
    apply_direct_osk_outcome(state, output, outcome);
}

fn apply_internal_osk_outcome(
    state: &mut Nekoland,
    output: Entity,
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
                state.queue_redraw(output);
                return true;
            }
            OskOutcome::KeyTap(name) if name == "BackSpace" => {
                tracing::debug!(name, "internal OSK backspace");
                edit_internal_field(state, InternalEdit::Backspace);
                state.queue_redraw(output);
                return true;
            }
            _ => {}
        }
    }
    false
}

fn apply_fcitx_osk_outcome(
    state: &mut Nekoland,
    output: Entity,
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
                state.queue_redraw(output);
                return true;
            }
            OskOutcome::KeyTap(name) => {
                use smithay::input::keyboard::xkb::keysym_from_name;
                let keysym = keysym_from_name(name, smithay::input::keyboard::xkb::KEYSYM_NO_FLAGS);
                if keysym != smithay::input::keyboard::Keysym::new(0) {
                    send_fcitx_keysym(state, keysym);
                }
                state.queue_redraw(output);
                return true;
            }
            OskOutcome::Ime => {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::Toggle),
                );
                state.queue_redraw(output);
                return true;
            }
            _ => {}
        }
    }
    false
}

fn apply_direct_osk_outcome(
    state: &mut Nekoland,
    output: Entity,
    outcome: nekoland_shell::osk::OskOutcome,
) {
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
            state.queue_redraw(output);
        }
        OskOutcome::KeyTap(name) => {
            inject_keysym_name(state, &name);
            state.queue_redraw(output);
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
        OskOutcome::Hide => {
            state.shell.send(nekoland_shell::policy::OskCmd::Hide);
            refresh_osk_work_area(state, output);
            state.queue_all_outputs();
        }
        OskOutcome::Nothing => {
            state.queue_redraw(output);
        }
    }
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
