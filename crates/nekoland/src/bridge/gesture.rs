use super::*;

pub(crate) fn gesture_pause(state: &mut Nekoland, slot: u64) {
    if let Some((active, gesture)) = state.touch_gestures.bottom.as_mut()
        && active.0 as u64 == slot
    {
        gesture.mark_paused();
    }
}

fn gesture_centroid(state: &Nekoland, slots: &HashSet<TouchSlot>) -> ShellPoint {
    let mut sum = ShellPoint::ZERO;
    let mut count = 0.0;
    for slot in slots {
        if let Some(position) = state.touch_positions.get(&slot.0) {
            sum.x += position.x;
            sum.y += position.y;
            count += 1.0;
        }
    }
    if count > 0.0 {
        ShellPoint::new(sum.x / count, sum.y / count)
    } else {
        ShellPoint::ZERO
    }
}

pub(super) fn pan_canvas_from_touches(state: &mut Nekoland, output: Entity) {
    let Some(slots) = state
        .touch_gestures
        .canvas
        .as_ref()
        .map(|gesture| gesture.slots.clone())
    else {
        return;
    };
    let last = state
        .touch_gestures
        .canvas
        .as_ref()
        .map(|gesture| gesture.last)
        .unwrap_or_default();
    let centroid = gesture_centroid(state, &slots);
    let delta = centroid - last;
    if let Some(gesture) = state.touch_gestures.canvas.as_mut() {
        gesture.last = centroid;
    }
    if delta.x.abs() < 0.01 && delta.y.abs() < 0.01 {
        return;
    }
    state.shell.pan_canvas(output, -delta.x, -delta.y);
    state.shell.relayout();
    state.queue_redraw(output);
}

pub(super) fn pan_canvas(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    state.shell.pan_canvas(output, dx, dy);
    state.shell.relayout();
    state.queue_redraw(output);
}

pub(super) fn window_drag_candidate(
    state: &Nekoland,
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
) -> Option<WindowDrag> {
    let world = state.shell.world();
    let mut windows: Vec<(Entity, u32)> = world
        .iter_entities()
        .filter_map(|entity| {
            let entity = entity.id();
            let on_output = world.get::<OnOutput>(entity)?;
            world.get::<nekoland_shell::components::Window>(entity)?;
            world.get::<LayoutRect>(entity)?;
            if on_output.0 != output || !window_is_on_stage(world, output, entity) {
                return None;
            }
            let stack = world
                .get::<Stacking>(entity)
                .map_or(0, |stacking| stacking.0);
            Some((entity, stack))
        })
        .collect();
    windows.sort_by_key(|(entity, stack)| (*stack, *entity));
    for (window, _) in windows.into_iter().rev() {
        let rect = state.shell.world().get::<LayoutRect>(window)?.0;
        let config = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.clone())
            .unwrap_or_default();
        let touchscreen = state
            .shell
            .world()
            .get_resource::<InputDevices>()
            .is_some_and(|devices| {
                devices
                    .touchscreens
                    .values()
                    .any(|mapped| *mapped == output)
            });
        let metrics = nekoland_shell::ui::UiMetrics::of(nekoland_shell::ui::Density::resolve(
            &config,
            touchscreen,
            false,
        ));
        let resize_edge = metrics.resize_edge as f64;
        let title_height = metrics.title_bar_height as f64;
        let local = ShellPoint::new(point.x - rect.x, point.y - rect.y);
        let title_follow = local.y < 0.0 && local.y >= -title_height;
        if !title_follow
            && (local.x < -resize_edge
                || local.y < -resize_edge
                || local.x > rect.width + resize_edge
                || local.y > rect.height + resize_edge)
        {
            continue;
        }
        if title_follow {
            if local.x >= 0.0 && local.x < rect.width - 48.0 {
                return Some(WindowDrag {
                    slot,
                    window,
                    start: point,
                    origin: rect,
                    kind: WindowDragKind::Move,
                });
            }
            continue;
        }
        let left = local.x <= resize_edge;
        let right = local.x >= rect.width - resize_edge;
        let top = local.y <= resize_edge;
        let bottom = local.y >= rect.height - resize_edge;
        let kind = if top && left {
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
        } else if bottom {
            WindowDragKind::ResizeBottom
        } else {
            continue;
        };
        return Some(WindowDrag {
            slot,
            window,
            start: point,
            origin: rect,
            kind,
        });
    }
    None
}

