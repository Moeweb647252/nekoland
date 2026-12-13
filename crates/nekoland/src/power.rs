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
    let previous = state.power.state;
    apply_dim_level(state, previous, next);
    state.power.state = next;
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

fn apply_dim_level(state: &mut Nekoland, previous: PowerState, next: PowerState) {
    // 09 §3: dimming multiplies the current backlight by `power.dim_level`;
    // waking restores the value captured when dimming started. Neither path
    // shows a brightness OSD or rewrites the recorded user brightness.
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.power.clone())
        .unwrap_or_default();
    match dim_transition(previous, next) {
        DimAction::Dim => {
            // Freeze the user's level; the backlight status events that follow
            // report the dimmed value, which must not become the new base.
            let base = if state.power.backlight_base > 0.0 {
                state.power.backlight_base
            } else {
                config.brightness.clamp(0.0, 1.0)
            };
            state.power.dim_base = Some(base);
            set_backlight_level(state, dimmed_level(base, config.dim_level));
        }
        DimAction::Restore => {
            if let Some(base) = state.power.dim_base.take() {
                set_backlight_level(state, base);
            }
        }
        DimAction::Keep => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DimAction {
    /// Entering `Dimmed`: apply `base × power.dim_level`.
    Dim,
    /// Leaving `Dimmed` for `Active`: restore the frozen level.
    Restore,
    /// No backlight change.
    Keep,
}

/// Pure state machine for the dimming transition (09 §3, §4), so it can be
/// unit tested without a compositor.
fn dim_transition(previous: PowerState, next: PowerState) -> DimAction {
    if next == PowerState::Dimmed && previous != PowerState::Dimmed {
        DimAction::Dim
    } else if next == PowerState::Active && previous != PowerState::Active {
        // 09 §4: Off/Suspending -> Active wakes the screen; if it was dimmed
        // before going off, the frozen user level comes back.
        DimAction::Restore
    } else {
        DimAction::Keep
    }
}

/// Backlight level applied when entering `Dimmed` (09 §3).
fn dimmed_level(base: f64, dim_level: f64) -> f64 {
    (base * dim_level.clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

fn set_backlight_level(state: &mut Nekoland, level: f64) {
    crate::dbus::send(
        state,
        crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetBrightness(level as f32)),
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimming_only_sets_and_restores_around_dimmed() {
        assert_eq!(
            dim_transition(PowerState::Active, PowerState::Dimmed),
            DimAction::Dim
        );
        assert_eq!(
            dim_transition(PowerState::Dimmed, PowerState::Active),
            DimAction::Restore
        );
        // Off/Suspending keep the dimmed level while the screen is off; the
        // wake back to Active restores the frozen user level (09 §3, §4).
        assert_eq!(
            dim_transition(PowerState::Dimmed, PowerState::Off),
            DimAction::Keep
        );
        assert_eq!(
            dim_transition(PowerState::Dimmed, PowerState::Suspending),
            DimAction::Keep
        );
        assert_eq!(
            dim_transition(PowerState::Off, PowerState::Active),
            DimAction::Restore
        );
        assert_eq!(
            dim_transition(PowerState::Suspending, PowerState::Active),
            DimAction::Restore
        );
        assert_eq!(
            dim_transition(PowerState::Active, PowerState::Active),
            DimAction::Keep
        );
    }

    #[test]
    fn dim_level_multiplies_the_base_brightness() {
        assert!((dimmed_level(0.8, 0.3) - 0.24).abs() <= f64::EPSILON);
        assert_eq!(dimmed_level(0.8, 2.0), 0.8);
    }
}
