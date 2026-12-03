use super::*;

pub(super) fn apply_osk_drag(state: &mut Nekoland, drag: OskDrag, point: ShellPoint) {
    if state.outputs.is_empty() {
        return;
    }
    let floating = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| osk.form == nekoland_shell::osk::OskForm::Floating);
    if !floating {
        return;
    }
    let delta = ShellPoint::new(point.x - drag.start.x, point.y - drag.start.y);
    state.shell.send(nekoland_shell::policy::SystemMsg::Osk(
        nekoland_shell::policy::OskMsg::Move(ShellPoint::new(
            drag.position.x + delta.x,
            drag.position.y + delta.y,
        )),
    ));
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
    match &mode {
        StageMode::Canvas | StageMode::Single(_) => {
            state
                .shell
                .send(nekoland_shell::policy::ClientMsg::Focus(entity));
        }
        StageMode::Split { first, second, .. } => {
            let point = ShellPoint::new(x, y);
            let side = [*first, *second].into_iter().find_map(|window| {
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
                state
                    .shell
                    .send(nekoland_shell::policy::StageCmd::FocusSide {
                        output,
                        side: if window == *first {
                            Side::First
                        } else {
                            Side::Second
                        },
                    });
            }
        }
        StageMode::Overview { .. } => {}
    }
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::Focus(entity));
}

pub(super) fn stage_kind(state: &Nekoland, output: Entity) -> StageKind {
    state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.mode.kind())
        .unwrap_or(StageKind::Canvas)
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
