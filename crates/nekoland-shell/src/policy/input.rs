//! Input policies: recognisers feed internal commands; they do not mutate stage
//! or layout directly (02 R-ECS-7 – R-ECS-10).

use std::time::Duration;

use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    components::{
        InputDevices, LayoutRect, OnOutput, OutputMode, OutputStage, SizeHints, SnapPreview,
        Stacking, TargetStates, TouchMode, WorkArea,
    },
    geometry::{Point, Rect},
    gesture::{GestureKind, GestureProgress, TouchPhase, TouchSample, TouchSlot},
    ops::{Op, TimerKey},
    stage::{Side, StageMode},
    ui::{Density, InputKind, SurfaceKind, UiMetrics},
};

use super::{
    CanvasPan, DividerDrag, EdgeGesture, GestureSource, MultiFingerDrag, OutputGesture,
    OutputGestureKind, OwnedPointer, OwnedTouch, PointerGestures, ResizeEdges, StageCmd, SwipeMsg,
    ThumbnailDrag, TouchpadState, UiMotionCmd, WindowDrag, WindowDragKind, recognizer,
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
    SetRotationLock(bool),
    Launchpad(LaunchpadRequest),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchpadRequest {
    Show,
    Hide,
    Toggle,
}

#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct Dismiss {
    pub output: Entity,
    pub surface: Entity,
    pub opened_by: crate::ui::InputKind,
}

#[derive(SystemParam)]
pub struct TouchParams<'w, 's> {
    touches: MessageReader<'w, 's, OwnedTouch>,
    gestures: Query<'w, 's, &'static mut OutputGesture>,
    pointer: ResMut<'w, PointerGestures>,
    config: Res<'w, crate::ShellConfig>,
    devices: Res<'w, InputDevices>,
    osk: Res<'w, crate::osk::Osk>,
    clock: Res<'w, crate::time::FrameClock>,
    panel: ResMut<'w, crate::ControlCenter>,
    notification_panel: ResMut<'w, crate::system::NotificationPanel>,
    ui_transitions: Query<
        'w,
        's,
        (
            &'static crate::ui::UiSurface,
            &'static crate::ui::UiTransition,
        ),
    >,
    reveal: ResMut<'w, crate::system::StatusBarReveal>,
    launchpad: ResMut<'w, crate::apps::Launchpad>,
    outputs: Query<'w, 's, Entity, With<OutputStage>>,
    modes: Query<'w, 's, &'static OutputMode>,
    stages: Query<'w, 's, &'static OutputStage>,
    areas: Query<'w, 's, &'static WorkArea>,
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
    thumbnails: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::components::ThumbnailRect,
            &'static OnOutput,
        ),
    >,
    stage_cmds: MessageWriter<'w, StageCmd>,
    layout_cmds: MessageWriter<'w, LayoutCmd>,
    input_cmds: MessageWriter<'w, InputCmd>,
    motion_cmds: MessageWriter<'w, UiMotionCmd>,
}

