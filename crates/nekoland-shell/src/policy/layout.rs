//! PolicySet::Layout: change-driven projection of stage/workspace to windows.
//! No exclusive systems and no re-entrant layout (02 R-ECS-7, R-ECS-9).

use std::collections::HashMap;

use bevy_ecs::prelude::*;

use crate::{
    components::{
        CanvasRect, CanvasViewport, ClientSize, ExclusiveZones, LayoutRect, OnOutput, OutputMode,
        OutputStage, ParentWindow, SizeHints, TargetRect, Unmapped, WantsFullscreen, Window,
        WorkArea,
    },
    geometry::{Rect, Size},
    stage::{Side, StageKind, StageMode},
};

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutRectDirty(pub bool);

pub fn rotation_needs_application(
    rotation: Res<crate::components::Rotation>,
    active: Res<crate::components::ActiveOutput>,
    power: Res<crate::system::Power>,
    transaction: Res<crate::ops::PendingTransaction>,
) -> bool {
    (rotation.is_changed() || active.is_changed() || power.is_changed() || transaction.is_changed())
        && rotation.target.is_some()
        && !rotation.locked
        && rotation.auto
        && transaction.reason.is_none()
        && matches!(
            power.state,
            crate::system::PowerState::Active | crate::system::PowerState::Dimmed
        )
}

pub fn apply_rotation(
    rotation: Res<crate::components::Rotation>,
    active: Res<crate::components::ActiveOutput>,
    power: Res<crate::system::Power>,
    outputs: Query<(Entity, &OutputMode)>,
    mut transaction: ResMut<crate::ops::PendingTransaction>,
) {
    if transaction.reason.is_some()
        || rotation.locked
        || !rotation.auto
        || !matches!(
            power.state,
            crate::system::PowerState::Active | crate::system::PowerState::Dimmed
        )
    {
        return;
    }
    let Some(target) = rotation.target else {
        return;
    };
    let output = active
        .0
        .filter(|entity| outputs.get(*entity).is_ok())
        .or_else(|| outputs.iter().next().map(|(entity, _)| entity));
    let Some(output) = output else {
        return;
    };
    let Ok((_, mode)) = outputs.get(output) else {
        return;
    };
    if mode.transform == target {
        return;
    }
    transaction.reason = Some("rotation".to_owned());
    transaction.output = Some(output);
    transaction.output_transform = Some(target);
}

pub fn window_layout_changed(
    stages: Query<Entity, Changed<OutputStage>>,
    viewports: Query<Entity, Changed<CanvasViewport>>,
    areas: Query<Entity, Changed<WorkArea>>,
    modes: Query<Entity, Changed<OutputMode>>,
    mut removed_parents: RemovedComponents<ParentWindow>,
    mut removed_fullscreen: RemovedComponents<WantsFullscreen>,
    mut mapped: RemovedComponents<Unmapped>,
    windows: Query<
        Entity,
        Or<(
            Changed<CanvasRect>,
            Changed<ClientSize>,
            Changed<SizeHints>,
            Changed<ParentWindow>,
            Changed<WantsFullscreen>,
            Added<OnOutput>,
            Changed<OnOutput>,
        )>,
    >,
) -> bool {
    if removed_parents.read().count() > 0
        || removed_fullscreen.read().count() > 0
        || mapped.read().count() > 0
    {
        return true;
    }
    !(stages.is_empty()
        && viewports.is_empty()
        && areas.is_empty()
        && modes.is_empty()
        && windows.is_empty())
}

type LayoutWindow<'a> = (
    Entity,
    &'a OnOutput,
    Option<&'a ParentWindow>,
    Option<&'a mut CanvasRect>,
    Option<&'a ClientSize>,
    Option<&'a SizeHints>,
    Option<&'a WantsFullscreen>,
    &'a mut TargetRect,
);

struct ChildLayout {
    entity: Entity,
    parent: Entity,
    hints: Option<SizeHints>,
    client: Option<ClientSize>,
    area: Rect,
    viewport: CanvasViewport,
}

