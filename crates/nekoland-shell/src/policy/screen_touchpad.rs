use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::prelude::*;

use crate::{
    TouchOwner,
    components::{InputDevices, OutputMode, TouchMode},
    gesture::TouchPhase,
    ops::{Op, TimerKey},
    system::{LockState, Power, PowerState, SessionLock},
    time::FrameClock,
    ui::PointerButton,
    virtual_pad::{
        BTN_LEFT, BTN_RIGHT, TouchpadSide, TouchpadState, TouchpadTuning, VirtualPadEvent,
    },
};

use super::{InputCmd, OwnedTouch, PointerGestures};

pub fn update_screen_touchpad(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: ResMut<PointerGestures>,
    config: Res<crate::ShellConfig>,
    devices: Res<InputDevices>,
    clock: Res<FrameClock>,
    outputs: Query<(), With<OutputMode>>,
    (lock, power): (Res<SessionLock>, Res<Power>),
    mut commands: MessageWriter<InputCmd>,
) {
    let enabled = devices.touch_mode == TouchMode::Touchpad
        && lock.state == LockState::Unlocked
        && matches!(power.state, PowerState::Active | PowerState::Dimmed);
    let tuning = TouchpadTuning::from_touchscreen(&config.0.input.touchscreen);
    let screen = &mut gestures.bypass_change_detection().screen_touchpad;
    if let Some((_, pad)) = screen.as_mut() {
        pad.set_tuning(tuning);
    }
    if !enabled && screen.is_none() {
        touches.clear();
        return;
    }
    let previous = screen
        .as_ref()
        .and_then(|(_, pad)| pad.long_press_deadline());
    let mut events = Vec::new();
    if screen
        .as_ref()
        .is_some_and(|(output, _)| !enabled || !outputs.contains(*output))
        && let Some((output, mut pad)) = screen.take()
    {
        pad.cancel_all(&mut events);
        emit_pointer_ops(output, &mut events, &mut commands);
    }

    for touch in touches.read() {
        if !enabled || touch.owner != TouchOwner::Stage {
            continue;
        }
        if touch.phase == TouchPhase::Down
            && outputs.contains(touch.output)
            && screen
                .as_ref()
                .is_none_or(|(output, pad)| *output != touch.output && !pad.has_active_touch())
        {
            *screen = Some((touch.output, TouchpadState::with_tuning(tuning)));
        }
        let Some((output, pad)) = screen
            .as_mut()
            .filter(|(output, _)| *output == touch.output)
        else {
            continue;
        };
        update_contact(pad, touch, &mut events);
        emit_pointer_ops(*output, &mut events, &mut commands);
    }

    let mut next = screen
        .as_ref()
        .and_then(|(_, pad)| pad.long_press_deadline());
    if next.is_some_and(|deadline| clock.now >= deadline)
        && let Some((output, pad)) = screen.as_mut()
    {
        pad.tick(clock.now, &mut events);
        emit_pointer_ops(*output, &mut events, &mut commands);
        next = pad.long_press_deadline();
    }
    if next != previous {
        let op = match next {
            Some(deadline) => Op::ArmTimerAt(TimerKey::TouchpadLongPress, deadline),
            None => Op::DisarmTimer(TimerKey::TouchpadLongPress),
        };
        commands.write(InputCmd::Op(op));
    }
}

fn update_contact(pad: &mut TouchpadState, touch: &OwnedTouch, events: &mut Vec<VirtualPadEvent>) {
    match touch.phase {
        TouchPhase::Down => {
            let side = if pad.has_active_touch() {
                TouchpadSide::Right
            } else {
                TouchpadSide::Left
            };
            pad.on_down(touch.slot, side, touch.pos, touch.time, events);
        }
        TouchPhase::Motion => pad.on_motion(touch.slot, touch.pos, touch.time, events),
        TouchPhase::Up => {
            if pad
                .long_press_deadline()
                .is_some_and(|deadline| touch.time >= deadline)
            {
                pad.tick(touch.time, events);
            }
            pad.on_up(touch.slot, touch.time, events);
        }
        TouchPhase::Cancel => pad.on_cancel(touch.slot, events),
    }
}

fn emit_pointer_ops(
    output: Entity,
    events: &mut Vec<VirtualPadEvent>,
    commands: &mut MessageWriter<InputCmd>,
) {
    for event in events.drain(..) {
        let op = match event {
            VirtualPadEvent::PointerMotion { dx, dy } => Op::PointerMotion { output, dx, dy },
            VirtualPadEvent::PointerButton { button, pressed } => {
                let button = match button {
                    BTN_LEFT => PointerButton::Primary,
                    BTN_RIGHT => PointerButton::Secondary,
                    _ => continue,
                };
                Op::PointerButton {
                    output,
                    button,
                    pressed,
                }
            }
            VirtualPadEvent::PointerAxis { dx, dy } => Op::PointerAxis { output, dx, dy },
            VirtualPadEvent::Key { .. } => continue,
        };
        commands.write(InputCmd::Op(op));
    }
}
