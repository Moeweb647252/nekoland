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
    utils::{Logical, Physical, Point, Rectangle, Serial, Size, Transform},
    wayland::{seat::WaylandFocus, shell::wlr_layer::Layer as LayerShellLayer},
};

use crate::backend::Backend;
use bevy_ecs::prelude::{Entity, With, Without};
use nekoland_ipc::InjectCommand;
use nekoland_shell::{
    animation::{SpringConfig, VisualAnimation, VisualSpring},
    components::*,
    focus::FocusTarget,
    geometry::{Point as ShellPoint, Rect as ShellRect, Size as ShellSize},
    gesture::{BottomEdgeGesture, GestureKind, TopEdgeGesture, TouchPhase, TouchSample, TouchSlot},
    stage::{Side, StageKind, StageMode, divider_hit, leaves_split, nearest_ratio},
    ui,
};

use crate::state::Nekoland;

mod app;
mod banner;
mod control_center;
mod dbus_bridge;
mod debug_runtime;
mod frame;
mod gesture;
mod ime_state;
mod input;
mod input_device;
mod input_state;
mod ipc;
mod launchpad;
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
mod ui_surface;
mod window;
mod window_list;

pub(crate) use app::{
    application_environment, desired_work_area, mapped_window, refresh_osk_work_area,
    refresh_work_area, run_startup_services,
};
use app::{inject_keysym_name, inject_text, output_has_touchscreen, resolve_keycode};
use banner::build_banner;
use control_center::build_control_center;
use dbus_bridge::{
    InternalEdit, edit_internal_field, ensure_network_password_field, show_osd,
    submit_network_password,
};
pub(crate) use dbus_bridge::{
    focus_network_password, handle_dbus_event, refresh_fcitx_availability, sync_accelerometer,
    sync_fcitx_osk_mode,
};
pub(crate) use debug_runtime::DebugRuntime;
use frame::{visible_layers, visible_windows, window_content_offset};
use gesture::{
    apply_gesture, apply_osk_drag, apply_window_drag, begin_divider_drag, begin_touchpad,
    finish_divider_drag, finish_touchpad, gesture_config, layer_under, move_touchpad,
    note_window_interaction, pan_canvas, pan_canvas_from_touches, reset_follow_visual, stage_kind,
    touch_sample, window_at_point, window_drag_candidate,
};
pub(crate) use gesture::{focus_under, gesture_pause, tablet_focus_under};
pub(crate) use gesture::{pointer_click_from_touchpad, pointer_motion_from_touchpad};
pub(crate) use ime_state::ImeRuntime;
pub(crate) use input::{
    handle_key_binding, inject, inject_pointer, process_input_event, volume_repeat,
};
use input::{inject_sensor, millis_u32, toggle_power};
pub(crate) use input_state::InputState;
use launchpad::build_launchpad;
use notification::{apply_notification, hide_banner_if_matches};
use notification_center::{build_notification_center, dismiss_notification_center_at};
pub(crate) use ops::apply_update;
use osd::build_osd;
use osk::build_osk;
use osk_bridge::{apply_osk_outcome, begin_osk_key_press};
pub(crate) use osk_bridge::{osk_key_repeat, osk_long_press};
pub(crate) use output_init::{OutputsInit, create_outputs};
pub(crate) use output_runtime::OutputRuntime;
use power_bridge::{apply_slider, confirm_lock_after_render, set_backlight};
pub(crate) use power_bridge::{locker_configured, start_locker};
use power_dialog::build_power_dialog;
pub(crate) use power_state::{LockRuntime, PowerState};
use render::render_output;
pub(crate) use render::{
    complete_estimated_vblank, present_drm_vblank, present_headless_vblank, screenshot,
};
pub(crate) use runtime_bridge::{
    arm_clock_timer, dispatch_timer, log_keyboard_focus, process_activity, update_idle_inhibition,
};
pub(crate) use session_state::SessionRuntime;
use switcher::build_switcher;
pub(crate) use system_state::SystemRuntime;
use title_bar::build_title_bars;
use top_bar::build_top_bar;
use touch::inject_touch;
pub(crate) use transaction_state::{PendingRotation, RotationSnapshot, TransactionRuntime};
pub(crate) use ui_actions::process_pending_ui_actions;
use ui_actions::{dismiss_top_bar_menu, perform_ui_action};
pub(crate) use ui_input::{
    key_event, pointer_axis, pointer_button, pointer_moved, switch_top_bar_menu, text_event,
    touch_event, touch_long_press,
};
pub(crate) use window::{
    close_window, finish_pending_rotation, focus_window, move_window, raise_window,
    request_rotation, rotate_output, set_fullscreen, set_keyboard_focus, set_output_power,
    update_foreign_toplevel, work_area_after_resize,
};
use window_list::build_window_list;

