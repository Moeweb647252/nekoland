use std::{
    collections::HashSet,
    os::unix::io::{AsFd, OwnedFd},
    path::{Path, PathBuf},
};

use smithay::{
    backend::{
        allocator::{
            Format, Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmDeviceNotifier, DrmEvent, DrmNode, NodeType,
            compositor::{DrmCompositor, FrameFlags},
            exporter::gbm::GbmFramebufferExporter,
        },
        egl::{EGLContext, EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            Bind, Offscreen,
            damage::OutputDamageTracker,
            gles::{GlesRenderer, GlesTexture},
        },
        session::{
            Session,
            libseat::{LibSeatSession, LibSeatSessionNotifier},
        },
        udev::{UdevBackend, all_gpus, primary_gpu},
    },
    output::{Mode, Output, PhysicalProperties, Scale},
    reexports::{
        calloop::LoopHandle,
        drm::control::{ModeTypeFlags, connector, crtc},
        input::Libinput,
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Point, Size, Transform},
};
use smithay_drm_extras::{
    display_info,
    drm_scanner::{DrmScanEvent, DrmScanner},
};

use crate::{bridge::NekoElement, state::Nekoland};

pub type TtyCompositor =
    DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

pub struct TtyOutput {
    pub name: String,
    pub output: Output,
    pub crtc: crtc::Handle,
    pub connector: connector::Handle,
    pub internal: bool,
    pub mode: Mode,
    pub size: Size<i32, smithay::utils::Physical>,
    pub scale: f64,
    pub transform: Transform,
    pub refresh_mhz: u32,
    /// Primary-plane format/modifier pairs reported by KMS, limited to formats
    /// the renderer can also import for the compositing fallback.
    pub scanout_formats: Vec<Format>,
    pub compositor: TtyCompositor,
    pub capture: Option<GlesTexture>,
    pub capture_damage: OutputDamageTracker,
    pub capture_age: usize,
    pub frames_rendered: u64,
    pub frames_skipped: u64,
    pub cpu_us_total: u64,
    pub cpu_us_max: u64,
    pub last_vblank: Option<std::time::Duration>,
}

impl TtyOutput {
    pub fn render_size(&self) -> Size<i32, smithay::utils::Physical> {
        self.transform.transform_size(self.size)
    }

    /// Capture textures keep the logical orientation so screenshots and
    /// image-copy clients see the same coordinates as layout and hit testing.
    /// Only the scanout compositor applies the output rotation.
    fn capture_render_size(&self) -> Size<i32, smithay::utils::Physical> {
        self.render_size()
    }

    pub fn render(
        &mut self,
        renderer: &mut GlesRenderer,
        elements: &[NekoElement],
        clear_color: smithay::backend::renderer::Color32F,
        capture_needed: bool,
    ) -> anyhow::Result<(
        bool,
        smithay::backend::renderer::element::RenderElementStates,
    )> {
        if capture_needed {
            self.capture_frame(renderer, elements, clear_color)?;
        } else {
            self.capture_age = 0;
        }
        let result =
            self.compositor
                .render_frame(renderer, elements, clear_color, FrameFlags::DEFAULT)?;
        let states = result.states;
        if result.is_empty {
            self.frames_skipped = self.frames_skipped.saturating_add(1);
            return Ok((false, states));
        }
        self.compositor.queue_frame(())?;
        self.frames_rendered = self.frames_rendered.saturating_add(1);
        Ok((true, states))
    }

    /// Recreate the capture target so a snapshot never reuses pixels from an
    /// older screenshot or image-copy request.
    pub fn reset_capture_texture(&mut self) {
        self.capture = None;
        self.capture_age = 0;
    }

    fn ensure_capture_texture(&mut self, renderer: &mut GlesRenderer) -> anyhow::Result<()> {
        if self.capture.is_none() {
            let size = self.capture_render_size();
            self.capture = Some(renderer.create_buffer(
                Fourcc::Xrgb8888,
                smithay::utils::Size::<i32, smithay::utils::Buffer>::from((size.w, size.h)),
            )?);
            self.capture_damage = OutputDamageTracker::new(size, self.scale, Transform::Normal);
            self.capture_age = 0;
        }
        Ok(())
    }

