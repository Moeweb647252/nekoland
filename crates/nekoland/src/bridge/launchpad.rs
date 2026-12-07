use super::*;
use nekoland_ui::LaunchpadState;
use std::hash::{Hash, Hasher};

pub(super) struct LaunchpadFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct LaunchpadInput {
    view: LaunchpadState,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_launchpad(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<LaunchpadFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let launchpad = state
        .shell
        .world()
        .get_resource::<nekoland_shell::apps::Launchpad>()
        .cloned()
        .unwrap_or_default();
    if !launchpad.open && launchpad.progress() <= 0.0 {
        return None;
    }
    let apps = state
        .shell
        .world()
        .get_resource::<nekoland_shell::apps::AppList>()
        .map(|list| list.entries.clone())
        .unwrap_or_default();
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
    let density = nekoland_shell::ui::Density::resolve(
        &config,
        touchscreen,
        launchpad.opened_by == nekoland_shell::ui::InputKind::Touch,
    );
    let width = display_size.width as f32;
    let height = display_size.height as f32;
    let view = LaunchpadState {
        width,
        height,
        density,
        apps,
        query: launchpad.query,
        page: launchpad.page,
        context_app: launchpad.context_app,
        focus_search: launchpad.search_focus,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    let theme = nekoland_ui::Theme::resolve(&config, true);
    let input = LaunchpadInput {
        view,
        hash: hasher.finish(),
        density,
        scale,
        theme,
    };
    let entity = ensure_launchpad_surface(state, output, display_size)?;
    refresh_launchpad(state, output, entity, &input);
    let mut elements = launchpad_icons(state, entity, &input.view, scale);
    elements.extend(
        launchpad_elements(state, entity, scale)
            .map(|frame| frame.elements)
            .unwrap_or_default(),
    );
    Some(LaunchpadFrame { elements })
}

fn ensure_launchpad_surface(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
) -> Option<Entity> {
    let entity = {
        let Nekoland {
            shell,
            backend,
            runtime,
            ..
        } = state;
        match runtime.ui.ensure_surface(
            shell.world(),
            backend.renderer(),
            output,
            nekoland_shell::ui::SurfaceKind::Launchpad,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize launchpad");
                return None;
            }
        }
    };
    let rect = ShellRect::new(0.0, 0.0, display_size.width, display_size.height);
    crate::bridge::set_ui_rect(state, entity, rect);
    Some(entity)
}

fn refresh_launchpad(state: &mut Nekoland, output: Entity, entity: Entity, input: &LaunchpadInput) {
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let dirty = state.ui.surface(entity).is_some_and(|surface| {
        surface.rendered.dirty
            || surface.rendered.view_hash != Some(input.hash)
            || surface.has_input()
    });
    if !dirty {
        return;
    }
    let mut events = state
        .ui
        .surface_mut(entity)
        .map(|surface| std::mem::take(surface.events_mut()))
        .unwrap_or_default();
    let Some(ui_output) = state.ui.output_ui_mut(output) else {
        return;
    };
    ui_output.set_theme(input.theme, input.density);
    ui_output.set_time(now);
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Launchpad,
    };
    let (mut layout, actions) = ui_output.launchpad(
        key,
        &input.view,
        input.density,
        input.theme,
        input.scale as f32,
        &mut events,
    );
    let repaint_delay = layout.repaint_delay;
    let paint_us = {
        let Nekoland {
            backend, runtime, ..
        } = state;
        match runtime.ui.paint_surface(
            backend.renderer(),
            entity,
            layout.pixels,
            layout.pixels_per_point,
            &layout.primitives,
            &mut layout.textures_delta,
        ) {
            Ok(paint_us) => paint_us,
            Err(error) => {
                tracing::warn!(%error, "launchpad render failed");
                if let Some(surface) = runtime.ui.surface_mut(entity) {
                    surface.rendered.dirty = true;
                }
                return;
            }
        }
    };
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.record_paint(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(input.hash);
        surface.rendered.widgets = layout.widgets;
    }
    for action in actions {
        state.ui.push_action(output, action);
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(entity);
    if repaint_delay.is_zero() {
        state.ui.request_redraw(entity);
    } else if repaint_delay != std::time::Duration::MAX {
        state.arm_timer_after(key, repaint_delay);
    } else {
        state.timers.disarm(&key);
    }
}

fn launchpad_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<LaunchpadFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = super::render::ui_surface_presentation(state, entity).unwrap_or_default();
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let logical_size = Size::<i32, Logical>::from((
        rect.width.round().max(1.0) as i32,
        rect.height.round().max(1.0) as i32,
    ));
    Some(LaunchpadFrame {
        elements: vec![NekoElement::Texture(
            TextureRenderElement::from_static_texture(
                surface.element_id.clone(),
                context_id,
                Point::<f64, Physical>::from(((rect.x * scale).round(), (rect.y * scale).round())),
                texture,
                1,
                Transform::Flipped180,
                Some(composite.opacity.0.clamp(0.0, 1.0).max(0.001)),
                None,
                Some(logical_size),
                None,
                smithay::backend::renderer::element::Kind::Unspecified,
            ),
        )],
    })
}

