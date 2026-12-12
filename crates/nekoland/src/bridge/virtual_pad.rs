//! Dual-layer SDF + pre-baked atlas rendering and Seat input injection for Virtual Pad.

use bevy_ecs::prelude::Entity;
use nekoland_shell::{
    ShellConfig,
    components::InputDevices,
    geometry::{Point as ShellPoint, Size as ShellSize},
    osk::Osk,
    system::{Power, PowerState},
    ui::{Density, UiMetrics},
    virtual_pad::{PadSlot, VirtualPad, VirtualPadEvent},
};
use smithay::{
    backend::{
        input::{Axis, AxisSource, ButtonState, InputTime, KeyState},
        renderer::{
            Renderer,
            element::utils::{Relocate, RelocateRenderElement},
        },
    },
    input::{
        keyboard::{FilterResult, xkb::Keycode},
        pointer::{AxisFrame, ButtonEvent},
    },
    utils::{Physical, Point, Serial, Transform},
};

use super::{NekoElement, handle_key_binding, millis_u32, pointer_motion_from_touchpad};
use crate::{
    state::Nekoland,
    ui_output::OutputUi,
    ui_renderer::UiPainter,
    virtual_pad_shader::{AtlasKey, VirtualPadOutputRenderState},
};

pub(super) struct VirtualPadFrame {
    pub(super) elements: Vec<NekoElement>,
}

fn activate_virtual_pad_cursor(state: &mut Nekoland, output: Entity, display_size: ShellSize) {
    if !state.was_virtual_pad_active {
        state.was_virtual_pad_active = true;
        state.pointer_visible = true;
        if state.pointer_output.is_none() {
            state.pointer_output = Some(output);
            state.pointer_location =
                ShellPoint::new(display_size.width * 0.5, display_size.height * 0.5);
        }
    }
}

