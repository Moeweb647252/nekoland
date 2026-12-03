//! PolicySet::Stage: applies internal stage commands (02 R-ECS-8).

use bevy_ecs::prelude::*;

use crate::{
    components::{
        CanvasRect, CanvasViewport, OnOutput, OutputStage, SizeHints, SnapPreview, Stacking,
        TargetRect, TargetStates, WorkArea,
    },
    geometry::Point,
    stage::{Side, StageMode},
};

use super::StageCmd;

pub fn apply_stage_commands(
    mut commands: Commands,
    mut messages: MessageReader<StageCmd>,
    mut stages: Query<&mut OutputStage>,
    mut viewports: Query<&mut CanvasViewport>,
    mut stacking: Query<(Entity, &mut Stacking)>,
    areas: Query<&WorkArea>,
    hints: Query<&SizeHints>,
    targets: Query<&TargetRect>,
    mut transaction: ResMut<crate::ops::PendingTransaction>,
    mut animate: MessageWriter<super::AnimateForeground>,
) {
    for command in messages.read() {
        match command {
            StageCmd::FocusFloating { output, window } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.focus_floating(*window);
                }
            }
            StageCmd::FocusSide { output, side } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.focus_side(*side);
                }
            }
            StageCmd::Snap {
                output,
                window,
                left,
            } => {
                if let (Ok(mut stage), Ok(area)) = (stages.get_mut(*output), areas.get(*output)) {
                    let minimum = |candidate| {
                        hints.get(candidate).map_or(0.0, |hints| {
                            if area.0.height > area.0.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            }
                        })
                    };
                    stage.0.snap(*window, *left, area.0, minimum);
                }
            }
            StageCmd::Split {
                output,
                first,
                second,
                ratio,
                focus,
            } => {
                if let (Ok(mut stage), Ok(area)) = (stages.get_mut(*output), areas.get(*output)) {
                    let minimum = |candidate| {
                        hints.get(candidate).map_or(0.0, |hints| {
                            if area.0.height > area.0.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            }
                        })
                    };
                    if stage
                        .0
                        .enter_split(*first, *second, *ratio, true, area.0, minimum)
                        .is_ok()
                    {
                        transaction.reason = Some("split".to_owned());
                        transaction.output = Some(*output);
                        if let Some(side) = focus {
                            stage.0.focus_side(*side);
                        }
                    }
                }
            }
            StageCmd::SetSplitRatio { output, ratio } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.set_split_ratio(*ratio);
                    transaction.reason = Some("split ratio".to_owned());
                    transaction.output = Some(*output);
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
                }
            }
            StageCmd::ExitOverview { output } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.return_from_overview();
                }
            }
            StageCmd::Maximize { output, window } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.maximize(*window);
                }
            }
            StageCmd::Restore { output, window } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.restore_floating(*window);
                }
            }
            StageCmd::ToggleMaximize { output, window } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    if matches!(stage.0.mode, StageMode::Single(current) if current == *window) {
                        stage.0.restore_floating(*window);
                    } else {
                        stage.0.maximize(*window);
                    }
                }
            }
            StageCmd::OpenFromOverview { output, window } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.return_from_overview();
                    stage.0.focus_floating(*window);
                    animate.write(super::AnimateForeground(*output));
                }
            }
            StageCmd::RestoreSplitFromOverview {
                output,
                first,
                second,
                ratio,
                focused,
            } => {
                if let (Ok(mut stage), Ok(area)) = (stages.get_mut(*output), areas.get(*output)) {
                    let minimum = |candidate| {
                        hints.get(candidate).map_or(0.0, |hints| {
                            if area.0.height > area.0.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            }
                        })
                    };
                    if stage
                        .0
                        .enter_split(*first, *second, *ratio, true, area.0, minimum)
                        .is_ok()
                    {
                        transaction.reason = Some("overview split".to_owned());
                        transaction.output = Some(*output);
                        stage.0.focus_side(*focused);
                    }
                }
            }
            StageCmd::SwitcherSelect { output, window } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.focus_floating(*window);
                    if let Some(index) = stage
                        .0
                        .recents
                        .iter()
                        .position(|item| item.contains(*window))
                    {
                        stage.0.select_recent(index);
                    }
                    animate.write(super::AnimateForeground(*output));
                }
            }
            StageCmd::SwitchRelative { output, next } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.switch_relative(*next);
                    animate.write(super::AnimateForeground(*output));
                }
            }
            StageCmd::SelectRecent { output, index } => {
                if let Ok(mut stage) = stages.get_mut(*output) {
                    stage.0.select_recent(*index);
                    animate.write(super::AnimateForeground(*output));
                }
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
                if let (Ok(area), Ok(canvas)) = (areas.get(*output), targets.get(*window)) {
                    if let Ok(mut viewport) = viewports.get_mut(*output) {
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
            }
            StageCmd::Raise { output: _, window } => {
                let max = stacking.iter().map(|(_, stack)| stack.0).max().unwrap_or(0);
                if let Ok((_, mut stack)) = stacking.get_mut(*window) {
                    stack.set_if_neq(Stacking(max.saturating_add(1)));
                }
            }
            StageCmd::Preview {
                output: _,
                window,
                preview,
            } => match preview {
                Some(preview) => {
                    commands.entity(*window).insert(*preview);
                }
                None => {
                    commands.entity(*window).remove::<SnapPreview>();
                }
            },
        }
    }
}

