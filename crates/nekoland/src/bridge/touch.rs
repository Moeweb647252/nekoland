use super::*;

fn runtime_hit(state: &Nekoland, output: Entity, point: ShellPoint) -> Option<ui::UiHitResult> {
    let entity = state.ui.surface_at(output, point.x, point.y)?;
    let surface = state.ui.surface(entity)?;
    let action = state.ui.widget_at(entity, point.x, point.y)?;
    let local = ShellPoint::new(point.x - surface.rect.x, point.y - surface.rect.y);
    Some(ui::UiHitResult {
        entity,
        action,
        kind: ui::HitKind::Tap,
        local,
    })
}

fn compositor_owns_touch(
    state: &mut Nekoland,
    output: Entity,
    x: f64,
    y: f64,
) -> nekoland_shell::TouchOwner {
    use nekoland_shell::TouchOwner;
    let point = ShellPoint::new(x, y);
    let owner = state.shell.touch_owner(output, point);
    if owner == TouchOwner::Client {
        return owner;
    }
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.gestures.clone())
        .unwrap_or_default();
    let display = state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_default();
    if y < config.top_edge as f64
        || y >= display.height - config.bottom_edge as f64
        || x >= display.width - config.right_edge as f64
    {
        return TouchOwner::Compositor;
    }
    if state.ui.surface_at(output, point.x, point.y).is_some() {
        return TouchOwner::Client;
    }
    owner
}

fn osk_contains(state: &Nekoland, output: Entity, point: ShellPoint) -> bool {
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>();
    let Some(osk) = osk.filter(|osk| osk.visible) else {
        return false;
    };
    let display = state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| {
            let size = mode.logical_size();
            ShellRect::new(0.0, 0.0, size.width, size.height)
        })
        .unwrap_or_default();
    nekoland_shell::osk::keyboard_rect(display, osk).contains(point)
}

pub(super) fn output_is_fullscreen(state: &mut Nekoland, output: Entity) -> bool {
    state
        .shell
        .world()
        .try_query::<(
            &TargetStates,
            &OnOutput,
            &nekoland_shell::components::Window,
        )>()
        .is_some_and(|mut query| {
            query
                .iter(state.shell.world())
                .any(|(states, on, _)| on.0 == output && states.fullscreen)
        })
}

pub(super) fn reveal_status_bar_for_gesture(state: &mut Nekoland, output: Entity) {
    if !output_is_fullscreen(state, output) {
        return;
    }
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::RevealStatusBar);
    state.queue_redraw(output);
}

pub(super) fn finish_ui_touch(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    drag: UiTouchDrag,
    end: ShellPoint,
    now: Duration,
) {
    if drag.entity == Entity::PLACEHOLDER {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        if drag.valid {
            touch_event(state, output, slot.0, end.x, end.y, egui::TouchPhase::End);
        }
        return;
    }
    if drag.kind == ui::HitKind::Slider {
        return;
    }
    if let Some(surface) = state.ui.surface(drag.entity)
        && surface.key.kind == ui::SurfaceKind::Banner
    {
        let dx = end.x - drag.start.x;
        if dx > surface.rect.width * 0.3 {
            perform_ui_action(state, output, ui::UiAction::DismissBanner);
            return;
        }
    }
    if matches!(drag.action, ui::UiAction::OskKey(_)) {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::KeyRepeat);
        if drag.valid {
            perform_ui_action(state, output, drag.action);
        } else {
            state.shell.osk_clear_pressed();
            state.queue_redraw(output);
        }
        return;
    }
    let dx = end.x - drag.start.x;
    let dy = end.y - drag.start.y;
    let distance = (dx * dx + dy * dy).sqrt();
    if let Some(surface) = state.ui.surface(drag.entity)
        && surface.key.kind == ui::SurfaceKind::WindowList
    {
        let origin = surface.rect;
        let inner = egui::pos2((end.x - origin.x) as f32, (end.y - origin.y) as f32);
        let widget = surface
            .rendered
            .widgets
            .iter()
            .find(|widget| widget.rect.contains(inner));
        if let Some(widget) = widget {
            match &widget.action {
                ui::UiAction::OpenWindow(window) if dy < -widget.rect.height() as f64 * 0.3 => {
                    crate::bridge::close_window(state, *window);
                    state.queue_redraw(output);
                    return;
                }
                ui::UiAction::OpenWindow(window) if distance <= 10.0 => {
                    super::ui_actions::handle_window_list_open(state, output, *window);
                    return;
                }
                _ => {}
            }
        }
    }
    if drag.kind == ui::HitKind::DragY
        && dx.abs() > dy.abs()
        && let ui::UiAction::OpenWindow(window) = drag.action
    {
        let area = state
            .shell
            .world()
            .get::<WorkArea>(output)
            .map(|area| area.0)
            .unwrap_or_default();
        let left_edge = area.x + area.width * 0.15;
        let right_edge = area.x + area.width * 0.85;
        if end.x <= left_edge || end.x >= right_edge {
            overview_card_to_split(state, output, area, window, end.x <= left_edge);
            return;
        }
    }
    if drag.kind == ui::HitKind::DragY
        && dy < -24.0
        && matches!(
            drag.action,
            ui::UiAction::OpenWindow(_) | ui::UiAction::RestoreSplit { .. }
        )
    {
        let elapsed = now.saturating_sub(drag.start_time).as_secs_f64().max(0.001);
        let velocity = dy / elapsed;
        let height = state
            .ui
            .surface(drag.entity)
            .map(|surface| surface.rect.height)
            .unwrap_or(100.0);
        if dy < -height * 0.3 || velocity < -1000.0 {
            match drag.action {
                ui::UiAction::OpenWindow(window) => close_window(state, window),
                ui::UiAction::RestoreSplit { first, second, .. } => {
                    close_window(state, first);
                    close_window(state, second);
                }
                _ => {}
            }
            state.queue_redraw(output);
            return;
        }
    }
    if distance <= 10.0 || drag.kind != ui::HitKind::Tap {
        perform_ui_action(state, output, drag.action);
    }
}

