//! Pure gesture recognisers (05 §4, 02 R-ECS-10). They never touch the World.

use std::time::Duration;

use crate::{
    geometry::{Point, Rect, Size},
    stage::{Side, StageMode},
};

use super::{GestureSource, Gestures, OwnedTouch, WindowDrag, WindowDragKind};

/// Touchpad tap detection: a short, nearly stationary one-finger contact on
/// the canvas becomes a pointer click.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadTap {
    slot: crate::gesture::TouchSlot,
    start: Point,
    last: Point,
    started: Duration,
    moved: bool,
}

impl TouchpadTap {
    pub fn begin(slot: crate::gesture::TouchSlot, pos: Point, time: Duration) -> Self {
        Self {
            slot,
            start: pos,
            last: pos,
            started: time,
            moved: false,
        }
    }

    pub fn slot(&self) -> crate::gesture::TouchSlot {
        self.slot
    }

    pub fn update(&mut self, pos: Point, _now: Duration) -> Option<(f64, f64)> {
        let total = ((pos.x - self.start.x).powi(2) + (pos.y - self.start.y).powi(2)).sqrt();
        if total > 8.0 {
            self.moved = true;
        }
        let delta = (pos.x - self.last.x, pos.y - self.last.y);
        self.last = pos;
        self.moved.then_some(delta)
    }

    pub fn finish(self, now: Duration) -> TouchpadTapEnd {
        let elapsed = now.saturating_sub(self.started);
        if !self.moved && elapsed <= Duration::from_millis(450) {
            TouchpadTapEnd::Click
        } else if self.moved {
            TouchpadTapEnd::Moved
        } else {
            TouchpadTapEnd::Hold
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchpadTapEnd {
    Click,
    Moved,
    Hold,
}

/// Three-finger canvas pan. Computes the centroid delta so the viewport moves
/// with the fingers, independent of which slot moves.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasPanRecognizer {
    slots: Vec<crate::gesture::TouchSlot>,
    last: Point,
}

impl CanvasPanRecognizer {
    pub fn begin(slots: Vec<crate::gesture::TouchSlot>, positions: &[Point]) -> Self {
        Self {
            slots,
            last: centroid(positions).unwrap_or(Point::ZERO),
        }
    }

    pub fn slots(&self) -> &[crate::gesture::TouchSlot] {
        &self.slots
    }

    pub fn update(&mut self, positions: &[Point]) -> Option<Point> {
        let current = centroid(positions)?;
        let delta = Point::new(current.x - self.last.x, current.y - self.last.y);
        self.last = current;
        (delta.x.abs() > 0.01 || delta.y.abs() > 0.01).then_some(delta)
    }

    pub fn release(&mut self, slot: crate::gesture::TouchSlot) -> bool {
        self.slots.retain(|entry| *entry != slot);
        self.slots.is_empty()
    }
}

fn centroid(positions: &[Point]) -> Option<Point> {
    if positions.is_empty() {
        return None;
    }
    let mut sum = Point::ZERO;
    for position in positions {
        sum.x += position.x;
        sum.y += position.y;
    }
    Some(Point::new(
        sum.x / positions.len() as f64,
        sum.y / positions.len() as f64,
    ))
}

/// Title-bar drag / edge-resize recogniser. Thresholds live here; the system
/// supplies the current window rectangle and stage when a drag begins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowDragRecognizer {
    pub window: bevy_ecs::prelude::Entity,
    pub start: Point,
    pub origin: Rect,
    pub kind: WindowDragKind,
    pub output: bevy_ecs::prelude::Entity,
    pub source: GestureSource,
}

impl WindowDragRecognizer {
    pub fn begin(drag: WindowDrag) -> Self {
        Self {
            window: drag.window,
            start: drag.start,
            origin: drag.origin,
            kind: drag.kind,
            output: drag.output,
            source: drag.source,
        }
    }

