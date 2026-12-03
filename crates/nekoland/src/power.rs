//! Power state, idle and lock orchestration (09 §4–§5).

use std::time::Duration;

use bevy_ecs::prelude::*;
use nekoland_shell::{components::PowerLevel, system::PowerState};

use crate::state::Nekoland;

pub fn output_power_level(state: &Nekoland) -> PowerLevel {
    state
        .outputs
        .first()
        .and_then(|(entity, _)| {
            state
                .shell
                .world()
                .get::<nekoland_shell::components::OutputPower>(*entity)
        })
        .map(|power| power.0)
        .unwrap_or(PowerLevel::Off)
}

pub fn set_state(state: &mut Nekoland, next: PowerState) {
    let previous = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .map(|power| power.state)
        .unwrap_or_default();
    if next == PowerState::Off && previous != PowerState::Off {
        set_last_activity(state);
    }
    if next == PowerState::Active
        && matches!(
            previous,
            PowerState::Off | PowerState::Suspending | PowerState::Dimmed
        )
    {
        set_last_activity(state);
    }
    let changed = state.shell.set_power_state(next);
    let outputs: Vec<Entity> = state.outputs.iter().map(|(entity, _)| *entity).collect();
    for output in outputs {
        if next == PowerState::Off || next == PowerState::Suspending {
            if let Some(redraw) = state.outputs.redraw.get_mut(&output) {
                *redraw = crate::bridge::RedrawState::Idle;
            }
            crate::bridge::set_output_power(state, output, false);
        } else {
            if previous == PowerState::Off || previous == PowerState::Suspending {
                crate::bridge::set_output_power(state, output, true);
            }
            state.queue_redraw(output);
        }
    }
    if next == PowerState::Off || next == PowerState::Suspending {
        state.shell.timer_mut().clear();
        if let Some(handle) = state.seat.get_touch() {
            handle.cancel(state);
        }
        state.touch_gestures = crate::bridge::TouchGestures::default();
        suspend_windows(state, true);
    } else {
        suspend_windows(state, false);
    }
    if previous != next {
        let (dim_level, configured) = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| {
                (
                    config.0.power.dim_level.clamp(0.0, 1.0),
                    config.0.power.brightness.clamp(0.0, 1.0),
                )
            })
            .unwrap_or((0.3, 0.8));
        let base = if state.power.backlight_base <= 0.0 {
            configured
        } else {
            state.power.backlight_base
        };
        state.power.backlight_base = base;
        let desired = match next {
            PowerState::Active => base,
            PowerState::Dimmed => (base * dim_level).max(0.01),
            PowerState::Off | PowerState::Suspending => 0.0,
        };
        let brightness = state.shell.set_backlight_percent(desired);
        if let Some(value) = brightness {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetBrightness(value)),
            );
        }
    }
    if changed {
        state.queue_all_outputs();
    }
    sync_status_subscription(state);
    arm_idle(state);
}

fn set_last_activity(state: &mut Nekoland) {
    let now = state.clock_now();
    state.power.last_activity = now;
    state.shell.set_last_activity(now);
}

fn sync_status_subscription(state: &mut Nekoland) {
    let active = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_none_or(|power| matches!(power.state, PowerState::Active | PowerState::Dimmed));
    if state.power.status_bus_subscribed == active {
        return;
    }
    state.power.status_bus_subscribed = active;
    crate::dbus::send(
        state,
        crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetStatusSubscriptions(
            active,
        )),
    );
}

fn suspend_windows(state: &mut Nekoland, suspended: bool) {
    state.shell.set_suspended_windows(suspended);
}

pub fn prepare_for_sleep(state: &mut Nekoland, sleeping: bool) {
    if sleeping {
        if crate::bridge::locker_configured(state)
            && state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::SessionLock>()
                .is_some_and(|lock| lock.state == nekoland_shell::system::LockState::Unlocked)
        {
            crate::bridge::start_locker(state);
        }
        set_state(state, PowerState::Suspending);
    } else {
        set_state(state, PowerState::Active);
    }
}

pub fn arm_idle(state: &mut Nekoland) {
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.power.clone())
        .unwrap_or_default();
    let inhibited = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_some_and(|power| power.inhibited);
    let power_state = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .map(|power| power.state)
        .unwrap_or_default();
    let idle_for = state.clock_now().saturating_sub(state.power.last_activity);
    let timeout = match power_state {
        PowerState::Active if config.dim_after > 0 => {
            Some(Duration::from_secs(config.dim_after as u64).saturating_sub(idle_for))
        }
        PowerState::Dimmed if config.off_after > 0 => {
            Some(Duration::from_secs(config.off_after as u64).saturating_sub(idle_for))
        }
        PowerState::Off if config.suspend_after > 0 => {
            Some(Duration::from_secs(config.suspend_after as u64).saturating_sub(idle_for))
        }
        _ => None,
    };
    state
        .shell
        .timer_mut()
        .disarm(&nekoland_shell::ops::TimerKey::Idle);
    if inhibited {
        return;
    }
    if let Some(timeout) = timeout {
        state
            .shell
            .arm_timer(nekoland_shell::ops::TimerKey::Idle, timeout);
    }
}

pub fn idle_timer(state: &mut Nekoland) {
    let power = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .map(|power| power.state)
        .unwrap_or_default();
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.power.clone())
        .unwrap_or_default();
    let idle_for = state.clock_now().saturating_sub(state.power.last_activity);
    match power {
        PowerState::Active
            if config.dim_after > 0 && idle_for >= Duration::from_secs(config.dim_after as u64) =>
        {
            set_state(state, PowerState::Dimmed);
            arm_idle(state);
        }
        PowerState::Dimmed
            if config.off_after > 0 && idle_for >= Duration::from_secs(config.off_after as u64) =>
        {
            set_state(state, PowerState::Off);
            if config.lock_on_off && crate::bridge::locker_configured(state) {
                crate::bridge::start_locker(state);
            }
            arm_idle(state);
        }
        PowerState::Off
            if config.suspend_after > 0
                && idle_for >= Duration::from_secs(config.suspend_after as u64) =>
        {
            set_state(state, PowerState::Suspending);
        }
        _ => arm_idle(state),
    }
}
