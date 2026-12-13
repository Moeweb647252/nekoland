//! Floating dual-touchpad and 8x8 chord virtual keyboard state machine (Virtual Pad).
//!
//! All time inputs are explicit monotonic `Duration`s (never `Instant::now()`)
//! so every state transition is deterministic and unit-testable.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_8, TAU};
use std::time::Duration;

use bevy_ecs::prelude::{Entity, Resource};
use nekoland_config::VirtualPadConfig;

use crate::geometry::{Point, Rect, Size};
use crate::gesture::TouchSlot;

pub const CORNER_RADIUS_DP: f64 = 22.0;
pub const EDGE_MARGIN_DP: f64 = 12.0;
pub const BOTTOM_MARGIN_DP: f64 = 28.0;
pub const VERTICAL_GAP_DP: f64 = 14.0;
pub const TOP_BAR_CLEARANCE_DP: f64 = 8.0;
pub const CHORD_DEADZONE_DP: f64 = 16.0;
pub const FADE_DURATION: Duration = Duration::from_millis(160);

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;

pub const KEY_ESC: u32 = 1;
pub const KEY_BACKSPACE: u32 = 14;
pub const KEY_TAB: u32 = 15;
pub const KEY_ENTER: u32 = 28;
pub const KEY_LEFTCTRL: u32 = 29;
pub const KEY_LEFTSHIFT: u32 = 42;
pub const KEY_LEFTALT: u32 = 56;
pub const KEY_SPACE: u32 = 57;

const TOUCHPAD_DEADZONE_DP: f64 = 3.0;
const TOUCHPAD_MOVE_THRESHOLD_DP: f64 = 8.0;
const TOUCHPAD_ACCEL_S_MIN: f64 = 0.8;
const TOUCHPAD_ACCEL_S_MAX: f64 = 3.2;
const TOUCHPAD_ACCEL_V0: f64 = 120.0;
const TOUCHPAD_ACCEL_V1: f64 = 1400.0;
const TOUCHPAD_ACCEL_GAMMA: f64 = 1.6;
const TOUCHPAD_SCROLL_SCALE: f64 = 1.0;

const TAP_MAX_DURATION: Duration = Duration::from_millis(220);
const DOUBLE_TAP_GAP: Duration = Duration::from_millis(260);
const TWO_SIDE_TAP_GAP: Duration = Duration::from_millis(250);
const LONG_PRESS_CHARGE_START: Duration = Duration::from_millis(180);
const LONG_PRESS_TRIGGER: Duration = Duration::from_millis(450);

const CHORD_HYSTERESIS_RAD: f64 = 6.0 * std::f64::consts::PI / 180.0;
const CHORD_CENTER_TAP_MAX: Duration = Duration::from_millis(220);
const CHORD_BKSP_HOLD_DELAY: Duration = Duration::from_millis(350);
const CHORD_BKSP_REPEAT_INTERVAL: Duration = Duration::from_millis(75);
const CHORD_MOD_LOCK_HOLD: Duration = Duration::from_millis(350);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadSlot {
    LeftTop,
    LeftBottom,
    RightTop,
    RightBottom,
}