pub fn apply_layout_commands(
    mut commands: Commands,
    mut messages: MessageReader<super::input::LayoutCmd>,
    mut windows: Query<(&mut CanvasRect, &mut TargetRect, Option<&TargetStates>)>,
    mut viewports: Query<&mut CanvasViewport>,
    areas: Query<&WorkArea>,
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
                if let Ok((mut canvas, mut current, _)) = windows.get_mut(*window) {
                    let canvas_rect = crate::geometry::Rect::new(
                        target.x + viewport.x,
                        target.y + viewport.y,
                        target.width,
                        target.height,
                    );
                    canvas.set_if_neq(CanvasRect(canvas_rect));
                    current.set_if_neq(TargetRect(*target));
                }
                match preview {
                    Some(preview) => {
                        commands.entity(*window).insert(*preview);
                    }
                    None => {
                        commands.entity(*window).remove::<SnapPreview>();
                    }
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
                None => {
                    commands.entity(*window).remove::<SnapPreview>();
                }
            },
            super::input::LayoutCmd::CenterWindow { output, window } => {
                let Ok(area) = areas.get(*output).map(|area| area.0) else {
                    continue;
                };
                let target = windows.get_mut(*window).ok().map(|(_, target, _)| target.0);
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
                if let Ok((mut canvas, mut current, _)) = windows.get_mut(*window) {
                    let canvas_rect = crate::geometry::Rect::new(
                        target.x + viewport.x,
                        target.y + viewport.y,
                        target.width,
                        target.height,
                    );
                    canvas.set_if_neq(CanvasRect(canvas_rect));
                    current.set_if_neq(TargetRect(*target));
                }
                commands.entity(*window).remove::<SnapPreview>();
            }
        }
    }
}

#[allow(dead_code)]
fn _side_to_focus(side: Side) -> Option<Side> {
    Some(side)
}

/// Keeps the projection used by rendering/configure in sync with the stage.
pub fn derive_window_states(
    stages: Query<&OutputStage>,
    mut windows: Query<(
        Entity,
        &OnOutput,
        Option<&crate::components::ParentWindow>,
        Option<&crate::components::WantsFullscreen>,
        &mut TargetStates,
    )>,
) {
    for (entity, output, parent, wants, mut states) in &mut windows {
        let Ok(stage) = stages.get(output.0) else {
            continue;
        };
        let mut root = entity;
        if let Some(parent) = parent {
            root = parent.0;
        }
        let (activated, suspended) = match &stage.0.mode {
            StageMode::Canvas => (true, false),
            StageMode::Single(focused) => (root == *focused, root != *focused),
            StageMode::Split { first, second, .. } => {
                let visible = root == *first || root == *second;
                (visible, !visible)
            }
            StageMode::Overview { .. } => (false, true),
        };
        let fullscreen = wants.is_some_and(|wants| wants.0);
        states.set_if_neq(TargetStates {
            activated,
            suspended,
            fullscreen,
            maximized: matches!(&stage.0.mode, StageMode::Single(focused) if *focused == root)
                && !fullscreen,
            tiled: matches!(&stage.0.mode, StageMode::Split { first, second, .. } if root == *first || root == *second),
            ..*states
        });
    }
}
