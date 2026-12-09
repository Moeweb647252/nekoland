use super::*;
use crate::ui_runtime::UiTouch;

pub(super) fn output_is_fullscreen(state: &mut Nekoland, output: Entity) -> bool {
    state
        .shell
        .world()
        .try_query::<(
            &TargetStates,
            &OnOutput,
            &nekoland_shell::components::Window,
        )>()
        .is_some_and(|mut query| {
            query
                .iter(state.shell.world())
                .any(|(states, on, _)| on.0 == output && states.fullscreen)
        })
}

pub(crate) fn inject_touch(
    state: &mut Nekoland,
    command: nekoland_ipc::TouchCommand,
) -> Result<(), String> {
    let Some(handle) = state.seat.get_touch() else {
        return Err("no touch handle".to_owned());
    };
    let now = state.clock_now();
    let input_time = smithay::backend::input::InputTime::from_millis(millis_u32(now));
    let command = match command {
        nekoland_ipc::TouchCommand::Down { slot, x, y } => nekoland_ipc::TouchCommand::DownOn {
            output: None,
            slot,
            x,
            y,
        },
        nekoland_ipc::TouchCommand::Motion { slot, x, y } => nekoland_ipc::TouchCommand::MotionOn {
            output: None,
            slot,
            x,
            y,
        },
        nekoland_ipc::TouchCommand::Up { slot } => {
            nekoland_ipc::TouchCommand::UpOn { output: None, slot }
        }
        nekoland_ipc::TouchCommand::Frame => nekoland_ipc::TouchCommand::FrameOn { output: None },
        nekoland_ipc::TouchCommand::Cancel => nekoland_ipc::TouchCommand::CancelAll,
        other => other,
    };
    match command {
        nekoland_ipc::TouchCommand::Down { .. }
        | nekoland_ipc::TouchCommand::Motion { .. }
        | nekoland_ipc::TouchCommand::Up { .. }
        | nekoland_ipc::TouchCommand::Frame
        | nekoland_ipc::TouchCommand::Cancel => {
            unreachable!("legacy touch commands are normalized above")
        }
        nekoland_ipc::TouchCommand::DownOn { output, slot, x, y } => {
            let output = resolve_ipc_output(state, output.as_deref())?;
            touch_down(
                state,
                &handle,
                DownArgs {
                    output,
                    slot,
                    x,
                    y,
                    now,
                    input_time,
                },
            )
        }
        nekoland_ipc::TouchCommand::MotionOn { output, slot, x, y } => {
            let output = resolve_ipc_output(state, output.as_deref())?;
            touch_motion(
                state,
                &handle,
                MotionArgs {
                    output,
                    slot,
                    x,
                    y,
                    now,
                    input_time,
                },
            )
        }
        nekoland_ipc::TouchCommand::UpOn { output, slot } => {
            let output = match state.touch_outputs.get(&slot).copied() {
                Some(output) => output,
                None => resolve_ipc_output(state, output.as_deref())?,
            };
            touch_up(state, &handle, output, slot, now, input_time)
        }
        nekoland_ipc::TouchCommand::FrameOn { output } => {
            let _ = resolve_ipc_output(state, output.as_deref())?;
            handle.frame(state);
            Ok(())
        }
        nekoland_ipc::TouchCommand::CancelOn { output } => {
            let output = resolve_ipc_output(state, output.as_deref())?;
            touch_cancel(state, &handle, output);
            Ok(())
        }
        nekoland_ipc::TouchCommand::CancelAll => {
            touch_cancel_all(state, &handle);
            Ok(())
        }
    }
}

pub(crate) fn touch_cancel_on_state(state: &mut Nekoland, output: Entity) {
    let Some(handle) = state.seat.get_touch() else {
        return;
    };
    touch_cancel(state, &handle, output);
}

