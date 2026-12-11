//! Common paint/action/timer loop for compositor-drawn egui surfaces.

use super::*;
use nekoland_shell::UiAction;
use std::hash::{Hash, Hasher};

/// One key for all surface view hashes. Bridges only contribute the parts of
/// their snapshot that affect painting; this helper owns the single
/// `DefaultHasher` so no bridge can drift into its own convention (E-15).
pub(super) fn surface_hash(parts: impl Hash) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

/// Hash the parts of a `UiConfig` that change what egui draws, including the
/// selected font names because they affect text metrics even before the loader
/// finishes swapping the asset bytes.
#[derive(Hash)]
pub(super) struct UiStyleKey<'a> {
    pub(super) font: &'a str,
    pub(super) font_cjk: &'a str,
    pub(super) theme: nekoland_shell::config::Theme,
    pub(super) size: nekoland_shell::config::UiSize,
    pub(super) accent: &'a str,
    pub(super) wallpaper: &'a std::path::Path,
    pub(super) wallpaper_color: &'a str,
}

impl<'a> UiStyleKey<'a> {
    pub(super) fn new(config: &'a nekoland_shell::config::UiConfig) -> Self {
        Self {
            font: &config.font,
            font_cjk: &config.font_cjk,
            theme: config.theme,
            size: config.size,
            accent: &config.accent,
            wallpaper: &config.wallpaper,
            wallpaper_color: &config.wallpaper_color,
        }
    }
}

pub(super) struct SurfaceViewKey<'a, T: Hash> {
    pub(super) view: &'a T,
    pub(super) scale_bits: u64,
    pub(super) dark_bar: bool,
    pub(super) style: UiStyleKey<'a>,
}

impl<T: Hash> Hash for SurfaceViewKey<'_, T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.view.hash(state);
        self.scale_bits.hash(state);
        self.dark_bar.hash(state);
        self.style.hash(state);
    }
}

pub(super) struct SurfacePaint<'a> {
    pub(super) output: Entity,
    pub(super) entity: Entity,
    pub(super) key: crate::ui_runtime::SurfaceKey,
    pub(super) constraint: egui::Vec2,
    pub(super) density: nekoland_shell::ui::Density,
    pub(super) theme: nekoland_ui::Theme,
    pub(super) scale: f64,
    pub(super) hash: u64,
    pub(super) label: &'a str,
}

pub(super) struct SurfacePaintResult {
    pub(super) content: egui::Rect,
    pub(super) actions: Vec<UiAction>,
}

pub(super) fn surface_needs_paint(entity: Entity, hash: u64, state: &Nekoland) -> bool {
    state.ui.surface(entity).is_some_and(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    })
}

