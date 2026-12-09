use std::{ptr, sync::Arc};

use smithay::{
    backend::{
        input::{Event as InputEventTrait, InputEvent, KeyboardKeyEvent},
        renderer::{ExportMem, ImportDma},
    },
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode,
        wayland_server::{
            DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_buffer::WlBuffer, wl_output::WlOutput, wl_shm, wl_surface::WlSurface},
        },
    },
    wayland::{
        alpha_modifier::AlphaModifierState,
        commit_timing::CommitTimingManagerState,
        compositor::{CompositorClientState, CompositorState},
        content_type::ContentTypeState,
        cursor_shape::CursorShapeManagerState,
        dmabuf::{
            DmabufFeedback, DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState,
            ImportNotifier,
        },
        drm_syncobj::{DrmSyncobjHandler, DrmSyncobjState},
        fifo::FifoManagerState,
        foreign_toplevel_list::{ForeignToplevelListHandler, ForeignToplevelListState},
        fractional_scale::FractionalScaleManagerState,
        idle_inhibit::{IdleInhibitHandler, IdleInhibitManagerState},
        image_capture_source::{
            ImageCaptureSource, ImageCaptureSourceHandler, ImageCaptureSourceState,
            OutputCaptureSourceHandler, OutputCaptureSourceState,
        },
        image_copy_capture::{
            BufferConstraints, CaptureFailureReason, DmabufConstraints, Frame,
            ImageCopyCaptureHandler, ImageCopyCaptureState, Session, SessionRef,
        },
        input_method::{InputMethodHandler, InputMethodManagerState, PopupSurface},
        keyboard_shortcuts_inhibit::{
            KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState,
            KeyboardShortcutsInhibitor,
        },
        output::OutputManagerState,
        pointer_constraints::PointerConstraintsState,
        pointer_gestures::PointerGesturesState,
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        security_context::{
            SecurityContext, SecurityContextHandler, SecurityContextListenerSource,
            SecurityContextState,
        },
        selection::{
            SelectionHandler, SelectionTarget,
            data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler},
            ext_data_control::{
                DataControlHandler as ExtDataControlHandler,
                DataControlState as ExtDataControlState,
            },
            primary_selection::{PrimarySelectionHandler, PrimarySelectionState},
            wlr_data_control::{DataControlHandler, DataControlState},
        },
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
        shell::{
            kde::decoration::{KdeDecorationHandler, KdeDecorationState},
            wlr_layer::WlrLayerShellState,
            xdg::{
                ToplevelSurface, XdgShellState,
                decoration::{XdgDecorationHandler, XdgDecorationState},
                dialog::{ToplevelDialogHint, XdgDialogHandler, XdgDialogState},
            },
        },
        shm::ShmState,
        single_pixel_buffer::SinglePixelBufferState,
        socket::ListeningSocketSource,
        tablet_manager::TabletManagerState,
        text_input::{TextInputActivation, TextInputManagerState},
        viewporter::ViewporterState,
        virtual_keyboard::{
            VirtualKeyboardBackend, VirtualKeyboardHandler, VirtualKeyboardManagerState,
            VirtualKeyboardSpecialEvent,
        },
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
        xdg_foreign::{XdgForeignHandler, XdgForeignState},
        xdg_system_bell::{XdgSystemBellHandler, XdgSystemBellState},
        xdg_toplevel_icon::{XdgToplevelIconHandler, XdgToplevelIconManager},
        xdg_toplevel_tag::{XdgToplevelTagHandler, XdgToplevelTagManager},
    },
};

use bevy_ecs::prelude::Entity;

use crate::{Nekoland, handles::WindowIcon, runtime};

impl SessionLockHandler for Nekoland {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.proto.session_lock
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        tracing::debug!("session lock requested");
        self.lock.pending = Some(confirmation);
        self.shell.send(nekoland_shell::policy::SystemMsg::Lock(
            nekoland_shell::policy::LockMsg::Locking,
        ));
        self.touch_gestures = crate::bridge::TouchGestures::default();
        self.touch_owners.clear();
        self.touch_positions.clear();
        self.touch_outputs.clear();
        self.client_touch_handover.clear();
        self.client_pointer_handover = false;
        self.ui.clear_ui_touches();
        crate::runtime::sync_keyboard_focus(self);
        self.queue_all_outputs();
    }

    fn unlock(&mut self) {
        self.lock.pending = None;
        self.lock.surfaces.clear();
        self.shell.send(nekoland_shell::policy::SystemMsg::Lock(
            nekoland_shell::policy::LockMsg::Unlocked,
        ));
        crate::runtime::sync_keyboard_focus(self);
        self.queue_all_outputs();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        tracing::debug!("new session lock surface");
        let Some(output) = smithay::output::Output::from_resource(&output) else {
            return;
        };
        let Some((entity, _)) = self
            .outputs
            .iter()
            .find(|(_, candidate)| *candidate == output)
        else {
            return;
        };
        let entity = *entity;
        let size = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputMode>(entity)
            .map(|mode| mode.logical_size())
            .unwrap_or_default();
        surface.with_pending_state(|state| {
            state.size = Some(smithay::utils::Size::<u32, smithay::utils::Logical>::from(
                (
                    size.width.max(1.0).round() as u32,
                    size.height.max(1.0).round() as u32,
                ),
            ));
        });
        surface.send_configure();
        self.lock.surfaces.insert(entity, surface);
        self.queue_redraw(entity);
        crate::runtime::sync_keyboard_focus(self);
    }
}

