//! Dual-layer SDF + pre-baked atlas rendering and Seat input injection for Virtual Pad.

use bevy_ecs::prelude::Entity;
use nekoland_shell::{
    ShellConfig,
    components::{InputDevices, OutputMode},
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
        pointer::{AxisFrame, ButtonEvent, RelativeMotionEvent},
    },
    utils::{Logical, Physical, Point, Serial, Transform},
};

use super::{NekoElement, focus_under, handle_key_binding, millis_u32};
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
    let config = state
        .shell
        .world()
        .get_resource::<ShellConfig>()
        .map(|cfg| cfg.0.clone())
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
    let bar_h = f64::from(UiMetrics::of(Density::resolve(&config, touchscreen, false)).bar_height);
    let visuals = pad.visuals(display_size, bar_h, state.clock_now());
    let pad_size_dp = pad.config.pad_size;
    activate_virtual_pad_cursor(state, output, display_size);

    let (theme, dark_bar) = resolve_theme(state, &config);
    let spec = nekoland_ui::VirtualPadAtlasSpec::new(pad_size_dp, scale as f32);
    let atlas_key = AtlasKey {
        pad_px: spec.cell_px,
        scale_bits: (scale as f32).to_bits(),
        theme: config.ui.theme,
        dark_bar,
        accent: config.ui.accent.clone(),
        font: config.ui.font.clone(),
        font_cjk: config.ui.font_cjk.clone(),
    };
    ensure_atlas_baked(state, output, spec, theme, atlas_key)?;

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
    let mut elements = Vec::with_capacity(8);

    for slot in PadSlot::ALL {
        let idx = slot.index();
        let visual = visuals[idx];
        let location = Point::<i32, Physical>::from((
            (visual.rect.x * scale).round() as i32,
            (visual.rect.y * scale).round() as i32,
        ));
        if !visual.is_idle() {
            let shader = cache.shader_element(idx, &program, &visual, scale, base_rgb, accent_rgb);
            elements.push(NekoElement::Shader(RelocateRenderElement::from_element(
                shader,
                location,
                Relocate::Absolute,
            )));
        }

        let text_alpha = (visual.alpha + 0.42).clamp(0.55, 1.0);
        let (texture, atlas_gen) = if visual.is_idle() {
            (idle_atlas_tex.clone(), cache.idle_atlas_gen)
        } else {
            (atlas_tex.clone(), cache.atlas_gen)
        };
        let src_rect = nekoland_ui::atlas_cell_src_rect(visual.atlas_cell, spec.cell_px);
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

    Some(VirtualPadFrame { elements })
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

fn resolve_theme(state: &Nekoland, config: &nekoland_config::Config) -> (nekoland_ui::Theme, bool) {
    let color = nekoland_ui::parse_hex_color(&config.ui.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&config.ui.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    (nekoland_ui::Theme::resolve(config, dark_bar), dark_bar)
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

pub(crate) fn inject_event(state: &mut Nekoland, output: Entity, event: VirtualPadEvent) {
    match event {
        VirtualPadEvent::PointerMotion { dx, dy } => inject_motion(state, output, dx, dy),
        VirtualPadEvent::PointerButton { button, pressed } => {
            inject_button(state, output, button, pressed);
        }
        VirtualPadEvent::PointerAxis { dx, dy } => inject_axis(state, output, dx, dy),
        VirtualPadEvent::Key { keycode, pressed } => inject_key(state, keycode, pressed),
    }
}

fn inject_motion(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    let Some(pointer) = state.seat.get_pointer() else {
        return;
    };
    let screen = state
        .shell
        .world()
        .get::<OutputMode>(output)
        .map(|mode| mode.logical_size())
        .unwrap_or_else(|| ShellSize::new(1280.0, 800.0));
    if state.pointer_output.is_none() && state.pointer_location == ShellPoint::ZERO {
        state.pointer_location = ShellPoint::new(screen.width * 0.5, screen.height * 0.5);
    }
    state.pointer_visible = true;
    let next_x = (state.pointer_location.x + dx).clamp(0.0, (screen.width - 1.0).max(0.0));
    let next_y = (state.pointer_location.y + dy).clamp(0.0, (screen.height - 1.0).max(0.0));
    let point = ShellPoint::new(next_x, next_y);
    let owner = state
        .pointer_owner_down
        .unwrap_or_else(|| state.shell.pointer_owner(output, point));
    let client = matches!(owner, nekoland_shell::TouchOwner::Client);
    let focus = if client {
        super::input::pointer_motion_without_frame(state, &pointer, output, point);
        focus_under(state, output, next_x, next_y)
    } else {
        super::input::inject_pointer_motion(state, &pointer, output, next_x, next_y);
        None
    };
    if focus.is_some() {
        let time = InputTime::from_millis(millis_u32(state.clock_now()));
        pointer.relative_motion(
            state,
            focus,
            &RelativeMotionEvent {
                delta: Point::<f64, Logical>::from((dx, dy)),
                delta_unaccel: Point::<f64, Logical>::from((dx, dy)),
                time,
            },
        );
        pointer.frame(state);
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