pub fn layout_windows(
    mut commands: Commands,
    outputs: Query<(
        Entity,
        &OutputStage,
        &WorkArea,
        &OutputMode,
        &CanvasViewport,
    )>,
    mut windows: Query<LayoutWindow, (With<Window>, Without<Unmapped>)>,
    mut stats: ResMut<crate::ops::LayoutStats>,
    mut dirty: ResMut<LayoutRectDirty>,
) {
    stats.last_updates = stats.last_updates.saturating_add(1);
    stats.max_updates = stats.max_updates.max(stats.last_updates);
    let mut desired = HashMap::new();
    let mut children = Vec::new();
    let parent_outputs: HashMap<Entity, Entity> = windows
        .iter()
        .map(|(entity, output, ..)| (entity, output.0))
        .collect();
    for (entity, on, parent, canvas, client, hints, wants, target) in windows.iter_mut() {
        if let Some(parent) = parent {
            let Some((_, _, area, _, viewport)) = parent_outputs
                .get(&parent.0)
                .and_then(|output| outputs.get(*output).ok())
            else {
                continue;
            };
            children.push(ChildLayout {
                entity,
                parent: parent.0,
                hints: hints.copied(),
                client: client.copied(),
                area: area.0,
                viewport: *viewport,
            });
            continue;
        }
        let Some(output) = outputs.iter().find(|(candidate, ..)| *candidate == on.0) else {
            continue;
        };
        let (_, stage, area, mode, viewport) = output;
        let full = Rect::new(
            0.0,
            0.0,
            mode.logical_size().width,
            mode.logical_size().height,
        );
        match &stage.0.mode {
            StageMode::Canvas => {
                let canvas_rect = canvas
                    .map(|canvas| canvas.0)
                    .unwrap_or_else(|| default_canvas_rect(area.0, *viewport, target.0));
                let target = if wants.is_some_and(|wants| wants.0) {
                    full
                } else {
                    target_from_canvas(canvas_rect, *viewport)
                };
                desired.insert(entity, target);
            }
            StageMode::Single(window) if *window == entity => {
                let fullscreen = wants.is_some_and(|wants| wants.0);
                desired.insert(entity, if fullscreen { full } else { area.0 });
            }
            StageMode::Split {
                first,
                second,
                ratio,
                focused,
            } if *first == entity || *second == entity => {
                let vertical = area.0.height > area.0.width;
                let (first_rect, second_rect) = crate::stage::split_rects(area.0, *ratio, vertical);
                let target = if *first == entity {
                    first_rect
                } else {
                    second_rect
                };
                desired.insert(entity, target);
                let _ = focused;
            }
            _ => {}
        }
    }

    let child_canvas = place_child_layouts(children, &mut desired);

    for (entity, rect) in desired {
        if let Ok((_, _, _, canvas, .., mut target)) = windows.get_mut(entity) {
            if target.set_if_neq(TargetRect(rect)) {
                dirty.0 = true;
            }
            let Some(canvas_rect) = child_canvas.get(&entity).copied() else {
                continue;
            };
            match canvas {
                Some(mut canvas) => {
                    canvas.set_if_neq(CanvasRect(canvas_rect));
                }
                None => {
                    commands.entity(entity).insert(CanvasRect(canvas_rect));
                }
            }
        }
    }
}

fn place_child_layouts(
    children: Vec<ChildLayout>,
    desired: &mut HashMap<Entity, Rect>,
) -> HashMap<Entity, Rect> {
    let mut child_canvas = HashMap::new();
    let mut pending = children;
    while !pending.is_empty() {
        let mut next = Vec::new();
        let mut progressed = false;
        for child in pending {
            let Some(parent_rect) = desired.get(&child.parent).copied() else {
                next.push(child);
                continue;
            };
            let rect = child_dialog_rect(parent_rect, child.area, child.hints, child.client);
            desired.insert(child.entity, rect);
            child_canvas.insert(child.entity, canvas_from_target(rect, child.viewport));
            progressed = true;
        }
        if !progressed {
            break;
        }
        pending = next;
    }
    child_canvas
}