pub(crate) fn touch_down_on(
    state: &mut Nekoland,
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
) -> Result<(), String> {
    let Some(handle) = state.seat.get_touch() else {
        return Err("no touch handle".to_owned());
    };
    let now = state.clock_now();
    let input_time = smithay::backend::input::InputTime::from_millis(millis_u32(now));
    touch_down(
        state,
        &handle,
        DownArgs {
            output,
            slot,
            x,
            y,
            now,
            input_time,
        },
    )
}

pub(crate) fn touch_motion_on(
    state: &mut Nekoland,
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
) -> Result<(), String> {
    let Some(handle) = state.seat.get_touch() else {
        return Err("no touch handle".to_owned());
    };
    let now = state.clock_now();
    let input_time = smithay::backend::input::InputTime::from_millis(millis_u32(now));
    touch_motion(
        state,
        &handle,
        MotionArgs {
            output,
            slot,
            x,
            y,
            now,
            input_time,
        },
    )
}

pub(crate) fn touch_up_on(state: &mut Nekoland, output: Entity, slot: u32) -> Result<(), String> {
    let Some(handle) = state.seat.get_touch() else {
        return Err("no touch handle".to_owned());
    };
    let now = state.clock_now();
    let input_time = smithay::backend::input::InputTime::from_millis(millis_u32(now));
    touch_up(state, &handle, output, slot, now, input_time)
}

