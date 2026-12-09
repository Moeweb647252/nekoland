use bevy_ecs::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ratio(u16);

impl Ratio {
    pub const ONE_THIRD: Self = Self(1);
    pub const ONE_HALF: Self = Self(2);
    pub const TWO_THIRDS: Self = Self(4);

    pub fn new(numerator: u16, denominator: u16) -> Option<Self> {
        if denominator == 0 || numerator > denominator {
            return None;
        }
        let gcd = gcd(numerator, denominator);
        match denominator / gcd {
            3 if numerator / gcd == 1 => Some(Self::ONE_THIRD),
            2 if numerator / gcd == 1 => Some(Self::ONE_HALF),
            3 if numerator / gcd == 2 => Some(Self::TWO_THIRDS),
            _ => None,
        }
    }

    pub fn fraction(self) -> f64 {
        match self {
            Self::ONE_THIRD => 1.0 / 3.0,
            Self::ONE_HALF => 1.0 / 2.0,
            Self::TWO_THIRDS => 2.0 / 3.0,
            _ => 1.0 / 2.0,
        }
    }

    pub fn ratio(self) -> (u16, u16) {
        match self {
            Self::ONE_THIRD => (1, 3),
            Self::ONE_HALF => (1, 2),
            Self::TWO_THIRDS => (2, 3),
            _ => (1, 2),
        }
    }
}

