use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::Duration,
};

use smithay::{
    backend::{
        allocator::Fourcc,
        input::{ButtonState, InputTime, KeyState},
        renderer::{
            Bind, Color32F, ExportMem, ImportMem, Renderer,
            element::{
                AsRenderElements, Id as ElementId,
                solid::SolidColorRenderElement,
                surface::WaylandSurfaceRenderElement,
                texture::TextureRenderElement,
                utils::{
                    ConstrainAlign, ConstrainScaleBehavior, CropRenderElement,
                    RelocateRenderElement, RescaleRenderElement, constrain_render_elements,
                },
            },
            gles::{GlesRenderer, GlesTexture},
        },
    },
    desktop::{LayerSurface, Window, WindowSurfaceType, layer_map_for_output},
    input::{
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
        touch::{DownEvent, MotionEvent as TouchMotionEvent, UpEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Physical, Point, Rectangle, Scale, Serial, Size, Transform},
    wayland::{seat::WaylandFocus, shell::wlr_layer::Layer as LayerShellLayer},
};

use crate::backend::Backend;
use bevy_ecs::prelude::{Entity, With, Without};
use nekoland_ipc::InjectCommand;
use nekoland_shell::{
    components::*,
    geometry::{Point as ShellPoint, Rect as ShellRect, Size as ShellSize},
    gesture::{TouchPhase, TouchSlot},
    ops::TimerKey,
    stage::{StageKind, StageMode},
    ui,
};

pub(crate) fn decoration_mode(
    decoration: Decoration,
) -> smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode
{
    use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode;
    match decoration {
        Decoration::Client => Mode::ClientSide,
        Decoration::Server => Mode::ServerSide,
    }
}

use crate::state::Nekoland;

mod app;
mod banner;
mod control_center;
pub(crate) mod cursor;
mod dbus_bridge;
mod debug_runtime;
mod frame;
mod gesture;
mod icon;
mod ime_state;
mod input;
mod input_device;
mod input_state;
mod ipc;
mod launchpad;
mod libinput_config;
mod menu;
mod notification;
mod notification_center;
mod ops;
mod osd;
mod osk;
mod osk_bridge;
mod output_init;
mod output_runtime;
mod output_state;
mod power_bridge;
mod power_dialog;
mod power_state;
mod render;
mod runtime_bridge;
mod session_state;
mod switcher;
mod system_state;
mod title_bar;
mod top_bar;
mod touch;
mod transaction_state;
mod ui_actions;
mod ui_input;
mod ui_pipeline;
mod ui_surface;
mod ui_texture;
mod virtual_pad;
mod window;
mod window_list;

pub(crate) use app::{application_environment, run_startup_services};
use app::{inject_keysym_name, inject_text, resolve_keycode};
use banner::build_banner;
use control_center::build_control_center;
use dbus_bridge::{InternalEdit, edit_internal_field, show_osd};
pub(crate) use dbus_bridge::{
    handle_dbus_event, refresh_fcitx_availability, show_system_prompt, sync_accelerometer,
    sync_fcitx_osk_mode,
};
pub(crate) use debug_runtime::DebugRuntime;
use frame::{visible_layers, visible_windows, window_content_offset, window_intersects_output};
use gesture::note_window_interaction;
pub(crate) use gesture::{focus_under, tablet_focus_under};
pub(crate) use gesture::{
    pointer_axis_from_touchpad, pointer_button_from_touchpad, pointer_click_from_touchpad,
    pointer_motion_from_touchpad,
};
use icon::icon_element;
pub(crate) use ime_state::ImeRuntime;
pub(crate) use input::{
    handle_key_binding, inject, inject_pointer_axis, inject_pointer_button, inject_pointer_motion,
    parse_bindings, process_input_event, validate_runtime_bindings,
};
use input::{inject_sensor, millis_u32};
pub(crate) use input_state::{InputState, ParsedBinding};
use launchpad::build_launchpad;
pub(crate) use libinput_config::scroll_factor_for;
pub(crate) use libinput_config::{DeviceSetting, PointerKind};
use notification::apply_notification;
use notification_center::build_notification_center;
pub(crate) use ops::apply_update;
use osd::build_osd;
use osk::build_osk;
pub(crate) use osk_bridge::{apply_osk_outcome, osk_long_press};
pub(crate) use output_init::{OutputsInit, create_outputs};
pub(crate) use output_runtime::OutputRuntime;
use power_bridge::{confirm_lock_after_render, set_backlight};
pub(crate) use power_bridge::{locker_configured, start_locker};
use power_dialog::build_power_dialog;
pub(crate) use power_state::{LockRuntime, PowerState};
use render::render_output;
pub(crate) use render::{
    capture_rotation_frame, complete_estimated_vblank, copy_texture_to_dmabuf, present_drm_vblank,
    present_headless_vblank, reset_redraw, screenshot,
};
pub(crate) use rotation::RotationAnimation;
pub(crate) use runtime_bridge::{
    arm_clock_timer, log_keyboard_focus, process_activity, update_idle_inhibition,
};
pub(crate) use session_state::SessionRuntime;
use switcher::build_switcher;
pub(crate) use system_state::SystemRuntime;
use title_bar::build_title_bars;
use top_bar::build_top_bar;
pub(crate) use top_bar::{format_clock, minute_precision};
pub(crate) use touch::{
    inject_touch, touch_cancel_all, touch_cancel_on_state, touch_down_on, touch_motion_on,
    touch_up_on,
};
pub(crate) use transaction_state::{PendingRotation, TransactionRuntime};
pub(crate) use ui_actions::process_pending_ui_actions;
pub(crate) use ui_input::{key_event_to, text_event_to, touch_long_press};
use ui_texture::UiTextureElement;
use virtual_pad::build_virtual_pad;
pub(crate) use virtual_pad::inject_event as inject_virtual_pad_event;
pub(crate) use window::{
    close_window, finish_pending_rotation, focus_window, move_window, request_rotation,
    rotate_output, set_fullscreen, set_output_power, update_foreign_toplevel,
};
use window_list::build_window_list;

fn set_ui_rect(state: &mut Nekoland, entity: Entity, rect: ShellRect) {
    state.shell.set_ui_rect(entity, rect);
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.rect = rect;
    }
}