fn resolve_ipc_output(
    state: &Nekoland,
    name: Option<&str>,
) -> Result<bevy_ecs::prelude::Entity, String> {
    let Some(name) = name else {
        return state
            .outputs
            .first()
            .map(|(entity, _)| *entity)
            .ok_or_else(|| "no outputs".to_owned());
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

struct DownArgs {
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
}

struct MotionArgs {
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
}

struct DownForward {
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
    input_time: smithay::backend::input::InputTime,
}

struct LockedArgs {
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
    input_time: smithay::backend::input::InputTime,
}

fn touch_down(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: DownArgs,
) -> Result<(), String> {
    let DownArgs {
        output,
        slot,
        x,
        y,
        now,
        input_time,
    } = args;
    let slot = TouchSlot(slot);
    let point = ShellPoint::new(x, y);
    let pressed = state
        .touch_outputs
        .values()
        .filter(|candidate| **candidate == output)
        .count();
    state.touch_positions.insert(slot.0, point);
    state.touch_outputs.insert(slot.0, output);
    let owner = state.shell.touch_owner(output, point, pressed);
    state.touch_owners.insert(slot.0, owner);
    if !matches!(
        owner,
        nekoland_shell::TouchOwner::VirtualPad | nekoland_shell::TouchOwner::Stage
    ) {
        state.pointer_visible = false;
    }
    match owner {
        nekoland_shell::TouchOwner::Client => touch_down_forward(
            state,
            handle,
            DownForward {
                output,
                slot,
                x,
                y,
                input_time,
            },
        ),
        nekoland_shell::TouchOwner::LockSurface => touch_down_locked(
            state,
            handle,
            LockedArgs {
                output,
                slot,
                x,
                y,
                input_time,
            },
        )?,
        nekoland_shell::TouchOwner::Ui(entity) => {
            ui_touch_down(state, output, slot, entity, point, now)
        }
        nekoland_shell::TouchOwner::Dismiss(entity) => {
            state.shell.send(nekoland_shell::policy::Dismiss {
                output,
                surface: entity,
                opened_by: state.ui.last_input(output),
            });
        }
        nekoland_shell::TouchOwner::TakeOver => take_over(state, output, slot, point, now),
        nekoland_shell::TouchOwner::Osk
        | nekoland_shell::TouchOwner::VirtualPad
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Stage => {
            send_owned_touch(state, slot, TouchPhase::Down, point, output, now, owner)
        }
    }
    Ok(())
}

fn take_over(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
    now: Duration,
) {
    let forwarded = forwarded_slots_on_output(
        &state.touch_gestures.forwarded,
        &state.touch_outputs,
        output,
    );
    if let Some(handle) = state.seat.get_touch() {
        let input_time = smithay::backend::input::InputTime::from_millis(millis_u32(now));
        for forwarded_slot in &forwarded {
            handle.up(
                state,
                &UpEvent {
                    slot: Some(forwarded_slot.0).into(),
                    serial: Serial::from(state.next_serial),
                    time: input_time,
                },
            );
            state.last_input_serial = Some(Serial::from(state.next_serial));
            state.next_serial += 1;
        }
        if !forwarded.is_empty() {
            handle.frame(state);
        }
    }
    for forwarded_slot in forwarded {
        state.touch_gestures.forwarded.remove(&forwarded_slot);
        state
            .touch_owners
            .insert(forwarded_slot.0, nekoland_shell::TouchOwner::Gesture);
    }
    cancel_ui_touches_on_output(state, output);
    let previous: Vec<(u32, ShellPoint)> = state
        .touch_outputs
        .iter()
        .filter(|(candidate, candidate_output)| {
            **candidate_output == output && **candidate != slot.0
        })
        .filter(|(candidate, _)| {
            state.touch_owners.get(candidate).is_none_or(|owner| {
                !matches!(
                    owner,
                    nekoland_shell::TouchOwner::Osk | nekoland_shell::TouchOwner::VirtualPad
                )
            })
        })
        .filter_map(|(candidate, _)| {
            state
                .touch_positions
                .get(candidate)
                .map(|position| (*candidate, *position))
        })
        .collect();
    for (candidate, position) in previous {
        state
            .touch_owners
            .insert(candidate, nekoland_shell::TouchOwner::Gesture);
        send_owned_touch(
            state,
            TouchSlot(candidate),
            TouchPhase::Down,
            position,
            output,
            now,
            nekoland_shell::TouchOwner::TakeOver,
        );
    }
    state
        .touch_owners
        .insert(slot.0, nekoland_shell::TouchOwner::Gesture);
    send_owned_touch(
        state,
        slot,
        TouchPhase::Down,
        point,
        output,
        now,
        nekoland_shell::TouchOwner::TakeOver,
    );
}

fn forwarded_slots_on_output(
    forwarded: &HashSet<TouchSlot>,
    touch_outputs: &HashMap<u32, Entity>,
    output: Entity,
) -> Vec<TouchSlot> {
    let mut slots: Vec<TouchSlot> = forwarded
        .iter()
        .filter(|slot| touch_outputs.get(&slot.0) == Some(&output))
        .copied()
        .collect();
    slots.sort_by_key(|slot| slot.0);
    slots
}

fn send_owned_touch(
    state: &mut Nekoland,
    slot: TouchSlot,
    phase: TouchPhase,
    pos: ShellPoint,
    output: Entity,
    time: Duration,
    owner: nekoland_shell::TouchOwner,
) {
    state.shell.send(nekoland_shell::policy::OwnedTouch {
        slot,
        phase,
        pos,
        output,
        time,
        owner,
    });
}

fn touch_motion(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: MotionArgs,
) -> Result<(), String> {
    let MotionArgs {
        output,
        slot,
        x,
        y,
        now,
        input_time,
    } = args;
    let slot = TouchSlot(slot);
    let point = ShellPoint::new(x, y);
    state.touch_positions.insert(slot.0, point);
    let owner = state
        .touch_owners
        .get(&slot.0)
        .copied()
        .unwrap_or(nekoland_shell::TouchOwner::Stage);
    match owner {
        nekoland_shell::TouchOwner::Client | nekoland_shell::TouchOwner::LockSurface => {
            if state.touch_gestures.forwarded.contains(&slot) {
                handle.motion(
                    state,
                    None,
                    &TouchMotionEvent {
                        slot: Some(slot.0).into(),
                        location: Point::<f64, Logical>::from((x, y)),
                        time: input_time,
                    },
                );
                handle.frame(state);
            }
        }
        nekoland_shell::TouchOwner::Ui(entity) => {
            if let Some((_, drag)) = state.ui.ui_touch_mut(slot) {
                drag.last = point;
            }
            super::ui_surface::touch_event(
                state,
                output,
                entity,
                slot.0,
                x,
                y,
                egui::TouchPhase::Move,
                nekoland_shell::ui::InputKind::Touch,
            );
        }
        nekoland_shell::TouchOwner::Osk
        | nekoland_shell::TouchOwner::VirtualPad
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Stage
        | nekoland_shell::TouchOwner::TakeOver => {
            send_owned_touch(state, slot, TouchPhase::Motion, point, output, now, owner)
        }
        nekoland_shell::TouchOwner::Dismiss(_) => {}
    }
    Ok(())
}

fn touch_up(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    output: Entity,
    slot: u32,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
) -> Result<(), String> {
    let slot = TouchSlot(slot);
    let point = state.touch_positions.remove(&slot.0).unwrap_or_default();
    let owner = state
        .touch_owners
        .remove(&slot.0)
        .unwrap_or(nekoland_shell::TouchOwner::Stage);
    state.touch_outputs.remove(&slot.0);
    match owner {
        nekoland_shell::TouchOwner::Client | nekoland_shell::TouchOwner::LockSurface => {
            if state.touch_gestures.forwarded.remove(&slot) {
                handle.up(
                    state,
                    &UpEvent {
                        slot: Some(slot.0).into(),
                        serial: Serial::from(state.next_serial),
                        time: input_time,
                    },
                );
                state.next_serial += 1;
                state.last_input_serial = Some(Serial::from(state.next_serial - 1));
                handle.frame(state);
            }
        }
        nekoland_shell::TouchOwner::Ui(entity) => {
            state
                .timers
                .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
            if let Some((_, drag)) = state.ui.take_ui_touch(slot) {
                super::ui_surface::touch_event(
                    state,
                    output,
                    entity,
                    slot.0,
                    drag.last.x,
                    drag.last.y,
                    egui::TouchPhase::End,
                    nekoland_shell::ui::InputKind::Touch,
                );
            }
        }
        nekoland_shell::TouchOwner::Osk
        | nekoland_shell::TouchOwner::VirtualPad
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Stage
        | nekoland_shell::TouchOwner::TakeOver => {
            if owner == nekoland_shell::TouchOwner::Gesture
                && state.client_touch_handover.remove(&slot.0)
            {
                let serial = smithay::utils::Serial::from(state.next_serial);
                state.next_serial += 1;
                state.last_input_serial = Some(serial);
                handle.up(
                    state,
                    &UpEvent {
                        slot: Some(slot.0).into(),
                        serial,
                        time: input_time,
                    },
                );
                handle.frame(state);
            }
            send_owned_touch(state, slot, TouchPhase::Up, point, output, now, owner)
        }
        nekoland_shell::TouchOwner::Dismiss(_) => {}
    }
    finish_pending_rotation(state);
    Ok(())
}

fn touch_cancel(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    output: Entity,
) {
    let now = state.clock_now();
    let cancel_all = !state
        .touch_outputs
        .values()
        .any(|slot_output| *slot_output != output);
    let active: Vec<(u32, ShellPoint, Entity, nekoland_shell::TouchOwner)> = state
        .touch_owners
        .iter()
        .filter(|(slot, _)| {
            state.touch_positions.contains_key(slot)
                && (cancel_all
                    || state.touch_outputs.get(slot).copied().unwrap_or(output) == output)
        })
        .map(|(slot, owner)| {
            (
                *slot,
                state.touch_positions[slot],
                state.touch_outputs.get(slot).copied().unwrap_or(output),
                *owner,
            )
        })
        .collect();
    let cancelled_slots: Vec<u32> = if cancel_all {
        Vec::new()
    } else {
        active.iter().map(|(slot, ..)| *slot).collect()
    };
    for (slot, pos, slot_output, owner) in active {
        cancel_touch_slot(state, handle, slot, pos, slot_output, owner, now);
    }
    if cancel_all {
        state.ui.clear_ui_touches();
        state.touch_owners.clear();
        state.touch_positions.clear();
        state.touch_outputs.clear();
        state.touch_gestures.forwarded.clear();
        state
            .timers
            .disarm(&nekoland_shell::ops::TimerKey::KeyRepeat);
        handle.cancel(state);
    } else {
        for slot in cancelled_slots {
            if state.touch_gestures.forwarded.remove(&TouchSlot(slot)) {
                let serial = smithay::utils::Serial::from(state.next_serial);
                state.next_serial += 1;
                state.last_input_serial = Some(serial);
                let time =
                    smithay::backend::input::InputTime::from_millis(millis_u32(state.clock_now()));
                handle.up(
                    state,
                    &UpEvent {
                        slot: Some(slot).into(),
                        serial,
                        time,
                    },
                );
                handle.frame(state);
            }
            state.touch_owners.remove(&slot);
            state.touch_positions.remove(&slot);
            state.touch_outputs.remove(&slot);
        }
    }
    finish_pending_rotation(state);
}

pub(crate) fn touch_cancel_all(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
) {
    let now = state.clock_now();
    let active: Vec<(u32, ShellPoint, Entity, nekoland_shell::TouchOwner)> = state
        .touch_owners
        .iter()
        .filter(|(slot, _)| state.touch_positions.contains_key(slot))
        .map(|(slot, owner)| {
            (
                *slot,
                state.touch_positions[slot],
                state
                    .touch_outputs
                    .get(slot)
                    .copied()
                    .unwrap_or(Entity::PLACEHOLDER),
                *owner,
            )
        })
        .collect();
    for (slot, pos, slot_output, owner) in active {
        cancel_touch_slot(state, handle, slot, pos, slot_output, owner, now);
    }
    state.ui.clear_ui_touches();
    state.touch_owners.clear();
    state.touch_positions.clear();
    state.touch_outputs.clear();
    state.touch_gestures.forwarded.clear();
    state
        .timers
        .disarm(&nekoland_shell::ops::TimerKey::KeyRepeat);
    handle.cancel(state);
    finish_pending_rotation(state);
}

fn cancel_ui_touches_on_output(state: &mut Nekoland, output: Entity) {
    let touches: Vec<(TouchSlot, Entity, UiTouch)> = state
        .ui
        .ui_touches()
        .filter(|(_, _, drag)| drag.output == output)
        .collect();
    for (slot, entity, drag) in touches {
        state
            .timers
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        state.ui.take_ui_touch(slot);
        super::ui_surface::touch_event(
            state,
            output,
            entity,
            slot.0,
            drag.last.x,
            drag.last.y,
            egui::TouchPhase::Cancel,
            nekoland_shell::ui::InputKind::Touch,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn cancel_touch_slot(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    slot: u32,
    pos: ShellPoint,
    slot_output: Entity,
    owner: nekoland_shell::TouchOwner,
    now: Duration,
) {
    match owner {
        nekoland_shell::TouchOwner::Ui(entity) => {
            state
                .timers
                .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot as u64));
            if let Some((_, drag)) = state.ui.take_ui_touch(TouchSlot(slot)) {
                super::ui_surface::touch_event(
                    state,
                    slot_output,
                    entity,
                    slot,
                    drag.last.x,
                    drag.last.y,
                    egui::TouchPhase::Cancel,
                    nekoland_shell::ui::InputKind::Touch,
                );
            }
        }
        nekoland_shell::TouchOwner::Osk
        | nekoland_shell::TouchOwner::VirtualPad
        | nekoland_shell::TouchOwner::Gesture
        | nekoland_shell::TouchOwner::Stage
        | nekoland_shell::TouchOwner::TakeOver => {
            if owner == nekoland_shell::TouchOwner::Gesture
                && state.client_touch_handover.remove(&slot)
            {
                let serial = smithay::utils::Serial::from(state.next_serial);
                state.next_serial += 1;
                state.last_input_serial = Some(serial);
                let time =
                    smithay::backend::input::InputTime::from_millis(millis_u32(state.clock_now()));
                handle.up(
                    state,
                    &UpEvent {
                        slot: Some(slot).into(),
                        serial,
                        time,
                    },
                );
                handle.frame(state);
            }
            send_owned_touch(
                state,
                TouchSlot(slot),
                TouchPhase::Cancel,
                pos,
                slot_output,
                now,
                owner,
            )
        }
        nekoland_shell::TouchOwner::Client
        | nekoland_shell::TouchOwner::LockSurface
        | nekoland_shell::TouchOwner::Dismiss(_) => {}
    }
}

fn ui_touch_down(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    entity: Entity,
    point: ShellPoint,
    now: Duration,
) {
    state.ui.begin_ui_touch(
        slot,
        UiTouch {
            entity,
            output,
            action: ui::UiAction::Consume,
            kind: ui::HitKind::Tap,
            slider_track: None,
            start: point,
            last: point,
            start_time: now,
            valid: true,
            popup: true,
        },
    );
    let long_press_ms = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.gestures.long_press_ms.max(1) as u64)
        .unwrap_or(450);
    state.timers.arm(
        nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64),
        now + Duration::from_millis(long_press_ms),
    );
    super::ui_surface::touch_event(
        state,
        output,
        entity,
        slot.0,
        point.x,
        point.y,
        egui::TouchPhase::Start,
        nekoland_shell::ui::InputKind::Touch,
    );
}

fn touch_down_locked(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: LockedArgs,
) -> Result<(), String> {
    let LockedArgs {
        output,
        slot,
        x,
        y,
        input_time,
    } = args;
    let surface = state
        .lock
        .surfaces
        .get(&output)
        .or_else(|| state.lock.surfaces.values().next())
        .map(|surface| surface.wl_surface().clone());
    let Some(surface) = surface else {
        return Ok(());
    };
    handle.down(
        state,
        Some((surface, Point::<f64, Logical>::from((0.0, 0.0)))),
        &DownEvent {
            slot: Some(slot.0).into(),
            location: Point::<f64, Logical>::from((x, y)),
            serial: Serial::from(state.next_serial),
            time: input_time,
        },
    );
    state.last_input_serial = Some(Serial::from(state.next_serial));
    state.next_serial += 1;
    state.touch_gestures.forwarded.insert(slot);
    handle.frame(state);
    Ok(())
}

fn touch_down_forward(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: DownForward,
) {
    let DownForward {
        output,
        slot,
        x,
        y,
        input_time,
    } = args;
    let Some(focus) = focus_under(state, output, x, y) else {
        return;
    };
    note_window_interaction(state, output, x, y, &focus.0);
    handle.down(
        state,
        Some(focus),
        &DownEvent {
            slot: Some(slot.0).into(),
            location: Point::<f64, Logical>::from((x, y)),
            serial: Serial::from(state.next_serial),
            time: input_time,
        },
    );
    state.last_input_serial = Some(Serial::from(state.next_serial));
    state.next_serial += 1;
    state.touch_gestures.forwarded.insert(slot);
    handle.frame(state);
    crate::runtime::sync_keyboard_focus(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takeover_only_cancels_forwarded_slots_on_its_output() {
        let first = Entity::from_bits(10);
        let second = Entity::from_bits(20);
        let forwarded = HashSet::from([TouchSlot(0), TouchSlot(1), TouchSlot(2)]);
        let outputs = HashMap::from([(0, first), (1, first), (2, second)]);

        assert_eq!(
            forwarded_slots_on_output(&forwarded, &outputs, first),
            vec![TouchSlot(0), TouchSlot(1)]
        );
        assert_eq!(
            forwarded_slots_on_output(&forwarded, &outputs, second),
            vec![TouchSlot(2)]
        );
    }
}
