use super::*;
use nekoland_ui::TitleBarView;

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
    window_visible: &[bool],
    display_size: ShellSize,
    scale: f64,
) -> Vec<TitleBarFrame> {
    if !state.ui.fonts_loaded || visible_windows.is_empty() {
        return Vec::new();
    }
    let _ = display_size;
    let visible: HashSet<Entity> = visible_windows
        .iter()
        .zip(window_visible)
        .filter(|(_, visible)| **visible)
        .map(|((window, ..), _)| *window)
        .collect();
    if visible.is_empty() {
        return Vec::new();
    }
    let (ui, density) = title_bar_style(state, output);
    let theme = nekoland_ui::Theme::resolve_ui(&ui, true);
    let surfaces = title_bar_surfaces(state, output, &visible);
    let mut frames = Vec::new();
    for (surface_entity, window, rect) in surfaces {
        push_title_bar_frame(
            state,
            output,
            scale,
            density,
            &ui,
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
) -> (
    nekoland_shell::config::UiConfig,
    nekoland_shell::ui::Density,
) {
    let config = state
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
    let density = nekoland_shell::ui::Density::resolve_size(config.size, touchscreen);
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
    config: &nekoland_shell::config::UiConfig,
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
    // 07 §3.2: the title bar's top corners share the window radius (07 §3.4).
    let corner_radius = nekoland_shell::policy::window_corner_radius(state.shell.world(), window);
    let view = TitleBarView {
        window,
        width: nekoland_ui::HashF32(rect.width as f32),
        height: nekoland_ui::HashF32(rect.height as f32),
        title,
        icon: icon.or_else(|| window_icon_present.then(|| "window".to_owned())),
        icon_path,
        focused,
        maximized,
        corner_radius,
    };
    let hash = super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &view,
        scale_bits: scale.to_bits(),
        dark_bar: true,
        style: super::ui_pipeline::UiStyleKey::new(config),
    });
    let input = TitleBarInput {
        view,
        hash,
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
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::TitleBar(input.view.window),
    };
    let _ = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: input.view.size(input.density),
            density: input.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "title bar",
        },
        |ui, _icons, out| {
            nekoland_ui::paint_title_bar(ui, &input.view, input.density, input.theme, out);
        },
    );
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