fn gcd(mut a: u16, mut b: u16) -> u16 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    First,
    Second,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    pub from: StageModeSummary,
    pub progress: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageModeSummary {
    pub kind: StageKind,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StageKind {
    #[default]
    Canvas,
    Single,
    Split,
    Overview,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentItem {
    Single(Entity),
    Split {
        first: Entity,
        second: Entity,
        ratio: Ratio,
    },
}

impl RecentItem {
    pub fn contains(&self, entity: Entity) -> bool {
        match self {
            Self::Single(window) => *window == entity,
            Self::Split { first, second, .. } => *first == entity || *second == entity,
        }
    }

    pub fn windows(&self) -> impl Iterator<Item = Entity> + '_ {
        let (first, second) = match self {
            Self::Single(window) => (Some(*window), None),
            Self::Split { first, second, .. } => (Some(*first), Some(*second)),
        };
        first.into_iter().chain(second)
    }

    pub fn candidate_count(&self) -> usize {
        match self {
            Self::Single(_) => 1,
            Self::Split { .. } => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StageMode {
    /// Free-floating desktop: every mapped window keeps its own canvas rectangle.
    #[default]
    Canvas,
    Single(Entity),
    Split {
        first: Entity,
        second: Entity,
        ratio: Ratio,
        focused: Side,
    },
    Overview {
        from: Box<StageMode>,
    },
}

impl StageMode {
    pub fn kind(&self) -> StageKind {
        match self {
            Self::Canvas => StageKind::Canvas,
            Self::Single(_) => StageKind::Single,
            Self::Split { .. } => StageKind::Split,
            Self::Overview { .. } => StageKind::Overview,
        }
    }

    pub fn windows(&self) -> Vec<Entity> {
        match self {
            Self::Canvas => Vec::new(),
            Self::Single(entity) => vec![*entity],
            Self::Split { first, second, .. } => vec![*first, *second],
            Self::Overview { from } => {
                let mut windows = from.windows();
                if let StageMode::Split { first, second, .. } = from.as_ref() {
                    windows = vec![*first, *second];
                }
                windows
            }
        }
    }

    pub fn focused(&self) -> Option<Entity> {
        match self {
            Self::Canvas | Self::Overview { .. } => None,
            Self::Single(entity) => Some(*entity),
            Self::Split {
                first,
                second,
                focused,
                ..
            } => Some(match focused {
                Side::First => *first,
                Side::Second => *second,
            }),
        }
    }

    pub fn summary(&self) -> StageModeSummary {
        StageModeSummary {
            kind: self.kind(),
            count: self.windows().len(),
        }
    }

    pub fn contains(&self, entity: Entity) -> bool {
        match self {
            Self::Canvas => false,
            Self::Single(window) => *window == entity,
            Self::Split { first, second, .. } => *first == entity || *second == entity,
            Self::Overview { from, .. } => from.contains(entity),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stage {
    pub mode: StageMode,
    pub recents: Vec<RecentItem>,
    pub transition: Option<Transition>,
}

impl Stage {
    pub fn new() -> Self {
        Self {
            mode: StageMode::Canvas,
            ..Self::default()
        }
    }

    pub fn activate_single(&mut self, entity: Entity) {
        self.promote_recent(entity);
        self.mode = StageMode::Single(entity);
    }

    /// Returns to the free-floating canvas. The window keeps its `CanvasRect`;
    /// callers decide whether the viewport should follow it.
    pub fn restore_floating(&mut self, entity: Entity) {
        self.focus_floating(entity);
    }

    /// Puts `entity` in `Single` only when it belongs to this output.
    pub fn maximize(&mut self, entity: Entity) -> bool {
        if !self.recents.iter().any(|item| item.contains(entity)) {
            return false;
        }
        self.activate_single(entity);
        true
    }

    /// Splits `entity` against the next MRU item on the side it is dragged to.
    /// `left` is the side of the dragged window. Returns the other window.
    pub fn snap(
        &mut self,
        entity: Entity,
        left: bool,
        area: crate::geometry::Rect,
        minimum: impl Fn(Entity) -> f64,
    ) -> Option<Entity> {
        if !self.recents.iter().any(|item| item.contains(entity)) {
            self.recents.insert(0, RecentItem::Single(entity));
        }
        let other = self.next_mru_window(entity)?;
        let first = if left { entity } else { other };
        let second = if left { other } else { entity };
        self.split(first, second, Ratio::ONE_HALF, area, minimum)
            .ok()?;
        if let StageMode::Split { focused, .. } = &mut self.mode {
            *focused = if left { Side::First } else { Side::Second };
        }
        Some(other)
    }

    pub fn snap_fits(
        &self,
        entity: Entity,
        left: bool,
        area: crate::geometry::Rect,
        minimum: impl Fn(Entity) -> f64,
    ) -> bool {
        let Some(other) = self.next_mru_window(entity) else {
            return false;
        };
        let ratio = Ratio::ONE_HALF;
        let vertical = area.height > area.width;
        let (first_rect, second_rect) = split_rects(area, ratio, vertical);
        let size = |rect: crate::geometry::Rect| {
            if vertical { rect.height } else { rect.width }
        };
        let required = |window| 320.0_f64.max(minimum(window));
        let (first, second) = if left {
            (entity, other)
        } else {
            (other, entity)
        };
        size(first_rect) >= required(first) && size(second_rect) >= required(second)
    }

    pub fn split_fits(
        first: Entity,
        second: Entity,
        area: crate::geometry::Rect,
        ratio: Ratio,
        minimum: impl Fn(Entity) -> f64,
    ) -> bool {
        let vertical = area.height > area.width;
        let (first_rect, second_rect) = split_rects(area, ratio, vertical);
        let size = |rect: crate::geometry::Rect| {
            if vertical { rect.height } else { rect.width }
        };
        let required = |window| 320.0_f64.max(minimum(window));
        size(first_rect) >= required(first) && size(second_rect) >= required(second)
    }

    pub fn focus_floating(&mut self, entity: Entity) {
        self.promote_recent(entity);
        self.mode = StageMode::Canvas;
    }

    pub fn enter_split(
        &mut self,
        first: Entity,
        second: Entity,
        ratio: Ratio,
        dragged_first: bool,
        area: crate::geometry::Rect,
        minimum: impl Fn(Entity) -> f64,
    ) -> Result<(), SplitError> {
        let focused = if dragged_first {
            Side::First
        } else {
            Side::Second
        };
        self.split_checked(first, second, ratio, area, minimum)?;
        if let StageMode::Split {
            focused: current, ..
        } = &mut self.mode
        {
            *current = focused;
        }
        Ok(())
    }

    pub fn focus_side(&mut self, side: Side) {
        if let StageMode::Split { focused, .. } = &mut self.mode {
            *focused = side;
        }
    }

    pub fn leave_split(&mut self, keep: Entity) {
        if !matches!(self.mode, StageMode::Split { .. }) {
            return;
        }
        if let Some(position) = self.recents.iter().position(|item| item.contains(keep))
            && let RecentItem::Split { first, second, .. } = self.recents.remove(position)
        {
            let other = if first == keep { second } else { first };
            self.recents.insert(position, RecentItem::Single(keep));
            self.recents.insert(position + 1, RecentItem::Single(other));
        }
        self.mode = StageMode::Single(keep);
    }

    pub fn set_split_ratio(&mut self, ratio: Ratio) {
        if let StageMode::Split { ratio: current, .. } = &mut self.mode {
            *current = ratio;
        }
    }

    pub fn overview_origin(&self) -> Option<&StageMode> {
        match &self.mode {
            StageMode::Overview { from, .. } => Some(from),
            _ => None,
        }
    }

    pub fn show_overview(&mut self) {
        if self.mode.kind() == StageKind::Overview {
            return;
        }
        self.mode = StageMode::Overview {
            from: Box::new(self.mode.clone()),
        };
    }

    pub fn split(
        &mut self,
        first: Entity,
        second: Entity,
        ratio: Ratio,
        area: crate::geometry::Rect,
        minimum: impl Fn(Entity) -> f64,
    ) -> Result<(), SplitError> {
        self.split_checked(first, second, ratio, area, minimum)
    }

    fn split_checked(
        &mut self,
        first: Entity,
        second: Entity,
        ratio: Ratio,
        area: crate::geometry::Rect,
        minimum: impl Fn(Entity) -> f64,
    ) -> Result<(), SplitError> {
        if first == second {
            return Err(SplitError::SameWindow);
        }
        if !Self::split_fits(first, second, area, ratio, minimum) {
            return Err(SplitError::TooSmall(320.0));
        }
        let first = self.take_recent(first);
        let second = self.take_recent(second);
        let split = RecentItem::Split {
            first,
            second,
            ratio,
        };
        self.recents.insert(0, split);
        self.mode = StageMode::Split {
            first,
            second,
            ratio,
            focused: Side::First,
        };
        Ok(())
    }

    /// MRU 里 `entity` 后面最近的一个窗口。
    pub fn next_mru_window(&self, entity: Entity) -> Option<Entity> {
        let position = self.recents.iter().position(|item| item.contains(entity))?;
        self.recents[position + 1..]
            .iter()
            .flat_map(RecentItem::windows)
            .find(|window| *window != entity)
    }

    fn take_recent(&mut self, entity: Entity) -> Entity {
        if let Some(position) = self.recents.iter().position(|item| item.contains(entity)) {
            return match self.recents.remove(position) {
                RecentItem::Single(window) => window,
                RecentItem::Split { first, second, .. } => {
                    let other = if first == entity { second } else { first };
                    self.recents.insert(position, RecentItem::Single(other));
                    entity
                }
            };
        }
        entity
    }

    /// Moves `entity` to the front of the MRU. If it was part of a split,
    /// restores the other member as a `Single` at the split's old position,
    /// so taking one window out never loses its partner from the history.
    fn promote_recent(&mut self, entity: Entity) {
        if let Some(position) = self.recents.iter().position(|item| item.contains(entity)) {
            match self.recents.remove(position) {
                RecentItem::Single(_) => {}
                RecentItem::Split { first, second, .. } => {
                    let other = if first == entity { second } else { first };
                    self.recents.insert(position, RecentItem::Single(other));
                }
            }
        }
        self.recents.insert(0, RecentItem::Single(entity));
    }

    pub fn previous_app(&mut self) {
        let Some(entity) = self.mode.focused() else {
            return;
        };
        let current_index = self.recents.iter().position(|item| item.contains(entity));
        let Some(index) = current_index else {
            return;
        };
        if self.recents.len() < 2 {
            return;
        }
        let next_index = (index + 1) % self.recents.len();
        let item = self.recents[next_index].clone();
        self.mode = match item {
            RecentItem::Single(window) => StageMode::Single(window),
            RecentItem::Split {
                first,
                second,
                ratio,
            } => StageMode::Split {
                first,
                second,
                ratio,
                focused: Side::Second,
            },
        };
    }

    pub fn remove(&mut self, entity: Entity) {
        let mut index = 0;
        while index < self.recents.len() {
            if !self.recents[index].contains(entity) {
                index += 1;
                continue;
            }
            match self.recents[index].clone() {
                RecentItem::Single(_) => {
                    self.recents.remove(index);
                }
                RecentItem::Split { first, second, .. } => {
                    let other = if first == entity { second } else { first };
                    self.recents[index] = RecentItem::Single(other);
                    index += 1;
                }
            }
        }
        let switched = match &self.mode {
            StageMode::Single(window) if *window == entity => Some(self.next_after_close()),
            StageMode::Split { first, second, .. } if *first == entity => {
                Some(StageMode::Single(*second))
            }
            StageMode::Split { first, second, .. } if *second == entity => {
                Some(StageMode::Single(*first))
            }
            StageMode::Overview { from, .. } if from.contains(entity) => {
                let underlying = (**from).clone();
                match underlying {
                    StageMode::Single(window) if window == entity => Some(self.next_after_close()),
                    StageMode::Split { first, second, .. } if first == entity => {
                        Some(StageMode::Single(second))
                    }
                    StageMode::Split { first, second, .. } if second == entity => {
                        Some(StageMode::Single(first))
                    }
                    other => Some(other),
                }
            }
            _ => None,
        };
        if let Some(switched) = switched {
            self.mode = switched;
        }
    }

    pub fn dismiss_overview_card(&mut self, entity: Entity) -> Vec<Entity> {
        let mut windows = Vec::new();
        if let StageMode::Overview { .. } = &self.mode
            && let Some(item) = self
                .recents
                .iter()
                .find(|item| item.contains(entity))
                .cloned()
        {
            windows.extend(item.windows());
        }
        for window in &windows {
            self.remove(*window);
        }
        if matches!(self.mode, StageMode::Overview { .. }) {
            self.mode = StageMode::Canvas;
        }
        windows
    }

    pub fn return_from_overview(&mut self) {
        if let StageMode::Overview { from, .. } = self.mode.clone() {
            self.mode = *from;
        }
    }

    pub fn switch_relative(&mut self, next: bool) {
        if self.recents.len() < 2 {
            return;
        }
        let index = self
            .mode
            .focused()
            .and_then(|current| self.recents.iter().position(|item| item.contains(current)))
            .unwrap_or(0);
        let len = self.recents.len();
        let target = if next {
            (index + 1) % len
        } else {
            (index + len - 1) % len
        };
        self.mode = match self.recents[target].clone() {
            RecentItem::Single(window) => StageMode::Single(window),
            RecentItem::Split {
                first,
                second,
                ratio,
            } => StageMode::Split {
                first,
                second,
                ratio,
                focused: Side::First,
            },
        };
    }

    pub fn recent_windows(&self) -> Vec<Entity> {
        self.recents.iter().flat_map(RecentItem::windows).collect()
    }

    pub fn switcher_candidate_count(&self) -> usize {
        self.recents.iter().map(RecentItem::candidate_count).sum()
    }

    pub fn select_recent(&mut self, index: usize) -> Option<Entity> {
        let candidates = self.switcher_candidate_count();
        if candidates == 0 {
            return None;
        }
        let target = index % candidates;
        let (item, side) = self
            .recents
            .iter()
            .scan(0, |offset, item| {
                let start = *offset;
                *offset += item.candidate_count();
                Some((start, item))
            })
            .find_map(|(start, item)| {
                let end = start + item.candidate_count();
                (target < end).then_some((item.clone(), target - start))
            })?;
        let focused = match item {
            RecentItem::Single(window) => {
                self.mode = StageMode::Single(window);
                window
            }
            RecentItem::Split {
                first,
                second,
                ratio,
            } => {
                let focused_side = if side == 0 { Side::First } else { Side::Second };
                self.mode = StageMode::Split {
                    first,
                    second,
                    ratio,
                    focused: focused_side,
                };
                if side == 0 { first } else { second }
            }
        };
        Some(focused)
    }

    fn next_after_close(&self) -> StageMode {
        match self.recents.first() {
            Some(RecentItem::Single(window)) => StageMode::Single(*window),
            Some(RecentItem::Split {
                first,
                second,
                ratio,
            }) => StageMode::Split {
                first: *first,
                second: *second,
                ratio: *ratio,
                focused: Side::First,
            },
            None => StageMode::Canvas,
        }
    }

    pub fn recents_after_removal(&self) -> &[RecentItem] {
        &self.recents
    }
}

#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum SplitError {
    #[error("cannot split a window with itself")]
    SameWindow,
    #[error("split would make a window smaller than {0} px")]
    TooSmall(f64),
}

pub fn split_rects(
    area: crate::geometry::Rect,
    ratio: Ratio,
    vertical: bool,
) -> (crate::geometry::Rect, crate::geometry::Rect) {
    const GAP: f64 = 12.0;
    if vertical {
        let first_height = (area.height * ratio.fraction()).floor();
        (
            crate::geometry::Rect::new(area.x, area.y, area.width, first_height),
            crate::geometry::Rect::new(
                area.x,
                area.y + first_height + GAP,
                area.width,
                area.height - first_height - GAP,
            ),
        )
    } else {
        let first_width = (area.width * ratio.fraction()).floor();
        (
            crate::geometry::Rect::new(area.x, area.y, first_width, area.height),
            crate::geometry::Rect::new(
                area.x + first_width + GAP,
                area.y,
                area.width - first_width - GAP,
                area.height,
            ),
        )
    }
}

pub fn divider_position(area: crate::geometry::Rect, ratio: Ratio, vertical: bool) -> f64 {
    if vertical {
        area.y + (area.height * ratio.fraction()).floor()
    } else {
        area.x + (area.width * ratio.fraction()).floor()
    }
}

pub fn divider_hit(
    area: crate::geometry::Rect,
    ratio: Ratio,
    vertical: bool,
    point: crate::geometry::Point,
) -> bool {
    const HALF_TOUCH_TARGET: f64 = 12.0;
    if !area.contains(point) {
        return false;
    }
    let position = divider_position(area, ratio, vertical);
    if vertical {
        (point.y - position).abs() <= HALF_TOUCH_TARGET
    } else {
        (point.x - position).abs() <= HALF_TOUCH_TARGET
    }
}

pub fn nearest_ratio(area: crate::geometry::Rect, position: f64, vertical: bool) -> Ratio {
    let (start, length) = if vertical {
        (area.y, area.height)
    } else {
        (area.x, area.width)
    };
    let fraction = if length <= f64::EPSILON {
        0.5
    } else {
        ((position - start) / length).clamp(0.0, 1.0)
    };
    [Ratio::ONE_THIRD, Ratio::ONE_HALF, Ratio::TWO_THIRDS]
        .into_iter()
        .min_by(|a, b| {
            (a.fraction() - fraction)
                .abs()
                .total_cmp(&(b.fraction() - fraction).abs())
        })
        .unwrap_or(Ratio::ONE_HALF)
}

pub fn leaves_split(area: crate::geometry::Rect, position: f64, vertical: bool) -> Option<Side> {
    let (start, length) = if vertical {
        (area.y, area.height)
    } else {
        (area.x, area.width)
    };
    let edge = length * 0.15;
    if position <= start + edge {
        Some(Side::Second)
    } else if position >= start + length - edge {
        Some(Side::First)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::world::World;

    fn entity(world: &mut bevy_ecs::world::World) -> Entity {
        world.spawn_empty().id()
    }

    fn fit_area() -> crate::geometry::Rect {
        crate::geometry::Rect::new(0.0, 0.0, 1000.0, 600.0)
    }

    #[test]
    fn new_window_becomes_single_and_top_of_mru() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        assert_eq!(stage.mode, StageMode::Single(b));
        assert_eq!(
            stage.recents,
            vec![RecentItem::Single(b), RecentItem::Single(a)]
        );
    }

    #[test]
    fn split_candidates_are_indexed_by_window_not_by_recent_group() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        stage
            .split(a, b, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();
        assert_eq!(stage.switcher_candidate_count(), 3);
        assert!(matches!(
            stage.recents.first(),
            Some(RecentItem::Split { first, second, .. }) if *first == a && *second == b
        ));
        assert_eq!(stage.select_recent(1), Some(b));
        assert!(matches!(
            stage.mode,
            StageMode::Split {
                focused: Side::Second,
                ..
            }
        ));
        assert_eq!(stage.select_recent(2), Some(c));
        assert_eq!(stage.mode, StageMode::Single(c));
    }

    #[test]
    fn maximize_restore_and_snap_are_stage_transitions() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        assert!(stage.maximize(a));
        assert_eq!(stage.mode, StageMode::Single(a));
        stage.restore_floating(a);
        assert_eq!(stage.mode, StageMode::Canvas);
        assert_eq!(stage.recents.first(), Some(&RecentItem::Single(a)));

        assert_eq!(stage.snap(a, true, fit_area(), |_| 0.0), Some(c));
        assert!(matches!(
            stage.mode,
            StageMode::Split {
                first,
                second,
                focused: Side::First,
                ..
            } if first == a && second == c
        ));
        stage.focus_floating(b);
        assert_eq!(stage.snap(b, false, fit_area(), |_| 0.0), Some(a));
    }

    #[test]
    fn snap_uses_the_next_window_in_mru_order() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        assert_eq!(stage.next_mru_window(c), Some(b));
        assert_eq!(stage.next_mru_window(b), Some(a));
        assert_eq!(stage.snap(c, true, fit_area(), |_| 0.0), Some(b));
        assert!(matches!(
            stage.mode,
            StageMode::Split {
                first,
                second,
                focused: Side::First,
                ..
            } if first == c && second == b
        ));
    }

    #[test]
    fn snap_rejects_a_window_whose_minimum_exceeds_half() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        let area = crate::geometry::Rect::new(0.0, 0.0, 640.0, 480.0);
        assert!(!stage.snap_fits(a, true, area, |window| {
            if window == b { 400.0 } else { 0.0 }
        }));
        assert_eq!(
            stage.snap(a, true, area, |window| {
                if window == b { 400.0 } else { 0.0 }
            }),
            None
        );
        assert_eq!(stage.mode, StageMode::Single(b));
        assert_eq!(
            stage.recents,
            vec![RecentItem::Single(b), RecentItem::Single(a)]
        );
    }

    #[test]
    fn closing_falls_back_to_next_mru_or_canvas() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.remove(b);
        assert_eq!(stage.mode, StageMode::Single(a));
        stage.remove(a);
        assert_eq!(stage.mode, StageMode::Canvas);
        assert!(stage.recents.is_empty());
    }

    #[test]
    fn split_closure_promotes_the_other_window() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let mut stage = Stage::new();
        stage.mode = StageMode::Split {
            first: a,
            second: b,
            ratio: Ratio::ONE_HALF,
            focused: Side::Second,
        };
        stage.remove(b);
        assert_eq!(stage.mode, StageMode::Single(a));
    }

    #[test]
    fn closing_a_split_member_keeps_the_other_member_in_mru() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        stage
            .split(a, b, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();

        stage.remove(b);
        assert_eq!(stage.mode, StageMode::Single(a));
        assert_eq!(
            stage.recents,
            vec![RecentItem::Single(a), RecentItem::Single(c)],
            "closing one split member must promote the survivor, not erase it from MRU"
        );

        stage.remove(a);
        assert_eq!(stage.mode, StageMode::Single(c));
    }

    #[test]
    fn splitting_an_existing_split_keeps_its_partner_in_mru() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        stage
            .split(a, b, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();

        stage
            .split(a, c, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();
        assert!(matches!(
            stage.mode,
            StageMode::Split {
                first,
                second,
                focused: Side::First,
                ..
            } if first == a && second == c
        ));
        assert_eq!(
            stage.recents,
            vec![
                RecentItem::Split {
                    first: a,
                    second: c,
                    ratio: Ratio::ONE_HALF,
                },
                RecentItem::Single(b),
            ],
            "taking a member out of a previous split must restore the previous partner"
        );
    }

    #[test]
    fn activating_a_split_member_splits_it_out_without_losing_the_partner() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        stage
            .split(a, b, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();

        stage.activate_single(a);
        assert_eq!(stage.mode, StageMode::Single(a));
        assert_eq!(
            stage.recents,
            vec![
                RecentItem::Single(a),
                RecentItem::Single(b),
                RecentItem::Single(c),
            ]
        );
        stage.activate_single(b);
        assert_eq!(stage.mode, StageMode::Single(b));
        assert_eq!(
            stage.recents,
            vec![
                RecentItem::Single(b),
                RecentItem::Single(a),
                RecentItem::Single(c),
            ]
        );
    }

    #[test]
    fn overview_remembers_origin() {
        let mut world = World::new();
        let a = entity(&mut world);
        let mut stage = Stage::new();
        stage.mode = StageMode::Single(a);
        stage.show_overview();
        assert_eq!(stage.mode.kind(), StageKind::Overview);
        assert!(matches!(stage.mode, StageMode::Overview { .. }));
    }

    #[test]
    fn ratio_is_restricted_to_thirds() {
        assert_eq!(Ratio::new(1, 3), Some(Ratio::ONE_THIRD));
        assert_eq!(Ratio::new(2, 6), Some(Ratio::ONE_THIRD));
        assert_eq!(Ratio::new(1, 4), None);
        assert_eq!(Ratio::ONE_HALF.fraction(), 0.5);
    }

    #[test]
    fn split_layout_uses_ratio_and_gap() {
        let area = crate::geometry::Rect::new(0.0, 0.0, 900.0, 500.0);
        let (left, right) = split_rects(area, Ratio::ONE_THIRD, false);
        assert_eq!(left.width, 300.0);
        assert_eq!(right.x, 312.0);
        assert_eq!(right.width, 588.0);
    }

    #[test]
    fn divider_snaps_to_supported_ratios() {
        let area = crate::geometry::Rect::new(0.0, 0.0, 1200.0, 800.0);
        assert_eq!(nearest_ratio(area, 390.0, false), Ratio::ONE_THIRD);
        assert_eq!(nearest_ratio(area, 610.0, false), Ratio::ONE_HALF);
        assert_eq!(nearest_ratio(area, 810.0, false), Ratio::TWO_THIRDS);
        assert!(divider_hit(
            area,
            Ratio::ONE_HALF,
            false,
            crate::geometry::Point::new(606.0, 400.0)
        ));
        assert!(!divider_hit(
            area,
            Ratio::ONE_HALF,
            false,
            crate::geometry::Point::new(630.0, 400.0)
        ));
        assert_eq!(leaves_split(area, 100.0, false), Some(Side::Second));
        assert_eq!(leaves_split(area, 1100.0, false), Some(Side::First));
    }

    #[test]
    fn split_layout_is_vertical_when_needed() {
        let area = crate::geometry::Rect::new(0.0, 0.0, 500.0, 900.0);
        let (top, bottom) = split_rects(area, Ratio::TWO_THIRDS, true);
        assert_eq!(top.height, 600.0);
        assert_eq!(bottom.y, 612.0);
        assert_eq!(bottom.height, 288.0);
    }

    #[test]
    fn overview_card_close_removes_both_split_windows() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let mut stage = Stage::new();
        stage
            .split(a, b, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();
        stage.show_overview();
        let closed = stage.dismiss_overview_card(a);
        assert_eq!(closed, vec![a, b]);
        assert_eq!(stage.mode, StageMode::Canvas);
        assert!(stage.recents.is_empty());
    }

    #[test]
    fn leaving_split_restores_both_single_entries() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(c);
        stage
            .split(a, b, Ratio::ONE_HALF, fit_area(), |_| 0.0)
            .unwrap();
        stage.leave_split(a);
        assert_eq!(stage.mode, StageMode::Single(a));
        assert_eq!(
            stage.recents,
            vec![
                RecentItem::Single(a),
                RecentItem::Single(b),
                RecentItem::Single(c),
            ]
        );
    }

    #[test]
    fn overview_returns_to_previous_mode() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let mut stage = Stage::new();
        stage
            .split(a, b, Ratio::TWO_THIRDS, fit_area(), |_| 0.0)
            .unwrap();
        stage.show_overview();
        stage.return_from_overview();
        assert!(matches!(
            stage.mode,
            StageMode::Split {
                first,
                second,
                ratio: Ratio::TWO_THIRDS,
                ..
            } if first == a && second == b
        ));
    }

    #[test]
    fn relative_switching_walks_mru() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        stage.switch_relative(true);
        assert_eq!(stage.mode, StageMode::Single(b));
        stage.switch_relative(true);
        assert_eq!(stage.mode, StageMode::Single(a));
    }

    #[test]
    fn relative_switching_wraps_mru() {
        let mut world = World::new();
        let a = entity(&mut world);
        let b = entity(&mut world);
        let c = entity(&mut world);
        let mut stage = Stage::new();
        stage.activate_single(a);
        stage.activate_single(b);
        stage.activate_single(c);
        stage.switch_relative(true);
        assert_eq!(stage.mode, StageMode::Single(b));
        stage.switch_relative(true);
        assert_eq!(stage.mode, StageMode::Single(a));
        stage.switch_relative(true);
        assert_eq!(stage.mode, StageMode::Single(c));
    }
}