pub(super) fn build_virtual_pad(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<VirtualPadFrame> {
    if !virtual_pad_active(state, locked) {
        return None;
    }
    let pad = state.shell.world().get_resource::<VirtualPad>()?;
    let ui = state
        .shell
        .world()
        .get_resource::<ShellConfig>()
        .map(|cfg| cfg.0.ui.clone())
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
    let bar_h = f64::from(UiMetrics::of(Density::resolve_size(ui.size, touchscreen)).bar_height);
    let visuals = pad.visuals(display_size, bar_h, state.clock_now());
    let (chord_dp, touchpad_dp) =
        nekoland_shell::virtual_pad::effective_pad_sizes(display_size, bar_h, &pad.config);
    let spec = nekoland_ui::VirtualPadAtlasSpec::new(chord_dp as f32, scale as f32);
    let touchpad_spec = nekoland_ui::TouchpadAtlasSpec::new(
        touchpad_dp[0] as f32,
        touchpad_dp[1] as f32,
        scale as f32,
    );
    activate_virtual_pad_cursor(state, output, display_size);

    let (theme, dark_bar) = resolve_theme(state, &ui);
    ensure_atlases(
        state,
        output,
        spec,
        touchpad_spec,
        theme,
        dark_bar,
        &ui,
        scale,
    )?;

    let base_rgb = [
        theme.surface_1.r(),
        theme.surface_1.g(),
        theme.surface_1.b(),
    ];
    let accent_rgb = [theme.accent.r(), theme.accent.g(), theme.accent.b()];
    let idle_atlas_baked = ensure_idle_atlas_baked(state, output, spec, theme).is_some();
    if !idle_atlas_baked {
        return None;
    }
    let program = state.ui.effects.as_ref()?.virtual_pad().clone();
    let context_id = state.backend.renderer_ref().context_id();
    let cache = state.ui.virtual_pad_mut(output);
    let atlas_tex = cache.atlas_texture()?.clone();
    let idle_atlas_tex = cache.idle_atlas_texture()?.clone();
    let touchpad_tex = cache.touchpad_texture()?.clone();
    let touchpad_idle_tex = cache.touchpad_idle_texture()?.clone();
    let textures = PadTextures {
        atlas: atlas_tex,
        idle_atlas: idle_atlas_tex,
        touchpad: touchpad_tex,
        touchpad_idle: touchpad_idle_tex,
    };
    let elements = build_pad_elements(
        cache,
        &context_id,
        &program,
        &visuals,
        &textures,
        spec,
        touchpad_spec,
        scale,
        base_rgb,
        accent_rgb,
    );
    Some(VirtualPadFrame { elements })
}

struct PadTextures {
    atlas: smithay::backend::renderer::gles::GlesTexture,
    idle_atlas: smithay::backend::renderer::gles::GlesTexture,
    touchpad: smithay::backend::renderer::gles::GlesTexture,
    touchpad_idle: smithay::backend::renderer::gles::GlesTexture,
}

#[allow(clippy::too_many_arguments)]
fn build_pad_elements(
    cache: &mut crate::virtual_pad_shader::VirtualPadOutputRenderState,
    context_id: &smithay::backend::renderer::ContextId<
        smithay::backend::renderer::gles::GlesTexture,
    >,
    program: &smithay::backend::renderer::gles::GlesPixelProgram,
    visuals: &[nekoland_shell::virtual_pad::PadVisualState; 4],
    textures: &PadTextures,
    spec: nekoland_ui::VirtualPadAtlasSpec,
    touchpad_spec: nekoland_ui::TouchpadAtlasSpec,
    scale: f64,
    base_rgb: [u8; 3],
    accent_rgb: [u8; 3],
) -> Vec<NekoElement> {
    let mut elements = Vec::with_capacity(8);
    for (idx, visual) in visuals.iter().enumerate() {
        let location = Point::<i32, Physical>::from((
            (visual.rect.x * scale).round() as i32,
            (visual.rect.y * scale).round() as i32,
        ));
        if !visual.is_idle() {
            let shader = cache.shader_element(idx, program, visual, scale, base_rgb, accent_rgb);
            elements.push(NekoElement::Shader(RelocateRenderElement::from_element(
                shader,
                location,
                Relocate::Absolute,
            )));
        }

        let text_alpha = (visual.alpha + 0.42).clamp(0.55, 1.0);
        let (texture, atlas_gen, src_rect) = overlay_source(
            cache,
            &textures.atlas,
            &textures.idle_atlas,
            &textures.touchpad,
            &textures.touchpad_idle,
            spec,
            touchpad_spec,
            visual,
        );
        let overlay_id = cache.overlay_element_id(
            idx,
            visual.atlas_cell,
            visual.rect,
            scale,
            text_alpha,
            atlas_gen,
        );
        elements.push(NekoElement::UiTexture(
            super::ui_texture::ui_texture_subrect_element(
                overlay_id,
                context_id.clone(),
                texture,
                src_rect,
                visual.rect,
                scale,
                text_alpha,
                Transform::Flipped180,
            ),
        ));
    }
    elements
}

fn virtual_pad_active(state: &mut Nekoland, locked: bool) -> bool {
    if locked || !state.ui.fonts_loaded {
        return false;
    }
    let power_off = state
        .shell
        .world()
        .get_resource::<Power>()
        .is_some_and(|power| matches!(power.state, PowerState::Off | PowerState::Suspending));
    let osk_visible = state
        .shell
        .world()
        .get_resource::<Osk>()
        .is_some_and(|osk| osk.visible);
    let Some(pad) = state.shell.world().get_resource::<VirtualPad>() else {
        return false;
    };
    if !pad.is_active(locked, power_off, osk_visible) {
        state.was_virtual_pad_active = false;
        return false;
    }
    true
}

fn resolve_theme(
    state: &Nekoland,
    config: &nekoland_config::UiConfig,
) -> (nekoland_ui::Theme, bool) {
    let color = nekoland_ui::parse_hex_color(&config.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&config.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    (nekoland_ui::Theme::resolve_ui(config, dark_bar), dark_bar)
}

#[allow(clippy::too_many_arguments)]
fn overlay_source(
    cache: &crate::virtual_pad_shader::VirtualPadOutputRenderState,
    atlas_tex: &smithay::backend::renderer::gles::GlesTexture,
    idle_atlas_tex: &smithay::backend::renderer::gles::GlesTexture,
    touchpad_tex: &smithay::backend::renderer::gles::GlesTexture,
    touchpad_idle_tex: &smithay::backend::renderer::gles::GlesTexture,
    spec: nekoland_ui::VirtualPadAtlasSpec,
    touchpad_spec: nekoland_ui::TouchpadAtlasSpec,
    visual: &nekoland_shell::virtual_pad::PadVisualState,
) -> (
    smithay::backend::renderer::gles::GlesTexture,
    u64,
    nekoland_shell::geometry::Rect,
) {
    if matches!(visual.slot, PadSlot::LeftBottom | PadSlot::RightBottom) {
        let (texture, generation) = if visual.is_idle() {
            (touchpad_idle_tex.clone(), cache.touchpad_idle_gen)
        } else {
            (touchpad_tex.clone(), cache.touchpad_gen)
        };
        let src = nekoland_shell::geometry::Rect::new(
            0.0,
            0.0,
            f64::from(touchpad_spec.width_px),
            f64::from(touchpad_spec.height_px),
        );
        return (texture, generation, src);
    }
    let (texture, generation) = if visual.is_idle() {
        (idle_atlas_tex.clone(), cache.idle_atlas_gen)
    } else {
        (atlas_tex.clone(), cache.atlas_gen)
    };
    (
        texture,
        generation,
        nekoland_ui::atlas_cell_src_rect(visual.atlas_cell, spec.cell_px),
    )
}

#[allow(clippy::too_many_arguments)]
fn ensure_atlases(
    state: &mut Nekoland,
    output: Entity,
    spec: nekoland_ui::VirtualPadAtlasSpec,
    touchpad_spec: nekoland_ui::TouchpadAtlasSpec,
    theme: nekoland_ui::Theme,
    dark_bar: bool,
    ui: &nekoland_config::UiConfig,
    scale: f64,
) -> Option<()> {
    let atlas_key = AtlasKey {
        chord_px: spec.cell_px,
        scale_bits: (scale as f32).to_bits(),
        theme: ui.theme,
        dark_bar,
        accent: ui.accent.clone(),
        font: ui.font.clone(),
        font_cjk: ui.font_cjk.clone(),
    };
    ensure_atlas_baked(state, output, spec, theme, atlas_key)?;
    ensure_touchpad_baked(state, output, touchpad_spec, theme, false)?;
    ensure_touchpad_baked(state, output, touchpad_spec, theme, true)?;
    Some(())
}

fn ensure_atlas_baked(
    state: &mut Nekoland,
    output: Entity,
    spec: nekoland_ui::VirtualPadAtlasSpec,
    theme: nekoland_ui::Theme,
    key: AtlasKey,
) -> Option<()> {
    let needs_bake = state
        .ui
        .virtual_pad(output)
        .is_none_or(|cache| cache.atlas_needs_bake(&key));
    if !needs_bake {
        return Some(());
    }
    let now = state.clock_now();
    let Nekoland {
        backend, runtime, ..
    } = state;
    let renderer = backend.renderer();
    if runtime.ui.output_ui(output).is_none() {
        let painter = UiPainter::new(renderer).ok()?;
        let mut ui = OutputUi::new(painter, runtime.ui.text_cache_limit_mb());
        ui.set_fonts(runtime.ui.fonts.clone());
        runtime.ui.insert_output_ui(output, ui);
    }
    let ui_output = runtime.ui.output_ui_mut(output)?;
    ui_output.set_time(now);
    let mut paint = ui_output.virtual_pad_atlas(output, spec, theme, false);
    let mut cache = runtime
        .ui
        .take_virtual_pad(output)
        .unwrap_or_else(VirtualPadOutputRenderState::default);
    let bake_result = runtime.ui.output_ui_mut(output)?.painter_mut().paint(
        renderer,
        &mut cache.atlas_texture,
        spec.atlas_pixel_size(),
        paint.pixels_per_point,
        &paint.primitives,
        &mut paint.textures_delta,
    );
    match bake_result {
        Ok(()) => {
            cache.mark_atlas_baked(key);
            runtime.ui.put_virtual_pad(output, cache);
            Some(())
        }
        Err(error) => {
            tracing::warn!(%error, "failed to bake virtual pad atlas");
            runtime.ui.put_virtual_pad(output, cache);
            None
        }
    }
}

fn ensure_idle_atlas_baked(
    state: &mut Nekoland,
    output: Entity,
    spec: nekoland_ui::VirtualPadAtlasSpec,
    theme: nekoland_ui::Theme,
) -> Option<()> {
    let needs_bake = state
        .ui
        .virtual_pad(output)
        .is_none_or(VirtualPadOutputRenderState::idle_atlas_needs_bake);
    if !needs_bake {
        return Some(());
    }
    let now = state.clock_now();
    let Nekoland {
        backend, runtime, ..
    } = state;
    let renderer = backend.renderer();
    if runtime.ui.output_ui(output).is_none() {
        let painter = UiPainter::new(renderer).ok()?;
        let mut ui = OutputUi::new(painter, runtime.ui.text_cache_limit_mb());
        ui.set_fonts(runtime.ui.fonts.clone());
        runtime.ui.insert_output_ui(output, ui);
    }
    let ui_output = runtime.ui.output_ui_mut(output)?;
    ui_output.set_time(now);
    let mut paint = ui_output.virtual_pad_atlas(output, spec, theme, true);
    let mut cache = runtime
        .ui
        .take_virtual_pad(output)
        .unwrap_or_else(VirtualPadOutputRenderState::default);
    let bake_result = runtime.ui.output_ui_mut(output)?.painter_mut().paint(
        renderer,
        &mut cache.idle_atlas_texture,
        spec.atlas_pixel_size(),
        paint.pixels_per_point,
        &paint.primitives,
        &mut paint.textures_delta,
    );
    match bake_result {
        Ok(()) => {
            cache.mark_idle_atlas_baked();
            runtime.ui.put_virtual_pad(output, cache);
            Some(())
        }
        Err(error) => {
            tracing::warn!(%error, "failed to bake virtual pad idle atlas");
            runtime.ui.put_virtual_pad(output, cache);
            None
        }
    }
}

fn ensure_touchpad_baked(
    state: &mut Nekoland,
    output: Entity,
    spec: nekoland_ui::TouchpadAtlasSpec,
    theme: nekoland_ui::Theme,
    idle: bool,
) -> Option<()> {
    let key = nekoland_ui::TouchpadKey::new(spec);
    let needs_bake = state.ui.virtual_pad(output).is_none_or(|cache| {
        if idle {
            cache.touchpad_idle_needs_bake()
        } else {
            cache.touchpad_needs_bake(key)
        }
    });
    if !needs_bake {
        return Some(());
    }
    let now = state.clock_now();
    let Nekoland {
        backend, runtime, ..
    } = state;
    let renderer = backend.renderer();
    if runtime.ui.output_ui(output).is_none() {
        let painter = UiPainter::new(renderer).ok()?;
        let mut ui = OutputUi::new(painter, runtime.ui.text_cache_limit_mb());
        ui.set_fonts(runtime.ui.fonts.clone());
        runtime.ui.insert_output_ui(output, ui);
    }
    let ui_output = runtime.ui.output_ui_mut(output)?;
    ui_output.set_time(now);
    let mut paint = ui_output.virtual_pad_touchpad_atlas(output, spec, theme, idle);
    let mut cache = runtime
        .ui
        .take_virtual_pad(output)
        .unwrap_or_else(VirtualPadOutputRenderState::default);
    let target = if idle {
        &mut cache.touchpad_idle_texture
    } else {
        &mut cache.touchpad_texture
    };
    let bake_result = runtime.ui.output_ui_mut(output)?.painter_mut().paint(
        renderer,
        target,
        spec.pixel_size(),
        paint.pixels_per_point,
        &paint.primitives,
        &mut paint.textures_delta,
    );
    match bake_result {
        Ok(()) => {
            if idle {
                cache.mark_touchpad_idle_baked();
            } else {
                cache.mark_touchpad_baked(key);
            }
            runtime.ui.put_virtual_pad(output, cache);
            Some(())
        }
        Err(error) => {
            tracing::warn!(%error, "failed to bake virtual pad touchpad atlas");
            runtime.ui.put_virtual_pad(output, cache);
            None
        }
    }
}

pub(crate) fn inject_event(state: &mut Nekoland, output: Entity, event: VirtualPadEvent) {
    match event {
        VirtualPadEvent::PointerMotion { dx, dy } => {
            pointer_motion_from_touchpad(state, output, dx, dy);
        }
        VirtualPadEvent::PointerButton { button, pressed } => {
            inject_button(state, output, button, pressed);
        }
        VirtualPadEvent::PointerAxis { dx, dy } => inject_axis(state, output, dx, dy),
        VirtualPadEvent::Key { keycode, pressed } => inject_key(state, keycode, pressed),
    }
}

fn inject_button(state: &mut Nekoland, output: Entity, button: u32, pressed: bool) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    state.pointer_visible = true;
    state.pointer_output = Some(output);
    let action = if pressed {
        nekoland_ipc::ButtonAction::Press
    } else {
        nekoland_ipc::ButtonAction::Release
    };
    let named = match button {
        0x110 => Some("left"),
        0x111 => Some("right"),
        0x112 => Some("middle"),
        _ => None,
    };
    if let Some(name) = named {
        let _ = super::input::inject_pointer_button(state, &pointer, output, name, action);
        return;
    }
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let serial = Serial::from(state.next_serial);
    state.next_serial = state.next_serial.saturating_add(1);
    state.last_input_serial = Some(serial);
    pointer.button(
        state,
        &ButtonEvent {
            serial,
            time,
            button,
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
        },
    );
    pointer.frame(state);
}

fn inject_axis(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    state.pointer_visible = true;
    state.pointer_output = Some(output);
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let frame = AxisFrame::new(time)
        .source(AxisSource::Finger)
        .value(Axis::Horizontal, dx)
        .value(Axis::Vertical, dy);
    pointer.axis(state, frame);
    pointer.frame(state);
}

fn inject_key(state: &mut Nekoland, keycode: u32, pressed: bool) {
    let Some(keyboard) = state.seat.get_keyboard() else {
        return;
    };
    let time = InputTime::from_millis(millis_u32(state.clock_now()));
    let serial = Serial::from(state.next_serial);
    state.next_serial = state.next_serial.saturating_add(1);
    state.last_input_serial = Some(serial);
    let key_state = if pressed {
        KeyState::Pressed
    } else {
        KeyState::Released
    };
    let xkb_code = Keycode::new(keycode.saturating_add(8));
    keyboard.input(
        state,
        xkb_code,
        key_state,
        serial,
        time,
        |state, modifiers, keysym| {
            if handle_key_binding(state, modifiers, &keysym, key_state) {
                FilterResult::Intercept(())
            } else {
                FilterResult::Forward
            }
        },
    );
}