fn child_dialog_rect(
    parent_rect: Rect,
    area: Rect,
    hints: Option<SizeHints>,
    client: Option<ClientSize>,
) -> Rect {
    let desired_size = client
        .map(|size| size.0)
        .unwrap_or_else(|| Size::new(parent_rect.width * 0.6, parent_rect.height * 0.6));
    let hints = hints.unwrap_or_default();
    let max_width = (area.width - 64.0).max(hints.min.width.max(1.0));
    let max_height = (area.height - 64.0).max(hints.min.height.max(1.0));
    let size = Size::new(
        desired_size
            .width
            .clamp(hints.min.width.max(1.0), max_width),
        desired_size
            .height
            .clamp(hints.min.height.max(1.0), max_height),
    );
    Rect::new(
        parent_rect.x + (parent_rect.width - size.width) * 0.5,
        parent_rect.y + (parent_rect.height - size.height) * 0.5,
        size.width,
        size.height,
    )
}

fn default_canvas_rect(area: Rect, viewport: CanvasViewport, target: Rect) -> Rect {
    Rect::new(
        viewport.x + area.x + (area.width - target.width) * 0.5,
        viewport.y + area.y + (area.height - target.height) * 0.5,
        target.width.max(320.0),
        target.height.max(240.0),
    )
}

fn target_from_canvas(canvas: Rect, viewport: CanvasViewport) -> Rect {
    Rect::new(
        canvas.x - viewport.x,
        canvas.y - viewport.y,
        canvas.width,
        canvas.height,
    )
}

fn canvas_from_target(target: Rect, viewport: CanvasViewport) -> Rect {
    Rect::new(
        target.x + viewport.x,
        target.y + viewport.y,
        target.width,
        target.height,
    )
}

pub fn sync_layout_rects(
    transactions: Res<crate::ops::PendingTransaction>,
    mut dirty: ResMut<LayoutRectDirty>,
    mut windows: Query<
        (
            Entity,
            &TargetRect,
            Option<&OnOutput>,
            Option<&mut LayoutRect>,
        ),
        (With<Window>, Without<Unmapped>),
    >,
    mut commands: Commands,
) {
    for (entity, target, output, layout) in &mut windows {
        if transactions
            .output
            .is_some_and(|frozen| output.is_some_and(|output| output.0 == frozen))
        {
            continue;
        }
        match layout {
            Some(mut layout) => {
                layout.set_if_neq(LayoutRect(target.0));
            }
            None => {
                commands.entity(entity).insert(LayoutRect(target.0));
            }
        }
    }
    if transactions.output.is_none() {
        dirty.0 = false;
    }
}

pub fn layout_rect_inputs_changed(
    dirty: Res<LayoutRectDirty>,
    transactions: Res<crate::ops::PendingTransaction>,
) -> bool {
    dirty.0 || transactions.is_changed()
}

pub fn queue_layout_transactions(
    areas: Query<Entity, Changed<WorkArea>>,
    fullscreen: Query<(Entity, &OnOutput), Changed<WantsFullscreen>>,
    stages: Query<Entity, Changed<OutputStage>>,
    windows: Query<
        (&OnOutput, &TargetRect, Option<&LayoutRect>),
        (With<Window>, Without<Unmapped>),
    >,
    mut transaction: ResMut<crate::ops::PendingTransaction>,
) {
    if transaction.reason.is_some() {
        return;
    }
    if let Some((_, output)) = fullscreen.iter().next() {
        transaction.reason = Some("fullscreen".to_owned());
        transaction.output = Some(output.0);
        return;
    }
    for output in &stages {
        let resized = windows.iter().any(|(on, target, layout)| {
            on.0 == output
                && layout.is_some_and(|layout| {
                    target.0.width != layout.0.width || target.0.height != layout.0.height
                })
        });
        if resized {
            transaction.reason = Some("stage".to_owned());
            transaction.output = Some(output);
            return;
        }
    }
    if let Some(output) = areas.iter().next() {
        transaction.reason = Some("work area".to_owned());
        transaction.output = Some(output);
    }
}