impl ImageCaptureSourceHandler for Nekoland {}

impl OutputCaptureSourceHandler for Nekoland {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.proto.output_capture_source
    }

    fn output_source_created(
        &mut self,
        source: ImageCaptureSource,
        output: &smithay::output::Output,
    ) {
        tracing::debug!(output = %output.name(), "output capture source created");
        source.user_data().insert_if_missing(|| output.downgrade());
    }
}

impl ImageCopyCaptureHandler for Nekoland {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.proto.image_copy_capture
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        let Some(weak) = source.user_data().get::<smithay::output::WeakOutput>() else {
            tracing::debug!("capture source has no output user data");
            return None;
        };
        let Some(output) = weak.upgrade() else {
            tracing::debug!("capture source output disappeared");
            return None;
        };
        tracing::debug!(output = %output.name(), "image copy capture constraints");
        let output_name = output.name();
        let Some(size) = self.backend.output_size(&output_name) else {
            tracing::debug!(%output_name, "capture output missing from backend");
            return None;
        };
        Some(BufferConstraints {
            size: smithay::utils::Size::from((size.w, size.h)),
            shm: vec![
                smithay::reexports::wayland_server::protocol::wl_shm::Format::Argb8888,
                smithay::reexports::wayland_server::protocol::wl_shm::Format::Xrgb8888,
            ],
            dma: self.backend.tty().and_then(|tty| {
                let node = tty
                    .render_node
                    .or_else(|| smithay::backend::drm::DrmNode::from_path(&tty.node_path).ok())?;
                let formats = tty
                    .outputs
                    .iter()
                    .find(|output| output.name == output_name)
                    .map(|output| {
                        output
                            .compositor
                            .surface()
                            .plane_info()
                            .formats
                            .iter()
                            .map(|format| (format.code, vec![format.modifier]))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                (!formats.is_empty()).then_some(DmabufConstraints { node, formats })
            }),
        })
    }

    fn new_session(&mut self, session: Session) {
        tracing::debug!("new image copy capture session");
        let output = capture_source_output_name(&session.source());
        let entity = output
            .as_deref()
            .and_then(|name| self.outputs.output_entities.get(name))
            .copied();
        self.session.capture_sessions.push(session);
        if let Some(entity) = entity {
            self.queue_redraw(entity);
        }
    }

    fn session_destroyed(&mut self, session: SessionRef) {
        self.session
            .capture_sessions
            .retain(|stored| stored.as_ref() != session);
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        let buffer = frame.buffer();
        let Some(output_name) = capture_source_output_name(&session.source()) else {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        };
        let Some(size) = self.backend.output_size(&output_name) else {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        };
        if crate::protocols::is_dmabuf_buffer(&buffer) {
            let Some(texture) = self.backend.output_texture(&output_name) else {
                frame.fail(CaptureFailureReason::Unknown);
                return;
            };
            if !crate::bridge::copy_texture_to_dmabuf(self, &buffer, &texture, size) {
                frame.fail(CaptureFailureReason::Unknown);
                return;
            }
            frame.success(smithay::utils::Transform::Normal, None, self.clock_now());
            return;
        }
        let Some(texture) = self.backend.output_texture(&output_name) else {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        };
        let copied = self.backend.renderer().copy_texture(
            &texture,
            smithay::utils::Rectangle::from_size(smithay::utils::Size::from((size.w, size.h))),
            smithay::backend::allocator::Fourcc::Xrgb8888,
        );
        let Ok(mapping) = copied else {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        };
        let Ok(bytes) = self.backend.renderer().map_texture(&mapping) else {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        };
        let copied = smithay::wayland::shm::with_buffer_contents_mut(
            &buffer,
            |destination, length, data| {
                let source_stride = size.w as usize * 4;
                if source_stride > data.stride as usize
                    || data.width as usize * 4 > source_stride
                    || data.height > size.h
                {
                    return false;
                }
                let needed = data.stride as usize * data.height as usize;
                if needed > length {
                    return false;
                }
                for row in 0..data.height as usize {
                    let source = row * source_stride;
                    let target = row * data.stride as usize;
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            bytes.as_ptr().add(source),
                            destination.add(target),
                            data.width as usize * 4,
                        );
                    }
                }
                true
            },
        );
        if copied.ok() != Some(true) {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        }
        frame.success(smithay::utils::Transform::Normal, None, self.clock_now());
    }
}

fn is_dmabuf_buffer(
    buffer: &smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer,
) -> bool {
    smithay::wayland::dmabuf::get_dmabuf(buffer).is_ok()
}

pub(crate) fn capture_source_output_name(source: &ImageCaptureSource) -> Option<String> {
    source
        .user_data()
        .get::<smithay::output::WeakOutput>()?
        .upgrade()
        .map(|output| output.name())
}

