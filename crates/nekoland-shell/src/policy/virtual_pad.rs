//! ECS systems driving the `VirtualPad` resource in `nekoland-shell`.

use std::time::Duration;

use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::prelude::*;

use crate::{
    ShellConfig,
    components::{InputDevices, OutputMode},
    geometry::Size,
    gesture::TouchPhase,
    ops::{Op, PendingOps, RedrawRequest, TimerKey},
    osk::Osk,
    shell::TouchOwner,
    system::{LockState, Power, PowerState, SessionLock},
    time::{FrameClock, TimerFired},
    ui::{Density, UiMetrics},
    virtual_pad::{VirtualPad, VirtualPadStep},
};

use super::OwnedTouch;

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualPadCmd {
    Enable,
    Disable,
    Toggle,
}

fn output_screen_and_bar(
    output: Entity,
    modes: &Query<&OutputMode>,
    config: &ShellConfig,
    devices: &InputDevices,
) -> (Size, f64) {
    let screen = modes
        .get(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_else(|_| Size::new(1280.0, 800.0));
    let touchscreen = devices
        .touchscreens
        .values()
        .any(|mapped| *mapped == output);
    let density = Density::resolve(&config.0, touchscreen, false);
    let bar_h = f64::from(UiMetrics::of(density).bar_height);
    (screen, bar_h)
}

fn push_step_ops(
    output: Entity,
    step: VirtualPadStep,
    _now: Duration,
    ops: &mut PendingOps,
    redraw: &mut RedrawRequest,
) {
    for event in step.events {
        ops.push(Op::VirtualPad(output, event));
    }
    if let Some(deadline) = step.next_deadline {
        let current = ops.0.iter().rev().find_map(|op| match op {
            Op::ArmTimerAt(TimerKey::VirtualPadTick, deadline) => Some(deadline),
            _ => None,
        });
        if current != Some(&deadline) {
            ops.push(Op::ArmTimerAt(TimerKey::VirtualPadTick, deadline));
        }
    } else {
        ops.push(Op::DisarmTimer(TimerKey::VirtualPadTick));
    }
    if step.needs_frame {
        redraw.queue(output);
    }
}

pub fn apply_virtual_pad_commands(
    mut commands: MessageReader<VirtualPadCmd>,
    mut pad: ResMut<VirtualPad>,
    mut osk: ResMut<Osk>,
    active: Res<crate::components::ActiveOutput>,
    mut ops: ResMut<PendingOps>,
) {
    for command in commands.read() {
        let next = match command {
            VirtualPadCmd::Enable => true,
            VirtualPadCmd::Disable => false,
            VirtualPadCmd::Toggle => !pad.enabled,
        };
        let output = pad
            .active_output
            .or(active.0)
            .unwrap_or(Entity::PLACEHOLDER);
        let events = pad.set_enabled(next);
        for event in events {
            ops.push(Op::VirtualPad(output, event));
        }
        if next {
            if osk.visible {
                osk.visible = false;
                osk.reason = None;
                osk.set_pressed(None);
            }
        } else {
            ops.push(Op::DisarmTimer(TimerKey::VirtualPadTick));
        }
    }
}

/// While Virtual Pad is enabled on an unlocked session, suppress automatic OSK
/// popups (from text-input, Fcitx5, or internal fields) so the on-screen
/// keyboard does not cover or disable the Virtual Pad.
pub fn suppress_auto_osk_while_virtual_pad_enabled(
    pad: Res<VirtualPad>,
    lock: Res<SessionLock>,
    mut osk: ResMut<Osk>,
) {
    if pad.enabled
        && lock.state == LockState::Unlocked
        && osk.visible
        && osk.reason == Some(crate::osk::OskReason::Auto)
    {
        osk.visible = false;
        osk.reason = None;
        osk.set_pressed(None);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn process_virtual_pad_touches(
    mut touches: MessageReader<OwnedTouch>,
    mut pad: ResMut<VirtualPad>,
    modes: Query<&OutputMode>,
    config: Res<ShellConfig>,
    devices: Res<InputDevices>,
    lock: Res<SessionLock>,
    power: Res<Power>,
    osk: Res<Osk>,
    mut ops: ResMut<PendingOps>,
    mut redraw: ResMut<RedrawRequest>,
) {
    let locked = lock.state != LockState::Unlocked;
    let power_off = matches!(power.state, PowerState::Off | PowerState::Suspending);
    let active = pad.is_active(locked, power_off, osk.visible);

    for touch in touches.read() {
        if touch.owner != TouchOwner::VirtualPad && !pad.has_binding(touch.slot) {
            continue;
        }
        let (screen, bar_h) = output_screen_and_bar(touch.output, &modes, &config, &devices);
        let step = match touch.phase {
            TouchPhase::Down if active => pad.on_touch_down(
                touch.output,
                touch.slot,
                touch.pos,
                screen,
                bar_h,
                touch.time,
            ),
            TouchPhase::Motion => {
                pad.on_touch_motion(touch.slot, touch.pos, screen, bar_h, touch.time)
            }
            TouchPhase::Up => pad.on_touch_up(touch.slot, screen, bar_h, touch.time),
            TouchPhase::Cancel => pad.on_touch_cancel(touch.slot, screen, bar_h, touch.time),
            TouchPhase::Down => None,
        };
        if let Some(step) = step {
            push_step_ops(touch.output, step, touch.time, &mut ops, &mut redraw);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn tick_virtual_pad(
    mut timers: MessageReader<TimerFired>,
    mut pad: ResMut<VirtualPad>,
    clock: Res<FrameClock>,
    modes: Query<&OutputMode>,
    config: Res<ShellConfig>,
    devices: Res<InputDevices>,
    active_output: Res<crate::components::ActiveOutput>,
    lock: Res<SessionLock>,
    power: Res<Power>,
    osk: Res<Osk>,
    mut ops: ResMut<PendingOps>,
    mut redraw: ResMut<RedrawRequest>,
) {
    let timer_fired = timers
        .read()
        .any(|fired| fired.0 == TimerKey::VirtualPadTick);
    let locked = lock.state != LockState::Unlocked;
    let power_off = matches!(power.state, PowerState::Off | PowerState::Suspending);
    let gated_off = !pad.is_active(locked, power_off, osk.visible);
    let now = clock.now;

    if gated_off {
        let has_work = {
            let inner = pad.bypass_change_detection();
            inner.has_active_touch() || inner.next_deadline().is_some() || inner.needs_frame(now)
        };
        if has_work || timer_fired {
            let output = pad
                .active_output
                .or(active_output.0)
                .unwrap_or(Entity::PLACEHOLDER);
            let (screen, bar_h) = output_screen_and_bar(output, &modes, &config, &devices);
            let step = pad.cancel_all(screen, bar_h, now);
            push_step_ops(output, step, now, &mut ops, &mut redraw);
        }
        return;
    }

    let animating = pad.bypass_change_detection().needs_frame(now);
    if !timer_fired && !animating {
        return;
    }
    let output = pad
        .active_output
        .or(active_output.0)
        .unwrap_or(Entity::PLACEHOLDER);
    let (screen, bar_h) = output_screen_and_bar(output, &modes, &config, &devices);
    let step = pad.tick(screen, bar_h, now);
    push_step_ops(output, step, now, &mut ops, &mut redraw);
}

pub fn virtual_pad_needs_tick(
    mut timers: MessageReader<TimerFired>,
    pad: Res<VirtualPad>,
    clock: Res<FrameClock>,
    lock: Res<SessionLock>,
    power: Res<Power>,
    osk: Res<Osk>,
) -> bool {
    let timer_fired = timers
        .read()
        .any(|fired| fired.0 == TimerKey::VirtualPadTick);
    let animating = pad.needs_frame(clock.now);
    let gated_off = !pad.is_active(
        lock.state != LockState::Unlocked,
        matches!(power.state, PowerState::Off | PowerState::Suspending),
        osk.visible,
    );
    timer_fired
        || animating
        || (gated_off && (pad.has_active_touch() || pad.next_deadline().is_some()))
}