pub fn layout_work_areas(
    config: Res<crate::ShellConfig>,
    devices: Res<crate::components::InputDevices>,
    osk: Res<crate::osk::Osk>,
    power: Res<crate::system::Power>,
    lock: Res<crate::system::SessionLock>,
    windows: Query<
        (Entity, &OnOutput, Option<&WantsFullscreen>),
        (With<Window>, Without<Unmapped>),
    >,
    mut outputs: Query<(
        Entity,
        &OutputMode,
        &ExclusiveZones,
        &OutputStage,
        &mut WorkArea,
    )>,
    mut stats: ResMut<crate::ops::LayoutStats>,
) {
    stats.last_work_area_updates = stats.last_work_area_updates.saturating_add(1);
    for (output, mode, zones, stage, mut area) in &mut outputs {
        let logical = mode.logical_size();
        let touchscreen = devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output);
        let status_height =
            f64::from(crate::system::Density::resolve(&config.0, touchscreen, false).bar_height())
                .min(logical.height);
        let zone = zones.0;
        let fullscreen = match &stage.0.mode {
            StageMode::Canvas => windows
                .iter()
                .any(|(_, on, wants)| on.0 == output && wants.is_some_and(|wants| wants.0)),
            StageMode::Single(window) => windows.iter().any(|(entity, on, wants)| {
                on.0 == output && entity == *window && wants.is_some_and(|wants| wants.0)
            }),
            _ => false,
        };
        let bar_inset = if fullscreen
            || lock.state != crate::system::LockState::Unlocked
            || matches!(
                power.state,
                crate::system::PowerState::Off | crate::system::PowerState::Suspending
            ) {
            0.0
        } else {
            status_height
        };
        let top = zone.y.max(bar_inset);
        let bottom = (zone.y + zone.height).min(logical.height);
        let mut rect = Rect::new(zone.x, top, zone.width, (bottom - top).max(1.0));
        if osk.shrinks_work_area()
            && matches!(stage.0.mode.kind(), StageKind::Single | StageKind::Split)
        {
            let keyboard =
                crate::osk::keyboard_rect(Rect::new(0.0, 0.0, logical.width, logical.height), &osk);
            rect.height = (keyboard.y - rect.y).max(1.0);
        }
        area.set_if_neq(WorkArea(rect));
    }
}

pub fn work_area_inputs_changed(
    outputs: Query<
        Entity,
        Or<(
            Added<crate::components::OutputMode>,
            Changed<crate::components::OutputMode>,
            Added<ExclusiveZones>,
            Changed<ExclusiveZones>,
            Added<OutputStage>,
            Changed<OutputStage>,
        )>,
    >,
    windows: Query<
        Entity,
        Or<(
            Added<OnOutput>,
            Changed<OnOutput>,
            Added<WantsFullscreen>,
            Changed<WantsFullscreen>,
            Added<Unmapped>,
            Changed<Unmapped>,
        )>,
    >,
    config: Res<crate::ShellConfig>,
    devices: Res<crate::components::InputDevices>,
    osk: Res<crate::osk::Osk>,
    lock: Res<crate::system::SessionLock>,
    power: Res<crate::system::Power>,
    mut removed_fullscreen: RemovedComponents<WantsFullscreen>,
    mut removed_unmapped: RemovedComponents<Unmapped>,
) -> bool {
    removed_fullscreen.read().next().is_some()
        || removed_unmapped.read().next().is_some()
        || !outputs.is_empty()
        || !windows.is_empty()
        || config.is_changed()
        || devices.is_changed()
        || osk.is_changed()
        || lock.is_changed()
        || power.is_changed()
}

pub fn shell_config_changed(config: Res<crate::ShellConfig>) -> bool {
    config.is_changed()
}

