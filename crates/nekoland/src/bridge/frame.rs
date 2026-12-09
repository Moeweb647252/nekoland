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

pub(super) fn window_intersects_output(
    world: &bevy_ecs::prelude::World,
    entity: Entity,
    handle: &Window,
    rect: ShellRect,
    offset: ShellPoint,
    visual: Visual,
    display: ShellSize,
) -> bool {
    let bbox = handle.bbox_with_popups();
    let content_bbox = (bbox.size.w > 0 && bbox.size.h > 0).then(|| {
        let content_offset = window_content_offset(world, entity, rect);
        ShellRect::new(
            content_offset.x + bbox.loc.x as f64,
            content_offset.y + bbox.loc.y as f64,
            bbox.size.w as f64,
            bbox.size.h as f64,
        )
    });
    bounds_intersect_output(rect, offset, visual, content_bbox, display)
}

fn bounds_intersect_output(
    rect: ShellRect,
    offset: ShellPoint,
    visual: Visual,
    content_bbox: Option<ShellRect>,
    display: ShellSize,
) -> bool {
    let outer_x = rect.x + offset.x + visual.offset.x;
    let outer_y = rect.y + offset.y + visual.offset.y;
    let mut min_x = outer_x;
    let mut min_y = outer_y;
    let mut max_x = outer_x + rect.width;
    let mut max_y = outer_y + rect.height;

    if let Some(content) = content_bbox {
        min_x = min_x.min(outer_x + content.x);
        min_y = min_y.min(outer_y + content.y);
        max_x = max_x.max(outer_x + content.x + content.width);
        max_y = max_y.max(outer_y + content.y + content.height);
    }

    if (visual.scale - 1.0).abs() > f64::EPSILON {
        let scale = visual.scale.max(0.0);
        let center_x = outer_x + rect.width * 0.5;
        let center_y = outer_y + rect.height * 0.5;
        min_x = center_x + (min_x - center_x) * scale;
        max_x = center_x + (max_x - center_x) * scale;
        min_y = center_y + (min_y - center_y) * scale;
        max_y = center_y + (max_y - center_y) * scale;
    }

    max_x > 0.0 && min_x < display.width && max_y > 0.0 && min_y < display.height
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offscreen_windows_are_culled_while_popups_and_visual_transforms_stay_included() {
        let display = ShellSize::new(1280.0, 800.0);
        let base = Visual::default();

        assert!(bounds_intersect_output(
            ShellRect::new(100.0, 100.0, 400.0, 300.0),
            ShellPoint::ZERO,
            base,
            None,
            display,
        ));
        assert!(!bounds_intersect_output(
            ShellRect::new(-500.0, 100.0, 400.0, 300.0),
            ShellPoint::ZERO,
            base,
            None,
            display,
        ));
        assert!(bounds_intersect_output(
            ShellRect::new(-500.0, 100.0, 400.0, 300.0),
            ShellPoint::ZERO,
            base,
            Some(ShellRect::new(350.0, 0.0, 200.0, 200.0)),
            display,
        ));
        assert!(bounds_intersect_output(
            ShellRect::new(1285.0, 100.0, 200.0, 200.0),
            ShellPoint::ZERO,
            Visual { scale: 1.5, ..base },
            None,
            display,
        ));
    }
}