pub(super) fn apply_window_drag(state: &mut Nekoland, drag: WindowDrag, point: ShellPoint) {
    if state.shell.world().get_entity(drag.window).is_err() {
        return;
    }
    if drag.kind == WindowDragKind::Move
        && state
            .shell
            .world()
            .get::<nekoland_shell::components::OutputStage>(
                state
                    .shell
                    .world()
                    .get::<OnOutput>(drag.window)
                    .map(|on| on.0)
                    .unwrap_or(Entity::PLACEHOLDER),
            )
            .is_some_and(|stage| {
                matches!(
                    stage.0.mode,
                    nekoland_shell::stage::StageMode::Single(window) if window == drag.window
                )
            })
    {
        return;
    }
    let output = state
        .shell
        .world()
        .get::<OnOutput>(drag.window)
        .map(|on| on.0)
        .unwrap_or(Entity::PLACEHOLDER);
    let viewport = state
        .shell
        .world()
        .get::<nekoland_shell::components::CanvasViewport>(output)
        .copied()
        .unwrap_or_default();
    let delta = ShellPoint::new(point.x - drag.start.x, point.y - drag.start.y);
    if drag.kind == WindowDragKind::Move {
        update_snap_preview(state, drag.window, point);
    }
    let (mut x, mut y, mut width, mut height) = (
        drag.origin.x,
        drag.origin.y,
        drag.origin.width,
        drag.origin.height,
    );
    use WindowDragKind::*;
    if matches!(
        drag.kind,
        Move | ResizeLeft | ResizeTopLeft | ResizeBottomLeft
    ) {
        x += delta.x;
    }
    if matches!(drag.kind, Move | ResizeTop | ResizeTopLeft | ResizeTopRight) {
        y += delta.y;
    }
    if matches!(drag.kind, ResizeLeft | ResizeTopLeft | ResizeBottomLeft) {
        width -= delta.x;
    }
    if matches!(drag.kind, ResizeRight | ResizeTopRight | ResizeBottomRight) {
        width += delta.x;
    }
    if matches!(drag.kind, ResizeTop | ResizeTopLeft | ResizeTopRight) {
        height -= delta.y;
    }
    if matches!(
        drag.kind,
        ResizeBottom | ResizeBottomLeft | ResizeBottomRight
    ) {
        height += delta.y;
    }
    const MIN_WIDTH: f64 = 240.0;
    const MIN_HEIGHT: f64 = 160.0;
    if width < MIN_WIDTH {
        if matches!(drag.kind, ResizeLeft | ResizeTopLeft | ResizeBottomLeft) {
            x -= MIN_WIDTH - width;
        }
        width = MIN_WIDTH;
    }
    if height < MIN_HEIGHT {
        if matches!(drag.kind, ResizeTop | ResizeTopLeft | ResizeTopRight) {
            y -= MIN_HEIGHT - height;
        }
        height = MIN_HEIGHT;
    }
    let canvas = ShellRect::new(viewport.x + x, viewport.y + y, width, height);
    state.shell.set_window_canvas_geometry(
        drag.window,
        canvas,
        ShellRect::new(x, y, width, height),
    );
    state.shell.relayout();
    raise_window(state, drag.window);
    let focus = Entity::PLACEHOLDER;
    let _ = focus;
    state.queue_redraw(output);
}

