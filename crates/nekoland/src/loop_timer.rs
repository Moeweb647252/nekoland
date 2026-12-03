//! The single calloop timer registration driven by `TimerService` (01 §5).

use std::time::Duration;

use smithay::reexports::calloop::RegistrationToken;

#[derive(Default)]
pub struct LoopTimer {
    source: Option<RegistrationToken>,
    registered_deadline: Option<Duration>,
    registrations: usize,
    registration_total: u64,
}

impl LoopTimer {
    pub fn registered(&self) -> usize {
        self.registrations
    }

    pub fn registration_total(&self) -> u64 {
        self.registration_total
    }

    pub fn matches(&self, deadline: Duration) -> bool {
        self.source.is_some() && self.registered_deadline == Some(deadline)
    }

    pub fn current(&self) -> Option<Duration> {
        self.source.as_ref().and(self.registered_deadline)
    }

    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    pub fn take(&mut self) -> Option<RegistrationToken> {
        self.registered_deadline = None;
        let source = self.source.take();
        if source.is_some() {
            self.registrations = self.registrations.saturating_sub(1);
        }
        source
    }

    pub fn register(&mut self, token: RegistrationToken, deadline: Duration) {
        self.source = Some(token);
        self.registered_deadline = Some(deadline);
        self.registrations = self.registrations.saturating_add(1);
        self.registration_total = self.registration_total.saturating_add(1);
    }

    pub fn clear(&mut self) {
        self.source = None;
        self.registered_deadline = None;
    }
}