pub fn focus_inputs_changed(
    windows: Query<
        Entity,
        Or<(
            Added<crate::components::OnOutput>,
            Changed<crate::components::OnOutput>,
            Added<crate::components::ParentWindow>,
            Changed<crate::components::ParentWindow>,
            Added<crate::components::TargetStates>,
            Changed<crate::components::TargetStates>,
            Added<crate::components::Stacking>,
            Changed<crate::components::Stacking>,
            Added<crate::components::Unmapped>,
            Changed<crate::components::Unmapped>,
            Added<crate::components::Modal>,
            Changed<crate::components::Modal>,
        )>,
    >,
    mut removed_modal: RemovedComponents<crate::components::Modal>,
    stages: Query<Entity, Changed<crate::components::OutputStage>>,
    active: Res<crate::components::ActiveOutput>,
    menu: Res<crate::ui::TopBarMenu>,
    panel: Res<crate::ControlCenter>,
    notification: Res<crate::system::NotificationPanel>,
    launchpad: Res<crate::apps::Launchpad>,
    power_menu: Res<crate::ui::PowerMenu>,
    window_list: Res<crate::components::WindowListState>,
    switcher: Res<crate::switcher::Switcher>,
    internal: Res<crate::system::InternalFocus>,
) -> bool {
    !windows.is_empty()
        || removed_modal.read().next().is_some()
        || !stages.is_empty()
        || active.is_changed()
        || menu.is_changed()
        || panel.is_changed()
        || notification.is_changed()
        || launchpad.is_changed()
        || power_menu.is_changed()
        || window_list.is_changed()
        || switcher.is_changed()
        || internal.is_changed()
}

pub fn window_state_inputs_changed(
    windows: Query<
        Entity,
        Or<(
            Added<crate::components::OnOutput>,
            Changed<crate::components::OnOutput>,
            Added<crate::components::ParentWindow>,
            Changed<crate::components::ParentWindow>,
            Added<crate::components::TargetStates>,
            Changed<crate::components::TargetStates>,
            Added<crate::components::WantsFullscreen>,
            Changed<crate::components::WantsFullscreen>,
            Added<crate::components::Unmapped>,
            Changed<crate::components::Unmapped>,
        )>,
    >,
    mut removed_parent: RemovedComponents<crate::components::ParentWindow>,
    mut removed_fullscreen: RemovedComponents<crate::components::WantsFullscreen>,
    mut removed_unmapped: RemovedComponents<crate::components::Unmapped>,
    stages: Query<Entity, Changed<crate::components::OutputStage>>,
    areas: Query<Entity, Changed<crate::components::WorkArea>>,
    lock: Res<crate::system::SessionLock>,
    power: Res<crate::system::Power>,
) -> bool {
    removed_parent.read().next().is_some()
        || removed_fullscreen.read().next().is_some()
        || removed_unmapped.read().next().is_some()
        || !windows.is_empty()
        || !stages.is_empty()
        || !areas.is_empty()
        || lock.is_changed()
        || power.is_changed()
}

