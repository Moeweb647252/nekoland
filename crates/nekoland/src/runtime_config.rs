//! Paths and clock selection owned by the runtime, not `Nekoland` (U0-5).

use std::path::PathBuf;

use crate::cli::ClockKind;

#[derive(Default)]
pub struct RuntimePaths {
    pub config: Option<PathBuf>,
    pub output_config: Option<PathBuf>,
}

pub struct ClockRuntime {
    pub kind: ClockKind,
    pub manual: std::time::Duration,
}

impl Default for ClockRuntime {
    fn default() -> Self {
        Self {
            kind: ClockKind::Real,
            manual: std::time::Duration::ZERO,
        }
    }
}