fn overview_card_to_split(
    state: &mut Nekoland,
    output: Entity,
    area: ShellRect,
    dragged: Entity,
    dragged_left: bool,
) {
    let Some(stage) = state.shell.world().get::<OutputStage>(output) else {
        return;
    };
    let StageMode::Overview { from, .. } = &stage.0.mode else {
        return;
    };
    let Some(foreground) = from.focused() else {
        perform_ui_action(state, output, ui::UiAction::OpenWindow(dragged));
        return;
    };
    if foreground == dragged {
        perform_ui_action(state, output, ui::UiAction::OpenWindow(dragged));
        return;
    }
    let vertical = area.height > area.width;
    let (first_rect, second_rect) =
        nekoland_shell::stage::split_rects(area, nekoland_shell::stage::Ratio::ONE_HALF, vertical);
    let minimum = |window| {
        let hint = state
            .shell
            .world()
            .get::<SizeHints>(window)
            .map(|hints| {
                if vertical {
                    hints.min.height
                } else {
                    hints.min.width
                }
            })
            .unwrap_or(0.0);
        320.0_f64.max(hint)
    };
    if (vertical
        && (first_rect.height < minimum(dragged) || second_rect.height < minimum(foreground)))
        || (!vertical
            && (first_rect.width < minimum(dragged) || second_rect.width < minimum(foreground)))
    {
        return;
    }
    let (first, second, focused) = if dragged_left {
        (dragged, foreground, Side::First)
    } else {
        (foreground, dragged, Side::Second)
    };
    crate::transaction::finish(state, "superseded by card split");
    state.shell.split(
        output,
        first,
        second,
        nekoland_shell::stage::Ratio::ONE_HALF,
    );
    state.shell.focus_side(output, focused);
    state.shell.relayout();
    crate::transaction::begin(state, output, "card split", None);
    state.queue_redraw(output);
}

pub(super) fn inject_touch(
    state: &mut Nekoland,
    command: nekoland_ipc::TouchCommand,
) -> Result<(), String> {
    let Some(handle) = state.seat.get_touch() else {
        return Err("no touch handle".to_owned());
    };
    let now = state.clock_now();
    let input_time = smithay::backend::input::InputTime::from_millis(millis_u32(now));
    let output = state.outputs.first().ok_or("no outputs")?.0;
    match command {
        nekoland_ipc::TouchCommand::Down { slot, x, y } => {
            return touch_down(
                state,
                &handle,
                DownArgs {
                    output,
                    slot,
                    x,
                    y,
                    now,
                    input_time,
                },
            );
        }
        nekoland_ipc::TouchCommand::Up { slot } => {
            return touch_up(state, &handle, output, slot, now, input_time);
        }
        nekoland_ipc::TouchCommand::Frame => handle.frame(state),
        nekoland_ipc::TouchCommand::Cancel => {
            touch_cancel(state, &handle, output);
        }
        nekoland_ipc::TouchCommand::Motion { slot, x, y } => {
            return touch_motion(
                state,
                &handle,
                MotionArgs {
                    output,
                    slot,
                    x,
                    y,
                    now,
                    input_time,
                },
            );
        }
    }
    Ok(())
}

fn touch_motion(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: MotionArgs,
) -> Result<(), String> {
    let MotionArgs {
        output,
        slot,
        x,
        y,
        now,
        input_time,
    } = args;
    let slot = TouchSlot(slot);
    state.touch_positions.insert(slot.0, ShellPoint::new(x, y));
    let shell_owned = state
        .shell
        .world()
        .get_resource::<nekoland_shell::policy::Gestures>()
        .is_some_and(|gestures| gestures.active.iter().any(|entry| entry.slot == slot));
    if shell_owned {
        state.shell.send(nekoland_shell::policy::OwnedTouch {
            slot,
            phase: TouchPhase::Motion,
            pos: ShellPoint::new(x, y),
            output,
            time: now,
            owner: nekoland_shell::TouchOwner::Compositor,
        });
        state.shell.dispatch();
        return Ok(());
    }
    if let Some(entity) = state.touch_gestures.popups.get(&slot).copied() {
        let control_center = state
            .ui
            .control_center(output)
            .map(|surface| surface.entity);
        if control_center == Some(entity)
            && let Some(drag) = state.touch_gestures.ui.get(&slot)
        {
            let dx = (x - drag.start.x).abs();
            let dy = drag.start.y - y;
            let _ = (dx, dy);
        }
        if let Some(drag) = state.touch_gestures.ui.get_mut(&slot) {
            drag.last = ShellPoint::new(x, y);
        }
        super::ui_surface::touch_event(
            state,
            output,
            entity,
            slot.0,
            x,
            y,
            egui::TouchPhase::Move,
            nekoland_shell::ui::InputKind::Touch,
        );
        return Ok(());
    }
    if state
        .touch_gestures
        .ui
        .get_mut(&slot)
        .is_some_and(|drag| drag.entity == Entity::PLACEHOLDER)
    {
        if state
            .shell
            .world()
            .get_resource::<nekoland_shell::osk::Osk>()
            .is_some_and(|osk| osk.form != nekoland_shell::osk::OskForm::Floating)
        {
            return Ok(());
        }
        if let Some(drag) = state.touch_gestures.ui.get_mut(&slot) {
            drag.last = ShellPoint::new(x, y);
        }
        touch_event(state, output, slot.0, x, y, egui::TouchPhase::Move);
        return Ok(());
    }
    if state
        .touch_gestures
        .touchpad
        .as_ref()
        .is_some_and(|pad| pad.slot == slot)
    {
        move_touchpad(state, output, slot, ShellPoint::new(x, y));
        return Ok(());
    }
    if let Some(drag) = state.touch_gestures.osk
        && drag.slot == slot
    {
        apply_osk_drag(state, drag, ShellPoint::new(x, y));
        return Ok(());
    }
    if let Some(drag) = state.touch_gestures.window_drag
        && drag.slot == slot
    {
        apply_window_drag(state, drag, ShellPoint::new(x, y));
        return Ok(());
    }
    let sample = touch_sample(slot, TouchPhase::Motion, x, y, now);
    if let Some(gesture) = state.touch_gestures.canvas.as_ref()
        && gesture.slots.contains(&slot)
    {
        pan_canvas_from_touches(state, output);
        return Ok(());
    }
    let _ = (sample, now);
    if update_slider_motion(state, output, slot, x) {
        return Ok(());
    }
    if state.touch_gestures.ui.contains_key(&slot) {
        update_ui_drag_motion(state, output, slot, x, y);
        return Ok(());
    }
    if update_scroll_motion(state, output, slot, x, y, now) {
        return Ok(());
    }
    if let Some(drag) = state.touch_gestures.divider.as_mut()
        && drag.slot == slot
    {
        drag.position = ShellPoint::new(x, y);
        return Ok(());
    }
    if state.touch_gestures.ignored.contains(&slot) {
        return Ok(());
    }
    handle.motion(
        state,
        None,
        &TouchMotionEvent {
            slot: Some(slot.0).into(),
            location: Point::<f64, Logical>::from((x, y)),
            time: input_time,
        },
    );
    handle.frame(state);
    Ok(())
}