    pub fn capture_texture(&self) -> Option<&GlesTexture> {
        self.capture.as_ref()
    }

    pub fn capture_frame(
        &mut self,
        renderer: &mut GlesRenderer,
        elements: &[NekoElement],
        clear_color: smithay::backend::renderer::Color32F,
    ) -> anyhow::Result<()> {
        self.ensure_capture_texture(renderer)?;
        let mut framebuffer = renderer.bind(
            self.capture
                .as_mut()
                .expect("capture texture created above"),
        )?;
        let age = self.capture_age.min(1);
        self.capture_age = 1;
        let _ = self.capture_damage.render_output(
            renderer,
            &mut framebuffer,
            age,
            elements,
            clear_color,
        )?;
        drop(framebuffer);
        Ok(())
    }

    pub fn set_transform(
        &mut self,
        _renderer: &mut GlesRenderer,
        transform: Transform,
    ) -> anyhow::Result<()> {
        if self.transform == transform {
            return Ok(());
        }
        self.transform = transform;
        let size = self.capture_render_size();
        self.capture = None;
        // The capture texture follows the same logical orientation as the UI
        // scene. The scanout compositor still applies `transform` to the DRM
        // buffer; applying it again here would clip a rotated scene against a
        // logical-sized capture buffer.
        self.capture_damage = OutputDamageTracker::new(size, self.scale, Transform::Normal);
        self.capture_age = 0;
        Ok(())
    }

    pub fn set_mode(
        &mut self,
        _renderer: &mut GlesRenderer,
        size: Size<i32, smithay::utils::Physical>,
        refresh_mhz: u32,
    ) -> anyhow::Result<()> {
        self.size = size;
        self.refresh_mhz = refresh_mhz;
        let render_size = self.capture_render_size();
        self.capture = None;
        self.capture_damage = OutputDamageTracker::new(render_size, self.scale, Transform::Normal);
        self.capture_age = 0;
        Ok(())
    }

    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
        self.capture = None;
        self.capture_damage =
            OutputDamageTracker::new(self.capture_render_size(), scale, Transform::Normal);
        self.capture_age = 0;
    }

    pub fn frame_submitted(&mut self) -> anyhow::Result<()> {
        let _ = self.compositor.frame_submitted()?;
        Ok(())
    }

    pub fn clear(&mut self) -> anyhow::Result<()> {
        self.compositor.clear()?;
        Ok(())
    }

    pub fn reset_state(&mut self) -> anyhow::Result<()> {
        self.compositor.reset_state()?;
        Ok(())
    }

    pub fn record_frame_time(&mut self, elapsed: std::time::Duration) {
        let micros = elapsed.as_micros().min(u64::MAX as u128) as u64;
        self.cpu_us_total = self.cpu_us_total.saturating_add(micros);
        self.cpu_us_max = self.cpu_us_max.max(micros);
    }

    pub fn cpu_us_avg(&self) -> u64 {
        self.cpu_us_total / self.frames_rendered.max(1)
    }
}

pub struct TtyBackend {
    pub renderer: GlesRenderer,
    pub session: LibSeatSession,
    pub outputs: Vec<TtyOutput>,
    pub drm: DrmDevice,
    pub gbm: GbmDevice<DrmDeviceFd>,
    pub scanner: DrmScanner,
    pub node_path: PathBuf,
    pub dev_id: libc::dev_t,
    pub render_node: Option<DrmNode>,
    pub notifier: Option<DrmDeviceNotifier>,
    pub udev: Option<UdevBackend>,
    pub session_notifier: Option<LibSeatSessionNotifier>,
    pub libinput: Libinput,
    pub libinput_backend: Option<LibinputInputBackend>,
    pub capture_requests: HashSet<String>,
    pub paused: bool,
}

