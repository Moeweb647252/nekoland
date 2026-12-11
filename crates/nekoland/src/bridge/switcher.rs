use super::*;
use nekoland_ui::{SwitcherEntry, SwitcherView};

pub(super) struct SwitcherFrame {
    pub(super) elements: Vec<NekoElement>,
}

#[allow(clippy::too_many_lines)]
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
    let stage = state
        .shell
        .world()
        .get::<OutputStage>(output)
        .map(|stage| stage.0.clone())?;
    let windows: Vec<_> = stage
        .recents
        .iter()
        .flat_map(|item| item.windows())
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
    let mut entries = Vec::with_capacity(windows.len());
    for window in windows {
        let info = state
            .shell
            .world()
            .get::<AppInfo>(window)
            .cloned()
            .unwrap_or_default();
        entries.push(SwitcherEntry {
            window,
            title: if info.title.is_empty() {
                info.app_id.clone()
            } else {
                info.title
            },
            app_id: info.app_id,
            icon: info.icon,
            icon_path: super::icon::window_icon_path(state, window),
        });
    }
    let view = SwitcherView {
        width: nekoland_ui::HashF32(surface.rect.width as f32),
        height: nekoland_ui::HashF32(surface.rect.height as f32),
        density: surface.density,
        selected: switcher.selected,
        entries,
    };
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
        .unwrap_or_default();
    let hash = super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &view,
        scale_bits: scale.to_bits(),
        dark_bar: true,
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
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    if needs_ui {
        let theme = nekoland_ui::Theme::resolve_ui(&ui, true);
        refresh_switcher(state, output, entity, &view, theme, hash, scale);
    }
    let slots = state
        .ui
        .surface(entity)
        .map_or_else(Vec::new, |surface| surface.rendered.slots.clone());
    Some(switcher_frame(state, output, entity, &slots, scale))
}

fn switcher_frame(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    slots: &[nekoland_ui::SwitcherSlot],
    scale: f64,
) -> SwitcherFrame {
    let Some(main) = switcher_elements(state, entity, scale) else {
        return SwitcherFrame {
            elements: Vec::new(),
        };
    };
    let mut elements = switcher_previews(state, output, slots, scale);
    elements.extend(switcher_icons(state, output, slots, scale));
    elements.extend(main.elements);
    SwitcherFrame { elements }
}

fn switcher_icons(
    state: &mut Nekoland,
    output: Entity,
    slots: &[nekoland_ui::SwitcherSlot],
    scale: f64,
) -> Vec<NekoElement> {
    let Some((entity, surface)) = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.kind == nekoland_shell::ui::SurfaceKind::Switcher
                        && surface.output == output
                })
                .map(|(entity, surface)| (entity, surface.clone()))
        })
    else {
        return Vec::new();
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let origin = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let composite_scale = f64::from(composite.scale.0).max(1e-4);
    let mut elements = Vec::new();
    for slot in slots {
        let icon = slot.icon;
        let target_size = ShellSize::new(f64::from(icon.width()), f64::from(icon.height()));
        let dest = ShellRect::new(
            origin.x + f64::from(icon.min.x) * composite_scale,
            origin.y + f64::from(icon.min.y) * composite_scale,
            target_size.width * composite_scale,
            target_size.height * composite_scale,
        );
        if let Some(window_icon) = super::icon::window_icon(state, slot.window) {
            elements.push(super::icon::texture_element(
                state,
                &window_icon,
                Some((slot.window, crate::ui_runtime::InstanceSlot::SwitcherIcon)),
                dest,
                scale,
                composite.opacity.0,
            ));
            continue;
        }
        let Some(path) = super::icon::window_icon_path(state, slot.window) else {
            continue;
        };
        if let Some(element) = super::icon_element(
            state,
            &path,
            target_size,
            dest,
            scale,
            composite.opacity.0,
            Some((slot.window, crate::ui_runtime::InstanceSlot::SwitcherIcon)),
        ) {
            elements.push(element);
        }
    }
    elements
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
    let density = view.density;
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::Switcher,
    };
    let result = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: view.size(),
            density,
            theme,
            scale,
            hash,
            label: "switcher",
        },
        |ui, _icons, out| nekoland_ui::paint_switcher(ui, view, theme, out),
    );
    let _ = result;
}

fn switcher_elements(state: &mut Nekoland, entity: Entity, scale: f64) -> Option<SwitcherFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let rect = surface.rect;
    Some(SwitcherFrame {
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

fn switcher_previews(
    state: &mut Nekoland,
    output: Entity,
    slots: &[nekoland_ui::SwitcherSlot],
    scale: f64,
) -> Vec<NekoElement> {
    let mut elements = Vec::new();
    let clipped_surface = state
        .ui
        .effects
        .as_ref()
        .and_then(|effects| effects.clipped_surface().cloned());
    let renderer = state.backend.renderer();
    let Some((surface_entity, surface)) = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.kind == nekoland_shell::ui::SurfaceKind::Switcher
                        && surface.output == output
                })
                .map(|(entity, surface)| (entity, surface.clone()))
        })
    else {
        return elements;
    };
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), surface_entity);
    let origin = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    for slot in slots {
        let Some(handle) = state.handles.windows.get(&slot.window).cloned() else {
            continue;
        };
        let geometry = handle.geometry();
        if geometry.size.w <= 0 || geometry.size.h <= 0 {
            continue;
        }
        let preview = slot.thumbnail;
        let preview = ShellRect::new(
            origin.x + f64::from(preview.min.x),
            origin.y + f64::from(preview.min.y),
            f64::from(preview.width()).max(1.0),
            f64::from(preview.height()).max(1.0),
        );
        let crop = super::frame::physical_ui_rect(preview, scale);
        let origin = Point::<i32, Physical>::from((crop.loc.x, crop.loc.y));
        let rendered: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            handle.render_elements(renderer, origin, scale.into(), 1.0);
        let reference = Rectangle::new(
            Point::<i32, Physical>::from((0, 0)),
            Size::<i32, Physical>::from((
                (geometry.size.w as f64 * scale).round() as i32,
                (geometry.size.h as f64 * scale).round() as i32,
            )),
        );
        let fit = (crop.size.w as f64 / reference.size.w as f64)
            .min(crop.size.h as f64 / reference.size.h as f64);
        if let Some(program) = clipped_surface.as_ref()
            && fit > 0.0
        {
            let geometry = Rectangle::<f64, Logical>::new(
                Point::from((crop.loc.x as f64 / scale, crop.loc.y as f64 / scale)),
                Size::from((geometry.size.w as f64, geometry.size.h as f64)),
            );
            let radius = (12.0 / (scale * fit))
                .clamp(0.0, geometry.size.w.min(geometry.size.h) * 0.5)
                as f32;
            let rounded = rendered.into_iter().map(|element| {
                super::ClippedSurfaceRenderElement::new(
                    element,
                    Scale::from(scale),
                    geometry,
                    program.clone(),
                    [radius; 4],
                )
            });
            let constrained = constrain_render_elements(
                rounded,
                origin,
                crop,
                reference,
                ConstrainScaleBehavior::Fit,
                ConstrainAlign::CENTER,
                scale,
            )
            .map(NekoElement::PreviewRounded);
            elements.extend(constrained);
        } else {
            let constrained = constrain_render_elements(
                rendered,
                origin,
                crop,
                reference,
                ConstrainScaleBehavior::Fit,
                ConstrainAlign::CENTER,
                scale,
            )
            .map(NekoElement::Preview);
            elements.extend(constrained);
        }
    }
    elements
}