    pub fn update(&mut self, point: Point) -> DragUpdate {
        let delta = Point::new(point.x - self.start.x, point.y - self.start.y);
        let mut rect = self.origin;
        use WindowDragKind::*;
        if matches!(
            self.kind,
            Move | ResizeLeft | ResizeTopLeft | ResizeBottomLeft
        ) {
            rect.x += delta.x;
        }
        if matches!(self.kind, Move | ResizeTop | ResizeTopLeft | ResizeTopRight) {
            rect.y += delta.y;
        }
        if matches!(self.kind, ResizeLeft | ResizeTopLeft | ResizeBottomLeft) {
            rect.width -= delta.x;
        }
        if matches!(self.kind, ResizeRight | ResizeTopRight | ResizeBottomRight) {
            rect.width += delta.x;
        }
        if matches!(self.kind, ResizeTop | ResizeTopLeft | ResizeTopRight) {
            rect.height -= delta.y;
        }
        if matches!(
            self.kind,
            ResizeBottom | ResizeBottomLeft | ResizeBottomRight
        ) {
            rect.height += delta.y;
        }
        const MIN_WIDTH: f64 = 240.0;
        const MIN_HEIGHT: f64 = 160.0;
        if rect.width < MIN_WIDTH {
            if matches!(self.kind, ResizeLeft | ResizeTopLeft | ResizeBottomLeft) {
                rect.x -= MIN_WIDTH - rect.width;
            }
            rect.width = MIN_WIDTH;
        }
        if rect.height < MIN_HEIGHT {
            if matches!(self.kind, ResizeTop | ResizeTopLeft | ResizeTopRight) {
                rect.y -= MIN_HEIGHT - rect.height;
            }
            rect.height = MIN_HEIGHT;
        }
        DragUpdate {
            rect,
            delta,
            moved: true,
            distance: (delta.x * delta.x + delta.y * delta.y).sqrt(),
        }
    }

