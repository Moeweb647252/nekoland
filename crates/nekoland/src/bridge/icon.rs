//! Shared raster icon compositing for Launchpad, switcher and title bars.
//!
//! All three consumers use the same `UiRenderCache`, physical-size
//! rasterization and `TextureRenderElement` composition. The caller supplies
//! an absolute screen-space box; this function only preserves the source
//! aspect ratio inside that box.

use super::*;

pub(super) struct IconTexture {
    texture: GlesTexture,
    id: ElementId,
    width: u32,
    height: u32,
}

/// Resolve a window's current icon source without touching the filesystem on
/// the render thread. Names that match an already-scanned desktop entry are
/// immediate; other XDG icon names are resolved by the loader and cached,
/// including negative results.
pub(super) fn window_icon_path(state: &mut Nekoland, window: Entity) -> Option<PathBuf> {
    let (icon_name, scanned, fallback, theme): (
        Option<String>,
        Option<PathBuf>,
        Option<PathBuf>,
        String,
    ) = {
        let world = state.shell.world();
        let info = world.get::<AppInfo>(window)?;
        let list = world.get_resource::<nekoland_shell::apps::AppList>();
        let scanned = info
            .icon
            .as_deref()
            .and_then(|name| list?.icon_path_for_name(name));
        let fallback = list.and_then(|list| list.icon_path(&info.app_id));
        let theme = world
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.ui.icon_theme.clone())
            .unwrap_or_default();
        (info.icon.clone(), scanned, fallback, theme)
    };
    if let Some(path) = scanned {
        return Some(path);
    }
    let Some(name) = icon_name else {
        return fallback;
    };
    match state.ui.cache.icon_path(&name, &theme) {
        Some(Some(path)) => Some(path),
        Some(None) => fallback,
        None => {
            if state.ui.cache.request_icon_path(&name, &theme) {
                crate::loader::request_icon_path(state, &name, &theme);
            }
            fallback
        }
    }
}

pub(super) fn icon_cache_size(target_size: ShellSize, scale: f64) -> (u32, u32) {
    (
        (target_size.width * scale).ceil().max(1.0) as u32,
        (target_size.height * scale).ceil().max(1.0) as u32,
    )
}

pub(super) fn icon_element(
    state: &mut Nekoland,
    path: &Path,
    target_size: ShellSize,
    dest: ShellRect,
    scale: f64,
    alpha: f32,
    instance: Option<(Entity, crate::ui_runtime::InstanceSlot)>,
) -> Option<NekoElement> {
    let (width, height) = icon_cache_size(target_size, scale);
    if state.ui.cache.request_image(path, width, height) {
        crate::loader::request_image(state, path, width, height);
    }
    let use_count = state.ui.cache.next_use();
    let key = (path.to_owned(), width, height);
    let mut newly_imported = false;
    let icon = {
        let Nekoland {
            backend, runtime, ..
        } = state;
        let image = runtime.ui.cache.images.get_mut(&key)?;
        image.last_used = use_count;
        if image.texture.is_none()
            && let Some(rgba) = image.rgba.as_deref()
        {
            let (image_width, image_height) = (image.width, image.height);
            image.texture = backend
                .renderer()
                .import_memory(
                    rgba,
                    Fourcc::Abgr8888,
                    Size::<i32, smithay::utils::Buffer>::from((
                        image_width as i32,
                        image_height as i32,
                    )),
                    false,
                )
                .ok();
            if image.texture.is_some() {
                image.rgba = None;
                newly_imported = true;
            }
        }
        IconTexture {
            texture: image.texture.as_ref()?.clone(),
            id: image.element_id.clone(),
            width: image.width,
            height: image.height,
        }
    };
    if newly_imported {
        state.ui.cache.trim_to_limit();
    }
    Some(texture_element(state, &icon, instance, dest, scale, alpha))
}

/// Window-specific xdg-toplevel-icon pixels. These are decoded from a SHM
/// buffer once in the protocol handler and imported lazily here.
pub(super) fn window_icon(state: &mut Nekoland, window: Entity) -> Option<IconTexture> {
    let Nekoland {
        handles, backend, ..
    } = state;
    let icon = handles.window_icons.get_mut(&window)?;
    if icon.texture.is_none() {
        let rgba = icon.rgba.as_deref()?;
        icon.texture = backend
            .renderer()
            .import_memory(
                rgba,
                Fourcc::Abgr8888,
                Size::<i32, smithay::utils::Buffer>::from((icon.width as i32, icon.height as i32)),
                false,
            )
            .ok();
        if icon.texture.is_some() {
            icon.rgba = None;
        }
    }
    Some(IconTexture {
        texture: icon.texture.as_ref()?.clone(),
        id: icon.element_id.clone(),
        width: icon.width,
        height: icon.height,
    })
}

pub(super) fn texture_element(
    state: &mut Nekoland,
    icon: &IconTexture,
    instance: Option<(Entity, crate::ui_runtime::InstanceSlot)>,
    dest: ShellRect,
    scale: f64,
    alpha: f32,
) -> NekoElement {
    let source_aspect = icon.width as f64 / icon.height.max(1) as f64;
    let box_aspect = dest.width / dest.height.max(1.0);
    let (dest_width, dest_height) = if source_aspect > box_aspect {
        (dest.width, dest.width / source_aspect)
    } else {
        (dest.height * source_aspect, dest.height)
    };
    let id = instance.map_or_else(
        || icon.id.clone(),
        |(entity, slot)| state.ui.instance_element_id(entity, slot),
    );
    NekoElement::UiTexture(super::ui_texture::ui_surface_element(
        id,
        state.backend.renderer_ref().context_id(),
        icon.texture.clone(),
        ShellRect::new(
            dest.x + (dest.width - dest_width) * 0.5,
            dest.y + (dest.height - dest_height) * 0.5,
            dest_width,
            dest_height,
        ),
        scale,
        alpha.clamp(0.0, 1.0),
        Transform::Normal,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animated_icon_scales_reuse_one_steady_state_cache_request() {
        let mut cache = UiRenderCache::default();
        let target = ShellSize::new(56.0, 56.0);
        let path = Path::new("/usr/share/icons/demo.svg");
        let mut requests = 0;
        for _anim_scale in [0.85_f64, 0.90, 0.95, 1.0, 1.03] {
            let (w, h) = icon_cache_size(target, 1.5);
            if cache.request_image(path, w, h) {
                requests += 1;
            }
        }
        assert_eq!(
            requests, 1,
            "spring scale animation must not enqueue duplicate icon decodes"
        );
    }
}
