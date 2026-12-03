use bevy_ecs::prelude::*;

use crate::{
    components::{
        CanvasRect, CanvasViewport, ClientSize, FloatingWindow, LayoutRect, OnOutput, OutputMode,
        ParentWindow, SizeHints, Stacking, TargetRect, TargetStates, ThumbnailRect, Unmapped,
        Window, WorkArea,
    },
    geometry::Rect,
    stage::{RecentItem, StageMode, focused_window},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutCause {
    Map,
    OutputChange,
}

/// Flowing canvas policy: the active window keeps its canvas-backed rectangle.
pub fn layout_single(world: &mut World) {
    if let Some(mut stats) = world.get_resource_mut::<crate::ops::LayoutStats>() {
        stats.last_updates = stats.last_updates.saturating_add(1);
        stats.max_updates = stats.max_updates.max(stats.last_updates);
    }
    let outputs: Vec<(Entity, Rect, Rect)> = world
        .query::<(Entity, &WorkArea, &OutputMode)>()
        .iter(world)
        .map(|(entity, area, mode)| {
            let size = mode.logical_size();
            (entity, area.0, Rect::new(0.0, 0.0, size.width, size.height))
        })
        .collect();

    let mut stage_map: Vec<(Entity, StageMode)> = Vec::new();
    for (output, _, _) in &outputs {
        if let Some(stage) = world.get::<crate::components::OutputStage>(*output) {
            stage_map.push((*output, stage.0.mode.clone()));
        }
    }

    let viewports: Vec<(Entity, CanvasViewport)> = world
        .query::<(Entity, &CanvasViewport)>()
        .iter(world)
        .map(|(entity, viewport)| (entity, *viewport))
        .collect();

    for (output, area, full) in outputs {
        let Some((_, mode)) = stage_map.iter().find(|(entity, _)| *entity == output) else {
            continue;
        };
        let viewport = viewports
            .iter()
            .find(|(entity, _)| *entity == output)
            .map(|(_, viewport)| *viewport)
            .unwrap_or_default();
        match mode {
            StageMode::Canvas => {
                let mut windows = world
                    .query_filtered::<(Entity, Option<&Stacking>), (
                        With<Window>,
                        With<OnOutput>,
                        Without<Unmapped>,
                    )>();
                let mut candidates: Vec<(Entity, u32)> = windows
                    .iter(world)
                    .filter(|(window, _)| {
                        world
                            .get::<OnOutput>(*window)
                            .is_some_and(|on| on.0 == output)
                    })
                    .map(|(window, stacking)| (window, stacking.map_or(0, |stack| stack.0)))
                    .collect();
                candidates.sort_by_key(|(window, stack)| (*stack, *window));
                let count = candidates.len();
                for (index, (window, _)) in candidates.into_iter().enumerate() {
                    let canvas =
                        if let Some(canvas) = world.get::<CanvasRect>(window).map(|rect| rect.0) {
                            canvas
                        } else {
                            let size = canvas_window_size(area, world, window);
                            let cascade = index as f64 * 28.0;
                            let canvas = Rect::new(
                                viewport.x + area.x + (area.width - size.width) * 0.5 + cascade
                                    - (count.saturating_sub(1)) as f64 * 14.0,
                                viewport.y + area.y + (area.height - size.height) * 0.5 + cascade
                                    - (count.saturating_sub(1)) as f64 * 14.0,
                                size.width,
                                size.height,
                            );
                            world
                                .entity_mut(window)
                                .insert((CanvasRect(canvas), FloatingWindow));
                            canvas
                        };
                    let fullscreen = world
                        .get::<TargetStates>(window)
                        .is_some_and(|states| states.fullscreen);
                    if fullscreen {
                        apply_target(world, window, full);
                    } else {
                        apply_target(
                            world,
                            window,
                            Rect::new(
                                canvas.x - viewport.x,
                                canvas.y - viewport.y,
                                canvas.width,
                                canvas.height,
                            ),
                        );
                    }
                }
            }
            StageMode::Single(window) => {
                if world.get::<Unmapped>(*window).is_none() {
                    let fullscreen = world
                        .get::<TargetStates>(*window)
                        .is_some_and(|states| states.fullscreen);
                    apply_target(world, *window, if fullscreen { full } else { area });
                }
            }
            StageMode::Split {
                first,
                second,
                ratio,
                ..
            } => {
                let vertical = area.height > area.width;
                let (first_rect, second_rect) = crate::stage::split_rects(area, *ratio, vertical);
                apply_target(world, *first, first_rect);
                apply_target(world, *second, second_rect);
            }
            StageMode::Overview { .. } => {
                let mut windows = world
                    .query_filtered::<Entity, (With<Window>, With<OnOutput>, Without<Unmapped>)>();
                let candidates: Vec<Entity> = windows.iter(world).collect();
                for window in candidates {
                    if world
                        .get::<OnOutput>(window)
                        .is_some_and(|on| on.0 == output)
                    {
                        apply_canvas_target(world, window, viewport);
                    }
                }
            }
        }
    }

    layout_child_windows(world);
}

pub fn layout_stage(world: &mut World) {
    layout_single(world);
}

/// Pure window-list tiling. Every recent item gets a card; split pairs keep
/// both windows side by side inside the same card. The order is the MRU order
/// carried by `RecentItem`, which makes the result deterministic for tests.
pub fn overview_thumbnail_rects(area: Rect, recents: &[RecentItem]) -> Vec<(Entity, Rect)> {
    const GAP: f64 = 24.0;
    const SPLIT_GAP: f64 = 6.0;
    let groups: Vec<&RecentItem> = recents.iter().collect();
    if groups.is_empty() || area.width <= 1.0 || area.height <= 1.0 {
        return Vec::new();
    }
    let count = groups.len();
    let mut best: Option<(f64, f64, usize, usize, f64, f64)> = None;
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let cell_width = (area.width - GAP * columns.saturating_sub(1) as f64) / columns as f64;
        let cell_height = (area.height - GAP * rows.saturating_sub(1) as f64) / rows as f64;
        if cell_width <= 1.0 || cell_height <= 1.0 {
            continue;
        }
        let ratio = cell_width / cell_height;
        let distortion = (ratio / 1.55).max(1.55 / ratio);
        let score = distortion - cell_width * cell_height * 1e-9;
        if best.is_none_or(|(current, ..)| score < current) {
            best = Some((score, GAP, columns, rows, cell_width, cell_height));
        }
    }
    let Some((_, gap, columns, rows, cell_width, cell_height)) = best else {
        return Vec::new();
    };
    let grid_width = columns as f64 * cell_width + (columns - 1) as f64 * gap;
    let grid_height = rows as f64 * cell_height + (rows - 1) as f64 * gap;
    let left = area.x + (area.width - grid_width) * 0.5;
    let top = area.y + (area.height - grid_height) * 0.5;
    let mut result = Vec::new();
    const TITLE_SPACE: f64 = 30.0;
    for (index, item) in groups.into_iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let card = Rect::new(
            left + column as f64 * (cell_width + gap),
            top + row as f64 * (cell_height + gap),
            cell_width,
            (cell_height - TITLE_SPACE).max(1.0),
        );
        match item {
            RecentItem::Single(window) => result.push((*window, card)),
            RecentItem::Split {
                first,
                second,
                ratio,
            } => {
                let first_width = ((card.width - SPLIT_GAP) * ratio.fraction()).max(1.0);
                result.push((*first, Rect::new(card.x, card.y, first_width, card.height)));
                result.push((
                    *second,
                    Rect::new(
                        card.x + first_width + SPLIT_GAP,
                        card.y,
                        (card.width - first_width - SPLIT_GAP).max(1.0),
                        card.height,
                    ),
                ));
            }
        }
    }
    result
}