    pub fn finish(&self, point: Point) -> DragFinish {
        let dx = point.x - self.start.x;
        let dy = point.y - self.start.y;
        DragFinish {
            delta: Point::new(dx, dy),
            distance: (dx * dx + dy * dy).sqrt(),
            end: point,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragUpdate {
    pub rect: Rect,
    pub delta: Point,
    pub moved: bool,
    pub distance: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragFinish {
    pub delta: Point,
    pub distance: f64,
    pub end: Point,
}

/// Double-click on a title bar: same window, within 300 ms and 16 px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleClick {
    pub window: bevy_ecs::prelude::Entity,
    pub at: Point,
    pub time: Duration,
}

pub fn is_double_click(
    previous: Option<TitleClick>,
    window: bevy_ecs::prelude::Entity,
    at: Point,
    now: Duration,
) -> bool {
    previous.is_some_and(|click| {
        click.window == window
            && now.saturating_sub(click.time) <= Duration::from_millis(300)
            && (click.at.x - at.x).abs() < 16.0
            && (click.at.y - at.y).abs() < 16.0
    })
}

/// Split-side calculation from the final pointer position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropSide {
    Left,
    Right,
    Top,
}

pub fn drop_side(area: Rect, end: Point) -> Option<DropSide> {
    const EDGE: f64 = 24.0;
    if end.x <= area.x + EDGE {
        Some(DropSide::Left)
    } else if end.x >= area.x + area.width - EDGE {
        Some(DropSide::Right)
    } else if end.y <= area.y + EDGE {
        Some(DropSide::Top)
    } else {
        None
    }
}

pub fn title_bar_hit(
    rect: Rect,
    metrics: crate::ui::UiMetrics,
    point: Point,
    fullscreen: bool,
) -> Option<WindowDragKind> {
    let local = Point::new(point.x - rect.x, point.y - rect.y);
    let title_height = metrics.title_bar_height as f64;
    let resize_edge = metrics.resize_edge as f64;
    let in_title = local.x >= 0.0
        && local.x < rect.width - 48.0
        && local.y >= -title_height
        && local.y <= title_height;
    let in_resize = local.x >= -resize_edge
        && local.x <= rect.width + resize_edge
        && local.y >= -resize_edge
        && local.y <= rect.height + resize_edge;
    if !fullscreen && in_title {
        Some(WindowDragKind::Move)
    } else if !fullscreen && in_resize {
        let left = local.x <= resize_edge;
        let right = local.x >= rect.width - resize_edge;
        let top = local.y <= resize_edge;
        let bottom = local.y >= rect.height - resize_edge;
        Some(if top && left {
            WindowDragKind::ResizeTopLeft
        } else if top && right {
            WindowDragKind::ResizeTopRight
        } else if bottom && left {
            WindowDragKind::ResizeBottomLeft
        } else if bottom && right {
            WindowDragKind::ResizeBottomRight
        } else if left {
            WindowDragKind::ResizeLeft
        } else if right {
            WindowDragKind::ResizeRight
        } else if top {
            WindowDragKind::ResizeTop
        } else {
            WindowDragKind::ResizeBottom
        })
    } else {
        None
    }
}

/// Split-divider grab. Only active while the stage is `Split`.
pub fn divider_begin(mode: &StageMode, area: Rect, point: Point) -> Option<DividerGrab> {
    let StageMode::Split { ratio, .. } = mode else {
        return None;
    };
    let vertical = area.height > area.width;
    crate::stage::divider_hit(area, *ratio, vertical, point).then_some(DividerGrab {
        vertical,
        position: point,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DividerGrab {
    pub vertical: bool,
    pub position: Point,
}

impl DividerGrab {
    pub fn update(&mut self, point: Point) {
        self.position = point;
    }

    pub fn finish(self, area: Rect) -> DividerResult {
        let position = if self.vertical {
            self.position.y
        } else {
            self.position.x
        };
        if let Some(side) = crate::stage::leaves_split(area, position, self.vertical) {
            DividerResult::Leave(side)
        } else {
            DividerResult::Ratio(crate::stage::nearest_ratio(area, position, self.vertical))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DividerResult {
    Leave(Side),
    Ratio(crate::stage::Ratio),
}

/// Edge-swipe start detection: which screen edge owns a fresh one-finger touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Bottom,
    Top,
    Right,
}

pub fn edge_at(
    display: Size,
    config: &nekoland_config::GesturesConfig,
    point: Point,
) -> Option<EdgeKind> {
    if point.y >= display.height - config.bottom_edge as f64 {
        Some(EdgeKind::Bottom)
    } else if point.x >= display.width - config.right_edge as f64 {
        Some(EdgeKind::Right)
    } else if point.y < config.top_edge as f64 {
        Some(EdgeKind::Top)
    } else {
        None
    }
}

/// Multi-finger classification: 3 fingers pan, 4+ fingers swipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiKind {
    Pan,
    Swipe,
}

pub fn multi_kind(fingers: usize) -> Option<MultiKind> {
    match fingers {
        3 => Some(MultiKind::Pan),
        4.. => Some(MultiKind::Swipe),
        _ => None,
    }
}

/// Contact bookkeeping shared by the recognisers: keeps positions and removes
/// released slots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contacts {
    entries: Vec<(crate::gesture::TouchSlot, Point)>,
}

impl Contacts {
    pub fn down(&mut self, touch: &OwnedTouch) {
        self.entries.retain(|(slot, _)| *slot != touch.slot);
        self.entries.push((touch.slot, touch.pos));
    }

    pub fn motion(&mut self, touch: &OwnedTouch) {
        if let Some((_, pos)) = self
            .entries
            .iter_mut()
            .find(|(slot, _)| *slot == touch.slot)
        {
            *pos = touch.pos;
        }
    }

    pub fn up(&mut self, slot: crate::gesture::TouchSlot) {
        self.entries.retain(|(entry, _)| *entry != slot);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn positions(&self) -> Vec<Point> {
        self.entries.iter().map(|(_, pos)| *pos).collect()
    }

    pub fn slots(&self) -> Vec<crate::gesture::TouchSlot> {
        self.entries.iter().map(|(slot, _)| *slot).collect()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// The mutable state that `Gestures` owns for the recognition steps.
pub fn has_active_gesture(gestures: &Gestures) -> bool {
    gestures.window_drag.is_some()
        || gestures.divider.is_some()
        || gestures.bottom.is_some()
        || gestures.top.is_some()
        || gestures.right.is_some()
        || gestures.swipe.is_some()
        || gestures.canvas.is_some()
}
