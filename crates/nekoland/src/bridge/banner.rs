use super::*;
use nekoland_ui::BannerView;
use std::hash::{Hash, Hasher};

pub(super) struct BannerFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct BannerInput {
    view: BannerView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_banner(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<BannerFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let banner_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationBanner>()?
        .visible_on(output);
    if !banner_visible {
        return None;
    }
    let banner = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationBanner>()?
        .clone();
    let notification = banner.notification?;
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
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
    let density = nekoland_shell::ui::Density::resolve_popup_size(ui.size, touchscreen);
    let dark = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .is_none_or(|luma| luma < 140);
    let theme = nekoland_ui::Theme::resolve_ui(&ui, dark);
    let width = nekoland_ui::BANNER_WIDTH.min((display_size.width - 16.0).max(1.0) as f32);
    let height = nekoland_ui::banner_height(&notification, density);
    let view = BannerView {
        width,
        height,
        notification,
        hovered: banner.hovered,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    ui.theme.hash(&mut hasher);
    ui.size.hash(&mut hasher);
    ui.accent.hash(&mut hasher);
    ui.wallpaper.hash(&mut hasher);
    ui.wallpaper_color.hash(&mut hasher);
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
            nekoland_shell::ui::SurfaceKind::Banner,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize notification banner");
                return None;
            }
        }
    };
    let input = BannerInput {
        view,
        hash,
        density,
        scale,
        theme,
    };
    refresh_banner(state, output, entity, &input);
    let rect = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.output == output
                        && surface.kind == nekoland_shell::ui::SurfaceKind::Banner
                })
                .map(|(_, surface)| surface.rect)
        })
        .unwrap_or_else(|| {
            ShellRect::new(
                (display_size.width - width as f64 - 8.0).max(0.0),
                (nekoland_shell::ui::UiMetrics::of(density).bar_height as f64 + 8.0)
                    .min(display_size.height),
                width as f64,
                height.min(display_size.height as f32) as f64,
            )
        });
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.rect = rect;
    }
    banner_elements(state, entity, scale)
}

fn refresh_banner(state: &mut Nekoland, output: Entity, entity: Entity, input: &BannerInput) {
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
        kind: nekoland_shell::ui::SurfaceKind::Banner,
    };
    let (mut layout, actions) = ui_output.banner(
        key,
        &input.view,
        input.density,
        input.theme,
        input.scale as f32,
        &mut events,
    );
    let repaint_delay = layout.repaint_delay;
    {
        let Nekoland {
            backend, runtime, ..
        } = state;
        let backend = backend.renderer();
        let paint_us = match runtime.ui.paint_surface(
            backend,
            entity,
            layout.pixels,
            layout.pixels_per_point,
            &layout.primitives,
            &mut layout.textures_delta,
        ) {
            Ok(paint_us) => paint_us,
            Err(error) => {
                tracing::warn!(%error, "notification banner render failed");
                if let Some(surface) = runtime.ui.surface_mut(entity) {
                    surface.rendered.dirty = true;
                }
                return;
            }
        };
        let Some(surface) = runtime.ui.surface_mut(entity) else {
            return;
        };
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

fn banner_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<BannerFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    Some(BannerFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}