mod clipped_surface;
mod rotation;
mod rotation_element;
use clipped_surface::ClippedSurfaceRenderElement;

smithay::backend::renderer::element::render_elements! {
    pub NekoElement<=GlesRenderer>;
    Surface = WaylandSurfaceRenderElement<GlesRenderer>,
    Scaled = RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
    Clipped = ClippedSurfaceRenderElement,
    ClippedScaled = RescaleRenderElement<ClippedSurfaceRenderElement>,
    UiTexture = UiTextureElement,
    Cursor = smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement<GlesRenderer>,
    Title = RescaleRenderElement<RelocateRenderElement<TextureRenderElement<GlesTexture>>>,
    UiTextureClipped = CropRenderElement<UiTextureElement>,
    Preview = CropRenderElement<RelocateRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>>>,
    PreviewRounded = CropRenderElement<RelocateRenderElement<RescaleRenderElement<ClippedSurfaceRenderElement>>>,
    Solid = SolidColorRenderElement,
    Shader = RelocateRenderElement<smithay::backend::renderer::gles::element::PixelShaderElement>,
    Rotation = rotation_element::RotationElement,
}

pub struct PendingPresentation {
    feedback: smithay::desktop::utils::OutputPresentationFeedback,
    time: Duration,
    refresh: Duration,
    seq: u64,
}

#[derive(Default)]
pub struct TouchGestures {
    forwarded: HashSet<TouchSlot>,
}

impl TouchGestures {
    pub(crate) fn forget(&mut self, slot: TouchSlot) {
        self.forwarded.remove(&slot);
    }
}

/// 07 §3.1: the wallpaper fill mode and background color are part of the
/// image identity, so a reload that changes them re-decodes instead of
/// reusing the old texture.
pub(crate) type ImageKey = (PathBuf, u32, u32, Option<crate::loader::ImageVariant>);

pub struct UiRenderCache {
    images: HashMap<ImageKey, CachedImage>,
    image_luma: HashMap<PathBuf, u8>,
    pending_images: HashSet<ImageKey>,
    wallpaper_images: HashSet<PathBuf>,
    icon_paths: HashMap<(String, String), Option<PathBuf>>,
    pending_icon_paths: HashSet<(String, String)>,
    use_counter: u64,
    icon_limit_bytes: u64,
    pub top_bar_id: Option<ElementId>,
}

impl Default for UiRenderCache {
    fn default() -> Self {
        Self::with_limit_bytes(
            u64::from(nekoland_config::DebugConfig::default().icon_cache_mb) * 1024 * 1024,
        )
    }
}

struct CachedImage {
    texture: Option<GlesTexture>,
    width: u32,
    height: u32,
    rgba: Option<Vec<u8>>,
    last_used: u64,
    element_id: ElementId,
    opaque: bool,
}

impl UiRenderCache {
    pub fn new(icon_limit_mb: u32) -> Self {
        Self::with_limit_bytes(u64::from(icon_limit_mb) * 1024 * 1024)
    }

