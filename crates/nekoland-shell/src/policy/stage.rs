//! PolicySet::Stage: applies internal stage commands (02 R-ECS-8).

use bevy_ecs::prelude::*;

use crate::{
    components::{
        CanvasRect, CanvasViewport, OnOutput, OutputStage, ParentWindow, SizeHints, SnapPreview,
        Stacking, TargetRect, TargetStates, WantsFullscreen, WorkArea,
    },
    geometry::Point,
    stage::{Side, StageMode},
};

use super::StageCmd;
use crate::policy::WindowRuleMode;

pub fn apply_stage_commands(
    mut messages: MessageReader<StageCmd>,
    mut stages: Query<&mut OutputStage>,
    mut viewports: Query<&mut CanvasViewport>,
    mut stacking: Query<(Entity, &mut Stacking)>,
    windows: Query<
        (
            Entity,
            Option<&OnOutput>,
            Option<&ParentWindow>,
            Option<&crate::components::WantsFullscreen>,
        ),
        (
            With<crate::components::Window>,
            Without<bevy_ecs::resource::IsResource>,
        ),
    >,
    areas: Query<&WorkArea>,
    hints: Query<&SizeHints>,
    targets: Query<&TargetRect>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut transaction: ResMut<crate::ops::PendingTransaction>,
    mut animate: MessageWriter<super::AnimateForeground>,
    mut commands: Commands,
) {
    for command in messages.read() {
        apply_stage_command(
            command,
            &mut stages,
            &mut viewports,
            &mut stacking,
            &windows,
            &areas,
            &hints,
            &targets,
            &mut window_list,
            &mut transaction,
            &mut animate,
            &mut commands,
        );
    }
}

pub fn clear_stale_fullscreen(
    windows: Query<(Entity, &OnOutput, &crate::components::WantsFullscreen)>,
    stages: Query<&OutputStage>,
    mut commands: Commands,
) {
    for (entity, output, wants) in &windows {
        if !wants.0 {
            continue;
        }
        let stays_fullscreen = stages.get(output.0).is_ok_and(|stage| match &stage.0.mode {
            StageMode::Canvas => true,
            StageMode::Single(window) => *window == entity,
            StageMode::Split { .. } | StageMode::Overview { .. } => false,
        });
        if !stays_fullscreen {
            commands
                .entity(entity)
                .remove::<crate::components::WantsFullscreen>();
        }
    }
}

