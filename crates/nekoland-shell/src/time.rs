use std::{collections::BTreeMap, time::Duration};

use bevy_ecs::prelude::*;
use rustix::time::{ClockId, clock_gettime};

use crate::ops::TimerKey;

pub fn monotonic_now() -> Duration {
    let now = clock_gettime(ClockId::Monotonic);
    Duration::from_secs(now.tv_sec.max(0) as u64)
        .saturating_add(Duration::from_nanos(now.tv_nsec.max(0) as u64))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMode {
    Real,
    Manual,
}

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct FrameClock {
    pub now: Duration,
    pub mode: ClockMode,
    pub next_present: BTreeMap<Entity, Duration>,
}

impl FrameClock {
    pub fn new(mode: ClockMode) -> Self {
        Self {
            now: match mode {
                ClockMode::Real => monotonic_now(),
                ClockMode::Manual => Duration::ZERO,
            },
            mode,
            next_present: BTreeMap::new(),
        }
    }

    pub fn set_now(&mut self, now: Duration) {
        if now > self.now || self.mode == ClockMode::Manual {
            self.now = now;
        }
    }

    pub fn advance(&mut self, delta: Duration) {
        self.now += delta;
    }

    pub fn next_present(&self, output: Entity) -> Duration {
        self.next_present.get(&output).copied().unwrap_or(self.now)
    }

    pub fn set_next_present(&mut self, output: Entity, at: Duration) {
        self.next_present.insert(output, at);
    }
}

impl Default for FrameClock {
    fn default() -> Self {
        Self::new(ClockMode::Manual)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct TimerService {
    deadlines: BTreeMap<TimerKey, Duration>,
    /// Number of absolute `VirtualPadTick` deadline changes. Duplicate
    /// re-arms with the same deadline do not increment this.
    pub virtual_pad_rearms: u64,
}

impl TimerService {
    pub fn arm(&mut self, key: TimerKey, at: Duration) {
        if key == TimerKey::VirtualPadTick {
            if self.deadlines.get(&key) == Some(&at) {
                return;
            }
            self.virtual_pad_rearms = self.virtual_pad_rearms.saturating_add(1);
        }
        self.deadlines.insert(key, at);
    }

    pub fn disarm(&mut self, key: &TimerKey) {
        self.deadlines.remove(key);
    }

    pub fn deadline(&self, key: &TimerKey) -> Option<Duration> {
        self.deadlines.get(key).copied()
    }

    pub fn armed(&self) -> impl Iterator<Item = (&TimerKey, &Duration)> {
        self.deadlines.iter()
    }

    pub fn armed_names(&self) -> Vec<String> {
        self.deadlines.keys().map(TimerKey::name).collect()
    }

    pub fn due(&self, now: Duration) -> Vec<TimerKey> {
        self.deadlines
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(key, _)| key.clone())
            .collect()
    }

    pub fn remove_due(&mut self, now: Duration) -> Vec<TimerKey> {
        let keys: Vec<TimerKey> = self
            .deadlines
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &keys {
            self.deadlines.remove(key);
        }
        keys
    }

    pub fn clear(&mut self) {
        self.deadlines.clear();
    }

    pub fn replace(&mut self, other: TimerService) {
        self.deadlines = other.deadlines;
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        self.deadlines.values().copied().min()
    }

    pub fn has(&self, key: &TimerKey) -> bool {
        self.deadlines.contains_key(key)
    }

    pub fn armed_count(&self) -> usize {
        self.deadlines.len()
    }
}

#[derive(Message, Debug, Clone, PartialEq)]
pub struct TimerFired(pub TimerKey);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_clock_moves_forward() {
        let mut clock = FrameClock::new(ClockMode::Manual);
        clock.advance(Duration::from_millis(16));
        assert_eq!(clock.now, Duration::from_millis(16));
    }

    #[test]
    fn timers_fire_once_and_are_removed() {
        let mut timers = TimerService::default();
        timers.arm(TimerKey::Idle, Duration::from_millis(100));
        assert!(timers.due(Duration::from_millis(99)).is_empty());
        let fired = timers.remove_due(Duration::from_millis(100));
        assert_eq!(fired, vec![TimerKey::Idle]);
        assert!(timers.armed().next().is_none());
    }

    #[test]
    fn rearming_replaces_deadline() {
        let mut timers = TimerService::default();
        timers.arm(TimerKey::Clock, Duration::from_secs(1));
        timers.arm(TimerKey::Clock, Duration::from_secs(2));
        assert_eq!(timers.next_deadline(), Some(Duration::from_secs(2)));
    }

    #[test]
    fn real_clock_starts_at_monotonic_time() {
        let before = monotonic_now();
        let clock = FrameClock::new(ClockMode::Real);
        let after = monotonic_now();
        assert!(clock.now >= before);
        assert!(clock.now <= after);
    }
}
