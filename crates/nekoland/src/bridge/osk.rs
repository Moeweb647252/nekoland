use super::*;
use nekoland_ui::OskView;
use std::hash::{Hash, Hasher};

pub(super) struct OskFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct OskInput {
    view: OskView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_osk(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<OskFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()?
        .clone();
    if !osk.visible {
        return None;
    }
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
    if power_off {
        return None;
    }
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
    let density = nekoland_shell::ui::Density::resolve(&config, touchscreen, true);
    let screen = ShellRect::new(0.0, 0.0, display_size.width, display_size.height);
    let geometry = nekoland_shell::osk::geometry(screen, &osk);
    let modifiers = osk.typed_modifiers();
    let view = OskView {
        width: display_size.width as f32,
        height: display_size.height as f32,
        form: osk.form,
        keyboard: geometry.keyboard,
        panels: geometry.panels.clone(),
        candidate: geometry.candidate,
        drag: geometry.drag,
        form_button: geometry.form_button,
        form_options: geometry.form_options.clone(),
        keys: geometry.keys.clone(),
        pressed: osk.pressed,
        alternate: osk.alternate,
        candidates: osk.candidates,
        candidate_selected: osk.candidate_selected,
        ime_name: osk.ime_name,
        modifiers,
        sensitive: osk.sensitive,
    };
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&config.ui.wallpaper)
        .is_none_or(|luma| luma < 140);
    let theme = nekoland_ui::Theme::resolve(&config, dark_bar);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    density.hash(&mut hasher);
    config.ui.theme.hash(&mut hasher);
    config.ui.size.hash(&mut hasher);
    config.ui.accent.hash(&mut hasher);
    config.ui.font.hash(&mut hasher);
    config.ui.font_cjk.hash(&mut hasher);
    config.ui.wallpaper.hash(&mut hasher);
    config.ui.wallpaper_color.hash(&mut hasher);
    dark_bar.hash(&mut hasher);
    let entity = ensure_osk_surface(state, output, display_size, &geometry, &view)?;
    let input = OskInput {
        view,
        hash: hasher.finish(),
        density,
        scale,
        theme,
    };
    refresh_osk(state, output, entity, &input);
    osk_elements(state, entity, scale)
}

fn ensure_osk_surface(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    geometry: &nekoland_shell::osk::OskGeometry,
    view: &OskView,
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
            nekoland_shell::ui::SurfaceKind::Osk,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize on-screen keyboard");
                return None;
            }
        }
    };
    let rect = ShellRect::new(0.0, 0.0, display_size.width, display_size.height);
    crate::bridge::set_ui_rect(state, entity, rect);
    if let Some(surface) = state.ui.surface_mut(entity) {
        let mut hit = geometry.keyboard;
        for option in &geometry.form_options {
            hit = union(hit, option.rect);
        }
        if let Some(alternate) = &view.alternate {
            let width = (alternate.options.len() as f64 * 52.0).max(120.0);
            let anchor = alternate.anchor;
            hit = union(
                hit,
                ShellRect::new(anchor.x, anchor.y - 8.0 - 48.0, width, 48.0),
            );
        }
        surface.hit_rect = Some(hit);
    }
    Some(entity)
}

fn union(a: ShellRect, b: ShellRect) -> ShellRect {
    let left = a.x.min(b.x);
    let top = a.y.min(b.y);
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    ShellRect::new(left, top, right - left, bottom - top)
}

fn refresh_osk(state: &mut Nekoland, output: Entity, entity: Entity, input: &OskInput) {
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
        kind: nekoland_shell::ui::SurfaceKind::Osk,
    };
    let (mut layout, actions) = ui_output.osk(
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
                tracing::warn!(%error, "on-screen keyboard render failed");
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
        state.ui.push_action(output, entity, action);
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

fn osk_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<OskFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let rect = surface.rect;
    Some(OskFrame {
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
