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
    let outputs: Vec<Entity> = state.outputs.iter().map(|(entity, _)| *entity).collect();
    for output in outputs {
        if next == PowerState::Off || next == PowerState::Suspending {
            crate::bridge::reset_redraw(state, output);
        } else {
            state.queue_redraw(output);
        }
    }
    if next == PowerState::Off || next == PowerState::Suspending {
        state.timers.clear();
        if let Some(handle) = state.seat.get_touch() {
            handle.cancel(state);
        }
        state.touch_gestures = crate::bridge::TouchGestures::default();
        state.touch_owners.clear();
        state.touch_positions.clear();
        state.touch_outputs.clear();
        state.ui.clear_ui_touches();
    }
    if !matches!(next, PowerState::Off | PowerState::Suspending) {
        state.queue_all_outputs();
    }
    sync_status_subscription(state);
    arm_idle(state);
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

pub fn prepare_for_sleep(state: &mut Nekoland, sleeping: bool) {
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::PrepareForSleep(sleeping));
}

pub fn arm_idle(state: &mut Nekoland) {
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.power.clone())
        .unwrap_or_default();
    let inhibited = !state.idle_inhibitors.is_empty();
    let power_state = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .map(|power| power.state)
        .unwrap_or_default();
    let last_activity = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::LastActivity>()
        .map(|activity| activity.0)
        .filter(|last_activity| !last_activity.is_zero())
        .unwrap_or(state.power.last_activity);
    let idle_for = state.clock_now().saturating_sub(last_activity);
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
    state.timers.disarm(&nekoland_shell::ops::TimerKey::Idle);
    if inhibited {
        return;
    }
    if let Some(timeout) = timeout {
        state.arm_timer_after(nekoland_shell::ops::TimerKey::Idle, timeout);
    }
}