fn update_snap_preview(state: &mut Nekoland, window: Entity, point: ShellPoint) {
    let output = state
        .shell
        .world()
        .get::<OnOutput>(window)
        .map(|on| on.0)
        .unwrap_or(Entity::PLACEHOLDER);
    let area = state
        .shell
        .world()
        .get::<nekoland_shell::components::WorkArea>(output)
        .map(|area| area.0)
        .unwrap_or_default();
    const EDGE: f64 = 24.0;
    let preview = if point.x <= area.x + EDGE {
        Some(nekoland_shell::components::SnapPreview {
            window,
            left: true,
            maximized: false,
        })
    } else if point.x >= area.x + area.width - EDGE {
        Some(nekoland_shell::components::SnapPreview {
            window,
            left: false,
            maximized: false,
        })
    } else if point.y <= area.y + EDGE {
        Some(nekoland_shell::components::SnapPreview {
            window,
            left: false,
            maximized: true,
        })
    } else {
        None
    };
    state.shell.set_snap_preview(window, preview);
}

pub(super) fn clear_snap_preview(state: &mut Nekoland) {
    let outputs: Vec<Entity> = state.outputs.iter().map(|(entity, _)| *entity).collect();
    for output in outputs {
        state.shell.clear_snap_previews(output);
    }
}

pub(super) fn finish_window_drag(
    state: &mut Nekoland,
    output: Entity,
    drag: WindowDrag,
    end: ShellPoint,
    now: Duration,
) {
    clear_snap_preview(state);
    let dx = end.x - drag.start.x;
    let dy = end.y - drag.start.y;
    let distance = (dx * dx + dy * dy).sqrt();
    if drag.kind == WindowDragKind::Move && distance <= 10.0 {
        let double = state
            .touch_gestures
            .last_title_click
            .is_some_and(|(window, pos, at)| {
                window == drag.window
                    && now.saturating_sub(at) <= Duration::from_millis(300)
                    && (pos.x - drag.start.x).abs() < 16.0
                    && (pos.y - drag.start.y).abs() < 16.0
            });
        if double {
            state.touch_gestures.last_title_click = None;
            let maximized = state
                .shell
                .world()
                .get::<nekoland_shell::components::OutputStage>(output)
                .is_some_and(|stage| {
                    matches!(
                        stage.0.mode,
                        nekoland_shell::stage::StageMode::Single(window) if window == drag.window
                    )
                });
            if maximized {
                state.shell.restore_window(output, drag.window);
            } else {
                state.shell.maximize_window(output, drag.window);
            }
            state.shell.relayout();
        } else {
            state.touch_gestures.last_title_click = Some((drag.window, drag.start, now));
            let single = state
                .shell
                .world()
                .get::<nekoland_shell::components::OutputStage>(output)
                .is_some_and(|stage| {
                    matches!(
                        stage.0.mode,
                        nekoland_shell::stage::StageMode::Single(window) if window == drag.window
                    )
                });
            if !single {
                state.shell.focus_floating(output, drag.window);
                raise_window(state, drag.window);
                state.shell.relayout();
            }
        }
        state.queue_redraw(output);
        return;
    }
    state.touch_gestures.last_title_click = None;
    if drag.kind != WindowDragKind::Move {
        state.queue_redraw(output);
        return;
    }
    if dy > 24.0 {
        state.shell.restore_window(output, drag.window);
        let viewport = state
            .shell
            .world()
            .get::<nekoland_shell::components::CanvasViewport>(output)
            .copied()
            .unwrap_or_default();
        let canvas = state
            .shell
            .world()
            .get::<nekoland_shell::components::CanvasRect>(drag.window)
            .map(|rect| rect.0)
            .unwrap_or(ShellRect::new(0.0, 0.0, 720.0, 480.0));
        let x = end.x - viewport.x - canvas.width * 0.5;
        let y = end.y - viewport.y - 20.0;
        state.shell.set_window_canvas_geometry(
            drag.window,
            ShellRect::new(viewport.x + x, viewport.y + y, canvas.width, canvas.height),
            ShellRect::new(x, y, canvas.width, canvas.height),
        );
        state.shell.relayout();
        state.queue_redraw(output);
        return;
    }
    let area = state
        .shell
        .world()
        .get::<nekoland_shell::components::WorkArea>(output)
        .map(|area| area.0)
        .unwrap_or_default();
    const EDGE: f64 = 24.0;
    let left = end.x <= area.x + EDGE;
    let right = end.x >= area.x + area.width - EDGE;
    let top = end.y <= area.y + EDGE;
    let maximized = state
        .shell
        .world()
        .get::<nekoland_shell::components::OutputStage>(output)
        .is_some_and(|stage| {
            matches!(
                stage.0.mode,
                nekoland_shell::stage::StageMode::Single(window) if window == drag.window
            )
        });
    if top && !maximized {
        state.shell.maximize_window(output, drag.window);
        state.shell.relayout();
        crate::transaction::begin(state, output, "maximize", None);
        state.queue_redraw(output);
        return;
    }
    if maximized && (left || right) {
        state.shell.restore_window(output, drag.window);
        if (left || right) && split_window(state, output, drag.window, left) {
            state.shell.relayout();
            state.queue_redraw(output);
            return;
        }
        let viewport = state
            .shell
            .world()
            .get::<nekoland_shell::components::CanvasViewport>(output)
            .copied()
            .unwrap_or_default();
        let canvas = state
            .shell
            .world()
            .get::<nekoland_shell::components::CanvasRect>(drag.window)
            .map(|rect| rect.0)
            .unwrap_or(ShellRect::new(0.0, 0.0, 720.0, 480.0));
        let x = end.x - viewport.x - canvas.width * 0.5;
        let y = end.y - viewport.y - 20.0;
        state.shell.set_window_canvas_geometry(
            drag.window,
            ShellRect::new(viewport.x + x, viewport.y + y, canvas.width, canvas.height),
            ShellRect::new(x, y, canvas.width, canvas.height),
        );
        state.shell.relayout();
    } else {
        if (left || right) && split_window(state, output, drag.window, left) {
            state.shell.relayout();
            state.queue_redraw(output);
            return;
        }
        state.shell.relayout();
    }
    state.queue_redraw(output);
}

