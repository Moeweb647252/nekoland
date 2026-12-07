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

pub(crate) use app::{application_environment, run_startup_services};
use app::{inject_keysym_name, inject_text, resolve_keycode};
use banner::build_banner;
use control_center::build_control_center;
use dbus_bridge::{InternalEdit, edit_internal_field, show_osd};
pub(crate) use dbus_bridge::{
    handle_dbus_event, refresh_fcitx_availability, sync_accelerometer, sync_fcitx_osk_mode,
};
pub(crate) use debug_runtime::DebugRuntime;
use frame::{visible_layers, visible_windows, window_content_offset};
use gesture::note_window_interaction;
pub(crate) use gesture::{focus_under, tablet_focus_under};
pub(crate) use gesture::{pointer_click_from_touchpad, pointer_motion_from_touchpad};
pub(crate) use ime_state::ImeRuntime;
pub(crate) use input::{
    handle_key_binding, inject, inject_pointer_axis, inject_pointer_button, inject_pointer_motion,
    process_input_event,
};
use input::{inject_sensor, millis_u32};
pub(crate) use input_state::InputState;
use launchpad::build_launchpad;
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
    complete_estimated_vblank, present_drm_vblank, present_headless_vblank, reset_redraw,
    screenshot,
};
pub(crate) use runtime_bridge::{
    arm_clock_timer, log_keyboard_focus, process_activity, update_idle_inhibition,
};
pub(crate) use session_state::SessionRuntime;
use switcher::build_switcher;
pub(crate) use system_state::SystemRuntime;
use title_bar::build_title_bars;
use top_bar::build_top_bar;
pub(crate) use touch::{
    inject_touch, touch_cancel_all, touch_cancel_on_state, touch_down_on, touch_motion_on,
    touch_up_on,
};
pub(crate) use transaction_state::{PendingRotation, RotationSnapshot, TransactionRuntime};
pub(crate) use ui_actions::process_pending_ui_actions;
pub(crate) use ui_input::{key_event_to, text_event_to, touch_long_press};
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

const ROTATION_SNAPSHOT_FADE: Duration = Duration::from_millis(220);

mod clipped_surface;
use clipped_surface::ClippedSurfaceRenderElement;

smithay::backend::renderer::element::render_elements! {
    pub NekoElement<=GlesRenderer>;
    Surface = WaylandSurfaceRenderElement<GlesRenderer>,
    Scaled = RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
    Clipped = ClippedSurfaceRenderElement,
    ClippedScaled = RescaleRenderElement<ClippedSurfaceRenderElement>,
    Texture = TextureRenderElement<GlesTexture>,
    Title = RescaleRenderElement<RelocateRenderElement<TextureRenderElement<GlesTexture>>>,
    TextureClipped = CropRenderElement<TextureRenderElement<GlesTexture>>,
    Preview = CropRenderElement<RelocateRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>>>,
    PreviewRounded = CropRenderElement<RelocateRenderElement<RescaleRenderElement<ClippedSurfaceRenderElement>>>,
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
    forwarded: HashSet<TouchSlot>,
}

impl TouchGestures {
    pub(crate) fn forget(&mut self, slot: TouchSlot) {
        self.forwarded.remove(&slot);
    }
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
