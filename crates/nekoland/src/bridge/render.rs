use super::title_bar::TitleBarFrame;
use super::*;
use smithay::{backend::renderer::element::Kind, desktop::PopupManager};

pub(crate) fn render_output(
    state: &mut Nekoland,
    entity: Entity,
    only_if_needed: Option<bool>,
) -> anyhow::Result<()> {
    render_output_inner(state, entity, only_if_needed).map(|_| ())
}

pub(crate) fn capture_rotation_frame(state: &mut Nekoland, entity: Entity) -> anyhow::Result<bool> {
    if !state.runtime.rotation_animation.capture_pending(entity) {
        return Ok(state.runtime.rotation_animation.has_snapshot(entity));
    }
    state.runtime.rotation_animation.mark_capturing(entity);
    let result = render_output_inner(state, entity, Some(true));
    state.runtime.rotation_animation.unmark_capturing(entity);
    let Some(name) = state
        .shell
        .world()
        .get::<OutputInfo>(entity)
        .map(|info| info.name.clone())
    else {
        return result.map(|_| false);
    };
    if let Some(texture) = state.backend.output_texture(&name) {
        state
            .runtime
            .rotation_animation
            .complete_capture(entity, texture, state.clock_now());
    }
    if !state.runtime.rotation_animation.has_snapshot(entity) {
        state.runtime.rotation_animation.cancel_capture(entity);
    }
    result?;
    Ok(state.runtime.rotation_animation.has_snapshot(entity))
}

fn output_capture_needed(state: &Nekoland, output: &str) -> bool {
    if state
        .backend
        .tty()
        .is_some_and(|tty| tty.capture_requests.contains(output))
    {
        return true;
    }
    state.session.capture_sessions.iter().any(|session| {
        crate::protocols::capture_source_output_name(&session.source()).as_deref() == Some(output)
    })
}

fn rotation_capture_needed(state: &Nekoland, output: Entity) -> bool {
    state.runtime.rotation_animation.is_capturing(output)
}

struct FrameVisuals {
    output: Entity,
    windows: Vec<(Entity, Window, ShellRect, ShellPoint, Visual)>,
    /// Whether each `windows` entry intersects this output. Computed once
    /// per frame and reused by title bars, grips and scene rendering (13
    /// R-PERF-10).
    window_visible: Vec<bool>,
    layers: Vec<(LayerShellLayer, LayerSurface, Point<i32, Physical>)>,
    lock_surface: Option<smithay::wayland::session_lock::LockSurface>,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
    has_modal: bool,
    /// Which full-screen overlay owns the blur layer, if any. The blur
    /// wallpaper is opaque only while that overlay fully covers the output
    /// (13 R-PERF-3).
    overlay: Option<Overlay>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    Launchpad,
    WindowList,
}

struct PreparedFrame {
    output_name: String,
    capture_needed: bool,
    visuals: FrameVisuals,
    elements: Vec<NekoElement>,
    time: Duration,
    start: std::time::Instant,
    waiting_for_frame: bool,
    snapshot_animating: bool,
}

struct FrameSubmit {
    had_damage: bool,
    states: smithay::backend::renderer::element::RenderElementStates,
    refresh: Duration,
    frames_rendered: u64,
}

struct FrameDelivery<'a> {
    entity: Entity,
    output_name: &'a str,
    windows: &'a [(Entity, Window, ShellRect, ShellPoint, Visual)],
    states: &'a smithay::backend::renderer::element::RenderElementStates,
    had_damage: bool,
    time: Duration,
    refresh: Duration,
    frames_rendered: u64,
}

struct WindowContent<'a> {
    geometry: Rectangle<f64, Logical>,
    radius: [f32; 4],
    program: Option<&'a smithay::backend::renderer::gles::GlesTexProgram>,
}

#[derive(Clone, Copy)]
enum LayerGroup {
    Background,
    Top,
    Overlay,
}

#[allow(clippy::too_many_lines)]
fn build_frame_elements(
    state: &mut Nekoland,
    visuals: &FrameVisuals,
    title_bars: Vec<TitleBarFrame>,
    ui: UiLayers,
    elements: &mut Vec<NekoElement>,
) {
    let launchpad_opaque = visuals
        .overlay
        .is_some_and(|overlay| overlay == Overlay::Launchpad)
        && visuals
            .overlay
            .and_then(|overlay| overlay_opacity(state, visuals.output, overlay))
            .is_some_and(|opacity| opacity >= 1.0);
    if !visuals.locked {
        elements.extend(wallpaper_elements(
            state,
            visuals.display_size,
            visuals.scale,
        ));
        if !launchpad_opaque {
            push_layer_group(
                elements,
                state,
                &visuals.layers,
                visuals.scale,
                LayerGroup::Background,
            );
            push_scene_windows(elements, state, visuals, title_bars);
            push_snap_preview(elements, state, visuals);
        }
        if !ui.window_list.is_empty() {
            elements.extend(blurred_wallpaper_element(
                state,
                visuals,
                Overlay::WindowList,
            ));
            elements.extend(ui.window_list);
        }
        push_layer_group(
            elements,
            state,
            &visuals.layers,
            visuals.scale,
            LayerGroup::Top,
        );
        elements.extend(ui.top_bar);
        if !ui.launchpad.is_empty() {
            elements.extend(blurred_wallpaper_element(
                state,
                visuals,
                Overlay::Launchpad,
            ));
            elements.extend(ui.launchpad);
        }
        elements.extend(ui.virtual_pad);
    }
    elements.extend(ui.control_center);
    elements.extend(ui.notification_center);
    elements.extend(ui.banner);
    elements.extend(ui.power_dialog);
    elements.extend(ui.menu);
    elements.extend(ui.osd);
    elements.extend(ui.switcher);
    if visuals.locked {
        push_lock_surface(elements, state, visuals);
    }
    elements.extend(ui.osk);
    if !visuals.locked {
        push_ime_popups(elements, state, visuals);
        push_layer_group(
            elements,
            state,
            &visuals.layers,
            visuals.scale,
            LayerGroup::Overlay,
        );
    }
    if !visuals.locked {
        let program = state.runtime.rotation_animation.program.clone();
        if let Some(program) = program
            && let Some(element) = state.runtime.rotation_animation.frame(
                visuals.output,
                visuals.display_size,
                &program,
            )
        {
            elements.push(NekoElement::Rotation(element));
        }
    }
    elements.extend(cursor::cursor_elements(
        state,
        visuals.output,
        visuals.scale,
    ));
    elements.reverse();
}

/// 07 §3.1: the wallpaper fill mode and `wallpaper_color` are part of the
/// decoded texture identity, so a reload that changes either re-decodes.
fn wallpaper_variant(
    state: &Nekoland,
) -> (
    nekoland_config::WallpaperMode,
    [u8; 3],
    Option<crate::loader::ImageVariant>,
) {
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>();
    let mode = config.map_or(nekoland_config::WallpaperMode::Fill, |config| {
        config.0.ui.wallpaper_mode
    });
    let color = config
        .and_then(|config| nekoland_ui::parse_hex_color(&config.0.ui.wallpaper_color))
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let background = [color.r(), color.g(), color.b()];
    (
        mode,
        background,
        Some(crate::loader::ImageVariant { mode, background }),
    )
}

fn wallpaper_elements(
    state: &mut Nekoland,
    display_size: ShellSize,
    scale: f64,
) -> Vec<NekoElement> {
    let (mode, background, variant) = wallpaper_variant(state);
    let path = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .filter(|config| !config.0.ui.wallpaper.as_os_str().is_empty())
        .map(|config| config.0.ui.wallpaper.clone())
        .unwrap_or_else(|| std::path::PathBuf::from("builtin:wallpaper"));
    let width = (display_size.width * scale).ceil().max(1.0) as u32;
    let height = (display_size.height * scale).ceil().max(1.0) as u32;
    if state
        .ui
        .cache
        .request_image_with_variant(&path, width, height, variant)
    {
        crate::loader::request_wallpaper(state, &path, width, height, mode, background);
        return Vec::new();
    }
    let Some((texture, element_id)) =
        cached_image_texture_with_variant(state, &path, width, height, variant)
    else {
        return Vec::new();
    };
    vec![NekoElement::UiTexture(
        super::ui_texture::ui_opaque_surface_element(
            element_id,
            state.backend.renderer_ref().context_id(),
            texture,
            ShellRect::new(0.0, 0.0, display_size.width, display_size.height),
            scale,
            Transform::Normal,
        ),
    )]
}

