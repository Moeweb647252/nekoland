use super::*;

pub(crate) fn pointer_motion_from_touchpad(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    let screen = touchpad_screen_size(state, output);
    if state.pointer_output.is_none() && state.pointer_location == ShellPoint::ZERO {
        state.pointer_location = ShellPoint::new(screen.width * 0.5, screen.height * 0.5);
    }
    state.pointer_visible = true;
    let next_x = (state.pointer_location.x + dx).clamp(0.0, (screen.width - 1.0).max(0.0));
    let next_y = (state.pointer_location.y + dy).clamp(0.0, (screen.height - 1.0).max(0.0));
    super::input::route_pointer_motion(
        state,
        &pointer,
        output,
        ShellPoint::new(next_x, next_y),
        Some((dx, dy)),
    );
}

pub(crate) fn pointer_click_from_touchpad(state: &mut Nekoland, output: Entity, x: f64, y: f64) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    if state.pointer_output.is_none() {
        state.pointer_location = ShellPoint::new(x, y);
        state.pointer_output = Some(output);
    }
    let output = prepare_touchpad_pointer(state, &pointer, output);
    let _ = super::input::inject_pointer_button(
        state,
        &pointer,
        output,
        "left",
        nekoland_ipc::ButtonAction::Tap,
    );
}

pub(crate) fn pointer_button_from_touchpad(
    state: &mut Nekoland,
    output: Entity,
    button: nekoland_shell::ui::PointerButton,
    pressed: bool,
) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    let output = if pressed {
        prepare_touchpad_pointer(state, &pointer, output)
    } else {
        state.pointer_output.unwrap_or(output)
    };
    let action = if pressed {
        nekoland_ipc::ButtonAction::Press
    } else {
        nekoland_ipc::ButtonAction::Release
    };
    let named = match button {
        nekoland_shell::ui::PointerButton::Primary => "left",
        nekoland_shell::ui::PointerButton::Secondary => "right",
        nekoland_shell::ui::PointerButton::Middle => "middle",
    };
    let _ = super::input::inject_pointer_button(state, &pointer, output, named, action);
}

pub(crate) fn pointer_axis_from_touchpad(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    let output = prepare_touchpad_pointer(state, &pointer, output);
    super::input::inject_pointer_axis(state, &pointer, output, dx, dy);
}

fn prepare_touchpad_pointer(
    state: &mut Nekoland,
    pointer: &smithay::input::pointer::PointerHandle<Nekoland>,
    touch_output: Entity,
) -> Entity {
    let cursor_output = state
        .pointer_output
        .filter(|output| state.shell.world().get::<OutputMode>(*output).is_some());
    let output = cursor_output.unwrap_or(touch_output);
    if cursor_output.is_none() {
        let screen = touchpad_screen_size(state, output);
        state.pointer_location = ShellPoint::new(screen.width * 0.5, screen.height * 0.5);
    }
    if cursor_output.is_none() || !state.pointer_visible {
        state.pointer_visible = true;
        super::input::route_pointer_motion(state, pointer, output, state.pointer_location, None);
    } else {
        super::input::refresh_touchpad_focus(state, pointer, output);
    }
    output
}

fn touchpad_screen_size(state: &Nekoland, output: Entity) -> ShellSize {
    state
        .shell
        .world()
        .get::<nekoland_shell::components::OutputMode>(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_else(|| ShellSize::new(1280.0, 800.0))
}

pub(super) fn note_window_interaction(
    state: &mut Nekoland,
    _output: Entity,
    _x: f64,
    _y: f64,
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
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::InteractedWith(entity));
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
    let order = state.shell.visible_window_order(output);
    for window_entity in order.into_iter().rev() {
        if !state.handles.windows.contains_key(&window_entity) {
            continue;
        }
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