    fn with_limit_bytes(icon_limit_bytes: u64) -> Self {
        Self {
            images: HashMap::new(),
            image_luma: HashMap::new(),
            pending_images: HashSet::new(),
            wallpaper_images: HashSet::new(),
            icon_paths: HashMap::new(),
            pending_icon_paths: HashSet::new(),
            use_counter: 0,
            icon_limit_bytes,
            top_bar_id: None,
        }
    }

    pub fn set_limit_mb(&mut self, icon_limit_mb: u32) {
        self.icon_limit_bytes = u64::from(icon_limit_mb) * 1024 * 1024;
    }

    pub fn accept_image(&mut self, image: crate::loader::DecodedImage) -> bool {
        let key = (
            image.path,
            image.requested.0,
            image.requested.1,
            image.variant,
        );
        if !self.pending_images.remove(&key) {
            return false;
        }
        self.image_luma.insert(
            key.0.clone(),
            top_strip_luma(&image.rgba, image.width, image.height),
        );
        let key_for_luma = key.0.clone();
        self.images.insert(
            key,
            CachedImage {
                texture: None,
                width: image.width,
                height: image.height,
                rgba: Some(image.rgba),
                last_used: 0,
                element_id: ElementId::new(),
                opaque: false,
            },
        );
        self.evict_luma_unless_referenced(&key_for_luma);
        true
    }

    /// A decode failure is terminal for this request, not for the image:
    /// remove the pending marker so a later redraw can retry after the file
    /// appears or is fixed.
    pub fn reject_image(&mut self, path: &Path, requested: (u32, u32)) {
        self.pending_images.retain(|(pending, width, height, _)| {
            !(pending == path && *width == requested.0.max(1) && *height == requested.1.max(1))
        });
        self.evict_luma_unless_referenced(path);
    }

    pub fn accept_wallpaper_image(&mut self, image: crate::loader::DecodedImage) -> bool {
        let key = (
            image.path.clone(),
            image.requested.0,
            image.requested.1,
            image.variant,
        );
        if !self.pending_images.remove(&key) {
            return false;
        }
        let incoming_base = wallpaper_base_path(&key.0);
        // A new wallpaper replaces every older one, including the same path
        // decoded with a different size, fill mode or background.
        let stale_paths: Vec<PathBuf> = self
            .wallpaper_images
            .iter()
            .filter(|path| {
                wallpaper_base_path(path) != incoming_base || {
                    let variant = key.3;
                    self.images
                        .keys()
                        .any(|wanted| wanted.0 == **path && wanted.3 != variant)
                }
            })
            .cloned()
            .collect();
        self.pending_images
            .retain(|(path, _, _, _)| !stale_paths.contains(path));
        self.images
            .retain(|(path, _, _, _), _| !stale_paths.contains(path));
        self.wallpaper_images
            .retain(|path| wallpaper_base_path(path) == incoming_base);
        for path in &stale_paths {
            self.evict_luma_unless_referenced(path);
        }
        self.wallpaper_images.insert(key.0.clone());
        if !is_blurred_wallpaper_path(&key.0) {
            self.image_luma.insert(
                key.0.clone(),
                top_strip_luma(&image.rgba, image.width, image.height),
            );
        }
        self.images.insert(
            key,
            CachedImage {
                texture: None,
                width: image.width,
                height: image.height,
                rgba: Some(image.rgba),
                last_used: 0,
                element_id: ElementId::new(),
                opaque: true,
            },
        );
        true
    }

    /// Drop the top-strip luma entry when no decoded image for that path is
    /// resident. Wallpaper luma is small, but following the same lifecycle as
    /// the texture keys avoids unbounded path-key growth.
    fn evict_luma_unless_referenced(&mut self, path: &Path) {
        let referenced = self
            .images
            .keys()
            .any(|(candidate, _, _, _)| candidate == path);
        if !referenced {
            self.image_luma.remove(path);
        }
    }

    /// Drop decoded images whose import failed and no longer have data to
    /// retry. Requests still in flight are not "unreachable": dropping them
    /// would make the next frame request the same image again before the
    /// loader can deliver it.
    pub fn evict(&mut self) {
        self.images
            .retain(|_, image| image.rgba.is_some() || image.texture.is_some());
        self.image_luma.retain(|path, _| {
            self.images
                .keys()
                .any(|(candidate, _, _, _)| candidate == path)
                || self
                    .pending_images
                    .iter()
                    .any(|(candidate, _, _, _)| candidate == path)
        });
    }