fn blurred_wallpaper_element(
    state: &mut Nekoland,
    visuals: &FrameVisuals,
    overlay: Overlay,
) -> Vec<NekoElement> {
    let display_size = visuals.display_size;
    let scale = visuals.scale;
    let base = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .filter(|config| !config.0.ui.wallpaper.as_os_str().is_empty())
        .map(|config| config.0.ui.wallpaper.clone())
        .unwrap_or_else(|| std::path::PathBuf::from("builtin:wallpaper"));
    let path = std::path::PathBuf::from(format!("{}#blur", base.display()));
    let width = (display_size.width * scale).ceil().max(1.0) as u32;
    let height = (display_size.height * scale).ceil().max(1.0) as u32;
    let (mode, background, variant) = wallpaper_variant(state);
    if state
        .ui
        .cache
        .request_image_with_variant(&path, width, height, variant)
    {
        crate::loader::request_blurred_wallpaper(state, &base, width, height, mode, background);
        return Vec::new();
    }
    let Some((texture, element_id)) =
        cached_image_texture_with_variant(state, &path, width, height, variant)
    else {
        return Vec::new();
    };
    let dest = ShellRect::new(0.0, 0.0, display_size.width, display_size.height);
    let context_id = state.backend.renderer_ref().context_id();
    let opacity = overlay_opacity(state, visuals.output, overlay).unwrap_or(0.0);
    let element = if opacity >= 1.0 {
        super::ui_texture::ui_opaque_surface_element(
            element_id,
            context_id,
            texture,
            dest,
            scale,
            Transform::Normal,
        )
    } else {
        super::ui_texture::ui_surface_element(
            element_id,
            context_id,
            texture,
            dest,
            scale,
            opacity,
            Transform::Normal,
        )
    };
    vec![NekoElement::UiTexture(element)]
}

fn overlay_opacity(state: &Nekoland, output: Entity, overlay: Overlay) -> Option<f32> {
    use nekoland_shell::ui::{SurfaceKind, UiComposite};
    let world = state.shell.world();
    let entity = world
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .find(|(_, surface)| {
                    surface.output == output
                        && match overlay {
                            Overlay::Launchpad => surface.kind == SurfaceKind::Launchpad,
                            Overlay::WindowList => surface.kind == SurfaceKind::WindowList,
                        }
                })
                .map(|(entity, _)| entity)
        })?;
    Some(UiComposite::of(world, entity).opacity.0.clamp(0.0, 1.0))
}

fn overlay_owner(state: &Nekoland, output: Entity) -> Option<Overlay> {
    use nekoland_shell::ui::{SurfaceKind, surface_on_output};
    let world = state.shell.world();
    [
        (SurfaceKind::Launchpad, Overlay::Launchpad),
        (SurfaceKind::WindowList, Overlay::WindowList),
    ]
    .into_iter()
    .find_map(|(kind, overlay)| surface_on_output(world, output, kind).map(|_| overlay))
}

fn cached_image_texture(
    state: &mut Nekoland,
    path: &std::path::Path,
    width: u32,
    height: u32,
) -> Option<(GlesTexture, ElementId)> {
    cached_image_texture_with_variant(state, path, width, height, None)
}

fn cached_image_texture_with_variant(
    state: &mut Nekoland,
    path: &std::path::Path,
    width: u32,
    height: u32,
    variant: Option<crate::loader::ImageVariant>,
) -> Option<(GlesTexture, ElementId)> {
    let Nekoland {
        backend, runtime, ..
    } = state;
    let (texture, element_id, _, _) = super::cached_image_texture(
        &mut runtime.ui.cache,
        backend.renderer(),
        path,
        width,
        height,
        variant,
    )?;
    Some((texture, element_id))
}

fn grip_elements(
    state: &mut Nekoland,
    windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
    window_visible: &[bool],
    display_size: ShellSize,
    scale: f64,
    touchscreen: bool,
) -> Vec<NekoElement> {
    if !touchscreen {
        return Vec::new();
    }
    let size = 20.0;
    let physical = (size * scale).ceil().max(1.0) as u32;
    let path = std::path::Path::new("builtin:grip");
    if state
        .ui
        .cache
        .request_image_with_variant(path, physical, physical, None)
    {
        crate::loader::request_image(state, path, physical, physical);
    }
    let Some((texture, _element_id)) = cached_image_texture(state, path, physical, physical) else {
        return Vec::new();
    };
    let mut elements = Vec::new();
    let _ = display_size;
    for ((window, _handle, rect, offset, visual), visible) in windows.iter().zip(window_visible) {
        let world = state.shell.world();
        if !*visible
            || world
                .get::<TargetStates>(*window)
                .is_some_and(|states| states.fullscreen)
            || world.get::<ParentWindow>(*window).is_some()
        {
            continue;
        }
        let x = rect.x + offset.x + visual.offset.x + rect.width - size - 6.0;
        let y = rect.y + offset.y + visual.offset.y + rect.height - size - 6.0;
        let element_id = state
            .ui
            .instance_element_id(*window, crate::ui_runtime::InstanceSlot::Grip);
        elements.push(NekoElement::UiTexture(
            super::ui_texture::ui_surface_element(
                element_id,
                state.backend.renderer_ref().context_id(),
                texture.clone(),
                ShellRect::new(x, y, size, size),
                scale,
                0.78,
                Transform::Normal,
            ),
        ));
    }
    elements
}

fn push_ime_popups(elements: &mut Vec<NekoElement>, state: &mut Nekoland, visuals: &FrameVisuals) {
    state.session.ime_popups.retain(|popup| popup.alive());
    if state.session.ime_popups.is_empty() {
        return;
    }
    let scale = visuals.scale;
    let display = visuals.display_size;
    let popups: Vec<_> = state
        .session
        .ime_popups
        .iter()
        .filter_map(|popup| {
            let parent = popup.get_parent()?;
            let origin = ime_popup_parent_origin(
                state.shell.world(),
                &parent.surface,
                &visuals.windows,
                &visuals.layers,
                scale,
            )?;
            Some((popup.clone(), origin))
        })
        .collect();
    let renderer = state.backend.renderer();
    for (popup, origin) in popups {
        let cursor = popup.text_input_rectangle();
        let popup_bbox =
            smithay::desktop::utils::bbox_from_surface_tree(popup.wl_surface(), (0, 0));
        let popup_w = f64::from(popup_bbox.size.w.max(0));
        let popup_h = f64::from(popup_bbox.size.h.max(0));
        let mut px = origin.x + f64::from(cursor.loc.x);
        let mut py = origin.y + f64::from(cursor.loc.y + cursor.size.h);
        if popup_h > 0.0 && py + popup_h > display.height {
            py = (origin.y + f64::from(cursor.loc.y) - popup_h).max(0.0);
        }
        if popup_w > 0.0 {
            px = px.clamp(0.0, (display.width - popup_w).max(0.0));
        }
        if popup_h > 0.0 {
            py = py.clamp(0.0, (display.height - popup_h).max(0.0));
        }
        let phys_loc = Point::<i32, Physical>::from((
            (px * scale).round() as i32,
            (py * scale).round() as i32,
        ));
        let mut rendered =
            smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                renderer,
                popup.wl_surface(),
                phys_loc,
                Scale::from(scale),
                1.0,
                smithay::backend::renderer::element::Kind::Unspecified,
            );
        rendered.reverse();
        elements.extend(rendered.into_iter().map(NekoElement::Surface));
    }
}