impl TtyBackend {
    pub fn new(
        config: &nekoland_config::Config,
        _dh: &smithay::reexports::wayland_server::DisplayHandle,
    ) -> anyhow::Result<Self> {
        let (mut session, session_notifier) = LibSeatSession::new()
            .map_err(|error| anyhow::anyhow!("failed to open libseat session: {error}"))?;
        let seat_name = session.seat().to_owned();
        let node_path = choose_device(&mut session, &config.debug.render_node)?;
        let dev_id = DrmNode::from_path(&node_path)
            .map(|node| node.dev_id())
            .unwrap_or_default();
        let fd = session
            .open(
                &node_path,
                OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
            )
            .map_err(|error| {
                anyhow::anyhow!(
                    "failed to open {} through seatd: {error}",
                    node_path.display()
                )
            })?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (mut drm, notifier) = DrmDevice::new(fd.clone(), true)
            .map_err(|error| anyhow::anyhow!("failed to initialize DRM device: {error}"))?;
        let gbm = GbmDevice::new(fd)
            .map_err(|error| anyhow::anyhow!("failed to initialize GBM device: {error}"))?;

        let display = unsafe { EGLDisplay::new(gbm.clone()) }
            .map_err(|error| anyhow::anyhow!("failed to create EGL display: {error}"))?;
        let render_node = EGLDevice::device_for_display(&display)
            .ok()
            .and_then(|device| device.try_get_render_node().ok().flatten());
        let context = EGLContext::new(&display)
            .map_err(|error| anyhow::anyhow!("failed to create EGL context: {error}"))?;
        let mut renderer = unsafe { GlesRenderer::new(context) }
            .map_err(|error| anyhow::anyhow!("failed to create GLES renderer: {error}"))?;

        let mut scanner = DrmScanner::new();
        let scan = scanner
            .scan_connectors(&drm)
            .map_err(|error| anyhow::anyhow!("failed to scan DRM connectors: {error}"))?;
        let mut outputs = Vec::new();
        for event in scan {
            if let DrmScanEvent::Connected {
                connector,
                crtc: Some(crtc),
            } = event
                && let Some(output) =
                    create_output(&mut drm, &gbm, &mut renderer, connector, crtc, config)?
            {
                outputs.push(output);
            }
        }
        if outputs.is_empty() {
            anyhow::bail!("the selected DRM device has no connected outputs");
        }

        let mut libinput_context = Libinput::new_with_udev::<
            LibinputSessionInterface<LibSeatSession>,
        >(session.clone().into());
        libinput_context
            .udev_assign_seat(&seat_name)
            .map_err(|_| anyhow::anyhow!("failed to assign libinput seat {seat_name}"))?;
        let libinput_backend = LibinputInputBackend::new(libinput_context.clone());
        let udev = UdevBackend::new(&seat_name).ok();

        Ok(Self {
            renderer,
            session,
            outputs,
            drm,
            gbm,
            scanner,
            node_path,
            dev_id,
            render_node,
            notifier: Some(notifier),
            udev,
            session_notifier: Some(session_notifier),
            libinput: libinput_context,
            libinput_backend: Some(libinput_backend),
            capture_requests: HashSet::new(),
            paused: false,
        })
    }

    pub fn output(&self, name: &str) -> Option<&TtyOutput> {
        self.outputs.iter().find(|output| output.name == name)
    }

    pub fn output_mut(&mut self, name: &str) -> Option<&mut TtyOutput> {
        self.outputs.iter_mut().find(|output| output.name == name)
    }

    pub fn output_by_crtc(&self, crtc: crtc::Handle) -> Option<&TtyOutput> {
        self.outputs.iter().find(|output| output.crtc == crtc)
    }

    pub fn install_sources(
        &mut self,
        handle: &LoopHandle<'static, Nekoland>,
    ) -> anyhow::Result<()> {
        if let Some(notifier) = self.notifier.take() {
            handle
                .insert_source(notifier, |event, metadata, state: &mut Nekoland| {
                    state.on_drm_event(event, metadata);
                })
                .map_err(|error| anyhow::anyhow!("failed to install DRM source: {error:?}"))?;
        }
        if let Some(udev) = self.udev.take() {
            handle
                .insert_source(udev, |event, _, state: &mut Nekoland| {
                    state.on_udev_event(event);
                })
                .map_err(|error| anyhow::anyhow!("failed to install udev source: {error:?}"))?;
        }
        if let Some(backend) = self.libinput_backend.take() {
            handle
                .insert_source(backend, |event, _, state: &mut Nekoland| {
                    state.on_libinput_event(event);
                })
                .map_err(|error| anyhow::anyhow!("failed to install libinput source: {error:?}"))?;
        }
        if let Some(notifier) = self.session_notifier.take() {
            handle
                .insert_source(notifier, |event, _, state: &mut Nekoland| {
                    state.on_session_event(event);
                })
                .map_err(|error| anyhow::anyhow!("failed to install session source: {error:?}"))?;
        }
        Ok(())
    }