pub fn stale_fullscreen_inputs_changed(
    windows: Query<Entity, Changed<crate::components::WantsFullscreen>>,
    stages: Query<Entity, Changed<OutputStage>>,
) -> bool {
    !windows.is_empty() || !stages.is_empty()
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn apply_stage_command(
    command: &StageCmd,
    stages: &mut Query<&mut OutputStage>,
    viewports: &mut Query<&mut CanvasViewport>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    windows: &Query<
        (
            Entity,
            Option<&OnOutput>,
            Option<&ParentWindow>,
            Option<&crate::components::WantsFullscreen>,
        ),
        (
            With<crate::components::Window>,
            Without<bevy_ecs::resource::IsResource>,
        ),
    >,
    areas: &Query<&WorkArea>,
    hints: &Query<&SizeHints>,
    targets: &Query<&TargetRect>,
    window_list: &mut crate::components::WindowListState,
    transaction: &mut crate::ops::PendingTransaction,
    animate: &mut MessageWriter<super::AnimateForeground>,
    commands: &mut Commands,
) {
    match command {
        StageCmd::Split { .. }
        | StageCmd::RestoreSplitFromOverview { .. }
        | StageCmd::Snap { .. }
        | StageCmd::FocusFloating { .. }
        | StageCmd::FocusSide { .. } => {
            apply_stage_split_command(
                command,
                stages,
                stacking,
                areas,
                hints,
                transaction,
                window_list,
            );
        }
        StageCmd::SetSplitRatio { .. }
        | StageCmd::LeaveSplit { .. }
        | StageCmd::ShowOverview { .. }
        | StageCmd::ExitOverview { .. }
        | StageCmd::Maximize { .. }
        | StageCmd::Restore { .. }
        | StageCmd::ToggleMaximize { .. }
        | StageCmd::ToggleFullscreen { .. }
        | StageCmd::OpenFromOverview { .. } => {
            apply_stage_layout_command(
                command,
                stages,
                stacking,
                windows,
                window_list,
                transaction,
                animate,
                commands,
            );
        }
        StageCmd::SwitcherSelect { output, window } => {
            update_stage(stages, *output, |stage| {
                stage.focus_floating(*window);
                if let Some(index) = stage
                    .recents
                    .iter()
                    .scan(0, |offset, item| {
                        let start = *offset;
                        *offset += item.candidate_count();
                        Some((start, item))
                    })
                    .find_map(|(start, item)| {
                        item.windows()
                            .position(|candidate| candidate == *window)
                            .map(|side| start + side)
                    })
                {
                    stage.select_recent(index);
                }
            });
            animate.write(super::AnimateForeground(*output));
        }
        StageCmd::SwitchRelative { output, next } => {
            update_stage(stages, *output, |stage| stage.switch_relative(*next));
            animate.write(super::AnimateForeground(*output));
        }
        StageCmd::SelectRecent { output, index } => {
            update_stage(stages, *output, |stage| {
                stage.select_recent(*index);
            });
            animate.write(super::AnimateForeground(*output));
        }
        StageCmd::PanCanvas { output, delta } => {
            if let Ok(mut viewport) = viewports.get_mut(*output) {
                viewport.set_if_neq(CanvasViewport {
                    x: viewport.x - delta.x,
                    y: viewport.y - delta.y,
                });
            }
        }
        StageCmd::CenterWindow { output, window } => {
            if let (Ok(area), Ok(canvas), Ok(mut viewport)) = (
                areas.get(*output),
                targets.get(*window),
                viewports.get_mut(*output),
            ) {
                let center = Point::new(
                    canvas.0.x + canvas.0.width * 0.5 - area.0.width * 0.5,
                    canvas.0.y + canvas.0.height * 0.5 - area.0.height * 0.5,
                );
                viewport.set_if_neq(CanvasViewport {
                    x: center.x,
                    y: center.y,
                });
            }
        }
        StageCmd::Raise { output: _, window } => {
            raise_window(*window, stacking);
        }
        StageCmd::MoveToOutput { window, output } => {
            move_to_output(*window, *output, stages, stacking, windows, commands);
        }
        StageCmd::AdoptWindowMode { window, mode } => {
            adopt_window_mode(*window, *mode, stages, stacking, commands);
        }
    }
}

/// 06 §2: the mode from `[window]`/`[[window_rule]]` applies on the first
/// map only. A window the user already put in `Split` or `Overview` keeps
/// that decision; an existing `Single` window is replaced by the new one.
fn adopt_window_mode(
    window: Entity,
    mode: WindowRuleMode,
    stages: &mut Query<&mut crate::components::OutputStage>,
    stacking: &mut Query<(Entity, &mut crate::components::Stacking)>,
    commands: &mut Commands,
) {
    // The pending marker is consumed whether or not the window is on a stage
    // now; `mapped` already showed it.
    commands
        .entity(window)
        .remove::<crate::policy::WindowModePending>();
    raise_window(window, stacking);
    if matches!(mode, WindowRuleMode::Floating) {
        return;
    }
    let stage = stages
        .iter_mut()
        .find(|stage| stage.0.recents.iter().any(|item| item.contains(window)));
    let Some(mut stage) = stage else {
        return;
    };
    match &stage.0.mode {
        StageMode::Canvas => {
            stage.0.maximize(window);
        }
        // 06 §2: opening a second rule-maximized window takes the screen
        // instead of dying behind the first one.
        StageMode::Single(_) => stage.0.activate_single(window),
        // Split/Overview: leave the user's layout alone.
        _ => return,
    };
    if matches!(mode, WindowRuleMode::Fullscreen) {
        commands
            .entity(window)
            .insert(crate::components::WantsFullscreen(true));
    }
}

fn apply_stage_layout_command(
    command: &StageCmd,
    stages: &mut Query<&mut OutputStage>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    windows: &Query<
        (
            Entity,
            Option<&OnOutput>,
            Option<&ParentWindow>,
            Option<&WantsFullscreen>,
        ),
        (
            With<crate::components::Window>,
            Without<bevy_ecs::resource::IsResource>,
        ),
    >,
    window_list: &mut crate::components::WindowListState,
    transaction: &mut crate::ops::PendingTransaction,
    animate: &mut MessageWriter<super::AnimateForeground>,
    commands: &mut Commands,
) {
    match command {
        StageCmd::SetSplitRatio { output, ratio } => {
            if let Ok(mut stage) = stages.get_mut(*output) {
                let current = stage.bypass_change_detection().0.mode.clone();
                if matches!(&current, StageMode::Split { ratio: current, .. } if *current != *ratio)
                {
                    stage.bypass_change_detection().0.set_split_ratio(*ratio);
                    stage.set_changed();
                    transaction.reason = Some("split ratio".to_owned());
                    transaction.output = Some(*output);
                }
            }
        }
        StageCmd::LeaveSplit { output, keep } => {
            if let Ok(mut stage) = stages.get_mut(*output) {
                stage.0.leave_split(*keep);
                transaction.reason = Some("leave split".to_owned());
                transaction.output = Some(*output);
            }
        }
        StageCmd::ShowOverview { output } => {
            if let Ok(mut stage) = stages.get_mut(*output) {
                stage.0.show_overview();
                window_list.open = true;
            }
        }
        StageCmd::ExitOverview { output } => {
            if let Ok(mut stage) = stages.get_mut(*output) {
                stage.0.return_from_overview();
                window_list.open = false;
            }
        }
        StageCmd::Maximize { output, window } => {
            raise_window(*window, stacking);
            if let Ok(mut stage) = stages.get_mut(*output) {
                stage.0.maximize(*window);
            }
        }
        StageCmd::Restore { output, window } => {
            raise_window(*window, stacking);
            if let Ok(mut stage) = stages.get_mut(*output) {
                stage.0.restore_floating(*window);
            }
        }
        StageCmd::ToggleMaximize { output, window } => {
            raise_window(*window, stacking);
            if let Ok(mut stage) = stages.get_mut(*output) {
                if matches!(stage.0.mode, StageMode::Single(current) if current == *window) {
                    stage.0.restore_floating(*window);
                } else {
                    stage.0.maximize(*window);
                }
            }
        }
        StageCmd::ToggleFullscreen { output, window } => {
            apply_toggle_fullscreen(*output, *window, stages, stacking, windows, commands);
        }
        StageCmd::OpenFromOverview { output, window } => {
            raise_window(*window, stacking);
            if let Ok(mut stage) = stages.get_mut(*output) {
                stage.0.return_from_overview();
                stage.0.focus_floating(*window);
                window_list.open = false;
                animate.write(super::AnimateForeground(*output));
            }
        }
        _ => {}
    }
}

fn apply_stage_split_command(
    command: &StageCmd,
    stages: &mut Query<&mut OutputStage>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    areas: &Query<&WorkArea>,
    hints: &Query<&SizeHints>,
    transaction: &mut crate::ops::PendingTransaction,
    window_list: &mut crate::components::WindowListState,
) {
    match command {
        StageCmd::FocusFloating { output, window } => {
            update_stage(stages, *output, |stage| stage.focus_floating(*window));
        }
        StageCmd::FocusSide { output, side } => {
            update_stage(stages, *output, |stage| stage.focus_side(*side));
        }
        StageCmd::Snap {
            output,
            window,
            side,
        } => {
            raise_window(*window, stacking);
            if let (Ok(mut stage), Ok(area)) = (stages.get_mut(*output), areas.get(*output)) {
                stage.0.snap(
                    *window,
                    *side == Side::First,
                    area.0,
                    minimum_hint(area.0, hints),
                );
            }
        }
        StageCmd::Split {
            output,
            first,
            second,
            ratio,
        } => {
            raise_window(*first, stacking);
            enter_split(
                *output,
                *first,
                *second,
                *ratio,
                None,
                "split",
                stages,
                areas,
                hints,
                transaction,
            );
        }
        StageCmd::RestoreSplitFromOverview {
            output,
            first,
            second,
            ratio,
            focused,
        } => {
            raise_window(*first, stacking);
            window_list.open = false;
            enter_split(
                *output,
                *first,
                *second,
                *ratio,
                Some(focused),
                "overview split",
                stages,
                areas,
                hints,
                transaction,
            );
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn enter_split(
    output: Entity,
    first: Entity,
    second: Entity,
    ratio: crate::stage::Ratio,
    focus: Option<&Side>,
    reason: &str,
    stages: &mut Query<&mut OutputStage>,
    areas: &Query<&WorkArea>,
    hints: &Query<&SizeHints>,
    transaction: &mut crate::ops::PendingTransaction,
) {
    if let (Ok(mut stage), Ok(area)) = (stages.get_mut(output), areas.get(output))
        && stage
            .0
            .enter_split(
                first,
                second,
                ratio,
                true,
                area.0,
                minimum_hint(area.0, hints),
            )
            .is_ok()
    {
        transaction.reason = Some(reason.to_owned());
        transaction.output = Some(output);
        if let Some(side) = focus {
            stage.0.focus_side(*side);
        }
    }
}

fn minimum_hint(area: crate::geometry::Rect, hints: &Query<&SizeHints>) -> impl Fn(Entity) -> f64 {
    move |candidate| {
        hints.get(candidate).map_or(0.0, |hints| {
            if area.height > area.width {
                hints.min.height
            } else {
                hints.min.width
            }
        })
    }
}

fn update_stage(
    stages: &mut Query<&mut OutputStage>,
    output: Entity,
    update: impl FnOnce(&mut crate::stage::Stage),
) {
    if let Ok(mut stage) = stages.get_mut(output) {
        let before = stage.bypass_change_detection().0.clone();
        update(&mut stage.bypass_change_detection().0);
        if stage.0 != before {
            stage.set_changed();
        }
    }
}

pub fn apply_layout_commands(
    mut commands: Commands,
    mut messages: MessageReader<super::input::LayoutCmd>,
    mut windows: Query<(
        &mut CanvasRect,
        &mut TargetRect,
        Option<&TargetStates>,
        Has<SnapPreview>,
    )>,
    previews: Query<Has<SnapPreview>>,
    mut viewports: Query<&mut CanvasViewport>,
    areas: Query<&WorkArea>,
    mut dirty: ResMut<super::layout::LayoutRectDirty>,
) {
    for command in messages.read() {
        match command {
            super::input::LayoutCmd::MoveWindow {
                output,
                window,
                canvas: _,
                target,
                preview,
                redraw: _,
            } => {
                let viewport = viewports.get_mut(*output).map(|v| *v).unwrap_or_default();
                let had_preview = windows.get(*window).is_ok_and(|(_, _, _, has)| has);
                if let Ok((mut canvas, mut current, _, _)) = windows.get_mut(*window) {
                    let canvas_rect = crate::geometry::Rect::new(
                        target.x + viewport.x,
                        target.y + viewport.y,
                        target.width,
                        target.height,
                    );
                    canvas.set_if_neq(CanvasRect(canvas_rect));
                    if current.set_if_neq(TargetRect(*target)) {
                        dirty.0 = true;
                    }
                }
                match preview {
                    Some(preview) => {
                        commands.entity(*window).insert(*preview);
                    }
                    None if had_preview => {
                        commands.entity(*window).remove::<SnapPreview>();
                    }
                    None => {}
                }
            }
            super::input::LayoutCmd::Preview {
                window,
                preview,
                output: _,
            } => match preview {
                Some(preview) => {
                    commands.entity(*window).insert(*preview);
                }
                None if previews.get(*window).is_ok_and(|had| had) => {
                    commands.entity(*window).remove::<SnapPreview>();
                }
                None => {}
            },
            super::input::LayoutCmd::CenterWindow { output, window } => {
                let Ok(area) = areas.get(*output).map(|area| area.0) else {
                    continue;
                };
                let target = windows
                    .get_mut(*window)
                    .ok()
                    .map(|(_, target, _, _)| target.0);
                let Some(target) = target else {
                    continue;
                };
                if let Ok(mut viewport) = viewports.get_mut(*output) {
                    let center = Point::new(
                        target.x + target.width * 0.5 - area.width * 0.5,
                        target.y + target.height * 0.5 - area.height * 0.5,
                    );
                    viewport.set_if_neq(CanvasViewport {
                        x: center.x,
                        y: center.y,
                    });
                }
            }
            super::input::LayoutCmd::Restore {
                output,
                window,
                target,
            } => {
                let viewport = viewports.get_mut(*output).map(|v| *v).unwrap_or_default();
                let had_preview = windows.get(*window).is_ok_and(|(_, _, _, has)| has);
                if let Ok((mut canvas, mut current, _, _)) = windows.get_mut(*window) {
                    let canvas_rect = crate::geometry::Rect::new(
                        target.x + viewport.x,
                        target.y + viewport.y,
                        target.width,
                        target.height,
                    );
                    canvas.set_if_neq(CanvasRect(canvas_rect));
                    if current.set_if_neq(TargetRect(*target)) {
                        dirty.0 = true;
                    }
                }
                if had_preview {
                    commands.entity(*window).remove::<SnapPreview>();
                }
            }
        }
    }
}

fn raise_window(window: Entity, stacking: &mut Query<(Entity, &mut Stacking)>) {
    let max = stacking.iter().map(|(_, stack)| stack.0).max().unwrap_or(0);
    if let Ok((_, mut stack)) = stacking.get_mut(window) {
        stack.set_if_neq(Stacking(max.saturating_add(1)));
    }
}

fn move_to_output(
    window: Entity,
    output: Entity,
    stages: &mut Query<&mut OutputStage>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    windows: &Query<
        (
            Entity,
            Option<&OnOutput>,
            Option<&ParentWindow>,
            Option<&crate::components::WantsFullscreen>,
        ),
        (
            With<crate::components::Window>,
            Without<bevy_ecs::resource::IsResource>,
        ),
    >,
    commands: &mut Commands,
) {
    let mut tree = vec![window];
    let mut frontier = vec![window];
    while let Some(parent) = frontier.pop() {
        let children: Vec<Entity> = windows
            .iter()
            .filter_map(|(entity, _, candidate, _)| {
                (candidate.is_some_and(|candidate| candidate.0 == parent)
                    && !tree.contains(&entity))
                .then_some(entity)
            })
            .collect();
        for child in children {
            tree.push(child);
            frontier.push(child);
        }
    }
    let previous = windows
        .get(window)
        .ok()
        .and_then(|(_, output, _, _)| output.map(|output| output.0));
    for entity in &tree {
        commands.entity(*entity).insert(OnOutput(output));
    }
    if let Some(previous) = previous
        && previous != output
        && let Ok(mut stage) = stages.get_mut(previous)
    {
        stage.0.remove(window);
        for child in tree.iter().skip(1) {
            stage.0.remove(*child);
        }
    }
    // 06 §10: an explicit "move to display" keeps the window in front.
    if let Ok(mut stage) = stages.get_mut(output) {
        stage.0.focus_floating(window);
    }
    raise_window(window, stacking);
}

#[allow(dead_code)]
fn _side_to_focus(side: Side) -> Option<Side> {
    Some(side)
}

fn apply_toggle_fullscreen(
    output: Entity,
    window: Entity,
    stages: &mut Query<&mut OutputStage>,
    stacking: &mut Query<(Entity, &mut Stacking)>,
    windows: &Query<
        (
            Entity,
            Option<&OnOutput>,
            Option<&ParentWindow>,
            Option<&WantsFullscreen>,
        ),
        (
            With<crate::components::Window>,
            Without<bevy_ecs::resource::IsResource>,
        ),
    >,
    commands: &mut Commands,
) {
    // 05 §5: Canvas enters Single first; Split ignores the binding.
    raise_window(window, stacking);
    let mut can_fullscreen = false;
    if let Ok(mut stage) = stages.get_mut(output) {
        if matches!(stage.0.mode, StageMode::Canvas) {
            stage.0.maximize(window);
        }
        if matches!(stage.0.mode, StageMode::Single(current) if current == window) {
            can_fullscreen = true;
        }
    }
    if !can_fullscreen {
        return;
    }
    let Ok((entity, _, _, wants)) = windows.get(window) else {
        return;
    };
    if wants.is_some() {
        commands
            .entity(entity)
            .remove::<crate::components::WantsFullscreen>();
    } else {
        commands
            .entity(entity)
            .insert(crate::components::WantsFullscreen(true));
    }
}

/// Keeps the projection used by rendering/configure in sync with the stage.
pub fn derive_window_states(
    lock: Res<crate::system::SessionLock>,
    power: Res<crate::system::Power>,
    stages: Query<&OutputStage>,
    areas: Query<&WorkArea>,
    tree_windows: Query<(
        Entity,
        &OnOutput,
        Option<&crate::components::ParentWindow>,
        Option<&crate::components::Stacking>,
        Option<&crate::components::Unmapped>,
        Option<&crate::components::LayoutRect>,
    )>,
    mut windows: Query<(
        Entity,
        &OnOutput,
        Option<&crate::components::WantsFullscreen>,
        &mut TargetStates,
    )>,
) {
    let locked = lock.state != crate::system::LockState::Unlocked;
    let screen_off = matches!(
        power.state,
        crate::system::PowerState::Off | crate::system::PowerState::Suspending
    );
    let trees: std::collections::HashMap<Entity, crate::window_tree::WindowTree> = stages
        .iter()
        .map(|stage| stage.0.mode.clone())
        .flat_map(|mode| mode.windows())
        .filter_map(|window| windows.get(window).ok().map(|(_, on, _, _)| on.0))
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .map(|output| {
            (
                output,
                crate::window_tree::WindowTree::build_from_params(&tree_windows, output),
            )
        })
        .collect();
    for (entity, output, wants, mut states) in &mut windows {
        let Ok(stage) = stages.get(output.0) else {
            continue;
        };
        let root = trees
            .get(&output.0)
            .map_or(entity, |tree| tree.root_of(entity));
        let activated = match &stage.0.mode {
            StageMode::Canvas => true,
            StageMode::Single(focused) => root == *focused,
            StageMode::Split { first, second, .. } => root == *first || root == *second,
            StageMode::Overview { .. } => false,
        };
        let background = match &stage.0.mode {
            StageMode::Canvas => false,
            StageMode::Single(focused) => root != *focused,
            StageMode::Split { first, second, .. } => root != *first && root != *second,
            StageMode::Overview { .. } => true,
        };
        let suspended = background || locked || screen_off;
        let is_root = root == entity;
        let fullscreen = is_root
            && match &stage.0.mode {
                StageMode::Canvas => true,
                StageMode::Single(focused) => *focused == root,
                StageMode::Split { .. } | StageMode::Overview { .. } => false,
            }
            && wants.is_some_and(|wants| wants.0);
        let tiled = match &stage.0.mode {
            StageMode::Split { first, second, .. } if root == *first || root == *second => {
                if is_root {
                    let vertical = areas
                        .get(output.0)
                        .is_ok_and(|area| area.0.height > area.0.width);
                    let first_side = root == *first;
                    if vertical {
                        crate::components::TiledEdges {
                            top: first_side,
                            bottom: !first_side,
                            left: true,
                            right: true,
                        }
                    } else {
                        crate::components::TiledEdges {
                            top: true,
                            bottom: true,
                            left: first_side,
                            right: !first_side,
                        }
                    }
                } else {
                    crate::components::TiledEdges::default()
                }
            }
            _ => crate::components::TiledEdges::default(),
        };
        states.set_if_neq(TargetStates {
            activated,
            suspended,
            fullscreen,
            maximized: is_root
                && matches!(&stage.0.mode, StageMode::Single(focused) if *focused == root)
                && !fullscreen,
            tiled,
        });
    }
}
