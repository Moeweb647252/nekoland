use super::*;
use nekoland_ui::{SwitcherCardMetrics, SwitcherEntry, SwitcherView};
use std::hash::{Hash, Hasher};

pub(super) struct SwitcherFrame {
    pub(super) elements: Vec<NekoElement>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_switcher(
    state: &mut Nekoland,
    output: Entity,
    _display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<SwitcherFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let switcher = state
        .shell
        .world()
        .get_resource::<nekoland_shell::switcher::Switcher>()
        .copied()
        .filter(|switcher| switcher.visible)?;
    let stage = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.clone())?;
    let windows: Vec<_> = stage
        .recents
        .iter()
        .flat_map(|item| item.windows())
        .collect();
    let surface = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.output == output
                        && surface.kind == nekoland_shell::ui::SurfaceKind::Switcher
                })
                .map(|(_, surface)| surface.clone())
        })?;
    let width = surface.rect.width as f32;
    let view_height = surface.rect.height as f32;
    let layout = SwitcherCardMetrics::for_size(width, view_height, windows.len());
    let mut entries = Vec::with_capacity(windows.len());
    for window in windows {
        let info = state
            .shell
            .world()
            .get::<AppInfo>(window)
            .cloned()
            .unwrap_or_default();
        entries.push(SwitcherEntry {
            window,
            title: if info.title.is_empty() {
                info.app_id.clone()
            } else {
                info.title
            },
            app_id: info.app_id,
            thumbnail: Some(egui::Rect::from_min_size(
                egui::pos2(10.0, 10.0),
                egui::vec2(
                    (layout.card_width - 20.0).max(1.0),
                    ((view_height - 16.0) * 0.62 - 20.0).max(1.0),
                ),
            )),
            icon: info.icon,
            icon_path: super::icon::window_icon_path(state, window),
        });
    }
    let view = SwitcherView {
        width: surface.rect.width as f32,
        height: surface.rect.height as f32,
        density: surface.density,
        selected: switcher.selected,
        entries,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    let hash = hasher.finish();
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
            nekoland_shell::ui::SurfaceKind::Switcher,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize switcher");
                return None;
            }
        }
    };
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    if needs_ui {
        let theme = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| nekoland_ui::Theme::resolve_ui(&config.0.ui, true))
            .unwrap_or_else(|| nekoland_ui::Theme::resolve(&Default::default(), true));
        refresh_switcher(state, output, entity, &view, theme, hash, scale);
    }
    Some(switcher_frame(state, output, entity, &view, scale))
}

fn switcher_frame(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    view: &SwitcherView,
    scale: f64,
) -> SwitcherFrame {
    let Some(main) = switcher_elements(state, entity, scale) else {
        return SwitcherFrame {
            elements: Vec::new(),
        };
    };
    let mut elements = switcher_previews(state, output, view, scale);
    elements.extend(switcher_icons(state, output, view, scale));
    elements.extend(main.elements);
    SwitcherFrame { elements }
}

fn switcher_icons(
    state: &mut Nekoland,
    output: Entity,
    view: &SwitcherView,
    scale: f64,
) -> Vec<NekoElement> {
    let Some((entity, surface)) = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.kind == nekoland_shell::ui::SurfaceKind::Switcher
                        && surface.output == output
                })
                .map(|(entity, surface)| (entity, surface.clone()))
        })
    else {
        return Vec::new();
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let origin = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let composite_scale = f64::from(composite.scale.0).max(1e-4);
    let layout = SwitcherCardMetrics::of(view);
    let mut elements = Vec::new();
    for (index, entry) in view.entries.iter().enumerate() {
        let icon = layout.icon(index);
        let target_size = ShellSize::new(f64::from(icon.width()), f64::from(icon.height()));
        let dest = ShellRect::new(
            origin.x + f64::from(icon.min.x) * composite_scale,
            origin.y + f64::from(icon.min.y) * composite_scale,
            target_size.width * composite_scale,
            target_size.height * composite_scale,
        );
        if let Some(window_icon) = super::icon::window_icon(state, entry.window) {
            elements.push(super::icon::texture_element(
                state,
                &window_icon,
                Some((entry.window, crate::ui_runtime::InstanceSlot::SwitcherIcon)),
                dest,
                scale,
                composite.opacity.0,
            ));
            continue;
        }
        let Some(path) = &entry.icon_path else {
            continue;
        };
        if let Some(element) = super::icon_element(
            state,
            path,
            target_size,
            dest,
            scale,
            composite.opacity.0,
            Some((entry.window, crate::ui_runtime::InstanceSlot::SwitcherIcon)),
        ) {
            elements.push(element);
        }
    }
    elements
}

fn refresh_switcher(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    view: &SwitcherView,
    theme: nekoland_ui::Theme,
    hash: u64,
    scale: f64,
) {
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let dirty = state.ui.surface(entity).is_some_and(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    if !dirty {
        return;
    }
    let mut events = state
        .ui
        .surface_mut(entity)
        .map(|surface| std::mem::take(surface.events_mut()))
        .unwrap_or_default();
    let density = view.density;
    let Some(ui_output) = state.ui.output_ui_mut(output) else {
        return;
    };
    ui_output.set_theme(theme, density);
    ui_output.set_time(now);
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Switcher,
    };
    let (mut layout, actions) =
        ui_output.switcher(key, view, density, theme, scale as f32, &mut events);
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
                tracing::warn!(%error, "switcher render failed");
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
        surface.rendered.view_hash = Some(hash);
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

fn switcher_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<SwitcherFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let rect = surface.rect;
    Some(SwitcherFrame {
        elements: vec![NekoElement::UiTexture(
            super::ui_texture::ui_surface_element(
                surface.element_id.clone(),
                context_id,
                texture,
                rect,
                scale,
                1.0,
                Transform::Flipped180,
            ),
        )],
    })
}

fn switcher_previews(
    state: &mut Nekoland,
    output: Entity,
    view: &SwitcherView,
    scale: f64,
) -> Vec<NekoElement> {
    let mut elements = Vec::new();
    let clipped_surface = state
        .ui
        .effects
        .as_ref()
        .and_then(|effects| effects.clipped_surface().cloned());
    let renderer = state.backend.renderer();
    let Some((surface_entity, surface)) = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.kind == nekoland_shell::ui::SurfaceKind::Switcher
                        && surface.output == output
                })
                .map(|(entity, surface)| (entity, surface.clone()))
        })
    else {
        return elements;
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), surface_entity);
    let origin = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    for (index, entry) in view.entries.iter().enumerate() {
        let Some(handle) = state.handles.windows.get(&entry.window).cloned() else {
            continue;
        };
        let geometry = handle.geometry();
        if geometry.size.w <= 0 || geometry.size.h <= 0 {
            continue;
        }
        let layout = SwitcherCardMetrics::of(view);
        let preview = entry.thumbnail_rect(layout, index);
        let preview = ShellRect::new(
            origin.x + f64::from(preview.min.x),
            origin.y + f64::from(preview.min.y),
            f64::from(preview.width()).max(1.0),
            f64::from(preview.height()).max(1.0),
        );
        let crop = super::frame::physical_ui_rect(preview, scale);
        let origin = Point::<i32, Physical>::from((crop.loc.x, crop.loc.y));
        let rendered: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            handle.render_elements(renderer, origin, scale.into(), 1.0);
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