fn split_window(state: &mut Nekoland, output: Entity, window: Entity, left: bool) -> bool {
    let world = state.shell.world();
    let mut windows: Vec<(Entity, u32)> = world
        .try_query_filtered::<(
            Entity,
            &nekoland_shell::components::OnOutput,
            Option<&Stacking>,
        ), (
            With<nekoland_shell::components::Window>,
            With<nekoland_shell::components::LayoutRect>,
            Without<nekoland_shell::components::Unmapped>,
        )>()
        .map(|mut query| {
            query
                .iter(world)
                .filter(|(_, on, _)| on.0 == output)
                .map(|(entity, _, stacking)| (entity, stacking.map_or(0, |stack| stack.0)))
                .collect()
        })
        .unwrap_or_default();
    windows.sort_by_key(|(_, stack)| *stack);
    let other = windows
        .into_iter()
        .map(|(entity, _)| entity)
        .find(|candidate| *candidate != window);
    let Some(other) = other else {
        return false;
    };
    let (first, second) = if left {
        (window, other)
    } else {
        (other, window)
    };
    state.shell.split(
        output,
        first,
        second,
        nekoland_shell::stage::Ratio::ONE_HALF,
    );
    true
}

pub(super) fn apply_osk_drag(state: &mut Nekoland, drag: OskDrag, point: ShellPoint) {
    let output = state.outputs.first().map(|(entity, _)| *entity);
    let Some(output) = output else {
        return;
    };
    let floating = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| osk.form == nekoland_shell::osk::OskForm::Floating);
    if !floating {
        return;
    }
    let delta = ShellPoint::new(point.x - drag.start.x, point.y - drag.start.y);
    state.shell.set_osk_position(ShellPoint::new(
        drag.position.x + delta.x,
        drag.position.y + delta.y,
    ));
    refresh_osk_work_area(state, output);
    state.queue_all_outputs();
}

