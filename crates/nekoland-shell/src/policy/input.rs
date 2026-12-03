//! Input policies: recognisers feed internal commands; they do not mutate stage
//! or layout directly (02 R-ECS-7 – R-ECS-10).

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    components::{
        InputDevices, LayoutRect, OnOutput, OutputMode, OutputStage, SizeHints, SnapPreview,
        Stacking, TargetStates, WorkArea,
    },
    geometry::{Point, Rect},
    gesture::{TouchPhase, TouchSample, TouchSlot},
    ops::{Op, TimerKey},
    stage::{Side, StageMode},
    ui::{Density, InputKind, UiMetrics},
};

use super::{
    CanvasPan, DividerDrag, EdgeGestureStart, GestureSource, Gestures, OwnedPointer, OwnedTouch,
    StageCmd, SwipeMsg, TouchpadState, WindowDrag, WindowDragKind, recognizer,
};

#[derive(Message, Debug, Clone, PartialEq)]
pub enum LayoutCmd {
    MoveWindow {
        output: Entity,
        window: Entity,
        canvas: Rect,
        target: Rect,
        preview: Option<SnapPreview>,
        redraw: bool,
    },
    Preview {
        window: Entity,
        preview: Option<SnapPreview>,
        output: Entity,
    },
    CenterWindow {
        output: Entity,
        window: Entity,
    },
    Restore {
        output: Entity,
        window: Entity,
        target: Rect,
    },
}

#[derive(Message, Debug, Clone, PartialEq)]
pub enum InputCmd {
    Op(Op),
    ArmTimer(TimerKey, std::time::Duration),
    DisarmTimer(TimerKey),
    ShowSystemMsg(super::SystemMsg),
}

