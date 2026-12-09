use super::*;
use nekoland_ui::LaunchpadState;
use std::hash::{Hash, Hasher};

pub(super) struct LaunchpadFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct LaunchpadInput {
    view: LaunchpadState,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

#[derive(Hash)]
struct LaunchpadRenderKey<'a> {
    width_bits: u64,
    height_bits: u64,
    density: nekoland_shell::ui::Density,
    apps_revision: u64,
    query: &'a str,
    page: u32,
    context_app: &'a Option<String>,
    focus_search: bool,
    scale_bits: u64,
    theme: nekoland_shell::config::Theme,
    size: nekoland_shell::config::UiSize,
    accent: &'a str,
    font: &'a str,
    font_cjk: &'a str,
    wallpaper: &'a std::path::Path,
    wallpaper_color: &'a str,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_launchpad(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<LaunchpadFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let launchpad_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::apps::Launchpad>()
        .is_some_and(|launchpad| launchpad.open || launchpad.progress() > 0.0);
    if !launchpad_visible {
        return None;
    }
    let width = display_size.width as f32;
    let height = display_size.height as f32;
    let (hash, density) = {
        let world = state.shell.world();
        let launchpad = world.get_resource::<nekoland_shell::apps::Launchpad>()?;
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
        let density = nekoland_shell::ui::Density::resolve_popup_size(
            ui.size,
            launchpad.opened_by == nekoland_shell::ui::InputKind::Touch,
        );
        let apps_revision = world
            .get_resource::<nekoland_shell::apps::AppList>()
            .map_or(0, |list| list.revision);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        LaunchpadRenderKey {
            width_bits: (width as f64).to_bits(),
            height_bits: (height as f64).to_bits(),
            density,
            apps_revision,
            query: &launchpad.query,
            page: launchpad.page,
            context_app: &launchpad.context_app,
            focus_search: launchpad.search_focus,
            scale_bits: scale.to_bits(),
            theme: ui.theme,
            size: ui.size,
            accent: &ui.accent,
            font: &ui.font,
            font_cjk: &ui.font_cjk,
            wallpaper: &ui.wallpaper,
            wallpaper_color: &ui.wallpaper_color,
        }
        .hash(&mut hasher);
        (hasher.finish(), density)
    };
    let entity = ensure_launchpad_surface(state, output, display_size)?;
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    let input = if needs_ui {
        let world = state.shell.world();
        let launchpad = world
            .get_resource::<nekoland_shell::apps::Launchpad>()
            .cloned()
            .unwrap_or_default();
        let app_list = world.get_resource::<nekoland_shell::apps::AppList>();
        let apps = app_list.map_or_else(Vec::new, |list| list.entries.clone());
        let apps_revision = app_list.map_or(0, |list| list.revision);
        let ui = world
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.ui.clone())
            .unwrap_or_default();
        let view = LaunchpadState {
            width,
            height,
            density,
            apps,
            apps_revision,
            query: launchpad.query,
            page: launchpad.page,
            context_app: launchpad.context_app,
            focus_search: launchpad.search_focus,
        };
        let theme = nekoland_ui::Theme::resolve_ui(&ui, true);
        Some(LaunchpadInput {
            view,
            hash,
            density,
            scale,
            theme,
        })
    } else {
        None
    };
    if let Some(input) = &input {
        refresh_launchpad(state, output, entity, input);
    }
    let mut elements = launchpad_icons(state, entity, scale);
    elements.extend(
        launchpad_elements(state, entity, scale)
            .map(|frame| frame.elements)
            .unwrap_or_default(),
    );
    Some(LaunchpadFrame { elements })
}

fn ensure_launchpad_surface(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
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
            nekoland_shell::ui::SurfaceKind::Launchpad,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize launchpad");
                return None;
            }
        }
    };
    let rect = ShellRect::new(0.0, 0.0, display_size.width, display_size.height);
    crate::bridge::set_ui_rect(state, entity, rect);
    Some(entity)
}

fn refresh_launchpad(state: &mut Nekoland, output: Entity, entity: Entity, input: &LaunchpadInput) {
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let dirty = state.ui.surface(entity).is_some_and(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(input.hash)
    });
    if !dirty {
        return;
    }
    let (mut events, mut drag) = state
        .ui
        .surface_mut(entity)
        .map(|surface| {
            (
                std::mem::take(surface.events_mut()),
                std::mem::take(surface.launchpad_drag()),
            )
        })
        .unwrap_or_default();
    let Some(ui_output) = state.ui.output_ui_mut(output) else {
        return;
    };
    ui_output.set_theme(input.theme, input.density);
    ui_output.set_time(now);
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Launchpad,
    };
    let (mut layout, actions) = ui_output.launchpad(
        key,
        &input.view,
        input.density,
        input.theme,
        input.scale as f32,
        &mut drag,
        &mut events,
    );
    let drag = drag;
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.launchpad_drag = drag;
    }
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
                tracing::warn!(%error, "launchpad render failed");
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
        surface.rendered.view_scale = Some(input.scale.to_bits());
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

fn launchpad_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<LaunchpadFrame> {
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = super::render::ui_surface_presentation(state, entity).unwrap_or_default();
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        state.backend.renderer_ref().context_id(),
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0).max(0.001),
        Transform::Flipped180,
    );
    Some(LaunchpadFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}

fn launchpad_icons(state: &mut Nekoland, entity: Entity, scale: f64) -> Vec<NekoElement> {
    let Some(surface) = state.ui.surface(entity) else {
        return Vec::new();
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let origin = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let world = state.shell.world();
    let app_list = world.get_resource::<nekoland_shell::apps::AppList>();
    let visible: Vec<_> = surface
        .rendered
        .widgets
        .iter()
        .filter_map(|widget| match &widget.action {
            nekoland_shell::UiAction::LaunchApp(id) => app_list
                .and_then(|list| list.entry(id))
                .filter(|app| !app.hidden)
                .map(|app| {
                    (
                        app.id.clone(),
                        app.icon_path.clone(),
                        widget.icon_rect.unwrap_or(widget.rect),
                    )
                }),
            _ => None,
        })
        .collect();
    let mut elements = Vec::new();
    for (id, path, rect) in visible {
        let composite_scale = f64::from(composite.scale.0).max(1e-4);
        let target_size = ShellSize::new(f64::from(rect.width()), f64::from(rect.height()));
        let dest = ShellRect::new(
            origin.x + f64::from(rect.min.x) * composite_scale,
            origin.y + f64::from(rect.min.y) * composite_scale,
            target_size.width * composite_scale,
            target_size.height * composite_scale,
        );
        let Some(path) = path else {
            continue;
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        id.hash(&mut hasher);
        let slot = crate::ui_runtime::InstanceSlot::LaunchpadIcon(hasher.finish());
        if let Some(element) = super::icon_element(
            state,
            &path,
            target_size,
            dest,
            scale,
            composite.opacity.0,
            Some((entity, slot)),
        ) {
            elements.push(element);
        }
    }
    elements
}