fn ime_popup_parent_origin(
    world: &bevy_ecs::prelude::World,
    surface: &WlSurface,
    windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
    layers: &[(LayerShellLayer, LayerSurface, Point<i32, Physical>)],
    scale: f64,
) -> Option<ShellPoint> {
    let root = std::iter::successors(Some(surface.clone()), |candidate| {
        smithay::wayland::compositor::get_parent(candidate)
    })
    .last()
    .unwrap_or_else(|| surface.clone());
    if let Some((window_entity, _, rect, offset, visual)) =
        windows.iter().find(|(_, window, _, _, _)| {
            window
                .wl_surface()
                .is_some_and(|candidate| candidate.as_ref() == &root)
        })
    {
        let content_offset = window_content_offset(world, *window_entity, *rect);
        return Some(ShellPoint::new(
            rect.x + offset.x + visual.offset.x + content_offset.x,
            rect.y + offset.y + visual.offset.y + content_offset.y,
        ));
    }
    if let Some((_, _, phys_loc)) = layers
        .iter()
        .find(|(_, layer, _)| layer.wl_surface() == &root)
    {
        return Some(ShellPoint::new(
            f64::from(phys_loc.x) / scale.max(0.5),
            f64::from(phys_loc.y) / scale.max(0.5),
        ));
    }
    None
}

fn push_layer_group(
    elements: &mut Vec<NekoElement>,
    state: &mut Nekoland,
    layers: &[(LayerShellLayer, LayerSurface, Point<i32, Physical>)],
    scale: f64,
    group: LayerGroup,
) {
    let renderer = state.backend.renderer();
    for (layer, surface, location) in layers {
        let wanted = match group {
            LayerGroup::Background => {
                matches!(layer, LayerShellLayer::Background | LayerShellLayer::Bottom)
            }
            LayerGroup::Top => matches!(layer, LayerShellLayer::Top),
            LayerGroup::Overlay => matches!(layer, LayerShellLayer::Overlay),
        };
        if !wanted {
            continue;
        }
        let mut rendered =
            surface.render_elements::<NekoElement>(renderer, *location, scale.into(), 1.0);
        rendered.reverse();
        elements.extend(rendered);
    }
}

fn push_scene_windows(
    elements: &mut Vec<NekoElement>,
    state: &mut Nekoland,
    visuals: &FrameVisuals,
    title_bars: Vec<TitleBarFrame>,
) {
    let touchscreen = windows_have_touchscreen(state, visuals);
    let grips = grip_elements(
        state,
        &visuals.windows,
        &visuals.window_visible,
        visuals.display_size,
        visuals.scale,
        touchscreen,
    );
    let mut title_icons = title_bar_icons(state, visuals, &title_bars);
    let Nekoland {
        backend,
        shell,
        runtime,
        ..
    } = state;
    let ui = &runtime.ui;
    let modal_dim_buffer = &ui.modal_dim_buffer;
    let clipped_surface = ui
        .effects
        .as_ref()
        .and_then(|effects| effects.clipped_surface().cloned());
    let renderer = backend.renderer();
    let scale = visuals.scale;
    let mut modal_dim_drawn = false;
    let mut title_bars: std::collections::HashMap<Entity, TextureRenderElement<GlesTexture>> =
        title_bars
            .into_iter()
            .map(|frame| (frame.window, frame.element))
            .collect();
    for (entry, visible) in visuals.windows.iter().zip(&visuals.window_visible) {
        let (window_entity, _window, _rect, _offset, _visual) = entry;
        if !*visible {
            continue;
        }
        if visuals.has_modal
            && !modal_dim_drawn
            && shell.world().get::<Modal>(*window_entity).is_some()
        {
            elements.push(
                SolidColorRenderElement::from_buffer(
                    modal_dim_buffer,
                    Point::from((0, 0)),
                    scale,
                    1.0,
                    smithay::backend::renderer::element::Kind::Unspecified,
                )
                .into(),
            );
            modal_dim_drawn = true;
        }
        push_scene_window(
            elements,
            shell.world(),
            renderer,
            entry,
            scale,
            clipped_surface.as_ref(),
            &mut title_bars,
            &mut title_icons,
        );
    }
    elements.extend(grips);
}

#[allow(clippy::too_many_arguments)]
fn push_scene_window(
    elements: &mut Vec<NekoElement>,
    world: &bevy_ecs::prelude::World,
    renderer: &mut GlesRenderer,
    entry: &(Entity, Window, ShellRect, ShellPoint, Visual),
    scale: f64,
    clipped_surface: Option<&smithay::backend::renderer::gles::GlesTexProgram>,
    title_bars: &mut std::collections::HashMap<Entity, TextureRenderElement<GlesTexture>>,
    title_icons: &mut std::collections::HashMap<Entity, NekoElement>,
) {
    let (window_entity, window, rect, offset, visual) = entry;
    let content_offset = window_content_offset(world, *window_entity, *rect);
    let outer_x = rect.x + offset.x + visual.offset.x;
    let outer_y = rect.y + offset.y + visual.offset.y;
    let location = Point::<i32, Physical>::from((
        (outer_x * scale).round() as i32,
        (outer_y * scale).round() as i32,
    ));
    let content_location = Point::<i32, Physical>::from((
        ((outer_x + content_offset.x) * scale).round() as i32,
        ((outer_y + content_offset.y) * scale).round() as i32,
    ));
    let content_geometry = window_content_geometry(window, *rect, content_offset, outer_x, outer_y);
    let fullscreen = direct_scanout_window(world, *window_entity, *visual);
    let mut rendered = render_window_elements(
        window,
        renderer,
        content_location,
        scale,
        visual.alpha.clamp(0.0, 1.0) as f32,
        fullscreen,
    );
    if !fullscreen {
        rendered.reverse();
    }
    let origin = Point::<i32, Physical>::from((
        ((outer_x + rect.width * 0.5) * scale).round() as i32,
        ((outer_y + rect.height * 0.5) * scale).round() as i32,
    ));
    let corner_radius = clipped_surface.map_or([0.0; 4], |_| {
        window_corner_radius(world, *window_entity, content_geometry)
    });
    if fullscreen {
        elements.extend(rendered.into_iter().map(NekoElement::from));
    } else {
        push_window_content(
            elements,
            rendered,
            *visual,
            scale,
            origin,
            WindowContent {
                geometry: content_geometry,
                radius: corner_radius,
                program: clipped_surface,
            },
        );
    }
    push_title_bar_overlay(
        elements,
        title_bars,
        title_icons,
        *window_entity,
        TitleBarOverlayGeometry {
            location,
            origin,
            visual_scale: visual.scale,
            output_scale: scale,
        },
    );
}

fn push_title_bar_overlay(
    elements: &mut Vec<NekoElement>,
    title_bars: &mut std::collections::HashMap<Entity, TextureRenderElement<GlesTexture>>,
    title_icons: &mut std::collections::HashMap<Entity, NekoElement>,
    window: Entity,
    geometry: TitleBarOverlayGeometry,
) {
    if let Some(title) = title_bars.remove(&window) {
        let relocated = RelocateRenderElement::from_element(
            title,
            geometry.location,
            smithay::backend::renderer::element::utils::Relocate::Absolute,
        );
        elements.push(NekoElement::Title(RescaleRenderElement::from_element(
            relocated,
            geometry.origin,
            // The inner texture reports its physical size as logical size.
            // At output scale `scale` its geometry is therefore
            // `texture_size * scale`; divide by the output scale so the title
            // bar only follows the window's own visual scale.
            geometry.visual_scale / geometry.output_scale,
        )));
    }
    if let Some(icon) = title_icons.remove(&window) {
        elements.push(icon);
    }
}

struct TitleBarOverlayGeometry {
    location: Point<i32, Physical>,
    origin: Point<i32, Physical>,
    visual_scale: f64,
    output_scale: f64,
}