struct MotionArgs {
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
}

fn touch_cancel(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    output: Entity,
) {
    let active: Vec<(TouchSlot, ShellPoint)> = state
        .touch_positions
        .iter()
        .map(|(slot, pos)| (TouchSlot(*slot), *pos))
        .collect();
    for (slot, pos) in active {
        state.shell.send(nekoland_shell::policy::OwnedTouch {
            slot,
            phase: TouchPhase::Cancel,
            pos,
            output,
            time: state.clock_now(),
            owner: nekoland_shell::TouchOwner::Compositor,
        });
    }
    if let Some((slot, _)) = state.touch_gestures.bottom {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::GesturePause(slot.0 as u64));
    }
    state.touch_gestures.bottom = None;
    state.touch_gestures.top = None;
    state.touch_gestures.divider = None;
    let top_bar_slots: Vec<(TouchSlot, f64, f64)> = state
        .touch_gestures
        .ui
        .iter()
        .filter_map(|(slot, drag)| {
            (drag.entity == Entity::PLACEHOLDER).then_some((*slot, drag.last.x, drag.last.y))
        })
        .collect();
    for (slot, x, y) in top_bar_slots {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        touch_event(state, output, slot.0, x, y, egui::TouchPhase::Cancel);
    }
    let popup_slots: Vec<(TouchSlot, Entity)> = state.touch_gestures.popups.drain().collect();
    for (slot, entity) in popup_slots {
        let pos = state
            .touch_gestures
            .ui
            .remove(&slot)
            .map(|drag| drag.last)
            .unwrap_or(state.pointer_location);
        super::ui_surface::touch_event(
            state,
            output,
            entity,
            slot.0,
            pos.x,
            pos.y,
            egui::TouchPhase::Cancel,
            nekoland_shell::ui::InputKind::Touch,
        );
    }
    state.touch_gestures.ui.clear();
    state.touch_gestures.scroll = None;
    state
        .shell
        .timer_mut()
        .disarm(&nekoland_shell::ops::TimerKey::KeyRepeat);
    state.shell.osk_clear_pressed();
    state.touch_gestures.ignored.clear();
    state.touch_gestures.active.clear();
    state.touch_gestures.multi.clear();
    let open = state
        .shell
        .resource::<nekoland_shell::ControlCenter>()
        .is_some_and(|panel| panel.open);
    state
        .shell
        .set_control_center_progress(if open { 1.0 } else { 0.0 });
    reset_follow_visual(state, output);
    handle.cancel(state);
    finish_pending_rotation(state);
}

fn touch_up(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    output: Entity,
    slot: u32,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
) -> Result<(), String> {
    let slot = TouchSlot(slot);
    let end = state.touch_positions.remove(&slot.0).unwrap_or_default();
    let shell_owned = state
        .shell
        .world()
        .get_resource::<nekoland_shell::policy::Gestures>()
        .is_some_and(|gestures| gestures.active.iter().any(|entry| entry.slot == slot));
    state.touch_gestures.multi.remove(&slot);
    if shell_owned {
        state.shell.send(nekoland_shell::policy::OwnedTouch {
            slot,
            phase: TouchPhase::Up,
            pos: end,
            output,
            time: now,
            owner: nekoland_shell::TouchOwner::Compositor,
        });
        state.shell.dispatch();
        state.touch_gestures.active.remove(&slot);
        state.touch_gestures.ignored.remove(&slot);
        return Ok(());
    }
    if state
        .touch_gestures
        .touchpad
        .as_ref()
        .is_some_and(|pad| pad.slot == slot)
    {
        finish_touchpad(state, output, slot, state.pointer_location, now);
        state.touch_gestures.ignored.remove(&slot);
        state.touch_gestures.active.remove(&slot);
        return Ok(());
    }
    if let Some(drag) = state.touch_gestures.osk
        && drag.slot == slot
    {
        state.touch_gestures.osk = None;
        if let Err(error) = state.shell.save_osk_state() {
            tracing::debug!(%error, "failed to save on-screen keyboard state");
        }
        state.touch_gestures.ui.remove(&slot);
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        state.touch_gestures.ignored.remove(&slot);
        state.touch_gestures.active.remove(&slot);
        return Ok(());
    }
    if let Some(drag) = state.touch_gestures.window_drag
        && drag.slot == slot
    {
        state.touch_gestures.window_drag = None;
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        let end = state.touch_positions.get(&slot.0).copied().unwrap_or(end);
        super::gesture::finish_window_drag(state, output, drag, end, now);
        state.touch_gestures.ignored.insert(slot);
        state.touch_gestures.active.remove(&slot);
        return Ok(());
    }
    if state
        .touch_gestures
        .canvas
        .as_ref()
        .is_some_and(|gesture| gesture.slots.contains(&slot))
    {
        state.touch_gestures.ignored.insert(slot);
        if let Some(gesture) = state.touch_gestures.canvas.as_mut() {
            gesture.slots.remove(&slot);
            if gesture.slots.is_empty() {
                state.touch_gestures.canvas = None;
            }
        }
        state.touch_gestures.active.remove(&slot);
        return Ok(());
    }
    if let Some(entity) = state.touch_gestures.popups.remove(&slot) {
        let drag = state.touch_gestures.ui.remove(&slot);
        let end = drag
            .as_ref()
            .map(|drag| drag.last)
            .unwrap_or(state.pointer_location);
        let control_center = state
            .ui
            .control_center(output)
            .map(|surface| surface.entity);
        if control_center == Some(entity) {
            let start = drag.as_ref().map(|drag| drag.start).unwrap_or(end);
            let dx = (end.x - start.x).abs();
            let dy = start.y - end.y;
            if dy > 80.0 && dx < dy * 0.7 {
                super::ui_surface::touch_event(
                    state,
                    output,
                    entity,
                    slot.0,
                    end.x,
                    end.y,
                    egui::TouchPhase::Cancel,
                    nekoland_shell::ui::InputKind::Touch,
                );
                state.shell.set_control_center(false, 0.0);
                state.queue_redraw(output);
                state.touch_gestures.active.remove(&slot);
                state.touch_gestures.ignored.remove(&slot);
                return Ok(());
            }
        }
        super::ui_surface::touch_event(
            state,
            output,
            entity,
            slot.0,
            end.x,
            end.y,
            egui::TouchPhase::End,
            nekoland_shell::ui::InputKind::Touch,
        );
        state.after_dispatch();
        state.touch_gestures.ignored.remove(&slot);
        state.touch_gestures.active.remove(&slot);
        return Ok(());
    }
    let consumed = finish_bottom_gesture_on_up(state, output, slot)
        || finish_ui_on_up(state, output, slot, now)
        || finish_scroll_on_up(state, output, slot)
        || finish_divider_on_up(state, slot)
        || state.touch_gestures.ignored.remove(&slot);
    if !consumed {
        handle.up(
            state,
            &UpEvent {
                slot: Some(slot.0).into(),
                serial: Serial::from(state.next_serial),
                time: input_time,
            },
        );
        state.next_serial += 1;
        state.last_input_serial = Some(Serial::from(state.next_serial - 1));
        handle.frame(state);
    }
    state.after_dispatch();
    state.touch_gestures.active.remove(&slot);
    state.touch_gestures.ignored.remove(&slot);
    state.touch_gestures.multi.remove(&slot);
    finish_pending_rotation(state);
    Ok(())
}