const QUICK_SETTINGS_HEIGHT_RATIO: f64 = 0.7;
const ROTATION_SNAPSHOT_FADE: Duration = Duration::from_millis(220);

smithay::backend::renderer::element::render_elements! {
    pub NekoElement<=GlesRenderer>;
    Surface = WaylandSurfaceRenderElement<GlesRenderer>,
    Scaled = RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
    Texture = TextureRenderElement<GlesTexture>,
    Title = RescaleRenderElement<RelocateRenderElement<TextureRenderElement<GlesTexture>>>,
    TextureClipped = CropRenderElement<TextureRenderElement<GlesTexture>>,
    Preview = CropRenderElement<RelocateRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>>>,
    Solid = SolidColorRenderElement,
    Shader = RelocateRenderElement<smithay::backend::renderer::gles::element::PixelShaderElement>,
}

pub struct PendingPresentation {
    feedback: smithay::desktop::utils::OutputPresentationFeedback,
    time: Duration,
    refresh: Duration,
    seq: u64,
}

#[derive(Default)]
pub struct TouchGestures {
    bottom: Option<(TouchSlot, BottomEdgeGesture)>,
    top: Option<(TouchSlot, TopEdgeGesture)>,
    divider: Option<DividerDrag>,
    ui: HashMap<TouchSlot, UiTouchDrag>,
    popups: HashMap<TouchSlot, Entity>,
    scroll: Option<UiScrollDrag>,
    ignored: HashSet<TouchSlot>,
    active: HashSet<TouchSlot>,
    multi: HashSet<TouchSlot>,
    forwarded: HashSet<TouchSlot>,
    touchpad: Option<TouchpadDrag>,
    osk: Option<OskDrag>,
    canvas: Option<CanvasGesture>,
    window_drag: Option<WindowDrag>,
    last_title_click: Option<(Entity, ShellPoint, Duration)>,
}

#[derive(Clone)]
struct CanvasGesture {
    slots: HashSet<TouchSlot>,
    last: ShellPoint,
}

#[derive(Clone)]
struct TouchpadDrag {
    slot: TouchSlot,
    last: ShellPoint,
    start: ShellPoint,
    start_time: Duration,
    moved: bool,
}

#[derive(Clone, Copy)]
struct OskDrag {
    slot: TouchSlot,
    start: ShellPoint,
    position: ShellPoint,
}

