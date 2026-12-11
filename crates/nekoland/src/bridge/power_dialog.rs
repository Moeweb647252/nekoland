use super::*;
use nekoland_ui::PowerDialogView;

pub(super) struct PowerDialogFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct PowerDialogInput {
    view: PowerDialogView,
    hash: u64,
    scale: f64,
    theme: nekoland_ui::Theme,
    display_size: ShellSize,
}

pub(super) fn build_power_dialog(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
) -> Option<PowerDialogFrame> {
    if !state.ui.fonts_loaded {
        return None;
    }
    let menu_open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::PowerMenu>()?
        .open
        && state
            .shell
            .world()
            .get_resource::<nekoland_shell::ui::PowerMenu>()
            .is_some_and(|menu| menu.output == Some(output));
    if !menu_open {
        return None;
    }
    let menu = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::PowerMenu>()?
        .clone();
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
        .unwrap_or_default();
    let density = nekoland_shell::ui::Density::resolve_popup_size(ui.size, true);
    let view = PowerDialogView {
        density,
        confirm: menu.confirm,
        focus: menu.focus,
        focus_visible: true,
    };
    let hash = super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &view,
        scale_bits: scale.to_bits(),
        dark_bar: true,
        style: super::ui_pipeline::UiStyleKey::new(&ui),
    });
    let theme = nekoland_ui::Theme::resolve_ui(&ui, true);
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
            nekoland_shell::ui::SurfaceKind::PowerDialog,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize power dialog");
                return None;
            }
        }
    };
    state.ui.power_dim_buffer.resize((
        display_size.width.round().max(1.0) as i32,
        display_size.height.round().max(1.0) as i32,
    ));
    refresh_power_dialog(
        state,
        output,
        entity,
        &PowerDialogInput {
            view,
            hash,
            scale,
            theme,
            display_size,
        },
    );
    power_dialog_elements(state, entity, scale)
}

fn refresh_power_dialog(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &PowerDialogInput,
) {
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::PowerDialog,
    };
    let Some(result) = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: nekoland_ui::power_dialog_content_size(&input.view),
            density: input.view.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "power dialog",
        },
        |ui, icons, out| {
            nekoland_ui::paint_power_dialog(ui, &input.view, icons, input.theme, out);
        },
    ) else {
        return;
    };
    let content = result.content;
    if !content.is_positive() {
        return;
    }
    let width = content.width().max(1.0) as f64;
    let height = content.height().max(1.0) as f64;
    let actual = ShellRect::new(
        ((input.display_size.width - width) * 0.5).max(0.0),
        ((input.display_size.height - height) * 0.5).max(0.0),
        width,
        height,
    );
    crate::bridge::set_ui_rect(state, entity, actual);
}

fn power_dialog_elements(
    state: &mut Nekoland,
    entity: Entity,
    scale: f64,
) -> Option<PowerDialogFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let opacity = composite.opacity.0.clamp(0.0, 1.0);
    let dim = SolidColorRenderElement::from_buffer(
        &state.ui.power_dim_buffer,
        Point::from((0, 0)),
        scale,
        opacity,
        smithay::backend::renderer::element::Kind::Unspecified,
    );
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        opacity,
        Transform::Flipped180,
    );
    Some(PowerDialogFrame {
        elements: vec![dim.into(), NekoElement::UiTexture(element)],
    })
}