pub fn layout_thumbnails(world: &mut World) {
    let outputs: Vec<Entity> = world
        .query_filtered::<Entity, With<crate::components::OutputStage>>()
        .iter(world)
        .collect();
    for output in outputs {
        let Some(mode) = world
            .get::<crate::components::OutputStage>(output)
            .map(|stage| stage.0.mode.clone())
        else {
            continue;
        };
        let visible: Vec<Entity> = world
            .query_filtered::<Entity, (With<Window>, With<OnOutput>, Without<Unmapped>)>()
            .iter(world)
            .filter(|entity| {
                world
                    .get::<OnOutput>(*entity)
                    .is_some_and(|on| on.0 == output)
            })
            .collect();
        let StageMode::Overview { .. } = mode else {
            for window in visible {
                if let Ok(mut entity) = world.get_entity_mut(window) {
                    entity.remove::<ThumbnailRect>();
                }
            }
            continue;
        };
        let recents = world
            .get::<crate::components::OutputStage>(output)
            .map(|stage| {
                stage
                    .0
                    .recents
                    .iter()
                    .filter_map(|item| match item {
                        RecentItem::Single(window) if visible.contains(window) => {
                            Some(RecentItem::Single(*window))
                        }
                        RecentItem::Split {
                            first,
                            second,
                            ratio,
                        } if visible.contains(first) || visible.contains(second) => {
                            Some(RecentItem::Split {
                                first: *first,
                                second: *second,
                                ratio: *ratio,
                            })
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let logical = world
            .get::<OutputMode>(output)
            .map(|mode| mode.logical_size())
            .unwrap_or_default();
        let title = world
            .get_resource::<crate::ShellConfig>()
            .map(|config| {
                crate::ui::UiMetrics::of(crate::ui::Density::resolve(&config.0, true, true))
                    .bar_height as f64
            })
            .unwrap_or(36.0);
        let area = Rect::new(
            32.0,
            title + 24.0,
            (logical.width - 64.0).max(1.0),
            (logical.height - title - 48.0).max(1.0),
        );
        let rects = overview_thumbnail_rects(area, &recents);
        for window in &visible {
            if let Ok(mut entity) = world.get_entity_mut(*window) {
                entity.remove::<ThumbnailRect>();
            }
        }
        for (window, rect) in rects {
            if let Ok(mut entity) = world.get_entity_mut(window) {
                entity.insert(ThumbnailRect(rect));
            }
        }
    }
}

fn apply_target(world: &mut World, window: Entity, rect: Rect) {
    if world.get_entity(window).is_err() {
        return;
    }
    if world.get::<Unmapped>(window).is_some() {
        return;
    }
    let changed = world
        .get::<TargetRect>(window)
        .is_none_or(|current| current.0 != rect);
    if changed {
        world.entity_mut(window).insert(TargetRect(rect));
    }
}

fn canvas_window_size(area: Rect, world: &World, window: Entity) -> crate::geometry::Size {
    let mut width = (area.width * 0.72).min((area.width - 48.0).max(320.0));
    let mut height = (area.height * 0.62).min((area.height - 48.0).max(240.0));
    if let Some(hints) = world.get::<SizeHints>(window) {
        if hints.min.width > 0.0 {
            width = width.max(hints.min.width);
        }
        if hints.min.height > 0.0 {
            height = height.max(hints.min.height);
        }
        if hints.max.width > 0.0 {
            width = width.min(hints.max.width);
        }
        if hints.max.height > 0.0 {
            height = height.min(hints.max.height);
        }
    }
    if let Some(client) = world.get::<ClientSize>(window) {
        if client.0.width > 0.0 {
            width = client.0.width;
        }
        if client.0.height > 0.0 {
            let output = world.get::<OnOutput>(window).map(|on| on.0);
            let touchscreen = output.is_some_and(|output| {
                world
                    .get_resource::<crate::components::InputDevices>()
                    .is_some_and(|devices| {
                        devices
                            .touchscreens
                            .values()
                            .any(|mapped| *mapped == output)
                    })
            });
            let title = world
                .get_resource::<crate::ShellConfig>()
                .map(|config| {
                    let density = crate::ui::Density::resolve(&config.0, touchscreen, false);
                    crate::ui::UiMetrics::of(density).title_bar_height as f64
                })
                .unwrap_or(36.0);
            height = client.0.height + title;
        }
    }
    crate::geometry::Size::new(width.max(1.0), height.max(1.0))
}

fn apply_canvas_target(world: &mut World, window: Entity, viewport: CanvasViewport) {
    let Some(canvas) = world.get::<CanvasRect>(window).map(|rect| rect.0) else {
        return;
    };
    apply_target(
        world,
        window,
        Rect::new(
            canvas.x - viewport.x,
            canvas.y - viewport.y,
            canvas.width,
            canvas.height,
        ),
    );
}

fn layout_child_windows(world: &mut World) {
    type DialogCandidate = (
        Entity,
        Entity,
        Option<ClientSize>,
        Option<SizeHints>,
        Option<WorkArea>,
        Option<Entity>,
    );
    let children: Vec<DialogCandidate> = world
        .query::<(
            Entity,
            &ParentWindow,
            Option<&ClientSize>,
            Option<&SizeHints>,
            Option<&OnOutput>,
        )>()
        .iter(world)
        .filter(|(entity, _, _, _, _)| world.get::<Unmapped>(*entity).is_none())
        .map(|(entity, parent, client, hints, output)| {
            let area = output
                .and_then(|output| world.get::<WorkArea>(output.0))
                .copied();
            (
                entity,
                parent.0,
                client.copied(),
                hints.copied(),
                area,
                output.map(|output| output.0),
            )
        })
        .collect();
    for (child, parent, client, hints, area, area_output) in children {
        let Some(parent_rect) = world
            .get::<LayoutRect>(parent)
            .map(|rect| rect.0)
            .or_else(|| world.get::<TargetRect>(parent).map(|rect| rect.0))
        else {
            continue;
        };
        let area = area
            .map(|area| area.0)
            .unwrap_or_else(|| Rect::new(0.0, 0.0, 1024.0, 768.0));
        let desired = client.map(|size| size.0).unwrap_or_else(|| {
            crate::geometry::Size::new(parent_rect.width * 0.6, parent_rect.height * 0.6)
        });
        let min = hints.map(|hints| hints.min).unwrap_or_default();
        let max_width = (area.width - 64.0).max(min.width.max(1.0));
        let max_height = (area.height - 64.0).max(min.height.max(1.0));
        let size = crate::geometry::Size::new(
            desired.width.clamp(min.width.max(1.0), max_width),
            desired.height.clamp(min.height.max(1.0), max_height),
        );
        let rect = Rect::new(
            parent_rect.x + (parent_rect.width - size.width) * 0.5,
            parent_rect.y + (parent_rect.height - size.height) * 0.5,
            size.width,
            size.height,
        );
        if let Some(viewport) = area_output
            .and_then(|output| world.get::<CanvasViewport>(output))
            .copied()
        {
            let canvas = Rect::new(
                rect.x + viewport.x,
                rect.y + viewport.y,
                rect.width,
                rect.height,
            );
            world.entity_mut(child).insert(CanvasRect(canvas));
        }
        apply_target(world, child, rect);
    }
}

pub fn sync_layout_rects(world: &mut World) {
    let frozen_output = world
        .get_resource::<crate::ops::PendingTransaction>()
        .and_then(|transaction| transaction.output);
    let windows: Vec<Entity> = world
        .query_filtered::<Entity, (With<Window>, With<TargetRect>, Without<Unmapped>)>()
        .iter(world)
        .collect();
    for window in windows {
        if frozen_output.is_some()
            && world
                .get::<OnOutput>(window)
                .is_some_and(|output| Some(output.0) == frozen_output)
        {
            continue;
        }
        if let Some(target) = world.get::<TargetRect>(window).map(|target| target.0) {
            let changed = world
                .get::<LayoutRect>(window)
                .is_none_or(|layout| layout.0 != target);
            if changed {
                world.entity_mut(window).insert(LayoutRect(target));
            }
        }
    }
}

pub fn work_area_for_output(world: &mut World, output: Entity, _scale: f64) -> Rect {
    let area = world
        .get::<crate::components::ExclusiveZones>(output)
        .map(|zones| zones.0)
        .unwrap_or_else(|| {
            let size = world
                .get::<OutputMode>(output)
                .map(|mode| mode.logical_size())
                .unwrap_or_default();
            Rect::new(0.0, 0.0, size.width, size.height)
        });
    if world
        .get::<WorkArea>(output)
        .is_none_or(|current| current.0 != area)
    {
        world.entity_mut(output).insert(WorkArea(area));
    }
    area
}

pub fn focused_for_output(world: &mut World, output: Entity) -> Option<Entity> {
    focused_window(world, output).filter(|window| {
        world
            .get::<OnOutput>(*window)
            .is_some_and(|value| value.0 == output)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{AppInfo, OutputInfo, OutputPosition, OutputPower, OutputStage, TargetStates},
        geometry::{Point, Scale120, Size},
        stage::Stage,
    };

    fn setup_world() -> (World, Entity) {
        let mut world = World::new();
        let output = world
            .spawn((
                OutputInfo {
                    name: "headless-1".to_owned(),
                    make: "nekoland".to_owned(),
                    model: "headless".to_owned(),
                    size_mm: (300, 200),
                    internal: true,
                },
                OutputMode {
                    size_px: Size::new(1280.0, 800.0),
                    refresh_mhz: 60_000,
                    scale: Scale120::ONE,
                    transform: nekoland_config::Transform::Normal,
                },
                OutputPosition(Point::ZERO),
                OutputPower(crate::components::PowerLevel::On),
                OutputStage(Stage::new()),
            ))
            .id();
        (world, output)
    }

    #[test]
    fn single_window_opens_as_centered_floating_window() {
        let (mut world, output) = setup_world();
        let window = world
            .spawn((
                Window,
                OnOutput(output),
                AppInfo {
                    app_id: "test".to_owned(),
                    title: "test".to_owned(),
                },
                TargetStates::default(),
            ))
            .id();
        work_area_for_output(&mut world, output, 1.0);
        layout_single(&mut world);
        let rect = world.get::<TargetRect>(window).unwrap().0;
        assert!(rect.width < 1280.0);
        assert!(rect.height < 800.0);
        assert!((rect.x + rect.width * 0.5 - 640.0).abs() < 0.5);
        assert!((rect.y + rect.height * 0.5 - 400.0).abs() < 0.5);
    }

    #[test]
    fn overview_thumbnail_layout_preserves_order_and_does_not_overlap() {
        let a = Entity::from_bits(1);
        let b = Entity::from_bits(2);
        let c = Entity::from_bits(3);
        let recents = vec![
            RecentItem::Single(a),
            RecentItem::Single(b),
            RecentItem::Single(c),
        ];
        let rects = overview_thumbnail_rects(Rect::new(0.0, 0.0, 1200.0, 700.0), &recents);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].0, a);
        assert_eq!(rects[1].0, b);
        assert_eq!(rects[2].0, c);
        for (index, (_, rect)) in rects.iter().enumerate() {
            for (_, other) in rects.iter().skip(index + 1) {
                let overlap_x = rect.x < other.x + other.width && other.x < rect.x + rect.width;
                let overlap_y = rect.y < other.y + other.height && other.y < rect.y + rect.height;
                assert!(!(overlap_x && overlap_y), "{rect:?} overlaps {other:?}");
            }
        }
    }

    #[test]
    fn split_pair_gets_side_by_side_thumbnail_rects() {
        let first = Entity::from_bits(1);
        let second = Entity::from_bits(2);
        let rects = overview_thumbnail_rects(
            Rect::new(0.0, 0.0, 1000.0, 600.0),
            &[RecentItem::Split {
                first,
                second,
                ratio: crate::stage::Ratio::ONE_HALF,
            }],
        );
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].0, first);
        assert_eq!(rects[1].0, second);
        assert!((rects[0].1.y - rects[1].1.y).abs() < f64::EPSILON);
        assert!(rects[0].1.x < rects[1].1.x);
    }

    #[test]
    fn unmapped_window_is_not_layouted() {
        let (mut world, output) = setup_world();
        let window = world
            .spawn((Window, Unmapped, OnOutput(output), TargetStates::default()))
            .id();
        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        world.entity_mut(window).remove::<CanvasRect>();
        layout_single(&mut world);
        assert!(world.get::<TargetRect>(window).is_none());
    }
}