#[derive(Default)]
pub struct ClientState {
    pub compositor: CompositorClientState,
    pub security_context: Option<SecurityContext>,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

pub struct Protocols {
    pub compositor: CompositorState,
    pub xdg_shell: XdgShellState,
    pub shm: ShmState,
    pub output_manager: OutputManagerState,
    pub data_device: DataDeviceState,
    pub primary_selection: PrimarySelectionState,
    pub data_control: DataControlState,
    pub ext_data_control: ExtDataControlState,
    pub viewporter: ViewporterState,
    pub fractional_scale: FractionalScaleManagerState,
    pub presentation: PresentationState,
    pub single_pixel_buffer: SinglePixelBufferState,
    pub decoration: XdgDecorationState,
    pub kde_decoration: KdeDecorationState,
    pub activation: XdgActivationState,
    pub layer_shell: WlrLayerShellState,
    pub xdg_dialog: XdgDialogState,
    pub xdg_foreign: XdgForeignState,
    pub fifo: FifoManagerState,
    pub commit_timing: CommitTimingManagerState,
    pub content_type: ContentTypeState,
    pub alpha_modifier: AlphaModifierState,
    pub cursor_shape: CursorShapeManagerState,
    pub pointer_gestures: PointerGesturesState,
    pub relative_pointer: RelativePointerManagerState,
    pub pointer_constraints: PointerConstraintsState,
    pub idle_inhibit: IdleInhibitManagerState,
    pub shortcuts_inhibit: KeyboardShortcutsInhibitState,
    pub toplevel_icon: XdgToplevelIconManager,
    pub toplevel_tag: XdgToplevelTagManager,
    pub system_bell: XdgSystemBellState,
    pub foreign_toplevels: ForeignToplevelListState,
    pub security_context: SecurityContextState,
    pub session_lock: SessionLockManagerState,
    pub text_input: TextInputManagerState,
    pub input_method: InputMethodManagerState,
    pub virtual_keyboard: VirtualKeyboardManagerState,
    pub image_capture_source: ImageCaptureSourceState,
    pub output_capture_source: OutputCaptureSourceState,
    pub image_copy_capture: ImageCopyCaptureState,
    pub tablet_manager: TabletManagerState,
    pub dmabuf: Option<(DmabufState, DmabufGlobal)>,
    pub dmabuf_feedback: Option<DmabufFeedbackPair>,
    pub drm_syncobj: Option<DrmSyncobjState>,
}

#[derive(Debug, Clone)]
pub struct DmabufFeedbackPair {
    pub render: DmabufFeedback,
    pub scanout: DmabufFeedback,
}

impl DmabufFeedbackPair {
    pub fn build(
        main_device: libc::dev_t,
        render_formats: impl IntoIterator<Item = smithay::backend::allocator::Format>,
        scanout_device: libc::dev_t,
        scanout_formats: impl IntoIterator<Item = smithay::backend::allocator::Format>,
    ) -> Result<Self, std::io::Error> {
        use smithay::reexports::wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1::TrancheFlags;

        let render_formats = render_formats.into_iter().collect::<Vec<_>>();
        let builder = DmabufFeedbackBuilder::new(main_device, render_formats.iter().copied());
        let render = builder.clone().build()?;
        let scanout = builder
            .add_preference_tranche(
                scanout_device,
                TrancheFlags::Scanout,
                scanout_formats,
                4u32..=6,
            )
            .build()?;
        Ok(Self { render, scanout })
    }
}

impl Protocols {
    #[allow(clippy::too_many_lines)]
    pub fn new(dh: &DisplayHandle) -> Self {
        let primary_selection = PrimarySelectionState::new::<Nekoland>(dh);
        let data_control =
            DataControlState::new::<Nekoland, _>(dh, Some(&primary_selection), |client| {
                client
                    .get_data::<ClientState>()
                    .is_none_or(|state| state.security_context.is_none())
            });
        let ext_data_control =
            ExtDataControlState::new::<Nekoland, _>(dh, Some(&primary_selection), |client| {
                client
                    .get_data::<ClientState>()
                    .is_none_or(|state| state.security_context.is_none())
            });
        let mut toplevel_icon = XdgToplevelIconManager::new::<Nekoland>(dh);
        toplevel_icon.replace_icon_sizes([16, 24, 32, 48, 64, 96, 128, 256]);
        Self {
            compositor: CompositorState::new_v6::<Nekoland>(dh),
            xdg_shell: XdgShellState::new::<Nekoland>(dh),
            shm: ShmState::new::<Nekoland>(dh, vec![]),
            output_manager: OutputManagerState::new_with_xdg_output::<Nekoland>(dh),
            data_device: DataDeviceState::new::<Nekoland>(dh),
            primary_selection,
            data_control,
            ext_data_control,
            viewporter: ViewporterState::new::<Nekoland>(dh),
            fractional_scale: FractionalScaleManagerState::new::<Nekoland>(dh),
            presentation: PresentationState::new::<Nekoland>(dh, libc::CLOCK_MONOTONIC as u32),
            single_pixel_buffer: SinglePixelBufferState::new::<Nekoland>(dh),
            decoration: XdgDecorationState::new::<Nekoland>(dh),
            kde_decoration: {
                use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as DefaultMode;
                KdeDecorationState::new::<Nekoland>(dh, DefaultMode::Server)
            },
            activation: XdgActivationState::new::<Nekoland>(dh),
            layer_shell: WlrLayerShellState::new::<Nekoland>(dh),
            xdg_dialog: XdgDialogState::new::<Nekoland>(dh),
            xdg_foreign: XdgForeignState::new::<Nekoland>(dh),
            fifo: FifoManagerState::new::<Nekoland>(dh),
            commit_timing: CommitTimingManagerState::new::<Nekoland>(dh),
            content_type: ContentTypeState::new::<Nekoland>(dh),
            alpha_modifier: AlphaModifierState::new::<Nekoland>(dh),
            cursor_shape: CursorShapeManagerState::new::<Nekoland>(dh),
            pointer_gestures: PointerGesturesState::new::<Nekoland>(dh),
            relative_pointer: RelativePointerManagerState::new::<Nekoland>(dh),
            pointer_constraints: PointerConstraintsState::new::<Nekoland>(dh),
            idle_inhibit: IdleInhibitManagerState::new::<Nekoland>(dh),
            shortcuts_inhibit: KeyboardShortcutsInhibitState::new::<Nekoland>(dh),
            toplevel_icon,
            toplevel_tag: XdgToplevelTagManager::new::<Nekoland>(dh),
            system_bell: XdgSystemBellState::new::<Nekoland>(dh),
            foreign_toplevels: ForeignToplevelListState::new_with_filter::<Nekoland>(
                dh,
                |client| {
                    client
                        .get_data::<ClientState>()
                        .is_none_or(|state| state.security_context.is_none())
                },
            ),
            security_context: SecurityContextState::new::<Nekoland, _>(dh, |client| {
                client
                    .get_data::<ClientState>()
                    .is_none_or(|state| state.security_context.is_none())
            }),
            session_lock: SessionLockManagerState::new::<Nekoland, _>(dh, |client| {
                client
                    .get_data::<ClientState>()
                    .is_none_or(|state| state.security_context.is_none())
            }),
            text_input: TextInputManagerState::new::<Nekoland>(dh),
            input_method: InputMethodManagerState::new::<Nekoland, _>(dh, |client| {
                client
                    .get_data::<ClientState>()
                    .is_none_or(|state| state.security_context.is_none())
            }),
            virtual_keyboard: VirtualKeyboardManagerState::new::<Nekoland, _>(dh, |client| {
                client
                    .get_data::<ClientState>()
                    .is_none_or(|state| state.security_context.is_none())
            }),
            image_capture_source: ImageCaptureSourceState::new(),
            output_capture_source: OutputCaptureSourceState::new_with_filter::<Nekoland, _>(
                dh,
                |client| {
                    client
                        .get_data::<ClientState>()
                        .is_none_or(|state| state.security_context.is_none())
                },
            ),
            image_copy_capture: ImageCopyCaptureState::new_with_filter::<Nekoland, _>(
                dh,
                |client| {
                    client
                        .get_data::<ClientState>()
                        .is_none_or(|state| state.security_context.is_none())
                },
            ),
            tablet_manager: TabletManagerState::new::<Nekoland>(dh),
            dmabuf: None,
            dmabuf_feedback: None,
            drm_syncobj: None,
        }
    }
}

impl DmabufHandler for Nekoland {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self
            .proto
            .dmabuf
            .as_mut()
            .expect("dmabuf state requested without a dmabuf global")
            .0
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        notifier: ImportNotifier,
    ) {
        if self.backend.renderer().import_dmabuf(&dmabuf, None).is_ok() {
            let _ = notifier.successful::<Nekoland>();
        } else {
            notifier.failed();
        }
    }

