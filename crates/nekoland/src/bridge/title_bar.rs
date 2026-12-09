use super::*;
use nekoland_ui::TitleBarView;
use std::hash::{Hash, Hasher};

pub(super) struct TitleBarFrame {
    pub(super) window: Entity,
    pub(super) element: TextureRenderElement<GlesTexture>,
    pub(super) icon: Option<TitleBarIcon>,
}

pub(super) struct TitleBarIcon {
    pub(super) path: Option<PathBuf>,
    pub(super) rect: ShellRect,
}

struct TitleBarInput {
    view: TitleBarView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_title_bars(
    state: &mut Nekoland,
    output: Entity,
    visible_windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
    display_size: ShellSize,
    scale: f64,
) -> Vec<TitleBarFrame> {
    if !state.ui.fonts_loaded || visible_windows.is_empty() {
        return Vec::new();
    }
    let world = state.shell.world();
    let visible: HashSet<Entity> = visible_windows
        .iter()
        .filter(|(window, handle, rect, offset, visual)| {
            window_intersects_output(
                world,
                *window,
                handle,
                *rect,
                *offset,
                *visual,
                display_size,
            )
        })
        .map(|(window, ..)| *window)
        .collect();
    if visible.is_empty() {
        return Vec::new();
    }
    let (config, density) = title_bar_style(state, output);
    let theme = nekoland_ui::Theme::resolve(&config, true);
    let surfaces = title_bar_surfaces(state, output, &visible);
    let mut frames = Vec::new();
    for (surface_entity, window, rect) in surfaces {
        push_title_bar_frame(
            state,
            output,
            scale,
            density,
            &config,
            theme,
            (surface_entity, window, rect),
            &mut frames,
        );
    }
    frames
}

fn title_bar_style(
    state: &Nekoland,
    output: Entity,
) -> (nekoland_shell::config::Config, nekoland_shell::ui::Density) {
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
    let density = nekoland_shell::ui::Density::resolve(&config, touchscreen, false);
    (config, density)
}

fn title_bar_surfaces(
    state: &Nekoland,
    output: Entity,
    visible: &HashSet<Entity>,
) -> Vec<(Entity, Entity, ShellRect)> {
    state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .map(|mut query| {
            query
                .iter(state.shell.world())
                .filter_map(|(entity, surface)| {
                    if surface.output != output {
                        return None;
                    }
                    let nekoland_shell::ui::SurfaceKind::TitleBar(window) = surface.kind else {
                        return None;
                    };
                    visible
                        .contains(&window)
                        .then_some((entity, window, surface.rect))
                })
                .collect()
        })
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn push_title_bar_frame(
    state: &mut Nekoland,
    output: Entity,
    scale: f64,
    density: nekoland_shell::ui::Density,
    config: &nekoland_shell::config::Config,
    theme: nekoland_ui::Theme,
    surface: (Entity, Entity, ShellRect),
    frames: &mut Vec<TitleBarFrame>,
) {
    let (surface_entity, window, rect) = surface;
    let Ok(Some(entity)) = ({
        let Nekoland {
            shell,
            backend,
            runtime,
            ..
        } = state;
        runtime.ui.ensure_surface(
            shell.world(),
            backend.renderer(),
            output,
            nekoland_shell::ui::SurfaceKind::TitleBar(window),
        )
    }) else {
        return;
    };
    if entity != surface_entity {
        tracing::debug!("title bar surface entity changed while initializing");
    }
    let (title, icon_name, focused, maximized) = {
        let world = state.shell.world();
        let info = world.get::<AppInfo>(window);
        let states = world.get::<TargetStates>(window);
        (
            info.map(|info| {
                if info.title.is_empty() {
                    info.app_id.clone()
                } else {
                    info.title.clone()
                }
            })
            .unwrap_or_default(),
            info.and_then(|info| info.icon.clone()),
            states.is_some_and(|states| states.activated),
            states.is_some_and(|states| states.maximized),
        )
    };
    let icon_path = super::icon::window_icon_path(state, window);
    let icon = icon_name.or_else(|| icon_path.as_ref().map(|path| path.display().to_string()));
    let window_icon_present = state.handles.window_icons.contains_key(&window);
    let view = TitleBarView {
        window,
        width: rect.width as f32,
        height: rect.height as f32,
        title,
        icon: icon.or_else(|| window_icon_present.then(|| "window".to_owned())),
        icon_path,
        focused,
        maximized,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    config.ui.theme.hash(&mut hasher);
    config.ui.size.hash(&mut hasher);
    config.ui.accent.hash(&mut hasher);
    let input = TitleBarInput {
        view,
        hash: hasher.finish(),
        density,
        scale,
        theme,
    };
    refresh_title_bar(state, output, entity, &input);
    if let Some(element) = title_bar_element(state, entity, window) {
        let icon = (input.view.icon_path.is_some() || window_icon_present).then(|| TitleBarIcon {
            path: input.view.icon_path.clone(),
            rect: nekoland_shell::ui::title_bar_icon_rect(rect.height as f32),
        });
        frames.push(TitleBarFrame {
            window,
            element,
            icon,
        });
    }
}

fn refresh_title_bar(state: &mut Nekoland, output: Entity, entity: Entity, input: &TitleBarInput) {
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
        kind: nekoland_shell::ui::SurfaceKind::TitleBar(input.view.window),
    };
    let (mut layout, actions) = ui_output.title_bar(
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
                tracing::warn!(%error, "title bar render failed");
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

fn title_bar_element(
    state: &mut Nekoland,
    entity: Entity,
    window: Entity,
) -> Option<TextureRenderElement<GlesTexture>> {
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let alpha = state
        .shell
        .world()
        .get::<Visual>(window)
        .map(|visual| visual.alpha.clamp(0.0, 1.0) as f32)
        .unwrap_or(1.0);
    // Title bars are rastered at the output scale; the inner element must use
    // the physical texture size as its logical size so the whole texture is
    // sampled. `Title` then relocates and applies the window's visual scale.
    Some(super::ui_texture::ui_texture_inner(
        surface.element_id.clone(),
        state.backend.renderer_ref().context_id(),
        texture,
        Point::<i32, Physical>::from((0, 0)),
        Transform::Flipped180,
        alpha,
    ))
}
