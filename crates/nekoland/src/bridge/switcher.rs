use super::*;
use nekoland_ui::{SwitcherEntry, SwitcherView};
use std::hash::{Hash, Hasher};

pub(super) struct SwitcherFrame {
    pub(super) elements: Vec<NekoElement>,
}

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
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.clone())
        .unwrap_or_default();
    let stage = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.clone())?;
    let entries: Vec<SwitcherEntry> = stage
        .recents
        .iter()
        .flat_map(|item| item.windows())
        .map(|window| {
            let info = state
                .shell
                .world()
                .get::<AppInfo>(window)
                .cloned()
                .unwrap_or_default();
            SwitcherEntry {
                window,
                title: if info.title.is_empty() {
                    info.app_id.clone()
                } else {
                    info.title
                },
                app_id: info.app_id,
            }
        })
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
    let view = SwitcherView {
        width: surface.rect.width as f32,
        height: surface.rect.height as f32,
        density: surface.density,
        selected: switcher.selected,
        entries,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    let theme = nekoland_ui::Theme::resolve(&config, true);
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
    refresh_switcher(state, output, entity, &view, theme, hash, scale);
    switcher_elements(state, entity, scale)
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
        surface.record_paint(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(hash);
        surface.rendered.widgets = layout.widgets;
    }
    for action in actions {
        state.ui.push_action(output, action);
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(entity);
    if repaint_delay.is_zero() {
        state.queue_redraw(output);
    } else if repaint_delay != std::time::Duration::MAX {
        state.shell.arm_timer(key, repaint_delay);
    } else {
        state.shell.timer_mut().disarm(&key);
    }
}

fn switcher_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<SwitcherFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let rect = surface.rect;
    let logical_size = Size::<i32, Logical>::from((
        rect.width.round().max(1.0) as i32,
        rect.height.round().max(1.0) as i32,
    ));
    Some(SwitcherFrame {
        elements: vec![NekoElement::Texture(
            TextureRenderElement::from_static_texture(
                surface.element_id.clone(),
                context_id,
                Point::<f64, Physical>::from(((rect.x * scale).round(), (rect.y * scale).round())),
                texture,
                1,
                Transform::Flipped180,
                None,
                None,
                Some(logical_size),
                None,
                smithay::backend::renderer::element::Kind::Unspecified,
            ),
        )],
    })
}