    fn new_surface_feedback(
        &mut self,
        surface: &WlSurface,
        _global: &DmabufGlobal,
    ) -> Option<DmabufFeedback> {
        let feedback = self.proto.dmabuf_feedback.as_ref()?;
        let entity = crate::runtime::surface_entity(surface)?;
        self.shell
            .world()
            .get::<nekoland_shell::components::TargetStates>(entity)
            .map(|states| states.fullscreen)
            .is_some_and(|fullscreen| fullscreen)
            .then(|| feedback.scanout.clone())
            .or_else(|| Some(feedback.render.clone()))
    }
}

impl DrmSyncobjHandler for Nekoland {
    fn drm_syncobj_state(&mut self) -> Option<&mut DrmSyncobjState> {
        self.proto.drm_syncobj.as_mut()
    }
}

impl XdgDialogHandler for Nekoland {
    fn dialog_hint_changed(&mut self, toplevel: ToplevelSurface, hint: ToplevelDialogHint) {
        let Some(entity) = crate::runtime::entity_for_toplevel(self, &toplevel) else {
            return;
        };
        match hint {
            ToplevelDialogHint::Modal => {
                self.shell
                    .send(nekoland_shell::policy::ClientMsg::Modal(entity, true));
            }
            ToplevelDialogHint::Unknown | ToplevelDialogHint::Dialog => {
                self.shell
                    .send(nekoland_shell::policy::ClientMsg::Modal(entity, false));
            }
        }
    }
}

impl XdgForeignHandler for Nekoland {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.proto.xdg_foreign
    }
}