fn touch_down(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: DownArgs,
) -> Result<(), String> {
    let DownArgs {
        output,
        slot,
        x,
        y,
        now,
        input_time,
    } = args;
    let slot = TouchSlot(slot);
    let promote_multi =
        state.touch_gestures.active.len() >= 2 && !state.touch_gestures.multi.contains(&slot);
    if promote_multi || state.touch_gestures.multi.contains(&slot) {
        if promote_multi {
            handle.cancel(state);
            state.touch_gestures.forwarded.clear();
            let previous: Vec<(TouchSlot, ShellPoint)> = state
                .touch_gestures
                .active
                .iter()
                .filter_map(|active| {
                    state
                        .touch_positions
                        .get(&active.0)
                        .map(|position| (*active, *position))
                })
                .collect();
            for (previous_slot, position) in previous {
                state.shell.send(nekoland_shell::policy::OwnedTouch {
                    slot: previous_slot,
                    phase: TouchPhase::Down,
                    pos: position,
                    output,
                    time: now,
                    owner: nekoland_shell::TouchOwner::Compositor,
                });
                state.touch_gestures.multi.insert(previous_slot);
            }
        }
        state.touch_positions.insert(slot.0, ShellPoint::new(x, y));
        state.touch_gestures.active.insert(slot);
        state.touch_gestures.multi.insert(slot);
        state.shell.send(nekoland_shell::policy::OwnedTouch {
            slot,
            phase: TouchPhase::Down,
            pos: ShellPoint::new(x, y),
            output,
            time: now,
            owner: nekoland_shell::TouchOwner::Compositor,
        });
        state.shell.dispatch();
        return Ok(());
    }
    let owner = compositor_owns_touch(state, output, x, y);
    if owner == nekoland_shell::TouchOwner::Compositor {
        let config = gesture_config(state);
        let display = output_logical_size(state, output);
        let sample = touch_sample(slot, TouchPhase::Down, x, y, now);
        if y < config.top_edge as f64 {
            reveal_status_bar_for_gesture(state, output);
            let (open, progress) = state
                .shell
                .world()
                .get_resource::<nekoland_shell::ControlCenter>()
                .map(|panel| (panel.open, panel.progress))
                .unwrap_or_default();
            state
                .shell
                .set_edge_gesture_start(edge_start(output, open, progress));
            let _ = (sample, display);
        }
        state.shell.send(nekoland_shell::policy::OwnedTouch {
            slot,
            phase: TouchPhase::Down,
            pos: ShellPoint::new(x, y),
            output,
            time: now,
            owner,
        });
        state.touch_positions.insert(slot.0, ShellPoint::new(x, y));
        state.touch_gestures.active.insert(slot);
        state.shell.dispatch();
        return Ok(());
    }
    if touch_down_initial(state, output, slot, x, y) {
        return Ok(());
    }
    let point = ShellPoint::new(x, y);
    if touch_down_power_menu(state, output, slot, point, now) {
        return Ok(());
    }
    let locked = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SessionLock>()
        .is_some_and(|lock| lock.state != nekoland_shell::system::LockState::Unlocked);
    if locked {
        return touch_down_locked(
            state,
            handle,
            LockedArgs {
                output,
                slot,
                x,
                y,
                now,
                input_time,
            },
        );
    }
    touch_down_unlocked(state, handle, slot, args)
}