pub fn record_touch_contacts(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    devices: Res<InputDevices>,
    osk: Res<crate::osk::Osk>,
) {
    for touch in touches.read() {
        if touch.owner == crate::TouchOwner::VirtualPad || osk.touch_active(touch.slot.0) {
            continue;
        }
        let Ok(mut gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        match touch.phase {
            TouchPhase::Down if is_screen_touchpad(touch, devices.touch_mode) => {}
            TouchPhase::Down => {
                gesture.active.retain(|entry| entry.slot != touch.slot);
                gesture.active.push(touch.clone());
            }
            TouchPhase::Motion => {
                if let Some(entry) = gesture
                    .active
                    .iter_mut()
                    .find(|entry| entry.slot == touch.slot)
                {
                    entry.pos = touch.pos;
                    entry.time = touch.time;
                }
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                gesture.active.retain(|entry| entry.slot != touch.slot);
            }
        }
    }
}

fn is_screen_touchpad(touch: &OwnedTouch, mode: TouchMode) -> bool {
    mode == TouchMode::Touchpad && touch.owner == crate::TouchOwner::Stage
}

pub fn begin_touch_gestures(params: TouchParams) {
    let TouchParams {
        mut touches,
        mut gestures,
        mut pointer,
        config,
        devices,
        osk,
        clock: _,
        panel,
        notification_panel,
        ui_transitions,
        mut reveal,
        launchpad: _,
        outputs,
        modes,
        stages,
        areas,
        windows,
        stacking,
        thumbnails,
        mut stage_cmds,
        mut layout_cmds,
        mut input_cmds,
        mut motion_cmds,
    } = params;
    let fallback = outputs.iter().next();
    for touch in touches.read() {
        let start = |kind, open| {
            let progress = ui_transitions
                .iter()
                .find_map(|(surface, transition)| {
                    (surface.output == touch.output && surface.kind == kind)
                        .then_some(transition.driver.position())
                })
                .unwrap_or(if open { 1.0 } else { 0.0 });
            (open, progress)
        };
        begin_touch(
            touch,
            &mut gestures,
            &mut pointer,
            &config,
            &devices,
            &osk,
            start(SurfaceKind::ControlCenter, panel.open),
            start(SurfaceKind::NotificationCenter, notification_panel.open),
            &mut reveal,
            &modes,
            fallback,
            &stages,
            &areas,
            &windows,
            &stacking,
            &thumbnails,
            &mut stage_cmds,
            &mut layout_cmds,
            &mut input_cmds,
            &mut motion_cmds,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn begin_touch(
    touch: &OwnedTouch,
    gestures: &mut Query<&mut OutputGesture>,
    pointer: &mut PointerGestures,
    config: &crate::ShellConfig,
    devices: &InputDevices,
    osk: &crate::osk::Osk,
    panel: (bool, f64),
    notification_panel: (bool, f64),
    reveal: &mut crate::system::StatusBarReveal,
    modes: &Query<&OutputMode>,
    fallback: Option<Entity>,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stacking: &Query<(Entity, &Stacking)>,
    thumbnails: &Query<(Entity, &crate::components::ThumbnailRect, &OnOutput)>,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
    input_cmds: &mut MessageWriter<InputCmd>,
    motion_cmds: &mut MessageWriter<UiMotionCmd>,
) {
    if touch.phase != TouchPhase::Down
        || touch.owner == crate::TouchOwner::VirtualPad
        || osk.touch_active(touch.slot.0)
        || is_screen_touchpad(touch, devices.touch_mode)
    {
        return;
    }
    let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
        return;
    };
    if begin_pending_client_drag(
        touch,
        &mut output_gesture,
        pointer,
        stages,
        windows,
        stage_cmds,
        layout_cmds,
        motion_cmds,
        input_cmds,
    ) {
        return;
    }
    let display = touch_display(modes, touch.output, fallback);
    let active_len = output_gesture.active.len();
    if active_len >= 4 {
        begin_multi_finger(&mut output_gesture, touch, display, config, pointer);
        return;
    }
    if output_gesture.is_busy() {
        return;
    }
    if active_len >= 3 {
        begin_canvas_pan(&mut output_gesture, touch, pointer);
        return;
    }
    if active_len >= 2 {
        return;
    }
    if begin_thumbnail_drag(&mut output_gesture, touch, thumbnails) {
        pointer.touchpad = None;
        return;
    }
    let input = TouchSample {
        slot: touch.slot,
        phase: touch.phase,
        pos: touch.pos,
        time: touch.time,
    };
    if begin_edge(
        &mut output_gesture,
        touch,
        input,
        display,
        config,
        panel,
        notification_panel,
        reveal,
        windows,
        input_cmds,
    ) {
        pointer.touchpad = None;
        return;
    }
    let metrics = UiMetrics::of(Density::resolve(
        &config.0,
        devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == touch.output),
        false,
    ));
    if begin_divider_drag(&mut output_gesture, touch, stages, areas) {
        pointer.touchpad = None;
        return;
    }
    let drag = window_drag_at(
        windows,
        stages,
        stacking,
        metrics,
        touch.output,
        GestureSource::Touch(touch.slot),
        touch.pos,
    );
    if let Some(drag) = drag {
        output_gesture.kind = OutputGestureKind::WindowDrag(drag);
        pointer.touchpad = None;
        begin_window_drag(drag, stages, stage_cmds, layout_cmds);
        return;
    }
    if pointer.touchpad.is_none() {
        pointer.touchpad = Some(TouchpadState {
            slot: touch.slot,
            start: touch.pos,
            last: touch.pos,
            started: touch.time,
            moved: false,
        });
    }
}

fn begin_thumbnail_drag(
    output_gesture: &mut OutputGesture,
    touch: &OwnedTouch,
    thumbnails: &Query<(Entity, &crate::components::ThumbnailRect, &OnOutput)>,
) -> bool {
    let Some(window) = thumbnail_at(thumbnails, touch.output, touch.pos) else {
        return false;
    };
    output_gesture.kind = OutputGestureKind::Thumbnail(ThumbnailDrag {
        slot: touch.slot,
        window,
        start: touch.pos,
        started: touch.time,
    });
    true
}

fn begin_divider_drag(
    output_gesture: &mut OutputGesture,
    touch: &OwnedTouch,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
) -> bool {
    let stage = stages.get(touch.output).ok().map(|stage| &stage.0.mode);
    let area = areas.get(touch.output).map(|area| area.0).ok();
    let Some(divider) = stage
        .zip(area)
        .and_then(|(stage, area)| recognizer::divider_begin(stage, area, touch.pos))
    else {
        return false;
    };
    output_gesture.kind = OutputGestureKind::Divider(DividerDrag {
        source: GestureSource::Touch(touch.slot),
        output: touch.output,
        vertical: divider.vertical,
        position: touch.pos,
    });
    true
}

#[allow(clippy::too_many_arguments)]
fn begin_pending_client_drag(
    touch: &OwnedTouch,
    output_gesture: &mut OutputGesture,
    pointer: &mut PointerGestures,
    stages: &Query<&OutputStage>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
    motion_cmds: &mut MessageWriter<UiMotionCmd>,
    input_cmds: &mut MessageWriter<InputCmd>,
) -> bool {
    let Some(pending) = output_gesture.pending else {
        return false;
    };
    if pending.source != GestureSource::Touch(touch.slot) {
        return false;
    }
    let Ok((_, rect, _, _, _)) = windows.get(pending.window) else {
        return false;
    };
    let kind = match pending.kind {
        super::ClientGestureKind::Move => WindowDragKind::Move,
        super::ClientGestureKind::Resize(edges) => resize_drag_kind(edges),
    };
    let drag = WindowDrag {
        source: GestureSource::Touch(touch.slot),
        output: touch.output,
        window: pending.window,
        start: touch.pos,
        origin: rect.0,
        kind,
    };
    if let OutputGestureKind::Edge(EdgeGesture::Bottom { slot, .. }) = &output_gesture.kind {
        disarm_gesture_pause(*slot, input_cmds);
    }
    finish_ui_motion(touch.output, &mut output_gesture.motion, None, motion_cmds);
    output_gesture.pending = None;
    output_gesture.kind = OutputGestureKind::WindowDrag(drag);
    pointer.touchpad = None;
    begin_window_drag(drag, stages, stage_cmds, layout_cmds);
    true
}

fn thumbnail_at(
    thumbnails: &Query<(Entity, &crate::components::ThumbnailRect, &OnOutput)>,
    output: Entity,
    point: Point,
) -> Option<Entity> {
    thumbnails
        .iter()
        .filter(|(_, rect, on)| on.0 == output && rect.0.contains(point))
        .max_by_key(|(entity, _, _)| *entity)
        .map(|(entity, _, _)| entity)
}

fn touch_display(
    modes: &Query<&OutputMode>,
    output: Entity,
    fallback: Option<Entity>,
) -> crate::geometry::Size {
    modes
        .get(output)
        .or_else(|_| modes.get(fallback.unwrap_or(Entity::PLACEHOLDER)))
        .map(|mode| mode.logical_size())
        .unwrap_or(crate::geometry::Size::new(800.0, 600.0))
}

fn begin_multi_finger(
    output_gesture: &mut OutputGesture,
    touch: &OwnedTouch,
    display: crate::geometry::Size,
    config: &crate::ShellConfig,
    pointer: &mut PointerGestures,
) {
    let centroid_now = centroid(&output_gesture.active).unwrap_or(touch.pos);
    let can_upgrade = match &output_gesture.kind {
        OutputGestureKind::Idle => true,
        OutputGestureKind::CanvasPan(canvas) => {
            let current =
                centroid_for_slots(&output_gesture.active, &canvas.slots).unwrap_or(canvas.last);
            let delta = current - canvas.start;
            (delta.x * delta.x + delta.y * delta.y).sqrt() <= 10.0
        }
        _ => false,
    };
    if !can_upgrade {
        return;
    }
    let slots = output_gesture
        .active
        .iter()
        .map(|entry| entry.slot)
        .collect();
    output_gesture.kind = OutputGestureKind::MultiFinger(MultiFingerDrag {
        slots,
        gesture: crate::gesture::FourFingerGesture::begin(
            TouchSample {
                slot: touch.slot,
                phase: touch.phase,
                pos: centroid_now,
                time: touch.time,
            },
            output_gesture.active.len() as u32,
            display,
            &config.0.gestures,
        ),
    });
    pointer.touchpad = None;
}

fn begin_canvas_pan(
    output_gesture: &mut OutputGesture,
    touch: &OwnedTouch,
    pointer: &mut PointerGestures,
) {
    if !matches!(output_gesture.kind, OutputGestureKind::Idle) {
        return;
    }
    let centroid_now = centroid(&output_gesture.active).unwrap_or(touch.pos);
    output_gesture.kind = OutputGestureKind::CanvasPan(CanvasPan {
        slots: output_gesture
            .active
            .iter()
            .map(|entry| entry.slot)
            .collect(),
        start: centroid_now,
        last: centroid_now,
    });
    pointer.touchpad = None;
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn begin_edge(
    output_gesture: &mut OutputGesture,
    touch: &OwnedTouch,
    input: TouchSample,
    display: crate::geometry::Size,
    config: &crate::ShellConfig,
    panel: (bool, f64),
    notification_panel: (bool, f64),
    reveal: &mut crate::system::StatusBarReveal,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    input_cmds: &mut MessageWriter<InputCmd>,
) -> bool {
    let Some(edge_kind) = recognizer::edge_at(display, &config.0.gestures, touch.pos) else {
        return false;
    };
    match edge_kind {
        recognizer::EdgeKind::Bottom => {
            let mut gesture = crate::gesture::BottomEdgeGesture::new(display, &config.0.gestures);
            gesture.begin(input);
            output_gesture.kind = OutputGestureKind::Edge(EdgeGesture::Bottom {
                slot: touch.slot,
                gesture,
            });
        }
        recognizer::EdgeKind::Right => {
            let mut gesture = crate::gesture::RightEdgeGesture::new(360.0);
            gesture.begin(input, notification_panel.0, notification_panel.1);
            output_gesture.kind = OutputGestureKind::Edge(EdgeGesture::Right {
                slot: touch.slot,
                gesture,
            });
        }
        recognizer::EdgeKind::Top => {
            let mut gesture = crate::gesture::TopEdgeGesture::new(display.height * 0.7);
            let start = panel;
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
            gesture.begin_at(input, start.0, start.1);
            output_gesture.kind = OutputGestureKind::Edge(EdgeGesture::Top {
                slot: touch.slot,
                gesture,
            });
        }
    }
    true
}

fn begin_window_drag(
    drag: WindowDrag,
    stages: &Query<&OutputStage>,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
) {
    focus_title_bar_window(drag, stages, stage_cmds);
    layout_cmds.write(LayoutCmd::Preview {
        window: drag.window,
        preview: None,
        output: drag.output,
    });
}

fn focus_title_bar_window(
    drag: WindowDrag,
    stages: &Query<&OutputStage>,
    stage_cmds: &mut MessageWriter<StageCmd>,
) {
    focus_title_bar_window_keep_order(drag, stages, stage_cmds);
    stage_cmds.write(StageCmd::Raise {
        output: drag.output,
        window: drag.window,
    });
}

fn focus_title_bar_window_keep_order(
    drag: WindowDrag,
    stages: &Query<&OutputStage>,
    stage_cmds: &mut MessageWriter<StageCmd>,
) {
    match stages.get(drag.output).map(|stage| &stage.0.mode) {
        Ok(StageMode::Canvas) => {
            stage_cmds.write(StageCmd::FocusFloating {
                output: drag.output,
                window: drag.window,
            });
        }
        Ok(StageMode::Split { first, second, .. }) => {
            let side = if *first == drag.window {
                Some(Side::First)
            } else if *second == drag.window {
                Some(Side::Second)
            } else {
                None
            };
            if let Some(side) = side {
                stage_cmds.write(StageCmd::FocusSide {
                    output: drag.output,
                    side,
                });
            }
        }
        Ok(StageMode::Single(_) | StageMode::Overview { .. }) | Err(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_bottom_edge(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    config: Res<crate::ShellConfig>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut motion_cmds: MessageWriter<UiMotionCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let OutputGestureKind::Edge(EdgeGesture::Bottom { slot, gesture }) =
            &mut output_gesture.kind
        else {
            continue;
        };
        if *slot != touch.slot {
            continue;
        }
        let sample = TouchSample {
            slot: touch.slot,
            phase: touch.phase,
            pos: touch.pos,
            time: touch.time,
        };
        let progress = gesture.update(sample);
        if gesture.should_arm_pause() {
            input_cmds.write(InputCmd::ArmTimer(
                TimerKey::GesturePause(touch.slot.0 as u64),
                std::time::Duration::from_millis(config.0.gestures.pause_time_ms as u64),
            ));
        }
        if let Some(progress) = progress {
            input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
            track_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                progress,
                &mut motion_cmds,
            );
        }
    }
}

pub fn update_top_edge(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    mut panel: ResMut<crate::ControlCenter>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut motion_cmds: MessageWriter<UiMotionCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let OutputGestureKind::Edge(EdgeGesture::Top { slot, gesture }) = &mut output_gesture.kind
        else {
            continue;
        };
        if *slot != touch.slot {
            continue;
        }
        let sample = TouchSample {
            slot: touch.slot,
            phase: touch.phase,
            pos: touch.pos,
            time: touch.time,
        };
        if let Some(progress) = gesture.update(sample) {
            input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
            panel.set_if_neq(crate::ControlCenter {
                opened_by: InputKind::Touch,
                focus_visible: false,
                ..*panel
            });
            track_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                progress,
                &mut motion_cmds,
            );
        }
    }
}

pub fn update_right_edge(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    mut panel: ResMut<crate::system::NotificationPanel>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut motion_cmds: MessageWriter<UiMotionCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let OutputGestureKind::Edge(EdgeGesture::Right { slot, gesture }) =
            &mut output_gesture.kind
        else {
            continue;
        };
        if *slot != touch.slot {
            continue;
        }
        let sample = TouchSample {
            slot: touch.slot,
            phase: touch.phase,
            pos: touch.pos,
            time: touch.time,
        };
        if let Some(progress) = gesture.update(sample) {
            input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
            if panel.opened_by != InputKind::Touch {
                panel.opened_by = InputKind::Touch;
            }
            track_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                progress,
                &mut motion_cmds,
            );
        }
    }
}

pub fn update_canvas_pan(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    mut stage_cmds: MessageWriter<StageCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let slots = match &output_gesture.kind {
            OutputGestureKind::CanvasPan(canvas) => canvas.slots.clone(),
            _ => continue,
        };
        if !slots.contains(&touch.slot) {
            continue;
        }
        let Some(centroid_now) = centroid_for_slots(&output_gesture.active, &slots) else {
            continue;
        };
        let OutputGestureKind::CanvasPan(canvas) = &mut output_gesture.kind else {
            continue;
        };
        let delta = centroid_now - canvas.last;
        canvas.last = centroid_now;
        if delta.x.abs() > 0.01 || delta.y.abs() > 0.01 {
            stage_cmds.write(StageCmd::PanCanvas {
                output: touch.output,
                delta,
            });
        }
    }
}

