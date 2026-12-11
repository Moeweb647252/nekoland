use super::*;
use egui::Vec2;
use nekoland_ui::OskView;

pub(super) struct OskFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct OskInput {
    view: OskView,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_osk(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<OskFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    if !state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| osk.visible)
    {
        return None;
    }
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
    if power_off {
        return None;
    }
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()?
        .clone();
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
    let density = nekoland_shell::ui::Density::resolve_size(ui.size, touchscreen);
    let screen = ShellRect::new(0.0, 0.0, display_size.width, display_size.height);
    let geometry = nekoland_shell::osk::geometry(screen, &osk);
    let hit = osk_hit_rect(&geometry, osk.alternate.as_ref());
    let bounds = osk_bounds(display_size, &geometry, osk.alternate.as_ref());
    let modifiers = osk.typed_modifiers();
    let view = OskView {
        width: nekoland_ui::HashF32(bounds.width as f32),
        height: nekoland_ui::HashF32(bounds.height as f32),
        form: osk.form,
        keyboard: shift_rect(geometry.keyboard, bounds),
        panels: geometry
            .panels
            .iter()
            .map(|panel| shift_rect(*panel, bounds))
            .collect(),
        candidate: shift_rect(geometry.candidate, bounds),
        drag: shift_rect(geometry.drag, bounds),
        form_button: shift_rect(geometry.form_button, bounds),
        form_options: geometry
            .form_options
            .iter()
            .map(|option| nekoland_shell::osk::OskFormOption {
                form: option.form,
                rect: shift_rect(option.rect, bounds),
            })
            .collect(),
        keys: geometry
            .keys
            .iter()
            .map(|key| nekoland_shell::osk::OskKeyVisual {
                id: key.id,
                rect: shift_rect(key.rect, bounds),
                label: key.label.clone(),
                pressed: key.pressed,
            })
            .collect(),
        pressed: osk.pressed,
        alternate: osk.alternate.map(|mut alternate| {
            alternate.anchor = shift_rect(alternate.anchor, bounds);
            alternate
        }),
        candidates: osk.candidates,
        candidate_selected: osk.candidate_selected,
        ime_name: osk.ime_name,
        modifiers,
        sensitive: osk.sensitive,
    };
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .is_none_or(|luma| luma < 140);
    let theme = nekoland_ui::Theme::resolve_ui(&ui, dark_bar);
    let entity = ensure_osk_surface(state, output, bounds, hit)?;
    let hash = super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &view,
        scale_bits: scale.to_bits(),
        dark_bar,
        style: super::ui_pipeline::UiStyleKey::new(&ui),
    });
    let input = OskInput {
        view,
        hash,
        density,
        scale,
        theme,
    };
    refresh_osk(state, output, entity, &input);
    osk_elements(state, entity, scale)
}

fn ensure_osk_surface(
    state: &mut Nekoland,
    output: Entity,
    bounds: ShellRect,
    hit: ShellRect,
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
            nekoland_shell::ui::SurfaceKind::Osk,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize on-screen keyboard");
                return None;
            }
        }
    };
    crate::bridge::set_ui_rect(state, entity, bounds);
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.hit_rect = Some(hit);
    }
    Some(entity)
}

fn osk_hit_rect(
    geometry: &nekoland_shell::osk::OskGeometry,
    alternate: Option<&nekoland_shell::osk::AlternatePopup>,
) -> ShellRect {
    let mut hit = geometry.keyboard;
    for option in &geometry.form_options {
        hit = union(hit, option.rect);
    }
    if let Some(alternate) = alternate {
        let width = (alternate.options.len() as f64 * 52.0).max(120.0);
        let anchor = alternate.anchor;
        hit = union(
            hit,
            ShellRect::new(anchor.x, anchor.y - 8.0 - 48.0, width, 48.0),
        );
    }
    hit
}

fn osk_bounds(
    display_size: ShellSize,
    geometry: &nekoland_shell::osk::OskGeometry,
    alternate: Option<&nekoland_shell::osk::AlternatePopup>,
) -> ShellRect {
    let mut bounds = geometry.keyboard;
    for panel in &geometry.panels {
        bounds = union(bounds, *panel);
    }
    for option in &geometry.form_options {
        bounds = union(
            bounds,
            ShellRect::new(
                option.rect.x - 4.0,
                option.rect.y - 4.0,
                option.rect.width + 8.0,
                option.rect.height + 8.0,
            ),
        );
    }
    if let Some(alternate) = alternate {
        let width = (alternate.options.len() as f64 * 52.0).max(120.0);
        let anchor = alternate.anchor;
        bounds = union(
            bounds,
            ShellRect::new(anchor.x, anchor.y - 8.0 - 48.0, width, 96.0),
        );
    }
    let left = (bounds.x - 2.0).floor().max(0.0);
    let top = (bounds.y - 2.0).floor().max(0.0);
    let right = (bounds.x + bounds.width + 2.0)
        .ceil()
        .min(display_size.width);
    let bottom = (bounds.y + bounds.height + 2.0)
        .ceil()
        .min(display_size.height);
    ShellRect::new(left, top, (right - left).max(1.0), (bottom - top).max(1.0))
}

fn shift_rect(rect: ShellRect, origin: ShellRect) -> ShellRect {
    ShellRect::new(
        rect.x - origin.x,
        rect.y - origin.y,
        rect.width,
        rect.height,
    )
}

fn union(a: ShellRect, b: ShellRect) -> ShellRect {
    let left = a.x.min(b.x);
    let top = a.y.min(b.y);
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    ShellRect::new(left, top, right - left, bottom - top)
}

fn refresh_osk(state: &mut Nekoland, output: Entity, entity: Entity, input: &OskInput) {
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Osk,
    };
    let _ = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: Vec2::new(input.view.width.0, input.view.height.0),
            density: input.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "on-screen keyboard",
        },
        |ui, icons, out| {
            nekoland_ui::paint_osk(ui, &input.view, input.density, input.theme, icons, out);
        },
    );
}

fn osk_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<OskFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let rect = surface.rect;
    Some(OskFrame {
        elements: vec![NekoElement::UiTexture(
            super::ui_texture::ui_surface_element(
                surface.element_id.clone(),
                context_id,
                texture,
                rect,
                scale,
                1.0,
                Transform::Flipped180,
            ),
        )],
    })
}
