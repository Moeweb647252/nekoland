use super::*;
use nekoland_shell::Stage;

pub(super) fn visible_windows(
    state: &mut Nekoland,
    entity: Entity,
) -> Vec<(Entity, Window, ShellRect, ShellPoint, Visual)> {
    let stage = state
        .shell
        .world()
        .get::<OutputStage>(entity)
        .map(|stage| stage.0.clone())
        .unwrap_or_default();
    let mut result = stage_windows(state, entity, &stage);
    add_child_windows(state, &mut result);
    result
}

fn stage_windows(
    state: &mut Nekoland,
    entity: Entity,
    stage: &Stage,
) -> Vec<(Entity, Window, ShellRect, ShellPoint, Visual)> {
    match &stage.mode {
        StageMode::Canvas => {
            let world = state.shell.world();
            let mut windows: Vec<(Entity, u32)> = world
                .try_query_filtered::<(Entity, &OnOutput, Option<&Stacking>), (
                    With<nekoland_shell::components::Window>,
                    With<LayoutRect>,
                    Without<Unmapped>,
                )>()
                .map(|mut query| {
                    query
                        .iter(world)
                        .filter(|(_, on, _)| on.0 == entity)
                        .map(|(window, _, stacking)| (window, stacking.map_or(0, |stack| stack.0)))
                        .collect()
                })
                .unwrap_or_default();
            windows.sort_by_key(|(window, stack)| (*stack, *window));
            windows
                .into_iter()
                .filter_map(|(window, _)| {
                    let handle = state.handles.windows.get(&window)?.clone();
                    let rect = state.shell.world().get::<LayoutRect>(window)?.0;
                    let visual = state
                        .shell
                        .world()
                        .get::<Visual>(window)
                        .copied()
                        .unwrap_or_default();
                    Some((window, handle, rect, ShellPoint::ZERO, visual))
                })
                .collect()
        }
        StageMode::Single(focused) => {
            let handle = state.handles.windows.get(focused).cloned();
            let rect = state.shell.world().get::<LayoutRect>(*focused).map(|r| r.0);
            match (handle, rect) {
                (Some(handle), Some(rect)) => {
                    let visual = state
                        .shell
                        .world()
                        .get::<Visual>(*focused)
                        .copied()
                        .unwrap_or_default();
                    vec![(*focused, handle, rect, ShellPoint::ZERO, visual)]
                }
                _ => Vec::new(),
            }
        }
        StageMode::Split { first, second, .. } => {
            let mut result = Vec::new();
            for window in [*first, *second] {
                if let Some(handle) = state.handles.windows.get(&window).cloned()
                    && let Some(rect) = state.shell.world().get::<LayoutRect>(window).map(|r| r.0)
                {
                    let visual = state
                        .shell
                        .world()
                        .get::<Visual>(window)
                        .copied()
                        .unwrap_or_default();
                    result.push((window, handle, rect, ShellPoint::ZERO, visual));
                }
            }
            result
        }
        StageMode::Overview { .. } => Vec::new(),
    }
}

fn add_child_windows(
    state: &mut Nekoland,
    result: &mut Vec<(Entity, Window, ShellRect, ShellPoint, Visual)>,
) {
    let parents: Vec<Entity> = result.iter().map(|(entity, _, _, _, _)| *entity).collect();
    let children: Vec<(Entity, Entity)> = {
        let world = state.shell.world();
        world
            .try_query_filtered::<
            (Entity, &ParentWindow),
            (
                With<nekoland_shell::components::Window>,
                Without<Unmapped>,
            ),
        >()
            .map(|mut query| {
                query
                    .iter(world)
                    .map(|(entity, parent)| (entity, parent.0))
                    .collect()
            })
            .unwrap_or_default()
    };
    for (child, parent) in children {
        if !parents.contains(&parent) {
            continue;
        }
        if let Some(handle) = state.handles.windows.get(&child).cloned()
            && let Some(rect) = state.shell.world().get::<LayoutRect>(child).map(|r| r.0)
        {
            let visual = state
                .shell
                .world()
                .get::<Visual>(child)
                .copied()
                .unwrap_or_default();
            result.push((child, handle, rect, ShellPoint::ZERO, visual));
        }
    }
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
