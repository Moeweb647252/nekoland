use super::*;
use nekoland_shell::components::ThumbnailRect;
use nekoland_ui::{WindowListEntry, WindowListView};
use std::hash::{Hash, Hasher};

pub(super) struct WindowListFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct WindowListInput {
    view: WindowListView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_window_list(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<WindowListFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let stage = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.clone())?;
    let window_list = state
        .shell
        .world()
        .get_resource::<nekoland_shell::components::WindowListState>()
        .copied()
        .unwrap_or_default();
    if !window_list.open && window_list.motion.position() <= 0.0 {
        return None;
    }
    let ui_size = window_list_ui_size(state);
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
    let surface_rect = window_list_surface(state, output);
    let density = surface_rect
        .as_ref()
        .map(|surface| surface.density)
        .unwrap_or_else(|| nekoland_shell::ui::Density::resolve_size(ui_size, touchscreen));
    let origin_y = surface_rect
        .as_ref()
        .map(|surface| surface.rect.y)
        .unwrap_or(0.0);
    let hash = window_list_hash(
        state,
        &stage,
        display_size,
        origin_y,
        density,
        touchscreen,
        scale,
    );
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
            nekoland_shell::ui::SurfaceKind::WindowList,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize window list");
                return None;
            }
        }
    };
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    if needs_ui {
        let ui = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.ui.clone())
            .unwrap_or_default();
        let entries = window_list_entries(state, &stage, surface_rect.as_ref(), origin_y);
        let view = WindowListView {
            width: display_size.width as f32,
            height: (display_size.height - origin_y) as f32,
            density,
            entries,
            touchscreen,
        };
        let theme = nekoland_ui::Theme::resolve_ui(&ui, true);
        let input = WindowListInput {
            view,
            hash,
            density,
            theme,
        };
        refresh_window_list(state, output, entity, &input, scale);
    }
    let entries = window_list_entries(state, &stage, surface_rect.as_ref(), origin_y);
    let previews = window_previews(state, entity, &entries, scale);
    let mut elements = previews;
    elements.extend(window_list_elements(state, entity, scale));
    Some(WindowListFrame { elements })
}

fn window_list_ui_size(state: &Nekoland) -> nekoland_shell::config::UiSize {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.size)
        .unwrap_or_default()
}

fn window_list_surface(state: &Nekoland, output: Entity) -> Option<nekoland_shell::ui::UiSurface> {
    state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.output == output
                        && surface.kind == nekoland_shell::ui::SurfaceKind::WindowList
                })
                .map(|(_, surface)| surface.clone())
        })
}

fn window_list_hash(
    state: &Nekoland,
    stage: &nekoland_shell::stage::Stage,
    display_size: ShellSize,
    origin_y: f64,
    density: nekoland_shell::ui::Density,
    touchscreen: bool,
    scale: f64,
) -> u64 {
    let world = state.shell.world();
    let ui = world
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| &config.0.ui);
    let default_ui;
    let ui = if let Some(ui) = ui {
        ui
    } else {
        default_ui = nekoland_shell::config::UiConfig::default();
        &default_ui
    };
    let mut entries_hasher = std::collections::hash_map::DefaultHasher::new();
    for item in &stage.recents {
        for window in item.windows() {
            let thumb = world.get::<ThumbnailRect>(window).map(|rect| rect.0);
            let info = world.get::<AppInfo>(window);
            (
                window,
                thumb.map(|rect| {
                    (
                        rect.x.to_bits(),
                        rect.y.to_bits(),
                        rect.width.to_bits(),
                        rect.height.to_bits(),
                    )
                }),
                info.map(|info| (&info.app_id, &info.title)),
            )
                .hash(&mut entries_hasher);
        }
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (
        (display_size.width as f32).to_bits(),
        ((display_size.height - origin_y) as f32).to_bits(),
        density,
        entries_hasher.finish(),
        touchscreen,
        scale.to_bits(),
        ui.theme,
        ui.size,
        &ui.accent,
        &ui.wallpaper,
        &ui.wallpaper_color,
    )
        .hash(&mut hasher);
    hasher.finish()
}

fn window_list_entries(
    state: &Nekoland,
    stage: &nekoland_shell::stage::Stage,
    surface: Option<&nekoland_shell::ui::UiSurface>,
    origin_y: f64,
) -> Vec<WindowListEntry> {
    let origin_x = surface.map_or(0.0, |surface| surface.rect.x);
    let mut entries = Vec::new();
    for item in &stage.recents {
        for window in item.windows() {
            let Some(thumb) = state
                .shell
                .world()
                .get::<ThumbnailRect>(window)
                .map(|rect| rect.0)
            else {
                continue;
            };
            let info = state
                .shell
                .world()
                .get::<AppInfo>(window)
                .cloned()
                .unwrap_or_default();
            let title = if info.title.is_empty() {
                info.app_id
            } else {
                info.title
            };
            entries.push(WindowListEntry {
                window,
                rect: egui::Rect::from_min_size(
                    egui::pos2((thumb.x - origin_x) as f32, (thumb.y - origin_y) as f32),
                    egui::vec2(thumb.width as f32, thumb.height as f32),
                ),
                title,
            });
        }
    }
    entries
}