#[derive(Clone, Copy)]
pub(crate) struct WindowDrag {
    slot: TouchSlot,
    pub(crate) window: Entity,
    pub(crate) start: ShellPoint,
    pub(crate) origin: ShellRect,
    pub(crate) kind: WindowDragKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowDragKind {
    Move,
    ResizeLeft,
    ResizeRight,
    ResizeTop,
    ResizeBottom,
    ResizeTopLeft,
    ResizeTopRight,
    ResizeBottomLeft,
    ResizeBottomRight,
}

#[derive(Clone)]
struct UiTouchDrag {
    entity: Entity,
    output: Entity,
    action: ui::UiAction,
    kind: ui::HitKind,
    slider_track: Option<ShellRect>,
    start: ShellPoint,
    last: ShellPoint,
    start_time: Duration,
    valid: bool,
}

#[derive(Clone, Copy)]
struct UiScrollDrag {
    slot: TouchSlot,
    start: ShellPoint,
    last: ShellPoint,
    accumulated: ShellPoint,
    last_time: Duration,
    velocity_y: f32,
}

#[derive(Default)]
pub struct UiRenderCache {
    images: HashMap<(PathBuf, u32, u32), CachedImage>,
    image_luma: HashMap<PathBuf, u8>,
    pending_images: HashSet<(PathBuf, u32, u32)>,
    use_counter: u64,
    pub top_bar_id: Option<ElementId>,
}

struct CachedImage {
    texture: Option<GlesTexture>,
    width: u32,
    height: u32,
    rgba: Option<Vec<u8>>,
    last_used: u64,
    element_id: ElementId,
}

impl UiRenderCache {
    pub fn accept_image(&mut self, image: crate::loader::DecodedImage) -> bool {
        let key = (image.path, image.requested.0, image.requested.1);
        if !self.pending_images.remove(&key) {
            return false;
        }
        self.image_luma.insert(
            key.0.clone(),
            top_strip_luma(&image.rgba, image.width, image.height),
        );
        self.images.insert(
            key,
            CachedImage {
                texture: None,
                width: image.width,
                height: image.height,
                rgba: Some(image.rgba),
                last_used: 0,
                element_id: ElementId::new(),
            },
        );
        true
    }

    pub fn wallpaper_luma(&self, path: &Path) -> Option<u8> {
        self.image_luma.get(path).copied()
    }

    fn request_image(&mut self, path: &Path, width: u32, height: u32) -> bool {
        let key = (path.to_path_buf(), width.max(1), height.max(1));
        if self.images.contains_key(&key) || self.pending_images.contains(&key) {
            return false;
        }
        self.pending_images.insert(key);
        true
    }

    fn next_use(&mut self) -> u64 {
        self.use_counter = self.use_counter.saturating_add(1);
        self.use_counter
    }

    pub fn icon_bytes(&self) -> u64 {
        self.images
            .values()
            .map(|image| image.width as u64 * image.height as u64 * 4)
            .sum()
    }
}

#[derive(Clone, Copy)]
struct DividerDrag {
    slot: TouchSlot,
    output: Entity,
    vertical: bool,
    position: ShellPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedrawState {
    Idle,
    Queued,
    WaitingForVBlank { redraw_needed: bool },
    WaitingForEstimatedVBlank,
    WaitingForEstimatedVBlankAndQueued,
}

impl RedrawState {
    pub fn queue(&mut self) {
        *self = match *self {
            Self::Idle | Self::Queued => Self::Queued,
            Self::WaitingForVBlank { .. } => Self::WaitingForVBlank {
                redraw_needed: true,
            },
            Self::WaitingForEstimatedVBlank => Self::WaitingForEstimatedVBlankAndQueued,
            Self::WaitingForEstimatedVBlankAndQueued => Self::WaitingForEstimatedVBlankAndQueued,
        };
    }

    pub fn on_vblank(&mut self) -> bool {
        match *self {
            Self::WaitingForVBlank { redraw_needed } => {
                *self = Self::Idle;
                redraw_needed
            }
            _ => false,
        }
    }

    pub fn on_vblank_error(&mut self) {
        let _ = self.on_vblank();
        self.queue();
    }

    pub fn should_render(&self) -> bool {
        matches!(
            self,
            Self::Queued | Self::WaitingForEstimatedVBlankAndQueued
        )
    }

    pub fn rendered(&mut self) {
        *self = Self::WaitingForVBlank {
            redraw_needed: false,
        };
    }

    pub fn skip(&mut self, waiting_for_frame: bool) {
        *self = if waiting_for_frame {
            Self::WaitingForEstimatedVBlank
        } else {
            Self::Idle
        };
    }
}

pub fn entity_from_bits(bits: u64) -> Option<Entity> {
    Some(bevy_ecs::entity::Entity::from_bits(bits))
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
}
