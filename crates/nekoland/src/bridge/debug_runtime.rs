//! IPC/debug statistics owned by `Nekoland` (U0-5).

use nekoland_ipc::Stats;

pub struct DebugRuntime {
    pub stats: Stats,
}

impl Default for DebugRuntime {
    fn default() -> Self {
        Self {
            stats: Stats {
                loop_iterations: 0,
                layout_updates: 0,
                schedule_runs: 0,
                armed_timers: Vec::new(),
                registered_timers: 0,
                timer_registration_total: 0,
                frames: Default::default(),
                rss_kb: 0,
                threads: Vec::new(),
            },
        }
    }
}