fn touch_down_unlocked(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    slot: TouchSlot,
    args: DownArgs,
) -> Result<(), String> {
    let DownArgs {
        output,
        x,
        y,
        now,
        input_time,
        ..
    } = args;
    let point = ShellPoint::new(x, y);
    let inside_ui = state.ui.contains(output, x, y);
    if let Some(entity) = state.ui.surface_at(output, x, y)
        && state
            .ui
            .surface(entity)
            .is_some_and(|surface| surface.key.kind == ui::SurfaceKind::Osk)
        && let Some(action) = state.ui.widget_at(entity, x, y)
    {
        if let ui::UiAction::OskKey(key) = &action {
            begin_osk_key_press(state, slot, *key, now);
        }
        if matches!(&action, ui::UiAction::OskDrag) {
            let osk = state
                .shell
                .world()
                .get_resource::<nekoland_shell::osk::Osk>()
                .cloned();
            if let Some(osk) = osk {
                let position =
                    nekoland_shell::osk::keyboard_rect(output_logical_rect(state, output), &osk)
                        .loc();
                if osk.form == nekoland_shell::osk::OskForm::Floating {
                    state.touch_gestures.osk = Some(OskDrag {
                        slot,
                        start: point,
                        position,
                    });
                }
            }
            let long_press_ms = state
                .shell
                .world()
                .get_resource::<nekoland_shell::ShellConfig>()
                .map(|config| config.0.gestures.long_press_ms.max(1) as u64)
                .unwrap_or(450);
            state.shell.timer_mut().arm(
                nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64),
                now + Duration::from_millis(long_press_ms),
            );
        }
        state.touch_gestures.ui.insert(
            slot,
            UiTouchDrag {
                entity,
                output,
                action,
                kind: ui::HitKind::Tap,
                slider_track: None,
                start: point,
                last: point,
                start_time: now,
                valid: true,
            },
        );
        state.queue_redraw(output);
        return Ok(());
    }
    if touch_down_title_bar(state, output, slot, point, now) {
        return Ok(());
    }
    let ui_action = inside_ui
        .then(|| state.ui.widget_at(output, x, y))
        .flatten();
    let runtime_surface = state.ui.surface_at(output, x, y);
    let runtime_is_top_bar = runtime_surface.is_some_and(|entity| {
        state
            .ui
            .surface(entity)
            .is_some_and(|surface| surface.key.kind == ui::SurfaceKind::TopBar)
    });
    let runtime_action = runtime_surface.and_then(|entity| state.ui.widget_at(entity, x, y));
    let over_osk = osk_contains(state, output, ShellPoint::new(x, y));
    let config = gesture_config(state);
    let display = output_logical_size(state, output);
    let bottom_edge = y >= display.height - config.bottom_edge as f64;
    if bottom_edge && !inside_ui {
        let display = output_logical_size(state, output);
        let sample = touch_sample(slot, TouchPhase::Down, x, y, now);
        if begin_edge_gesture_down(state, output, slot, sample, y, display, &config) {
            return Ok(());
        }
    }
    if y < config.top_edge as f64 && !inside_ui {
        let display = output_logical_size(state, output);
        let sample = touch_sample(slot, TouchPhase::Down, x, y, now);
        if begin_edge_gesture_down(state, output, slot, sample, y, display, &config) {
            return Ok(());
        }
    }
    let sample = touch_sample(slot, TouchPhase::Down, x, y, now);
    let _ = (sample, config, display);
    if !over_osk
        && !runtime_is_top_bar
        && let Some(entity) = runtime_surface
    {
        let action = runtime_action.unwrap_or(ui::UiAction::Consume);
        state.touch_gestures.popups.insert(slot, entity);
        state.touch_gestures.ui.insert(
            slot,
            UiTouchDrag {
                entity,
                output,
                action,
                kind: ui::HitKind::Tap,
                slider_track: None,
                start: point,
                last: point,
                start_time: now,
                valid: true,
            },
        );
        super::ui_surface::touch_event(
            state,
            output,
            entity,
            slot.0,
            x,
            y,
            egui::TouchPhase::Start,
            nekoland_shell::ui::InputKind::Touch,
        );
        state.after_dispatch();
        return Ok(());
    }
    if inside_ui {
        let action = ui_action.unwrap_or(ui::UiAction::Consume);
        state.touch_gestures.ui.insert(
            slot,
            UiTouchDrag {
                entity: Entity::PLACEHOLDER,
                output,
                action,
                kind: ui::HitKind::Tap,
                slider_track: None,
                start: point,
                last: point,
                start_time: now,
                valid: true,
            },
        );
        let long_press_ms = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.gestures.long_press_ms.max(1) as u64)
            .unwrap_or(450);
        state.shell.timer_mut().arm(
            nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64),
            now + Duration::from_millis(long_press_ms),
        );
        touch_event(state, output, slot.0, x, y, egui::TouchPhase::Start);
        state.queue_redraw(output);
        return Ok(());
    }
    if dismiss_top_bar_menu(state, output) {
        state.touch_gestures.ignored.insert(slot);
        return Ok(());
    }
    if dismiss_notification_center_at(state, output, x, y) {
        state.touch_gestures.ignored.insert(slot);
        return Ok(());
    }
    if let Some(hit) = runtime_hit(state, output, point) {
        touch_down_hit(
            state,
            DownHit {
                output,
                slot,
                point,
                hit,
                sample,
                y,
                display,
                now,
            },
        );
        return Ok(());
    }
    if dismiss_control_center_down(state, output, slot, y, display, sample) {
        return Ok(());
    }
    if let Some(drag) = window_drag_candidate(state, output, slot, point) {
        state.touch_gestures.window_drag = Some(drag);
        state.touch_gestures.ignored.insert(slot);
        state.queue_redraw(output);
        return Ok(());
    }
    touch_down_forward(
        state,
        handle,
        DownForward {
            output,
            slot,
            x,
            y,
            point,
            now,
            input_time,
        },
    );
    Ok(())
}

