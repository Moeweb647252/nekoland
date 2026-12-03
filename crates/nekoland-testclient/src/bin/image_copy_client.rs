use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    os::unix::io::AsFd,
    path::PathBuf,
};

use anyhow::Context;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{wl_buffer, wl_display, wl_output, wl_registry, wl_shm, wl_shm_pool},
};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1, ext_output_image_capture_source_manager_v1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1, ext_image_copy_capture_manager_v1,
    ext_image_copy_capture_session_v1,
};

#[derive(Debug, Clone, Copy)]
struct SessionData;

#[derive(Debug, Clone, Copy)]
struct FrameData;

struct State {
    running: bool,
    ready: bool,
    report: Option<PathBuf>,
    shm: Option<wl_shm::WlShm>,
    output: Option<wl_output::WlOutput>,
    output_source_manager:
        Option<ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1>,
    capture_manager: Option<ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1>,
    session: Option<ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1>,
    width: u32,
    height: u32,
    format: Option<wl_shm::Format>,
    constraints_done: bool,
    frame_started: bool,
    source: Option<ext_image_capture_source_v1::ExtImageCaptureSourceV1>,
    buffer: Option<Buffer>,
}

struct Buffer {
    _file: File,
    _pool: wl_shm_pool::WlShmPool,
    _buffer: wl_buffer::WlBuffer,
    ptr: *mut u8,
    len: usize,
}

impl State {
    fn report(&self, text: &str) {
        let Some(path) = &self.report else {
            return;
        };
        let _ = std::fs::write(path, text);
    }

    fn create_frame_if_ready(&mut self, qh: &QueueHandle<Self>) {
        if self.frame_started || !self.constraints_done || self.width == 0 || self.height == 0 {
            return;
        }
        let Some(format) = self.format else {
            return;
        };
        let Some(shm) = &self.shm else {
            return;
        };
        let Some(session) = &self.session else {
            return;
        };
        let width = self.width;
        let height = self.height;
        let stride = width as usize * 4;
        let len = stride * height as usize;
        let mut file = tempfile::tempfile().unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(&vec![0u8; len]).unwrap();
        file.flush().unwrap();
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            stride as i32,
            format,
            qh,
            (),
        );
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_fd().as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            self.report("mmap-failed");
            self.running = false;
            return;
        }
        let frame = session.create_frame(qh, FrameData);
        frame.attach_buffer(&buffer);
        frame.damage_buffer(0, 0, width as i32, height as i32);
        frame.capture();
        self.frame_started = true;
        self.buffer = Some(Buffer {
            _file: file,
            _pool: pool,
            _buffer: buffer,
            ptr: ptr.cast(),
            len,
        });
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name, interface, ..
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "wl_shm" => {
                state.shm = Some(registry.bind::<wl_shm::WlShm, _, _>(name, 1, qh, ()));
            }
            "wl_output" if state.output.is_none() => {
                state.output = Some(registry.bind::<wl_output::WlOutput, _, _>(name, 4, qh, ()));
            }
            "ext_output_image_capture_source_manager_v1" => {
                state.output_source_manager = Some(registry.bind::<
                    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
                    _,
                    _,
                >(name, 1, qh, ()));
            }
            "ext_image_copy_capture_manager_v1" => {
                state.capture_manager = Some(registry.bind::<
                    ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
                    _,
                    _,
                >(name, 1, qh, ()));
            }
            _ => {}
        }
    }
}

impl Dispatch<ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1, ()>
    for State
{
    fn event(
        _: &mut Self,
        _: &ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        _: ext_output_image_capture_source_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ext_image_capture_source_v1::ExtImageCaptureSourceV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        _: ext_image_capture_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
        _: ext_image_copy_capture_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1, SessionData>
    for State
{
    fn event(
        state: &mut Self,
        _: &ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        _: &SessionData,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => {
                state.width = width;
                state.height = height;
            }
            ext_image_copy_capture_session_v1::Event::ShmFormat { format } => {
                let format = match format {
                    WEnum::Value(format) => format,
                    WEnum::Unknown(_) => return,
                };
                if matches!(format, wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888) {
                    state.format = Some(format);
                }
            }
            ext_image_copy_capture_session_v1::Event::Done => {
                state.constraints_done = true;
                state.create_frame_if_ready(qh);
            }
            ext_image_copy_capture_session_v1::Event::Stopped => {
                state.report("stopped");
                state.running = false;
            }
            _ => {}
        }
    }
}

impl Dispatch<ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1, FrameData> for State {
    fn event(
        state: &mut Self,
        _: &ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        _: &FrameData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_frame_v1::Event::Ready => {
                state.ready = true;
                if let Some(buffer) = &state.buffer {
                    let pixels = unsafe { std::slice::from_raw_parts(buffer.ptr, buffer.len) };
                    let center = ((state.height as usize / 2) * state.width as usize
                        + state.width as usize / 2)
                        * 4;
                    let corner = 0;
                    let sample = |offset: usize| {
                        [
                            pixels[offset],
                            pixels[offset + 1],
                            pixels[offset + 2],
                            pixels[offset + 3],
                        ]
                    };
                    state.report(&format!(
                        "ready {}x{} {:?} {:?} {:?}",
                        state.width,
                        state.height,
                        state.format,
                        sample(center),
                        sample(corner),
                    ));
                }
                state.running = false;
            }
            ext_image_copy_capture_frame_v1::Event::Failed { reason } => {
                state.report(&format!("failed {reason:?}"));
                state.running = false;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_display::WlDisplay, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_display::WlDisplay,
        _: wl_display::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(State: ignore wl_output::WlOutput);
wayland_client::delegate_noop!(State: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(State: ignore wl_buffer::WlBuffer);

fn main() -> anyhow::Result<()> {
    let mut report = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--report" => report = Some(PathBuf::from(args.next().context("--report")?)),
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    let connection = Connection::connect_to_env().context("connect to Wayland")?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let mut state = State {
        running: true,
        ready: false,
        report,
        shm: None,
        output: None,
        output_source_manager: None,
        capture_manager: None,
        session: None,
        width: 0,
        height: 0,
        format: None,
        constraints_done: false,
        frame_started: false,
        source: None,
        buffer: None,
    };
    for _ in 0..3 {
        queue.roundtrip(&mut state)?;
    }
    let output = state.output.clone().context("wl_output missing")?;
    let source_manager = state
        .output_source_manager
        .clone()
        .context("output image capture source manager missing")?;
    let capture_manager = state
        .capture_manager
        .clone()
        .context("image copy capture manager missing")?;
    let source = source_manager.create_source(&output, &qh, ());
    state.source = Some(source.clone());
    let session = capture_manager.create_session(
        &source,
        ext_image_copy_capture_manager_v1::Options::empty(),
        &qh,
        SessionData,
    );
    state.session = Some(session);
    connection.flush()?;
    while state.running {
        queue.blocking_dispatch(&mut state)?;
    }
    if !state.ready {
        anyhow::bail!("capture did not produce a ready frame");
    }
    Ok(())
}

use std::os::fd::AsRawFd;