fn launchpad_icons(
    state: &mut Nekoland,
    entity: Entity,
    view: &LaunchpadState,
    scale: f64,
) -> Vec<NekoElement> {
    let Some(surface) = state.ui.surface(entity) else {
        return Vec::new();
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let origin = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let apps: Vec<_> = view
        .apps
        .iter()
        .filter(|app| !app.hidden)
        .cloned()
        .collect();
    let visible: Vec<_> = surface
        .rendered
        .widgets
        .iter()
        .filter_map(|widget| match &widget.action {
            nekoland_shell::UiAction::LaunchApp(id) => apps
                .iter()
                .find(|app| &app.id == id)
                .and_then(|app| app.icon_path.clone())
                .map(|path| (path, widget.rect)),
            _ => None,
        })
        .collect();
    let mut elements = Vec::new();
    for (path, rect) in visible {
        if let Some(element) = launchpad_icon_element(state, &path, rect, origin, scale, composite)
        {
            elements.push(element);
        }
    }
    elements
}

fn launchpad_icon_element(
    state: &mut Nekoland,
    path: &Path,
    rect: egui::Rect,
    origin: ShellRect,
    scale: f64,
    composite: nekoland_shell::ui::UiComposite,
) -> Option<NekoElement> {
    let width = (rect.width() as f64 * scale).ceil().max(1.0) as u32;
    let height = (rect.height() as f64 * scale).ceil().max(1.0) as u32;
    if state.ui.cache.request_image(path, width, height) {
        crate::loader::request_image(state, path, width, height);
    }
    let use_count = state.ui.cache.next_use();
    let mut image = state
        .ui
        .cache
        .images
        .remove(&(path.to_owned(), width, height))?;
    image.last_used = use_count;
    if image.texture.is_none()
        && let Some(rgba) = image.rgba.take()
    {
        let (image_width, image_height) = (image.width, image.height);
        image.texture = state
            .backend
            .renderer()
            .import_memory(
                &rgba,
                Fourcc::Abgr8888,
                Size::<i32, smithay::utils::Buffer>::from((
                    image_width as i32,
                    image_height as i32,
                )),
                false,
            )
            .ok();
    }
    state
        .ui
        .cache
        .images
        .insert((path.to_owned(), width, height), image);
    let image = state
        .ui
        .cache
        .images
        .get(&(path.to_owned(), width, height))?;
    let texture = image.texture.as_ref().cloned()?;
    let composite_scale = f64::from(composite.scale.0).max(1e-4);
    let icon = egui::Rect::from_min_size(
        egui::pos2(
            (origin.x + rect.min.x as f64 * composite_scale) as f32,
            (origin.y + rect.min.y as f64 * composite_scale) as f32,
        ),
        egui::vec2(
            (rect.width() as f64 * composite_scale) as f32,
            (rect.height() as f64 * composite_scale) as f32,
        ),
    );
    let source_aspect = image.width as f32 / image.height.max(1) as f32;
    let box_aspect = icon.width() / icon.height().max(1.0);
    let (dest_width, dest_height) = if source_aspect > box_aspect {
        (icon.width(), icon.width() / source_aspect)
    } else {
        (icon.height() * source_aspect, icon.height())
    };
    let anchor = egui::pos2(
        icon.center().x - dest_width * 0.5,
        icon.min.y + (icon.height() * 0.42) - dest_height * 0.5,
    );
    let location = Point::<f64, Physical>::from((
        (anchor.x as f64 * scale).round(),
        (anchor.y as f64 * scale).round(),
    ));
    let logical_size = Size::<i32, Logical>::from((
        (dest_width as f64 / scale).round().max(1.0) as i32,
        (dest_height as f64 / scale).round().max(1.0) as i32,
    ));
    Some(NekoElement::Texture(
        TextureRenderElement::from_static_texture(
            image.element_id.clone(),
            state.backend.renderer_ref().context_id(),
            location,
            texture,
            1,
            Transform::Normal,
            Some(composite.opacity.0.clamp(0.0, 1.0)),
            None,
            Some(logical_size),
            None,
            smithay::backend::renderer::element::Kind::Unspecified,
        ),
    ))
}