pub fn update_multi_finger_touch(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut motion_cmds: MessageWriter<UiMotionCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let slots = match &output_gesture.kind {
            OutputGestureKind::MultiFinger(drag) => drag.slots.clone(),
            _ => continue,
        };
        if !slots.contains(&touch.slot) {
            continue;
        }
        let Some(centroid_now) = centroid_for_slots(&output_gesture.active, &slots) else {
            continue;
        };
        let OutputGestureKind::MultiFinger(drag) = &mut output_gesture.kind else {
            continue;
        };
        let sample = TouchSample {
            slot: drag.slots.first().copied().unwrap_or(touch.slot),
            phase: touch.phase,
            pos: centroid_now,
            time: touch.time,
        };
        if let Some(progress) = drag.gesture.update(sample) {
            input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
            track_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                progress,
                &mut motion_cmds,
            );
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn update_window_drag_touch(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    stages: Query<&OutputStage>,
    areas: Query<&WorkArea>,
    windows: Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    mut layout_cmds: MessageWriter<LayoutCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let OutputGestureKind::WindowDrag(drag) = output_gesture.kind else {
            continue;
        };
        if drag.source != GestureSource::Touch(touch.slot) {
            continue;
        }
        update_window_drag(drag, touch.pos, &windows, &stages, &areas, &mut layout_cmds);
    }
}

pub fn update_divider_touch(
    mut touches: MessageReader<OwnedTouch>,
    mut gestures: Query<&mut OutputGesture>,
    areas: Query<&WorkArea>,
    mut stage_cmds: MessageWriter<StageCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
            continue;
        };
        let OutputGestureKind::Divider(drag) = &mut output_gesture.kind else {
            continue;
        };
        if drag.source != GestureSource::Touch(touch.slot) {
            continue;
        }
        drag.position = touch.pos;
        if let Ok(area) = areas.get(drag.output).map(|area| area.0) {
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
    }
}

pub fn update_touchpad_contacts(
    mut touches: MessageReader<OwnedTouch>,
    gestures: Query<&OutputGesture>,
    mut pointer: ResMut<PointerGestures>,
    mut input_cmds: MessageWriter<InputCmd>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Ok(output_gesture) = gestures.get(touch.output) else {
            continue;
        };
        if !matches!(output_gesture.kind, OutputGestureKind::Idle) {
            continue;
        }
        let Some(pad) = pointer.touchpad.as_mut() else {
            continue;
        };
        if pad.slot != touch.slot {
            continue;
        }
        let total = (touch.pos.x - pad.start.x).hypot(touch.pos.y - pad.start.y);
        if total > 8.0 {
            pad.moved = true;
        }
        if pad.moved && touch.pos != pad.last {
            input_cmds.write(InputCmd::Op(Op::PointerMotion {
                output: touch.output,
                dx: touch.pos.x - pad.last.x,
                dy: touch.pos.y - pad.last.y,
            }));
        }
        pad.last = touch.pos;
    }
}

