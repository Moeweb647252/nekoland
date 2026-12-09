use super::*;
use nekoland_ui::PowerDialogView;
use std::hash::{Hash, Hasher};

pub(super) struct PowerDialogFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct PowerDialogInput {
    view: PowerDialogView,
    hash: u64,
    scale: f64,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_power_dialog(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
) -> Option<PowerDialogFrame> {
    if !state.ui.fonts_loaded {
        return None;
    }
    let menu_open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::PowerMenu>()?
        .open
        && state
            .shell
            .world()
            .get_resource::<nekoland_shell::ui::PowerMenu>()
            .is_some_and(|menu| menu.output == Some(output));
    if !menu_open {
        return None;
    }
    let menu = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::PowerMenu>()?
        .clone();
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
        .unwrap_or_default();
    let density = nekoland_shell::ui::Density::resolve_popup_size(ui.size, true);
    let panel = nekoland_shell::ui::power_dialog_panel(display_size, menu.confirm.is_some());
    let view = PowerDialogView {
        width: panel.width as f32,
        height: panel.height as f32,
        density,
        confirm: menu.confirm,
        focus: menu.focus,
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
    let theme = nekoland_ui::Theme::resolve_ui(&ui, true);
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
            nekoland_shell::ui::SurfaceKind::PowerDialog,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize power dialog");
                return None;
            }
        }
    };
    crate::bridge::set_ui_rect(state, entity, panel);
    state.ui.power_dim_buffer.resize((
        display_size.width.round().max(1.0) as i32,
        display_size.height.round().max(1.0) as i32,
    ));
    refresh_power_dialog(
        state,
        output,
        entity,
        &PowerDialogInput {
            view,
            hash,
            scale,
            theme,
        },
    );
    power_dialog_elements(state, entity, scale)
}

fn refresh_power_dialog(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &PowerDialogInput,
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
    ui_output.set_theme(input.theme, input.view.density);
    ui_output.set_time(now);
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::PowerDialog,
    };
    let (mut layout, actions) = ui_output.power_dialog(
        key,
        &input.view,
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
                tracing::warn!(%error, "power dialog render failed");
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

fn power_dialog_elements(
    state: &mut Nekoland,
    entity: Entity,
    scale: f64,
) -> Option<PowerDialogFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let opacity = composite.opacity.0.clamp(0.0, 1.0);
    let dim = SolidColorRenderElement::from_buffer(
        &state.ui.power_dim_buffer,
        Point::from((0, 0)),
        scale,
        opacity,
        smithay::backend::renderer::element::Kind::Unspecified,
    );
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        opacity,
        Transform::Flipped180,
    );
    Some(PowerDialogFrame {
        elements: vec![dim.into(), NekoElement::UiTexture(element)],
    })
}