fn touch_down_title_bar(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
    now: Duration,
) -> bool {
    let Some(entity) = state.ui.surface_at(output, point.x, point.y) else {
        return false;
    };
    let Some((window, rect, kind)) =
        state
            .ui
            .surface(entity)
            .and_then(|surface| match surface.key.kind {
                ui::SurfaceKind::TitleBar(window) => Some((
                    window,
                    state
                        .shell
                        .world()
                        .get::<LayoutRect>(window)
                        .map(|rect| rect.0),
                    ui::SurfaceKind::TitleBar(window),
                )),
                _ => None,
            })
    else {
        return false;
    };
    let _ = kind;
    let action = state.ui.widget_at(entity, point.x, point.y);
    if let Some(action) = action
        && matches!(
            action,
            ui::UiAction::CloseWindow(_) | ui::UiAction::MaximizeWindow(_)
        )
    {
        state.touch_gestures.ui.insert(
            slot,
            UiTouchDrag {
                entity,
                output,
                action,
                kind: ui::HitKind::Tap,
                slider_track: None,
                start: point,
                last: point,
                start_time: now,
                valid: true,
            },
        );
        state.queue_redraw(output);
        return true;
    }
    let Some(rect) = rect else {
        return false;
    };
    focus_window(state, window);
    state.touch_gestures.window_drag = Some(WindowDrag {
        slot,
        window,
        start: point,
        origin: rect,
        kind: WindowDragKind::Move,
    });
    state.touch_gestures.ignored.insert(slot);
    let long_press_ms = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.gestures.long_press_ms.max(1) as u64)
        .unwrap_or(450);
    state.shell.timer_mut().arm(
        nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64),
        now + Duration::from_millis(long_press_ms),
    );
    state.queue_redraw(output);
    true
}

struct DownArgs {
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
}

fn output_logical_size(state: &Nekoland, output: Entity) -> ShellSize {
    state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_else(|| ShellSize::new(800.0, 600.0))
}

fn edge_start(
    output: Entity,
    open: bool,
    progress: f64,
) -> nekoland_shell::policy::EdgeGestureStart {
    nekoland_shell::policy::EdgeGestureStart {
        output: Some(output),
        open,
        progress,
    }
}

struct DownHit {
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
    hit: ui::UiHitResult,
    sample: TouchSample,
    y: f64,
    display: ShellSize,
    now: Duration,
}

struct DownForward {
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
    point: ShellPoint,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
}

fn touch_down_initial(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
) -> bool {
    if let Some(gesture) = state.touch_gestures.canvas.as_mut() {
        gesture.slots.insert(slot);
        state.touch_gestures.active.insert(slot);
        state.touch_positions.insert(slot.0, ShellPoint::new(x, y));
        state.touch_gestures.ignored.insert(slot);
        return true;
    }
    state.touch_gestures.active.insert(slot);
    state.touch_positions.insert(slot.0, ShellPoint::new(x, y));
    if matches!(stage_kind(state, output), StageKind::Split)
        && !state.ui.contains_control_center(output, x, y)
        && layer_under(
            state,
            output,
            x,
            y,
            &[LayerShellLayer::Overlay, LayerShellLayer::Top],
        )
        .is_none()
        && let Some(drag) = begin_divider_drag(state, output, slot, x, y)
    {
        state.touch_gestures.divider = Some(drag);
        state.queue_redraw(output);
        return true;
    }
    if state.transaction.pending_rotation.is_some()
        || state.touch_gestures.bottom.is_some()
        || state.touch_gestures.top.is_some()
    {
        state.touch_gestures.ignored.insert(slot);
        return true;
    }
    false
}

fn touch_down_power_menu(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
    now: Duration,
) -> bool {
    let power_menu_open = state
        .shell
        .world()
        .get_resource::<ui::PowerMenu>()
        .is_some_and(|menu| menu.open);
    if !power_menu_open {
        return false;
    }
    if let Some(hit) = runtime_hit(state, output, point) {
        state.touch_gestures.ui.insert(
            slot,
            UiTouchDrag {
                entity: hit.entity,
                output,
                action: hit.action,
                kind: hit.kind,
                slider_track: None,
                start: point,
                last: point,
                start_time: now,
                valid: true,
            },
        );
    } else {
        state.shell.set_power_menu(false);
        state.touch_gestures.ignored.insert(slot);
        state.queue_redraw(output);
    }
    true
}

fn touch_down_locked(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: LockedArgs,
) -> Result<(), String> {
    let LockedArgs {
        output,
        slot,
        x,
        y,
        now,
        input_time,
    } = args;
    let point = ShellPoint::new(x, y);
    if let Some(hit) = runtime_hit(state, output, point)
        && matches!(
            hit.action,
            ui::UiAction::OskKey(_)
                | ui::UiAction::OskAlternate(_)
                | ui::UiAction::OskCandidate(_)
                | ui::UiAction::OskPagePrevious
                | ui::UiAction::OskPageNext
        )
    {
        let key = match &hit.action {
            ui::UiAction::OskKey(key) => Some(*key),
            _ => None,
        };
        state.touch_gestures.ui.insert(
            slot,
            UiTouchDrag {
                entity: hit.entity,
                output,
                action: hit.action,
                kind: hit.kind,
                slider_track: None,
                start: point,
                last: point,
                start_time: now,
                valid: true,
            },
        );
        if let Some(key) = key {
            begin_osk_key_press(state, slot, key, now);
        }
        state.queue_redraw(output);
        return Ok(());
    }
    let surface = state
        .lock
        .surfaces
        .get(&output)
        .or_else(|| state.lock.surfaces.values().next())
        .map(|surface| surface.wl_surface().clone());
    let Some(surface) = surface else {
        state.touch_gestures.ignored.insert(slot);
        return Ok(());
    };
    let location = Point::<f64, Logical>::from((x, y));
    handle.down(
        state,
        Some((surface, Point::<f64, Logical>::from((0.0, 0.0)))),
        &DownEvent {
            slot: Some(slot.0).into(),
            location,
            serial: Serial::from(state.next_serial),
            time: input_time,
        },
    );
    state.last_input_serial = Some(Serial::from(state.next_serial));
    state.next_serial += 1;
    state.touch_gestures.forwarded.insert(slot);
    handle.frame(state);
    Ok(())
}

struct LockedArgs {
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
    now: Duration,
    input_time: smithay::backend::input::InputTime,
}