pub fn layout_thumbnails(
    outputs: Query<(Entity, &OutputStage, &OutputMode)>,
    surfaces: Query<&crate::ui::UiSurface>,
    window_list: Res<crate::components::WindowListState>,
    mut motions: MessageReader<super::UiMotionCmd>,
    windows: Query<
        (
            Entity,
            &OnOutput,
            Option<&LayoutRect>,
            Option<&crate::components::ThumbnailFrom>,
        ),
        (With<Window>, Without<Unmapped>),
    >,
    mut thumbnails: Query<&mut crate::components::ThumbnailTarget>,
    mut commands: Commands,
    mut stats: ResMut<crate::ops::LayoutStats>,
) {
    count_thumbnail_layout(&mut stats);
    let previews: Vec<_> = motions
        .read()
        .filter_map(window_list_track_output)
        .collect();
    for (output, stage, mode) in &outputs {
        let overview = matches!(stage.0.mode, StageMode::Overview { .. });
        if !overview
            && !window_list.open
            && !previews.contains(&output)
            && !has_window_list(&surfaces, output)
        {
            continue;
        }
        let visible: Vec<(Entity, Option<Rect>)> = windows
            .iter()
            .filter(|(_, on, _, _)| on.0 == output)
            .map(|(entity, _, layout, from)| {
                (
                    entity,
                    from.map(|from| from.0)
                        .or_else(|| layout.map(|layout| layout.0)),
                )
            })
            .collect();
        let recents = stage
            .0
            .recents
            .iter()
            .filter_map(|item| match item {
                crate::stage::RecentItem::Single(window)
                    if visible.iter().any(|(entity, _)| entity == window) =>
                {
                    Some(crate::stage::RecentItem::Single(*window))
                }
                crate::stage::RecentItem::Split {
                    first,
                    second,
                    ratio,
                } if visible.iter().any(|(entity, _)| entity == first)
                    || visible.iter().any(|(entity, _)| entity == second) =>
                {
                    Some(crate::stage::RecentItem::Split {
                        first: *first,
                        second: *second,
                        ratio: *ratio,
                    })
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let logical = mode.logical_size();
        let area = Rect::new(
            32.0,
            60.0,
            (logical.width - 64.0).max(1.0),
            (logical.height - 96.0).max(1.0),
        );
        let rects = crate::layout::overview_thumbnail_rects(area, &recents);
        let mut assigned = Vec::new();
        for (window, rect) in rects {
            assigned.push(window);
            let start = visible
                .iter()
                .find(|(entity, _)| *entity == window)
                .and_then(|(_, layout)| *layout)
                .unwrap_or(rect);
            if !matches!(windows.get(window), Ok((_, _, _, Some(_)))) {
                commands
                    .entity(window)
                    .insert(crate::components::ThumbnailFrom(start));
            }
            if let Ok(mut thumbnail) = thumbnails.get_mut(window) {
                thumbnail.set_if_neq(crate::components::ThumbnailTarget(rect));
            } else {
                commands
                    .entity(window)
                    .insert(crate::components::ThumbnailTarget(rect));
            }
        }
        for (window, _) in visible {
            if !assigned.contains(&window) && thumbnails.contains(window) {
                crate::ui::remove_thumbnail(&mut commands, window);
            }
        }
    }
}

fn window_list_track_output(motion: &super::UiMotionCmd) -> Option<Entity> {
    match motion {
        super::UiMotionCmd::Track {
            output,
            kind: crate::ui::SurfaceKind::WindowList,
            ..
        } => Some(*output),
        _ => None,
    }
}

fn has_window_list(surfaces: &Query<&crate::ui::UiSurface>, output: Entity) -> bool {
    surfaces.iter().any(|surface| {
        surface.output == output && surface.kind == crate::ui::SurfaceKind::WindowList
    })
}

fn count_thumbnail_layout(stats: &mut crate::ops::LayoutStats) {
    stats.last_thumbnail_updates = stats.last_thumbnail_updates.saturating_add(1);
    stats.thumbnail_updates = stats.thumbnail_updates.saturating_add(1);
}

pub fn thumbnail_layout_inputs_changed(
    outputs: Query<
        Entity,
        Or<(
            Added<crate::components::OutputMode>,
            Changed<crate::components::OutputMode>,
            Added<crate::components::OutputStage>,
            Changed<crate::components::OutputStage>,
            Added<crate::components::WorkArea>,
            Changed<crate::components::WorkArea>,
        )>,
    >,
    windows: Query<
        Entity,
        Or<(
            Added<crate::components::OnOutput>,
            Changed<crate::components::OnOutput>,
            Added<crate::components::ParentWindow>,
            Changed<crate::components::ParentWindow>,
            Added<crate::components::Unmapped>,
            Changed<crate::components::Unmapped>,
            Added<crate::components::LayoutRect>,
            Changed<crate::components::LayoutRect>,
        )>,
    >,
    window_list: Res<crate::components::WindowListState>,
    lock: Res<crate::system::SessionLock>,
    power: Res<crate::system::Power>,
    surfaces: Query<&crate::ui::UiSurface>,
    mut motions: MessageReader<super::UiMotionCmd>,
    mut removed_windows: RemovedComponents<crate::components::OnOutput>,
    mut removed_unmapped: RemovedComponents<Unmapped>,
) -> bool {
    let mut new_preview = false;
    for output in motions.read().filter_map(window_list_track_output) {
        new_preview |= !has_window_list(&surfaces, output);
    }
    let windows_removed = removed_windows.read().count() > 0;
    let windows_mapped = removed_unmapped.read().count() > 0;
    new_preview
        || windows_removed
        || windows_mapped
        || window_list.is_changed()
        || lock.is_changed()
        || power.is_changed()
        || !outputs.is_empty()
        || !windows.is_empty()
}

#[allow(dead_code)]
fn _side_is_first(side: Side) -> bool {
    side == Side::First
}
