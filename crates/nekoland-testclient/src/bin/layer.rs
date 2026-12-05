use std::os::unix::io::AsFd;

use anyhow::Context;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_display, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_surface,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

struct FrameReport {
    path: std::path::PathBuf,
    last: std::time::Instant,
    frames: u64,
}

struct State {
    running: bool,
    configured: bool,
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    surface: Option<wl_surface::WlSurface>,
    buffer: Option<wl_buffer::WlBuffer>,
    frame_report: Option<FrameReport>,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wayland_client::protocol::wl_pointer::WlPointer>,
    pointer_report: Option<std::path::PathBuf>,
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
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<wl_compositor::WlCompositor, _, _>(name, 4, qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind::<wl_shm::WlShm, _, _>(name, 1, qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(
                        registry.bind::<zwlr_layer_shell_v1::ZwlrLayerShellV1, _, _>(
                            name,
                            4,
                            qh,
                            (),
                        ),
                    );
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind::<wl_seat::WlSeat, _, _>(name, 7, qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
        layer: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer.ack_configure(serial);
                state.configured = true;
                if let (Some(surface), Some(buffer)) = (&state.surface, &state.buffer) {
                    if state.frame_report.is_some() {
                        surface.frame(qh, ());
                    }
                    surface.attach(Some(buffer), 0, 0);
                    surface.damage(0, 0, 640, 50);
                    surface.commit();
                }
            }
            zwlr_layer_surface_v1::Event::Closed => state.running = false,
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

wayland_client::delegate_noop!(State: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(State: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(State: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(State: ignore wl_buffer::WlBuffer);

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event
            && let wayland_client::WEnum::Value(capabilities) = capabilities
            && capabilities.contains(wl_seat::Capability::Pointer)
        {
            state.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<wayland_client::protocol::wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _pointer: &wayland_client::protocol::wl_pointer::WlPointer,
        event: wayland_client::protocol::wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(path) = state.pointer_report.as_ref() else {
            return;
        };
        use std::io::Write;
        let line = match event {
            wayland_client::protocol::wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            } => format!("enter {surface_x:.1} {surface_y:.1}"),
            wayland_client::protocol::wl_pointer::Event::Leave { .. } => "leave".to_owned(),
            wayland_client::protocol::wl_pointer::Event::Button { button, state, .. } => {
                format!("button {button} {state:?}")
            }
            _ => return,
        };
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| writeln!(file, "{line}"));
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _callback: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event
            && let Some(frame) = state.frame_report.as_mut()
        {
            let now = std::time::Instant::now();
            let interval = now.saturating_duration_since(frame.last);
            frame.last = now;
            frame.frames = frame.frames.saturating_add(1);
            use std::io::Write;
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&frame.path)
                .and_then(|mut file| writeln!(file, "{} {}", frame.frames, interval.as_micros()));
        }
        if let (Some(surface), Some(buffer)) = (&state.surface, &state.buffer) {
            surface.frame(qh, ());
            surface.attach(Some(buffer), 0, 0);
            surface.commit();
        }
    }
}

fn main() -> anyhow::Result<()> {
    let mut exclusive = 50;
    let mut frame_report = None;
    let mut pointer_report = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--exclusive" => exclusive = args.next().context("--exclusive")?.parse()?,
            "--frame-report" => {
                frame_report = Some(std::path::PathBuf::from(
                    args.next().context("--frame-report")?,
                ));
            }
            "--pointer-report" => {
                pointer_report = Some(std::path::PathBuf::from(
                    args.next().context("--pointer-report")?,
                ));
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }

    let connection = Connection::connect_to_env().context("connect to Wayland")?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    connection.display().get_registry(&qh, ());
    let mut state = State {
        running: true,
        configured: false,
        compositor: None,
        shm: None,
        layer_shell: None,
        surface: None,
        buffer: None,
        frame_report: frame_report.map(|path| FrameReport {
            path,
            last: std::time::Instant::now(),
            frames: 0,
        }),
        seat: None,
        pointer: None,
        pointer_report,
    };
    for _ in 0..3 {
        queue.roundtrip(&mut state)?;
    }
    let compositor = state.compositor.clone().context("wl_compositor missing")?;
    let shm = state.shm.clone().context("wl_shm missing")?;
    let shell = state.layer_shell.clone().context("layer shell missing")?;
    let surface = compositor.create_surface(&qh, ());
    let layer = shell.get_layer_surface(
        &surface,
        None,
        zwlr_layer_shell_v1::Layer::Top,
        "neko.layer".to_owned(),
        &qh,
        (),
    );
    layer.set_size(640, 50);
    layer.set_anchor(zwlr_layer_surface_v1::Anchor::Top);
    layer.set_exclusive_zone(exclusive);
    layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::Exclusive);
    surface.commit();
    state.surface = Some(surface);
    state.buffer = Some(make_buffer(&shm, &qh));

    while state.running && !state.configured {
        queue.blocking_dispatch(&mut state)?;
    }
    while state.running {
        queue.blocking_dispatch(&mut state)?;
    }
    Ok(())
}

fn make_buffer(shm: &wl_shm::WlShm, qh: &QueueHandle<State>) -> wl_buffer::WlBuffer {
    let width = 640usize;
    let height = 50usize;
    let stride = width * 4;
    let size = stride * height;
    let mut file = tempfile::tempfile().unwrap();
    {
        use std::io::{Seek, SeekFrom, Write};
        file.seek(SeekFrom::Start(0)).unwrap();
        let mut writer = std::io::BufWriter::new(&mut file);
        for _ in 0..width * height {
            writer.write_all(&[40, 220, 80, 255]).unwrap();
        }
        writer.flush().unwrap();
    }
    let pool = shm.create_pool(file.as_fd(), size as i32, qh, ());
    pool.create_buffer(
        0,
        width as i32,
        height as i32,
        stride as i32,
        wl_shm::Format::Argb8888,
        qh,
        (),
    )
}