    pub fn rescan_outputs(
        &mut self,
        config: &nekoland_config::Config,
    ) -> anyhow::Result<(Vec<String>, Vec<String>)> {
        let events = self
            .scanner
            .scan_connectors(&self.drm)
            .map_err(|error| anyhow::anyhow!("failed to scan DRM connectors: {error}"))?;
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let TtyBackend {
            renderer,
            outputs,
            drm,
            gbm,
            ..
        } = self;
        for event in events.iter() {
            match event {
                DrmScanEvent::Disconnected {
                    crtc: Some(crtc), ..
                }
                | DrmScanEvent::Changed {
                    crtc: Some(crtc), ..
                } => {
                    if let Some(position) = outputs.iter().position(|output| output.crtc == crtc) {
                        removed.push(outputs.remove(position).name);
                    }
                }
                _ => {}
            }
        }
        for event in events {
            if let DrmScanEvent::Connected {
                connector,
                crtc: Some(crtc),
            } = event
                && !outputs
                    .iter()
                    .any(|output| output.connector == connector.handle())
                && let Some(output) = create_output(drm, gbm, renderer, connector, crtc, config)?
            {
                added.push(output.name.clone());
                outputs.push(output);
            }
        }
        Ok((added, removed))
    }

    pub fn pause(&mut self) {
        if self.paused {
            return;
        }
        self.paused = true;
        self.libinput.suspend();
        self.drm.pause();
    }

    pub fn resume(&mut self) -> anyhow::Result<()> {
        if !self.paused {
            return Ok(());
        }
        self.drm
            .activate(false)
            .map_err(|error| anyhow::anyhow!("failed to activate DRM device: {error}"))?;
        for output in &mut self.outputs {
            output.reset_state()?;
        }
        self.libinput
            .resume()
            .map_err(|error| anyhow::anyhow!("failed to resume libinput: {error:?}"))?;
        self.paused = false;
        Ok(())
    }

    pub fn request_capture(&mut self, output: &str) {
        self.capture_requests.insert(output.to_owned());
    }

    pub fn take_capture_request(&mut self, output: &str) -> bool {
        self.capture_requests.remove(output)
    }
}

fn choose_device(session: &mut LibSeatSession, configured: &str) -> anyhow::Result<PathBuf> {
    if !configured.is_empty() {
        return Ok(PathBuf::from(configured));
    }
    let seat = session.seat().to_owned();
    let mut candidates = Vec::new();
    if let Ok(Some(path)) = primary_gpu(&seat) {
        candidates.push(path);
    }
    if let Ok(devices) = all_gpus(&seat) {
        for path in devices {
            if !candidates.contains(&path) {
                candidates.push(path);
            }
        }
    }
    for path in candidates {
        if device_has_display(session, &path) {
            return Ok(path);
        }
    }
    anyhow::bail!("no DRM device found for seat {seat}")
}

fn device_has_display(session: &mut LibSeatSession, path: &Path) -> bool {
    let Ok(owned) = session.open(path, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY) else {
        return false;
    };
    let device_fd = DeviceFd::from(owned);
    let result = (|| {
        let drm_fd = DrmDeviceFd::new(device_fd.clone());
        let device: DrmDevice = DrmDevice::new(drm_fd, false).ok()?.0;
        use smithay::reexports::drm::control::Device as _;
        let resources = device.resource_handles().ok()?;
        let found = resources.connectors().iter().any(|handle| {
            device
                .get_connector(*handle, false)
                .is_ok_and(|info| info.state() == connector::State::Connected)
        });
        Some(found)
    })()
    .unwrap_or(false);
    if let Ok(fd) = TryInto::<OwnedFd>::try_into(device_fd) {
        let _ = session.close(fd);
    }
    result
}