#[derive(SystemParam)]
pub struct TouchParams<'w, 's> {
    touches: MessageReader<'w, 's, OwnedTouch>,
    gestures: ResMut<'w, Gestures>,
    config: Res<'w, crate::ShellConfig>,
    devices: Res<'w, InputDevices>,
    clock: Res<'w, crate::time::FrameClock>,
    panel: ResMut<'w, crate::ControlCenter>,
    notification_panel: ResMut<'w, crate::system::NotificationPanel>,
    reveal: ResMut<'w, crate::system::StatusBarReveal>,
    launchpad: ResMut<'w, crate::apps::Launchpad>,
    edge: ResMut<'w, EdgeGestureStart>,
    outputs: Query<'w, 's, Entity, With<OutputStage>>,
    modes: Query<'w, 's, &'static OutputMode>,
    stages: Query<'w, 's, &'static OutputStage>,
    areas: Query<'w, 's, &'static WorkArea>,
    window_list: ResMut<'w, crate::components::WindowListState>,
    windows: Query<
        'w,
        's,
        (
            Entity,
            &'static LayoutRect,
            Option<&'static OnOutput>,
            Option<&'static TargetStates>,
            Option<&'static SizeHints>,
        ),
    >,
    stacking: Query<'w, 's, (Entity, &'static Stacking)>,
    stage_cmds: MessageWriter<'w, StageCmd>,
    layout_cmds: MessageWriter<'w, LayoutCmd>,
    input_cmds: MessageWriter<'w, InputCmd>,
}

pub fn record_touch_contacts(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: ResMut<Gestures>,
) {
    for touch in touches.read() {
        match touch.phase {
            TouchPhase::Down => {
                gestures.active.retain(|entry| entry.slot != touch.slot);
                gestures.active.push(touch.clone());
            }
            TouchPhase::Motion => {
                if let Some(entry) = gestures
                    .active
                    .iter_mut()
                    .find(|entry| entry.slot == touch.slot)
                {
                    entry.pos = touch.pos;
                    entry.time = touch.time;
                }
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                gestures.active.retain(|entry| entry.slot != touch.slot);
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
pub fn begin_touch_gestures(params: TouchParams) {
    let TouchParams {
        mut touches,
        mut gestures,
        config,
        devices,
        clock: _,
        panel,
        notification_panel,
        mut reveal,
        launchpad: _,
        mut edge,
        outputs,
        modes,
        stages,
        areas,
        window_list: _,
        windows,
        stacking,
        mut stage_cmds,
        mut layout_cmds,
        mut input_cmds,
    } = params;
    let fallback = outputs.iter().next();
    for touch in touches.read() {
        if touch.phase != TouchPhase::Down {
            continue;
        }
        let display = modes
            .get(touch.output)
            .or_else(|_| modes.get(fallback.unwrap_or(Entity::PLACEHOLDER)))
            .map(|mode| mode.logical_size())
            .unwrap_or(crate::geometry::Size::new(800.0, 600.0));
        if recognizer::has_active_gesture(&gestures) && gestures.active.len() > 1 {
            continue;
        }
        let input = TouchSample {
            slot: touch.slot,
            phase: touch.phase,
            pos: touch.pos,
            time: touch.time,
        };
        if let Some(edge_kind) = recognizer::edge_at(display, &config.0.gestures, touch.pos)
            && gestures.active.len() == 1
        {
            match edge_kind {
                recognizer::EdgeKind::Bottom => {
                    let mut gesture =
                        crate::gesture::BottomEdgeGesture::new(display, &config.0.gestures);
                    gesture.begin(input);
                    gestures.bottom = Some((touch.slot, gesture));
                    gestures.touchpad = None;
                    continue;
                }
                recognizer::EdgeKind::Right => {
                    let mut gesture = crate::gesture::RightEdgeGesture::new(360.0);
                    gesture.begin(input, notification_panel.open, notification_panel.progress);
                    gestures.right = Some((touch.slot, gesture));
                    gestures.touchpad = None;
                    continue;
                }
                recognizer::EdgeKind::Top => {
                    let mut gesture = crate::gesture::TopEdgeGesture::new(display.height * 0.7);
                    let start = if edge.output == Some(touch.output) {
                        (edge.open, edge.progress)
                    } else {
                        (panel.open, panel.progress)
                    };
                    if !start.0 {
                        let fullscreen = windows.iter().any(|(window, _, on, states, _)| {
                            on.is_some_and(|on| on.0 == touch.output)
                                && states.is_some_and(|states| states.fullscreen)
                                && window != Entity::PLACEHOLDER
                        });
                        if fullscreen {
                            reveal.visible = true;
                            input_cmds.write(InputCmd::ArmTimer(
                                TimerKey::StatusBarReveal,
                                std::time::Duration::from_secs(3),
                            ));
                        }
                    }
                    *edge = EdgeGestureStart {
                        output: Some(touch.output),
                        open: start.0,
                        progress: start.1,
                    };
                    gesture.begin_at(input, start.0, start.1);
                    gestures.top = Some((touch.slot, gesture));
                    gestures.touchpad = None;
                    continue;
                }
            }
        }
        let metrics = UiMetrics::of(Density::resolve(
            &config.0,
            devices
                .touchscreens
                .values()
                .any(|mapped| *mapped == touch.output),
            false,
        ));
        let stage = stages.get(touch.output).ok().map(|stage| &stage.0.mode);
        let area = areas.get(touch.output).map(|area| area.0).ok();
        if let (Some(stage), Some(area)) = (stage, area)
            && let Some(divider) = recognizer::divider_begin(stage, area, touch.pos)
        {
            gestures.divider = Some(DividerDrag {
                source: GestureSource::Touch(touch.slot),
                output: touch.output,
                vertical: divider.vertical,
                position: touch.pos,
            });
            gestures.touchpad = None;
            continue;
        }
        let drag = window_drag_at(
            &windows,
            &stages,
            &stacking,
            metrics,
            touch.output,
            GestureSource::Touch(touch.slot),
            touch.pos,
        );
        if let Some(drag) = drag {
            gestures.window_drag = Some(drag);
            gestures.touchpad = None;
            stage_cmds.write(StageCmd::FocusFloating {
                output: touch.output,
                window: drag.window,
            });
            stage_cmds.write(StageCmd::Raise {
                output: touch.output,
                window: drag.window,
            });
            layout_cmds.write(LayoutCmd::Preview {
                window: drag.window,
                preview: None,
                output: touch.output,
            });
            continue;
        }
        if gestures.active.len() >= 4 && gestures.swipe.is_none() {
            let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
            let can_upgrade = gestures.canvas.as_ref().is_none_or(|canvas| {
                let delta = centroid_now - canvas.start;
                (delta.x * delta.x + delta.y * delta.y).sqrt() <= 10.0
            });
            if can_upgrade {
                gestures.canvas = None;
                gestures.swipe = Some(crate::gesture::FourFingerGesture::begin(
                    TouchSample {
                        slot: touch.slot,
                        phase: touch.phase,
                        pos: centroid_now,
                        time: touch.time,
                    },
                    gestures.active.len() as u32,
                    display,
                    &config.0.gestures,
                ));
                gestures.swipe_from_touch = true;
                gestures.touchpad = None;
            }
            continue;
        }
        if gestures.active.len() >= 3 {
            let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
            gestures.canvas = Some(CanvasPan {
                slots: gestures.active.iter().map(|entry| entry.slot).collect(),
                start: centroid_now,
                last: centroid_now,
            });
            gestures.touchpad = None;
            continue;
        }
        if gestures.canvas.is_none() {
            gestures.touchpad = Some(TouchpadState {
                slot: touch.slot,
                start: touch.pos,
                last: touch.pos,
                started: touch.time,
                moved: false,
            });
        }
        let _ = input_cmds;
    }
}

#[allow(clippy::too_many_lines)]
pub fn update_touch_gestures(params: TouchParams) {
    let TouchParams {
        mut touches,
        mut gestures,
        config,
        devices: _,
        clock,
        mut panel,
        mut notification_panel,
        reveal: _,
        mut launchpad,
        edge: _,
        outputs: _,
        modes: _,
        stages,
        areas,
        mut window_list,
        windows,
        stacking: _,
        mut stage_cmds,
        mut layout_cmds,
        mut input_cmds,
    } = params;
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        if let Some(drag) = gestures
            .window_drag
            .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
        {
            update_window_drag(
                drag,
                touch.pos,
                &windows,
                &stages,
                &areas,
                &mut stage_cmds,
                &mut layout_cmds,
            );
            continue;
        }
        if let Some(mut drag) = gestures
            .divider
            .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
        {
            drag.position = touch.pos;
            if let Ok(area) = areas.get(touch.output).map(|area| area.0) {
                let position = if drag.vertical {
                    touch.pos.y
                } else {
                    touch.pos.x
                };
                stage_cmds.write(StageCmd::SetSplitRatio {
                    output: drag.output,
                    ratio: crate::stage::nearest_ratio(area, position, drag.vertical),
                });
            }
            gestures.divider = Some(drag);
            continue;
        }
        if gestures.swipe_from_touch && gestures.active.len() >= 3 {
            let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
            let sample = TouchSample {
                slot: gestures
                    .active
                    .first()
                    .map(|entry| entry.slot)
                    .unwrap_or(touch.slot),
                phase: touch.phase,
                pos: centroid_now,
                time: touch.time,
            };
            if let Some(gesture) = gestures.swipe.as_mut()
                && let Some(progress) = gesture.update(sample)
            {
                input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
                match progress.kind {
                    crate::gesture::GestureKind::Launchpad => {
                        launchpad.set_progress(progress.progress);
                    }
                    crate::gesture::GestureKind::WindowList => {
                        window_list.progress = progress.progress.clamp(0.0, 1.0);
                    }
                    _ => {}
                }
            }
            continue;
        }
        if gestures
            .bottom
            .as_ref()
            .is_some_and(|(slot, _)| *slot == touch.slot)
        {
            let sample = TouchSample {
                slot: touch.slot,
                phase: touch.phase,
                pos: touch.pos,
                time: touch.time,
            };
            if let Some((_, gesture)) = gestures.bottom.as_mut()
                && let Some(progress) = gesture.update(sample)
            {
                input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
                match progress.kind {
                    crate::gesture::GestureKind::Launchpad => {
                        launchpad.set_progress(progress.progress);
                    }
                    crate::gesture::GestureKind::WindowList => {
                        window_list.progress = progress.progress.clamp(0.0, 1.0);
                    }
                    _ => {}
                }
            }
            if gestures
                .bottom
                .as_ref()
                .is_some_and(|(_, gesture)| gesture.should_arm_pause())
            {
                input_cmds.write(InputCmd::ArmTimer(
                    TimerKey::GesturePause(touch.slot.0 as u64),
                    std::time::Duration::from_millis(config.0.gestures.pause_time_ms as u64),
                ));
            }
            continue;
        }
        if gestures
            .top
            .as_ref()
            .is_some_and(|(slot, _)| *slot == touch.slot)
        {
            let sample = TouchSample {
                slot: touch.slot,
                phase: touch.phase,
                pos: touch.pos,
                time: touch.time,
            };
            if let Some((_, gesture)) = gestures.top.as_mut()
                && let Some(progress) = gesture.update(sample)
            {
                input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
                panel.set_if_neq(crate::ControlCenter {
                    open: false,
                    progress: progress.progress.clamp(0.0, 1.0),
                    opened_by: InputKind::Touch,
                    ..*panel
                });
            }
            continue;
        }
        if gestures
            .right
            .as_ref()
            .is_some_and(|(slot, _)| *slot == touch.slot)
        {
            let sample = TouchSample {
                slot: touch.slot,
                phase: touch.phase,
                pos: touch.pos,
                time: touch.time,
            };
            if let Some((_, gesture)) = gestures.right.as_mut()
                && let Some(progress) = gesture.update(sample)
            {
                input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
                notification_panel.set_if_neq(crate::system::NotificationPanel {
                    open: false,
                    progress: progress.progress.clamp(0.0, 1.0),
                    opened_by: InputKind::Touch,
                    ..notification_panel.clone()
                });
            }
            continue;
        }
        if gestures
            .canvas
            .as_ref()
            .is_some_and(|canvas| canvas.slots.contains(&touch.slot))
        {
            let centroid_now = centroid(&gestures.active).unwrap_or(touch.pos);
            if let Some(canvas) = gestures.canvas.as_mut() {
                let delta = centroid_now - canvas.last;
                canvas.last = centroid_now;
                if delta.x.abs() > 0.01 || delta.y.abs() > 0.01 {
                    stage_cmds.write(StageCmd::PanCanvas {
                        output: touch.output,
                        delta,
                    });
                }
            }
            continue;
        }
        if let Some(pad) = gestures.touchpad.as_mut()
            && pad.slot == touch.slot
        {
            let total =
                ((touch.pos.x - pad.start.x).powi(2) + (touch.pos.y - pad.start.y).powi(2)).sqrt();
            if total > 8.0 {
                pad.moved = true;
            }
            if pad.moved
                && (touch.pos.x - pad.last.x).abs() + (touch.pos.y - pad.last.y).abs() > 0.0
            {
                input_cmds.write(InputCmd::Op(Op::PointerMotion {
                    output: touch.output,
                    dx: touch.pos.x - pad.last.x,
                    dy: touch.pos.y - pad.last.y,
                }));
            }
            pad.last = touch.pos;
        }
        let _ = clock;
        let _ = launchpad;
    }
}

#[allow(clippy::too_many_lines)]
pub fn end_touch_gestures(params: TouchParams) {
    let TouchParams {
        mut touches,
        mut gestures,
        config,
        devices: _,
        clock,
        mut panel,
        mut notification_panel,
        reveal: _,
        mut launchpad,
        edge: _,
        outputs,
        modes,
        stages,
        areas,
        window_list: _,
        windows,
        stacking: _,
        mut stage_cmds,
        mut layout_cmds,
        mut input_cmds,
    } = params;
    for touch in touches.read() {
        if !matches!(touch.phase, TouchPhase::Up | TouchPhase::Cancel) {
            continue;
        }
        if touch.phase == TouchPhase::Cancel {
            if gestures
                .window_drag
                .is_some_and(|drag| drag.source == GestureSource::Touch(touch.slot))
            {
                gestures.window_drag = None;
                layout_cmds.write(LayoutCmd::Preview {
                    window: Entity::PLACEHOLDER,
                    preview: None,
                    output: touch.output,
                });
            }
            gestures.divider = gestures
                .divider
                .filter(|drag| drag.source != GestureSource::Touch(touch.slot));
            if gestures
                .touchpad
                .as_ref()
                .is_some_and(|pad| pad.slot == touch.slot)
            {
                gestures.touchpad = None;
            }
            gestures.right = gestures
                .right
                .take()
                .filter(|(slot, _)| *slot != touch.slot);
            if gestures.swipe_from_touch {
                gestures.swipe = None;
                gestures.swipe_from_touch = false;
            }
            if let Some(canvas) = gestures.canvas.as_mut() {
                canvas.slots.retain(|slot| *slot != touch.slot);
                if canvas.slots.is_empty() {
                    gestures.canvas = None;
                }
            }
            continue;
        }
        if let Some(drag) = gestures
            .window_drag
            .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
        {
            gestures.window_drag = None;
            finish_window_drag(
                drag,
                touch.pos,
                touch.time,
                &mut gestures.last_title_click,
                &windows,
                &stages,
                &areas,
                &mut stage_cmds,
                &mut layout_cmds,
            );
            continue;
        }
        if let Some(drag) = gestures
            .divider
            .filter(|drag| drag.source == GestureSource::Touch(touch.slot))
        {
            gestures.divider = None;
            if let Ok(area) = areas.get(drag.output).map(|area| area.0) {
                let position = if drag.vertical {
                    drag.position.y
                } else {
                    drag.position.x
                };
                if let Some(keep) = crate::stage::leaves_split(area, position, drag.vertical) {
                    let mode = stages
                        .get(drag.output)
                        .ok()
                        .map(|stage| stage.0.mode.clone());
                    if let Some(StageMode::Split { first, second, .. }) = mode {
                        let keep = match keep {
                            crate::stage::Side::First => first,
                            crate::stage::Side::Second => second,
                        };
                        stage_cmds.write(StageCmd::LeaveSplit {
                            output: drag.output,
                            keep,
                        });
                    }
                } else {
                    stage_cmds.write(StageCmd::SetSplitRatio {
                        output: drag.output,
                        ratio: crate::stage::nearest_ratio(area, position, drag.vertical),
                    });
                }
            }
            continue;
        }
        if gestures.swipe_from_touch {
            if let Some(gesture) = gestures.swipe.take() {
                let overview = stages
                    .get(touch.output)
                    .is_ok_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview);
                let kind = gesture.finish(&config.0.gestures, launchpad.open, overview);
                apply_gesture_kind(kind, touch.output, &mut stage_cmds, &mut launchpad);
            }
            gestures.swipe_from_touch = false;
            gestures.canvas = None;
        }
        if let Some((slot, mut gesture)) = gestures.bottom.take() {
            if slot == touch.slot {
                let kind = gesture.finish(
                    &config.0.gestures,
                    stages
                        .get(touch.output)
                        .map(|stage| stage.0.mode.kind())
                        .unwrap_or(crate::stage::StageKind::Canvas),
                );
                apply_gesture_kind(kind, touch.output, &mut stage_cmds, &mut launchpad);
            } else {
                gestures.bottom = Some((slot, gesture));
            }
        }
        if let Some((slot, mut gesture)) = gestures.top.take() {
            if slot == touch.slot {
                let display = modes
                    .get(touch.output)
                    .map(|mode| mode.logical_size())
                    .unwrap_or(crate::geometry::Size::new(800.0, 600.0));
                let open = gesture.finish(&config.0.gestures, display.height * 0.7);
                panel.set_if_neq(crate::ControlCenter {
                    open,
                    progress: if open { 1.0 } else { 0.0 },
                    opened_by: InputKind::Touch,
                    ..*panel
                });
            } else {
                gestures.top = Some((slot, gesture));
            }
        }
        if let Some((slot, mut gesture)) = gestures.right.take() {
            if slot == touch.slot {
                let open = gesture.finish(&config.0.gestures, 360.0);
                notification_panel.set_if_neq(crate::system::NotificationPanel {
                    open,
                    progress: if open { 1.0 } else { 0.0 },
                    opened_by: InputKind::Touch,
                    ..notification_panel.clone()
                });
            } else {
                gestures.right = Some((slot, gesture));
            }
        }
        if let Some(pad) = gestures.touchpad.take()
            && pad.slot == touch.slot
            && !pad.moved
            && clock.now.saturating_sub(pad.started) <= std::time::Duration::from_millis(450)
        {
            input_cmds.write(InputCmd::Op(Op::PointerClick {
                output: touch.output,
            }));
        }
        if let Some(canvas) = gestures.canvas.as_mut() {
            canvas.slots.retain(|slot| *slot != touch.slot);
            if canvas.slots.is_empty() {
                gestures.canvas = None;
            }
        }
        input_cmds.write(InputCmd::DisarmTimer(TimerKey::GesturePause(
            touch.slot.0 as u64,
        )));
        let _ = outputs;
    }
}

#[allow(clippy::too_many_lines)]
pub fn handle_pointer_gestures(
    mut pointers: MessageReader<OwnedPointer>,
    mut gestures: ResMut<Gestures>,
    config: Res<crate::ShellConfig>,
    devices: Res<InputDevices>,
    stages: Query<&OutputStage>,
    areas: Query<&WorkArea>,
    windows: Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stacking: Query<(Entity, &Stacking)>,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut layout_cmds: MessageWriter<LayoutCmd>,
    mut input_cmds: MessageWriter<InputCmd>,
) {
    for pointer in pointers.read() {
        match pointer {
            OwnedPointer::Move { pos, .. } => {
                if let Some(drag) = gestures
                    .window_drag
                    .filter(|drag| drag.source == GestureSource::Pointer)
                {
                    update_window_drag(
                        drag,
                        *pos,
                        &windows,
                        &stages,
                        &areas,
                        &mut stage_cmds,
                        &mut layout_cmds,
                    );
                } else if let Some(mut drag) = gestures
                    .divider
                    .filter(|drag| drag.source == GestureSource::Pointer)
                {
                    drag.position = *pos;
                    gestures.divider = Some(drag);
                }
            }
            OwnedPointer::Button {
                output,
                pos,
                button: _,
                pressed,
            } => {
                if *pressed {
                    if gestures.window_drag.is_some() || gestures.divider.is_some() {
                        continue;
                    }
                    let metrics = UiMetrics::of(Density::resolve(
                        &config.0,
                        devices
                            .touchscreens
                            .values()
                            .any(|mapped| *mapped == *output),
                        false,
                    ));
                    if let Ok(area) = areas.get(*output).map(|area| area.0)
                        && let Ok(stage) = stages.get(*output)
                        && let Some(divider) = recognizer::divider_begin(&stage.0.mode, area, *pos)
                    {
                        gestures.divider = Some(DividerDrag {
                            source: GestureSource::Pointer,
                            output: *output,
                            vertical: divider.vertical,
                            position: *pos,
                        });
                        continue;
                    }
                    if let Some(drag) = window_drag_at(
                        &windows,
                        &stages,
                        &stacking,
                        metrics,
                        *output,
                        GestureSource::Pointer,
                        *pos,
                    ) {
                        gestures.window_drag = Some(drag);
                        stage_cmds.write(StageCmd::FocusFloating {
                            output: *output,
                            window: drag.window,
                        });
                        stage_cmds.write(StageCmd::Raise {
                            output: *output,
                            window: drag.window,
                        });
                    }
                } else {
                    if let Some(drag) = gestures
                        .window_drag
                        .filter(|drag| drag.source == GestureSource::Pointer)
                    {
                        gestures.window_drag = None;
                        finish_window_drag(
                            drag,
                            *pos,
                            std::time::Duration::ZERO,
                            &mut gestures.last_title_click,
                            &windows,
                            &stages,
                            &areas,
                            &mut stage_cmds,
                            &mut layout_cmds,
                        );
                    }
                    if let Some(drag) = gestures
                        .divider
                        .filter(|drag| drag.source == GestureSource::Pointer)
                    {
                        gestures.divider = None;
                        finish_divider_drag(drag, &stages, &areas, &mut stage_cmds);
                    }
                }
            }
            OwnedPointer::Axis { output, delta } => {
                stage_cmds.write(StageCmd::PanCanvas {
                    output: *output,
                    delta: *delta,
                });
                input_cmds.write(InputCmd::DisarmTimer(TimerKey::GesturePause(0)));
            }
        }
    }
}

pub fn handle_touchpad_swipes(
    mut swipes: MessageReader<SwipeMsg>,
    mut gestures: ResMut<Gestures>,
    config: Res<crate::ShellConfig>,
    clock: Res<crate::time::FrameClock>,
    outputs: Query<Entity, With<OutputStage>>,
    modes: Query<&OutputMode>,
    stages: Query<&OutputStage>,
    mut launchpad: ResMut<crate::apps::Launchpad>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut input_cmds: MessageWriter<InputCmd>,
) {
    let output = outputs.iter().next().unwrap_or(Entity::PLACEHOLDER);
    for message in swipes.read() {
        match message {
            SwipeMsg::Begin { output, fingers } => {
                gestures.touchpad_fingers = *fingers;
                gestures.swipe_pos = Point::ZERO;
                gestures.swipe_from_touch = false;
                if *fingers >= 4 {
                    let display = modes
                        .get(*output)
                        .map(|mode| mode.logical_size())
                        .unwrap_or(crate::geometry::Size::new(800.0, 600.0));
                    gestures.swipe = Some(crate::gesture::FourFingerGesture::begin(
                        TouchSample {
                            slot: TouchSlot(0),
                            phase: TouchPhase::Down,
                            pos: Point::ZERO,
                            time: clock.now,
                        },
                        *fingers,
                        display,
                        &config.0.gestures,
                    ));
                } else {
                    gestures.swipe = None;
                }
            }
            SwipeMsg::Update { dx, dy, time } => {
                gestures.swipe_pos.x += dx;
                gestures.swipe_pos.y += dy;
                if gestures.touchpad_fingers == 3 {
                    stage_cmds.write(StageCmd::PanCanvas {
                        output,
                        delta: Point::new(*dx, *dy),
                    });
                } else if gestures.touchpad_fingers >= 4 {
                    let swipe_pos = gestures.swipe_pos;
                    if let Some(gesture) = gestures.swipe.as_mut()
                        && let Some(progress) = gesture.update(TouchSample {
                            slot: TouchSlot(0),
                            phase: TouchPhase::Motion,
                            pos: swipe_pos,
                            time: *time,
                        })
                    {
                        match progress.kind {
                            crate::gesture::GestureKind::Launchpad => {
                                launchpad.set_progress(progress.progress);
                            }
                            crate::gesture::GestureKind::WindowList => {
                                window_list.progress = progress.progress.clamp(0.0, 1.0);
                            }
                            _ => {}
                        }
                        input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
                    }
                }
            }
            SwipeMsg::End { cancelled } => {
                let fingers = gestures.touchpad_fingers;
                gestures.touchpad_fingers = 0;
                if fingers >= 4 && !cancelled {
                    if let Some(gesture) = gestures.swipe.take() {
                        let overview = stages.get(output).is_ok_and(|stage| {
                            stage.0.mode.kind() == crate::stage::StageKind::Overview
                        });
                        let kind = gesture.finish(&config.0.gestures, launchpad.open, overview);
                        apply_gesture_kind(kind, output, &mut stage_cmds, &mut launchpad);
                    }
                } else if *cancelled {
                    gestures.swipe = None;
                }
                if gestures.swipe.is_none() {
                    let open = launchpad.open;
                    launchpad.set_progress(if open { 1.0 } else { 0.0 });
                    let overview = stages.get(output).is_ok_and(|stage| {
                        stage.0.mode.kind() == crate::stage::StageKind::Overview
                    });
                    window_list.progress = if overview { 1.0 } else { 0.0 };
                }
            }
        }
    }
}

fn finish_divider_drag(
    drag: DividerDrag,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    stage_cmds: &mut MessageWriter<StageCmd>,
) {
    let Ok(area) = areas.get(drag.output).map(|area| area.0) else {
        return;
    };
    let position = if drag.vertical {
        drag.position.y
    } else {
        drag.position.x
    };
    if let Some(side) = crate::stage::leaves_split(area, position, drag.vertical) {
        if let Ok(stage) = stages.get(drag.output)
            && let StageMode::Split { first, second, .. } = stage.0.mode
        {
            let keep = match side {
                crate::stage::Side::First => first,
                crate::stage::Side::Second => second,
            };
            stage_cmds.write(StageCmd::LeaveSplit {
                output: drag.output,
                keep,
            });
        }
    } else {
        stage_cmds.write(StageCmd::SetSplitRatio {
            output: drag.output,
            ratio: crate::stage::nearest_ratio(area, position, drag.vertical),
        });
    }
}

fn apply_gesture_kind(
    kind: crate::gesture::GestureKind,
    output: Entity,
    stage_cmds: &mut MessageWriter<StageCmd>,
    launchpad: &mut crate::apps::Launchpad,
) {
    match kind {
        crate::gesture::GestureKind::Launchpad => {
            launchpad.open = !launchpad.open;
            launchpad.set_progress(if launchpad.open { 1.0 } else { 0.0 });
            if launchpad.open {
                launchpad.opened_by = InputKind::Touch;
                launchpad.search_focus = true;
                launchpad.page = 0;
                launchpad.context_app = None;
            } else {
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
        }
        crate::gesture::GestureKind::WindowList => {
            stage_cmds.write(StageCmd::ShowOverview { output });
        }
        crate::gesture::GestureKind::PreviousApp => {
            stage_cmds.write(StageCmd::SwitchRelative {
                output,
                next: false,
            });
        }
        crate::gesture::GestureKind::NextApp => {
            stage_cmds.write(StageCmd::SwitchRelative { output, next: true });
        }
        _ => {}
    }
}

fn centroid(touches: &[OwnedTouch]) -> Option<Point> {
    if touches.is_empty() {
        return None;
    }
    let mut sum = Point::ZERO;
    for touch in touches {
        sum.x += touch.pos.x;
        sum.y += touch.pos.y;
    }
    Some(Point::new(
        sum.x / touches.len() as f64,
        sum.y / touches.len() as f64,
    ))
}

fn window_drag_at(
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stages: &Query<&OutputStage>,
    stacking: &Query<(Entity, &Stacking)>,
    metrics: UiMetrics,
    output: Entity,
    source: GestureSource,
    point: Point,
) -> Option<WindowDrag> {
    let stacks: Vec<(Entity, u32)> = stacking
        .iter()
        .map(|(entity, stack)| (entity, stack.0))
        .collect();
    let mut candidates: Vec<(Entity, Rect, u32, bool)> = windows
        .iter()
        .filter_map(|(entity, rect, on, states, _)| {
            if on.is_none_or(|on| on.0 != output) {
                return None;
            }
            let stack = stacks
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map_or(0, |(_, stack)| *stack);
            Some((
                entity,
                rect.0,
                stack,
                states.is_some_and(|states| states.fullscreen),
            ))
        })
        .collect();
    candidates.sort_by_key(|(entity, _, stack, _)| (*stack, *entity));
    for (window, rect, _, fullscreen) in candidates.into_iter().rev() {
        let Some(kind) = recognizer::title_bar_hit(rect, metrics, point, fullscreen) else {
            continue;
        };
        let canvas = stages
            .get(output)
            .ok()
            .and_then(|stage| match stage.0.mode {
                StageMode::Canvas => None,
                _ => Some(()),
            });
        let _ = canvas;
        return Some(WindowDrag {
            source,
            output,
            window,
            start: point,
            origin: rect,
            kind,
        });
    }
    None
}

fn update_window_drag(
    drag: WindowDrag,
    point: Point,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
) {
    let mut recognizer = recognizer::WindowDragRecognizer::begin(drag);
    let update = recognizer.update(point);
    let mut preview = None;
    if drag.kind == WindowDragKind::Move
        && let Ok(area) = areas.get(drag.output).map(|area| area.0)
    {
        preview = snap_preview(stages, windows, drag, point, area);
    }
    layout_cmds.write(LayoutCmd::MoveWindow {
        output: drag.output,
        window: drag.window,
        canvas: update.rect,
        target: update.rect,
        preview,
        redraw: true,
    });
    if drag.kind == WindowDragKind::Move
        && let Ok(area) = areas.get(drag.output).map(|area| area.0)
        && point.y <= area.y + 24.0
    {
        stage_cmds.write(StageCmd::Maximize {
            output: drag.output,
            window: drag.window,
        });
    }
}

fn snap_preview(
    stages: &Query<&OutputStage>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    drag: WindowDrag,
    point: Point,
    area: Rect,
) -> Option<SnapPreview> {
    let stage = stages.get(drag.output).ok()?;
    let minimum = |candidate: Entity| {
        windows
            .get(candidate)
            .ok()
            .and_then(|(_, _, _, _, hints)| {
                hints.map(|hints| {
                    if area.height > area.width {
                        hints.min.height
                    } else {
                        hints.min.width
                    }
                })
            })
            .unwrap_or(0.0)
    };
    if point.x <= area.x + 24.0 && stage.0.snap_fits(drag.window, true, area, minimum) {
        Some(SnapPreview {
            window: drag.window,
            left: true,
            maximized: false,
        })
    } else if point.x >= area.x + area.width - 24.0
        && stage.0.snap_fits(drag.window, false, area, minimum)
    {
        Some(SnapPreview {
            window: drag.window,
            left: false,
            maximized: false,
        })
    } else if point.y <= area.y + 24.0 {
        Some(SnapPreview {
            window: drag.window,
            left: false,
            maximized: true,
        })
    } else {
        None
    }
}

fn finish_window_drag(
    drag: WindowDrag,
    end: Point,
    now: std::time::Duration,
    last_title_click: &mut Option<(Entity, Point, std::time::Duration)>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
) {
    let finish = recognizer::WindowDragRecognizer::begin(drag).finish(end);
    layout_cmds.write(LayoutCmd::Preview {
        window: drag.window,
        preview: None,
        output: drag.output,
    });
    if drag.kind != WindowDragKind::Move {
        return;
    }
    if finish.distance <= 10.0 {
        let double = last_title_click.is_some_and(|(window, at, when)| {
            window == drag.window
                && now.saturating_sub(when) <= std::time::Duration::from_millis(300)
                && (at.x - drag.start.x).abs() < 16.0
                && (at.y - drag.start.y).abs() < 16.0
        });
        if double {
            stage_cmds.write(StageCmd::ToggleMaximize {
                output: drag.output,
                window: drag.window,
            });
            *last_title_click = None;
        } else {
            *last_title_click = Some((drag.window, drag.start, now));
            stage_cmds.write(StageCmd::FocusFloating {
                output: drag.output,
                window: drag.window,
            });
        }
        return;
    }
    if finish.delta.y > 24.0 {
        stage_cmds.write(StageCmd::Restore {
            output: drag.output,
            window: drag.window,
        });
        return;
    }
    let Ok(area) = areas.get(drag.output).map(|area| area.0) else {
        return;
    };
    if end.y <= area.y + 24.0 {
        stage_cmds.write(StageCmd::Maximize {
            output: drag.output,
            window: drag.window,
        });
        return;
    }
    let minimum = |candidate: Entity| {
        windows
            .get(candidate)
            .ok()
            .and_then(|(_, _, _, _, hints)| {
                hints.map(|hints| {
                    if area.height > area.width {
                        hints.min.height
                    } else {
                        hints.min.width
                    }
                })
            })
            .unwrap_or(0.0)
    };
    let left = end.x <= area.x + 24.0;
    let right = end.x >= area.x + area.width - 24.0;
    if left || right {
        let fits = stages
            .get(drag.output)
            .is_ok_and(|stage| stage.0.snap_fits(drag.window, left, area, minimum));
        if fits {
            stage_cmds.write(StageCmd::Snap {
                output: drag.output,
                window: drag.window,
                side: if left { Side::First } else { Side::Second },
            });
        } else {
            layout_cmds.write(LayoutCmd::Restore {
                output: drag.output,
                window: drag.window,
                target: drag.origin,
            });
        }
    }
    let _ = stages;
}