fn refresh_window_list(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &WindowListInput,
    scale: f64,
) {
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
        kind: nekoland_shell::ui::SurfaceKind::WindowList,
    };
    let (mut layout, actions) = ui_output.window_list(
        key,
        &input.view,
        input.density,
        input.theme,
        scale as f32,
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
                tracing::warn!(%error, "window list render failed");
                if let Some(surface) = runtime.ui.surface_mut(entity) {
                    surface.rendered.dirty = true;
                }
                return;
            }
        }
    };
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.record_paint_result(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(input.hash);
        surface.rendered.widgets = layout.widgets;
    }
    for action in actions {
        state.ui.push_action(output, entity, action);
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(entity);
    if repaint_delay.is_zero() {
        state.ui.request_animation_redraw(entity);
    } else if repaint_delay != std::time::Duration::MAX {
        state.arm_timer_after(key, repaint_delay);
    } else {
        state.timers.disarm(&key);
    }
}

fn window_previews(
    state: &mut Nekoland,
    entity: Entity,
    entries: &[WindowListEntry],
    scale: f64,
) -> Vec<NekoElement> {
    let mut elements = Vec::new();
    let clipped_surface = state
        .ui
        .effects
        .as_ref()
        .and_then(|effects| effects.clipped_surface().cloned());
    let origin = state
        .ui
        .surface(entity)
        .map(|surface| {
            let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
            nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite)
        })
        .unwrap_or_default();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let composite_scale = f64::from(composite.scale.0).max(1e-4);
    let alpha = composite.opacity.0.clamp(0.0, 1.0);
    let renderer = state.backend.renderer();
    for entry in entries {
        let Some(handle) = state.handles.windows.get(&entry.window).cloned() else {
            continue;
        };
        let geometry = handle.geometry();
        if geometry.size.w <= 0 || geometry.size.h <= 0 {
            continue;
        }
        let rect = ShellRect::new(
            origin.x + entry.rect.min.x as f64 * composite_scale,
            origin.y + entry.rect.min.y as f64 * composite_scale,
            entry.rect.width() as f64 * composite_scale,
            entry.rect.height() as f64 * composite_scale,
        );
        let crop = super::frame::physical_ui_rect(rect, scale);
        let origin = Point::<i32, Physical>::from((crop.loc.x, crop.loc.y));
        let rendered: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            handle.render_elements(renderer, origin, scale.into(), alpha);
        let reference = Rectangle::new(
            Point::<i32, Physical>::from((0, 0)),
            Size::<i32, Physical>::from((
                (geometry.size.w as f64 * scale).round() as i32,
                (geometry.size.h as f64 * scale).round() as i32,
            )),
        );
        let fit = (crop.size.w as f64 / reference.size.w as f64)
            .min(crop.size.h as f64 / reference.size.h as f64);
        if let Some(program) = clipped_surface.as_ref()
            && fit > 0.0
        {
            let geometry = handle.geometry();
            let geometry = Rectangle::<f64, Logical>::new(
                Point::from((crop.loc.x as f64 / scale, crop.loc.y as f64 / scale)),
                Size::from((geometry.size.w as f64, geometry.size.h as f64)),
            );
            let radius = (12.0 / (scale * fit))
                .clamp(0.0, geometry.size.w.min(geometry.size.h) * 0.5)
                as f32;
            let rounded = rendered.into_iter().map(|element| {
                super::ClippedSurfaceRenderElement::new(
                    element,
                    Scale::from(scale),
                    geometry,
                    program.clone(),
                    [radius; 4],
                )
            });
            let constrained = constrain_render_elements(
                rounded,
                origin,
                crop,
                reference,
                ConstrainScaleBehavior::Fit,
                ConstrainAlign::CENTER,
                scale,
            )
            .map(NekoElement::PreviewRounded);
            elements.extend(constrained);
        } else {
            let constrained = constrain_render_elements(
                rendered,
                origin,
                crop,
                reference,
                ConstrainScaleBehavior::Fit,
                ConstrainAlign::CENTER,
                scale,
            )
            .map(NekoElement::Preview);
            elements.extend(constrained);
        }
    }
    elements
}

fn window_list_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Vec<NekoElement> {
    let context_id = state.backend.renderer_ref().context_id();
    let Some(surface) = state.ui.surface(entity) else {
        return Vec::new();
    };
    let Some(texture) = surface.texture().cloned() else {
        return Vec::new();
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    vec![NekoElement::UiTexture(
        super::ui_texture::ui_surface_element(
            surface.element_id.clone(),
            context_id,
            texture,
            rect,
            scale,
            composite.opacity.0.clamp(0.0, 1.0).max(0.001),
            Transform::Flipped180,
        ),
    )]
}
