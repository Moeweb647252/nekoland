use super::*;
use nekoland_ui::OsdView;
use smithay::backend::renderer::Texture;

pub(super) struct OsdFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct OsdInput {
    view: OsdView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_osd(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<OsdFrame> {
    let osd_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::Osd>()
        .is_some_and(|osd| osd.visible);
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
    if !osd_visible || locked || power_off || !state.ui.fonts_loaded {
        return None;
    }
    let osd = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::Osd>()
        .cloned()
        .unwrap_or_default();
    let ui = state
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
    let density = nekoland_shell::ui::Density::resolve_popup_size(ui.size, touchscreen);
    let view = OsdView {
        density,
        text: osd.text,
        value: osd.value.map(nekoland_ui::HashF32),
        kind: osd.kind,
    };
    let color = nekoland_ui::parse_hex_color(&ui.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    let theme = nekoland_ui::Theme::resolve_ui(&ui, dark_bar);
    let content_size = nekoland_ui::osd_content_size(&view);
    let input = OsdInput {
        hash: osd_hash(&ui, &view, scale, dark_bar),
        view,
        density,
        scale,
        theme,
    };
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
            nekoland_shell::ui::SurfaceKind::Osd,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize OSD");
                return None;
            }
        }
    };
    let bar_height = state
        .ui
        .rect(output)
        .map(|rect| rect.height)
        .unwrap_or_else(|| nekoland_shell::ui::UiMetrics::of(density).bar_height as f64);
    let width = nekoland_ui::OSD_WIDTH as f64;
    let rect = ShellRect::new(
        (display_size.width - width - 8.0).max(0.0),
        (bar_height + 8.0).min(display_size.height),
        width,
        content_size.y.min(display_size.height as f32) as f64,
    );
    crate::bridge::set_ui_rect(state, entity, rect);
    refresh_osd_texture(state, output, entity, &input);
    osd_elements(state, entity, scale)
}

fn osd_hash(
    config: &nekoland_shell::config::UiConfig,
    view: &OsdView,
    scale: f64,
    dark_bar: bool,
) -> u64 {
    super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view,
        scale_bits: scale.to_bits(),
        dark_bar,
        style: super::ui_pipeline::UiStyleKey::new(config),
    })
}

/// Paint the OSD and sync the shell rect with the texture dimensions.
fn refresh_osd_texture(state: &mut Nekoland, output: Entity, entity: Entity, input: &OsdInput) {
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Osd,
    };
    let Some(result) = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: nekoland_ui::osd_content_size(&input.view),
            density: input.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "OSD",
        },
        |ui, icons, out| {
            nekoland_ui::paint_osd(ui, &input.view, icons, input.theme, out);
        },
    ) else {
        sync_osd_rect_with_texture(state, entity, input.scale);
        return;
    };
    let content = result.content;
    let painted_width = content.width().max(1.0) as f64;
    let painted_height = content.height().max(1.0) as f64;
    let current = state
        .ui
        .surface(entity)
        .map_or_else(ShellRect::default, |surface| surface.rect);
    let actual = ShellRect::new(current.x, current.y, painted_width, painted_height);
    crate::bridge::set_ui_rect(state, entity, actual);
    let _ = result.actions;
}

fn osd_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<OsdFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    // The shell's desired rect can be taller than the panel egui actually
    // painted (the estimate reserves rows that a compact OSD may not use).
    // Derive the composition size from the rastered texture so the last row
    // is never stretched; the origin stays shell-owned for anchoring.
    let rect = composited_rect_from_texture(surface.rect, texture.size(), scale);
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(rect, composite);
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    Some(OsdFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}

fn sync_osd_rect_with_texture(state: &mut Nekoland, entity: Entity, scale: f64) {
    let Some(size) = state
        .ui
        .surface(entity)
        .and_then(|surface| surface.texture().map(Texture::size))
    else {
        return;
    };
    let Some(surface) = state.ui.surface_mut(entity) else {
        return;
    };
    let rect = surface.rect;
    let actual = composited_rect_from_texture(rect, size, scale);
    surface.rect = actual;
    state.shell.set_ui_rect(entity, actual);
}

fn composited_rect_from_texture(
    current: ShellRect,
    size: smithay::utils::Size<i32, smithay::utils::Buffer>,
    scale: f64,
) -> ShellRect {
    ShellRect::new(
        current.x,
        current.y,
        f64::from(size.w.max(1)) / scale.max(0.1),
        f64::from(size.h.max(1)) / scale.max(0.1),
    )
}
