use super::*;
use nekoland_ui::BannerView;

pub(super) struct BannerFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct BannerInput {
    view: BannerView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_banner(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<BannerFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let banner_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationBanner>()?
        .visible_on(output);
    if !banner_visible {
        return None;
    }
    let banner = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationBanner>()?
        .clone();
    let notification = banner.notification?;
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
    let dark = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .is_none_or(|luma| luma < 140);
    let theme = nekoland_ui::Theme::resolve_ui(&ui, dark);
    let view = BannerView {
        density,
        notification,
        hovered: banner.hovered,
        touchscreen,
    };
    let hash = super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &view,
        scale_bits: scale.to_bits(),
        dark_bar: dark,
        style: super::ui_pipeline::UiStyleKey::new(&ui),
    });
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
            nekoland_shell::ui::SurfaceKind::Banner,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize notification banner");
                return None;
            }
        }
    };
    let input = BannerInput {
        view,
        hash,
        density,
        scale,
        theme,
    };
    refresh_banner(state, output, entity, &input);
    let rect = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.output == output
                        && surface.kind == nekoland_shell::ui::SurfaceKind::Banner
                })
                .map(|(_, surface)| surface.rect)
        })
        .unwrap_or_else(|| {
            ShellRect::new(
                (display_size.width - 360.0 - 8.0).max(0.0),
                (nekoland_shell::ui::UiMetrics::of(density).bar_height as f64 + 8.0)
                    .min(display_size.height),
                360.0_f64.min((display_size.width - 16.0).max(1.0)),
                1.0,
            )
        });
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.rect = rect;
    }
    banner_elements(state, entity, scale)
}

fn refresh_banner(state: &mut Nekoland, output: Entity, entity: Entity, input: &BannerInput) {
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Banner,
    };
    let Some(result) = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: nekoland_ui::banner_content_size(&input.view),
            density: input.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "notification banner",
        },
        |ui, _icons, out| {
            nekoland_ui::paint_banner(ui, &input.view, input.theme, out);
        },
    ) else {
        return;
    };
    let content = result.content;
    let current = state
        .ui
        .surface(entity)
        .map_or_else(ShellRect::default, |surface| surface.rect);
    let actual = ShellRect::new(
        current.x,
        current.y,
        content.width().max(1.0) as f64,
        content.height().max(1.0) as f64,
    );
    crate::bridge::set_ui_rect(state, entity, actual);
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.rect = actual;
    }
}

fn banner_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<BannerFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    Some(BannerFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}
