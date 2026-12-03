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

pub(crate) fn dispatch_timer(state: &mut Nekoland, key: nekoland_shell::ops::TimerKey) {
    state.shell.deliver_timer(key);
}

pub(crate) fn arm_clock_timer(state: &mut Nekoland) {
    let power = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .map(|power| power.state)
        .unwrap_or_default();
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
                StageMode::Single(window) => state
                    .shell
                    .world()
                    .get::<TargetStates>(*window)
                    .is_none_or(|states| !states.fullscreen || reveal_visible),
                StageMode::Canvas | StageMode::Overview { .. } | StageMode::Split { .. } => true,
            })
    });
    if !matches!(
        power,
        nekoland_shell::system::PowerState::Off | nekoland_shell::system::PowerState::Suspending
    ) && visible
    {
        if !state
            .shell
            .timer_mut()
            .has(&nekoland_shell::ops::TimerKey::Clock)
        {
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
                .shell
                .timer_mut()
                .arm(nekoland_shell::ops::TimerKey::Clock, now + delay);
        }
    } else {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::Clock);
    }
}

pub(crate) fn update_idle_inhibition(state: &mut Nekoland) {
    let inhibited = !state.idle_inhibitors.is_empty();
    let changed = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_none_or(|power| power.inhibited != inhibited);
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::PowerInhibited(inhibited));
    if let Some(notifier) = state.idle_notifier.as_mut() {
        notifier.set_is_inhibited(inhibited);
    }
    if changed {
        crate::power::arm_idle(state);
        state.queue_all_outputs();
    }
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
