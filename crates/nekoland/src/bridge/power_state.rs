//! Power and session-lock runtime state owned by `Nekoland` (U0-5).

use std::{collections::HashMap, process::Child, time::Duration};

use bevy_ecs::prelude::Entity;
use smithay::reexports::calloop::RegistrationToken;
use smithay::wayland::session_lock::{LockSurface, SessionLocker};

pub struct PowerState {
    pub backlight_base: f64,
    pub last_activity: Duration,
    pub activity_pending: bool,
    pub status_bus_subscribed: bool,
    /// Power state as last applied by `crate::power::set_state`. The shell's
    /// `Power` resource is already updated by the time the `Op` reaches the
    /// bin, so it cannot tell which state the bin is transitioning from.
    pub state: nekoland_shell::system::PowerState,
    /// Brightness of the user's slider (09 §3), restored on wake from `Dimmed`.
    pub dim_base: Option<f64>,
}

impl Default for PowerState {
    fn default() -> Self {
        Self {
            backlight_base: 0.0,
            last_activity: Duration::ZERO,
            activity_pending: false,
            status_bus_subscribed: true,
            state: nekoland_shell::system::PowerState::default(),
            dim_base: None,
        }
    }
}

#[derive(Default)]
pub struct LockRuntime {
    pub surfaces: HashMap<Entity, LockSurface>,
    pub pending: Option<SessionLocker>,
    pub process: Option<Child>,
    pub pidfd: Option<RegistrationToken>,
}
