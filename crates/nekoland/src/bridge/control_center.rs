use super::*;
use nekoland_ui::{CONTROL_CENTER_WIDTH, ControlCenterState};
use std::hash::{Hash, Hasher};

pub(super) struct ControlCenterFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct ControlCenterInput {
    view: ControlCenterState,
    view_hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    view_rect: ShellRect,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_control_center(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<ControlCenterFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let panel_state = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .copied()
        .unwrap_or_default();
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
    if !nekoland_shell::ui::control_center_visible(panel_state, locked, power_off) {
        return None;
    }
    let input = control_center_input(state, output, display_size, scale);
    let surface_rect = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.output == output
                        && surface.kind == nekoland_shell::ui::SurfaceKind::ControlCenter
                })
                .map(|(_, surface)| surface.rect)
        });
    let top_bar_height = state
        .ui
        .rect(output)
        .map(|rect| rect.height)
        .unwrap_or_else(|| nekoland_shell::ui::UiMetrics::of(input.density).bar_height as f64);
    let target_y = top_bar_height + 4.0;
    let fallback = ShellRect::new(
        (display_size.width - CONTROL_CENTER_WIDTH as f64 - 8.0).max(0.0),
        target_y,
        CONTROL_CENTER_WIDTH as f64,
        input.view.height as f64,
    );
    let rect = surface_rect.unwrap_or(fallback);
    let mut input = input;
    input.view_rect = rect;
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
            nekoland_shell::ui::SurfaceKind::ControlCenter,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize control center");
                return None;
            }
        }
    };
    refresh_control_center_texture(state, output, entity, &input);
    control_center_elements(state, entity, rect, display_size, scale)
}

fn control_center_input(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
) -> ControlCenterInput {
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
    let system = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .cloned()
        .unwrap_or_default();
    let panel_state = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .copied()
        .unwrap_or_default();
    // The shell chooses popup density from the input that opened it, not from
    // whether the output merely has a touchscreen. Mirroring the shell here
    // keeps the View's geometry in sync with the UiSurface it will be drawn
    // into.
    let density = nekoland_shell::ui::Density::resolve_popup(
        &config,
        panel_state.opened_by == nekoland_shell::ui::InputKind::Touch,
    );
    let rotation = state
        .shell
        .world()
        .get_resource::<nekoland_shell::Rotation>()
        .copied()
        .unwrap_or_default();
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .cloned()
        .unwrap_or_default();
    let virtual_pad_enabled = state
        .shell
        .world()
        .get_resource::<nekoland_shell::virtual_pad::VirtualPad>()
        .is_some_and(|pad| pad.enabled);
    let (password_ssid, password) = network_password_field(state.shell.world());
    let draft = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::UiPasswordDraft>()
        .filter(|draft| {
            password_ssid
                .as_deref()
                .is_some_and(|ssid| draft.key == format!("network-password:{ssid}"))
        })
        .map(|draft| draft.value.clone());
    let mut view = ControlCenterState {
        width: CONTROL_CENTER_WIDTH,
        height: 0.0,
        page: panel_state.page,
        density,
        system,
        rotation_available: rotation.sensor.is_some(),
        rotation_locked: rotation.locked,
        touchscreen,
        osk_mode: osk.mode,
        virtual_pad_enabled,
        password_ssid,
        password: draft.unwrap_or(password),
        focus: panel_state.focus,
        focus_visible: panel_state.focus_visible,
    };
    view.height = nekoland_ui::control_center_height(&view);
    let color = nekoland_ui::parse_hex_color(&config.ui.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&config.ui.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    let view_hash = control_center_view_hash(&config, &view, scale, dark_bar);
    let theme = nekoland_ui::Theme::resolve(&config, dark_bar);
    let _ = display_size;
    ControlCenterInput {
        view,
        view_hash,
        density,
        scale,
        view_rect: ShellRect::default(),
        theme,
    }
}

pub(super) fn network_password_field(world: &bevy_ecs::prelude::World) -> (Option<String>, String) {
    let field = world.try_query::<&ui::UiTextField>().and_then(|mut query| {
        query.iter(world).find(|field| {
            field
                .key
                .strip_prefix("network-password:")
                .is_some_and(|ssid| !ssid.is_empty())
        })
    });
    field
        .map(|field| {
            (
                Some(
                    field
                        .key
                        .strip_prefix("network-password:")
                        .unwrap_or_default()
                        .to_owned(),
                ),
                field.value.clone(),
            )
        })
        .unwrap_or((None, String::new()))
}

#[derive(Hash)]
struct ControlCenterRenderKey<'a> {
    view: &'a ControlCenterState,
    scale_bits: u64,
    dark_bar: bool,
    theme: nekoland_shell::config::Theme,
    size: nekoland_shell::config::UiSize,
    accent: &'a str,
    font: &'a str,
    font_cjk: &'a str,
    wallpaper: &'a std::path::Path,
    wallpaper_color: &'a str,
}

fn control_center_view_hash(
    config: &nekoland_shell::config::Config,
    view: &ControlCenterState,
    scale: f64,
    dark_bar: bool,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    ControlCenterRenderKey {
        view,
        scale_bits: scale.to_bits(),
        dark_bar,
        theme: config.ui.theme,
        size: config.ui.size,
        accent: &config.ui.accent,
        font: &config.ui.font,
        font_cjk: &config.ui.font_cjk,
        wallpaper: &config.ui.wallpaper,
        wallpaper_color: &config.ui.wallpaper_color,
    }
    .hash(&mut hasher);
    hasher.finish()
}

fn refresh_control_center_texture(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &ControlCenterInput,
) {
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let dirty = {
        let Some(panel) = state.ui.surface_mut(entity) else {
            return;
        };
        panel.rendered.dirty
            || panel.rendered.view_hash != Some(input.view_hash)
            || panel.has_input()
    };
    if !dirty {
        return;
    }
    let mut events = {
        let Some(panel) = state.ui.surface_mut(entity) else {
            return;
        };
        std::mem::take(panel.events_mut())
    };
    let Some(ui_output) = state.ui.output_ui_mut(output) else {
        return;
    };
    ui_output.set_theme(input.theme, input.density);
    ui_output.set_time(now);
    let (mut layout, actions) = {
        let key = crate::ui_runtime::SurfaceKey {
            output,
            kind: nekoland_shell::ui::SurfaceKind::ControlCenter,
        };
        ui_output.control_center(
            key,
            &input.view,
            input.density,
            input.theme,
            input.scale as f32,
            &mut events,
        )
    };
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
                tracing::warn!(%error, "control center render failed");
                if let Some(panel) = runtime.ui.surface_mut(entity) {
                    panel.rendered.dirty = true;
                }
                return;
            }
        };
        let Some(panel) = runtime.ui.surface_mut(entity) else {
            return;
        };
        panel.record_paint_result(paint_us, iteration);
        panel.rendered.dirty = false;
        panel.rendered.view_hash = Some(input.view_hash);
        panel.rendered.widgets = layout.widgets;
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

fn control_center_elements(
    state: &mut Nekoland,
    entity: Entity,
    rect: ShellRect,
    display_size: ShellSize,
    scale: f64,
) -> Option<ControlCenterFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let panel = state.ui.surface(entity)?;
    let texture = panel.texture()?.clone();
    let id = panel.element_id.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(rect, composite);
    let element = super::ui_texture::ui_surface_element(
        id,
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    let _ = display_size;
    Some(ControlCenterFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}
