//! Main-loop glue for shell resources and timer messages (U0-6).

use super::*;
use crate::cli::ClockKind;

pub(crate) fn process_activity(state: &mut Nekoland) {
    if !state.power.activity_pending {
        return;
    }
    state.power.activity_pending = false;
    if let Some(notifier) = state.idle_notifier.as_mut() {
        notifier.notify_activity(&state.seat);
    }
    let last_activity = state.power.last_activity;
    state
        .shell
        .send(nekoland_shell::policy::UserActivity(last_activity));
}

pub(crate) fn arm_clock_timer(state: &mut Nekoland) {
    let power_state = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .map(|power| power.state)
        .unwrap_or_default();
    let locked = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SessionLock>()
        .is_some_and(|lock| lock.state != nekoland_shell::system::LockState::Unlocked);
    let power_off = matches!(
        power_state,
        nekoland_shell::system::PowerState::Off | nekoland_shell::system::PowerState::Suspending
    );
    let reveal_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::StatusBarReveal>()
        .is_some_and(|reveal| reveal.visible);
    let visible = state.outputs.iter().any(|(entity, _)| {
        state
            .shell
            .world()
            .get::<nekoland_shell::components::OutputStage>(*entity)
            .is_some_and(|stage| match &stage.0.mode {
                StageMode::Single(window) => {
                    let fullscreen = state
                        .shell
                        .world()
                        .get::<TargetStates>(*window)
                        .is_some_and(|states| states.fullscreen);
                    nekoland_shell::ui::top_bar_visible(
                        locked,
                        power_off,
                        fullscreen,
                        reveal_visible,
                    )
                }
                StageMode::Canvas | StageMode::Overview { .. } | StageMode::Split { .. } => true,
            })
    });
    if !locked && !power_off && visible {
        if !state.timers.has(&nekoland_shell::ops::TimerKey::Clock) {
            let now = state.clock_now();
            let delay = match state.clock.kind {
                ClockKind::Manual => {
                    let minute = Duration::from_secs(60).as_nanos();
                    Duration::from_nanos(
                        (minute - now.as_nanos() % minute).min(u32::MAX as u128) as u64
                    )
                }
                ClockKind::Real => {
                    let now = jiff::Zoned::now();
                    let remaining_seconds = 60 - now.second().clamp(0, 59) as u64;
                    Duration::from_secs(remaining_seconds).saturating_sub(Duration::from_nanos(
                        now.subsec_nanosecond().clamp(0, 999_999_999) as u64,
                    ))
                }
            };
            state
                .timers
                .arm(nekoland_shell::ops::TimerKey::Clock, now + delay);
        }
    } else {
        state.timers.disarm(&nekoland_shell::ops::TimerKey::Clock);
    }
}

pub(crate) fn update_idle_inhibition(state: &mut Nekoland) {
    let inhibited = !state.idle_inhibitors.is_empty();
    if let Some(notifier) = state.idle_notifier.as_mut() {
        notifier.set_is_inhibited(inhibited);
    }
    crate::power::arm_idle(state);
}

pub(crate) fn log_keyboard_focus(state: &Nekoland) {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    let target = state
        .shell
        .world()
        .get_resource::<nekoland_shell::KeyboardFocus>()
        .copied()
        .unwrap_or_default();
    tracing::debug!(?target, "keyboard focus after update");
}