pub fn auto_scale(size_mm: (u32, u32), mode: Mode) -> f64 {
    let physical = (mode.size.w.max(0) as u32, mode.size.h.max(0) as u32);
    nekoland_config::guess_monitor_scale(size_mm, physical)
}

fn output_identity(drm: &DrmDevice, connector: &connector::Info) -> (String, bool, Output) {
    let display_info = display_info::for_connector(drm, connector.handle());
    let make = display_info
        .as_ref()
        .and_then(|info| info.make())
        .unwrap_or_else(|| "Unknown".to_owned());
    let model = display_info
        .as_ref()
        .and_then(|info| info.model())
        .unwrap_or_else(|| "Unknown".to_owned());
    let serial_number = display_info
        .as_ref()
        .and_then(|info| info.serial())
        .unwrap_or_default();
    let name = format!(
        "{}-{}",
        connector.interface().as_str(),
        connector.interface_id()
    );
    let internal = matches!(connector.interface().as_str(), "eDP" | "DSI" | "LVDS");
    let (mm_width, mm_height) = connector.size().unwrap_or((0, 0));
    let output = Output::new(
        name.clone(),
        PhysicalProperties {
            size: Size::from((mm_width as i32, mm_height as i32)),
            subpixel: connector.subpixel().into(),
            make,
            model,
            serial_number,
        },
    );
    (name, internal, output)
}

fn create_output(
    drm: &mut DrmDevice,
    gbm: &GbmDevice<DrmDeviceFd>,
    renderer: &mut GlesRenderer,
    connector: connector::Info,
    crtc: crtc::Handle,
    config: &nekoland_config::Config,
) -> anyhow::Result<Option<TtyOutput>> {
    let Some(mode) = connector
        .modes()
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| connector.modes().first())
        .copied()
    else {
        return Ok(None);
    };
    let (name, internal, output) = output_identity(drm, &connector);
    let wl_mode = Mode::from(mode);
    let settings = config
        .output
        .outputs
        .get(if internal { "internal" } else { name.as_str() })
        .or_else(|| config.output.outputs.get(&name));
    let scale = settings
        .and_then(|settings| settings.scale)
        .unwrap_or_else(|| auto_scale(connector.size().unwrap_or((0, 0)), wl_mode));
    output.set_preferred(wl_mode);
    output.change_current_state(
        Some(wl_mode),
        Some(Transform::Normal),
        Some(Scale::Fractional(scale)),
        Some(Point::from((0, 0))),
    );
    let surface = drm.create_surface(crtc, mode, &[connector.handle()])?;
    let planes = drm.planes(&crtc).ok();
    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );
    let import_node = DrmNode::from_file(gbm.as_fd()).ok();
    let exporter = GbmFramebufferExporter::new(gbm.clone(), import_node.into());
    let render_formats = filter_formats(
        renderer
            .egl_context()
            .dmabuf_render_formats()
            .iter()
            .copied(),
        config.debug.linear_buffers,
    );
    let compositor = DrmCompositor::new(
        &output,
        surface,
        planes,
        allocator,
        exporter,
        [Fourcc::Xrgb8888, Fourcc::Argb8888],
        render_formats,
        drm.cursor_size(),
        Some(gbm.clone()),
    )
    .map_err(|error| anyhow::anyhow!("failed to create DRM compositor for {name}: {error}"))?;
    let scanout_formats = filter_formats(
        compositor.surface().plane_info().formats.iter().copied(),
        config.debug.linear_buffers,
    );
    let size = Size::<i32, smithay::utils::Physical>::from((wl_mode.size.w, wl_mode.size.h));
    let capture_size = Transform::Normal.transform_size(size);
    Ok(Some(TtyOutput {
        name,
        output,
        crtc,
        connector: connector.handle(),
        internal,
        mode: wl_mode,
        size,
        scale,
        transform: Transform::Normal,
        refresh_mhz: wl_mode.refresh as u32,
        scanout_formats,
        compositor,
        capture: None,
        capture_damage: OutputDamageTracker::new(capture_size, scale, Transform::Normal),
        capture_age: 0,
        frames_rendered: 0,
        frames_skipped: 0,
        cpu_us_total: 0,
        cpu_us_max: 0,
        last_vblank: None,
    }))
}