fn title_bar_icons(
    state: &mut Nekoland,
    visuals: &FrameVisuals,
    title_bars: &[TitleBarFrame],
) -> std::collections::HashMap<Entity, NekoElement> {
    let mut icons = std::collections::HashMap::new();
    if title_bars.is_empty() {
        return icons;
    }
    let window_rects: std::collections::HashMap<Entity, (ShellRect, ShellPoint, Visual)> = visuals
        .windows
        .iter()
        .map(|(entity, _, rect, offset, visual)| (*entity, (*rect, *offset, *visual)))
        .collect();
    for frame in title_bars {
        let Some(icon) = &frame.icon else {
            continue;
        };
        let Some((window_rect, offset, visual)) = window_rects.get(&frame.window) else {
            continue;
        };
        let dest = title_bar_icon_dest(*window_rect, *offset, visual, icon.rect);
        let alpha = visual.alpha.clamp(0.0, 1.0) as f32;
        if let Some(window_icon) = super::icon::window_icon(state, frame.window) {
            let element = super::icon::texture_element(
                state,
                &window_icon,
                Some((frame.window, crate::ui_runtime::InstanceSlot::TitleBarIcon)),
                dest,
                visuals.scale,
                alpha,
            );
            icons.insert(frame.window, element);
            continue;
        }
        let Some(path) = &icon.path else {
            continue;
        };
        let target_size = ShellSize::new(icon.rect.width, icon.rect.height);
        if let Some(element) = super::icon_element(
            state,
            path,
            target_size,
            dest,
            visuals.scale,
            alpha,
            Some((frame.window, crate::ui_runtime::InstanceSlot::TitleBarIcon)),
        ) {
            icons.insert(frame.window, element);
        }
    }
    icons
}

fn title_bar_icon_dest(
    window_rect: ShellRect,
    offset: ShellPoint,
    visual: &Visual,
    icon: ShellRect,
) -> ShellRect {
    let outer_x = window_rect.x + offset.x + visual.offset.x;
    let outer_y = window_rect.y + offset.y + visual.offset.y;
    let center_x = outer_x + window_rect.width * 0.5;
    let center_y = outer_y + window_rect.height * 0.5;
    ShellRect::new(
        center_x + (outer_x + icon.x - center_x) * visual.scale,
        center_y + (outer_y + icon.y - center_y) * visual.scale,
        icon.width * visual.scale,
        icon.height * visual.scale,
    )
}

fn windows_have_touchscreen(state: &Nekoland, visuals: &FrameVisuals) -> bool {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::components::InputDevices>()
        .is_some_and(|devices| {
            visuals.windows.iter().any(|(window, _, _, _, _)| {
                state
                    .shell
                    .world()
                    .get::<OnOutput>(*window)
                    .is_some_and(|on| devices.touchscreens.values().any(|mapped| *mapped == on.0))
            })
        })
}

fn push_window_content(
    elements: &mut Vec<NekoElement>,
    rendered: Vec<WaylandSurfaceRenderElement<GlesRenderer>>,
    visual: Visual,
    scale: f64,
    origin: Point<i32, Physical>,
    content: WindowContent<'_>,
) {
    if let Some(program) = content.program
        && content.radius != [0.0; 4]
    {
        let clipped = rendered.into_iter().map(|element| {
            ClippedSurfaceRenderElement::new(
                element,
                Scale::from(scale),
                content.geometry,
                program.clone(),
                content.radius,
            )
        });
        if (visual.scale - 1.0).abs() > f64::EPSILON {
            elements.extend(clipped.map(|element| {
                NekoElement::ClippedScaled(RescaleRenderElement::from_element(
                    element,
                    origin,
                    visual.scale,
                ))
            }));
        } else {
            elements.extend(clipped.map(NekoElement::Clipped));
        }
    } else if (visual.scale - 1.0).abs() > f64::EPSILON {
        elements.extend(rendered.into_iter().map(|element| {
            NekoElement::from(RescaleRenderElement::from_element(
                element,
                origin,
                visual.scale,
            ))
        }));
    } else {
        elements.extend(rendered.into_iter().map(NekoElement::from));
    }
}

fn render_window_elements(
    window: &Window,
    renderer: &mut GlesRenderer,
    location: Point<i32, Physical>,
    scale: f64,
    alpha: f32,
    direct_scanout: bool,
) -> Vec<WaylandSurfaceRenderElement<GlesRenderer>> {
    if !direct_scanout {
        return window.render_elements(renderer, location, Scale::from(scale), alpha);
    }
    let Some(surface) = window.wl_surface() else {
        return window.render_elements(renderer, location, Scale::from(scale), alpha);
    };
    let scale = Scale::from(scale);
    let mut elements = Vec::new();
    for (popup, popup_offset) in PopupManager::popups_for_surface(&surface) {
        let offset = (window.geometry().loc + popup_offset - popup.geometry().loc)
            .to_physical_precise_round(scale);
        elements.extend(
            smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                renderer,
                popup.wl_surface(),
                location + offset,
                scale,
                alpha,
                Kind::Unspecified,
            ),
        );
    }
    elements.extend(
        smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
            renderer,
            &surface,
            location,
            scale,
            alpha,
            scanout_candidate_kind(direct_scanout),
        ),
    );
    elements
}

fn scanout_candidate_kind(direct_scanout: bool) -> Kind {
    if direct_scanout {
        Kind::ScanoutCandidate
    } else {
        Kind::Unspecified
    }
}

fn direct_scanout_window(world: &bevy_ecs::prelude::World, entity: Entity, visual: Visual) -> bool {
    world
        .get::<TargetStates>(entity)
        .is_some_and(|states| states.fullscreen)
        && (visual.scale - 1.0).abs() <= f64::EPSILON
        && (visual.alpha - 1.0).abs() <= f64::EPSILON
        && visual.offset == ShellPoint::ZERO
        && world.get::<Decoration>(entity).is_none_or(|decoration| {
            *decoration != Decoration::Server || world.get::<ParentWindow>(entity).is_some()
        })
}

fn window_corner_radius(
    world: &bevy_ecs::prelude::World,
    entity: Entity,
    geometry: Rectangle<f64, Logical>,
) -> [f32; 4] {
    let fullscreen = world
        .get::<TargetStates>(entity)
        .is_some_and(|states| states.fullscreen);
    if fullscreen {
        return [0.0; 4];
    }
    let parented = world.get::<ParentWindow>(entity).is_some();
    let server = world
        .get::<Decoration>(entity)
        .is_some_and(|decoration| *decoration == Decoration::Server)
        && !parented;
    // 07 §3.4: `[window].corner_radius` / `[[window_rule]].corner_radius`.
    let base = f64::from(nekoland_shell::policy::window_corner_radius(world, entity));
    let radius = base.min(geometry.size.w * 0.5).min(geometry.size.h * 0.5) as f32;
    if server {
        [0.0, 0.0, radius, radius]
    } else {
        [radius; 4]
    }
}

fn window_content_geometry(
    window: &Window,
    rect: ShellRect,
    offset: ShellPoint,
    outer_x: f64,
    outer_y: f64,
) -> Rectangle<f64, Logical> {
    let available = ShellSize::new(
        (rect.width - offset.x).max(1.0),
        (rect.height - offset.y).max(1.0),
    );
    let geometry = window.geometry();
    let size = ShellSize::new(geometry.size.w as f64, geometry.size.h as f64).min(available);
    Rectangle::new(
        Point::from((
            outer_x + offset.x + geometry.loc.x as f64,
            outer_y + offset.y + geometry.loc.y as f64,
        )),
        Size::from((size.width.max(1.0), size.height.max(1.0))),
    )
}