pub(super) fn window_is_on_stage(
    world: &bevy_ecs::prelude::World,
    output: Entity,
    entity: Entity,
) -> bool {
    if world
        .get::<nekoland_shell::components::Unmapped>(entity)
        .is_some()
    {
        return false;
    }
    let Some(stage) = world
        .get::<nekoland_shell::components::OutputStage>(output)
        .map(|stage| stage.0.mode.clone())
    else {
        return true;
    };
    let mut root = entity;
    while let Some(parent) = world
        .get::<nekoland_shell::components::ParentWindow>(root)
        .map(|parent| parent.0)
    {
        root = parent;
    }
    match stage {
        StageMode::Canvas => true,
        StageMode::Single(window) => root == window,
        StageMode::Split { first, second, .. } => root == first || root == second,
        StageMode::Overview { .. } => false,
    }
}

pub(super) fn window_at_point(
    state: &Nekoland,
    output: Entity,
    point: ShellPoint,
) -> Option<Entity> {
    let world = state.shell.world();
    let mut windows: Vec<(Entity, u32)> = world
        .iter_entities()
        .filter_map(|entity| {
            let entity = entity.id();
            let on_output = world.get::<OnOutput>(entity)?;
            world.get::<nekoland_shell::components::Window>(entity)?;
            let rect = world.get::<LayoutRect>(entity)?;
            if on_output.0 != output || !window_is_on_stage(world, output, entity) {
                return None;
            }
            if !ShellRect::new(rect.0.x, rect.0.y, rect.0.width, rect.0.height).contains(point) {
                return None;
            }
            let stack = world
                .get::<Stacking>(entity)
                .map_or(0, |stacking| stacking.0);
            Some((entity, stack))
        })
        .collect();
    windows.sort_by_key(|(entity, stack)| (*stack, *entity));
    windows.last().map(|(entity, _)| *entity)
}

pub(super) fn begin_touchpad(
    state: &mut Nekoland,
    slot: TouchSlot,
    point: ShellPoint,
    now: Duration,
) {
    state.touch_gestures.touchpad = Some(TouchpadDrag {
        slot,
        last: point,
        start: point,
        start_time: now,
        moved: false,
    });
    state.touch_gestures.ignored.insert(slot);
}

pub(super) fn move_touchpad(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
) {
    let Some(mut pad) = state.touch_gestures.touchpad.clone() else {
        return;
    };
    if pad.slot != slot {
        return;
    }
    let delta = ShellPoint::new(point.x - pad.last.x, point.y - pad.last.y);
    let total = ((point.x - pad.start.x).powi(2) + (point.y - pad.start.y).powi(2)).sqrt();
    if total > 8.0 {
        pad.moved = true;
    }
    if pad.moved {
        let screen = state
            .shell
            .world()
            .get::<OutputMode>(output)
            .map(|mode| mode.logical_size())
            .unwrap_or_default();
        let mut pointer = state.pointer_location + delta;
        pointer.x = pointer.x.clamp(0.0, (screen.width - 1.0).max(0.0));
        pointer.y = pointer.y.clamp(0.0, (screen.height - 1.0).max(0.0));
        state.pointer_location = pointer;
        state.touch_gestures.touchpad = Some(TouchpadDrag {
            last: point,
            moved: true,
            ..pad.clone()
        });
        let focus = focus_under(state, output, pointer.x, pointer.y);
        if let Some(pointer_handle) = state.seat.get_pointer() {
            pointer_handle.motion(
                state,
                focus,
                &MotionEvent {
                    location: Point::<f64, Logical>::from((pointer.x, pointer.y)),
                    serial: Serial::from(state.next_serial),
                    time: smithay::backend::input::InputTime::from_millis(millis_u32(
                        state.clock_now(),
                    )),
                },
            );
            state.next_serial += 1;
            pointer_handle.frame(state);
        }
    } else {
        pad.last = point;
        state.touch_gestures.touchpad = Some(pad);
    }
}