impl IdleInhibitHandler for Nekoland {
    fn inhibit(&mut self, surface: WlSurface) {
        self.idle_inhibitors.insert(surface);
        self.update_idle_inhibition();
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.idle_inhibitors.remove(&surface);
        self.update_idle_inhibition();
    }
}

impl KeyboardShortcutsInhibitHandler for Nekoland {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.proto.shortcuts_inhibit
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        inhibitor.activate();
        self.shortcuts_inhibited = true;
    }

    fn inhibitor_destroyed(&mut self, _inhibitor: KeyboardShortcutsInhibitor) {
        self.shortcuts_inhibited = false;
    }
}

impl XdgToplevelIconHandler for Nekoland {
    fn set_icon(
        &mut self,
        toplevel: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel,
        _wl_surface: WlSurface,
    ) {
        let Some(toplevel) = self.proto.xdg_shell.get_toplevel(&toplevel) else {
            return;
        };
        let Some(entity) = runtime::entity_for_toplevel(self, &toplevel) else {
            return;
        };
        // The protocol is double-buffered: only the committed icon may become
        // visible. `set_icon` marks the update and `after_commit` applies the
        // current state after the toplevel surface commit.
        self.handles.pending_window_icons.insert(entity);
    }
}
impl XdgToplevelTagHandler for Nekoland {}

impl XdgSystemBellHandler for Nekoland {
    fn ring(&mut self, _surface: Option<WlSurface>) {}
}

impl ForeignToplevelListHandler for Nekoland {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.proto.foreign_toplevels
    }
}

impl SecurityContextHandler for Nekoland {
    fn context_created(&mut self, source: SecurityContextListenerSource, context: SecurityContext) {
        let result = self
            .lh
            .insert_source(source, move |stream, _, state: &mut Nekoland| {
                let client_state = ClientState {
                    security_context: Some(context.clone()),
                    ..ClientState::default()
                };
                if let Err(error) = state.dh.insert_client(stream, Arc::new(client_state)) {
                    tracing::warn!(%error, "failed to insert sandboxed client");
                }
            });
        if let Err(error) = result {
            tracing::warn!(%error, "failed to install security-context listener");
        }
    }
}

impl SelectionHandler for Nekoland {
    type SelectionUserData = ();

    fn new_selection(
        &mut self,
        _ty: SelectionTarget,
        _source: Option<smithay::wayland::selection::SelectionSource>,
        _seat: smithay::input::Seat<Self>,
    ) {
    }

    fn send_selection(
        &mut self,
        _ty: SelectionTarget,
        _mime_type: String,
        _fd: std::os::unix::io::OwnedFd,
        _seat: smithay::input::Seat<Self>,
        _user_data: &Self::SelectionUserData,
    ) {
    }
}

impl DataControlHandler for Nekoland {
    fn data_control_state(&mut self) -> &mut DataControlState {
        &mut self.proto.data_control
    }
}

impl ExtDataControlHandler for Nekoland {
    fn data_control_state(&mut self) -> &mut ExtDataControlState {
        &mut self.proto.ext_data_control
    }
}

impl DataDeviceHandler for Nekoland {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.proto.data_device
    }
}

impl WaylandDndGrabHandler for Nekoland {}

impl PrimarySelectionHandler for Nekoland {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.proto.primary_selection
    }
}

impl XdgDecorationHandler for Nekoland {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &toplevel) {
            self.decorations.xdg.insert(
                entity,
                nekoland_shell::components::WantsDecoration::NoPreference,
            );
            refresh_decoration(self, entity);
        }
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: Mode) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &toplevel) {
            let wants = match mode {
                Mode::ClientSide => nekoland_shell::components::WantsDecoration::Client,
                Mode::ServerSide => nekoland_shell::components::WantsDecoration::Server,
                _ => return,
            };
            self.decorations.xdg.insert(entity, wants);
            refresh_decoration(self, entity);
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &toplevel) {
            self.decorations.xdg.insert(
                entity,
                nekoland_shell::components::WantsDecoration::NoPreference,
            );
            refresh_decoration(self, entity);
        }
    }

    fn decoration_destroyed(&mut self, toplevel: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &toplevel) {
            self.decorations.xdg.remove(&entity);
            refresh_decoration(self, entity);
        }
    }
}

fn refresh_decoration(state: &mut Nekoland, entity: Entity) {
    let wants = state.decorations.wants(entity);
    sync_decoration(state, entity, wants);
}

fn sync_decoration(
    state: &mut Nekoland,
    entity: Entity,
    wants: nekoland_shell::components::WantsDecoration,
) {
    let (app_id, title) = state
        .shell
        .world()
        .get::<nekoland_shell::components::AppInfo>(entity)
        .map(|info| (info.app_id.clone(), info.title.clone()))
        .unwrap_or_default();
    state.shell.sync_window(
        entity,
        None,
        &app_id,
        &title,
        None,
        None,
        None,
        nekoland_shell::components::ParentChange::Keep,
        Some(wants),
        false,
    );
}

fn kde_decoration_mode(
    state: &Nekoland,
    entity: Entity,
) -> smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::Mode
{
    use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::Mode as KdeMode;
    let wants = state.decorations.wants(entity);
    match nekoland_shell::policy::decoration_for(wants) {
        nekoland_shell::components::Decoration::Client => KdeMode::Client,
        nekoland_shell::components::Decoration::Server => KdeMode::Server,
    }
}

