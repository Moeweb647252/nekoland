use super::*;
use nekoland_ui::OsdView;
use std::hash::{Hash, Hasher};

pub(super) struct OsdFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct OsdInput {
    view: OsdView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_osd(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<OsdFrame> {
    let osd_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::Osd>()
        .is_some_and(|osd| osd.visible);
    let power_off = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_some_and(|power| {
            matches!(
                power.state,
                nekoland_shell::system::PowerState::Off
                    | nekoland_shell::system::PowerState::Suspending
            )
        });
    if !osd_visible || locked || power_off || !state.ui.fonts_loaded {
        return None;
    }
    let osd = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::Osd>()
        .cloned()
        .unwrap_or_default();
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
    let height = nekoland_shell::ui::osd_height(&osd, density);
    let view = OsdView {
        width: nekoland_shell::ui::OsdMetrics::of(osd.value.is_some(), density).width,
        height: height as f32,
        density,
        text: osd.text,
        value: osd.value,
        kind: osd.kind,
    };
    let color = nekoland_ui::parse_hex_color(&ui.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    let theme = nekoland_ui::Theme::resolve_ui(&ui, dark_bar);
    let input = OsdInput {
        hash: osd_hash(&ui, &view, scale),
        view,
        density,
        scale,
        theme,
    };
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
            nekoland_shell::ui::SurfaceKind::Osd,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize OSD");
                return None;
            }
        }
    };
    let bar_height = state
        .ui
        .rect(output)
        .map(|rect| rect.height)
        .unwrap_or_else(|| nekoland_shell::ui::UiMetrics::of(density).bar_height as f64);
    let width = nekoland_shell::ui::OsdMetrics::of(osd.value.is_some(), density).width as f64;
    let rect = ShellRect::new(
        (display_size.width - width - 8.0).max(0.0),
        (bar_height + 8.0).min(display_size.height),
        width,
        height.min(display_size.height),
    );
    crate::bridge::set_ui_rect(state, entity, rect);
    refresh_osd_texture(state, output, entity, &input);
    osd_elements(state, entity, rect, scale)
}

fn osd_hash(config: &nekoland_shell::config::UiConfig, view: &OsdView, scale: f64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    config.theme.hash(&mut hasher);
    config.size.hash(&mut hasher);
    config.accent.hash(&mut hasher);
    config.wallpaper.hash(&mut hasher);
    config.wallpaper_color.hash(&mut hasher);
    hasher.finish()
}

fn refresh_osd_texture(state: &mut Nekoland, output: Entity, entity: Entity, input: &OsdInput) {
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
        kind: nekoland_shell::ui::SurfaceKind::Osd,
    };
    let (mut layout, actions) = ui_output.osd(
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
                tracing::warn!(%error, "OSD render failed");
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

fn osd_elements(
    state: &mut Nekoland,
    entity: Entity,
    rect: ShellRect,
    scale: f64,
) -> Option<OsdFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(rect, composite);
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    Some(OsdFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}
