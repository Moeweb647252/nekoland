use super::*;

pub(super) fn visible_windows(
    state: &mut Nekoland,
    entity: Entity,
) -> Vec<(Entity, Window, ShellRect, ShellPoint, Visual)> {
    let order = state.shell.visible_window_order(entity);
    let world = state.shell.world();
    order
        .into_iter()
        .filter_map(|window| {
            let handle = state.handles.windows.get(&window)?.clone();
            let rect = world.get::<LayoutRect>(window)?.0;
            let visual = world.get::<Visual>(window).copied().unwrap_or_default();
            Some((window, handle, rect, ShellPoint::ZERO, visual))
        })
        .collect()
}

pub(super) fn window_content_offset(
    world: &bevy_ecs::prelude::World,
    entity: Entity,
    rect: ShellRect,
) -> ShellPoint {
    let Some(size) = world.get::<ClientSize>(entity).map(|size| size.0) else {
        return ShellPoint::ZERO;
    };
    if size.width <= 0.0 || size.height <= 0.0 {
        return ShellPoint::ZERO;
    }
    let fullscreen = world
        .get::<TargetStates>(entity)
        .is_some_and(|states| states.fullscreen);
    let parented = world.get::<ParentWindow>(entity).is_some();
    let decorated = world
        .get::<nekoland_shell::components::Decoration>(entity)
        .is_some_and(|decoration| *decoration == nekoland_shell::components::Decoration::Server)
        && !fullscreen
        && !parented;
    let title_height = if !decorated {
        0.0
    } else {
        world
            .get::<OnOutput>(entity)
            .and_then(|on| {
                world
                    .get_resource::<nekoland_shell::ShellConfig>()
                    .map(|config| (on.0, config))
            })
            .map(|(output, config)| {
                let touchscreen = world
                    .get_resource::<nekoland_shell::components::InputDevices>()
                    .is_some_and(|devices| {
                        devices
                            .touchscreens
                            .values()
                            .any(|mapped| *mapped == output)
                    });
                let density = nekoland_shell::ui::Density::resolve(&config.0, touchscreen, false);
                nekoland_shell::ui::UiMetrics::of(density).title_bar_height as f64
            })
            .unwrap_or(36.0)
            .min(rect.height)
    };
    let content_height = (rect.height - title_height).max(0.0);
    ShellPoint::new(
        if size.width < rect.width {
            (rect.width - size.width) * 0.5
        } else {
            0.0
        },
        if size.height < content_height {
            title_height + (content_height - size.height) * 0.5
        } else {
            title_height
        },
    )
}

pub(super) fn visible_layers(
    state: &Nekoland,
    output_entity: Entity,
) -> Vec<(LayerShellLayer, LayerSurface, Point<i32, Physical>)> {
    let Some((_, output)) = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output_entity)
    else {
        return Vec::new();
    };
    let scale = state
        .shell
        .world()
        .get::<OutputMode>(output_entity)
        .map(|mode| mode.scale.to_f64())
        .unwrap_or(1.0);
    let map = layer_map_for_output(output);
    let mut result = Vec::new();
    for layer in [
        LayerShellLayer::Background,
        LayerShellLayer::Bottom,
        LayerShellLayer::Top,
        LayerShellLayer::Overlay,
    ] {
        for surface in map.layers_on(layer) {
            if let Some(geometry) = map.layer_geometry(surface) {
                result.push((
                    layer,
                    surface.clone(),
                    Point::<i32, Physical>::from((
                        (geometry.loc.x as f64 * scale) as i32,
                        (geometry.loc.y as f64 * scale) as i32,
                    )),
                ));
            }
        }
    }
    result
}

pub(super) fn physical_ui_rect(rect: ShellRect, scale: f64) -> Rectangle<i32, Physical> {
    Rectangle::new(
        Point::<i32, Physical>::from((
            (rect.x * scale).round() as i32,
            (rect.y * scale).round() as i32,
        )),
        Size::<i32, Physical>::from((
            (rect.width * scale).round().max(1.0) as i32,
            (rect.height * scale).round().max(1.0) as i32,
        )),
    )
}