pub fn end_touch_gestures(params: TouchParams) {
    let TouchParams {
        mut touches,
        mut gestures,
        mut pointer,
        config,
        devices: _,
        osk,
        clock,
        mut panel,
        mut notification_panel,
        ui_transitions: _,
        reveal: _,
        mut launchpad,
        outputs: _,
        modes,
        stages,
        areas,
        windows,
        stacking: _,
        thumbnails: _,
        mut stage_cmds,
        mut layout_cmds,
        mut input_cmds,
        mut motion_cmds,
    } = params;
    for touch in touches.read() {
        end_touch(
            touch,
            &mut gestures,
            &mut pointer,
            &config,
            &osk,
            &clock,
            &mut panel,
            &mut notification_panel,
            &modes,
            &stages,
            &areas,
            &windows,
            &mut launchpad,
            &mut stage_cmds,
            &mut layout_cmds,
            &mut input_cmds,
            &mut motion_cmds,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn end_touch(
    touch: &OwnedTouch,
    gestures: &mut Query<&mut OutputGesture>,
    pointer: &mut PointerGestures,
    config: &crate::ShellConfig,
    osk: &crate::osk::Osk,
    clock: &crate::time::FrameClock,
    panel: &mut ResMut<crate::ControlCenter>,
    notification_panel: &mut ResMut<crate::system::NotificationPanel>,
    modes: &Query<&OutputMode>,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    launchpad: &mut crate::apps::Launchpad,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
    input_cmds: &mut MessageWriter<InputCmd>,
    motion_cmds: &mut MessageWriter<UiMotionCmd>,
) {
    if !matches!(touch.phase, TouchPhase::Up | TouchPhase::Cancel)
        || touch.owner == crate::TouchOwner::VirtualPad
        || osk.touch_active(touch.slot.0)
    {
        return;
    }
    let Ok(mut output_gesture) = gestures.get_mut(touch.output) else {
        return;
    };
    if touch.phase == TouchPhase::Cancel {
        cancel_touch(
            touch,
            &mut output_gesture,
            pointer,
            layout_cmds,
            input_cmds,
            motion_cmds,
        );
        return;
    }
    finish_gesture(
        touch,
        &mut output_gesture,
        pointer,
        config,
        panel,
        notification_panel,
        modes,
        stages,
        areas,
        windows,
        launchpad,
        stage_cmds,
        layout_cmds,
        motion_cmds,
    );
    if let Some(pad) = pointer.touchpad.take_if(|pad| pad.slot == touch.slot)
        && !pad.moved
        && clock.now.saturating_sub(pad.started) <= Duration::from_millis(450)
    {
        input_cmds.write(InputCmd::Op(Op::PointerClick {
            output: touch.output,
            x: touch.pos.x,
            y: touch.pos.y,
        }));
    }
    disarm_gesture_pause(touch.slot, input_cmds);
}

fn cancel_touch(
    touch: &OwnedTouch,
    output_gesture: &mut OutputGesture,
    pointer: &mut PointerGestures,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
    input_cmds: &mut MessageWriter<InputCmd>,
    motion_cmds: &mut MessageWriter<UiMotionCmd>,
) {
    match &output_gesture.kind {
        OutputGestureKind::WindowDrag(drag) if drag.source == GestureSource::Touch(touch.slot) => {
            let (window, output) = (drag.window, drag.output);
            output_gesture.kind = OutputGestureKind::Idle;
            layout_cmds.write(LayoutCmd::Preview {
                window,
                preview: None,
                output,
            });
        }
        OutputGestureKind::Divider(drag) if drag.source == GestureSource::Touch(touch.slot) => {
            output_gesture.kind = OutputGestureKind::Idle;
        }
        OutputGestureKind::Thumbnail(drag) if drag.slot == touch.slot => {
            output_gesture.kind = OutputGestureKind::Idle;
        }
        OutputGestureKind::Edge(edge) if edge.slot() == touch.slot => {
            finish_ui_motion(touch.output, &mut output_gesture.motion, None, motion_cmds);
            output_gesture.kind = OutputGestureKind::Idle;
        }
        OutputGestureKind::CanvasPan(canvas) if canvas.slots.contains(&touch.slot) => {
            let mut canvas = canvas.clone();
            canvas.slots.retain(|slot| *slot != touch.slot);
            output_gesture.kind = if canvas.slots.is_empty() {
                OutputGestureKind::Idle
            } else {
                OutputGestureKind::CanvasPan(canvas)
            };
        }
        OutputGestureKind::MultiFinger(drag) if drag.slots.contains(&touch.slot) => {
            finish_ui_motion(touch.output, &mut output_gesture.motion, None, motion_cmds);
            output_gesture.kind = OutputGestureKind::Idle;
        }
        _ => {}
    }
    pointer.touchpad.take_if(|pad| pad.slot == touch.slot);
    disarm_gesture_pause(touch.slot, input_cmds);
}

fn disarm_gesture_pause(slot: TouchSlot, input_cmds: &mut MessageWriter<InputCmd>) {
    input_cmds.write(InputCmd::DisarmTimer(TimerKey::GesturePause(slot.0 as u64)));
}

fn track_ui_motion(
    output: Entity,
    tracked: &mut Option<SurfaceKind>,
    progress: GestureProgress,
    commands: &mut MessageWriter<UiMotionCmd>,
) {
    let kind = match progress.kind {
        GestureKind::ControlCenter => SurfaceKind::ControlCenter,
        GestureKind::NotificationCenter => SurfaceKind::NotificationCenter,
        GestureKind::Launchpad => SurfaceKind::Launchpad,
        GestureKind::WindowList => SurfaceKind::WindowList,
        _ => return,
    };
    if let Some(previous) = tracked.replace(kind).filter(|previous| *previous != kind) {
        commands.write(UiMotionCmd::Cancel {
            output,
            kind: previous,
        });
    }
    commands.write(UiMotionCmd::Track {
        output,
        kind,
        progress: progress.progress,
    });
}

fn finish_ui_motion(
    output: Entity,
    tracked: &mut Option<SurfaceKind>,
    commit: Option<(SurfaceKind, bool, f64)>,
    commands: &mut MessageWriter<UiMotionCmd>,
) {
    if let Some(kind) = tracked.take()
        && !commit.is_some_and(|(target, ..)| target == kind)
    {
        commands.write(UiMotionCmd::Cancel { output, kind });
    }
    if let Some((kind, open, velocity)) = commit {
        commands.write(UiMotionCmd::Commit {
            output,
            kind,
            open,
            velocity,
        });
    }
}

pub fn output_gesture_removed(
    removed: On<Remove<OutputGesture>>,
    gestures: Query<&OutputGesture>,
    mut pointer: ResMut<PointerGestures>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut motion_cmds: MessageWriter<UiMotionCmd>,
) {
    let output = removed.entity;
    if let Ok(gesture) = gestures.get(output) {
        let mut tracked = gesture.motion;
        finish_ui_motion(output, &mut tracked, None, &mut motion_cmds);
        if let OutputGestureKind::Edge(EdgeGesture::Bottom { slot, .. }) = &gesture.kind {
            disarm_gesture_pause(*slot, &mut input_cmds);
        }
    }
    if pointer.swipe_output == Some(output) {
        cancel_touchpad_swipe(&mut pointer, &mut motion_cmds);
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
fn finish_gesture(
    touch: &OwnedTouch,
    output_gesture: &mut OutputGesture,
    pointer: &mut PointerGestures,
    config: &crate::ShellConfig,
    panel: &mut ResMut<crate::ControlCenter>,
    notification_panel: &mut ResMut<crate::system::NotificationPanel>,
    modes: &Query<&OutputMode>,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    launchpad: &mut crate::apps::Launchpad,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
    motion_cmds: &mut MessageWriter<UiMotionCmd>,
) {
    match std::mem::take(&mut output_gesture.kind) {
        OutputGestureKind::WindowDrag(drag) if drag.source == GestureSource::Touch(touch.slot) => {
            finish_window_drag(
                drag,
                touch.pos,
                touch.time,
                &mut pointer.last_title_click,
                windows,
                stages,
                areas,
                stage_cmds,
                layout_cmds,
            );
        }
        OutputGestureKind::Divider(drag) if drag.source == GestureSource::Touch(touch.slot) => {
            finish_divider_drag(drag, stages, areas, stage_cmds);
        }
        OutputGestureKind::Thumbnail(drag) if drag.slot == touch.slot => {
            output_gesture.kind = OutputGestureKind::Idle;
            let _ = (drag, modes, areas, windows, stage_cmds);
        }
        OutputGestureKind::Edge(EdgeGesture::Bottom { slot, mut gesture })
            if slot == touch.slot =>
        {
            let stage_kind = stages
                .get(touch.output)
                .map(|stage| stage.0.mode.kind())
                .unwrap_or(crate::stage::StageKind::Canvas);
            let velocity = gesture.progress_velocity();
            let kind = gesture.finish(&config.0.gestures, stage_kind);
            let commit = apply_gesture_kind(
                kind,
                touch.output,
                stage_kind == crate::stage::StageKind::Overview,
                velocity,
                stage_cmds,
                launchpad,
            );
            finish_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                commit,
                motion_cmds,
            );
        }
        OutputGestureKind::Edge(EdgeGesture::Top { slot, mut gesture }) if slot == touch.slot => {
            let display = modes
                .get(touch.output)
                .map(|mode| mode.logical_size())
                .unwrap_or(crate::geometry::Size::new(800.0, 600.0));
            let velocity = gesture.progress_velocity();
            let open = gesture.finish(&config.0.gestures, display.height * 0.7);
            panel.set_if_neq(crate::ControlCenter {
                open,
                opened_by: InputKind::Touch,
                focus_visible: false,
                ..**panel
            });
            finish_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                Some((SurfaceKind::ControlCenter, open, velocity)),
                motion_cmds,
            );
        }
        OutputGestureKind::Edge(EdgeGesture::Right { slot, mut gesture }) if slot == touch.slot => {
            let velocity = gesture.progress_velocity();
            let open = gesture.finish(&config.0.gestures, 360.0);
            notification_panel.set_if_neq(crate::system::NotificationPanel {
                open,
                opened_by: InputKind::Touch,
                ..notification_panel.clone()
            });
            finish_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                Some((SurfaceKind::NotificationCenter, open, velocity)),
                motion_cmds,
            );
        }
        OutputGestureKind::MultiFinger(drag) if drag.slots.contains(&touch.slot) => {
            let overview = stages
                .get(touch.output)
                .is_ok_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview);
            let kind = drag
                .gesture
                .finish(&config.0.gestures, launchpad.open, overview);
            let velocity = drag.gesture.progress_velocity(kind);
            let commit = apply_gesture_kind(
                kind,
                touch.output,
                overview,
                velocity,
                stage_cmds,
                launchpad,
            );
            finish_ui_motion(
                touch.output,
                &mut output_gesture.motion,
                commit,
                motion_cmds,
            );
        }
        OutputGestureKind::CanvasPan(mut canvas) => {
            canvas.slots.retain(|slot| *slot != touch.slot);
            output_gesture.kind = if canvas.slots.is_empty() {
                OutputGestureKind::Idle
            } else {
                OutputGestureKind::CanvasPan(canvas)
            };
        }
        other => {
            output_gesture.kind = other;
        }
    }
}

pub fn end_thumbnail_gestures(
    mut touches: MessageReader<OwnedTouch>,
    gestures: Query<&OutputGesture>,
    thumbnails: Query<(Entity, &crate::components::ThumbnailRect, &OnOutput)>,
    areas: Query<&WorkArea>,
    stages: Query<&OutputStage>,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut input_cmds: MessageWriter<InputCmd>,
) {
    for touch in touches.read() {
        if !matches!(touch.phase, TouchPhase::Up) {
            continue;
        }
        let Ok(gesture) = gestures.get(touch.output) else {
            continue;
        };
        let OutputGestureKind::Thumbnail(drag) = &gesture.kind else {
            continue;
        };
        if drag.slot != touch.slot {
            continue;
        }
        let delta = touch.pos - drag.start;
        let distance = (delta.x * delta.x + delta.y * delta.y).sqrt();
        let elapsed = touch
            .time
            .saturating_sub(drag.started)
            .as_secs_f64()
            .max(0.001);
        let thumb_height = thumbnails
            .iter()
            .find(|(entity, ..)| *entity == drag.window)
            .map_or(100.0, |(_, rect, _)| rect.0.height);
        if delta.y < 0.0 && (delta.y.abs() >= thumb_height * 0.3 || delta.y / elapsed < -1000.0) {
            input_cmds.write(InputCmd::Op(Op::CloseWindow(drag.window)));
        } else if distance <= 10.0 {
            stage_cmds.write(StageCmd::OpenFromOverview {
                output: touch.output,
                window: drag.window,
            });
        } else if let Ok(area) = areas.get(touch.output).map(|area| area.0) {
            let left_edge = area.x + area.width * 0.15;
            let right_edge = area.x + area.width * 0.85;
            if touch.pos.x <= left_edge || touch.pos.x >= right_edge {
                let dragged_left = touch.pos.x <= left_edge;
                let foreground = stages.get(touch.output).ok().and_then(|stage| {
                    if let crate::stage::StageMode::Overview { from } = &stage.0.mode {
                        from.focused()
                    } else {
                        None
                    }
                });
                if let Some(foreground) = foreground.filter(|window| *window != drag.window) {
                    let (first, second, focused) = if dragged_left {
                        (drag.window, foreground, Side::First)
                    } else {
                        (foreground, drag.window, Side::Second)
                    };
                    stage_cmds.write(StageCmd::RestoreSplitFromOverview {
                        output: touch.output,
                        first,
                        second,
                        ratio: crate::stage::Ratio::ONE_HALF,
                        focused,
                    });
                } else {
                    stage_cmds.write(StageCmd::OpenFromOverview {
                        output: touch.output,
                        window: drag.window,
                    });
                }
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub fn handle_pointer_gestures(
    mut pointers: MessageReader<OwnedPointer>,
    mut gestures: ResMut<PointerGestures>,
    config: Res<crate::ShellConfig>,
    devices: Res<InputDevices>,
    clock: Res<crate::time::FrameClock>,
    mut menu: ResMut<crate::ui::TopBarMenu>,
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
        handle_pointer(
            pointer,
            &mut gestures,
            &config,
            &devices,
            &clock,
            &mut menu,
            &stages,
            &areas,
            &windows,
            &stacking,
            &mut stage_cmds,
            &mut layout_cmds,
            &mut input_cmds,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn handle_pointer(
    pointer: &OwnedPointer,
    gestures: &mut PointerGestures,
    config: &crate::ShellConfig,
    devices: &InputDevices,
    clock: &crate::time::FrameClock,
    menu: &mut crate::ui::TopBarMenu,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stacking: &Query<(Entity, &Stacking)>,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
    input_cmds: &mut MessageWriter<InputCmd>,
) {
    match pointer {
        OwnedPointer::Move { output, pos } => {
            gestures.pointer = Some((*output, *pos));
            if let Some(pending) = gestures.pending_client_gesture.take()
                && pending.source == GestureSource::Pointer
                && let Ok((_, rect, on, _, _)) = windows.get(pending.window)
                && on.is_some_and(|on| on.0 == *output)
            {
                let kind = match pending.kind {
                    super::ClientGestureKind::Move => WindowDragKind::Move,
                    super::ClientGestureKind::Resize(edges) => resize_drag_kind(edges),
                };
                let drag = WindowDrag {
                    source: GestureSource::Pointer,
                    output: *output,
                    window: pending.window,
                    start: *pos,
                    origin: rect.0,
                    kind,
                };
                gestures.window_drag = Some(drag);
                begin_window_drag(drag, stages, stage_cmds, layout_cmds);
                return;
            }
            if let Some(drag) = gestures
                .window_drag
                .filter(|drag| drag.source == GestureSource::Pointer)
            {
                update_window_drag(drag, *pos, windows, stages, areas, layout_cmds);
            } else if let Some(drag) = gestures
                .divider
                .filter(|drag| drag.source == GestureSource::Pointer)
            {
                gestures.divider = Some(DividerDrag {
                    position: *pos,
                    ..drag
                });
            }
        }
        OwnedPointer::Button {
            output,
            pos,
            button,
            pressed,
        } => {
            if *pressed {
                begin_pointer_button(
                    gestures, config, devices, stages, areas, windows, stacking, menu, *output,
                    *pos, *button, stage_cmds,
                );
            } else {
                end_pointer_button(
                    gestures,
                    stages,
                    areas,
                    windows,
                    *pos,
                    *button,
                    clock.now,
                    stage_cmds,
                    layout_cmds,
                );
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

fn resize_drag_kind(edges: ResizeEdges) -> WindowDragKind {
    match edges {
        ResizeEdges::Left => WindowDragKind::ResizeLeft,
        ResizeEdges::Right => WindowDragKind::ResizeRight,
        ResizeEdges::Top => WindowDragKind::ResizeTop,
        ResizeEdges::Bottom => WindowDragKind::ResizeBottom,
        ResizeEdges::TopLeft => WindowDragKind::ResizeTopLeft,
        ResizeEdges::TopRight => WindowDragKind::ResizeTopRight,
        ResizeEdges::BottomLeft => WindowDragKind::ResizeBottomLeft,
        ResizeEdges::BottomRight => WindowDragKind::ResizeBottomRight,
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn begin_pointer_button(
    gestures: &mut PointerGestures,
    config: &crate::ShellConfig,
    devices: &InputDevices,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    stacking: &Query<(Entity, &Stacking)>,
    menu: &mut crate::ui::TopBarMenu,
    output: Entity,
    pos: Point,
    button: crate::ui::PointerButton,
    stage_cmds: &mut MessageWriter<StageCmd>,
) {
    if gestures.pointer_button.is_some()
        || gestures.window_drag.is_some()
        || gestures.divider.is_some()
    {
        return;
    }
    let metrics = UiMetrics::of(Density::resolve(
        &config.0,
        devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output),
        false,
    ));
    if button == crate::ui::PointerButton::Secondary {
        if let Some(drag) = window_drag_at(
            windows,
            stages,
            stacking,
            metrics,
            output,
            GestureSource::Pointer,
            pos,
        ) && drag.kind == WindowDragKind::Move
        {
            focus_title_bar_window_keep_order(drag, stages, stage_cmds);
            menu.open_window(crate::ui::InputKind::Pointer, drag.window, pos);
            gestures.last_title_click = None;
        }
        return;
    }
    if button != crate::ui::PointerButton::Primary {
        return;
    }
    if let Ok(area) = areas.get(output).map(|area| area.0)
        && let Ok(stage) = stages.get(output)
        && let Some(divider) = recognizer::divider_begin(&stage.0.mode, area, pos)
    {
        gestures.divider = Some(DividerDrag {
            source: GestureSource::Pointer,
            output,
            vertical: divider.vertical,
            position: pos,
        });
        gestures.pointer_button = Some(button);
        return;
    }
    if let Some(drag) = window_drag_at(
        windows,
        stages,
        stacking,
        metrics,
        output,
        GestureSource::Pointer,
        pos,
    ) {
        gestures.window_drag = Some(drag);
        gestures.pointer_button = Some(button);
        focus_title_bar_window(drag, stages, stage_cmds);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn end_pointer_button(
    gestures: &mut PointerGestures,
    stages: &Query<&OutputStage>,
    areas: &Query<&WorkArea>,
    windows: &Query<(
        Entity,
        &LayoutRect,
        Option<&OnOutput>,
        Option<&TargetStates>,
        Option<&SizeHints>,
    )>,
    pos: Point,
    button: crate::ui::PointerButton,
    now: std::time::Duration,
    stage_cmds: &mut MessageWriter<StageCmd>,
    layout_cmds: &mut MessageWriter<LayoutCmd>,
) {
    if gestures.pointer_button != Some(button) {
        return;
    }
    gestures.pointer_button = None;
    if let Some(drag) = gestures
        .window_drag
        .filter(|drag| drag.source == GestureSource::Pointer)
    {
        gestures.window_drag = None;
        finish_window_drag(
            drag,
            pos,
            now,
            &mut gestures.last_title_click,
            windows,
            stages,
            areas,
            stage_cmds,
            layout_cmds,
        );
    }
    if let Some(drag) = gestures
        .divider
        .filter(|drag| drag.source == GestureSource::Pointer)
    {
        gestures.divider = None;
        finish_divider_drag(drag, stages, areas, stage_cmds);
    }
}

pub fn update_banner_hover(
    gestures: Res<PointerGestures>,
    surfaces: Query<&crate::ui::UiSurface>,
    status: Res<crate::system::SystemStatus>,
    config: Res<crate::ShellConfig>,
    mut banner: ResMut<crate::system::NotificationBanner>,
    mut ops: ResMut<crate::ops::PendingOps>,
) {
    let hovered = gestures.pointer.is_some_and(|(output, pos)| {
        surfaces.iter().any(|surface| {
            surface.output == output
                && surface.kind == crate::ui::SurfaceKind::Banner
                && surface.rect.contains(pos)
        })
    });
    if banner.hovered == hovered {
        return;
    }
    banner.hovered = hovered;
    if !banner.visible {
        return;
    }
    if status.do_not_disturb {
        ops.push(crate::ops::Op::DisarmTimer(
            crate::ops::TimerKey::NotificationHide,
        ));
        return;
    }
    if banner
        .notification
        .as_ref()
        .is_some_and(|notification| notification.urgency < 2)
    {
        if hovered {
            ops.push(crate::ops::Op::DisarmTimer(
                crate::ops::TimerKey::NotificationHide,
            ));
        } else if config.0.ui.notification_timeout_ms > 0 {
            // 07 §7.3: leaving the banner resumes the configured timeout;
            // `0` means notifications stay until dismissed.
            ops.push(crate::ops::Op::ArmTimer(
                crate::ops::TimerKey::NotificationHide,
                std::time::Duration::from_millis(config.0.ui.notification_timeout_ms),
            ));
        } else {
            ops.push(crate::ops::Op::DisarmTimer(
                crate::ops::TimerKey::NotificationHide,
            ));
        }
    }
}

pub fn banner_hover_inputs_changed(
    banner: Res<crate::system::NotificationBanner>,
    gestures: Res<PointerGestures>,
) -> bool {
    banner.visible && (banner.is_changed() || gestures.is_changed())
}

pub fn ingest_pointer_position(
    mut positions: MessageReader<super::PointerAt>,
    mut gestures: ResMut<PointerGestures>,
    mut redraw: ResMut<crate::ops::RedrawRequest>,
) {
    if let Some(position) = positions.read().last() {
        gestures.pointer = Some((position.output, position.pos));
        redraw.queue(position.output);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_touchpad_swipes(
    mut swipes: MessageReader<SwipeMsg>,
    mut gestures: ResMut<PointerGestures>,
    config: Res<crate::ShellConfig>,
    clock: Res<crate::time::FrameClock>,
    modes: Query<&OutputMode>,
    stages: Query<&OutputStage>,
    mut launchpad: ResMut<crate::apps::Launchpad>,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut motion_cmds: MessageWriter<UiMotionCmd>,
) {
    for message in swipes.read() {
        match message {
            SwipeMsg::Begin { output, fingers } => {
                cancel_touchpad_swipe(&mut gestures, &mut motion_cmds);
                let Ok(mode) = modes.get(*output) else {
                    continue;
                };
                gestures.touchpad_fingers = *fingers;
                gestures.swipe_pos = Point::ZERO;
                gestures.swipe_output = Some(*output);
                if *fingers >= 4 {
                    let display = mode.logical_size();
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
                }
            }
            SwipeMsg::Update { dx, dy, time } => {
                let Some(output) = gestures.swipe_output else {
                    continue;
                };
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
                        track_ui_motion(
                            output,
                            &mut gestures.swipe_motion,
                            progress,
                            &mut motion_cmds,
                        );
                        input_cmds.write(InputCmd::Op(Op::GestureProgress(progress)));
                    }
                }
            }
            SwipeMsg::End { cancelled } => {
                let Some(output) = gestures.swipe_output.take() else {
                    continue;
                };
                gestures.touchpad_fingers = 0;
                let commit = gestures
                    .swipe
                    .take()
                    .filter(|_| !cancelled)
                    .and_then(|gesture| {
                        let overview = stages.get(output).is_ok_and(|stage| {
                            stage.0.mode.kind() == crate::stage::StageKind::Overview
                        });
                        let kind = gesture.finish(&config.0.gestures, launchpad.open, overview);
                        apply_gesture_kind(
                            kind,
                            output,
                            overview,
                            gesture.progress_velocity(kind),
                            &mut stage_cmds,
                            &mut launchpad,
                        )
                    });
                finish_ui_motion(output, &mut gestures.swipe_motion, commit, &mut motion_cmds);
            }
        }
    }
}

fn cancel_touchpad_swipe(
    gestures: &mut PointerGestures,
    motion_cmds: &mut MessageWriter<UiMotionCmd>,
) {
    if let Some(output) = gestures.swipe_output.take() {
        finish_ui_motion(output, &mut gestures.swipe_motion, None, motion_cmds);
    }
    gestures.swipe = None;
    gestures.touchpad_fingers = 0;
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
    kind: GestureKind,
    output: Entity,
    overview: bool,
    velocity: f64,
    stage_cmds: &mut MessageWriter<StageCmd>,
    launchpad: &mut crate::apps::Launchpad,
) -> Option<(SurfaceKind, bool, f64)> {
    match kind {
        GestureKind::Launchpad => {
            launchpad.open = !launchpad.open;
            if launchpad.open {
                stage_cmds.write(StageCmd::ExitOverview { output });
                launchpad.opened_by = InputKind::Touch;
                launchpad.search_focus = true;
                launchpad.page = 0;
                launchpad.context_app = None;
            } else {
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
            return Some((SurfaceKind::Launchpad, launchpad.open, velocity));
        }
        GestureKind::WindowList => {
            if overview {
                stage_cmds.write(StageCmd::ExitOverview { output });
            } else {
                stage_cmds.write(StageCmd::ShowOverview { output });
            }
            return Some((SurfaceKind::WindowList, !overview, velocity));
        }
        GestureKind::PreviousApp => {
            stage_cmds.write(StageCmd::SwitchRelative {
                output,
                next: false,
            });
        }
        GestureKind::NextApp => {
            stage_cmds.write(StageCmd::SwitchRelative { output, next: true });
        }
        _ => {}
    }
    None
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

fn centroid_for_slots(touches: &[OwnedTouch], slots: &[TouchSlot]) -> Option<Point> {
    let mut sum = Point::ZERO;
    let mut count = 0usize;
    for touch in touches {
        if slots.contains(&touch.slot) {
            sum.x += touch.pos.x;
            sum.y += touch.pos.y;
            count += 1;
        }
    }
    (count > 0).then(|| Point::new(sum.x / count as f64, sum.y / count as f64))
}

#[allow(clippy::type_complexity)]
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
        let _ = stages;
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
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
}

#[allow(clippy::type_complexity)]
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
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
            focus_title_bar_window(drag, stages, stage_cmds);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{OnOutput, OutputInfo, OutputStage, SizeHints, Stacking, TargetStates},
        geometry::Size,
        shell_app,
        stage::Stage,
        ui::PointerButton,
    };

    fn app() -> bevy_app::App {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        app
    }

    fn spawn_output(app: &mut bevy_app::App, width: f64, height: f64) -> Entity {
        app.world_mut()
            .spawn((
                OutputInfo {
                    name: format!("out-{width}"),
                    make: String::new(),
                    model: String::new(),
                    size_mm: (0, 0),
                    internal: true,
                    enabled: true,
                },
                OutputMode {
                    size_px: Size::new(width, height),
                    refresh_mhz: 60_000,
                    scale: crate::geometry::Scale120::default(),
                    transform: nekoland_config::Transform::Normal,
                },
                OutputStage(Stage::new()),
                OutputGesture::default(),
                WorkArea(Rect::new(0.0, 0.0, width, height)),
            ))
            .id()
    }

    fn spawn_window_on(app: &mut bevy_app::App, output: Entity, rect: Rect) -> Entity {
        app.world_mut()
            .spawn((
                crate::components::Window,
                LayoutRect(rect),
                OnOutput(output),
                Stacking(1),
                TargetStates::default(),
                SizeHints::default(),
            ))
            .id()
    }

    fn spawn_child_on(
        app: &mut bevy_app::App,
        output: Entity,
        parent: Entity,
        rect: Rect,
    ) -> Entity {
        let child = spawn_window_on(app, output, rect);
        app.world_mut()
            .entity_mut(child)
            .insert(crate::components::ParentWindow(parent));
        child
    }

    fn touch(output: Entity, slot: u32, phase: TouchPhase, pos: Point) -> OwnedTouch {
        OwnedTouch {
            slot: TouchSlot(slot),
            phase,
            pos,
            output,
            time: std::time::Duration::from_millis(10),
            owner: crate::TouchOwner::Stage,
        }
    }

    fn touch_at(
        output: Entity,
        slot: u32,
        phase: TouchPhase,
        pos: Point,
        millis: u64,
    ) -> OwnedTouch {
        OwnedTouch {
            slot: TouchSlot(slot),
            phase,
            pos,
            output,
            time: Duration::from_millis(millis),
            owner: crate::TouchOwner::Stage,
        }
    }

    fn touchpad_ops(
        app: &mut bevy_app::App,
        millis: u64,
        contacts: impl IntoIterator<Item = OwnedTouch>,
    ) -> Vec<Op> {
        app.world_mut()
            .resource_mut::<crate::time::FrameClock>()
            .now = Duration::from_millis(millis);
        for contact in contacts {
            app.world_mut().write_message(contact);
        }
        app.update();
        app.world_mut()
            .resource_mut::<crate::ops::PendingOps>()
            .take()
            .into_iter()
            .filter(|op| {
                matches!(
                    op,
                    Op::PointerMotion { .. }
                        | Op::PointerClick { .. }
                        | Op::PointerButton { .. }
                        | Op::PointerAxis { .. }
                        | Op::ArmTimerAt(TimerKey::TouchpadLongPress, _)
                        | Op::DisarmTimer(TimerKey::TouchpadLongPress)
                )
            })
            .collect()
    }

    fn screen_touchpad_app() -> (bevy_app::App, Entity) {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        app.world_mut().resource_mut::<InputDevices>().touch_mode = TouchMode::Touchpad;
        (app, output)
    }

    fn clicks(output: Entity, button: PointerButton) -> [Op; 2] {
        [true, false].map(|pressed| Op::PointerButton {
            output,
            button,
            pressed,
        })
    }

    fn pointer_button(
        output: Entity,
        pos: Point,
        button: crate::ui::PointerButton,
        pressed: bool,
    ) -> OwnedPointer {
        OwnedPointer::Button {
            output,
            pos,
            button,
            pressed,
        }
    }

    fn pointer(output: Entity, pos: Point, pressed: bool) -> OwnedPointer {
        pointer_button(output, pos, crate::ui::PointerButton::Primary, pressed)
    }

    fn gesture_kind(app: &bevy_app::App, output: Entity) -> OutputGestureKind {
        app.world()
            .get::<OutputGesture>(output)
            .expect("output gesture")
            .kind
            .clone()
    }

    #[test]
    fn bottom_edge_gestures_are_independent_per_output() {
        let mut app = app();
        let left = spawn_output(&mut app, 800.0, 600.0);
        let right = spawn_output(&mut app, 1000.0, 800.0);
        app.world_mut()
            .write_message(touch(left, 0, TouchPhase::Down, Point::new(400.0, 590.0)));
        app.world_mut()
            .write_message(touch(right, 1, TouchPhase::Down, Point::new(500.0, 790.0)));
        app.update();
        assert!(matches!(
            gesture_kind(&app, left),
            OutputGestureKind::Edge(EdgeGesture::Bottom { .. })
        ));
        assert!(matches!(
            gesture_kind(&app, right),
            OutputGestureKind::Edge(EdgeGesture::Bottom { .. })
        ));

        app.world_mut()
            .write_message(touch(left, 0, TouchPhase::Motion, Point::new(400.0, 500.0)));
        app.world_mut().write_message(touch(
            right,
            1,
            TouchPhase::Motion,
            Point::new(500.0, 600.0),
        ));
        app.update();
        app.world_mut()
            .write_message(touch(left, 0, TouchPhase::Up, Point::new(400.0, 500.0)));
        app.update();
        assert!(matches!(gesture_kind(&app, left), OutputGestureKind::Idle));
        assert!(matches!(
            gesture_kind(&app, right),
            OutputGestureKind::Edge(EdgeGesture::Bottom { .. })
        ));

        app.world_mut()
            .write_message(touch(right, 1, TouchPhase::Up, Point::new(500.0, 600.0)));
        app.update();
        assert!(matches!(gesture_kind(&app, right), OutputGestureKind::Idle));
    }

    #[test]
    fn destroying_a_window_resets_its_title_drag() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, Point::new(150.0, 100.0)));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::WindowDrag(_)
        ));

        app.world_mut().entity_mut(window).despawn();
        app.world_mut()
            .write_message(super::super::ClientMsg::Destroyed(window));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::Idle
        ));
    }

    #[test]
    fn second_touch_during_a_drag_is_ignored() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let _window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, Point::new(150.0, 100.0)));
        app.update();
        let before = gesture_kind(&app, output);
        let OutputGestureKind::WindowDrag(before) = before else {
            panic!("expected window drag");
        };

        app.world_mut()
            .write_message(touch(output, 1, TouchPhase::Down, Point::new(700.0, 500.0)));
        app.update();
        let after = gesture_kind(&app, output);
        let OutputGestureKind::WindowDrag(after) = after else {
            panic!("second touch replaced the active gesture");
        };
        assert_eq!(after.source, GestureSource::Touch(TouchSlot(0)));
        assert_eq!(after.window, before.window);
        assert_eq!(after.start, before.start);
    }

    #[test]
    fn cancelling_a_thumbnail_drag_frees_the_output() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 240.0, 180.0));
        app.world_mut()
            .resource_mut::<crate::components::WindowListState>()
            .open = true;
        {
            let mut stage = app.world_mut().get_mut::<OutputStage>(output).unwrap();
            stage.0.recents = vec![crate::stage::RecentItem::Single(window)];
            stage.0.mode = crate::stage::StageMode::Overview {
                from: Box::new(crate::stage::StageMode::Single(window)),
            };
        }
        app.update();
        let thumbnail = app
            .world()
            .get::<crate::components::ThumbnailRect>(window)
            .expect("overview thumbnail")
            .0;
        let pos = Point::new(
            thumbnail.x + thumbnail.width * 0.5,
            thumbnail.y + thumbnail.height * 0.5,
        );

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, pos));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::Thumbnail(_)
        ));

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Cancel, pos));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::Idle
        ));

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, pos));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::Thumbnail(_)
        ));
    }

    #[test]
    fn touch_opened_control_center_hides_keyboard_focus_ring() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        app.world_mut()
            .resource_mut::<crate::ControlCenter>()
            .focus_visible = true;
        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, Point::new(400.0, 2.0)));
        app.update();
        app.world_mut().write_message(touch(
            output,
            0,
            TouchPhase::Motion,
            Point::new(400.0, 300.0),
        ));
        app.update();
        let panel = *app.world().resource::<crate::ControlCenter>();
        assert!(!panel.open);
        assert!(!panel.focus_visible);

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Up, Point::new(400.0, 300.0)));
        app.update();
        let panel = *app.world().resource::<crate::ControlCenter>();
        assert!(panel.open);
        assert_eq!(panel.opened_by, InputKind::Touch);
        assert!(!panel.focus_visible);
    }

    #[test]
    fn cancelling_a_non_member_touch_keeps_canvas_pan() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        for slot in 0..3 {
            app.world_mut().write_message(touch(
                output,
                slot,
                TouchPhase::Down,
                Point::new(200.0 + slot as f64 * 100.0, 200.0),
            ));
            app.update();
        }
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::CanvasPan(_)
        ));

        app.world_mut().write_message(touch(
            output,
            9,
            TouchPhase::Cancel,
            Point::new(400.0, 400.0),
        ));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::CanvasPan(_)
        ));

        for slot in 0..3 {
            app.world_mut().write_message(touch(
                output,
                slot,
                TouchPhase::Cancel,
                Point::new(200.0 + slot as f64 * 100.0, 200.0),
            ));
            app.update();
        }
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::Idle
        ));
    }

    #[test]
    fn cancelling_a_multi_finger_member_aborts_and_resets_progress() {
        for (kind, position_y) in [
            (SurfaceKind::Launchpad, 92.0),
            (SurfaceKind::WindowList, 308.0),
        ] {
            assert_multi_finger_cancel(kind, position_y);
        }
    }

    fn assert_multi_finger_cancel(kind: SurfaceKind, position_y: f64) {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        for slot in 0..4 {
            app.world_mut().write_message(touch(
                output,
                slot,
                TouchPhase::Down,
                Point::new(200.0 + slot as f64 * 100.0, 200.0),
            ));
            app.update();
        }
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::MultiFinger(_)
        ));
        for slot in 0..4 {
            app.world_mut().write_message(touch(
                output,
                slot,
                TouchPhase::Motion,
                Point::new(200.0 + slot as f64 * 100.0, position_y),
            ));
        }
        app.update();
        assert!(ui_motion(&app, output, kind).is_tracking());

        app.world_mut().write_message(touch(
            output,
            9,
            TouchPhase::Cancel,
            Point::new(400.0, 400.0),
        ));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::MultiFinger(_)
        ));
        assert_eq!(ui_motion(&app, output, kind).position(), 0.6);

        app.world_mut().write_message(touch(
            output,
            1,
            TouchPhase::Cancel,
            Point::new(300.0, 200.0),
        ));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::Idle
        ));
        assert!(!ui_motion(&app, output, kind).is_tracking());
        assert!(ui_motion(&app, output, kind).is_animating());
        settle_ui_motion(&mut app);
        assert_eq!(
            ui_motion(&app, output, SurfaceKind::Launchpad).position(),
            0.0
        );
        assert_eq!(
            ui_motion(&app, output, SurfaceKind::WindowList).position(),
            0.0
        );
        assert!(ui_motion_surface(&app, output, kind).is_none());
    }

    #[test]
    fn edge_cancel_releases_motion_and_removes_the_surface() {
        for (kind, start, end) in [
            (
                SurfaceKind::ControlCenter,
                Point::new(400.0, 2.0),
                Point::new(400.0, 170.0),
            ),
            (
                SurfaceKind::Launchpad,
                Point::new(400.0, 598.0),
                Point::new(400.0, 500.0),
            ),
            (
                SurfaceKind::NotificationCenter,
                Point::new(798.0, 220.0),
                Point::new(640.0, 220.0),
            ),
        ] {
            let mut app = app();
            let output = spawn_output(&mut app, 800.0, 600.0);
            for (phase, position) in [(TouchPhase::Down, start), (TouchPhase::Motion, end)] {
                app.world_mut()
                    .write_message(touch(output, 0, phase, position));
                app.update();
            }
            assert!(ui_motion(&app, output, kind).is_tracking(), "{kind:?}");
            assert!(ui_motion_surface(&app, output, kind).is_some());

            app.world_mut()
                .write_message(touch(output, 0, TouchPhase::Cancel, end));
            app.update();
            assert!(matches!(
                gesture_kind(&app, output),
                OutputGestureKind::Idle
            ));
            assert!(!ui_motion(&app, output, kind).is_tracking(), "{kind:?}");
            settle_ui_motion(&mut app);
            assert_eq!(ui_motion(&app, output, kind).position(), 0.0);
            assert!(ui_motion_surface(&app, output, kind).is_none(), "{kind:?}");
        }
    }

    #[test]
    fn swipe_preemption_cancel_and_output_removal_release_motion() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let kind = SurfaceKind::Launchpad;
        for end in [
            Some(SwipeMsg::Begin { output, fingers: 3 }),
            Some(SwipeMsg::End { cancelled: true }),
            None,
        ] {
            app.world_mut()
                .write_message(SwipeMsg::Begin { output, fingers: 4 });
            app.world_mut().write_message(SwipeMsg::Update {
                dx: 0.0,
                dy: -90.0,
                time: Duration::from_millis(100),
            });
            app.update();
            assert!(ui_motion(&app, output, kind).is_tracking());
            if let Some(end) = end {
                app.world_mut().write_message(end);
            } else {
                app.world_mut().entity_mut(output).despawn();
            }
            app.update();
            assert!(!ui_motion(&app, output, kind).is_tracking());
            settle_ui_motion(&mut app);
            assert_eq!(ui_motion(&app, output, kind).position(), 0.0);
            assert!(ui_motion_surface(&app, output, kind).is_none());
        }
    }

    fn ui_motion_surface(app: &bevy_app::App, output: Entity, kind: SurfaceKind) -> Option<Entity> {
        let world = app.world();
        world
            .try_query::<(Entity, &crate::ui::UiSurface)>()?
            .iter(world)
            .find_map(|(entity, surface)| {
                (surface.output == output && surface.kind == kind).then_some(entity)
            })
    }

    fn ui_motion(
        app: &bevy_app::App,
        output: Entity,
        kind: SurfaceKind,
    ) -> crate::animation::MotionDriver {
        ui_motion_surface(app, output, kind)
            .and_then(|surface| app.world().get::<crate::ui::UiTransition>(surface))
            .map_or_else(
                || {
                    crate::animation::MotionDriver::spring(
                        0.0,
                        crate::animation::SpringConfig::default(),
                    )
                },
                |transition| transition.driver,
            )
    }

    fn settle_ui_motion(app: &mut bevy_app::App) {
        for _ in 0..45 {
            app.world_mut()
                .resource_mut::<crate::time::FrameClock>()
                .advance(Duration::from_millis(16));
            app.update();
        }
    }

    #[test]
    fn an_extra_touch_does_not_distort_the_multi_finger_centroid() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        for slot in 0..4 {
            app.world_mut().write_message(touch(
                output,
                slot,
                TouchPhase::Down,
                Point::new(200.0 + slot as f64 * 100.0, 200.0),
            ));
            app.update();
        }
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::MultiFinger(_)
        ));
        app.world_mut()
            .write_message(touch(output, 4, TouchPhase::Down, Point::new(700.0, 500.0)));
        app.update();
        assert!(matches!(
            gesture_kind(&app, output),
            OutputGestureKind::MultiFinger(_)
        ));
        app.world_mut()
            .resource_mut::<crate::ops::PendingOps>()
            .take();

        app.world_mut().write_message(touch(
            output,
            0,
            TouchPhase::Motion,
            Point::new(300.0, 200.0),
        ));
        app.update();
        let ops = app
            .world_mut()
            .resource_mut::<crate::ops::PendingOps>()
            .take();
        let progress = ops
            .iter()
            .find_map(|op| match op {
                crate::ops::Op::GestureProgress(progress) => Some(progress),
                _ => None,
            })
            .expect("multi-finger motion produced no progress");
        assert!(
            (progress.distance.x - 25.0).abs() < 0.01,
            "extra touch distorted the centroid: {progress:?}"
        );
    }

    #[test]
    fn title_bar_touch_keeps_the_single_stage() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let pos = Point::new(150.0, 101.0);

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, pos));
        app.update();
        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Up, pos));
        app.update();
        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );
    }

    #[test]
    fn stage_pointer_click_carries_the_touch_position() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let pos = Point::new(210.0, 130.0);

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, pos));
        app.update();
        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Up, pos));
        app.update();

        let ops = app
            .world_mut()
            .resource_mut::<crate::ops::PendingOps>()
            .take();
        let click = ops
            .iter()
            .find_map(|op| match op {
                crate::ops::Op::PointerClick { output, x, y } => Some((*output, *x, *y)),
                _ => None,
            })
            .expect("a stage tap must synthesize a pointer click");
        assert_eq!(click, (output, pos.x, pos.y));
    }

    #[test]
    fn mixed_background_drag_keeps_raw_relative_motion() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let pos = Point::new(210.0, 130.0);
        let moved = Point::new(230.0, 126.0);
        assert_eq!(
            touchpad_ops(
                &mut app,
                30,
                [
                    touch_at(output, 0, TouchPhase::Down, pos, 10),
                    touch_at(output, 0, TouchPhase::Motion, moved, 20),
                    touch_at(output, 0, TouchPhase::Up, moved, 30),
                ]
            ),
            [Op::PointerMotion {
                output,
                dx: 20.0,
                dy: -4.0
            }]
        );
    }

    #[test]
    fn screen_touchpad_long_press_fires_once_at_450_ms() {
        let (mut app, output) = screen_touchpad_app();
        let pos = Point::new(300.0, 200.0);
        assert_eq!(
            touchpad_ops(
                &mut app,
                10,
                [touch_at(output, 0, TouchPhase::Down, pos, 10)]
            ),
            [Op::ArmTimerAt(
                TimerKey::TouchpadLongPress,
                Duration::from_millis(460)
            )]
        );
        assert!(touchpad_ops(&mut app, 459, []).is_empty());
        let [press, release] = clicks(output, PointerButton::Secondary);
        assert_eq!(
            touchpad_ops(&mut app, 460, []),
            [press, release, Op::DisarmTimer(TimerKey::TouchpadLongPress)]
        );
        assert!(
            touchpad_ops(
                &mut app,
                600,
                [touch_at(output, 0, TouchPhase::Up, pos, 600)]
            )
            .is_empty()
        );
    }

    #[test]
    fn screen_touchpad_two_finger_tap_consumes_the_remaining_contact() {
        let (mut app, output) = screen_touchpad_app();
        let first = Point::new(300.0, 200.0);
        let second = Point::new(325.0, 212.0);
        touchpad_ops(
            &mut app,
            10,
            [touch_at(output, 0, TouchPhase::Down, first, 10)],
        );
        assert_eq!(
            touchpad_ops(
                &mut app,
                40,
                [touch_at(output, 1, TouchPhase::Down, second, 40)]
            ),
            [Op::DisarmTimer(TimerKey::TouchpadLongPress)]
        );
        assert_eq!(
            touchpad_ops(
                &mut app,
                80,
                [touch_at(output, 1, TouchPhase::Up, second, 80)]
            ),
            clicks(output, PointerButton::Secondary)
        );
        assert!(touchpad_ops(&mut app, 500, []).is_empty());
        assert!(
            touchpad_ops(
                &mut app,
                550,
                [
                    touch_at(output, 0, TouchPhase::Motion, Point::new(342.0, 200.0), 520),
                    touch_at(output, 0, TouchPhase::Up, first, 550),
                ]
            )
            .is_empty()
        );
        assert_eq!(
            touchpad_ops(
                &mut app,
                630,
                [
                    touch_at(output, 0, TouchPhase::Down, first, 590),
                    touch_at(output, 0, TouchPhase::Up, first, 630),
                ]
            ),
            clicks(output, PointerButton::Primary)
        );
    }

    #[test]
    fn screen_touchpad_scroll_respects_contact_order_within_an_update() {
        let (mut app, output) = screen_touchpad_app();
        let first = Point::new(300.0, 200.0);
        let second = Point::new(320.0, 200.0);
        assert_eq!(
            touchpad_ops(
                &mut app,
                90,
                [
                    touch_at(output, 0, TouchPhase::Down, first, 10),
                    touch_at(output, 1, TouchPhase::Down, second, 20),
                    touch_at(output, 0, TouchPhase::Motion, Point::new(300.0, 220.0), 30),
                    touch_at(output, 1, TouchPhase::Motion, Point::new(320.0, 216.0), 40),
                    touch_at(output, 0, TouchPhase::Up, first, 50),
                    touch_at(output, 1, TouchPhase::Motion, Point::new(320.0, 235.0), 60),
                    touch_at(output, 1, TouchPhase::Up, second, 90),
                ]
            ),
            [
                Op::PointerAxis {
                    output,
                    dx: 0.0,
                    dy: 10.0
                },
                Op::PointerAxis {
                    output,
                    dx: 0.0,
                    dy: 8.0
                },
            ]
        );
    }

    #[test]
    fn screen_touchpad_double_tap_drag_releases_on_up_or_cancel() {
        for end in [TouchPhase::Up, TouchPhase::Cancel] {
            let (mut app, output) = screen_touchpad_app();
            let pos = Point::new(300.0, 200.0);
            let moved = Point::new(330.0, 218.0);
            assert_eq!(
                touchpad_ops(
                    &mut app,
                    60,
                    [
                        touch_at(output, 0, TouchPhase::Down, pos, 10),
                        touch_at(output, 0, TouchPhase::Up, pos, 60),
                    ]
                ),
                clicks(output, PointerButton::Primary)
            );
            assert_eq!(
                touchpad_ops(
                    &mut app,
                    90,
                    [touch_at(output, 1, TouchPhase::Down, pos, 90)]
                ),
                [Op::ArmTimerAt(
                    TimerKey::TouchpadLongPress,
                    Duration::from_millis(540)
                )]
            );
            let [press, release] = clicks(output, PointerButton::Primary);
            let ops = touchpad_ops(
                &mut app,
                100,
                [touch_at(output, 1, TouchPhase::Motion, moved, 100)],
            );
            assert!(
                matches!(ops.as_slice(), [button, Op::PointerMotion { dx, dy, .. }, Op::DisarmTimer(TimerKey::TouchpadLongPress)]
                if *button == press && *dx > 30.0 && *dy > 18.0),
                "{ops:?}"
            );
            assert_eq!(
                touchpad_ops(&mut app, 110, [touch_at(output, 1, end, moved, 110)]),
                [release]
            );
            assert!(touchpad_ops(&mut app, 600, []).is_empty());
        }
    }

    #[test]
    fn screen_touchpad_contacts_from_other_outputs_do_not_form_a_pair() {
        let (mut app, output) = screen_touchpad_app();
        let other = spawn_output(&mut app, 1024.0, 768.0);
        let pos = Point::new(300.0, 200.0);
        touchpad_ops(
            &mut app,
            10,
            [touch_at(output, 0, TouchPhase::Down, pos, 10)],
        );
        assert!(
            touchpad_ops(
                &mut app,
                50,
                [
                    touch_at(other, 1, TouchPhase::Down, pos, 30),
                    touch_at(other, 1, TouchPhase::Up, pos, 50),
                ]
            )
            .is_empty()
        );
        let [press, release] = clicks(output, PointerButton::Secondary);
        assert_eq!(
            touchpad_ops(&mut app, 460, []),
            [press, release, Op::DisarmTimer(TimerKey::TouchpadLongPress)]
        );
    }

    #[test]
    fn title_bar_pointer_click_keeps_the_single_stage() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let pos = Point::new(150.0, 101.0);

        app.world_mut().write_message(pointer(output, pos, true));
        app.update();
        app.world_mut().write_message(pointer(output, pos, false));
        app.update();
        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );
    }

    #[test]
    fn secondary_title_bar_press_opens_the_window_menu_without_raising() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let pos = Point::new(150.0, 101.0);

        app.world_mut().write_message(pointer_button(
            output,
            pos,
            crate::ui::PointerButton::Secondary,
            true,
        ));
        app.update();
        app.world_mut().write_message(pointer_button(
            output,
            pos,
            crate::ui::PointerButton::Secondary,
            false,
        ));
        app.update();

        assert_eq!(
            app.world().resource::<crate::ui::TopBarMenu>().open,
            Some(crate::ui::TopBarMenuKind::Window)
        );
        assert!(
            app.world()
                .resource::<PointerGestures>()
                .window_drag
                .is_none()
        );
        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );
        assert_eq!(
            app.world()
                .get::<crate::components::Stacking>(window)
                .unwrap()
                .0,
            1
        );
    }

    #[test]
    fn middle_title_bar_press_is_ignored() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let pos = Point::new(150.0, 101.0);

        app.world_mut().write_message(pointer_button(
            output,
            pos,
            crate::ui::PointerButton::Middle,
            true,
        ));
        app.update();
        app.world_mut().write_message(pointer_button(
            output,
            pos,
            crate::ui::PointerButton::Middle,
            false,
        ));
        app.update();

        assert!(
            app.world()
                .resource::<PointerGestures>()
                .window_drag
                .is_none()
        );
        assert_eq!(app.world().resource::<crate::ui::TopBarMenu>().open, None);
    }

    #[test]
    fn only_the_pressed_pointer_button_finishes_the_drag() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let _window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        let pos = Point::new(150.0, 101.0);

        app.world_mut().write_message(pointer(output, pos, true));
        app.update();
        assert!(
            app.world()
                .resource::<PointerGestures>()
                .window_drag
                .is_some()
        );

        app.world_mut().write_message(pointer_button(
            output,
            pos,
            crate::ui::PointerButton::Secondary,
            false,
        ));
        app.update();
        assert!(
            app.world()
                .resource::<PointerGestures>()
                .window_drag
                .is_some()
        );

        app.world_mut().write_message(pointer(output, pos, false));
        app.update();
        assert!(
            app.world()
                .resource::<PointerGestures>()
                .window_drag
                .is_none()
        );
    }

    #[test]
    fn slow_second_title_bar_click_does_not_maximize() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let pos = Point::new(150.0, 101.0);

        app.world_mut().write_message(pointer(output, pos, true));
        app.update();
        app.world_mut().write_message(pointer(output, pos, false));
        app.update();

        app.world_mut()
            .resource_mut::<crate::time::FrameClock>()
            .now = std::time::Duration::from_millis(400);
        app.world_mut().write_message(pointer(output, pos, true));
        app.update();
        app.world_mut().write_message(pointer(output, pos, false));
        app.update();

        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );
    }

    #[test]
    fn quick_second_title_bar_click_still_toggles_maximize() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let pos = Point::new(150.0, 101.0);

        app.world_mut().write_message(pointer(output, pos, true));
        app.update();
        app.world_mut().write_message(pointer(output, pos, false));
        app.update();

        app.world_mut()
            .resource_mut::<crate::time::FrameClock>()
            .now = std::time::Duration::from_millis(100);
        app.world_mut().write_message(pointer(output, pos, true));
        app.update();
        app.world_mut().write_message(pointer(output, pos, false));
        app.update();

        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Canvas
        );
    }

    #[test]
    fn title_bar_press_focuses_but_keeps_split() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let first = spawn_window_on(&mut app, output, Rect::new(50.0, 100.0, 300.0, 300.0));
        let second = spawn_window_on(&mut app, output, Rect::new(430.0, 100.0, 300.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .split(
                first,
                second,
                crate::stage::Ratio::ONE_HALF,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                |_| 0.0,
            )
            .unwrap();
        let pos = Point::new(480.0, 101.0);

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Down, pos));
        app.update();
        let mode = &app.world().get::<OutputStage>(output).unwrap().0.mode;
        assert!(matches!(
            mode,
            StageMode::Split {
                focused: Side::Second,
                ..
            }
        ));

        app.world_mut()
            .write_message(touch(output, 0, TouchPhase::Up, pos));
        app.update();
        let mode = &app.world().get::<OutputStage>(output).unwrap().0.mode;
        assert!(matches!(mode, StageMode::Split { .. }));
    }

    #[test]
    fn interacting_with_single_content_keeps_single() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        app.world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);

        app.world_mut()
            .write_message(super::super::ClientMsg::InteractedWith(window));
        app.update();
        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );

        let child = spawn_child_on(
            &mut app,
            output,
            window,
            Rect::new(180.0, 180.0, 240.0, 160.0),
        );
        app.world_mut()
            .write_message(super::super::ClientMsg::InteractedWith(child));
        app.update();
        assert_eq!(
            app.world().get::<OutputStage>(output).unwrap().0.mode,
            StageMode::Single(window)
        );
    }

    #[test]
    fn interacting_with_canvas_content_still_floats() {
        let mut app = app();
        let output = spawn_output(&mut app, 800.0, 600.0);
        let window = spawn_window_on(&mut app, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        let other = spawn_window_on(&mut app, output, Rect::new(450.0, 100.0, 300.0, 200.0));
        let stage = &mut app.world_mut().get_mut::<OutputStage>(output).unwrap().0;
        stage.recents = vec![
            crate::stage::RecentItem::Single(other),
            crate::stage::RecentItem::Single(window),
        ];
        stage.mode = StageMode::Canvas;

        app.world_mut()
            .write_message(super::super::ClientMsg::InteractedWith(window));
        app.update();
        let stage = app.world().get::<OutputStage>(output).unwrap();
        assert_eq!(stage.0.mode, StageMode::Canvas);
        assert_eq!(
            stage.0.recents.first(),
            Some(&crate::stage::RecentItem::Single(window))
        );
    }
}