fn begin_edge_gesture_down(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    sample: TouchSample,
    y: f64,
    display: ShellSize,
    config: &nekoland_shell::config::GesturesConfig,
) -> bool {
    if y >= display.height - config.bottom_edge as f64 {
        let mut gesture = BottomEdgeGesture::new(display, config);
        gesture.begin(sample);
        state.touch_gestures.bottom = Some((slot, gesture));
        state.queue_redraw(output);
        return true;
    }
    if y < config.top_edge as f64 {
        reveal_status_bar_for_gesture(state, output);
        let panel_height = display.height * QUICK_SETTINGS_HEIGHT_RATIO;
        let (open, progress) = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ControlCenter>()
            .map(|settings| (settings.open, settings.progress))
            .unwrap_or_default();
        let mut gesture = TopEdgeGesture::new(panel_height);
        gesture.begin_at(sample, open, if open { progress } else { 0.0 });
        state.touch_gestures.top = Some((slot, gesture));
        state.queue_redraw(output);
        return true;
    }
    false
}

fn touch_down_hit(state: &mut Nekoland, args: DownHit) {
    let DownHit {
        output,
        slot,
        point,
        hit,
        sample,
        y,
        display,
        now,
    } = args;
    let quick = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .copied()
        .unwrap_or_default();
    if quick.open
        && y <= display.height * QUICK_SETTINGS_HEIGHT_RATIO
        && hit.action == ui::UiAction::Consume
        && !state.ui.contains_control_center(output, point.x, point.y)
    {
        let _ = (sample, quick, y, display, TopEdgeGesture::new(1.0));
        return;
    }
    let osk_key = match &hit.action {
        ui::UiAction::OskKey(key) => Some(*key),
        _ => None,
    };
    if begin_osk_or_window_drag(state, output, slot, point, &hit) {
        return;
    }
    let slider = match hit.action {
        ui::UiAction::SliderBrightness => Some(true),
        ui::UiAction::SliderVolume => Some(false),
        _ => None,
    };
    let slider_track = state.ui.surface(hit.entity).map(|surface| surface.rect);
    state.touch_gestures.ui.insert(
        slot,
        UiTouchDrag {
            entity: hit.entity,
            output,
            action: hit.action,
            kind: hit.kind,
            slider_track,
            start: point,
            last: point,
            start_time: now,
            valid: true,
        },
    );
    if let (Some(brightness), Some(track)) = (slider, slider_track) {
        let value = (hit.local.x / track.width.max(1.0)).clamp(0.0, 1.0);
        apply_slider(state, output, brightness, value);
    }
    if let Some(key) = osk_key {
        begin_osk_key_press(state, slot, key, now);
    }
    state.queue_redraw(output);
}

fn begin_osk_or_window_drag(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    point: ShellPoint,
    hit: &ui::UiHitResult,
) -> bool {
    let osk_action = match hit.action {
        ui::UiAction::OskDrag => {
            let osk = state
                .shell
                .world()
                .get_resource::<nekoland_shell::osk::Osk>()
                .cloned();
            let Some(osk) = osk else {
                return true;
            };
            if osk.form != nekoland_shell::osk::OskForm::Floating {
                return true;
            }
            let position =
                nekoland_shell::osk::keyboard_rect(output_logical_rect(state, output), &osk).loc();
            Some(OskDrag {
                slot,
                start: point,
                position,
            })
        }
        _ => None,
    };
    if let Some(drag) = osk_action {
        state.touch_gestures.osk = Some(drag);
        state.touch_gestures.ignored.insert(slot);
        return true;
    }
    if let ui::UiAction::FocusWindow(hit_window) = hit.action {
        let rect = state
            .shell
            .world()
            .get::<LayoutRect>(hit_window)
            .map(|rect| rect.0)
            .unwrap_or_default();
        state.touch_gestures.window_drag = Some(WindowDrag {
            slot,
            window: hit_window,
            start: point,
            origin: rect,
            kind: WindowDragKind::Move,
        });
        state.touch_gestures.ignored.insert(slot);
        focus_window(state, hit_window);
        return true;
    }
    let _ = output;
    false
}

fn dismiss_control_center_down(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    y: f64,
    display: ShellSize,
    sample: TouchSample,
) -> bool {
    let Some(settings) = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .copied()
    else {
        return false;
    };
    if !settings.open {
        return false;
    }
    let panel_height = display.height * QUICK_SETTINGS_HEIGHT_RATIO;
    if y <= panel_height {
        let mut gesture = TopEdgeGesture::new(panel_height);
        gesture.begin_at(sample, true, settings.progress);
        state.touch_gestures.top = Some((slot, gesture));
    } else {
        state.shell.set_control_center(false, 0.0);
        state.touch_gestures.ignored.insert(slot);
        state.queue_redraw(output);
    }
    true
}

fn touch_down_forward(
    state: &mut Nekoland,
    handle: &smithay::input::touch::TouchHandle<Nekoland>,
    args: DownForward,
) {
    let DownForward {
        output,
        slot,
        x,
        y,
        point,
        now,
        input_time,
    } = args;
    let location = Point::<f64, Logical>::from((x, y));
    let focus = focus_under(state, output, x, y);
    let Some(focus) = focus else {
        if window_at_point(state, output, point).is_none() {
            begin_touchpad(state, slot, point, now);
        } else {
            state.touch_gestures.ignored.insert(slot);
        }
        return;
    };
    note_window_interaction(state, output, x, y, &focus.0);
    handle.down(
        state,
        Some(focus),
        &DownEvent {
            slot: Some(slot.0).into(),
            location,
            serial: Serial::from(state.next_serial),
            time: input_time,
        },
    );
    state.last_input_serial = Some(Serial::from(state.next_serial));
    state.next_serial += 1;
    state.touch_gestures.forwarded.insert(slot);
    handle.frame(state);
}

fn finish_bottom_gesture_on_up(state: &mut Nekoland, output: Entity, slot: TouchSlot) -> bool {
    let Some((active, mut gesture)) = state.touch_gestures.bottom.take() else {
        return false;
    };
    if active != slot {
        state.touch_gestures.bottom = Some((active, gesture));
        return false;
    }
    state
        .shell
        .timer_mut()
        .disarm(&nekoland_shell::ops::TimerKey::GesturePause(slot.0 as u64));
    let config = gesture_config(state);
    let kind = stage_kind(state, output);
    let action = gesture.finish(&config, kind);
    apply_gesture(state, output, action);
    true
}