impl KdeDecorationHandler for Nekoland {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.proto.kde_decoration
    }

    fn new_decoration(
        &mut self,
        surface: &WlSurface,
        decoration: &smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
    ) {
        let Some(entity) = runtime::surface_entity(surface) else {
            return;
        };
        self.decorations.kde.insert(
            entity,
            nekoland_shell::components::WantsDecoration::NoPreference,
        );
        refresh_decoration(self, entity);
        decoration.mode(kde_decoration_mode(self, entity));
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        decoration: &smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
        mode: smithay::reexports::wayland_server::WEnum<
            smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::Mode,
        >,
    ) {
        use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::Mode as KdeMode;
        let Some(entity) = runtime::surface_entity(surface) else {
            return;
        };
        let smithay::reexports::wayland_server::WEnum::Value(mode) = mode else {
            return;
        };
        let wants = match mode {
            KdeMode::Client => nekoland_shell::components::WantsDecoration::Client,
            KdeMode::Server => nekoland_shell::components::WantsDecoration::Server,
            _ => return,
        };
        self.decorations.kde.insert(entity, wants);
        refresh_decoration(self, entity);
        decoration.mode(kde_decoration_mode(self, entity));
    }

    fn release(
        &mut self,
        _decoration: &smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
        surface: &WlSurface,
    ) {
        let Some(entity) = runtime::surface_entity(surface) else {
            return;
        };
        self.decorations.kde.remove(&entity);
        refresh_decoration(self, entity);
    }
}

impl XdgActivationHandler for Nekoland {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.proto.activation
    }

    fn request_activation(
        &mut self,
        _token: XdgActivationToken,
        token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        let recent = token_data.timestamp.elapsed() <= std::time::Duration::from_secs(10);
        let external = token_data.serial.is_none() && token_data.surface.is_none();
        let valid_serial = token_data
            .serial
            .as_ref()
            .is_some_and(|(serial, _)| self.last_input_serial == Some(*serial));
        if !recent || (!external && !valid_serial) {
            tracing::debug!("ignoring invalid xdg-activation request");
            return;
        }
        let Some(entity) = crate::runtime::surface_entity(&surface) else {
            return;
        };
        let target = self
            .shell
            .world()
            .get::<nekoland_shell::ParentWindow>(entity)
            .map(|parent| parent.0)
            .unwrap_or(entity);
        if self.shell.world().get_entity(target).is_ok() {
            self.shell
                .send(nekoland_shell::policy::ClientMsg::ActivateRequest(target));
        }
    }
}

impl smithay::wayland::fractional_scale::FractionalScaleHandler for Nekoland {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        use smithay::wayland::{compositor::with_states, fractional_scale::with_fractional_scale};
        let preferred_scale = crate::runtime::surface_entity(&surface)
            .and_then(|entity| {
                let output = self
                    .shell
                    .world()
                    .get::<nekoland_shell::OnOutput>(entity)?
                    .0;
                self.shell
                    .world()
                    .get::<nekoland_shell::OutputMode>(output)
                    .map(|mode| mode.scale.to_f64())
            })
            .unwrap_or(1.0);
        with_states(&surface, |states| {
            with_fractional_scale(states, |scale| {
                scale.set_preferred_scale(preferred_scale);
            });
        });
    }
}

impl TextInputActivation for Nekoland {
    fn activated(
        &mut self,
        content_type: Option<(
            smithay::reexports::wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::ContentHint,
            smithay::reexports::wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::ContentPurpose,
        )>,
    ) {
        use smithay::reexports::wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::{
            ContentHint, ContentPurpose,
        };
        let content = content_type
            .map(|(hint, purpose)| nekoland_shell::osk::OskContentType {
                purpose: match purpose {
                    ContentPurpose::Digits => nekoland_shell::osk::OskPurpose::Digits,
                    ContentPurpose::Number => nekoland_shell::osk::OskPurpose::Number,
                    ContentPurpose::Phone => nekoland_shell::osk::OskPurpose::Phone,
                    ContentPurpose::Email => nekoland_shell::osk::OskPurpose::Email,
                    ContentPurpose::Url => nekoland_shell::osk::OskPurpose::Url,
                    ContentPurpose::Password => nekoland_shell::osk::OskPurpose::Password,
                    _ => nekoland_shell::osk::OskPurpose::Normal,
                },
                sensitive: hint.contains(ContentHint::SensitiveData)
                    || purpose == ContentPurpose::Password,
            })
            .unwrap_or_default();
        let physical_keyboard = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::InputDevices>()
            .is_some_and(|devices| devices.has_physical_keyboard());
        let tablet_mode = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::InputDevices>()
            .is_some_and(|devices| devices.tablet_mode);
        self.shell
            .send(nekoland_shell::policy::SystemMsg::TextInput(
                nekoland_shell::policy::TextInputMsg::Activated {
                    content,
                    physical_keyboard,
                    tablet_mode,
                },
            ));
    }

    fn deactivated(&mut self) {
        self.shell
            .send(nekoland_shell::policy::SystemMsg::TextInput(
                nekoland_shell::policy::TextInputMsg::Deactivated,
            ));
    }
}