pub fn display_node(path: &Path) -> Option<DrmNode> {
    DrmNode::from_path(path)
        .ok()
        .and_then(|node| node.node_with_type(NodeType::Primary).and_then(Result::ok))
}

fn filter_formats(formats: impl IntoIterator<Item = Format>, linear_only: bool) -> Vec<Format> {
    formats
        .into_iter()
        .filter(|format| {
            !linear_only || format.modifier == smithay::backend::allocator::Modifier::Linear
        })
        .collect()
}

pub type TtyEvent = (DrmEvent, Option<smithay::backend::drm::DrmEventMetadata>);

pub fn input_event_kind(event: &InputEvent<LibinputInputBackend>) -> &'static str {
    match event {
        InputEvent::DeviceAdded { .. } => "device-added",
        InputEvent::DeviceRemoved { .. } => "device-removed",
        InputEvent::Keyboard { .. } => "keyboard",
        InputEvent::PointerMotion { .. } => "pointer-motion",
        InputEvent::PointerMotionAbsolute { .. } => "pointer-motion-absolute",
        InputEvent::PointerButton { .. } => "pointer-button",
        InputEvent::PointerAxis { .. } => "pointer-axis",
        InputEvent::TouchDown { .. } => "touch-down",
        InputEvent::TouchMotion { .. } => "touch-motion",
        InputEvent::TouchUp { .. } => "touch-up",
        InputEvent::TouchFrame { .. } => "touch-frame",
        InputEvent::TouchCancel { .. } => "touch-cancel",
        InputEvent::TabletToolAxis { .. } => "tablet-tool-axis",
        InputEvent::TabletToolProximity { .. } => "tablet-tool-proximity",
        InputEvent::TabletToolTip { .. } => "tablet-tool-tip",
        InputEvent::TabletToolButton { .. } => "tablet-tool-button",
        InputEvent::GestureSwipeBegin { .. } => "gesture-swipe-begin",
        InputEvent::GestureSwipeUpdate { .. } => "gesture-swipe-update",
        InputEvent::GestureSwipeEnd { .. } => "gesture-swipe-end",
        InputEvent::GesturePinchBegin { .. } => "gesture-pinch-begin",
        InputEvent::GesturePinchUpdate { .. } => "gesture-pinch-update",
        InputEvent::GesturePinchEnd { .. } => "gesture-pinch-end",
        InputEvent::GestureHoldBegin { .. } => "gesture-hold-begin",
        InputEvent::GestureHoldEnd { .. } => "gesture-hold-end",
        InputEvent::SwitchToggle { .. } => "switch-toggle",
        InputEvent::Special(_) => "special",
    }
}

#[cfg(test)]
mod tests {
    use super::{auto_scale, filter_formats};
    use smithay::backend::allocator::{Format, Fourcc, Modifier};

    #[test]
    fn auto_scale_uses_guess_monitor_scale_and_falls_back_to_one() {
        let mode = smithay::output::Mode {
            size: smithay::utils::Size::from((2560, 1600)),
            refresh: 60_000,
        };
        assert_eq!(auto_scale((286, 179), mode), 1.75);
        assert_eq!(auto_scale((0, 0), mode), 1.0);
    }

    #[test]
    fn linear_buffer_debug_filter_keeps_only_linear_formats() {
        let linear = Format {
            code: Fourcc::Xrgb8888,
            modifier: Modifier::Linear,
        };
        let tiled = Format {
            code: Fourcc::Argb8888,
            modifier: Modifier::Invalid,
        };
        let formats = [linear, tiled];

        assert_eq!(filter_formats(formats, true), vec![linear]);
        assert_eq!(filter_formats(formats, false), formats.to_vec());
    }
}
