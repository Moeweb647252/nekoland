//! Runtime state grouped by subsystem, kept off the `Nekoland` handle list.

use std::collections::HashMap;

use bevy_ecs::prelude::Entity;
use nekoland_shell::components::WantsDecoration;

use crate::{
    bridge::{
        DebugRuntime, ImeRuntime, InputState, LockRuntime, OutputRuntime, PowerState,
        SessionRuntime, SystemRuntime, TransactionRuntime,
    },
    ipc_runtime::IpcRuntime,
    loop_timer::LoopTimer,
    runtime_config::{ClockRuntime, RuntimePaths},
    services::ServiceHandles,
    ui_runtime::UiRuntime,
};

pub struct RuntimeState {
    pub ipc: IpcRuntime,
    pub loop_timer: LoopTimer,
    pub outputs: OutputRuntime,
    pub clock: ClockRuntime,
    pub debug: DebugRuntime,
    pub paths: RuntimePaths,
    pub power: PowerState,
    pub input: InputState,
    pub decorations: DecorationRuntime,
    pub transaction: TransactionRuntime,
    pub(crate) rotation_animation: crate::bridge::RotationAnimation,
    pub session: SessionRuntime,
    pub services: ServiceHandles,
    pub ui: UiRuntime,
    pub ime: ImeRuntime,
    pub lock: LockRuntime,
    pub system: SystemRuntime,
}

#[derive(Default)]
pub struct DecorationRuntime {
    pub xdg: HashMap<Entity, WantsDecoration>,
    pub kde: HashMap<Entity, WantsDecoration>,
}

impl DecorationRuntime {
    pub fn wants(&self, entity: Entity) -> WantsDecoration {
        self.xdg
            .get(&entity)
            .or_else(|| self.kde.get(&entity))
            .copied()
            .unwrap_or_default()
    }
}

impl std::ops::Deref for RuntimeState {
    type Target = InputState;

    fn deref(&self) -> &Self::Target {
        &self.input
    }
}

impl std::ops::DerefMut for RuntimeState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.input
    }
}
