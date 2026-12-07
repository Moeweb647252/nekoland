//! Touch gesture recognisers. They are pure state machines so threshold
//! boundaries can be tested without a display (05 §4).

use std::time::Duration;

use crate::{
    config::GesturesConfig,
    geometry::{Point, Rect, Size},
    stage::StageKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TouchSlot(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Motion,
    Up,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchSample {
    pub slot: TouchSlot,
    pub phase: TouchPhase,
    pub pos: Point,
    pub time: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity {
    pub x: f64,
    pub y: f64,
}

impl Velocity {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwipeTracker {
    samples: Vec<TouchSample>,
    window: Duration,
}

impl SwipeTracker {
    pub fn new(window: Duration) -> Self {
        Self {
            samples: Vec::new(),
            window,
        }
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    pub fn push(&mut self, sample: TouchSample) {
        self.samples.push(sample);
        let cutoff = sample.time.saturating_sub(self.window);
        self.samples.retain(|entry| entry.time >= cutoff);
    }

    pub fn velocity(&self) -> Velocity {
        let (Some(first), Some(last)) = (self.samples.first(), self.samples.last()) else {
            return Velocity::ZERO;
        };
        let dt = last.time.saturating_sub(first.time).as_secs_f64();
        if dt <= f64::EPSILON {
            return Velocity::ZERO;
        }
        Velocity {
            x: (last.pos.x - first.pos.x) / dt,
            y: (last.pos.y - first.pos.y) / dt,
        }
    }

    pub fn projected_end(&self, decay: Duration) -> Point {
        let velocity = self.velocity();
        let last = self
            .samples
            .last()
            .map(|sample| sample.pos)
            .unwrap_or_default();
        Point::new(
            last.x + velocity.x * decay.as_secs_f64(),
            last.y + velocity.y * decay.as_secs_f64(),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureKind {
    Launchpad,
    WindowList,
    ControlCenter,
    NotificationCenter,
    PreviousApp,
    NextApp,
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RightEdgeGesture {
    start: Point,
    slot: TouchSlot,
    tracker: SwipeTracker,
    panel_width: f64,
    open: bool,
    initial_progress: f64,
}

impl RightEdgeGesture {
    pub fn new(panel_width: f64) -> Self {
        Self {
            start: Point::ZERO,
            slot: TouchSlot(0),
            tracker: SwipeTracker::new(Duration::from_millis(150)),
            panel_width: panel_width.max(1.0),
            open: false,
            initial_progress: 0.0,
        }
    }

    pub fn begin(&mut self, sample: TouchSample, open: bool, initial_progress: f64) {
        self.start = sample.pos;
        self.slot = sample.slot;
        self.tracker.reset();
        self.tracker.push(sample);
        self.open = open;
        self.initial_progress = initial_progress.clamp(0.0, 1.0);
    }

    pub fn update(&mut self, sample: TouchSample) -> Option<GestureProgress> {
        if sample.slot != self.slot || sample.phase != TouchPhase::Motion {
            return None;
        }
        self.tracker.push(sample);
        let distance = self.start.x - sample.pos.x;
        Some(GestureProgress {
            kind: GestureKind::NotificationCenter,
            progress: (self.initial_progress + distance / self.panel_width).clamp(0.0, 1.0),
            distance: Point::new(distance, 0.0),
        })
    }

    pub fn finish(&mut self, config: &GesturesConfig, panel_width: f64) -> bool {
        let velocity = self.tracker.velocity();
        let last = self
            .tracker
            .samples
            .last()
            .map(|sample| sample.pos)
            .unwrap_or(self.start);
        let progress = (self.initial_progress + (self.start.x - last.x) / panel_width.max(1.0))
            .clamp(0.0, 1.0);
        if self.open {
            progress > 1.0 - config.panel_open && velocity.x < config.panel_velocity
        } else {
            progress >= config.panel_open || velocity.x <= -config.panel_velocity
        }
    }

    /// Progress units per second at release. Progress in `update` is
    /// `initial + (start.x - x) / width`.
    pub fn progress_velocity(&self) -> f64 {
        -self.tracker.velocity().x / self.panel_width
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GestureProgress {
    pub kind: GestureKind,
    pub progress: f64,
    pub distance: Point,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BottomEdgeGesture {
    start: Point,
    slot: TouchSlot,
    tracker: SwipeTracker,
    display: Size,
    paused: bool,
    last_velocity: Velocity,
    pause_distance: f64,
    pause_speed: f64,
}

impl BottomEdgeGesture {
    pub fn new(display: Size, config: &GesturesConfig) -> Self {
        Self {
            start: Point::ZERO,
            slot: TouchSlot(0),
            tracker: SwipeTracker::new(Duration::from_millis(150)),
            display,
            paused: false,
            last_velocity: Velocity::ZERO,
            pause_distance: config.pause_min_distance,
            pause_speed: config.pause_speed,
        }
    }

    pub fn begin(&mut self, sample: TouchSample) {
        self.start = sample.pos;
        self.tracker.reset();
        self.tracker.push(sample);
        self.slot = sample.slot;
        self.paused = false;
    }

    pub fn update(&mut self, sample: TouchSample) -> Option<GestureProgress> {
        if sample.slot != self.slot || sample.phase != TouchPhase::Motion {
            return None;
        }
        self.tracker.push(sample);
        self.last_velocity = self.tracker.velocity();
        let distance = Point::new(sample.pos.x - self.start.x, self.start.y - sample.pos.y);
        Some(GestureProgress {
            kind: if self.paused {
                GestureKind::WindowList
            } else {
                GestureKind::Launchpad
            },
            progress: (distance.y / (self.display.height * 0.3)).clamp(0.0, 1.0),
            distance,
        })
    }

    pub fn should_arm_pause(&self) -> bool {
        let distance = self
            .tracker
            .samples
            .last()
            .map(|sample| self.start.y - sample.pos.y)
            .unwrap_or_default();
        distance > self.display.height * self.pause_distance
            && self.tracker.velocity().y.abs() < self.pause_speed
    }

    pub fn mark_paused(&mut self) {
        self.paused = true;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn finish(&mut self, config: &GesturesConfig, stage: StageKind) -> GestureKind {
        let velocity = if self.tracker.velocity() == Velocity::ZERO {
            self.last_velocity
        } else {
            self.tracker.velocity()
        };
        let last = self
            .tracker
            .samples
            .last()
            .map(|s| s.pos)
            .unwrap_or(self.start);
        let dx = last.x - self.start.x;
        let dy = self.start.y - last.y;
        if dx.abs() > dy.abs() * 2.0
            && (dx.abs() > config.switch_distance || velocity.x.abs() > config.switch_velocity)
        {
            return if dx < 0.0 {
                GestureKind::NextApp
            } else {
                GestureKind::PreviousApp
            };
        }
        if stage == StageKind::Overview {
            return GestureKind::WindowList;
        }
        if self.paused && -velocity.y < config.switch_velocity {
            return GestureKind::WindowList;
        }
        let progress = (dy / (self.display.height * 0.3).max(1.0)).clamp(0.0, 1.0);
        if progress >= config.launchpad_open || -velocity.y >= config.launchpad_velocity {
            return GestureKind::Launchpad;
        }
        GestureKind::Cancel
    }

    /// Progress units per second at release. Progress in `update` is
    /// `(start.y - y) / (height * 0.3)`.
    pub fn progress_velocity(&self) -> f64 {
        let velocity = if self.tracker.velocity() == Velocity::ZERO {
            self.last_velocity
        } else {
            self.tracker.velocity()
        };
        -velocity.y / (self.display.height * 0.3).max(1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwipeAxis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FourFingerGesture {
    start: Point,
    last: Point,
    tracker: SwipeTracker,
    display: Size,
    fingers: u32,
    axis: Option<SwipeAxis>,
    lock_distance: f64,
    start_delay: Duration,
}

impl FourFingerGesture {
    pub fn begin(
        sample: TouchSample,
        fingers: u32,
        display: Size,
        config: &GesturesConfig,
    ) -> Self {
        let mut tracker = SwipeTracker::new(Duration::from_millis(150));
        tracker.push(sample);
        Self {
            start: sample.pos,
            last: sample.pos,
            tracker,
            display,
            fingers,
            axis: None,
            lock_distance: config.four_finger_lock.max(0.0),
            start_delay: Duration::from_millis(10),
        }
    }

    pub fn upgrade(&mut self, fingers: u32) -> bool {
        if fingers <= self.fingers || self.axis.is_some() {
            return false;
        }
        self.fingers = fingers;
        true
    }

    pub fn fingers(&self) -> u32 {
        self.fingers
    }

    pub fn update(&mut self, sample: TouchSample) -> Option<GestureProgress> {
        self.tracker.push(sample);
        self.last = sample.pos;
        let delta = sample.pos - self.start;
        if self.axis.is_none() {
            let distance = (delta.x * delta.x + delta.y * delta.y).sqrt();
            if distance < self.lock_distance {
                return None;
            }
            self.axis = Some(if delta.x.abs() > delta.y.abs() {
                SwipeAxis::Horizontal
            } else {
                SwipeAxis::Vertical
            });
        }
        let axis = self.axis?;
        let (distance, progress) = match axis {
            SwipeAxis::Horizontal => (delta.x, 0.0),
            SwipeAxis::Vertical => {
                let dy = sample.pos.y - self.start.y;
                (
                    dy,
                    (dy.abs() / (self.display.height * 0.3).max(1.0)).clamp(0.0, 1.0),
                )
            }
        };
        Some(GestureProgress {
            kind: if distance <= 0.0 {
                GestureKind::Launchpad
            } else {
                GestureKind::WindowList
            },
            progress,
            distance: Point::new(delta.x, delta.y),
        })
    }

    pub fn finish(
        &self,
        config: &GesturesConfig,
        launchpad_open: bool,
        window_list_open: bool,
    ) -> GestureKind {
        let Some(axis) = self.axis else {
            return GestureKind::Cancel;
        };
        let delta = self.last - self.start;
        let velocity = self.tracker.velocity();
        match axis {
            SwipeAxis::Horizontal => {
                if launchpad_open {
                    return GestureKind::Cancel;
                }
                if delta.x < 0.0 {
                    GestureKind::NextApp
                } else {
                    GestureKind::PreviousApp
                }
            }
            SwipeAxis::Vertical => {
                let up = delta.y < 0.0;
                let progress =
                    (delta.y.abs() / (self.display.height * 0.3).max(1.0)).clamp(0.0, 1.0);
                let fast = velocity.y.abs() >= config.four_finger_velocity;
                if progress < config.four_finger_open && !fast {
                    return GestureKind::Cancel;
                }
                if up {
                    if window_list_open {
                        GestureKind::WindowList
                    } else {
                        GestureKind::Launchpad
                    }
                } else if launchpad_open {
                    GestureKind::Launchpad
                } else {
                    GestureKind::WindowList
                }
            }
        }
    }

    pub fn display(&self) -> Size {
        self.display
    }

    pub fn start_delay(&self) -> Duration {
        self.start_delay
    }

    /// Progress units per second toward the gesture's `kind` target.
    pub fn progress_velocity(&self, kind: GestureKind) -> f64 {
        if !matches!(self.axis, Some(SwipeAxis::Vertical)) {
            return 0.0;
        }
        let velocity = self.tracker.velocity().y;
        let scale = (self.display.height * 0.3).max(1.0);
        match kind {
            GestureKind::Launchpad => -velocity / scale,
            GestureKind::WindowList => velocity / scale,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopEdgeGesture {
    start: Point,
    slot: TouchSlot,
    tracker: SwipeTracker,
    panel_height: f64,
    open: bool,
    initial_progress: f64,
}

impl TopEdgeGesture {
    pub fn new(panel_height: f64) -> Self {
        Self {
            start: Point::ZERO,
            slot: TouchSlot(0),
            tracker: SwipeTracker::new(Duration::from_millis(150)),
            panel_height: panel_height.max(1.0),
            open: false,
            initial_progress: 0.0,
        }
    }

    pub fn begin(&mut self, sample: TouchSample, open: bool) {
        self.begin_at(sample, open, if open { 1.0 } else { 0.0 });
    }

    pub fn begin_at(&mut self, sample: TouchSample, open: bool, initial_progress: f64) {
        self.start = sample.pos;
        self.slot = sample.slot;
        self.tracker.reset();
        self.tracker.push(sample);
        self.open = open;
        self.initial_progress = initial_progress.clamp(0.0, 1.0);
    }

    pub fn update(&mut self, sample: TouchSample) -> Option<GestureProgress> {
        if sample.slot != self.slot || sample.phase != TouchPhase::Motion {
            return None;
        }
        self.tracker.push(sample);
        let distance = sample.pos.y - self.start.y;
        Some(GestureProgress {
            kind: GestureKind::ControlCenter,
            progress: (self.initial_progress + distance / self.panel_height).clamp(0.0, 1.0),
            distance: Point::new(0.0, distance),
        })
    }

    pub fn finish(&mut self, config: &GesturesConfig, panel_height: f64) -> bool {
        let velocity = self.tracker.velocity();
        let last = self
            .tracker
            .samples
            .last()
            .map(|s| s.pos)
            .unwrap_or(self.start);
        let progress = (self.initial_progress + (last.y - self.start.y) / panel_height.max(1.0))
            .clamp(0.0, 1.0);
        let velocity = velocity.y;
        if self.open {
            return progress > 1.0 - config.panel_open && -velocity < config.panel_velocity;
        }
        progress >= config.panel_open || (-velocity) >= config.panel_velocity
    }

    /// Progress units per second at release. Progress in `update` is
    /// `initial + (y - start.y) / height`.
    pub fn progress_velocity(&self) -> f64 {
        self.tracker.velocity().y / self.panel_height
    }
}

pub fn in_edge(rect: Rect, point: Point, top: f64, bottom: f64) -> bool {
    rect.contains(point) && (point.y < rect.y + top || point.y >= rect.y + rect.height - bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(slot: u32, phase: TouchPhase, x: f64, y: f64, ms: u64) -> TouchSample {
        TouchSample {
            slot: TouchSlot(slot),
            phase,
            pos: Point::new(x, y),
            time: Duration::from_millis(ms),
        }
    }

    fn config() -> GesturesConfig {
        GesturesConfig::default()
    }

    #[test]
    fn gesture_release_velocity_is_progress_per_second() {
        let mut bottom = BottomEdgeGesture::new(Size::new(400.0, 800.0), &config());
        bottom.begin(sample(0, TouchPhase::Down, 200.0, 790.0, 0));
        bottom.update(sample(0, TouchPhase::Motion, 200.0, 750.0, 16));
        bottom.update(sample(0, TouchPhase::Motion, 200.0, 700.0, 32));
        assert!(bottom.progress_velocity() > 0.0);

        let mut top = TopEdgeGesture::new(200.0);
        top.begin(sample(0, TouchPhase::Down, 200.0, 0.0, 0), false);
        top.update(sample(0, TouchPhase::Motion, 200.0, 60.0, 16));
        top.update(sample(0, TouchPhase::Motion, 200.0, 140.0, 32));
        assert!(top.progress_velocity() > 0.0);

        let mut right = RightEdgeGesture::new(360.0);
        right.begin(sample(0, TouchPhase::Down, 380.0, 200.0, 0), false, 0.0);
        right.update(sample(0, TouchPhase::Motion, 320.0, 200.0, 16));
        right.update(sample(0, TouchPhase::Motion, 240.0, 200.0, 32));
        assert!(right.progress_velocity() > 0.0);
    }

    #[test]
    fn paused_vertical_swipe_opens_overview() {
        let mut gesture = BottomEdgeGesture::new(Size::new(400.0, 800.0), &config());
        gesture.begin(sample(0, TouchPhase::Down, 200.0, 790.0, 0));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 700.0, 100));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 600.0, 200));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 620.0, 300));
        gesture.mark_paused();
        assert_eq!(
            gesture.finish(&config(), StageKind::Single),
            GestureKind::WindowList
        );
    }

    #[test]
    fn fast_vertical_swipe_does_not_open_overview() {
        let mut gesture = BottomEdgeGesture::new(Size::new(400.0, 800.0), &config());
        gesture.begin(sample(0, TouchPhase::Down, 200.0, 790.0, 0));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 700.0, 100));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 600.0, 200));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 500.0, 300));
        assert_eq!(
            gesture.finish(&config(), StageKind::Single),
            GestureKind::Launchpad
        );
    }

    #[test]
    fn small_swipe_cancels() {
        let mut gesture = BottomEdgeGesture::new(Size::new(400.0, 800.0), &config());
        gesture.begin(sample(0, TouchPhase::Down, 200.0, 790.0, 0));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 780.0, 100));
        assert_eq!(
            gesture.finish(&config(), StageKind::Single),
            GestureKind::Cancel
        );
    }

    #[test]
    fn horizontal_swipe_switches_app() {
        let mut gesture = BottomEdgeGesture::new(Size::new(400.0, 800.0), &config());
        gesture.begin(sample(0, TouchPhase::Down, 300.0, 790.0, 0));
        gesture.update(sample(0, TouchPhase::Motion, 200.0, 780.0, 100));
        assert_eq!(
            gesture.finish(&config(), StageKind::Single),
            GestureKind::NextApp
        );
    }

    #[test]
    fn quick_settings_opens_by_distance() {
        let mut gesture = TopEdgeGesture::new(280.0);
        gesture.begin(sample(1, TouchPhase::Down, 100.0, 4.0, 0), false);
        gesture.update(sample(1, TouchPhase::Motion, 100.0, 140.0, 100));
        assert!(gesture.finish(&config(), 280.0));
    }

    #[test]
    fn quick_settings_closes_by_upward_distance() {
        let mut gesture = TopEdgeGesture::new(280.0);
        gesture.begin_at(sample(1, TouchPhase::Down, 100.0, 270.0, 0), true, 1.0);
        gesture.update(sample(1, TouchPhase::Motion, 100.0, 140.0, 100));
        assert!(!gesture.finish(&config(), 280.0));
    }

    #[test]
    fn quick_settings_stays_open_after_small_upward_swipe() {
        let mut gesture = TopEdgeGesture::new(280.0);
        gesture.begin_at(sample(1, TouchPhase::Down, 100.0, 270.0, 0), true, 1.0);
        gesture.update(sample(1, TouchPhase::Motion, 100.0, 250.0, 100));
        assert!(gesture.finish(&config(), 280.0));
    }

    #[test]
    fn edge_region_is_half_open() {
        let rect = Rect::new(0.0, 0.0, 400.0, 800.0);
        assert!(in_edge(rect, Point::new(10.0, 5.0), 12.0, 16.0));
        assert!(in_edge(rect, Point::new(10.0, 790.0), 12.0, 16.0));
        assert!(!in_edge(rect, Point::new(10.0, 400.0), 12.0, 16.0));
    }

    #[test]
    fn four_finger_up_opens_launchpad_and_down_opens_window_list() {
        let config = config();
        let display = Size::new(1000.0, 800.0);
        let mut up = FourFingerGesture::begin(
            sample(0, TouchPhase::Down, 500.0, 500.0, 0),
            4,
            display,
            &config,
        );
        up.update(sample(0, TouchPhase::Motion, 500.0, 300.0, 100));
        assert_eq!(up.finish(&config, false, false), GestureKind::Launchpad);
        let mut down = FourFingerGesture::begin(
            sample(0, TouchPhase::Down, 500.0, 500.0, 0),
            4,
            display,
            &config,
        );
        down.update(sample(0, TouchPhase::Motion, 500.0, 700.0, 100));
        assert_eq!(down.finish(&config, false, false), GestureKind::WindowList);
    }

    #[test]
    fn four_finger_direction_locks_after_lock_distance() {
        let config = config();
        let mut gesture = FourFingerGesture::begin(
            sample(0, TouchPhase::Down, 500.0, 500.0, 0),
            4,
            Size::new(1000.0, 800.0),
            &config,
        );
        gesture.update(sample(0, TouchPhase::Motion, 530.0, 500.0, 100));
        let progress = gesture
            .update(sample(0, TouchPhase::Motion, 530.0, 800.0, 200))
            .unwrap();
        assert_eq!(progress.kind, GestureKind::WindowList);
        assert_eq!(
            gesture.finish(&config, false, false),
            GestureKind::PreviousApp
        );
    }

    #[test]
    fn four_finger_upgrade_only_before_direction_is_locked() {
        let config = config();
        let mut gesture = FourFingerGesture::begin(
            sample(0, TouchPhase::Down, 500.0, 500.0, 0),
            3,
            Size::new(1000.0, 800.0),
            &config,
        );
        assert!(gesture.upgrade(4));
        assert_eq!(gesture.fingers(), 4);
        gesture.update(sample(0, TouchPhase::Motion, 530.0, 500.0, 100));
        assert!(!gesture.upgrade(5));
    }
}