pub(super) fn finish_touchpad(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    end: ShellPoint,
    now: Duration,
) -> bool {
    let Some(pad) = state.touch_gestures.touchpad.clone() else {
        return false;
    };
    if pad.slot != slot {
        return false;
    }
    state.touch_gestures.touchpad = None;
    let distance = ((end.x - pad.start.x).powi(2) + (end.y - pad.start.y).powi(2)).sqrt();
    let elapsed = now.saturating_sub(pad.start_time).as_millis();
    if !pad.moved
        && distance <= 8.0
        && elapsed <= 450
        && let Some(pointer) = state.seat.get_pointer()
    {
        let serial = Serial::from(state.next_serial);
        state.next_serial += 1;
        let time = smithay::backend::input::InputTime::from_millis(millis_u32(state.clock_now()));
        pointer.button(
            state,
            &ButtonEvent {
                serial,
                time,
                button: 0x110,
                state: ButtonState::Pressed,
            },
        );
        pointer.frame(state);
        let serial = Serial::from(state.next_serial);
        state.next_serial += 1;
        pointer.button(
            state,
            &ButtonEvent {
                serial,
                time,
                button: 0x110,
                state: ButtonState::Released,
            },
        );
        pointer.frame(state);
    }
    state.queue_redraw(output);
    true
}

pub(crate) fn pointer_motion_from_touchpad(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    let Some(focus) = focus_under(
        state,
        output,
        state.pointer_location.x + dx,
        state.pointer_location.y + dy,
    ) else {
        return;
    };
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    let screen = state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_default();
    state.pointer_location.x =
        (state.pointer_location.x + dx).clamp(0.0, (screen.width - 1.0).max(0.0));
    state.pointer_location.y =
        (state.pointer_location.y + dy).clamp(0.0, (screen.height - 1.0).max(0.0));
    let serial = Serial::from(state.next_serial);
    state.next_serial = state.next_serial.saturating_add(1);
    pointer.motion(
        state,
        Some(focus),
        &MotionEvent {
            location: Point::<f64, Logical>::from((
                state.pointer_location.x,
                state.pointer_location.y,
            )),
            serial,
            time: smithay::backend::input::InputTime::from_millis(millis_u32(state.clock_now())),
        },
    );
    pointer.frame(state);
}

pub(crate) fn pointer_click_from_touchpad(state: &mut Nekoland, output: Entity) {
    let Some(focus) = focus_under(
        state,
        output,
        state.pointer_location.x,
        state.pointer_location.y,
    ) else {
        return;
    };
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    let time = smithay::backend::input::InputTime::from_millis(millis_u32(state.clock_now()));
    let serial = Serial::from(state.next_serial);
    state.next_serial = state.next_serial.saturating_add(1);
    pointer.motion(
        state,
        Some(focus),
        &MotionEvent {
            location: Point::<f64, Logical>::from((
                state.pointer_location.x,
                state.pointer_location.y,
            )),
            serial,
            time,
        },
    );
    pointer.frame(state);
    for state_button in [ButtonState::Pressed, ButtonState::Released] {
        let serial = Serial::from(state.next_serial);
        state.next_serial = state.next_serial.saturating_add(1);
        pointer.button(
            state,
            &ButtonEvent {
                serial,
                time,
                button: 0x110,
                state: state_button,
            },
        );
        pointer.frame(state);
    }
}

pub(super) fn note_window_interaction(
    state: &mut Nekoland,
    output: Entity,
    x: f64,
    y: f64,
    surface: &WlSurface,
) {
    let mut root = surface.clone();
    while let Some(parent) = smithay::wayland::compositor::get_parent(&root) {
        root = parent;
    }
    let Some(mut entity) = crate::runtime::surface_entity(&root) else {
        return;
    };
    while let Some(parent) = state
        .shell
        .world()
        .get::<ParentWindow>(entity)
        .map(|parent| parent.0)
    {
        entity = parent;
    }
    let Some(mode) = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.mode.clone())
    else {
        return;
    };
    match mode {
        StageMode::Canvas | StageMode::Single(_) => {
            state.shell.focus_floating(output, entity);
            raise_window(state, entity);
        }
        StageMode::Split { first, second, .. } => {
            let point = ShellPoint::new(x, y);
            let side = [first, second].into_iter().find_map(|window| {
                state
                    .shell
                    .world()
                    .get::<LayoutRect>(window)
                    .filter(|rect| {
                        ShellRect::new(rect.0.x, rect.0.y, rect.0.width, rect.0.height)
                            .contains(point)
                    })
                    .map(|_| window)
            });
            if let Some(window) = side {
                state.shell.focus_side(
                    output,
                    if window == first {
                        Side::First
                    } else {
                        Side::Second
                    },
                );
            }
        }
        _ => {}
    }
}