fn finish_ui_on_up(state: &mut Nekoland, output: Entity, slot: TouchSlot, now: Duration) -> bool {
    let Some(drag) = state.touch_gestures.ui.remove(&slot) else {
        return false;
    };
    let end = drag.last;
    finish_ui_touch(state, output, slot, drag, end, now);
    true
}

fn finish_scroll_on_up(state: &mut Nekoland, output: Entity, slot: TouchSlot) -> bool {
    let Some(scroll) = state.touch_gestures.scroll else {
        return false;
    };
    if scroll.slot != slot {
        return false;
    }
    let distance = ((scroll.last.x - scroll.start.x).powi(2)
        + (scroll.last.y - scroll.start.y).powi(2))
    .sqrt();
    if distance <= 10.0 && stage_kind(state, output) == StageKind::Overview {
        state.shell.return_from_overview(output);
        state.shell.relayout();
        state.queue_redraw(output);
    }
    state.touch_gestures.scroll = None;
    true
}

fn finish_divider_on_up(state: &mut Nekoland, slot: TouchSlot) -> bool {
    let Some(drag) = state.touch_gestures.divider.take() else {
        return false;
    };
    if drag.slot != slot {
        state.touch_gestures.divider = Some(drag);
        return false;
    }
    finish_divider_drag(state, drag);
    true
}

fn update_slider_motion(state: &mut Nekoland, output: Entity, slot: TouchSlot, x: f64) -> bool {
    let slider = state
        .touch_gestures
        .ui
        .get(&slot)
        .and_then(|drag| match drag.action {
            ui::UiAction::SliderBrightness => drag.slider_track.map(|track| (true, track)),
            ui::UiAction::SliderVolume => drag.slider_track.map(|track| (false, track)),
            _ => None,
        });
    let Some((brightness, track)) = slider else {
        return false;
    };
    let value = ((x - track.x) / track.width.max(1.0)).clamp(0.0, 1.0);
    apply_slider(state, output, brightness, value);
    true
}

fn update_ui_drag_motion(state: &mut Nekoland, output: Entity, slot: TouchSlot, x: f64, y: f64) {
    let point = ShellPoint::new(x, y);
    let Some((start, action)) = state.touch_gestures.ui.get_mut(&slot).map(|drag| {
        drag.last = point;
        (drag.start, drag.action.clone())
    }) else {
        return;
    };
    if !matches!(action, ui::UiAction::OskKey(_)) {
        return;
    }
    let screen = output_logical_rect(state, output);
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>();
    if let Some(osk) = osk
        && y - start.y > nekoland_shell::osk::keyboard_rect(screen, osk).height * 0.3
    {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::KeyRepeat);
        state.shell.osk_hide();
        if let Some(drag) = state.touch_gestures.ui.get_mut(&slot) {
            drag.valid = false;
        }
        refresh_osk_work_area(state, output);
        state.queue_all_outputs();
        return;
    }
    let alternate = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .and_then(|osk| osk.alternate.clone());
    if update_alternate_motion(state, output, point, alternate) {
        return;
    }
    let hit = runtime_hit(state, output, point);
    let new_key = hit.and_then(|hit| match hit.action {
        ui::UiAction::OskKey(key) => Some(key),
        _ => None,
    });
    let old_key = match action {
        ui::UiAction::OskKey(key) => Some(key),
        _ => None,
    };
    if new_key != old_key {
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::LongPress(slot.0 as u64));
        state
            .shell
            .timer_mut()
            .disarm(&nekoland_shell::ops::TimerKey::KeyRepeat);
        if let Some(drag) = state.touch_gestures.ui.get_mut(&slot) {
            drag.valid = new_key.is_some();
            if let Some(key) = new_key {
                drag.action = ui::UiAction::OskKey(key);
            }
        }
        if let Some(key) = new_key {
            state.shell.osk_set_pressed_key(key);
        } else {
            state.shell.osk_clear_pressed();
        }
        state.queue_redraw(output);
    }
}

fn update_alternate_motion(
    state: &mut Nekoland,
    output: Entity,
    point: ShellPoint,
    alternate: Option<nekoland_shell::osk::AlternatePopup>,
) -> bool {
    let Some(popup) = alternate else {
        return false;
    };
    let screen = output_logical_rect(state, output);
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>();
    if let Some(osk) = osk {
        let geometry = nekoland_shell::osk::geometry(screen, osk);
        if point.y >= geometry.candidate.y
            && point.y <= geometry.candidate.y + geometry.candidate.height
            && !popup.options.is_empty()
        {
            let index = (((point.x - geometry.candidate.x) / geometry.candidate.width.max(1.0))
                * popup.options.len() as f64)
                .floor()
                .clamp(0.0, (popup.options.len() - 1) as f64) as usize;
            state.shell.osk_highlight_alternate(index);
            state.queue_redraw(output);
        }
    }
    true
}

fn update_scroll_motion(
    state: &mut Nekoland,
    output: Entity,
    slot: TouchSlot,
    x: f64,
    y: f64,
    now: Duration,
) -> bool {
    let scroll_stage = stage_kind(state, output);
    let Some(scroll) = state.touch_gestures.scroll.as_mut() else {
        return false;
    };
    if scroll.slot != slot {
        return false;
    }
    let delta = ShellPoint::new(x - scroll.last.x, y - scroll.last.y);
    let dt = now
        .saturating_sub(scroll.last_time)
        .as_secs_f32()
        .max(0.001);
    scroll.last = ShellPoint::new(x, y);
    scroll.last_time = now;
    scroll.velocity_y = -delta.y as f32 / dt;
    scroll.accumulated.x += delta.x;
    scroll.accumulated.y += delta.y;
    let _ = scroll_stage;
    state.queue_redraw(output);
    true
}

fn output_logical_rect(state: &Nekoland, output: Entity) -> ShellRect {
    state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| {
            let size = mode.logical_size();
            ShellRect::new(0.0, 0.0, size.width, size.height)
        })
        .unwrap_or_default()
}