impl InputMethodHandler for Nekoland {
    fn new_popup(&mut self, surface: PopupSurface) {
        if !self
            .session
            .ime_popups
            .iter()
            .any(|popup| popup == &surface)
        {
            self.session.ime_popups.push(surface);
        }
        self.queue_all_outputs();
    }

    fn dismiss_popup(&mut self, surface: PopupSurface) {
        self.session.ime_popups.retain(|popup| popup != &surface);
        self.queue_all_outputs();
    }

    fn popup_repositioned(&mut self, _surface: PopupSurface) {
        self.queue_all_outputs();
    }

    fn parent_geometry(
        &self,
        parent: &WlSurface,
    ) -> smithay::utils::Rectangle<i32, smithay::utils::Logical> {
        let root = std::iter::successors(Some(parent.clone()), |candidate| {
            smithay::wayland::compositor::get_parent(candidate)
        })
        .last()
        .unwrap_or_else(|| parent.clone());
        let Some(entity) = crate::runtime::surface_entity(&root) else {
            return Default::default();
        };
        self.shell
            .world()
            .get::<nekoland_shell::components::LayoutRect>(entity)
            .map(|rect| {
                smithay::utils::Rectangle::new(
                    smithay::utils::Point::from((rect.0.x as i32, rect.0.y as i32)),
                    smithay::utils::Size::from((
                        rect.0.width.max(1.0) as i32,
                        rect.0.height.max(1.0) as i32,
                    )),
                )
            })
            .unwrap_or_default()
    }
}

impl VirtualKeyboardHandler for Nekoland {
    fn process_virtual_keyboard_event(&mut self, event: InputEvent<VirtualKeyboardBackend>) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        match event {
            InputEvent::DeviceAdded { device }
            | InputEvent::Special(VirtualKeyboardSpecialEvent::KeymapChanged { device }) => {
                if let Some(keymap) = device.keymap()
                    && let Err(error) = keyboard.set_keymap_from_keymap_file(self, keymap)
                {
                    tracing::warn!(%error, "failed to apply virtual keyboard keymap");
                }
            }
            InputEvent::Keyboard { event } => {
                let serial = smithay::utils::Serial::from(self.next_serial);
                self.next_serial = self.next_serial.saturating_add(1);
                self.last_input_serial = Some(serial);
                let code = event.key_code();
                let key_state = event.state();
                let time = event.time();
                let device = event.device();
                use smithay::wayland::input_method::InputMethodSeat;
                let bypass_grab = self
                    .seat
                    .input_method()
                    .keyboard_grab_client()
                    .zip(device.client())
                    .is_some_and(|(grab, keyboard)| grab == keyboard);
                if bypass_grab {
                    keyboard
                        .input_forward_bypassing_grab(self, code, key_state, serial, time, true);
                } else {
                    keyboard.input_from_source(
                        device.source(),
                        self,
                        code,
                        key_state,
                        serial,
                        time,
                        |_state, _modifiers, _keysym| {
                            smithay::input::keyboard::FilterResult::<()>::Forward
                        },
                    );
                }
            }
            InputEvent::Special(VirtualKeyboardSpecialEvent::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            }) => {
                keyboard.with_xkb_state(self, |mut context| {
                    context.set_modifier_mask(mods_depressed, mods_latched, mods_locked, group)
                });
            }
            InputEvent::DeviceRemoved { .. } => {
                let config = self
                    .shell
                    .world()
                    .get_resource::<nekoland_shell::ShellConfig>()
                    .map(|config| config.0.input.keyboard.clone())
                    .unwrap_or_default();
                let xkb = smithay::input::keyboard::XkbConfig {
                    rules: &config.rules,
                    model: &config.model,
                    layout: &config.layout,
                    variant: &config.variant,
                    options: Some(config.options.clone()),
                };
                if let Err(error) = keyboard.set_xkb_config(self, xkb) {
                    tracing::warn!(%error, "failed to restore physical keymap");
                }
            }
            _ => {}
        }
    }
}

pub fn initialize_socket(
    event_loop: &mut smithay::reexports::calloop::EventLoop<'static, Nekoland>,
    socket_name: Option<&str>,
) -> anyhow::Result<std::ffi::OsString> {
    let listening = match socket_name {
        Some(name) => ListeningSocketSource::with_name(name)?,
        None => ListeningSocketSource::new_auto()?,
    };
    let name = listening.socket_name().to_os_string();
    let handle = event_loop.handle();
    handle.insert_source(listening, |stream, _, state: &mut Nekoland| {
        let _ = state
            .dh
            .insert_client(stream, Arc::new(ClientState::default()));
    })?;
    Ok(name)
}

const MAX_WINDOW_ICON_SIDE: usize = 256;
const MAX_WINDOW_ICON_PIXELS: usize = MAX_WINDOW_ICON_SIDE * MAX_WINDOW_ICON_SIDE;

fn decode_toplevel_icon_buffers(buffers: &[(WlBuffer, i32)]) -> Option<(u32, u32, Vec<u8>)> {
    buffers
        .iter()
        .filter_map(|(buffer, _scale)| decode_icon_buffer(buffer))
        .max_by_key(|(width, height, _)| *width as usize * *height as usize)
}