    pub fn trim_to_limit(&mut self) {
        let mut resident = self.icon_bytes();
        if resident <= self.icon_limit_bytes {
            return;
        }
        let mut entries: Vec<_> = self
            .images
            .iter()
            .filter(|((path, _, _, _), _)| !self.wallpaper_images.contains(path))
            .map(|(key, image)| (image.last_used, key.clone()))
            .collect();
        entries.sort_unstable_by_key(|(last_used, _)| *last_used);
        for (_, key) in entries {
            if resident <= self.icon_limit_bytes {
                break;
            }
            if let Some(image) = self.images.remove(&key) {
                resident = resident.saturating_sub(image.bytes());
                self.evict_luma_unless_referenced(&key.0);
            }
        }
    }

    fn next_use(&mut self) -> u64 {
        self.use_counter = self.use_counter.saturating_add(1);
        self.use_counter
    }

    fn touch_image(&mut self, key: &ImageKey, use_count: u64) -> Option<&mut CachedImage> {
        let image = self.images.get_mut(key)?;
        image.last_used = use_count;
        Some(image)
    }

    /// Resident size of the decoded wallpapers, exposed in `dump` so tests
    /// can tell when the loader finished a mode/color variant (07 §3.1).
    pub fn wallpaper_bytes(&self) -> u64 {
        self.images
            .iter()
            .filter(|((path, _, _, _), _)| self.wallpaper_images.contains(path))
            .map(|(_, image)| image.bytes())
            .sum()
    }

    pub fn icon_bytes(&self) -> u64 {
        self.images
            .iter()
            .filter(|((path, _, _, _), _)| !self.wallpaper_images.contains(path))
            .map(|(_, image)| image.bytes())
            .sum()
    }
}

impl CachedImage {
    fn bytes(&self) -> u64 {
        self.width as u64 * self.height as u64 * 4
    }
}

/// Touch one resident image and, if it has not been imported yet, upload it
/// in place. Hits only update the LRU; trimming runs only after a new import
/// (13 R-PERF-5/R-PERF-10).
pub(crate) fn cached_image_texture(
    cache: &mut UiRenderCache,
    renderer: &mut GlesRenderer,
    path: &Path,
    width: u32,
    height: u32,
    variant: Option<crate::loader::ImageVariant>,
) -> Option<(GlesTexture, ElementId, u32, u32)> {
    let use_count = cache.next_use();
    let key = (path.to_owned(), width, height, variant);
    let image = cache.touch_image(&key, use_count)?;
    if let Some(texture) = image.texture.as_ref() {
        return Some((
            texture.clone(),
            image.element_id.clone(),
            image.width,
            image.height,
        ));
    }
    let rgba = image.rgba.take()?;
    let format = if image.opaque {
        Fourcc::Xbgr8888
    } else {
        Fourcc::Abgr8888
    };
    let (image_width, image_height) = (image.width, image.height);
    let texture = match renderer.import_memory(
        &rgba,
        format,
        Size::<i32, smithay::utils::Buffer>::from((image_width as i32, image_height as i32)),
        false,
    ) {
        Ok(texture) => texture,
        Err(_) => {
            image.rgba = Some(rgba);
            return None;
        }
    };
    image.texture = Some(texture.clone());
    let element_id = image.element_id.clone();
    let (image_width, image_height) = (image.width, image.height);
    // The texture now marks this key resident; a single trim after a fresh
    // import is enough, and hits above never scan the table.
    cache.trim_to_limit();
    Some((texture, element_id, image_width, image_height))
}

impl UiRenderCache {
    pub fn wallpaper_luma(&self, path: &Path) -> Option<u8> {
        self.image_luma.get(path).copied()
    }

    pub(crate) fn request_image_with_variant(
        &mut self,
        path: &Path,
        width: u32,
        height: u32,
        variant: Option<crate::loader::ImageVariant>,
    ) -> bool {
        let key = (path.to_path_buf(), width.max(1), height.max(1), variant);
        if self.images.contains_key(&key) || self.pending_images.contains(&key) {
            return false;
        }
        self.pending_images.insert(key);
        true
    }

    #[cfg(test)]
    pub(crate) fn request_image(&mut self, path: &Path, width: u32, height: u32) -> bool {
        self.request_image_with_variant(path, width, height, None)
    }

    pub(crate) fn icon_path(&self, name: &str, theme: &str) -> Option<Option<PathBuf>> {
        self.icon_paths
            .get(&(name.to_owned(), theme.to_owned()))
            .cloned()
    }