pub(super) fn touch_sample(
    slot: TouchSlot,
    phase: TouchPhase,
    x: f64,
    y: f64,
    time: Duration,
) -> TouchSample {
    TouchSample {
        slot,
        phase,
        pos: ShellPoint::new(x, y),
        time,
    }
}

pub(super) fn gesture_config(state: &Nekoland) -> nekoland_config::GesturesConfig {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.gestures.clone())
        .unwrap_or_default()
}

pub(super) fn stage_kind(state: &Nekoland, output: Entity) -> StageKind {
    state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.mode.kind())
        .unwrap_or(StageKind::Canvas)
}

pub(super) fn apply_gesture(state: &mut Nekoland, output: Entity, action: GestureKind) {
    reset_follow_visual(state, output);
    let current = stage_kind(state, output);
    let changes = match action {
        GestureKind::WindowList => current != StageKind::Overview,
        GestureKind::Launchpad => false,
        GestureKind::NextApp | GestureKind::PreviousApp => {
            matches!(current, StageKind::Single | StageKind::Split)
        }
        GestureKind::ControlCenter | GestureKind::NotificationCenter | GestureKind::Cancel => false,
    };
    if !changes {
        state.queue_redraw(output);
        return;
    }

    crate::transaction::finish(state, "superseded by gesture");
    state.shell.stage_action(output, action);
    state.shell.relayout();
    crate::transaction::begin(state, output, "gesture", None);
    if matches!(action, GestureKind::NextApp | GestureKind::PreviousApp) {
        animate_foreground(state, output);
    }
    state.queue_redraw(output);
}

fn animate_foreground(state: &mut Nekoland, output: Entity) {
    let window = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .and_then(|stage| stage.0.mode.focused());
    let Some(window) = window else {
        return;
    };
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| SpringConfig {
            stiffness: config.0.animation.stiffness,
            damping_ratio: config.0.animation.damping_ratio,
            slowdown: config.0.animation.slowdown,
        })
        .unwrap_or_default();
    let start = Visual {
        offset: ShellPoint::new(0.0, 24.0),
        scale: 1.0,
        alpha: 0.55,
        corner_radius: 0.0,
    };
    let target = Visual::default();
    let last = state
        .shell
        .world()
        .get_resource::<nekoland_shell::time::FrameClock>()
        .map(|clock| clock.now)
        .unwrap_or_default();
    state.shell.animate_visual(
        window,
        VisualAnimation {
            spring: VisualSpring::from_visual(start, target, config),
            last,
        },
    );
}

pub(super) fn reset_follow_visual(state: &mut Nekoland, output: Entity) {
    state.shell.reset_visuals(output);
}

pub(super) fn begin_divider_drag(
    state: &Nekoland,
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
) -> Option<DividerDrag> {
    let area = state.shell.world().get::<WorkArea>(output)?.0;
    let mode = state
        .shell
        .world()
        .get::<OutputStage>(output)?
        .0
        .mode
        .clone();
    let StageMode::Split { ratio, .. } = mode else {
        return None;
    };
    let vertical = area.height > area.width;
    let point = ShellPoint::new(x, y);
    divider_hit(area, ratio, vertical, point).then_some(DividerDrag {
        slot,
        output,
        vertical,
        position: point,
    })
}

pub(super) fn finish_divider_drag(state: &mut Nekoland, drag: DividerDrag) {
    let Some(area) = state
        .shell
        .world()
        .get::<WorkArea>(drag.output)
        .map(|area| area.0)
    else {
        return;
    };
    let mode = state
        .shell
        .world()
        .get::<OutputStage>(drag.output)
        .map(|stage| stage.0.mode.clone());
    let Some(StageMode::Split { first, second, .. }) = mode else {
        return;
    };
    let position = if drag.vertical {
        drag.position.y
    } else {
        drag.position.x
    };
    crate::transaction::finish(state, "superseded by divider");
    if let Some(keep) = leaves_split(area, position, drag.vertical) {
        let keep = match keep {
            Side::First => first,
            Side::Second => second,
        };
        state.shell.leave_split(drag.output, keep);
    } else {
        let ratio = nearest_ratio(area, position, drag.vertical);
        state.shell.set_split_ratio(drag.output, ratio);
    }
    state.shell.relayout();
    crate::transaction::begin(state, drag.output, "split ratio", None);
    state.queue_redraw(drag.output);
}