fn decode_icon_buffer(buffer: &WlBuffer) -> Option<(u32, u32, Vec<u8>)> {
    smithay::wayland::shm::with_buffer_contents(buffer, |ptr, len, data| {
        let width = usize::try_from(data.width).ok()?;
        let height = usize::try_from(data.height).ok()?;
        let stride = usize::try_from(data.stride).ok()?;
        let offset = usize::try_from(data.offset).ok()?;
        let pixels = width.checked_mul(height)?;
        let row_bytes = width.checked_mul(4)?;
        let span = stride.checked_mul(height)?;
        if width == 0
            || height == 0
            || width != height
            || pixels > MAX_WINDOW_ICON_PIXELS
            || stride < row_bytes
            || offset.checked_add(span)? > len
        {
            return None;
        }
        // smithay only guarantees the pointer for the duration of this
        // callback, and the client may mutate the pool concurrently. Copy the
        // bytes before creating Rust slices over them.
        let mut source = vec![0; span];
        unsafe {
            ptr::copy_nonoverlapping(ptr.add(offset), source.as_mut_ptr(), span);
        }
        let rgba = convert_icon_pixels(&source, stride, width, height, data.format)?;
        Some((width as u32, height as u32, rgba))
    })
    .ok()
    .flatten()
}

fn convert_icon_pixels(
    source: &[u8],
    stride: usize,
    width: usize,
    height: usize,
    format: wl_shm::Format,
) -> Option<Vec<u8>> {
    let row_bytes = width.checked_mul(4)?;
    if source.len() < stride.checked_mul(height)? || stride < row_bytes {
        return None;
    }
    let mut rgba = vec![0; width.checked_mul(height)?.checked_mul(4)?];
    for row in 0..height {
        let source_row = &source[row * stride..row * stride + row_bytes];
        let target_row = &mut rgba[row * row_bytes..(row + 1) * row_bytes];
        for (source_pixel, target_pixel) in source_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(target_row.as_chunks_mut::<4>().0)
        {
            let [a, b, c, d] = *source_pixel;
            let [red, green, blue, alpha] = match format {
                wl_shm::Format::Argb8888 => [c, b, a, d],
                wl_shm::Format::Xrgb8888 => [c, b, a, 255],
                wl_shm::Format::Abgr8888 => [a, b, c, d],
                wl_shm::Format::Xbgr8888 => [a, b, c, 255],
                _ => return None,
            };
            *target_pixel = [red, green, blue, alpha];
        }
    }
    Some(rgba)
}

pub(crate) fn sync_toplevel_icon(state: &mut Nekoland, surface: &WlSurface) {
    let Some(entity) = runtime::surface_entity(surface) else {
        return;
    };
    let (icon_name, buffers) = smithay::wayland::compositor::with_states(surface, |states| {
        let mut cache = states
            .cached_state
            .get::<smithay::wayland::xdg_toplevel_icon::ToplevelIconCachedState>();
        let current = cache.current();
        (
            current.icon_name().map(str::to_owned),
            current.buffers().to_vec(),
        )
    });
    if let Some((width, height, rgba)) = decode_toplevel_icon_buffers(&buffers) {
        tracing::debug!(?entity, width, height, "applied xdg-toplevel-icon buffer");
        state
            .handles
            .window_icons
            .insert(entity, WindowIcon::new(width, height, rgba));
    } else {
        tracing::debug!(
            ?entity,
            buffers = buffers.len(),
            "cleared xdg-toplevel-icon"
        );
        state.handles.window_icons.remove(&entity);
    }
    let (app_id, title) = state
        .shell
        .world()
        .get::<nekoland_shell::components::AppInfo>(entity)
        .map(|info| (info.app_id.clone(), info.title.clone()))
        .unwrap_or_default();
    state.shell.sync_window(
        entity,
        None,
        &app_id,
        &title,
        Some(icon_name),
        None,
        None,
        nekoland_shell::components::ParentChange::Keep,
        None,
        false,
    );
    state.queue_all_outputs();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_icon_buffers_are_converted_to_rgba_with_alpha() {
        let source = [
            0x30, 0x20, 0x10, 0xff, // B G R A -> R G B A
            0x60, 0x50, 0x40, 0x80,
        ];
        let rgba = convert_icon_pixels(&source, 8, 2, 1, wl_shm::Format::Argb8888).unwrap();
        assert_eq!(rgba, vec![0x10, 0x20, 0x30, 0xff, 0x40, 0x50, 0x60, 0x80]);
    }

    #[test]
    fn xrgb_icon_buffers_get_opaque_alpha() {
        let source = [0x30, 0x20, 0x10, 0x00];
        let rgba = convert_icon_pixels(&source, 4, 1, 1, wl_shm::Format::Xrgb8888).unwrap();
        assert_eq!(rgba, vec![0x10, 0x20, 0x30, 0xff]);
    }

    #[test]
    fn icon_buffers_reject_short_rows_and_unsupported_formats() {
        assert_eq!(
            convert_icon_pixels(&[0; 3], 3, 1, 1, wl_shm::Format::Argb8888),
            None
        );
        assert_eq!(
            convert_icon_pixels(&[0; 4], 4, 1, 1, wl_shm::Format::Rgb565),
            None
        );
    }
}
