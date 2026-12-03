use std::{
    collections::HashMap,
    fs::OpenOptions,
    io::Write,
    os::unix::io::AsFd,
    path::{Path, PathBuf},
};

use anyhow::Context;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_display, wl_output, wl_registry, wl_shm,
        wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1, ext_session_lock_surface_v1, ext_session_lock_v1,
};

#[derive(Debug, Clone, Copy)]
struct SurfaceData {
    output: usize,
}

struct State {
    running: bool,
    locked: bool,
    report: Option<PathBuf>,
    color: [u8; 4],
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    manager: Option<ext_session_lock_manager_v1::ExtSessionLockManagerV1>,
    lock: Option<ext_session_lock_v1::ExtSessionLockV1>,
    outputs: Vec<wl_output::WlOutput>,
    surfaces: HashMap<usize, wl_surface::WlSurface>,
    frames: u64,
}

impl State {
    fn report(&self, line: &str) {
        let Some(path) = &self.report else {
            return;
        };
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }

    fn draw_lock_surface(
        &mut self,
        qh: &QueueHandle<Self>,
        output: usize,
        width: u32,
        height: u32,
    ) {
        let Some(shm) = &self.shm else {
            return;
        };
        let Some(surface) = self.surfaces.get(&output) else {
            return;
        };
        let buffer = make_buffer(shm, width, height, self.color, qh);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage(0, 0, width as i32, height as i32);
        surface.frame(qh, SurfaceData { output });
        surface.commit();
        self.report(&format!("configure {width}x{height}"));
    }

    fn create_lock_surfaces(&mut self, qh: &QueueHandle<Self>) {
        let Some(compositor) = &self.compositor else {
            return;
        };
        let Some(lock) = &self.lock else {
            return;
        };
        for index in 0..self.outputs.len() {
            if self.surfaces.contains_key(&index) {
                continue;
            }
            let surface = compositor.create_surface(qh, ());
            let output = self.outputs[index].clone();
            let _ = lock.get_lock_surface(&surface, &output, qh, SurfaceData { output: index });
            self.surfaces.insert(index, surface);
        }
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
            "wl_compositor" => {
                state.compositor =
                    Some(registry.bind::<wl_compositor::WlCompositor, _, _>(name, 4, qh, ()));
            }
            "wl_shm" => {
                state.shm = Some(registry.bind::<wl_shm::WlShm, _, _>(name, 1, qh, ()));
            }
            "wl_output" => {
                state
                    .outputs
                    .push(registry.bind::<wl_output::WlOutput, _, _>(name, 4, qh, ()));
            }
            "ext_session_lock_manager_v1" => {
                state.manager = Some(
                    registry.bind::<ext_session_lock_manager_v1::ExtSessionLockManagerV1, _, _>(
                        name,
                        1,
                        qh,
                        (),
                    ),
                );
            }
            _ => {}
        }
    }
}

impl Dispatch<ext_session_lock_manager_v1::ExtSessionLockManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ext_session_lock_manager_v1::ExtSessionLockManagerV1,
        _: ext_session_lock_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ext_session_lock_v1::ExtSessionLockV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ext_session_lock_v1::ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_session_lock_v1::Event::Locked => {
                state.locked = true;
                state.create_lock_surfaces(qh);
                state.report("locked");
            }
            ext_session_lock_v1::Event::Finished => {
                state.running = false;
                state.report("finished");
            }
            _ => {}
        }
        let _ = qh;
    }
}

impl Dispatch<ext_session_lock_surface_v1::ExtSessionLockSurfaceV1, SurfaceData> for State {
    fn event(
        state: &mut Self,
        lock_surface: &ext_session_lock_surface_v1::ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        data: &SurfaceData,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            lock_surface.ack_configure(serial);
            state.draw_lock_surface(qh, data.output, width, height);
        }
    }
}

impl Dispatch<wl_callback::WlCallback, SurfaceData> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        data: &SurfaceData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.frames = state.frames.saturating_add(1);
            state.report(&format!("frame {} {}", data.output, state.frames));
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
wayland_client::delegate_noop!(State: ignore wl_output::WlOutput);

fn make_buffer(
    shm: &wl_shm::WlShm,
    width: u32,
    height: u32,
    color: [u8; 4],
    qh: &QueueHandle<State>,
) -> wl_buffer::WlBuffer {
    let width = width.max(1);
    let height = height.max(1);
    let stride = width as usize * 4;
    let size = stride * height as usize;
    let mut file = tempfile::tempfile().unwrap();
    {
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(0)).unwrap();
        let mut pixels = Vec::with_capacity(size);
        for _ in 0..width * height {
            pixels.extend_from_slice(&color);
        }
        file.write_all(&pixels).unwrap();
        file.flush().unwrap();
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

fn main() -> anyhow::Result<()> {
    let mut report = None;
    let mut color = [80u8, 30, 140, 255];
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--report" => report = Some(PathBuf::from(args.next().context("--report")?)),
            "--color" => {
                let value = args.next().context("--color")?;
                let channels: Vec<u8> = value
                    .split(',')
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .context("--color expects R,G,B,A")?;
                if channels.len() != 4 {
                    anyhow::bail!("--color expects R,G,B,A");
                }
                color.copy_from_slice(&channels);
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
        locked: false,
        report,
        color,
        compositor: None,
        shm: None,
        manager: None,
        lock: None,
        outputs: Vec::new(),
        surfaces: HashMap::new(),
        frames: 0,
    };
    for _ in 0..3 {
        queue.roundtrip(&mut state)?;
    }
    let manager = state
        .manager
        .clone()
        .context("ext_session_lock_manager_v1 missing")?;
    let lock = manager.lock(&qh, ());
    state.lock = Some(lock);
    connection.flush()?;
    while state.running {
        queue.blocking_dispatch(&mut state)?;
    }
    let _ = Path::new("");
    Ok(())
}
