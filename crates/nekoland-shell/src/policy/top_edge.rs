//! Pointer top-edge dwell policy (05 §6, 07 §4).

use bevy_ecs::prelude::*;
use std::time::Duration;

use crate::{
    components::{OnOutput, TargetStates},
    ops::{Op, PendingOps, TimerKey},
    system::{PowerState, StatusBarReveal},
};

use super::PointerAt;

pub fn handle_pointer_top_edge(
    mut positions: MessageReader<PointerAt>,
    config: Res<crate::ShellConfig>,
    power: Res<crate::system::Power>,
    reveal: Res<StatusBarReveal>,
    windows: Query<(&TargetStates, &OnOutput)>,
    mut armed: ResMut<super::TopEdgeDwellArmed>,
    mut ops: ResMut<PendingOps>,
) {
    let Some(position) = positions.read().last().cloned() else {
        return;
    };
    if !matches!(power.state, PowerState::Active | PowerState::Dimmed) {
        if armed.0 {
            ops.push(Op::DisarmTimer(TimerKey::TopEdgeDwell));
            armed.0 = false;
        }
        return;
    }
    let fullscreen = windows
        .iter()
        .any(|(states, on)| on.0 == position.output && states.fullscreen);
    let in_top_edge = position.pos.y <= f64::from(config.0.gestures.top_edge);
    let should_arm = fullscreen && !reveal.visible && in_top_edge;
    if should_arm && !armed.0 {
        armed.0 = true;
        ops.push(Op::ArmTimer(
            TimerKey::TopEdgeDwell,
            Duration::from_millis(500),
        ));
    } else if !should_arm && armed.0 {
        armed.0 = false;
        ops.push(Op::DisarmTimer(TimerKey::TopEdgeDwell));
    }
}