pub(super) fn paint_surface(
    state: &mut Nekoland,
    paint: SurfacePaint<'_>,
    draw: impl FnMut(&mut egui::Ui, &mut nekoland_ui::IconCache, &mut nekoland_ui::UiOutput),
) -> Option<SurfacePaintResult> {
    if !surface_needs_paint(paint.entity, paint.hash, state) {
        return None;
    }
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let mut events = state
        .ui
        .surface_mut(paint.entity)
        .map(|surface| std::mem::take(surface.events_mut()))
        .unwrap_or_default();
    let (mut layout, ui_out) = {
        let ui = state.ui.output_ui_mut(paint.output)?;
        ui.set_theme(paint.theme, paint.density);
        ui.set_time(now);
        ui.run_surface(
            paint.key,
            paint.constraint,
            paint.density,
            paint.theme,
            paint.scale as f32,
            &mut events,
            draw,
        )
    };
    let content = ui_out.content_rect;
    let repaint_delay = layout.repaint_delay;
    let actions = ui_out.actions.clone();
    {
        let Nekoland {
            backend, runtime, ..
        } = state;
        let paint_us = match runtime.ui.paint_surface(
            backend.renderer(),
            paint.entity,
            layout.pixels,
            layout.pixels_per_point,
            &layout.primitives,
            &mut layout.textures_delta,
        ) {
            Ok(paint_us) => paint_us,
            Err(error) => {
                tracing::warn!(%error, "{} render failed", paint.label);
                if let Some(surface) = runtime.ui.surface_mut(paint.entity) {
                    surface.rendered.dirty = true;
                }
                return None;
            }
        };
        let surface = runtime.ui.surface_mut(paint.entity)?;
        surface.record_paint_result(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(paint.hash);
        surface.rendered.widgets = layout.widgets;
        surface.rendered.slots = ui_out.slots.clone();
    }
    for action in &actions {
        state
            .ui
            .push_action(paint.output, paint.entity, action.clone());
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(paint.entity);
    if repaint_delay.is_zero() {
        state.ui.request_animation_redraw(paint.entity);
    } else if repaint_delay != std::time::Duration::MAX {
        state.arm_timer_after(key, repaint_delay);
    } else {
        state.timers.disarm(&key);
    }
    Some(SurfacePaintResult { content, actions })
}

pub(super) fn paint_launchpad_surface(
    state: &mut Nekoland,
    paint: SurfacePaint<'_>,
    view: &nekoland_ui::LaunchpadState,
) -> Option<()> {
    let mut drag = state
        .ui
        .surface_mut(paint.entity)
        .map(|surface| std::mem::take(surface.launchpad_drag()))
        .unwrap_or_default();
    let density = paint.density;
    let theme = paint.theme;
    let entity = paint.entity;
    let _content = paint_surface_inner(state, paint, |ui, _icons, out| {
        nekoland_ui::paint_launchpad(ui, view, density, theme, &mut drag, out);
    })?;
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.launchpad_drag = drag;
    }
    Some(())
}

fn paint_surface_inner(
    state: &mut Nekoland,
    paint: SurfacePaint<'_>,
    mut draw: impl FnMut(&mut egui::Ui, &mut nekoland_ui::IconCache, &mut nekoland_ui::UiOutput),
) -> Option<egui::Rect> {
    if !surface_needs_paint(paint.entity, paint.hash, state) {
        return None;
    }
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let mut events = state
        .ui
        .surface_mut(paint.entity)
        .map(|surface| std::mem::take(surface.events_mut()))
        .unwrap_or_default();
    let (mut layout, ui_out) = {
        let ui = state.ui.output_ui_mut(paint.output)?;
        ui.set_theme(paint.theme, paint.density);
        ui.set_time(now);
        ui.run_surface(
            paint.key,
            paint.constraint,
            paint.density,
            paint.theme,
            paint.scale as f32,
            &mut events,
            &mut draw,
        )
    };
    let actions = ui_out.actions.clone();
    let content = ui_out.content_rect;
    let repaint_delay = layout.repaint_delay;
    {
        let Nekoland {
            backend, runtime, ..
        } = state;
        let paint_us = match runtime.ui.paint_surface(
            backend.renderer(),
            paint.entity,
            layout.pixels,
            layout.pixels_per_point,
            &layout.primitives,
            &mut layout.textures_delta,
        ) {
            Ok(paint_us) => paint_us,
            Err(error) => {
                tracing::warn!(%error, "{} render failed", paint.label);
                if let Some(surface) = runtime.ui.surface_mut(paint.entity) {
                    surface.rendered.dirty = true;
                }
                return None;
            }
        };
        let surface = runtime.ui.surface_mut(paint.entity)?;
        surface.record_paint_result(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(paint.hash);
        surface.rendered.view_scale = Some(paint.scale.to_bits());
        surface.rendered.widgets = layout.widgets;
        surface.rendered.slots = ui_out.slots.clone();
    }
    for action in &actions {
        state
            .ui
            .push_action(paint.output, paint.entity, action.clone());
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(paint.entity);
    if repaint_delay.is_zero() {
        state.ui.request_redraw(paint.entity);
    } else if repaint_delay != std::time::Duration::MAX {
        state.arm_timer_after(key, repaint_delay);
    } else {
        state.timers.disarm(&key);
    }
    Some(content)
}