pub(crate) fn focus_under(
    state: &Nekoland,
    output: Entity,
    x: f64,
    y: f64,
) -> Option<(WlSurface, Point<f64, Logical>)> {
    if let Some(focus) = layer_under(
        state,
        output,
        x,
        y,
        &[LayerShellLayer::Overlay, LayerShellLayer::Top],
    ) {
        return Some(focus);
    }
    let mode = state
        .shell
        .world()
        .get::<OutputStage>(output)?
        .0
        .mode
        .clone();
    if !matches!(
        mode,
        StageMode::Canvas | StageMode::Single(_) | StageMode::Split { .. }
    ) {
        return layer_under(
            state,
            output,
            x,
            y,
            &[LayerShellLayer::Bottom, LayerShellLayer::Background],
        );
    }
    let world = state.shell.world();
    let mut candidates: Vec<(Entity, u32)> = world
        .iter_entities()
        .filter_map(|entity| {
            let entity = entity.id();
            state.handles.windows.get(&entity)?;
            world.get::<LayoutRect>(entity)?;
            let on_output = world.get::<OnOutput>(entity)?;
            if on_output.0 != output || !window_is_on_stage(world, output, entity) {
                return None;
            }
            let stacking = world.get::<Stacking>(entity).map_or(0, |value| value.0);
            Some((entity, stacking))
        })
        .collect();
    candidates.sort_by_key(|(entity, stacking)| (*stacking, *entity));
    for (window_entity, _) in candidates.into_iter().rev() {
        let window = state.handles.windows.get(&window_entity)?.clone();
        let rect = state.shell.world().get::<LayoutRect>(window_entity)?.0;
        let content_offset = window_content_offset(state.shell.world(), window_entity, rect);
        let local = Point::<f64, Logical>::from((
            x - rect.x - content_offset.x,
            y - rect.y - content_offset.y,
        ));
        if let Some((surface, surface_loc)) = window.surface_under(local, WindowSurfaceType::ALL) {
            return Some((
                surface,
                Point::<f64, Logical>::from((
                    rect.x + content_offset.x + surface_loc.x as f64,
                    rect.y + content_offset.y + surface_loc.y as f64,
                )),
            ));
        }
    }
    layer_under(
        state,
        output,
        x,
        y,
        &[LayerShellLayer::Bottom, LayerShellLayer::Background],
    )
}

pub(crate) fn tablet_focus_under(
    state: &Nekoland,
    output: Entity,
    position: ShellPoint,
) -> Option<(WlSurface, Point<f64, Logical>)> {
    focus_under(state, output, position.x, position.y)
}

pub(super) fn layer_under(
    state: &Nekoland,
    output_entity: Entity,
    x: f64,
    y: f64,
    layers: &[LayerShellLayer],
) -> Option<(WlSurface, Point<f64, Logical>)> {
    let (_, output) = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output_entity)?;
    let map = layer_map_for_output(output);
    for layer in layers {
        if let Some(surface) = map.layer_under(*layer, Point::<f64, Logical>::from((x, y))) {
            let geometry = map.layer_geometry(surface)?;
            let local =
                Point::<f64, Logical>::from((x - geometry.loc.x as f64, y - geometry.loc.y as f64));
            if let Some((surface, location)) = surface.surface_under(local, WindowSurfaceType::ALL)
            {
                return Some((
                    surface,
                    Point::<f64, Logical>::from((
                        geometry.loc.x as f64 + location.x as f64,
                        geometry.loc.y as f64 + location.y as f64,
                    )),
                ));
            }
        }
    }
    None
}