fn push_snap_preview(
    elements: &mut Vec<NekoElement>,
    state: &mut Nekoland,
    visuals: &FrameVisuals,
) {
    let previews = snap_previews_for(state, visuals);
    state
        .ui
        .snap_previews
        .retain(|entity, _| previews.iter().any(|(window, _)| window == entity));
    if previews.is_empty() {
        return;
    }
    let accent = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .and_then(|config| nekoland_ui::parse_hex_color(&config.0.ui.accent))
        .unwrap_or(egui::Color32::from_rgb(0x2f, 0x6f, 0xe0));
    let accent_rgb = [accent.r(), accent.g(), accent.b()];
    let series: Vec<(Entity, ShellRect, nekoland_shell::components::SnapPreview)> = previews
        .into_iter()
        .filter_map(|(window, preview)| {
            let output = state
                .shell
                .world()
                .get::<nekoland_shell::components::OnOutput>(preview.window)
                .map(|on| on.0)?;
            let area = state
                .shell
                .world()
                .try_query::<(Entity, &WorkArea, &OutputMode)>()
                .and_then(|mut query| {
                    query
                        .iter(state.shell.world())
                        .find(|(entity, _, _)| *entity == output)
                        .map(|(_, area, _)| area.0)
                })?;
            Some((window, area, preview))
        })
        .collect();
    let Some(program) = state
        .ui
        .effects
        .as_ref()
        .map(|effects| effects.preview().clone())
    else {
        return;
    };
    let accent = smithay::backend::renderer::Color32F::new(
        f32::from(accent_rgb[0]) / 255.0,
        f32::from(accent_rgb[1]) / 255.0,
        f32::from(accent_rgb[2]) / 255.0,
        1.0,
    );
    let scale = visuals.scale;
    for (window, area, preview) in series {
        push_one_snap_preview(
            elements,
            &mut state.ui.snap_previews,
            &program,
            window,
            area,
            preview,
            scale,
            accent,
            accent_rgb,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_one_snap_preview(
    elements: &mut Vec<NekoElement>,
    cache: &mut HashMap<Entity, crate::ui_runtime::SnapPreviewElement>,
    program: &smithay::backend::renderer::gles::GlesPixelProgram,
    window: Entity,
    workflow: ShellRect,
    preview: nekoland_shell::components::SnapPreview,
    scale: f64,
    accent: smithay::backend::renderer::Color32F,
    accent_rgb: [u8; 3],
) {
    let rect = snap_preview_rect(workflow, preview);
    let inset_rect = ShellRect::new(
        rect.x + 8.0,
        rect.y + 8.0,
        (rect.width - 16.0).max(1.0),
        (rect.height - 16.0).max(1.0),
    );
    let inset = (
        inset_rect.x,
        inset_rect.y,
        inset_rect.width,
        inset_rect.height,
    );
    let location = smithay::utils::Point::<i32, smithay::utils::Physical>::from((
        (inset.0 * scale).round() as i32,
        (inset.1 * scale).round() as i32,
    ));
    let area = smithay::utils::Rectangle::<i32, smithay::utils::Logical>::new(
        smithay::utils::Point::from((0, 0)),
        smithay::utils::Size::from((inset.2 as i32, inset.3 as i32)),
    );
    let uniforms = crate::ui_effects::UiEffects::preview_uniforms(
        accent,
        12.0,
        2.0,
        (location.x as f32, location.y as f32),
    );
    let element = match cache.get_mut(&window) {
        Some(cached) => {
            if cached.area != area {
                cached.element.resize(area, None);
                cached.area = area;
            }
            if cached.location != location || cached.accent != accent_rgb || cached.inset != inset {
                cached.element.update_uniforms(uniforms);
                cached.location = location;
                cached.accent = accent_rgb;
                cached.inset = inset;
            }
            cached.element.clone()
        }
        None => {
            let element = smithay::backend::renderer::gles::element::PixelShaderElement::new(
                program.clone(),
                area,
                None,
                1.0,
                uniforms,
                smithay::backend::renderer::element::Kind::Unspecified,
            );
            cache.insert(
                window,
                crate::ui_runtime::SnapPreviewElement {
                    area,
                    location,
                    inset,
                    accent: accent_rgb,
                    element: element.clone(),
                },
            );
            element
        }
    };
    let element = smithay::backend::renderer::element::utils::RelocateRenderElement::from_element(
        element,
        location,
        smithay::backend::renderer::element::utils::Relocate::Absolute,
    );
    elements.push(NekoElement::Shader(element));
}

fn snap_preview_rect(
    area: ShellRect,
    preview: nekoland_shell::components::SnapPreview,
) -> ShellRect {
    if preview.maximized {
        return area;
    }
    let vertical = area.height > area.width;
    let (first, second) =
        nekoland_shell::stage::split_rects(area, nekoland_shell::stage::Ratio::ONE_HALF, vertical);
    if preview.left { first } else { second }
}

fn snap_previews_for(
    state: &Nekoland,
    visuals: &FrameVisuals,
) -> Vec<(Entity, nekoland_shell::components::SnapPreview)> {
    state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::components::SnapPreview)>()
        .map(|mut query| {
            query
                .iter(state.shell.world())
                .filter(|(entity, _)| {
                    state
                        .shell
                        .world()
                        .get::<nekoland_shell::components::OnOutput>(*entity)
                        .is_some_and(|on| {
                            visuals.windows.iter().any(|(window, _, _, _, _)| {
                                state
                                    .shell
                                    .world()
                                    .get::<nekoland_shell::components::OnOutput>(*window)
                                    .is_some_and(|window_on| window_on.0 == on.0)
                            })
                        })
                })
                .map(|(entity, preview)| (entity, *preview))
                .collect()
        })
        .unwrap_or_default()
}

fn push_lock_surface(
    elements: &mut Vec<NekoElement>,
    state: &mut Nekoland,
    visuals: &FrameVisuals,
) {
    let renderer = state.backend.renderer();
    if let Some(lock_surface) = &visuals.lock_surface {
        let surface = lock_surface.wl_surface();
        let rendered = smithay::wayland::compositor::with_states(surface, |states| {
            WaylandSurfaceRenderElement::<GlesRenderer>::from_surface(
                renderer,
                surface,
                states,
                Point::<f64, Physical>::from((0.0, 0.0)),
                1.0,
                smithay::backend::renderer::element::Kind::Unspecified,
            )
        });
        if let Ok(Some(element)) = rendered {
            elements.push(element.into());
        }
        return;
    }
    elements.push(
        SolidColorRenderElement::from_buffer(
            &state.ui.lock_buffer,
            Point::from((0, 0)),
            visuals.scale,
            1.0,
            smithay::backend::renderer::element::Kind::Unspecified,
        )
        .into(),
    );
}

#[allow(clippy::too_many_lines)]
fn prepare_frame(state: &mut Nekoland, entity: Entity) -> anyhow::Result<Option<PreparedFrame>> {
    let output_name = state
        .shell
        .world()
        .get::<OutputInfo>(entity)
        .map(|info| info.name.clone())
        .ok_or_else(|| anyhow::anyhow!("unknown output entity"))?;
    if state.backend.tty().is_some_and(|tty| tty.paused) {
        return Ok(None);
    }
    if rotation_capture_needed(state, entity) {
        state.backend.reset_tty_capture_texture(&output_name);
    }
    let capture_needed =
        output_capture_needed(state, &output_name) || rotation_capture_needed(state, entity);
    if !capture_needed
        && let Some(tty) = state.backend.tty_mut()
        && let Some(output) = tty.output_mut(&output_name)
    {
        output.reset_capture_texture();
    }
    let windows = visible_windows(state, entity);
    let layers = visible_layers(state, entity);
    let display_size = output_display_size(state, entity);
    let ui_scale = output_scale(state, entity);
    let locked = session_locked(state);
    let ui = build_ui_layers(state, entity, display_size, ui_scale, locked);
    let lock_surface = state.lock.surfaces.get(&entity).cloned();
    resize_lock_buffer(state, display_size, locked, lock_surface.is_some());
    let window_visible: Vec<bool> = {
        let world = state.shell.world();
        windows
            .iter()
            .map(|(window, handle, rect, offset, visual)| {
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
            .collect()
    };
    let title_bars = build_title_bars(
        state,
        entity,
        &windows,
        &window_visible,
        display_size,
        ui_scale,
    );
    let has_modal = resize_frame_buffers(state, &windows, display_size);
    let time = frame_clock_now(state, entity);
    let snapshot_animating = state.runtime.rotation_animation.advance(entity, time);
    if snapshot_animating && state.runtime.rotation_animation.program.is_none() {
        state.runtime.rotation_animation.program = Some(
            super::rotation_element::compile(state.backend.renderer())
                .expect("rotation shader compilation"),
        );
    }
    let start = std::time::Instant::now();
    let waiting_for_frame = output_waiting_for_frame(state, entity, &windows, locked);
    let overlay = overlay_owner(state, entity);
    let visuals = FrameVisuals {
        output: entity,
        windows,
        window_visible,
        layers,
        lock_surface,
        display_size,
        scale: ui_scale,
        locked,
        has_modal,
        overlay,
    };
    let mut elements = state
        .outputs
        .element_buffers
        .remove(&entity)
        .unwrap_or_default();
    elements.clear();
    build_frame_elements(state, &visuals, title_bars, ui, &mut elements);
    Ok(Some(PreparedFrame {
        output_name,
        capture_needed,
        visuals,
        elements,
        time,
        start,
        waiting_for_frame,
        snapshot_animating,
    }))
}

struct UiLayers {
    top_bar: Vec<NekoElement>,
    control_center: Vec<NekoElement>,
    notification_center: Vec<NekoElement>,
    banner: Vec<NekoElement>,
    power_dialog: Vec<NekoElement>,
    launchpad: Vec<NekoElement>,
    window_list: Vec<NekoElement>,
    switcher: Vec<NekoElement>,
    osk: Vec<NekoElement>,
    virtual_pad: Vec<NekoElement>,
    menu: Vec<NekoElement>,
    osd: Vec<NekoElement>,
}

fn build_ui_layers(
    state: &mut Nekoland,
    entity: Entity,
    display_size: ShellSize,
    ui_scale: f64,
    locked: bool,
) -> UiLayers {
    {
        let Nekoland { shell, runtime, .. } = state;
        runtime.ui.prune(shell.world());
    }
    let top_bar = build_top_bar(state, entity, display_size, ui_scale, locked);
    let control_center = build_control_center(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let notification_center =
        build_notification_center(state, entity, display_size, ui_scale, locked)
            .map(|frame| frame.elements)
            .unwrap_or_default();
    let banner = build_banner(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let power_dialog = build_power_dialog(state, entity, display_size, ui_scale)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let launchpad = build_launchpad(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let window_list = build_window_list(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let switcher = build_switcher(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let osk = build_osk(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let virtual_pad = build_virtual_pad(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let active_menu = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .and_then(|menu| menu.open);
    state.ui.retain_menu_widgets(entity, active_menu);
    let menu = super::menu::build_menu(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    let osd = build_osd(state, entity, display_size, ui_scale, locked)
        .map(|frame| frame.elements)
        .unwrap_or_default();
    UiLayers {
        top_bar: top_bar.elements,
        control_center,
        notification_center,
        banner,
        power_dialog,
        launchpad,
        window_list,
        switcher,
        osk,
        virtual_pad,
        menu,
        osd,
    }
}

pub(crate) fn ui_surface_presentation(
    state: &Nekoland,
    entity: Entity,
) -> Option<nekoland_shell::ui::UiComposite> {
    state
        .shell
        .world()
        .get::<nekoland_shell::ui::UiSurface>(entity)
        .map(|_| nekoland_shell::ui::UiComposite::of(state.shell.world(), entity))
}

fn output_display_size(state: &Nekoland, entity: Entity) -> ShellSize {
    state
        .shell
        .world()
        .get::<OutputMode>(entity)
        .map(|mode| mode.logical_size())
        .unwrap_or_else(|| ShellSize::new(1.0, 1.0))
}

fn output_scale(state: &Nekoland, entity: Entity) -> f64 {
    state
        .shell
        .world()
        .get::<OutputMode>(entity)
        .map(|mode| mode.scale.to_f64())
        .unwrap_or(1.0)
}

fn session_locked(state: &Nekoland) -> bool {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SessionLock>()
        .is_some_and(|lock| lock.state != nekoland_shell::system::LockState::Unlocked)
}

fn resize_lock_buffer(
    state: &mut Nekoland,
    display_size: ShellSize,
    locked: bool,
    has_surface: bool,
) {
    if !locked || has_surface {
        return;
    }
    state.ui.lock_buffer.resize((
        display_size.width.round().max(1.0) as i32,
        display_size.height.round().max(1.0) as i32,
    ));
}

fn resize_frame_buffers(
    state: &mut Nekoland,
    windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
    display_size: ShellSize,
) -> bool {
    let has_modal = windows
        .iter()
        .any(|(window, _, _, _, _)| state.shell.world().get::<Modal>(*window).is_some());
    if has_modal {
        state.ui.modal_dim_buffer.resize((
            display_size.width.round().max(1.0) as i32,
            display_size.height.round().max(1.0) as i32,
        ));
    }
    has_modal
}

fn surface_waiting_for_frame(surface: &WlSurface) -> bool {
    smithay::wayland::compositor::with_states(surface, |states| {
        !states
            .cached_state
            .get::<smithay::wayland::compositor::SurfaceAttributes>()
            .current()
            .frame_callbacks
            .is_empty()
    })
}

fn output_waiting_for_frame(
    state: &Nekoland,
    output_entity: Entity,
    windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
    locked: bool,
) -> bool {
    if locked {
        return state
            .lock
            .surfaces
            .get(&output_entity)
            .is_some_and(|surface| surface_waiting_for_frame(surface.wl_surface()));
    }
    if state
        .shell
        .world()
        .get::<OutputPower>(output_entity)
        .is_some_and(|power| power.0 == PowerLevel::Off)
    {
        return false;
    }
    if windows.iter().any(|(_, window, _, _, _)| {
        window
            .wl_surface()
            .is_some_and(|surface| surface_waiting_for_frame(&surface))
    }) {
        return true;
    }
    let Some((_, output)) = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output_entity)
    else {
        return false;
    };
    if layer_map_for_output(output)
        .layers()
        .any(|layer| surface_waiting_for_frame(layer.wl_surface()))
    {
        return true;
    }
    state.session.ime_popups.iter().any(|popup| {
        popup.alive()
            && ime_popup_on_output(popup, output, windows)
            && surface_waiting_for_frame(popup.wl_surface())
    })
}

fn ime_popup_on_output(
    popup: &smithay::wayland::input_method::PopupSurface,
    output: &smithay::output::Output,
    windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
) -> bool {
    let Some(parent) = popup.get_parent() else {
        return false;
    };
    if windows.iter().any(|(_, window, _, _, _)| {
        window
            .wl_surface()
            .is_some_and(|surface| surface.as_ref() == &parent.surface)
    }) {
        return true;
    }
    if layer_map_for_output(output)
        .layers()
        .any(|layer| layer.wl_surface() == &parent.surface)
    {
        return true;
    }
    smithay::wayland::compositor::with_states(&parent.surface, |states| {
        smithay::desktop::utils::surface_primary_scanout_output(&parent.surface, states)
            .is_some_and(|surface_output| &surface_output == output)
    })
}

fn submit_frame(
    state: &mut Nekoland,
    output_name: &str,
    elements: &[NekoElement],
    start: std::time::Instant,
    capture_needed: bool,
    clear_color: Color32F,
) -> anyhow::Result<FrameSubmit> {
    match &mut state.backend {
        Backend::Headless(backend) => {
            let crate::backend::headless::HeadlessBackend {
                renderer, outputs, ..
            } = &mut **backend;
            let output = outputs
                .iter_mut()
                .find(|output| output.name == output_name)
                .ok_or_else(|| anyhow::anyhow!("missing headless output {output_name}"))?;
            let age = output.back_buffer_age();
            output.age = age;
            let texture_index = 1 - output.front;
            output.current = texture_index;
            let mut framebuffer = renderer.bind(&mut output.textures[texture_index])?;
            let render_result = output.damage.render_output(
                renderer,
                &mut framebuffer,
                age,
                elements,
                clear_color,
            )?;
            let had_damage = render_result.damage.is_some();
            let states = render_result.states;
            drop(framebuffer);
            output.record_frame_time(start.elapsed());
            if had_damage {
                output.present_frame();
                output.frames_rendered = output.frames_rendered.saturating_add(1);
            }
            Ok(FrameSubmit {
                had_damage,
                states,
                refresh: output.refresh,
                frames_rendered: output.frames_rendered,
            })
        }
        Backend::Tty(backend) => {
            let crate::backend::tty::TtyBackend {
                renderer, outputs, ..
            } = &mut **backend;
            let output = outputs
                .iter_mut()
                .find(|output| output.name == output_name)
                .ok_or_else(|| anyhow::anyhow!("missing DRM output {output_name}"))?;
            let (had_damage, states) =
                output.render(renderer, elements, clear_color, capture_needed)?;
            output.record_frame_time(start.elapsed());
            let refresh = Duration::from_micros(1_000_000_000 / output.refresh_mhz.max(1) as u64);
            Ok(FrameSubmit {
                had_damage,
                states,
                refresh,
                frames_rendered: output.frames_rendered,
            })
        }
    }
}

fn should_wait_for_vblank(
    is_headless: bool,
    clock: crate::cli::ClockKind,
    waiting_for_frame: bool,
) -> bool {
    !(is_headless && clock == crate::cli::ClockKind::Manual) || waiting_for_frame
}

fn update_redraw_after_submit(
    state: &mut Nekoland,
    entity: Entity,
    waiting_for_frame: bool,
    had_damage: bool,
) {
    if had_damage {
        if should_wait_for_vblank(
            matches!(state.backend, Backend::Headless(_)),
            state.clock.kind,
            waiting_for_frame,
        ) {
            state
                .outputs
                .redraw
                .entry(entity)
                .or_insert(RedrawState::Idle)
                .rendered();
        } else {
            state.outputs.redraw.insert(entity, RedrawState::Idle);
        }
        return;
    }
    state
        .outputs
        .redraw
        .entry(entity)
        .or_insert(RedrawState::Idle)
        .skip(
            waiting_for_frame,
            nekoland_shell::ops::TimerKey::EstimatedVBlank(entity.to_bits()),
        );
}

fn deliver_frame(state: &mut Nekoland, delivery: FrameDelivery) -> anyhow::Result<()> {
    let FrameDelivery {
        entity,
        output_name,
        windows,
        states,
        had_damage,
        time,
        refresh,
        frames_rendered,
    } = delivery;
    let smithay_output = state
        .outputs
        .iter()
        .find(|(id, _)| *id == entity)
        .map(|(_, output)| output.clone())
        .ok_or_else(|| anyhow::anyhow!("missing output {output_name}"))?;
    for window in windows.iter().map(|(_, window, _, _, _)| window) {
        window.with_surfaces(|surface, surface_data| {
            smithay::desktop::utils::update_surface_primary_scanout_output(
                surface,
                &smithay_output,
                surface_data,
                None,
                states,
                smithay::backend::renderer::element::default_primary_scanout_output_compare,
            );
        });
    }
    if let Some(feedback) = state.proto.dmabuf_feedback.as_ref() {
        for (window_entity, window, _, _, _) in windows {
            let is_fullscreen = |entity: Entity| {
                state
                    .shell
                    .world()
                    .get::<nekoland_shell::components::TargetStates>(entity)
                    .is_some_and(|states| states.fullscreen)
            };
            let scanout_window = is_fullscreen(*window_entity);
            window.send_dmabuf_feedback(
                &smithay_output,
                smithay::desktop::utils::surface_primary_scanout_output,
                |surface, _| {
                    if scanout_window {
                        smithay::backend::renderer::element::utils::select_dmabuf_feedback(
                            surface,
                            states,
                            &feedback.render,
                            &feedback.scanout,
                        )
                    } else {
                        &feedback.render
                    }
                },
            );
        }
    }
    let mut feedback = smithay::desktop::utils::OutputPresentationFeedback::new(&smithay_output);
    for (_, window, _, _, _) in windows {
        window.take_presentation_feedback(
            &mut feedback,
            smithay::desktop::utils::surface_primary_scanout_output,
            |surface, _| {
                smithay::desktop::utils::surface_presentation_feedback_flags_from_states(
                    surface, None, states,
                )
            },
        );
    }
    if had_damage {
        send_frame_callbacks(state, entity, output_name, windows);
        state.outputs.pending_presentation.insert(
            entity,
            PendingPresentation {
                feedback,
                time,
                refresh,
                seq: frames_rendered,
            },
        );
        if matches!(state.backend, Backend::Headless(_)) {
            state.arm_timer_after(
                nekoland_shell::ops::TimerKey::HeadlessVBlank(entity.to_bits()),
                refresh,
            );
        }
    } else {
        feedback.discarded();
        if let Some(key) = state
            .outputs
            .redraw
            .get(&entity)
            .and_then(RedrawState::timer_key)
            .cloned()
        {
            state.arm_timer_after(key, refresh);
        }
    }
    Ok(())
}

pub(crate) fn render_output_inner(
    state: &mut Nekoland,
    entity: Entity,
    _only_if_needed: Option<bool>,
) -> anyhow::Result<bool> {
    let power_on = state
        .shell
        .world()
        .get::<OutputPower>(entity)
        .is_none_or(|power| power.0 != PowerLevel::Off);
    if !power_on {
        reset_redraw(state, entity);
        confirm_lock_after_render(state, entity, state.lock.pending.is_some());
        return Ok(false);
    }
    let Some(frame) = prepare_frame(state, entity)? else {
        return Ok(false);
    };
    let PreparedFrame {
        output_name,
        capture_needed,
        visuals,
        elements,
        time,
        start,
        waiting_for_frame,
        snapshot_animating,
    } = frame;

    cancel_estimated_vblank(state, entity);

    let clear_color = if visuals.locked {
        Color32F::new(0.0, 0.0, 0.0, 1.0)
    } else {
        let color = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .and_then(|config| nekoland_ui::parse_hex_color(&config.0.ui.wallpaper_color))
            .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
        Color32F::new(
            color.r() as f32 / 255.0,
            color.g() as f32 / 255.0,
            color.b() as f32 / 255.0,
            1.0,
        )
    };
    let FrameSubmit {
        had_damage,
        states: render_states,
        refresh,
        frames_rendered,
    } = submit_frame(
        state,
        &output_name,
        &elements,
        start,
        capture_needed,
        clear_color,
    )?;
    let animation_needs_frame = !had_damage
        && (snapshot_animating
            || state.ui.needs_frame(state.shell.world(), entity)
            || visuals.windows.iter().any(|(window, ..)| {
                state
                    .shell
                    .world()
                    .get::<nekoland_shell::animation::VisualAnimation>(*window)
                    .is_some()
            }));
    update_redraw_after_submit(
        state,
        entity,
        waiting_for_frame || animation_needs_frame,
        had_damage,
    );
    tracing::debug!(
        output = %output_name,
        windows = visuals.windows.len(),
        elements = elements.len(),
        had_damage,
        "rendered output frame"
    );
    confirm_lock_after_render(state, entity, had_damage || state.lock.pending.is_some());
    deliver_frame(
        state,
        FrameDelivery {
            entity,
            output_name: &output_name,
            windows: &visuals.windows,
            states: &render_states,
            had_damage,
            time,
            refresh,
            frames_rendered,
        },
    )?;
    if snapshot_animating {
        state.queue_redraw(entity);
    }
    state.outputs.element_buffers.insert(entity, elements);
    Ok(had_damage)
}

pub(crate) fn cancel_estimated_vblank(state: &mut Nekoland, entity: Entity) {
    let key = state
        .outputs
        .redraw
        .get(&entity)
        .and_then(RedrawState::timer_key)
        .cloned();
    if let Some(key) = key {
        state.timers.disarm(&key);
    }
}

pub(crate) fn reset_redraw(state: &mut Nekoland, entity: Entity) {
    cancel_estimated_vblank(state, entity);
    state.outputs.redraw.insert(entity, RedrawState::Idle);
}

pub(crate) fn complete_estimated_vblank(
    state: &mut Nekoland,
    entity: Entity,
    key: &nekoland_shell::ops::TimerKey,
) {
    let Some(redraw) = state.outputs.redraw.get_mut(&entity) else {
        return;
    };
    if !redraw.estimated_vblank_fired(key) {
        return;
    }
    let output_name = state
        .shell
        .world()
        .get::<OutputInfo>(entity)
        .map(|info| info.name.clone())
        .unwrap_or_default();
    let windows = visible_windows(state, entity);
    send_frame_callbacks(state, entity, &output_name, &windows);
}

pub(crate) fn present_headless_vblank(state: &mut Nekoland, entity: Entity) {
    if let Some(mut pending) = state.outputs.pending_presentation.remove(&entity) {
        pending.feedback.presented::<_, smithay::utils::Monotonic>(
            pending.time,
            smithay::wayland::presentation::Refresh::fixed(pending.refresh),
            pending.seq,
            smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind::empty(),
        );
    }
}

pub(crate) fn present_drm_vblank(
    state: &mut Nekoland,
    entity: Entity,
    time: Duration,
    seq: u64,
    flags: smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind,
) {
    if let Some(mut pending) = state.outputs.pending_presentation.remove(&entity) {
        pending.feedback.presented::<_, smithay::utils::Monotonic>(
            time,
            smithay::wayland::presentation::Refresh::fixed(pending.refresh),
            seq.max(pending.seq),
            flags,
        );
    }
}

fn send_frame_callbacks(
    state: &mut Nekoland,
    output_entity: Entity,
    output_name: &str,
    windows: &[(Entity, Window, ShellRect, ShellPoint, Visual)],
) {
    let locked = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SessionLock>()
        .is_some_and(|lock| lock.state != nekoland_shell::system::LockState::Unlocked);
    let Some((_, output)) = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output_entity)
    else {
        return;
    };
    let time = frame_clock_now(state, output_entity);
    let OutputPower(power) = state
        .shell
        .world()
        .get::<OutputPower>(output_entity)
        .copied()
        .unwrap_or(OutputPower(PowerLevel::On));
    if locked {
        if let Some(lock_surface) = state.lock.surfaces.get(&output_entity) {
            smithay::desktop::utils::send_frames_surface_tree(
                lock_surface.wl_surface(),
                output,
                time,
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
            tracing::debug!("sent locked frame callbacks");
        }
        return;
    }
    if power == PowerLevel::Off {
        return;
    }
    for (_, window, _, _, _) in windows {
        window.send_frame(output, time, Some(Duration::ZERO), |_, _| {
            Some(output.clone())
        });
    }
    for layer in layer_map_for_output(output).layers() {
        layer.send_frame(output, time, Some(Duration::ZERO), |_, _| {
            Some(output.clone())
        });
    }
    for popup in state
        .session
        .ime_popups
        .iter()
        .filter(|popup| popup.alive() && ime_popup_on_output(popup, output, windows))
    {
        smithay::desktop::utils::send_frames_surface_tree(
            popup.wl_surface(),
            output,
            time,
            Some(Duration::ZERO),
            |_, _| Some(output.clone()),
        );
    }
    let _ = output_name;
}

fn frame_clock_now(state: &Nekoland, output: Entity) -> Duration {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::time::FrameClock>()
        .map(|clock| clock.next_present(output))
        .unwrap_or_else(|| state.clock_now())
}

pub(crate) fn screenshot(
    state: &mut Nekoland,
    output: Option<&str>,
    path: &str,
) -> anyhow::Result<()> {
    let name = output
        .map(ToOwned::to_owned)
        .or_else(|| state.outputs.first().map(|(_, output)| output.name()))
        .ok_or_else(|| anyhow::anyhow!("no outputs"))?;
    let entity = state
        .outputs
        .output_entities
        .get(&name)
        .copied()
        .ok_or_else(|| anyhow::anyhow!("no such output: {name}"))?;
    if state.backend.tty().is_some() {
        if state.backend.tty().is_some_and(|tty| tty.paused) {
            anyhow::bail!("output {name} is paused");
        }
        if let Some(tty) = state.backend.tty_mut() {
            tty.request_capture(&name);
        }
        let result = render_output_inner(state, entity, Some(true));
        if let Some(tty) = state.backend.tty_mut() {
            tty.take_capture_request(&name);
        }
        result?;
    }
    let size = state
        .backend
        .output_size(&name)
        .ok_or_else(|| anyhow::anyhow!("no such output: {name}"))?;
    let texture = state
        .backend
        .output_texture(&name)
        .ok_or_else(|| anyhow::anyhow!("screenshot is unavailable for DRM output {name}"))?;
    let mapping = state.backend.renderer().copy_texture(
        &texture,
        Rectangle::from_size(Size::<i32, smithay::utils::Buffer>::from((size.w, size.h))),
        Fourcc::Xrgb8888,
    )?;
    let bytes = state.backend.renderer().map_texture(&mapping)?;
    write_png(path, size.w as u32, size.h as u32, bytes)?;
    Ok(())
}

pub(crate) fn copy_texture_to_dmabuf(
    state: &mut Nekoland,
    buffer: &smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer,
    texture: &GlesTexture,
    size: smithay::utils::Size<i32, smithay::utils::Physical>,
) -> bool {
    use smithay::backend::renderer::{Bind, Frame};
    let Ok(dmabuf) = smithay::wayland::dmabuf::get_dmabuf(buffer) else {
        return false;
    };
    let mut dmabuf = dmabuf.clone();
    let dmabuf_size = smithay::backend::allocator::Buffer::size(&dmabuf);
    if dmabuf_size.w < size.w || dmabuf_size.h < size.h {
        return false;
    }
    let renderer = state.backend.renderer();
    let Ok(mut target) = renderer.bind(&mut dmabuf) else {
        return false;
    };
    let Ok(mut frame) = renderer.render(
        &mut target,
        smithay::utils::Size::<i32, smithay::utils::Physical>::from((dmabuf_size.w, dmabuf_size.h)),
        Transform::Normal,
    ) else {
        return false;
    };
    let dst = smithay::utils::Rectangle::<i32, smithay::utils::Physical>::from_size(
        smithay::utils::Size::from((size.w, size.h)),
    );
    let src = smithay::utils::Rectangle::<f64, smithay::utils::Buffer>::from_size(
        smithay::utils::Size::from((f64::from(size.w), f64::from(size.h))),
    );
    let damage = [dst];
    <_ as smithay::backend::renderer::Frame>::render_texture_from_to(
        &mut frame,
        texture,
        src,
        dst,
        &damage,
        &damage,
        Transform::Normal,
        1.0,
    )
    .is_ok()
        && frame.finish().is_ok()
}

fn write_png(path: &str, width: u32, height: u32, bgra: &[u8]) -> anyhow::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    let mut rgba = Vec::with_capacity(bgra.len());
    for pixel in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    writer.write_image_data(&rgba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_bar_icon_scales_around_the_window_center() {
        let window = ShellRect::new(100.0, 100.0, 300.0, 200.0);
        let visual = Visual {
            scale: 2.0,
            ..Visual::default()
        };
        let icon = ShellRect::new(10.0, 4.0, 18.0, 18.0);
        let dest = title_bar_icon_dest(window, ShellPoint::ZERO, &visual, icon);
        assert_eq!(dest, ShellRect::new(-30.0, 8.0, 36.0, 36.0));
    }

    #[test]
    fn tty_and_real_clock_always_wait_for_vblank_after_damage() {
        assert!(should_wait_for_vblank(
            false,
            crate::cli::ClockKind::Real,
            false
        ));
        assert!(should_wait_for_vblank(
            false,
            crate::cli::ClockKind::Manual,
            false
        ));
        assert!(should_wait_for_vblank(
            true,
            crate::cli::ClockKind::Real,
            false
        ));
        assert!(should_wait_for_vblank(
            true,
            crate::cli::ClockKind::Manual,
            true
        ));
        assert!(!should_wait_for_vblank(
            true,
            crate::cli::ClockKind::Manual,
            false
        ));
    }

    #[test]
    fn direct_scanout_requires_fullscreen_without_animation_or_server_frame() {
        use bevy_ecs::prelude::World;
        use nekoland_shell::components::{Decoration, ParentWindow, TargetStates, Visual};

        let mut world = World::new();
        let window = world.spawn(TargetStates::default()).id();
        assert!(!direct_scanout_window(&world, window, Visual::default()));

        world.entity_mut(window).insert(TargetStates {
            fullscreen: true,
            ..TargetStates::default()
        });
        assert!(direct_scanout_window(&world, window, Visual::default()));

        let animated = Visual {
            scale: 0.9,
            ..Visual::default()
        };
        assert!(!direct_scanout_window(&world, window, animated));

        world.entity_mut(window).insert(Decoration::Server);
        assert!(!direct_scanout_window(&world, window, Visual::default()));

        world.entity_mut(window).insert(ParentWindow(window));
        assert!(direct_scanout_window(&world, window, Visual::default()));
    }

    #[test]
    fn direct_scanout_surfaces_are_overlay_candidates() {
        assert_eq!(
            scanout_candidate_kind(true),
            smithay::backend::renderer::element::Kind::ScanoutCandidate
        );
        assert_eq!(
            scanout_candidate_kind(false),
            smithay::backend::renderer::element::Kind::Unspecified
        );
    }
}