    pub(crate) fn request_icon_path(&mut self, name: &str, theme: &str) -> bool {
        let key = (name.to_owned(), theme.to_owned());
        if self.icon_paths.contains_key(&key) || self.pending_icon_paths.contains(&key) {
            return false;
        }
        self.pending_icon_paths.insert(key);
        true
    }

    pub(crate) fn accept_icon_path(
        &mut self,
        name: String,
        theme: String,
        path: Option<PathBuf>,
    ) -> bool {
        let key = (name, theme);
        if !self.pending_icon_paths.remove(&key) {
            return false;
        }
        self.icon_paths.insert(key, path);
        true
    }

    pub(crate) fn clear_icon_paths(&mut self) {
        self.icon_paths.clear();
        self.pending_icon_paths.clear();
    }
}

#[cfg(test)]
mod image_cache_tests {
    use super::*;

    fn image(path: &str, width: u32, height: u32) -> crate::loader::DecodedImage {
        crate::loader::DecodedImage {
            path: PathBuf::from(path),
            variant: None,
            requested: (width, height),
            width,
            height,
            rgba: vec![0; (width as usize) * (height as usize) * 4],
        }
    }

    #[test]
    fn evict_drops_rgba_and_luma_for_unreachable_images() {
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image(Path::new("/missing.png"), 8, 8));
        assert!(!cache.accept_image(image("/stale.png", 8, 8)));
        assert_eq!(cache.icon_bytes(), 0);
        assert!(cache.wallpaper_luma(Path::new("/stale.png")).is_none());
    }

    #[test]
    fn evict_keeps_in_flight_requests() {
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image(Path::new("/pending.png"), 8, 8));
        cache.evict();
        assert!(
            cache
                .pending_images
                .contains(&(PathBuf::from("/pending.png"), 8, 8, None)),
            "evict dropped a request the loader was still working on"
        );
        assert!(
            !cache.request_image(Path::new("/pending.png"), 8, 8),
            "the next attempt must not enqueue the same in-flight request twice"
        );
    }

    #[test]
    fn a_failed_decode_can_be_requested_again() {
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image(Path::new("/missing.png"), 8, 8));
        cache.reject_image(Path::new("/missing.png"), (8, 8));
        assert!(
            cache.request_image(Path::new("/missing.png"), 8, 8),
            "a terminal decode failure must not leave the key pending forever"
        );
        assert!(
            !cache.request_image(Path::new("/missing.png"), 8, 8),
            "the retry itself is still in flight"
        );
    }

    #[test]
    fn icon_name_lookup_is_cached_and_does_not_repeat_negative_results() {
        let mut cache = UiRenderCache::default();
        assert_eq!(cache.icon_path("icon", "hicolor"), None);
        assert!(cache.request_icon_path("icon", "hicolor"));
        assert!(!cache.request_icon_path("icon", "hicolor"));
        assert!(cache.accept_icon_path("icon".to_owned(), "hicolor".to_owned(), None));
        assert_eq!(cache.icon_path("icon", "hicolor"), Some(None));
        assert!(!cache.request_icon_path("icon", "hicolor"));
        cache.clear_icon_paths();
        assert_eq!(cache.icon_path("icon", "hicolor"), None);
        assert!(cache.request_icon_path("icon", "hicolor"));
    }

    #[test]
    fn trim_to_limit_evicts_least_recently_used_textures() {
        let mut cache = UiRenderCache::new(0);
        for (index, path) in ["/a.png", "/b.png", "/c.png"].into_iter().enumerate() {
            assert!(cache.request_image(Path::new(path), 8, 8));
            assert!(cache.accept_image(image(path, 8, 8)));
            cache.next_use();
            if index == 0 {
                cache.next_use();
            }
        }
        assert!(cache.icon_bytes() > 0);
        cache.trim_to_limit();
        assert_eq!(cache.icon_bytes(), 0);
    }

    #[test]
    fn icon_byte_budget_excludes_wallpapers() {
        let mut cache = UiRenderCache::new(1);
        assert!(cache.request_image(Path::new("/wallpaper.png"), 16, 16));
        assert!(cache.accept_wallpaper_image(image("/wallpaper.png", 16, 16)));
        assert_eq!(cache.icon_bytes(), 0);
        assert!(cache.request_image(Path::new("/icon.png"), 4, 4));
        assert!(cache.accept_image(image("/icon.png", 4, 4)));
        assert_eq!(cache.icon_bytes(), 4 * 4 * 4);
        cache.trim_to_limit();
        assert!(
            cache
                .images
                .contains_key(&(PathBuf::from("/wallpaper.png"), 16, 16, None))
        );
    }

    #[test]
    fn resident_image_hits_update_lru_without_trimming() {
        let mut cache = UiRenderCache::new(0);
        assert!(cache.request_image(Path::new("/hit.png"), 8, 8));
        assert!(cache.accept_image(image("/hit.png", 8, 8)));
        let key = (PathBuf::from("/hit.png"), 8, 8, None);
        let use_count = cache.next_use();
        let hit = cache
            .touch_image(&key, use_count)
            .map(|image| image.last_used);
        assert_eq!(hit, Some(use_count));
        assert_eq!(
            cache.images.get(&key).map(|image| image.last_used),
            Some(use_count)
        );
        assert!(cache.icon_bytes() > 0);
        assert!(
            cache.images.contains_key(&key),
            "a cache hit must not remove the image"
        );
    }

    #[test]
    fn a_new_wallpaper_replaces_the_old_wallpaper_lifetime() {
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image(Path::new("/old.png"), 16, 16));
        assert!(cache.accept_wallpaper_image(image("/old.png", 16, 16)));
        assert!(cache.request_image(Path::new("/new.png"), 16, 16));
        assert!(cache.accept_wallpaper_image(image("/new.png", 16, 16)));
        assert!(
            !cache
                .images
                .contains_key(&(PathBuf::from("/old.png"), 16, 16, None))
        );
        assert!(cache.wallpaper_luma(Path::new("/old.png")).is_none());
        assert!(
            cache
                .images
                .contains_key(&(PathBuf::from("/new.png"), 16, 16, None))
        );
    }

    #[test]
    fn normal_and_blurred_wallpapers_coexist_until_base_path_changes() {
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image(Path::new("builtin:wallpaper"), 1280, 800));
        assert!(cache.accept_wallpaper_image(image("builtin:wallpaper", 1280, 800)));

        assert!(cache.request_image(Path::new("builtin:wallpaper#blur"), 1280, 800));
        let mut blur = image("builtin:wallpaper#blur", 160, 100);
        blur.requested = (1280, 800);
        assert!(cache.accept_wallpaper_image(blur));

        assert!(
            cache
                .images
                .contains_key(&(PathBuf::from("builtin:wallpaper"), 1280, 800, None)),
            "blurred wallpaper must not evict its own base wallpaper"
        );
        assert!(
            cache
                .images
                .contains_key(&(PathBuf::from("builtin:wallpaper#blur"), 1280, 800, None)),
            "blurred wallpaper must be accepted under its #blur key"
        );

        assert!(cache.request_image(Path::new("/next.png"), 1280, 800));
        assert!(cache.accept_wallpaper_image(image("/next.png", 1280, 800)));
        assert!(
            !cache
                .images
                .contains_key(&(PathBuf::from("builtin:wallpaper"), 1280, 800, None))
        );
        assert!(!cache.images.contains_key(&(
            PathBuf::from("builtin:wallpaper#blur"),
            1280,
            800,
            None
        )));
    }

    #[test]
    fn changed_wallpaper_variant_is_a_new_cache_key() {
        use crate::loader::ImageVariant;
        use nekoland_config::WallpaperMode;
        let fill = Some(ImageVariant {
            mode: WallpaperMode::Fill,
            background: [32, 33, 36],
        });
        let fit = Some(ImageVariant {
            mode: WallpaperMode::Fit,
            background: [32, 33, 36],
        });
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image_with_variant(Path::new("builtin:wallpaper"), 64, 48, fill));
        assert!(
            !cache.request_image_with_variant(Path::new("builtin:wallpaper"), 64, 48, fill),
            "the same variant must not queue twice"
        );
        let mut image = image("builtin:wallpaper", 64, 48);
        image.variant = fill;
        assert!(cache.accept_wallpaper_image(image));
        assert!(
            cache.request_image_with_variant(Path::new("builtin:wallpaper"), 64, 48, fit),
            "a reload that changes wallpaper_mode must re-decode"
        );
        assert!(
            cache
                .images
                .contains_key(&(PathBuf::from("builtin:wallpaper"), 64, 48, fill)),
            "the old variant stays until the new one arrives"
        );
    }

    #[test]
    fn new_wallpaper_variant_replaces_the_same_path_until_it_arrives() {
        use crate::loader::ImageVariant;
        use nekoland_config::WallpaperMode;
        let fill = Some(ImageVariant {
            mode: WallpaperMode::Fill,
            background: [32, 33, 36],
        });
        let fit = Some(ImageVariant {
            mode: WallpaperMode::Fit,
            background: [32, 33, 36],
        });
        let mut cache = UiRenderCache::default();
        assert!(cache.request_image_with_variant(Path::new("/wall.png"), 64, 48, fill));
        let mut filled = image("/wall.png", 64, 48);
        filled.variant = fill;
        assert!(cache.accept_wallpaper_image(filled));
        assert!(cache.request_image_with_variant(Path::new("/wall.png"), 64, 48, fit));
        let mut fitted = image("/wall.png", 64, 48);
        fitted.variant = fit;
        assert!(cache.accept_wallpaper_image(fitted));
        assert_eq!(
            cache
                .images
                .keys()
                .filter(|key| key.0 == *"/wall.png")
                .count(),
            1,
            "only the current wallpaper variant stays resident"
        );
        assert!(
            cache
                .images
                .contains_key(&(PathBuf::from("/wall.png"), 64, 48, fit))
        );
    }

    #[test]
    fn default_cache_keeps_icons_under_the_configured_budget() {
        let mut cache = UiRenderCache::default();
        for index in 0..18 {
            let path = format!("/icon-{index}.png");
            assert!(cache.request_image(Path::new(&path), 8, 8));
            assert!(cache.accept_image(image(&path, 8, 8)));
            cache.next_use();
        }
        assert_eq!(cache.icon_bytes(), 18 * 8 * 8 * 4);
        cache.trim_to_limit();
        assert_eq!(cache.icon_bytes(), 18 * 8 * 8 * 4);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedrawState {
    Idle,
    Queued,
    WaitingForVBlank { redraw_needed: bool },
    WaitingForEstimatedVBlank(TimerKey),
    WaitingForEstimatedVBlankAndQueued(TimerKey),
}

impl RedrawState {
    pub fn queue(&mut self) {
        *self = match self {
            Self::Idle | Self::Queued => Self::Queued,
            Self::WaitingForVBlank { .. } => Self::WaitingForVBlank {
                redraw_needed: true,
            },
            Self::WaitingForEstimatedVBlank(key) => {
                Self::WaitingForEstimatedVBlankAndQueued(key.clone())
            }
            Self::WaitingForEstimatedVBlankAndQueued(key) => {
                Self::WaitingForEstimatedVBlankAndQueued(key.clone())
            }
        };
    }

    pub fn on_vblank(&mut self) -> bool {
        if let Self::WaitingForVBlank { redraw_needed } = *self {
            *self = Self::Idle;
            redraw_needed
        } else {
            false
        }
    }

    pub fn on_vblank_error(&mut self) {
        let _ = self.on_vblank();
        self.queue();
    }

    pub fn should_render(&self) -> bool {
        matches!(
            self,
            Self::Queued | Self::WaitingForEstimatedVBlankAndQueued(_)
        )
    }

    pub fn rendered(&mut self) {
        *self = Self::WaitingForVBlank {
            redraw_needed: false,
        };
    }

    pub fn skip(&mut self, waiting_for_frame: bool, key: TimerKey) {
        *self = if waiting_for_frame {
            Self::WaitingForEstimatedVBlank(key)
        } else {
            Self::Idle
        };
    }

    pub fn timer_key(&self) -> Option<&TimerKey> {
        match self {
            Self::WaitingForEstimatedVBlank(key)
            | Self::WaitingForEstimatedVBlankAndQueued(key) => Some(key),
            _ => None,
        }
    }

    pub fn reset(&mut self) -> Option<TimerKey> {
        let key = self.timer_key().cloned();
        *self = Self::Idle;
        key
    }

    pub fn estimated_vblank_fired(&mut self, key: &TimerKey) -> bool {
        let fired = matches!(
            self,
            Self::WaitingForEstimatedVBlank(expected) if expected == key
        );
        if fired {
            *self = Self::Idle;
        }
        fired
    }
}

pub fn entity_from_bits(bits: u64) -> Option<Entity> {
    bevy_ecs::entity::Entity::try_from_bits(bits)
}

fn is_blurred_wallpaper_path(path: &Path) -> bool {
    path.to_str().is_some_and(|text| text.ends_with("#blur"))
}

fn wallpaper_base_path(path: &Path) -> PathBuf {
    path.to_str()
        .and_then(|text| text.strip_suffix("#blur"))
        .map(PathBuf::from)
        .unwrap_or_else(|| path.to_path_buf())
}

fn top_strip_luma(rgba: &[u8], width: u32, height: u32) -> u8 {
    if width == 0 || height == 0 {
        return 0;
    }
    let rows = (height / 5).max(1);
    let mut total = 0u64;
    let mut count = 0u64;
    for y in 0..rows {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let Some(pixel) = rgba.get(offset..offset + 4) else {
                continue;
            };
            let alpha = pixel[3] as u64;
            let luma = (pixel[0] as u64 * 54 + pixel[1] as u64 * 183 + pixel[2] as u64 * 19) >> 8;
            total += (luma * alpha + 255 * (255 - alpha)) / 255;
            count += 1;
        }
    }
    (total / count.max(1)).min(255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vblank_submission_failure_requeues_rendering() {
        let mut redraw = RedrawState::WaitingForVBlank {
            redraw_needed: false,
        };
        redraw.on_vblank_error();
        assert_eq!(redraw, RedrawState::Queued);

        let mut redraw = RedrawState::WaitingForVBlank {
            redraw_needed: true,
        };
        redraw.on_vblank_error();
        assert_eq!(redraw, RedrawState::Queued);
    }

    #[test]
    fn invalid_entity_bits_are_rejected_instead_of_panicking() {
        for bits in [0, 1 << 32, 0xdead_beef_0000_0000] {
            assert_eq!(
                entity_from_bits(bits),
                None,
                "invalid entity bits {bits:#x} must not panic or decode",
            );
        }
        assert!(
            entity_from_bits(Entity::PLACEHOLDER.to_bits()).is_some(),
            "a real placeholder entity must still decode",
        );
    }

    fn estimated_key() -> TimerKey {
        TimerKey::EstimatedVBlank(7)
    }

    #[test]
    fn redraw_state_follows_the_estimated_vblank_table() {
        let key = estimated_key();

        let mut redraw = RedrawState::Idle;
        redraw.queue();
        assert_eq!(redraw, RedrawState::Queued);
        assert!(redraw.should_render());
        redraw.skip(true, key.clone());
        assert_eq!(redraw, RedrawState::WaitingForEstimatedVBlank(key.clone()));
        assert_eq!(redraw.timer_key(), Some(&key));
        redraw.queue();
        assert_eq!(
            redraw,
            RedrawState::WaitingForEstimatedVBlankAndQueued(key.clone())
        );
        assert!(redraw.should_render());
        assert_eq!(redraw.timer_key(), Some(&key));
        redraw.skip(true, key.clone());
        assert_eq!(redraw, RedrawState::WaitingForEstimatedVBlank(key.clone()));
        assert_eq!(redraw.reset(), Some(key.clone()));
        assert_eq!(redraw, RedrawState::Idle);
    }

    #[test]
    fn redraw_state_distinguishes_vblank_and_estimated_vblank() {
        let mut redraw = RedrawState::WaitingForVBlank {
            redraw_needed: false,
        };
        assert!(!redraw.on_vblank());
        assert_eq!(redraw, RedrawState::Idle);

        let mut redraw = RedrawState::WaitingForVBlank {
            redraw_needed: true,
        };
        assert!(redraw.on_vblank());
        assert_eq!(redraw, RedrawState::Idle);
        redraw.queue();
        assert_eq!(redraw, RedrawState::Queued);

        let key = estimated_key();
        let mut redraw = RedrawState::WaitingForEstimatedVBlank(key.clone());
        assert!(!redraw.estimated_vblank_fired(&TimerKey::EstimatedVBlank(8)));
        assert_eq!(redraw, RedrawState::WaitingForEstimatedVBlank(key.clone()));
        assert!(redraw.estimated_vblank_fired(&key));
        assert_eq!(redraw, RedrawState::Idle);
        assert!(!redraw.estimated_vblank_fired(&key));
    }

    #[test]
    fn rendered_waits_for_vblank_and_new_damage_sets_the_redraw_flag() {
        let mut redraw = RedrawState::Queued;
        redraw.rendered();
        assert_eq!(
            redraw,
            RedrawState::WaitingForVBlank {
                redraw_needed: false
            }
        );

        redraw.queue();
        assert_eq!(
            redraw,
            RedrawState::WaitingForVBlank {
                redraw_needed: true
            }
        );
        assert!(redraw.on_vblank());
        assert_eq!(redraw, RedrawState::Idle);
        redraw.queue();
        assert_eq!(redraw, RedrawState::Queued);
    }

    #[test]
    fn redraw_state_resets_do_not_leave_estimated_timers_armed() {
        let key = estimated_key();
        let mut redraw = RedrawState::WaitingForEstimatedVBlankAndQueued(key.clone());
        assert_eq!(redraw.reset(), Some(key));
        assert_eq!(redraw, RedrawState::Idle);

        let mut redraw = RedrawState::Queued;
        redraw.skip(false, estimated_key());
        assert_eq!(redraw, RedrawState::Idle);
        assert_eq!(redraw.reset(), None);
    }
}