impl PadSlot {
    pub const ALL: [Self; 4] = [
        Self::LeftTop,
        Self::LeftBottom,
        Self::RightTop,
        Self::RightBottom,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::LeftTop => 0,
            Self::LeftBottom => 1,
            Self::RightTop => 2,
            Self::RightBottom => 3,
        }
    }

    pub const fn mode(self) -> PadMode {
        match self {
            Self::LeftTop | Self::RightTop => PadMode::Chord,
            Self::LeftBottom | Self::RightBottom => PadMode::Touchpad,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadMode {
    Touchpad,
    Chord,
}

/// Pre-baked atlas tile index in the 4x5 grid (18 active cells: 0..18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AtlasCell {
    /// Cell 0: Left-top 8-group overview.
    LeftOverview,
    /// Cells 1..=8: Right-top lowercase/default keys for groups 0..=7.
    RightLower(u8),
    /// Cells 9..=16: Right-top shifted/uppercase keys for groups 0..=7.
    RightUpper(u8),
    /// Cell 17: Minimalist touchpad surface hints.
    Touchpad,
}

impl AtlasCell {
    pub const CELL_COUNT: usize = 18;

    pub const fn index(self) -> u8 {
        match self {
            Self::LeftOverview => 0,
            Self::RightLower(group) => 1 + (group & 7),
            Self::RightUpper(group) => 9 + (group & 7),
            Self::Touchpad => 17,
        }
    }

    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::LeftOverview),
            1..=8 => Some(Self::RightLower(index - 1)),
            9..=16 => Some(Self::RightUpper(index - 9)),
            17 => Some(Self::Touchpad),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum VirtualPadEvent {
    PointerMotion { dx: f64, dy: f64 },
    PointerButton { button: u32, pressed: bool },
    PointerAxis { dx: f64, dy: f64 },
    Key { keycode: u32, pressed: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadVisualState {
    pub slot: PadSlot,
    pub rect: Rect,
    pub mode: PadMode,
    pub alpha: f32,
    pub touch_pos: Option<[f32; 2]>,
    pub touch_origin: Option<[f32; 2]>,
    pub active_sector: Option<u8>,
    pub latched_sectors: u8,
    pub locked_sectors: u8,
    pub center_accent: bool,
    pub ring_progress: f32,
    pub atlas_cell: AtlasCell,
}

impl PadVisualState {
    /// A pad with no touch, highlight, or progress can be drawn from the pre-
    /// baked atlas alone; no SDF shader pass is needed (13 R-PERF-4).
    pub fn is_idle(&self) -> bool {
        self.touch_pos.is_none()
            && self.active_sector.is_none()
            && self.latched_sectors == 0
            && self.locked_sectors == 0
            && !self.center_accent
            && self.ring_progress <= 0.005
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VirtualPadStep {
    pub events: Vec<VirtualPadEvent>,
    pub next_deadline: Option<Duration>,
    pub needs_frame: bool,
    pub visuals: [PadVisualState; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadRects {
    pub left_top: Rect,
    pub left_bottom: Rect,
    pub right_top: Rect,
    pub right_bottom: Rect,
}

impl PadRects {
    /// Effective geometry after screen-size clamping (12 §2). Sizes are
    /// clamped so the two columns never overlap and the stack never reaches
    /// the top bar. If even the gap does not fit, it is dropped to 0 so the
    /// chord pad stays inside the available height (and the positive
    /// `vertical_offset` can still pull the stack up).
    pub fn compute(screen: Size, top_bar_h: f64, config: &VirtualPadConfig) -> Self {
        let edge = f64::from(config.edge_margin);
        let bottom = f64::from(config.bottom_margin);
        let mut gap = f64::from(config.vertical_gap);
        let (chord, touchpad) = effective_pad_sizes(screen, top_bar_h, config);
        let available_top = top_bar_h + TOP_BAR_CLEARANCE_DP;
        // The shrunk stack must still fit even after the positive offset is
        // clamped away.
        let stack = chord + touchpad[1] + gap;
        let room = (screen.height - bottom - available_top).max(0.0);
        if stack > room {
            gap = (room - chord - touchpad[1]).max(0.0);
        }
        let offset = f64::from(config.vertical_offset);
        // Vertical clamp: keep the chord stack below the top bar and above the
        // bottom margin. With `offset > 0` the stack moves up, and the chord
        // must not slide under the top bar.
        let y_lb_max = (screen.height - bottom - touchpad[1]).max(0.0);
        let y_lb_min = (available_top + chord + gap).min(y_lb_max);
        let y_lb_raw = screen.height - bottom - touchpad[1] + offset;
        let y_lb = y_lb_raw.clamp(y_lb_min, y_lb_max);
        let y_lt = (y_lb - gap - chord).max(0.0);
        let x_left = edge;
        let x_right = (screen.width - edge - touchpad[0]).max(0.0);
        let x_left_top = edge;
        let x_right_top = (screen.width - edge - chord).max(0.0);
        Self {
            left_top: Rect::new(x_left_top, y_lt, chord, chord),
            left_bottom: Rect::new(x_left, y_lb, touchpad[0], touchpad[1]),
            right_top: Rect::new(x_right_top, y_lt, chord, chord),
            right_bottom: Rect::new(x_right, y_lb, touchpad[0], touchpad[1]),
        }
    }

    pub const fn rect(&self, slot: PadSlot) -> Rect {
        match slot {
            PadSlot::LeftTop => self.left_top,
            PadSlot::LeftBottom => self.left_bottom,
            PadSlot::RightTop => self.right_top,
            PadSlot::RightBottom => self.right_bottom,
        }
    }

    pub fn hit(&self, pos: Point) -> Option<PadSlot> {
        PadSlot::ALL
            .into_iter()
            .find(|&slot| self.rect(slot).contains(pos))
    }
}

/// Group labels displayed on `PadLT` (N, NE, E, SE, S, SW, W, NW).
pub const GROUP_LABELS: [&str; 8] = ["A–G", "H–N", "O–U", "V–Z", "1–8", "90符", "方向", "控制"];

/// Lowercase/default labels displayed on `PadRT` for `[group][sector]`.
pub const SECTOR_LABELS_LOWER: [[&str; 8]; 8] = [
    ["a", "b", "c", "d", "e", "f", "g", ","],
    ["h", "i", "j", "k", "l", "m", "n", "."],
    ["o", "p", "q", "r", "s", "t", "u", "/"],
    ["v", "w", "x", "y", "z", ";", "'", "-"],
    ["1", "2", "3", "4", "5", "6", "7", "8"],
    ["9", "0", "=", "[", "]", "\\", "`", "Del"],
    ["↑", "PgU", "→", "End", "↓", "PgD", "←", "Hom"],
    ["Esc", "Tab", "Ent", "BS", "␣", "⇧", "Ctrl", "Alt"],
];

/// Shifted/uppercase labels displayed on `PadRT` for `[group][sector]`.
pub const SECTOR_LABELS_UPPER: [[&str; 8]; 8] = [
    ["A", "B", "C", "D", "E", "F", "G", "<"],
    ["H", "I", "J", "K", "L", "M", "N", ">"],
    ["O", "P", "Q", "R", "S", "T", "U", "?"],
    ["V", "W", "X", "Y", "Z", ":", "\"", "_"],
    ["!", "@", "#", "$", "%", "^", "&", "*"],
    ["(", ")", "+", "{", "}", "|", "~", "Del"],
    ["↑", "PgU", "→", "End", "↓", "PgD", "←", "Hom"],
    ["Esc", "Tab", "Ent", "BS", "␣", "⇧", "Ctrl", "Alt"],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordMod {
    Shift,
    Ctrl,
    Alt,
}

impl ChordMod {
    pub const fn keycode(self) -> u32 {
        match self {
            Self::Shift => KEY_LEFTSHIFT,
            Self::Ctrl => KEY_LEFTCTRL,
            Self::Alt => KEY_LEFTALT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordAction {
    Key(u32),
    Mod(ChordMod),
}

/// Default 64-key mapping `[group][sector]` (N, NE, E, SE, S, SW, W, NW).
pub const CHORD_KEYMAP: [[ChordAction; 8]; 8] = [
    // Group 0 (N): A-G, ,
    [
        ChordAction::Key(30), // a
        ChordAction::Key(48), // b
        ChordAction::Key(46), // c
        ChordAction::Key(32), // d
        ChordAction::Key(18), // e
        ChordAction::Key(33), // f
        ChordAction::Key(34), // g
        ChordAction::Key(51), // ,
    ],
    // Group 1 (NE): H-N, .
    [
        ChordAction::Key(35), // h
        ChordAction::Key(23), // i
        ChordAction::Key(36), // j
        ChordAction::Key(37), // k
        ChordAction::Key(38), // l
        ChordAction::Key(50), // m
        ChordAction::Key(49), // n
        ChordAction::Key(52), // .
    ],
    // Group 2 (E): O-U, /
    [
        ChordAction::Key(24), // o
        ChordAction::Key(25), // p
        ChordAction::Key(16), // q
        ChordAction::Key(19), // r
        ChordAction::Key(31), // s
        ChordAction::Key(20), // t
        ChordAction::Key(22), // u
        ChordAction::Key(53), // /
    ],
    // Group 3 (SE): V-Z, ; ' -
    [
        ChordAction::Key(47), // v
        ChordAction::Key(17), // w
        ChordAction::Key(45), // x
        ChordAction::Key(21), // y
        ChordAction::Key(44), // z
        ChordAction::Key(39), // ;
        ChordAction::Key(40), // '
        ChordAction::Key(12), // -
    ],
    // Group 4 (S): 1-8
    [
        ChordAction::Key(2),
        ChordAction::Key(3),
        ChordAction::Key(4),
        ChordAction::Key(5),
        ChordAction::Key(6),
        ChordAction::Key(7),
        ChordAction::Key(8),
        ChordAction::Key(9),
    ],
    // Group 5 (SW): 9 0 = [ ] \ ` Del
    [
        ChordAction::Key(10),  // 9
        ChordAction::Key(11),  // 0
        ChordAction::Key(13),  // =
        ChordAction::Key(26),  // [
        ChordAction::Key(27),  // ]
        ChordAction::Key(43),  // \
        ChordAction::Key(41),  // `
        ChordAction::Key(111), // Delete
    ],
    // Group 6 (W): Up PgUp Right End Down PgDn Left Home
    [
        ChordAction::Key(103), // Up
        ChordAction::Key(104), // PageUp
        ChordAction::Key(106), // Right
        ChordAction::Key(107), // End
        ChordAction::Key(108), // Down
        ChordAction::Key(109), // PageDown
        ChordAction::Key(105), // Left
        ChordAction::Key(102), // Home
    ],
    // Group 7 (NW): Esc Tab Enter Bksp Space Shift Ctrl Alt
    [
        ChordAction::Key(KEY_ESC),
        ChordAction::Key(KEY_TAB),
        ChordAction::Key(KEY_ENTER),
        ChordAction::Key(KEY_BACKSPACE),
        ChordAction::Key(KEY_SPACE),
        ChordAction::Mod(ChordMod::Shift),
        ChordAction::Mod(ChordMod::Ctrl),
        ChordAction::Mod(ChordMod::Alt),
    ],
];

/// Software touchpad feel: pointer and scroll speed multipliers plus the
/// acceleration curve (12 §3.2). The VirtualPad reads `[virtual_pad]`; the
/// whole-screen touchpad mode reads `[input.touchscreen]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadTuning {
    pub pointer_speed: f64,
    pub scroll_speed: f64,
    pub accel_profile: nekoland_config::AccelProfile,
    pub natural_scroll: bool,
}

impl Default for TouchpadTuning {
    fn default() -> Self {
        Self {
            pointer_speed: 1.0,
            scroll_speed: 1.0,
            accel_profile: nekoland_config::AccelProfile::Adaptive,
            natural_scroll: false,
        }
    }
}

impl From<&nekoland_config::VirtualPadConfig> for TouchpadTuning {
    fn from(config: &nekoland_config::VirtualPadConfig) -> Self {
        Self {
            pointer_speed: config.pointer_speed,
            scroll_speed: config.scroll_speed,
            accel_profile: config.accel_profile,
            natural_scroll: config.natural_scroll,
        }
    }
}

impl TouchpadTuning {
    pub fn from_touchscreen(config: &nekoland_config::TouchscreenConfig) -> Self {
        Self {
            pointer_speed: config.touchpad_speed,
            scroll_speed: config.touchpad_scroll_speed,
            accel_profile: config.touchpad_accel_profile,
            natural_scroll: config.touchpad_natural_scroll,
        }
    }

    fn scroll_sign(self) -> f64 {
        if self.natural_scroll { -1.0 } else { 1.0 }
    }
}

/// Compute accelerated pointer delta from raw displacement and sample interval.
pub fn accelerate_delta_with(delta: Point, dt: Duration, tuning: TouchpadTuning) -> Point {
    let gain = match tuning.accel_profile {
        nekoland_config::AccelProfile::Adaptive => {
            let dt_secs = dt.as_secs_f64().max(0.001);
            let dist = delta.x.hypot(delta.y);
            let speed = dist / dt_secs;
            let t = ((speed - TOUCHPAD_ACCEL_V0) / (TOUCHPAD_ACCEL_V1 - TOUCHPAD_ACCEL_V0))
                .clamp(0.0, 1.0);
            TOUCHPAD_ACCEL_S_MIN
                + (TOUCHPAD_ACCEL_S_MAX - TOUCHPAD_ACCEL_S_MIN) * t.powf(TOUCHPAD_ACCEL_GAMMA)
        }
        nekoland_config::AccelProfile::Flat => 1.0,
    } * tuning.pointer_speed;
    Point::new(delta.x * gain, delta.y * gain)
}

/// Default-tuning wrapper kept for existing call sites and tests.
pub fn accelerate_delta(delta: Point, dt: Duration) -> Point {
    accelerate_delta_with(delta, dt, TouchpadTuning::default())
}

/// Center deadzone radius for the chord pad (12 §3.3): 16 dp at the 128 dp
/// default, clamped to 12..=24 dp.
pub fn chord_deadzone_dp(chord_size_dp: f64) -> f64 {
    (chord_size_dp * 0.125).clamp(12.0, 24.0)
}

/// Resolve the configured sizes, then clamp them to the screen (12 §2).
pub fn effective_pad_sizes(
    screen: Size,
    top_bar_h: f64,
    config: &VirtualPadConfig,
) -> (f64, [f64; 2]) {
    let edge = f64::from(config.edge_margin);
    let bottom = f64::from(config.bottom_margin);
    let gap = f64::from(config.vertical_gap);
    let max_half_width = ((screen.width - 2.0 * edge - 16.0) / 2.0).max(64.0);
    let mut chord = f64::from(config.chord_size()).clamp(88.0, 256.0);
    let configured = config.touchpad_size();
    let mut touchpad = [
        f64::from(configured[0]).clamp(64.0, 360.0),
        f64::from(configured[1]).clamp(64.0, 360.0),
    ];
    chord = chord.min(max_half_width);
    touchpad[0] = touchpad[0].min(max_half_width);
    // The two columns share the same x origin per side, so the touchpad
    // (which sets the bottom rect width) also bounds the chord width visually.
    touchpad[0] = touchpad[0].min(max_half_width);
    let available_h = (screen.height - top_bar_h - TOP_BAR_CLEARANCE_DP - bottom).max(0.0);
    // 12 §2: the gap counts toward the stack height, so a proportional
    // shrink has to include it or the total can still exceed the space.
    let needed = chord + touchpad[1] + gap;
    if needed > available_h && needed > 0.0 {
        let ratio = available_h / needed;
        chord *= ratio;
        touchpad[1] *= ratio;
    }
    (chord.max(32.0), touchpad.map(|value| value.max(32.0)))
}

/// Clockwise angle from North in `[0, 2*PI)` matching the GLSL shader formula.
pub fn polar_north_angle(dx: f64, dy: f64) -> f64 {
    (dy.atan2(dx) + FRAC_PI_2).rem_euclid(TAU)
}

fn ang_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// Compute 8-sector index with center deadzone (`16 dp`) and `6°` hysteresis.
pub fn chord_sector(dx: f64, dy: f64, current: Option<u8>) -> Option<u8> {
    chord_sector_with(dx, dy, current, CHORD_DEADZONE_DP)
}

/// Deadzone-aware variant used by the runtime chord pad (12 §3.3).
pub fn chord_sector_with(dx: f64, dy: f64, current: Option<u8>, deadzone_dp: f64) -> Option<u8> {
    if dx.hypot(dy) < deadzone_dp {
        return None;
    }
    let theta = polar_north_angle(dx, dy);
    if let Some(cur) = current {
        let center = f64::from(cur) * FRAC_PI_4;
        if ang_diff(theta, center) <= FRAC_PI_8 + CHORD_HYSTERESIS_RAD {
            return Some(cur);
        }
    }
    let sector = (((theta + FRAC_PI_8).rem_euclid(TAU)) / FRAC_PI_4).floor() as u8;
    Some(sector % 8)
}

// ---------------------------------------------------------------------------
// Lower Dual Touchpad State Machine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchpadSide {
    Left,
    Right,
}

impl TouchpadSide {
    fn from_slot(slot: PadSlot) -> Option<Self> {
        match slot {
            PadSlot::LeftBottom => Some(Self::Left),
            PadSlot::RightBottom => Some(Self::Right),
            PadSlot::LeftTop | PadSlot::RightTop => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TouchpadContact {
    slot: TouchSlot,
    side: TouchpadSide,
    down_pos: Point,
    last_pos: Point,
    down_time: Duration,
    last_time: Duration,
    max_disp: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LastTap {
    side: TouchpadSide,
    up_time: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum TouchpadMode {
    #[default]
    Idle,
    SinglePending {
        second_tap_armed: bool,
    },
    LongPressCharging,
    Moving,
    Dragging,
    TwoFingerPending,
    Scrolling,
    Consumed,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TouchpadState {
    contacts: Vec<TouchpadContact>,
    mode: TouchpadMode,
    last_tap: Option<LastTap>,
    ring_progress: f32,
    ring_side: Option<TouchpadSide>,
    tuning: TouchpadTuning,
}

impl TouchpadState {
    pub fn set_tuning(&mut self, tuning: TouchpadTuning) {
        self.tuning = tuning;
    }

    pub fn with_tuning(tuning: TouchpadTuning) -> Self {
        Self {
            tuning,
            ..Self::default()
        }
    }

    fn scroll_delta(&self, delta: Point) -> Point {
        let scale = TOUCHPAD_SCROLL_SCALE * self.tuning.scroll_speed * self.tuning.scroll_sign();
        Point::new(delta.x * scale, delta.y * scale)
    }

    pub fn on_down(
        &mut self,
        slot: TouchSlot,
        side: TouchpadSide,
        pos: Point,
        now: Duration,
        events: &mut Vec<VirtualPadEvent>,
    ) {
        self.expire_last_tap(now);
        let contact = TouchpadContact {
            slot,
            side,
            down_pos: pos,
            last_pos: pos,
            down_time: now,
            last_time: now,
            max_disp: 0.0,
        };
        self.contacts.push(contact);
        match self.contacts.len() {
            1 => {
                let second_tap_armed = self.last_tap.is_some_and(|tap| {
                    tap.side == side && now.saturating_sub(tap.up_time) <= DOUBLE_TAP_GAP
                });
                self.mode = TouchpadMode::SinglePending { second_tap_armed };
                self.clear_ring();
            }
            2 => {
                if self.mode == TouchpadMode::Dragging {
                    events.push(VirtualPadEvent::PointerButton {
                        button: BTN_LEFT,
                        pressed: false,
                    });
                }
                self.last_tap = None;
                self.clear_ring();
                self.mode = if matches!(self.mode, TouchpadMode::Moving | TouchpadMode::Scrolling) {
                    TouchpadMode::Scrolling
                } else {
                    TouchpadMode::TwoFingerPending
                };
            }
            _ => {
                self.last_tap = None;
                self.clear_ring();
                self.mode = TouchpadMode::Consumed;
            }
        }
    }

    pub fn on_motion(
        &mut self,
        slot: TouchSlot,
        pos: Point,
        now: Duration,
        events: &mut Vec<VirtualPadEvent>,
    ) {
        let Some(index) = self.contacts.iter().position(|c| c.slot == slot) else {
            return;
        };
        let prev_pos = self.contacts[index].last_pos;
        let prev_time = self.contacts[index].last_time;
        let down_pos = self.contacts[index].down_pos;
        let delta = Point::new(pos.x - prev_pos.x, pos.y - prev_pos.y);
        let disp = (pos.x - down_pos.x).hypot(pos.y - down_pos.y);
        let contact = &mut self.contacts[index];
        contact.last_pos = pos;
        contact.last_time = now;
        contact.max_disp = contact.max_disp.max(disp);
        let max_disp = contact.max_disp;
        let dt = now.saturating_sub(prev_time);

        match self.mode {
            TouchpadMode::SinglePending { second_tap_armed } => {
                if max_disp > TOUCHPAD_MOVE_THRESHOLD_DP {
                    self.clear_ring();
                    self.last_tap = None;
                    if second_tap_armed {
                        self.mode = TouchpadMode::Dragging;
                        events.push(VirtualPadEvent::PointerButton {
                            button: BTN_LEFT,
                            pressed: true,
                        });
                    } else {
                        self.mode = TouchpadMode::Moving;
                    }
                    let out = accelerate_delta_with(delta, dt, self.tuning);
                    events.push(VirtualPadEvent::PointerMotion {
                        dx: out.x,
                        dy: out.y,
                    });
                }
            }
            TouchpadMode::LongPressCharging => {
                if max_disp > TOUCHPAD_MOVE_THRESHOLD_DP {
                    self.clear_ring();
                    self.last_tap = None;
                    self.mode = TouchpadMode::Moving;
                    let out = accelerate_delta_with(delta, dt, self.tuning);
                    events.push(VirtualPadEvent::PointerMotion {
                        dx: out.x,
                        dy: out.y,
                    });
                }
            }
            TouchpadMode::Moving | TouchpadMode::Dragging => {
                if max_disp >= TOUCHPAD_DEADZONE_DP {
                    let out = accelerate_delta_with(delta, dt, self.tuning);
                    events.push(VirtualPadEvent::PointerMotion {
                        dx: out.x,
                        dy: out.y,
                    });
                }
            }
            TouchpadMode::TwoFingerPending => {
                if max_disp > TOUCHPAD_MOVE_THRESHOLD_DP {
                    self.last_tap = None;
                    self.clear_ring();
                    self.mode = TouchpadMode::Scrolling;
                    let scroll = self.scroll_delta(delta);
                    events.push(VirtualPadEvent::PointerAxis {
                        dx: scroll.x * 0.5,
                        dy: scroll.y * 0.5,
                    });
                }
            }
            TouchpadMode::Scrolling => {
                let count = self.contacts.len().max(1) as f64;
                let scroll = self.scroll_delta(delta);
                events.push(VirtualPadEvent::PointerAxis {
                    dx: scroll.x / count,
                    dy: scroll.y / count,
                });
            }
            TouchpadMode::Idle | TouchpadMode::Consumed => {}
        }
    }

    pub fn on_up(&mut self, slot: TouchSlot, now: Duration, events: &mut Vec<VirtualPadEvent>) {
        let Some(index) = self.contacts.iter().position(|c| c.slot == slot) else {
            return;
        };
        let contact = self.contacts.remove(index);
        let duration = now.saturating_sub(contact.down_time);
        let is_quick_tap =
            duration <= TAP_MAX_DURATION && contact.max_disp <= TOUCHPAD_MOVE_THRESHOLD_DP;

        match self.mode {
            TouchpadMode::Dragging => {
                events.push(VirtualPadEvent::PointerButton {
                    button: BTN_LEFT,
                    pressed: false,
                });
                self.last_tap = None;
            }
            TouchpadMode::SinglePending { second_tap_armed } => {
                self.handle_single_up(contact, is_quick_tap, second_tap_armed, now, events);
            }
            TouchpadMode::TwoFingerPending => {
                let held_opposite = self
                    .contacts
                    .first()
                    .is_some_and(|other| other.side != contact.side);
                if is_quick_tap && held_opposite {
                    emit_click(events, BTN_RIGHT);
                }
                self.last_tap = None;
            }
            TouchpadMode::LongPressCharging
            | TouchpadMode::Moving
            | TouchpadMode::Scrolling
            | TouchpadMode::Consumed
            | TouchpadMode::Idle => {}
        }

        self.clear_ring();
        self.mode = if self.contacts.is_empty() {
            TouchpadMode::Idle
        } else {
            TouchpadMode::Consumed
        };
    }

    fn handle_single_up(
        &mut self,
        contact: TouchpadContact,
        is_quick_tap: bool,
        second_tap_armed: bool,
        now: Duration,
        events: &mut Vec<VirtualPadEvent>,
    ) {
        if !is_quick_tap {
            self.last_tap = None;
            return;
        }
        if second_tap_armed {
            emit_click(events, BTN_LEFT);
            self.last_tap = Some(LastTap {
                side: contact.side,
                up_time: now,
            });
            return;
        }
        if let Some(prev) = self.last_tap
            && prev.side != contact.side
            && now.saturating_sub(prev.up_time) <= TWO_SIDE_TAP_GAP
        {
            emit_click(events, BTN_RIGHT);
            self.last_tap = None;
            return;
        }
        emit_click(events, BTN_LEFT);
        self.last_tap = Some(LastTap {
            side: contact.side,
            up_time: now,
        });
    }

    pub fn on_cancel(&mut self, slot: TouchSlot, events: &mut Vec<VirtualPadEvent>) {
        let Some(index) = self.contacts.iter().position(|c| c.slot == slot) else {
            return;
        };
        self.contacts.remove(index);
        if self.mode == TouchpadMode::Dragging {
            events.push(VirtualPadEvent::PointerButton {
                button: BTN_LEFT,
                pressed: false,
            });
        }
        self.clear_ring();
        self.last_tap = None;
        self.mode = if self.contacts.is_empty() {
            TouchpadMode::Idle
        } else {
            TouchpadMode::Consumed
        };
    }

    pub fn cancel_all(&mut self, events: &mut Vec<VirtualPadEvent>) {
        if self.mode == TouchpadMode::Dragging {
            events.push(VirtualPadEvent::PointerButton {
                button: BTN_LEFT,
                pressed: false,
            });
        }
        self.contacts.clear();
        self.clear_ring();
        self.last_tap = None;
        self.mode = TouchpadMode::Idle;
    }

    pub(crate) fn has_active_touch(&self) -> bool {
        !self.contacts.is_empty()
    }

    pub(crate) fn long_press_deadline(&self) -> Option<Duration> {
        self.pending_long_press()
            .map(|contact| contact.down_time + LONG_PRESS_TRIGGER)
    }

    fn pending_long_press(&self) -> Option<&TouchpadContact> {
        self.contacts.first().filter(|contact| {
            self.contacts.len() == 1
                && contact.max_disp <= TOUCHPAD_MOVE_THRESHOLD_DP
                && matches!(
                    self.mode,
                    TouchpadMode::SinglePending { .. } | TouchpadMode::LongPressCharging
                )
        })
    }

    pub fn tick(&mut self, now: Duration, events: &mut Vec<VirtualPadEvent>) {
        self.expire_last_tap(now);
        let Some(contact) = self.pending_long_press().copied() else {
            return;
        };
        let elapsed = now.saturating_sub(contact.down_time);
        if elapsed >= LONG_PRESS_TRIGGER {
            self.clear_ring();
            self.last_tap = None;
            self.mode = TouchpadMode::Consumed;
            emit_click(events, BTN_RIGHT);
        } else if elapsed >= LONG_PRESS_CHARGE_START {
            let charge_span = (LONG_PRESS_TRIGGER - LONG_PRESS_CHARGE_START).as_secs_f32();
            let progress = (elapsed - LONG_PRESS_CHARGE_START).as_secs_f32() / charge_span;
            self.mode = TouchpadMode::LongPressCharging;
            self.ring_progress = progress.clamp(0.0, 1.0);
            self.ring_side = Some(contact.side);
        }
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        let mut earliest: Option<Duration> = None;
        if let Some(tap) = self.last_tap {
            let expire = tap.up_time + DOUBLE_TAP_GAP.max(TWO_SIDE_TAP_GAP);
            earliest = min_opt(earliest, Some(expire));
        }
        if let Some(contact) = self.pending_long_press() {
            let delay = if self.mode == TouchpadMode::LongPressCharging {
                LONG_PRESS_TRIGGER
            } else {
                LONG_PRESS_CHARGE_START
            };
            earliest = min_opt(earliest, Some(contact.down_time + delay));
        }
        earliest
    }

    pub fn needs_frame(&self) -> bool {
        self.mode == TouchpadMode::LongPressCharging
    }

    fn contact_pos(&self, side: TouchpadSide) -> Option<Point> {
        self.contacts
            .iter()
            .rev()
            .find(|contact| contact.side == side)
            .map(|contact| contact.last_pos)
    }

    fn ring_for(&self, side: TouchpadSide) -> f32 {
        if self.ring_side == Some(side) {
            self.ring_progress
        } else {
            0.0
        }
    }

    fn expire_last_tap(&mut self, now: Duration) {
        let max_gap = DOUBLE_TAP_GAP.max(TWO_SIDE_TAP_GAP);
        if self
            .last_tap
            .is_some_and(|tap| now.saturating_sub(tap.up_time) > max_gap)
        {
            self.last_tap = None;
        }
    }

    fn clear_ring(&mut self) {
        self.ring_progress = 0.0;
        self.ring_side = None;
    }
}

fn emit_click(events: &mut Vec<VirtualPadEvent>, button: u32) {
    events.push(VirtualPadEvent::PointerButton {
        button,
        pressed: true,
    });
    events.push(VirtualPadEvent::PointerButton {
        button,
        pressed: false,
    });
}

// ---------------------------------------------------------------------------
// Upper 8x8 Chord Keyboard State Machine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModState {
    #[default]
    Off,
    OneShot,
    Locked,
}

impl ModState {
    fn toggle_oneshot(self) -> Self {
        match self {
            Self::Off => Self::OneShot,
            Self::OneShot | Self::Locked => Self::Off,
        }
    }

    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }

    fn consume_oneshot(&mut self) {
        if *self == Self::OneShot {
            *self = Self::Off;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ChordContact {
    slot: TouchSlot,
    down_pos: Point,
    last_pos: Point,
    down_time: Duration,
    max_disp: f64,
    sector: Option<u8>,
    had_sector: bool,
    next_bksp_repeat: Option<Duration>,
    bksp_repeated: bool,
    next_mod_lock: Option<Duration>,
    mod_locked_during_hold: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChordKeyboardState {
    left: Option<ChordContact>,
    right: Option<ChordContact>,
    active_group: Option<u8>,
    latched_group: Option<u8>,
    deadzone: f64,
    pub shift: ModState,
    pub ctrl: ModState,
    pub alt: ModState,
}

impl Default for ChordKeyboardState {
    fn default() -> Self {
        Self {
            left: None,
            right: None,
            active_group: None,
            latched_group: None,
            deadzone: CHORD_DEADZONE_DP,
            shift: ModState::Off,
            ctrl: ModState::Off,
            alt: ModState::Off,
        }
    }
}

impl ChordKeyboardState {
    pub fn set_deadzone(&mut self, deadzone_dp: f64) {
        self.deadzone = deadzone_dp;
    }

    pub fn on_down(&mut self, slot: TouchSlot, pad: PadSlot, pos: Point, now: Duration) {
        let contact = ChordContact {
            slot,
            down_pos: pos,
            last_pos: pos,
            down_time: now,
            max_disp: 0.0,
            sector: None,
            had_sector: false,
            next_bksp_repeat: (pad == PadSlot::RightTop).then_some(now + CHORD_BKSP_HOLD_DELAY),
            bksp_repeated: false,
            next_mod_lock: (pad == PadSlot::LeftTop).then_some(now + CHORD_MOD_LOCK_HOLD),
            mod_locked_during_hold: false,
        };
        match pad {
            PadSlot::LeftTop => {
                if self.left.is_none() {
                    self.left = Some(contact);
                }
            }
            PadSlot::RightTop => {
                if self.right.is_none() {
                    self.right = Some(contact);
                }
            }
            PadSlot::LeftBottom | PadSlot::RightBottom => {}
        }
    }

    pub fn on_motion(&mut self, slot: TouchSlot, pos: Point, now: Duration) {
        if let Some(left) = self.left.as_mut().filter(|c| c.slot == slot) {
            update_chord_contact(left, pos, self.deadzone);
            if left.had_sector || left.max_disp >= self.deadzone {
                left.next_mod_lock = None;
            }
            self.active_group = left.sector;
            if let Some(group) = left.sector {
                self.latched_group = Some(group);
            } else if left.had_sector {
                self.latched_group = None;
            }
            return;
        }
        let current_group = self.active_group.or(self.latched_group);
        if let Some(right) = self.right.as_mut().filter(|c| c.slot == slot) {
            let prev_sector = right.sector;
            update_chord_contact(right, pos, self.deadzone);
            if right.had_sector || right.max_disp >= self.deadzone {
                right.next_bksp_repeat = None;
            }
            if right.sector != prev_sector {
                right.mod_locked_during_hold = false;
                right.next_mod_lock = right
                    .sector
                    .zip(current_group)
                    .filter(|&(sector, group)| {
                        matches!(
                            CHORD_KEYMAP[(group & 7) as usize][(sector & 7) as usize],
                            ChordAction::Mod(_)
                        )
                    })
                    .map(|_| now + CHORD_MOD_LOCK_HOLD);
            }
        }
    }

    pub fn on_up(&mut self, slot: TouchSlot, now: Duration, events: &mut Vec<VirtualPadEvent>) {
        if self.left.is_some_and(|c| c.slot == slot) {
            let left = self.left.take().expect("checked");
            if let Some(group) = left.sector {
                self.latched_group = Some(group);
            } else if left.had_sector {
                self.latched_group = None;
            } else if !left.mod_locked_during_hold
                && left.max_disp < self.deadzone
                && now.saturating_sub(left.down_time) <= CHORD_CENTER_TAP_MAX
            {
                self.shift = self.shift.toggle_oneshot();
            }
            self.active_group = None;
            return;
        }
        if self.right.is_some_and(|c| c.slot == slot) {
            let right = self.right.take().expect("checked");
            if right.bksp_repeated || right.mod_locked_during_hold {
                return;
            }
            if let Some(sector) = right.sector {
                if let Some(group) = self.active_group.or(self.latched_group) {
                    self.commit_chord(group, sector, events);
                }
            } else if !right.had_sector
                && right.max_disp < self.deadzone
                && now.saturating_sub(right.down_time) <= CHORD_CENTER_TAP_MAX
            {
                self.emit_key_with_mods(KEY_SPACE, events);
            }
        }
    }

    pub fn on_cancel(&mut self, slot: TouchSlot) {
        if self.left.is_some_and(|c| c.slot == slot) {
            self.left = None;
            self.active_group = None;
        }
        if self.right.is_some_and(|c| c.slot == slot) {
            self.right = None;
        }
    }

    pub fn cancel_all(&mut self) {
        self.cancel_all_with(&mut Vec::new());
    }

    /// Cancel held contacts. `events` receives releases for any key the pad
    /// injected but never released (12 §5: disabling the pad must not leave a
    /// key or button held on the seat).
    pub fn cancel_all_with(&mut self, events: &mut Vec<VirtualPadEvent>) {
        if self.left.is_some() || self.right.is_some() {
            for (modifier, state) in [
                (ChordMod::Shift, &mut self.shift),
                (ChordMod::Ctrl, &mut self.ctrl),
                (ChordMod::Alt, &mut self.alt),
            ] {
                if state.is_active() {
                    *state = ModState::Off;
                    events.push(VirtualPadEvent::Key {
                        keycode: modifier.keycode(),
                        pressed: false,
                    });
                }
            }
        }
        self.left = None;
        self.right = None;
        self.active_group = None;
    }

    pub fn tick(&mut self, now: Duration, events: &mut Vec<VirtualPadEvent>) {
        if let Some(left) = self.left.as_mut()
            && !left.had_sector
            && left.max_disp < self.deadzone
            && left.next_mod_lock.is_some_and(|due| now >= due)
        {
            left.next_mod_lock = None;
            left.mod_locked_during_hold = true;
            self.shift = ModState::Locked;
        }

        let current_group = self.active_group.or(self.latched_group);
        if let Some(right) = self.right.as_mut()
            && let Some(sector) = right.sector
            && right.next_mod_lock.is_some_and(|due| now >= due)
        {
            right.next_mod_lock = None;
            if let Some(group) = current_group
                && let ChordAction::Mod(modifier) =
                    CHORD_KEYMAP[(group & 7) as usize][(sector & 7) as usize]
            {
                right.mod_locked_during_hold = true;
                self.set_mod(modifier, ModState::Locked);
            }
        }

        let should_fire = self.right.as_ref().is_some_and(|right| {
            !right.had_sector
                && right.max_disp < self.deadzone
                && right.next_bksp_repeat.is_some_and(|due| now >= due)
        });
        if !should_fire {
            return;
        }
        let mut repeats = 0u32;
        if let Some(right) = self.right.as_mut() {
            while let Some(due) = right.next_bksp_repeat
                && now >= due
                && repeats < 16
            {
                right.bksp_repeated = true;
                right.next_bksp_repeat = Some(due + CHORD_BKSP_REPEAT_INTERVAL);
                repeats += 1;
            }
        }
        for _ in 0..repeats {
            self.emit_key_with_mods(KEY_BACKSPACE, events);
        }
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        let left_due = self.left.and_then(|left| {
            (!left.had_sector && left.max_disp < self.deadzone)
                .then_some(left.next_mod_lock)
                .flatten()
        });
        let right_bksp = self.right.and_then(|right| {
            (!right.had_sector && right.max_disp < self.deadzone)
                .then_some(right.next_bksp_repeat)
                .flatten()
        });
        let right_mod = self.right.and_then(|right| right.next_mod_lock);
        min_opt(left_due, min_opt(right_bksp, right_mod))
    }

    pub fn active_group(&self) -> Option<u8> {
        self.active_group.or(self.latched_group)
    }

    pub fn latched_group(&self) -> Option<u8> {
        self.latched_group
    }

    pub fn displayed_group(&self) -> u8 {
        self.active_group.or(self.latched_group).unwrap_or(0)
    }

    pub fn pad_sector_masks(&self, slot: PadSlot) -> (u8, u8, bool) {
        match slot {
            PadSlot::LeftTop => {
                let latched = self.latched_group.map_or(0, |group| 1u8 << (group & 7));
                let any_mod =
                    self.shift.is_active() || self.ctrl.is_active() || self.alt.is_active();
                (latched, 0, any_mod)
            }
            PadSlot::RightTop => {
                let (mut latched, mut locked) = (0u8, 0u8);
                if self.displayed_group() == 7 {
                    for (sector, state) in [(5u8, self.shift), (6u8, self.ctrl), (7u8, self.alt)] {
                        if state.is_active() {
                            latched |= 1u8 << sector;
                        }
                        if state == ModState::Locked {
                            locked |= 1u8 << sector;
                        }
                    }
                }
                (latched, locked, false)
            }
            PadSlot::LeftBottom | PadSlot::RightBottom => (0, 0, false),
        }
    }

    fn set_mod(&mut self, modifier: ChordMod, state: ModState) {
        match modifier {
            ChordMod::Shift => self.shift = state,
            ChordMod::Ctrl => self.ctrl = state,
            ChordMod::Alt => self.alt = state,
        }
    }

    fn commit_chord(&mut self, group: u8, sector: u8, events: &mut Vec<VirtualPadEvent>) {
        let action = CHORD_KEYMAP[(group & 7) as usize][(sector & 7) as usize];
        match action {
            ChordAction::Mod(ChordMod::Shift) => self.shift = self.shift.toggle_oneshot(),
            ChordAction::Mod(ChordMod::Ctrl) => self.ctrl = self.ctrl.toggle_oneshot(),
            ChordAction::Mod(ChordMod::Alt) => self.alt = self.alt.toggle_oneshot(),
            ChordAction::Key(keycode) => self.emit_key_with_mods(keycode, events),
        }
    }

    fn emit_key_with_mods(&mut self, keycode: u32, events: &mut Vec<VirtualPadEvent>) {
        let mut active_mods = [None; 3];
        let mut count = 0;
        if self.shift.is_active() {
            active_mods[count] = Some(ChordMod::Shift.keycode());
            count += 1;
        }
        if self.ctrl.is_active() {
            active_mods[count] = Some(ChordMod::Ctrl.keycode());
            count += 1;
        }
        if self.alt.is_active() {
            active_mods[count] = Some(ChordMod::Alt.keycode());
            count += 1;
        }
        for code in active_mods[..count].iter().flatten() {
            events.push(VirtualPadEvent::Key {
                keycode: *code,
                pressed: true,
            });
        }
        events.push(VirtualPadEvent::Key {
            keycode,
            pressed: true,
        });
        events.push(VirtualPadEvent::Key {
            keycode,
            pressed: false,
        });
        for code in active_mods[..count].iter().rev().flatten() {
            events.push(VirtualPadEvent::Key {
                keycode: *code,
                pressed: false,
            });
        }
        self.shift.consume_oneshot();
        self.ctrl.consume_oneshot();
        self.alt.consume_oneshot();
    }
}

fn update_chord_contact(contact: &mut ChordContact, pos: Point, deadzone_dp: f64) {
    let dx = pos.x - contact.down_pos.x;
    let dy = pos.y - contact.down_pos.y;
    let dist = dx.hypot(dy);
    contact.last_pos = pos;
    contact.max_disp = contact.max_disp.max(dist);
    contact.sector = chord_sector_with(dx, dy, contact.sector, deadzone_dp);
    if contact.sector.is_some() {
        contact.had_sector = true;
    }
}

// ---------------------------------------------------------------------------
// Unified VirtualPad Bevy Resource
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct PadFade {
    released_at: Option<Duration>,
}

impl PadFade {
    fn alpha(self, active: bool, now: Duration, idle_alpha: f32, active_alpha: f32) -> f32 {
        if active {
            return active_alpha;
        }
        let Some(released_at) = self.released_at else {
            return idle_alpha;
        };
        let elapsed = now.saturating_sub(released_at);
        if elapsed >= FADE_DURATION {
            return idle_alpha;
        }
        let t = (elapsed.as_secs_f32() / FADE_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t) * (1.0 - t);
        active_alpha + (idle_alpha - active_alpha) * eased
    }

    fn is_fading(self, active: bool, now: Duration) -> bool {
        !active
            && self
                .released_at
                .is_some_and(|released_at| now.saturating_sub(released_at) < FADE_DURATION)
    }

    fn prune(&mut self, active: bool, now: Duration) {
        if active
            || self
                .released_at
                .is_some_and(|released_at| now.saturating_sub(released_at) >= FADE_DURATION)
        {
            self.released_at = None;
        }
    }
}

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct VirtualPad {
    pub enabled: bool,
    pub config: VirtualPadConfig,
    pub touchpad: TouchpadState,
    pub chord: ChordKeyboardState,
    bindings: BTreeMap<u32, (Entity, PadSlot)>,
    fades: [PadFade; 4],
    pub active_output: Option<Entity>,
    last_now: Duration,
}

impl Default for VirtualPad {
    fn default() -> Self {
        let config = VirtualPadConfig::default();
        Self {
            enabled: config.enabled,
            config,
            touchpad: TouchpadState::default(),
            chord: ChordKeyboardState::default(),
            bindings: BTreeMap::new(),
            fades: [PadFade::default(); 4],
            active_output: None,
            last_now: Duration::ZERO,
        }
    }
}

impl VirtualPad {
    /// Apply a reloaded `[virtual_pad]`. `previous_enabled` is the value from
    /// the configuration that was in effect before the reload, so an explicit
    /// `enabled = false` releases touches while unrelated edits do not close
    /// a pad the control center opened (12 §5).
    pub fn apply_config(
        &mut self,
        config: &VirtualPadConfig,
        previous_enabled: bool,
    ) -> Vec<VirtualPadEvent> {
        self.config = config.clone();
        self.touchpad.set_tuning(TouchpadTuning::from(config));
        self.chord
            .set_deadzone(chord_deadzone_dp(f64::from(config.chord_size())));
        let mut events = Vec::new();
        if config.enabled != previous_enabled {
            self.enabled = config.enabled;
            if !self.enabled {
                self.touchpad.cancel_all(&mut events);
                self.chord.cancel_all_with(&mut events);
                self.bindings.clear();
                self.fades = [PadFade::default(); 4];
            }
        }
        events
    }

    pub fn set_enabled(&mut self, enabled: bool) -> Vec<VirtualPadEvent> {
        let mut events = Vec::new();
        if self.enabled != enabled {
            self.enabled = enabled;
            if !enabled {
                self.touchpad.cancel_all(&mut events);
                self.chord.cancel_all();
                self.bindings.clear();
                self.fades = [PadFade::default(); 4];
            }
        }
        events
    }

    pub fn is_active(&self, locked: bool, power_off: bool, osk_visible: bool) -> bool {
        self.enabled && !locked && !power_off && !osk_visible
    }

    pub fn active_touch_count(&self, output: Entity) -> usize {
        self.bindings
            .values()
            .filter(|(bound_output, _)| *bound_output == output)
            .count()
    }

    pub fn has_binding(&self, slot: TouchSlot) -> bool {
        self.bindings.contains_key(&slot.0)
    }

    pub fn has_active_touch(&self) -> bool {
        !self.bindings.is_empty()
    }

    pub fn rects(&self, screen: Size, top_bar_h: f64) -> PadRects {
        PadRects::compute(screen, top_bar_h, &self.config)
    }

    pub fn hit(&self, screen: Size, top_bar_h: f64, pos: Point) -> Option<PadSlot> {
        self.rects(screen, top_bar_h).hit(pos)
    }

    pub fn on_touch_down(
        &mut self,
        output: Entity,
        slot: TouchSlot,
        pos: Point,
        screen: Size,
        top_bar_h: f64,
        now: Duration,
    ) -> Option<VirtualPadStep> {
        let pad = self.hit(screen, top_bar_h, pos)?;
        self.last_now = now;
        self.active_output = Some(output);
        self.bindings.insert(slot.0, (output, pad));
        self.fades[pad.index()].released_at = None;
        let mut events = Vec::new();
        match pad {
            PadSlot::LeftBottom | PadSlot::RightBottom => {
                let side = TouchpadSide::from_slot(pad).expect("touchpad side");
                self.touchpad.on_down(slot, side, pos, now, &mut events);
            }
            PadSlot::LeftTop | PadSlot::RightTop => {
                // 12 §2/§3.3: input uses the same screen-clamped size the
                // shader draws, so the visible deadzone ring matches the
                // actual sector threshold on small screens.
                let (chord, _) = effective_pad_sizes(screen, top_bar_h, &self.config);
                self.chord.set_deadzone(chord_deadzone_dp(chord));
                self.chord.on_down(slot, pad, pos, now);
            }
        }
        Some(self.build_step(events, screen, top_bar_h, now))
    }

    pub fn on_touch_motion(
        &mut self,
        slot: TouchSlot,
        pos: Point,
        screen: Size,
        top_bar_h: f64,
        now: Duration,
    ) -> Option<VirtualPadStep> {
        let (_, pad) = *self.bindings.get(&slot.0)?;
        self.last_now = now;
        let mut events = Vec::new();
        match pad {
            PadSlot::LeftBottom | PadSlot::RightBottom => {
                self.touchpad.on_motion(slot, pos, now, &mut events);
            }
            PadSlot::LeftTop | PadSlot::RightTop => {
                self.chord.on_motion(slot, pos, now);
            }
        }
        Some(self.build_step(events, screen, top_bar_h, now))
    }

    pub fn on_touch_up(
        &mut self,
        slot: TouchSlot,
        screen: Size,
        top_bar_h: f64,
        now: Duration,
    ) -> Option<VirtualPadStep> {
        let (_, pad) = self.bindings.remove(&slot.0)?;
        self.last_now = now;
        let mut events = Vec::new();
        match pad {
            PadSlot::LeftBottom | PadSlot::RightBottom => {
                self.touchpad.on_up(slot, now, &mut events);
            }
            PadSlot::LeftTop | PadSlot::RightTop => {
                self.chord.on_up(slot, now, &mut events);
            }
        }
        if !self.pad_has_active_touch(pad) {
            self.fades[pad.index()].released_at = Some(now);
        }
        Some(self.build_step(events, screen, top_bar_h, now))
    }

    pub fn on_touch_cancel(
        &mut self,
        slot: TouchSlot,
        screen: Size,
        top_bar_h: f64,
        now: Duration,
    ) -> Option<VirtualPadStep> {
        let (_, pad) = self.bindings.remove(&slot.0)?;
        self.last_now = now;
        let mut events = Vec::new();
        match pad {
            PadSlot::LeftBottom | PadSlot::RightBottom => {
                self.touchpad.on_cancel(slot, &mut events);
            }
            PadSlot::LeftTop | PadSlot::RightTop => {
                self.chord.on_cancel(slot);
            }
        }
        if !self.pad_has_active_touch(pad) {
            self.fades[pad.index()].released_at = Some(now);
        }
        Some(self.build_step(events, screen, top_bar_h, now))
    }

    pub fn cancel_all(&mut self, screen: Size, top_bar_h: f64, now: Duration) -> VirtualPadStep {
        self.last_now = now;
        let mut events = Vec::new();
        self.touchpad.cancel_all(&mut events);
        self.chord.cancel_all_with(&mut events);
        self.bindings.clear();
        self.fades = [PadFade::default(); 4];
        self.build_step(events, screen, top_bar_h, now)
    }

    pub fn tick(&mut self, screen: Size, top_bar_h: f64, now: Duration) -> VirtualPadStep {
        self.last_now = now;
        let mut events = Vec::new();
        self.touchpad.tick(now, &mut events);
        self.chord.tick(now, &mut events);
        for slot in PadSlot::ALL {
            let active = self.pad_has_active_touch(slot);
            self.fades[slot.index()].prune(active, now);
        }
        self.build_step(events, screen, top_bar_h, now)
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        min_opt(self.touchpad.next_deadline(), self.chord.next_deadline())
    }

    pub fn needs_frame(&self, now: Duration) -> bool {
        if self.touchpad.needs_frame() {
            return true;
        }
        PadSlot::ALL.into_iter().any(|slot| {
            let active = self.pad_has_active_touch(slot);
            self.fades[slot.index()].is_fading(active, now)
        })
    }

    pub fn visuals(&self, screen: Size, top_bar_h: f64, now: Duration) -> [PadVisualState; 4] {
        let rects = self.rects(screen, top_bar_h);
        let group = self.chord.displayed_group();
        let right_cell = if self.chord.shift.is_active() {
            AtlasCell::RightUpper(group)
        } else {
            AtlasCell::RightLower(group)
        };
        [
            self.slot_visual(
                PadSlot::LeftTop,
                rects.left_top,
                AtlasCell::LeftOverview,
                now,
            ),
            self.slot_visual(
                PadSlot::LeftBottom,
                rects.left_bottom,
                AtlasCell::Touchpad,
                now,
            ),
            self.slot_visual(PadSlot::RightTop, rects.right_top, right_cell, now),
            self.slot_visual(
                PadSlot::RightBottom,
                rects.right_bottom,
                AtlasCell::Touchpad,
                now,
            ),
        ]
    }

    fn slot_visual(
        &self,
        slot: PadSlot,
        rect: Rect,
        atlas_cell: AtlasCell,
        now: Duration,
    ) -> PadVisualState {
        let active = self.pad_has_active_touch(slot);
        let alpha = self.fades[slot.index()].alpha(
            active,
            now,
            self.config.idle_alpha,
            self.config.active_alpha,
        );
        let (touch_pos, touch_origin, active_sector, ring_progress) = match slot {
            PadSlot::LeftTop => (
                self.chord.left.map(|c| normalize(c.last_pos, rect)),
                self.chord.left.map(|c| normalize(c.down_pos, rect)),
                self.chord.left.and_then(|c| c.sector),
                0.0,
            ),
            PadSlot::RightTop => (
                self.chord.right.map(|c| normalize(c.last_pos, rect)),
                self.chord.right.map(|c| normalize(c.down_pos, rect)),
                self.chord.right.and_then(|c| c.sector),
                0.0,
            ),
            PadSlot::LeftBottom => (
                self.touchpad
                    .contact_pos(TouchpadSide::Left)
                    .map(|pos| normalize(pos, rect)),
                None,
                None,
                self.touchpad.ring_for(TouchpadSide::Left),
            ),
            PadSlot::RightBottom => (
                self.touchpad
                    .contact_pos(TouchpadSide::Right)
                    .map(|pos| normalize(pos, rect)),
                None,
                None,
                self.touchpad.ring_for(TouchpadSide::Right),
            ),
        };
        let (latched_sectors, locked_sectors, center_accent) = self.chord.pad_sector_masks(slot);
        PadVisualState {
            slot,
            rect,
            mode: slot.mode(),
            alpha,
            touch_pos,
            touch_origin,
            active_sector,
            latched_sectors,
            locked_sectors,
            center_accent,
            ring_progress,
            atlas_cell,
        }
    }

    fn pad_has_active_touch(&self, slot: PadSlot) -> bool {
        self.bindings.values().any(|(_, pad)| *pad == slot)
    }

    fn build_step(
        &self,
        events: Vec<VirtualPadEvent>,
        screen: Size,
        top_bar_h: f64,
        now: Duration,
    ) -> VirtualPadStep {
        VirtualPadStep {
            events,
            next_deadline: self.next_deadline(),
            needs_frame: self.needs_frame(now),
            visuals: self.visuals(screen, top_bar_h, now),
        }
    }
}

fn normalize(pos: Point, rect: Rect) -> [f32; 2] {
    let x = ((pos.x - rect.x) / rect.width.max(1.0)).clamp(0.0, 1.0) as f32;
    let y = ((pos.y - rect.y) / rect.height.max(1.0)).clamp(0.0, 1.0) as f32;
    [x, y]
}

fn min_opt(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size = Size {
        width: 1280.0,
        height: 800.0,
    };
    const TOP_BAR: f64 = 36.0;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    fn enabled_pad() -> VirtualPad {
        VirtualPad {
            enabled: true,
            ..Default::default()
        }
    }

    fn center(rect: Rect) -> Point {
        Point::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
    }

    #[test]
    fn layout_geometry_follows_spec_and_clamps_vertical_offset() {
        let config = VirtualPadConfig::default();
        let rects = PadRects::compute(SCREEN, TOP_BAR, &config);
        assert_eq!(rects.left_bottom.x, 12.0);
        assert_eq!(rects.left_bottom.y, 800.0 - 28.0 - 128.0);
        assert_eq!(rects.left_top.y, rects.left_bottom.y - 14.0 - 128.0);
        assert_eq!(rects.right_bottom.x, 1280.0 - 12.0 - 128.0);
        assert_eq!(rects.right_top.y, rects.left_top.y);

        // Positive offset cannot push LB below bottom_margin
        let low = VirtualPadConfig {
            vertical_offset: 200.0,
            ..config.clone()
        };
        assert_eq!(PadRects::compute(SCREEN, TOP_BAR, &low), rects);

        // Large negative offset cannot push LT over top_bar + 8dp
        let high = VirtualPadConfig {
            vertical_offset: -999.0,
            ..config
        };
        let clamped = PadRects::compute(SCREEN, TOP_BAR, &high);
        assert!((clamped.left_top.y - (TOP_BAR + 8.0)).abs() < 1e-6);
    }

    #[test]
    fn large_and_independent_pad_sizes_are_honoured() {
        let config = VirtualPadConfig {
            pad_size: 200.0,
            ..VirtualPadConfig::default()
        };
        let rects = PadRects::compute(SCREEN, TOP_BAR, &config);
        assert_eq!(rects.left_top.width, 200.0);
        assert_eq!(rects.left_bottom.width, 200.0);

        let config = VirtualPadConfig {
            pad_size: 200.0,
            chord_size: Some(96.0),
            touchpad_size: Some([220.0, 160.0]),
            ..VirtualPadConfig::default()
        };
        let rects = PadRects::compute(SCREEN, TOP_BAR, &config);
        assert_eq!(rects.left_top.width, 96.0);
        assert_eq!(rects.left_bottom.width, 220.0);
        assert_eq!(rects.left_bottom.height, 160.0);
        assert_eq!(
            rects.right_bottom.x,
            1280.0 - 12.0 - 220.0,
            "right column follows the wide touchpad"
        );
    }

    #[test]
    fn huge_pads_are_clamped_to_the_screen() {
        let config = VirtualPadConfig {
            pad_size: 256.0,
            touchpad_size: Some([360.0, 360.0]),
            ..VirtualPadConfig::default()
        };
        let rects = PadRects::compute(SCREEN, TOP_BAR, &config);
        // Two 360 dp columns plus margins would overlap on a 1280 screen.
        assert!(rects.left_bottom.x + rects.left_bottom.width <= rects.right_bottom.x);
        assert!(rects.left_top.y >= TOP_BAR + 8.0);
        assert!(rects.left_top.y + rects.left_top.height + 14.0 <= rects.left_bottom.y);
    }

    #[test]
    fn chord_deadzone_scales_with_the_pad() {
        assert_eq!(chord_deadzone_dp(128.0), 16.0);
        assert_eq!(chord_deadzone_dp(88.0), 12.0);
        assert_eq!(chord_deadzone_dp(256.0), 24.0);
        let mut chord = ChordKeyboardState::default();
        chord.set_deadzone(chord_deadzone_dp(256.0));
        // In a 24 dp deadzone a 20 dp offset must still be None.
        assert_eq!(chord_sector_with(20.0, 0.0, None, 24.0), None);
        assert_eq!(chord_sector_with(30.0, 0.0, None, 24.0), Some(2));
    }

    #[test]
    fn reload_keeps_runtime_enabled_unless_the_field_changes() {
        let mut pad = VirtualPad::default();
        pad.set_enabled(true);
        let config = VirtualPadConfig {
            pointer_speed: 2.0,
            ..VirtualPadConfig::default()
        };
        // The config file still says `enabled = false`, but the control
        // center turned the pad on; an unrelated edit must keep it on.
        assert!(pad.apply_config(&config, false).is_empty());
        assert!(pad.enabled);

        let config = VirtualPadConfig {
            enabled: false,
            pointer_speed: 2.0,
            ..VirtualPadConfig::default()
        };
        // Start a drag so the left button is held, then disable via config.
        let lb = center(pad.rects(SCREEN, TOP_BAR).left_bottom);
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lb,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(80))
            .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lb,
            SCREEN,
            TOP_BAR,
            ms(160),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lb.x + 20.0, lb.y),
            SCREEN,
            TOP_BAR,
            ms(176),
        )
        .unwrap();
        let events = pad.apply_config(&config, true);
        assert!(!pad.enabled);
        assert!(!pad.has_active_touch(), "touches must be cancelled");
        assert!(
            events.iter().any(|event| matches!(
                event,
                VirtualPadEvent::PointerButton { pressed: false, .. }
            )),
            "a dragged button must be released: {events:?}"
        );
    }

    #[test]
    fn acceleration_curve_is_monotonic_with_speed() {
        let slow = accelerate_delta(Point::new(1.0, 0.0), ms(20)); // 50 dp/s -> s_min
        let mid = accelerate_delta(Point::new(10.0, 0.0), ms(20)); // 500 dp/s
        let fast = accelerate_delta(Point::new(40.0, 0.0), ms(20)); // 2000 dp/s -> s_max
        let gain_slow = slow.x / 1.0;
        let gain_mid = mid.x / 10.0;
        let gain_fast = fast.x / 40.0;
        assert!((gain_slow - 0.8).abs() < 1e-6);
        assert!(gain_mid > gain_slow && gain_mid < gain_fast);
        assert!((gain_fast - 3.2).abs() < 1e-6);
    }

    #[test]
    fn touchpad_deadzone_blocks_jitter_and_drag_moves_cursor() {
        let mut pad = enabled_pad();
        let c = center(pad.rects(SCREEN, TOP_BAR).left_bottom);
        pad.on_touch_down(Entity::PLACEHOLDER, TouchSlot(0), c, SCREEN, TOP_BAR, ms(0))
            .unwrap();
        let tiny = pad
            .on_touch_motion(
                TouchSlot(0),
                Point::new(c.x + 2.0, c.y),
                SCREEN,
                TOP_BAR,
                ms(16),
            )
            .unwrap();
        assert!(tiny.events.is_empty());

        let moved = pad
            .on_touch_motion(
                TouchSlot(0),
                Point::new(c.x + 20.0, c.y + 10.0),
                SCREEN,
                TOP_BAR,
                ms(32),
            )
            .unwrap();
        assert!(matches!(
            moved.events.as_slice(),
            [VirtualPadEvent::PointerMotion { dx, dy }] if *dx > 0.0 && *dy > 0.0
        ));
    }

    #[test]
    fn touchpad_double_tap_left_click_and_third_tap_pulse() {
        let mut pad = enabled_pad();
        let c = center(pad.rects(SCREEN, TOP_BAR).left_bottom);
        // Tap 1 (short tap) immediately emits BTN_LEFT click
        pad.on_touch_down(Entity::PLACEHOLDER, TouchSlot(0), c, SCREEN, TOP_BAR, ms(0))
            .unwrap();
        let up1 = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(80))
            .unwrap();
        assert_eq!(
            up1.events,
            vec![
                VirtualPadEvent::PointerButton {
                    button: BTN_LEFT,
                    pressed: true,
                },
                VirtualPadEvent::PointerButton {
                    button: BTN_LEFT,
                    pressed: false,
                },
            ]
        );

        // Tap 2 within 260ms
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            c,
            SCREEN,
            TOP_BAR,
            ms(200),
        )
        .unwrap();
        let up2 = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(280))
            .unwrap();
        assert_eq!(
            up2.events,
            vec![
                VirtualPadEvent::PointerButton {
                    button: BTN_LEFT,
                    pressed: true,
                },
                VirtualPadEvent::PointerButton {
                    button: BTN_LEFT,
                    pressed: false,
                },
            ]
        );

        // Tap 3 within 260ms emits another left-click pulse for OS double-click
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            c,
            SCREEN,
            TOP_BAR,
            ms(400),
        )
        .unwrap();
        let up3 = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(470))
            .unwrap();
        assert_eq!(up3.events.len(), 2);
    }

    #[test]
    fn touchpad_double_tap_and_hold_drags_left_button() {
        let mut pad = enabled_pad();
        let c = center(pad.rects(SCREEN, TOP_BAR).right_bottom);
        pad.on_touch_down(Entity::PLACEHOLDER, TouchSlot(0), c, SCREEN, TOP_BAR, ms(0))
            .unwrap();
        pad.on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(60))
            .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            c,
            SCREEN,
            TOP_BAR,
            ms(180),
        )
        .unwrap();
        let drag = pad
            .on_touch_motion(
                TouchSlot(0),
                Point::new(c.x + 20.0, c.y),
                SCREEN,
                TOP_BAR,
                ms(200),
            )
            .unwrap();
        assert_eq!(
            drag.events[0],
            VirtualPadEvent::PointerButton {
                button: BTN_LEFT,
                pressed: true,
            }
        );
        assert!(matches!(
            drag.events[1],
            VirtualPadEvent::PointerMotion { dx, .. } if dx > 0.0
        ));
        let release = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(260))
            .unwrap();
        assert_eq!(
            release.events,
            vec![VirtualPadEvent::PointerButton {
                button: BTN_LEFT,
                pressed: false,
            }]
        );
    }

    #[test]
    fn touchpad_long_press_charges_ring_and_fires_right_click_unless_moved() {
        let mut pad = enabled_pad();
        let c = center(pad.rects(SCREEN, TOP_BAR).left_bottom);
        pad.on_touch_down(Entity::PLACEHOLDER, TouchSlot(0), c, SCREEN, TOP_BAR, ms(0))
            .unwrap();
        let t180 = pad.tick(SCREEN, TOP_BAR, ms(180));
        assert!(t180.needs_frame);
        assert!(t180.events.is_empty());

        let t315 = pad.tick(SCREEN, TOP_BAR, ms(315));
        let ring = t315.visuals[PadSlot::LeftBottom.index()].ring_progress;
        assert!((ring - 0.5).abs() < 0.02);

        let t450 = pad.tick(SCREEN, TOP_BAR, ms(450));
        assert_eq!(
            t450.events,
            vec![
                VirtualPadEvent::PointerButton {
                    button: BTN_RIGHT,
                    pressed: true,
                },
                VirtualPadEvent::PointerButton {
                    button: BTN_RIGHT,
                    pressed: false,
                },
            ]
        );
        // Releasing after long press does not emit extra events
        let up = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(500))
            .unwrap();
        assert!(up.events.is_empty());

        // Moving during charging cancels long press
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            c,
            SCREEN,
            TOP_BAR,
            ms(1000),
        )
        .unwrap();
        pad.tick(SCREEN, TOP_BAR, ms(1250));
        let moved = pad
            .on_touch_motion(
                TouchSlot(1),
                Point::new(c.x + 15.0, c.y),
                SCREEN,
                TOP_BAR,
                ms(1270),
            )
            .unwrap();
        assert_eq!(
            moved.visuals[PadSlot::LeftBottom.index()].ring_progress,
            0.0
        );
        let t1500 = pad.tick(SCREEN, TOP_BAR, ms(1500));
        assert!(t1500.events.is_empty());
    }

    #[test]
    fn two_side_sequential_taps_case_a_and_b_emit_right_click() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lb = center(rects.left_bottom);
        let rb = center(rects.right_bottom);

        // Case A: LB tap up, then RB tap within 250ms
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lb,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(60))
            .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rb,
            SCREEN,
            TOP_BAR,
            ms(140),
        )
        .unwrap();
        let up_b = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(210))
            .unwrap();
        assert_eq!(
            up_b.events,
            vec![
                VirtualPadEvent::PointerButton {
                    button: BTN_RIGHT,
                    pressed: true,
                },
                VirtualPadEvent::PointerButton {
                    button: BTN_RIGHT,
                    pressed: false,
                },
            ]
        );

        // Case B: LB held still, RB quick tap
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(2),
            lb,
            SCREEN,
            TOP_BAR,
            ms(1000),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(3),
            rb,
            SCREEN,
            TOP_BAR,
            ms(1080),
        )
        .unwrap();
        let up_rb = pad
            .on_touch_up(TouchSlot(3), SCREEN, TOP_BAR, ms(1160))
            .unwrap();
        assert_eq!(up_rb.events.len(), 2);
        assert_eq!(
            up_rb.events[0],
            VirtualPadEvent::PointerButton {
                button: BTN_RIGHT,
                pressed: true,
            }
        );
        // Releasing LB afterward must not fire another click
        let up_lb = pad
            .on_touch_up(TouchSlot(2), SCREEN, TOP_BAR, ms(1220))
            .unwrap();
        assert!(up_lb.events.is_empty());
    }

    #[test]
    fn two_side_simultaneous_slide_disambiguates_to_scrolling_not_right_click() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lb = center(rects.left_bottom);
        let rb = center(rects.right_bottom);

        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lb,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rb,
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        let scroll = pad
            .on_touch_motion(
                TouchSlot(0),
                Point::new(lb.x, lb.y + 12.0),
                SCREEN,
                TOP_BAR,
                ms(40),
            )
            .unwrap();
        assert_eq!(
            scroll.events,
            vec![VirtualPadEvent::PointerAxis { dx: 0.0, dy: 6.0 }]
        );
        let scroll2 = pad
            .on_touch_motion(
                TouchSlot(1),
                Point::new(rb.x, rb.y + 12.0),
                SCREEN,
                TOP_BAR,
                ms(40),
            )
            .unwrap();
        assert_eq!(
            scroll2.events,
            vec![VirtualPadEvent::PointerAxis { dx: 0.0, dy: 6.0 }]
        );
        // Lifting both fingers must NOT emit right click
        let up1 = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(80))
            .unwrap();
        let up0 = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(90))
            .unwrap();
        assert!(up1.events.is_empty());
        assert!(up0.events.is_empty());
    }

    #[test]
    fn pointer_speed_scales_motion_linearly() {
        let base = accelerate_delta(Point::new(10.0, 0.0), ms(20));
        let doubled = accelerate_delta_with(
            Point::new(10.0, 0.0),
            ms(20),
            TouchpadTuning {
                pointer_speed: 2.0,
                ..TouchpadTuning::default()
            },
        );
        assert!((doubled.x - base.x * 2.0).abs() < 1e-9);
        assert!((doubled.y - base.y * 2.0).abs() < 1e-9);
    }

    #[test]
    fn flat_profile_has_constant_gain() {
        let tuning = TouchpadTuning {
            accel_profile: nekoland_config::AccelProfile::Flat,
            pointer_speed: 1.5,
            ..TouchpadTuning::default()
        };
        let slow = accelerate_delta_with(Point::new(1.0, 0.0), ms(20), tuning);
        let fast = accelerate_delta_with(Point::new(40.0, 0.0), ms(20), tuning);
        assert!((slow.x - 1.5).abs() < 1e-9);
        assert!((fast.x - 60.0).abs() < 1e-9);
    }

    #[test]
    fn scroll_speed_and_natural_scroll_change_the_axis() {
        let mut pad = enabled_pad();
        pad.config.scroll_speed = 1.5;
        pad.config.natural_scroll = true;
        pad.touchpad.set_tuning(TouchpadTuning::from(&pad.config));
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lb = center(rects.left_bottom);
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lb,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            lb,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lb.x, lb.y + 4.0),
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(1),
            Point::new(lb.x, lb.y + 4.0),
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        let scroll = pad
            .on_touch_motion(
                TouchSlot(0),
                Point::new(lb.x, lb.y + 12.0),
                SCREEN,
                TOP_BAR,
                ms(40),
            )
            .unwrap();
        // 8 dp * 0.5 * 1.5 with natural scroll reversed.
        assert_eq!(
            scroll.events,
            vec![VirtualPadEvent::PointerAxis { dx: 0.0, dy: -6.0 }]
        );
    }

    #[test]
    fn chord_polar_sectors_cover_all_eight_directions() {
        let r = 40.0;
        let samples = [
            (0.0, -r, 0), // N
            (r, -r, 1),   // NE
            (r, 0.0, 2),  // E
            (r, r, 3),    // SE
            (0.0, r, 4),  // S
            (-r, r, 5),   // SW
            (-r, 0.0, 6), // W
            (-r, -r, 7),  // NW
        ];
        for (dx, dy, expected) in samples {
            assert_eq!(chord_sector(dx, dy, None), Some(expected));
        }
        assert_eq!(chord_sector(10.0, -10.0, None), None); // r = 14.14 < 16dp
    }

    #[test]
    fn chord_sector_hysteresis_prevents_boundary_jitter_at_22_5_deg() {
        let r = 40.0;
        // Start locked in N (0), center angle = 0°
        // Move to 25° clockwise from North (past 22.5°, but inside 22.5° + 6° = 28.5°)
        let deg25 = 25.0_f64.to_radians();
        let dx = r * deg25.sin();
        let dy = -r * deg25.cos();
        assert_eq!(chord_sector(dx, dy, Some(0)), Some(0));

        // Move to 30° (> 28.5°): switches to NE (1)
        let deg30 = 30.0_f64.to_radians();
        let dx2 = r * deg30.sin();
        let dy2 = -r * deg30.cos();
        assert_eq!(chord_sector(dx2, dy2, Some(0)), Some(1));
    }

    #[test]
    fn chord_left_hold_and_right_rapid_typing_emits_multiple_keys() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        // Hold LT in Group 0 (N: A-G)
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lt,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        let left_move = pad
            .on_touch_motion(
                TouchSlot(0),
                Point::new(lt.x, lt.y - 30.0),
                SCREEN,
                TOP_BAR,
                ms(16),
            )
            .unwrap();
        assert_eq!(
            left_move.visuals[PadSlot::RightTop.index()].atlas_cell,
            AtlasCell::RightLower(0)
        );

        // Right swipe N -> 'a' (30)
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rt,
            SCREEN,
            TOP_BAR,
            ms(30),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(1),
            Point::new(rt.x, rt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(45),
        )
        .unwrap();
        let commit_a = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(60))
            .unwrap();
        assert_eq!(
            commit_a.events,
            vec![
                VirtualPadEvent::Key {
                    keycode: 30,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: 30,
                    pressed: false,
                },
            ]
        );

        // Without lifting LT, right swipe E -> 'c' (46)
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(2),
            rt,
            SCREEN,
            TOP_BAR,
            ms(90),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(2),
            Point::new(rt.x + 30.0, rt.y),
            SCREEN,
            TOP_BAR,
            ms(105),
        )
        .unwrap();
        let commit_c = pad
            .on_touch_up(TouchSlot(2), SCREEN, TOP_BAR, ms(120))
            .unwrap();
        assert_eq!(
            commit_c.events,
            vec![
                VirtualPadEvent::Key {
                    keycode: 46,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: 46,
                    pressed: false,
                },
            ]
        );
    }

    #[test]
    fn chord_simultaneous_release_within_80ms_still_commits() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lt,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lt.x + 30.0, lt.y), // E -> Group 2 (O-U)
            SCREEN,
            TOP_BAR,
            ms(10),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rt,
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(1),
            Point::new(rt.x, rt.y - 30.0), // N -> 'o' (24)
            SCREEN,
            TOP_BAR,
            ms(30),
        )
        .unwrap();
        // Left releases first at 50ms
        pad.on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(50))
            .unwrap();
        // Right releases at 110ms (60ms later <= 80ms)
        let commit = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(110))
            .unwrap();
        assert_eq!(
            commit.events,
            vec![
                VirtualPadEvent::Key {
                    keycode: 24,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: 24,
                    pressed: false,
                },
            ]
        );
    }

    #[test]
    fn chord_slide_back_to_deadzone_cancels_input() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lt,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lt.x, lt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(10),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rt,
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(1),
            Point::new(rt.x, rt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(30),
        )
        .unwrap();
        // Slide back to center deadzone
        pad.on_touch_motion(TouchSlot(1), rt, SCREEN, TOP_BAR, ms(40))
            .unwrap();
        let up = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(50))
            .unwrap();
        assert!(up.events.is_empty());
    }

    #[test]
    fn chord_oneshot_ctrl_c_and_locked_shift_sequence() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        // Select Group 7 (NW) + W (Ctrl = sector 6)
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lt,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lt.x - 30.0, lt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(10),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rt,
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(1),
            Point::new(rt.x - 30.0, rt.y),
            SCREEN,
            TOP_BAR,
            ms(30),
        )
        .unwrap();
        let arm_ctrl = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(40))
            .unwrap();
        assert!(arm_ctrl.events.is_empty());
        assert_eq!(pad.chord.ctrl, ModState::OneShot);

        // Now move LT to Group 0 (N) and RT to E ('c' = 46)
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lt.x, lt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(50),
        )
        .unwrap();
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(2),
            rt,
            SCREEN,
            TOP_BAR,
            ms(60),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(2),
            Point::new(rt.x + 30.0, rt.y),
            SCREEN,
            TOP_BAR,
            ms(70),
        )
        .unwrap();
        let ctrl_c = pad
            .on_touch_up(TouchSlot(2), SCREEN, TOP_BAR, ms(80))
            .unwrap();
        assert_eq!(
            ctrl_c.events,
            vec![
                VirtualPadEvent::Key {
                    keycode: KEY_LEFTCTRL,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: 46,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: 46,
                    pressed: false,
                },
                VirtualPadEvent::Key {
                    keycode: KEY_LEFTCTRL,
                    pressed: false,
                },
            ]
        );
        assert_eq!(pad.chord.ctrl, ModState::Off);
    }

    fn swipe_release(
        pad: &mut VirtualPad,
        slot: u32,
        start: Point,
        end: Point,
        t_down: u64,
        t_up: u64,
    ) -> VirtualPadStep {
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(slot),
            start,
            SCREEN,
            TOP_BAR,
            ms(t_down),
        )
        .unwrap();
        pad.on_touch_motion(TouchSlot(slot), end, SCREEN, TOP_BAR, ms(t_down + 10))
            .unwrap();
        pad.on_touch_up(TouchSlot(slot), SCREEN, TOP_BAR, ms(t_up))
            .unwrap()
    }

    fn tap_center(
        pad: &mut VirtualPad,
        slot: u32,
        pt: Point,
        t_down: u64,
        t_up: u64,
    ) -> VirtualPadStep {
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(slot),
            pt,
            SCREEN,
            TOP_BAR,
            ms(t_down),
        )
        .unwrap();
        pad.on_touch_up(TouchSlot(slot), SCREEN, TOP_BAR, ms(t_up))
            .unwrap()
    }

    #[test]
    fn chord_center_taps_toggle_shift_send_space_and_hold_repeats_backspace() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        // LT center tap 1 -> OneShot Shift (switches RT atlas to upper)
        let step1 = tap_center(&mut pad, 0, lt, 0, 50);
        assert_eq!(pad.chord.shift, ModState::OneShot);
        assert_eq!(
            step1.visuals[PadSlot::RightTop.index()].atlas_cell,
            AtlasCell::RightUpper(0)
        );
        assert!(step1.visuals[PadSlot::LeftTop.index()].center_accent);

        // LT center quick tap again -> Off
        tap_center(&mut pad, 0, lt, 100, 150);
        assert_eq!(pad.chord.shift, ModState::Off);

        // LT center long hold (>= 350ms) -> Locked Shift
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lt,
            SCREEN,
            TOP_BAR,
            ms(200),
        )
        .unwrap();
        pad.tick(SCREEN, TOP_BAR, ms(560));
        assert_eq!(pad.chord.shift, ModState::Locked);
        pad.on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(600))
            .unwrap();
        assert_eq!(pad.chord.shift, ModState::Locked);

        // LT center quick tap unlocks Shift back to Off
        tap_center(&mut pad, 0, lt, 700, 750);
        assert_eq!(pad.chord.shift, ModState::Off);

        // RT center tap -> Space
        let space = tap_center(&mut pad, 1, rt, 800, 880);
        assert_eq!(
            space.events,
            vec![
                VirtualPadEvent::Key {
                    keycode: KEY_SPACE,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: KEY_SPACE,
                    pressed: false,
                },
            ]
        );

        // RT center hold >= 350ms -> repeating Backspace every 75ms
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(2),
            rt,
            SCREEN,
            TOP_BAR,
            ms(1000),
        )
        .unwrap();
        assert!(pad.tick(SCREEN, TOP_BAR, ms(1349)).events.is_empty());
        let first = pad.tick(SCREEN, TOP_BAR, ms(1350));
        assert_eq!(first.events.len(), 2);
        assert_eq!(
            first.events[0],
            VirtualPadEvent::Key {
                keycode: KEY_BACKSPACE,
                pressed: true,
            }
        );
        assert_eq!(pad.tick(SCREEN, TOP_BAR, ms(1425)).events.len(), 2);
        let up = pad
            .on_touch_up(TouchSlot(2), SCREEN, TOP_BAR, ms(1450))
            .unwrap();
        assert!(up.events.is_empty());
    }

    #[test]
    fn chord_left_latches_group_for_one_hand_typing_and_cancels_on_slide_back() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        // Swipe LT to Group 1 (NE: H-N) and release -> Group 1 stays latched with blue highlight
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(0),
            lt,
            SCREEN,
            TOP_BAR,
            ms(0),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(0),
            Point::new(lt.x + 30.0, lt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(20),
        )
        .unwrap();
        let left_up = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(60))
            .unwrap();
        assert_eq!(pad.chord.latched_group(), Some(1));
        assert_eq!(
            left_up.visuals[PadSlot::LeftTop.index()].latched_sectors,
            1 << 1
        );
        assert_eq!(
            left_up.visuals[PadSlot::RightTop.index()].atlas_cell,
            AtlasCell::RightLower(1)
        );

        // One-handed typing much later without holding LT: RT -> N ('h' = 35)
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(1),
            rt,
            SCREEN,
            TOP_BAR,
            ms(500),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(1),
            Point::new(rt.x, rt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(520),
        )
        .unwrap();
        let h_commit = pad
            .on_touch_up(TouchSlot(1), SCREEN, TOP_BAR, ms(550))
            .unwrap();
        assert_eq!(
            h_commit.events,
            vec![
                VirtualPadEvent::Key {
                    keycode: 35,
                    pressed: true,
                },
                VirtualPadEvent::Key {
                    keycode: 35,
                    pressed: false,
                },
            ]
        );
        assert_eq!(pad.chord.latched_group(), Some(1));

        // Slide LT out and back to center deadzone -> clears latched group
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(2),
            lt,
            SCREEN,
            TOP_BAR,
            ms(700),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(2),
            Point::new(lt.x + 30.0, lt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(720),
        )
        .unwrap();
        pad.on_touch_motion(TouchSlot(2), lt, SCREEN, TOP_BAR, ms(740))
            .unwrap();
        let unlatch = pad
            .on_touch_up(TouchSlot(2), SCREEN, TOP_BAR, ms(760))
            .unwrap();
        assert_eq!(pad.chord.latched_group(), None);
        assert_eq!(unlatch.visuals[PadSlot::LeftTop.index()].latched_sectors, 0);
    }

    #[test]
    fn chord_modifier_quick_release_oneshot_and_long_hold_locked_with_blue_masks() {
        let mut pad = enabled_pad();
        let rects = pad.rects(SCREEN, TOP_BAR);
        let lt = center(rects.left_top);
        let rt = center(rects.right_top);

        // Latch Group 7 (NW: 控制) on LT
        swipe_release(&mut pad, 0, lt, Point::new(lt.x - 30.0, lt.y - 30.0), 0, 30);

        // Quick release on Ctrl (W = sector 6) -> OneShot with blue latched bit 6
        let oneshot = swipe_release(&mut pad, 1, rt, Point::new(rt.x - 30.0, rt.y), 100, 200);
        assert_eq!(pad.chord.ctrl, ModState::OneShot);
        assert_eq!(
            oneshot.visuals[PadSlot::RightTop.index()].latched_sectors,
            1 << 6
        );
        assert_eq!(oneshot.visuals[PadSlot::RightTop.index()].locked_sectors, 0);

        // Long hold (>= 350ms) on Alt (NW = sector 7) -> Locked with blue latched+locked bit 7
        pad.on_touch_down(
            Entity::PLACEHOLDER,
            TouchSlot(2),
            rt,
            SCREEN,
            TOP_BAR,
            ms(300),
        )
        .unwrap();
        pad.on_touch_motion(
            TouchSlot(2),
            Point::new(rt.x - 30.0, rt.y - 30.0),
            SCREEN,
            TOP_BAR,
            ms(320),
        )
        .unwrap();
        let locked = pad.tick(SCREEN, TOP_BAR, ms(680));
        assert_eq!(pad.chord.alt, ModState::Locked);
        assert_eq!(
            locked.visuals[PadSlot::RightTop.index()].latched_sectors,
            (1 << 6) | (1 << 7)
        );
        assert_eq!(
            locked.visuals[PadSlot::RightTop.index()].locked_sectors,
            1 << 7
        );
        pad.on_touch_up(TouchSlot(2), SCREEN, TOP_BAR, ms(720))
            .unwrap();
        assert_eq!(pad.chord.alt, ModState::Locked);

        // Switch LT to Group 0 (N: A-G) and send 'a' -> consumes OneShot Ctrl, keeps Locked Alt
        swipe_release(&mut pad, 3, lt, Point::new(lt.x, lt.y - 30.0), 800, 840);
        let combo = swipe_release(&mut pad, 4, rt, Point::new(rt.x, rt.y - 30.0), 900, 950);
        assert_eq!(combo.events.len(), 6);
        assert_eq!(pad.chord.ctrl, ModState::Off);
        assert_eq!(pad.chord.alt, ModState::Locked);
    }

    #[test]
    fn alpha_fades_out_over_160ms_then_goes_idle_with_zero_wakeups() {
        let mut pad = enabled_pad();
        let c = center(pad.rects(SCREEN, TOP_BAR).left_bottom);
        let down = pad
            .on_touch_down(Entity::PLACEHOLDER, TouchSlot(0), c, SCREEN, TOP_BAR, ms(0))
            .unwrap();
        assert!((down.visuals[PadSlot::LeftBottom.index()].alpha - 0.58).abs() < 1e-4);

        let up = pad
            .on_touch_up(TouchSlot(0), SCREEN, TOP_BAR, ms(300))
            .unwrap();
        assert!(up.needs_frame);
        let mid = pad.tick(SCREEN, TOP_BAR, ms(380));
        let mid_alpha = mid.visuals[PadSlot::LeftBottom.index()].alpha;
        assert!(mid_alpha > 0.24 && mid_alpha < 0.58);
        assert!(mid.needs_frame);

        let done = pad.tick(SCREEN, TOP_BAR, ms(500));
        assert!((done.visuals[PadSlot::LeftBottom.index()].alpha - 0.24).abs() < 1e-4);
        assert!(!done.needs_frame);
        // Also after double-tap timeout (300 + 260 = 560ms), next_deadline is None
        let quiet = pad.tick(SCREEN, TOP_BAR, ms(600));
        assert_eq!(quiet.next_deadline, None);
        assert!(!quiet.needs_frame);
    }

    #[test]
    fn active_gating_respects_enabled_locked_power_off_and_osk() {
        let mut pad = VirtualPad::default();
        assert!(!pad.is_active(false, false, false));
        pad.enabled = true;
        assert!(pad.is_active(false, false, false));
        assert!(!pad.is_active(true, false, false));
        assert!(!pad.is_active(false, true, false));
        assert!(!pad.is_active(false, false, true));
    }
}
