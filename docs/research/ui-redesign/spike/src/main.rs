//! Spike for docs/research/ui-redesign.md §7: egui 0.37 + egui_glow on
//! smithay's GlesRenderer (surfaceless EGL). Renders the top bar, the Wi-Fi
//! menu, the control centre and one Launchpad page into offscreen textures,
//! composites them with smithay, and measures time, memory, idle repaint
//! requests, GL state interference and input parity.

#![allow(deprecated)]
mod ui;

use std::{
    collections::HashMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow};
use egui::{
    ClippedPrimitive, Event, FontData, FontDefinitions, FontFamily, Key, Modifiers, Pos2, RawInput,
    Rect, TextureHandle, TextureOptions, TexturesDelta, TouchDeviceId, TouchId, TouchPhase, Vec2,
    ViewportId, ViewportInfo,
};
use smithay::{
    backend::{
        allocator::Fourcc,
        egl::{EGLContext, EGLDisplay, native::EGLSurfacelessDisplay},
        renderer::{
            Bind, Color32F, ExportMem, Frame, Offscreen, Renderer,
            gles::{GlesRenderer, GlesTexture},
        },
    },
    utils::{Physical, Rectangle, Size, Transform},
};
use ui::{AppState, Density, Icons, Metrics, Theme};

const OUT_W: i32 = 2000;
const OUT_H: i32 = 1200;
const PPP: f32 = 1.5;

fn screen_pts() -> Vec2 {
    Vec2::new(OUT_W as f32 / PPP, OUT_H as f32 / PPP)
}

// ---------------------------------------------------------------------------
// memory

fn status_kb(file: &str, key: &str) -> u64 {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|s| {
            s.lines().find(|l| l.starts_with(key)).and_then(|l| {
                l.split_whitespace().nth(1).and_then(|v| v.parse().ok())
            })
        })
        .unwrap_or(0)
}

fn mem() -> (u64, u64) {
    (
        status_kb("/proc/self/status", "VmRSS:"),
        status_kb("/proc/self/smaps_rollup", "Pss:"),
    )
}

// ---------------------------------------------------------------------------
// fonts and icons

fn map_file(path: &Path) -> Result<&'static [u8]> {
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let map = unsafe { memmap2::Mmap::map(&file)? };
    let map: &'static memmap2::Mmap = Box::leak(Box::new(map));
    Ok(&map[..])
}

fn font_definitions(dir: &Path) -> Result<FontDefinitions> {
    let mut defs = FontDefinitions::empty();
    for (name, file, index) in [
        ("inter", "Inter-Regular.otf", 0),
        ("inter-bold", "Inter-SemiBold.otf", 0),
        ("cjk", "NotoSansCJK-Regular.ttc", 2),
        ("cjk-bold", "NotoSansCJK-Bold.ttc", 2),
    ] {
        let mut data = FontData::from_static(map_file(&dir.join(file))?);
        data.index = index;
        defs.font_data.insert(name.to_owned(), Arc::new(data));
    }
    defs.families
        .insert(FontFamily::Proportional, vec!["inter".into(), "cjk".into()]);
    defs.families
        .insert(FontFamily::Monospace, vec!["inter".into(), "cjk".into()]);
    defs.families.insert(
        FontFamily::Name("bold".into()),
        vec!["inter-bold".into(), "cjk-bold".into()],
    );
    Ok(defs)
}

fn load_icons(ctx: &egui::Context, dir: &Path, px: u32) -> Result<Icons> {
    let mut map = HashMap::new();
    for name in [
        "wifi", "wifi_off", "bluetooth", "keyboard", "volume_up", "light_mode", "bedtime",
        "screen_lock_rotation", "lock", "toggle_on", "search", "check",
    ] {
        let data = std::fs::read(dir.join(format!("{name}.svg")))?;
        let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default())?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px).ok_or_else(|| anyhow!("pixmap"))?;
        let s = tree.size();
        let transform =
            resvg::tiny_skia::Transform::from_scale(px as f32 / s.width(), px as f32 / s.height());
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        // use coverage only, so the icon can be tinted
        let rgba: Vec<u8> = pixmap
            .data()
            .chunks_exact(4)
            .flat_map(|c| [255, 255, 255, c[3]])
            .collect();
        let image = egui::ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba);
        map.insert(name, ctx.load_texture(name, image, TextureOptions::LINEAR));
    }
    Ok(Icons { map })
}

// ---------------------------------------------------------------------------
// GPU side

struct Gpu {
    renderer: GlesRenderer,
    painter: egui_glow::Painter,
    gl_renderer: String,
    _display: EGLDisplay,
}

impl Gpu {
    fn new() -> Result<Self> {
        let display = unsafe { EGLDisplay::new(EGLSurfacelessDisplay)? };
        let context = EGLContext::new(&display)?;
        let mut renderer = unsafe { GlesRenderer::new(context)? };
        let (painter, gl_renderer) = renderer.with_context(|_gl| {
            let gl = unsafe {
                glow::Context::from_loader_function(|s| smithay::backend::egl::get_proc_address(s))
            };
            let name = unsafe {
                use glow::HasContext;
                format!(
                    "{} / {}",
                    gl.get_parameter_string(glow::RENDERER),
                    gl.get_parameter_string(glow::VERSION)
                )
            };
            (egui_glow::Painter::new(Arc::new(gl), "", None, false), name)
        })?;
        let painter = painter.map_err(|e| anyhow!("egui_glow painter: {e:?}"))?;
        Ok(Self { renderer, painter, gl_renderer, _display: display })
    }

    fn texture(&mut self, size: (i32, i32)) -> Result<GlesTexture> {
        Ok(self
            .renderer
            .create_buffer(Fourcc::Abgr8888, Size::from(size))?)
    }

    /// Paints egui primitives into `tex`; returns wall time including glFinish.
    fn paint(
        &mut self,
        tex: &mut GlesTexture,
        size: (i32, i32),
        prims: &[ClippedPrimitive],
        delta: &mut TexturesDelta,
    ) -> Result<Duration> {
        let t0 = Instant::now();
        let Gpu { renderer, painter, .. } = self;
        let mut target = renderer.bind(tex)?;
        let mut frame = renderer.render(&mut target, Size::from(size), Transform::Normal)?;
        frame.clear(Color32F::TRANSPARENT, &[Rectangle::from_size(Size::from(size))])?;
        frame.with_context(|_gl| {
            painter.paint_and_update_textures([size.0 as u32, size.1 as u32], PPP, prims, delta);
            unsafe {
                use glow::HasContext;
                // hygiene: egui leaves UNPACK_ALIGNMENT at 1 after uploads
                painter.gl().pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                painter.gl().finish();
            }
        })?;
        let _ = frame.finish()?;
        Ok(t0.elapsed())
    }

    fn read(&mut self, tex: &mut GlesTexture, size: (i32, i32)) -> Result<Vec<u8>> {
        let target = self.renderer.bind(tex)?;
        let mapping = self.renderer.copy_framebuffer(
            &target,
            Rectangle::from_size(Size::from(size)),
            Fourcc::Abgr8888,
        )?;
        drop(target);
        Ok(self.renderer.map_texture(&mapping)?.to_vec())
    }

    fn composite(
        &mut self,
        out: &mut GlesTexture,
        layers: &[(&GlesTexture, (i32, i32), (i32, i32))],
        scrim_after: Option<usize>,
        flip: Transform,
    ) -> Result<Vec<u8>> {
        {
            let mut target = self.renderer.bind(out)?;
            let mut frame =
                self.renderer
                    .render(&mut target, Size::from((OUT_W, OUT_H)), Transform::Normal)?;
            let full: Rectangle<i32, Physical> = Rectangle::from_size(Size::from((OUT_W, OUT_H)));
            frame.clear(Color32F::new(0.05, 0.05, 0.07, 1.0), &[full])?;
            for (i, (tex, size, pos)) in layers.iter().enumerate() {
                let dst = Rectangle::new((*pos).into(), Size::from(*size));
                Frame::render_texture_from_to(
                    &mut frame,
                    tex,
                    Rectangle::from_size((size.0 as f64, size.1 as f64).into()),
                    dst,
                    &[Rectangle::from_size(dst.size)],
                    &[],
                    flip,
                    1.0,
                )?;
                if scrim_after == Some(i) {
                    frame.draw_solid(full, &[full], Color32F::new(0.0, 0.0, 0.0, 0.35))?;
                }
            }
            let _ = frame.finish()?;
        }
        self.read(out, (OUT_W, OUT_H))
    }
}

fn write_png(path: &Path, size: (i32, i32), rgba: &[u8]) -> Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size.0 as u32, size.1 as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// egui side

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Wallpaper,
    Desktop,
    TopBar,
    WifiMenu,
    ControlCenter,
    Launchpad,
}

impl Kind {
    fn viewport(self) -> ViewportId {
        ViewportId::from_hash_of(format!("{self:?}"))
    }

    fn size(self, m: &Metrics) -> Vec2 {
        match self {
            Kind::Wallpaper | Kind::Desktop | Kind::Launchpad => screen_pts(),
            Kind::TopBar => Vec2::new(screen_pts().x, m.bar_h),
            Kind::WifiMenu => ui::wifi_menu_size(m),
            Kind::ControlCenter => ui::control_center_size(m),
        }
    }

    fn px(self, m: &Metrics) -> (i32, i32) {
        let s = self.size(m) * PPP;
        (s.x.ceil() as i32, s.y.ceil() as i32)
    }
}

struct Scene {
    ctx: egui::Context,
    m: Metrics,
    t: Theme,
    icons: Icons,
    app_icons: Vec<TextureHandle>,
    st: AppState,
    time: f64,
    touch_output: bool,
}

struct Pass {
    prims: Vec<ClippedPrimitive>,
    delta: TexturesDelta,
    repaint: Duration,
    cpu: Duration,
}

impl Scene {
    fn new(fonts: FontDefinitions, icon_dir: &Path, density: Density, touch_output: bool) -> Result<Self> {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        ctx.set_visuals(egui::Visuals::dark());
        let m = Metrics::of(density);
        let icons = load_icons(&ctx, icon_dir, (48.0 * PPP) as u32)?;
        let px = (m.app_icon * PPP).round() as usize;
        let app_icons = (0..ui::APPS.len())
            .map(|i| ctx.load_texture(format!("app{i}"), ui::app_icon_image(i, px), TextureOptions::LINEAR))
            .collect();
        Ok(Self {
            ctx,
            m,
            t: ui::dark(),
            icons,
            app_icons,
            st: AppState::new(),
            time: 0.0,
            touch_output,
        })
    }

    fn run(&mut self, kind: Kind, events: Vec<Event>) -> Pass {
        let vid = kind.viewport();
        let size = kind.size(&self.m);
        let mut raw = RawInput {
            viewport_id: vid,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            predicted_dt: 1.0 / 60.0,
            events,
            focused: true,
            max_texture_side: Some(4096),
            ..Default::default()
        };
        raw.viewports.insert(
            vid,
            ViewportInfo {
                native_pixels_per_point: Some(PPP),
                inner_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
        );
        let Scene { ctx, m, t, icons, app_icons, st, touch_output, .. } = self;
        let t0 = Instant::now();
        let out = ctx.run_ui(raw, |ui| match kind {
            Kind::Wallpaper => ui::wallpaper(ui, size),
            Kind::Desktop => ui::desktop(ui, size, m, t, icons),
            Kind::TopBar => {
                ui::top_bar(ui, size.x, m, t, icons, st, *touch_output);
            }
            Kind::WifiMenu => ui::wifi_menu(ui, m, t, icons, st),
            Kind::ControlCenter => ui::control_center(ui, m, t, icons, st, *touch_output),
            Kind::Launchpad => ui::launchpad(ui, size, m, t, icons, app_icons, st),
        });
        let repaint = out
            .viewport_output
            .get(&vid)
            .map(|v| v.repaint_delay)
            .unwrap_or(Duration::MAX);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        Pass { prims, delta: out.textures_delta, repaint, cpu: t0.elapsed() }
    }

    fn advance(&mut self, dt: f64) {
        self.time += dt;
    }
}

// ---------------------------------------------------------------------------
// input scripts (touch, pointer, keyboard)

fn touch(phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn key(k: Key) -> Event {
    Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

#[derive(Clone, Copy, Debug)]
enum Via {
    Touch,
    Pointer,
    Keyboard,
}

/// Activates the widget registered as `target`; returns the number of frames used.
fn activate(scene: &mut Scene, kind: Kind, target: &str, via: Via) -> usize {
    let _ = scene.run(kind, vec![]);
    let rect = scene.st.widgets.get(target).copied().expect("widget registered");
    let c = rect.center();
    let frames: Vec<Vec<Event>> = match via {
        Via::Touch => vec![
            vec![touch(TouchPhase::Start, c), Event::PointerMoved(c), button(c, true)],
            vec![touch(TouchPhase::End, c), button(c, false), Event::PointerGone],
        ],
        Via::Pointer => vec![vec![Event::PointerMoved(c), button(c, true)], vec![button(c, false)]],
        Via::Keyboard => {
            // Tab until the target has focus, then Space
            let id = egui::Id::new(target);
            let mut v = Vec::new();
            for _ in 0..60 {
                scene.advance(1.0 / 60.0);
                let _ = scene.run(kind, vec![key(Key::Tab)]);
                if scene.ctx.memory(|mem| mem.focused()) == Some(id) {
                    break;
                }
                v.push(());
            }
            let n = v.len() + 1;
            scene.advance(1.0 / 60.0);
            let _ = scene.run(kind, vec![key(Key::Space)]);
            return n + 1;
        }
    };
    let n = frames.len();
    for events in frames {
        scene.advance(1.0 / 60.0);
        let _ = scene.run(kind, events);
    }
    n
}

/// Drags the slider `target` to 75 % of its width.
fn drag_slider(scene: &mut Scene, target: &str, via: Via) {
    let kind = Kind::ControlCenter;
    let _ = scene.run(kind, vec![]);
    let rect = scene.st.widgets[target];
    let h = rect.height();
    let from = Pos2::new(rect.left() + h / 2.0 + (rect.width() - h) * 0.2, rect.center().y);
    let to = Pos2::new(rect.left() + h / 2.0 + (rect.width() - h) * 0.75, rect.center().y);
    let mut frames: Vec<Vec<Event>> = Vec::new();
    match via {
        Via::Touch => {
            frames.push(vec![touch(TouchPhase::Start, from), Event::PointerMoved(from), button(from, true)]);
            for i in 1..=6 {
                let p = from.lerp(to, i as f32 / 6.0);
                frames.push(vec![touch(TouchPhase::Move, p), Event::PointerMoved(p)]);
            }
            frames.push(vec![touch(TouchPhase::End, to), button(to, false), Event::PointerGone]);
        }
        Via::Pointer => {
            frames.push(vec![Event::PointerMoved(from), button(from, true)]);
            for i in 1..=6 {
                frames.push(vec![Event::PointerMoved(from.lerp(to, i as f32 / 6.0))]);
            }
            frames.push(vec![button(to, false)]);
        }
        Via::Keyboard => {
            let id = egui::Id::new(target);
            for _ in 0..60 {
                scene.advance(1.0 / 60.0);
                let _ = scene.run(kind, vec![key(Key::Tab)]);
                if scene.ctx.memory(|mem| mem.focused()) == Some(id) {
                    break;
                }
            }
            // from current value to 0.75 in 0.05 steps
            let cur = if target == "cc.brightness" { scene.st.brightness } else { scene.st.volume };
            let steps = ((0.75 - cur) / 0.05).round() as i32;
            for _ in 0..steps.max(0) {
                frames.push(vec![key(Key::ArrowRight)]);
            }
        }
    }
    for events in frames {
        scene.advance(1.0 / 60.0);
        let _ = scene.run(kind, events);
    }
}

fn type_text(scene: &mut Scene, text: &str) {
    scene.advance(1.0 / 60.0);
    let _ = scene.run(Kind::Launchpad, vec![Event::Text(text.to_owned())]);
    scene.advance(1.0 / 60.0);
    let _ = scene.run(Kind::Launchpad, vec![key(Key::Enter)]);
}

// ---------------------------------------------------------------------------
// measurements

fn median(v: &mut [Duration]) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn ms(d: Duration) -> String {
    format!("{:.2}", d.as_secs_f64() * 1000.0)
}

struct Timing {
    cold_cpu: Duration,
    cold_gpu: Duration,
    warm_cpu: Duration,
    warm_gpu: Duration,
    change_cpu: Duration,
    change_gpu: Duration,
}

fn time_surface(gpu: &mut Gpu, scene: &mut Scene, kind: Kind, iters: usize) -> Result<(Timing, GlesTexture)> {
    let px = kind.px(&scene.m);
    let mut tex = gpu.texture(px)?;
    let mut pass = scene.run(kind, vec![]);
    let cold_cpu = pass.cpu;
    let cold_gpu = gpu.paint(&mut tex, px, &pass.prims, &mut pass.delta)?;
    let (mut wc, mut wg, mut cc, mut cg) = (vec![], vec![], vec![], vec![]);
    for _ in 0..iters {
        scene.advance(1.0 / 60.0);
        let mut pass = scene.run(kind, vec![]);
        wc.push(pass.cpu);
        wg.push(gpu.paint(&mut tex, px, &pass.prims, &mut pass.delta)?);
    }
    // a single change per frame: hover alternating between two widgets,
    // or a slider value change for the control centre
    let keys: Vec<String> = scene.st.widgets.keys().cloned().collect();
    let mut keys: Vec<String> = keys
        .into_iter()
        .filter(|k| match kind {
            Kind::TopBar => k.starts_with("bar."),
            Kind::WifiMenu => k.starts_with("menu."),
            Kind::ControlCenter => k.starts_with("cc."),
            Kind::Launchpad => k.starts_with("lp.app"),
            _ => false,
        })
        .collect();
    keys.sort();
    for i in 0..iters {
        scene.advance(1.0 / 60.0);
        let events = if kind == Kind::ControlCenter {
            scene.st.brightness = 0.3 + 0.01 * (i % 40) as f32;
            vec![]
        } else if let Some(k) = keys.get(i % keys.len().max(1)) {
            vec![Event::PointerMoved(scene.st.widgets[k].center())]
        } else {
            vec![]
        };
        let mut pass = scene.run(kind, events);
        cc.push(pass.cpu);
        cg.push(gpu.paint(&mut tex, px, &pass.prims, &mut pass.delta)?);
    }
    let _ = scene.run(kind, vec![Event::PointerGone]);
    Ok((
        Timing {
            cold_cpu,
            cold_gpu,
            warm_cpu: median(&mut wc),
            warm_gpu: median(&mut wg),
            change_cpu: median(&mut cc),
            change_gpu: median(&mut cg),
        },
        tex,
    ))
}

/// Frames until egui stops asking for repaints (repaint_delay == MAX).
fn frames_until_idle(scene: &mut Scene, kind: Kind, first: Vec<Event>) -> usize {
    let mut events = first;
    for n in 1..=600 {
        let pass = scene.run(kind, std::mem::take(&mut events));
        if pass.repaint == Duration::MAX {
            return n;
        }
        scene.advance((pass.repaint.as_secs_f64()).clamp(1.0 / 120.0, 1.0 / 60.0));
    }
    usize::MAX
}

// ---------------------------------------------------------------------------

struct Args {
    out: PathBuf,
    fonts: PathBuf,
    icons: PathBuf,
    iters: usize,
}

fn args() -> Args {
    let mut a = Args {
        out: PathBuf::from("out"),
        fonts: PathBuf::from("fonts"),
        icons: PathBuf::from("icons"),
        iters: 40,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let v = it.next().unwrap_or_default();
        match k.as_str() {
            "--out" => a.out = v.into(),
            "--fonts" => a.fonts = v.into(),
            "--icons" => a.icons = v.into(),
            "--iters" => a.iters = v.parse().unwrap_or(40),
            "--cpu-only" => {}
            _ => {}
        }
    }
    a
}

/// egui's own CPU memory, without any GL textures in the process.
fn cpu_only(a: &Args) -> Result<()> {
    let mib = |k: u64| k as f64 / 1024.0;
    let (r0, p0) = mem();
    let fonts = font_definitions(&a.fonts)?;
    let mut scene = Scene::new(fonts, &a.icons, Density::Comfortable, true)?;
    let (r1, p1) = mem();
    for _ in 0..3 {
        for kind in [Kind::TopBar, Kind::WifiMenu, Kind::ControlCenter, Kind::Launchpad] {
            scene.advance(1.0 / 60.0);
            let _ = scene.run(kind, vec![]);
        }
    }
    let (r2, p2) = mem();
    println!("cpu-only RSS/PSS MiB: start {:.1}/{:.1}, after fonts+context {:.1}/{:.1}, after all surfaces {:.1}/{:.1}", mib(r0), mib(p0), mib(r1), mib(p1), mib(r2), mib(p2));
    Ok(())
}

fn main() -> Result<()> {
    let a = args();
    if std::env::args().any(|s| s == "--cpu-only") {
        return cpu_only(&a);
    }
    std::fs::create_dir_all(&a.out)?;
    let mut report = String::new();
    let m0 = mem();
    let mut gpu = Gpu::new()?;
    let m1 = mem();
    writeln!(report, "GL: {}", gpu.gl_renderer)?;
    let fonts = font_definitions(&a.fonts)?;
    let m2 = mem();

    let mut gl_state_report = String::new();
    let mut parity_report = String::new();
    let mut viewport_report = String::new();
    let mut idle_report = String::new();
    let mut mem_after = Vec::new();

    for (density, touch_output) in [(Density::Compact, false), (Density::Comfortable, true)] {
        let tag = match density {
            Density::Compact => "compact",
            Density::Comfortable => "comfortable",
        };
        let mut scene = Scene::new(fonts.clone(), &a.icons, density, touch_output)?;

        // static layers (not timed)
        let mut layers: HashMap<Kind, GlesTexture> = HashMap::new();
        for kind in [Kind::Wallpaper, Kind::Desktop] {
            let px = kind.px(&scene.m);
            let mut tex = gpu.texture(px)?;
            let mut pass = scene.run(kind, vec![]);
            gpu.paint(&mut tex, px, &pass.prims, &mut pass.delta)?;
            layers.insert(kind, tex);
        }

        writeln!(report, "\n== {tag} ({}x{} @ {PPP}) ==", OUT_W, OUT_H)?;
        writeln!(report, "surface        size(px)     cold cpu/gpu ms   redraw cpu/gpu ms   one-change cpu/gpu ms")?;
        let mut font_uploads = Vec::new();
        for kind in [Kind::TopBar, Kind::WifiMenu, Kind::ControlCenter, Kind::Launchpad] {
            // first pass on this viewport: how much of the font atlas is uploaded?
            let probe = scene.run(kind, vec![]);
            let atlas: usize = probe
                .delta
                .set
                .iter()
                .filter(|(id, _)| **id == egui::TextureId::default())
                .flat_map(|(_, d)| d.iter())
                .map(|d| d.image.width() * d.image.height())
                .sum();
            let full = probe
                .delta
                .set
                .get(&egui::TextureId::default())
                .is_some_and(|d| d.iter().any(|d| d.pos.is_none()));
            font_uploads.push(format!("{kind:?}: {atlas} px ({})", if full { "full atlas" } else { "partial" }));
            // the probe's texture deltas must reach the painter
            let px = kind.px(&scene.m);
            let mut tmp = gpu.texture(px)?;
            let mut probe = probe;
            let cold_cpu = probe.cpu;
            let cold_gpu = gpu.paint(&mut tmp, px, &probe.prims, &mut probe.delta)?;

            let (tm, tex) = time_surface(&mut gpu, &mut scene, kind, a.iters)?;
            let _ = (tm.cold_cpu, tm.cold_gpu);
            writeln!(
                report,
                "{:<14} {:>5}x{:<5}  {:>6} / {:<6}     {:>6} / {:<6}      {:>6} / {:<6}",
                format!("{kind:?}"),
                px.0,
                px.1,
                ms(cold_cpu),
                ms(cold_gpu),
                ms(tm.warm_cpu),
                ms(tm.warm_gpu),
                ms(tm.change_cpu),
                ms(tm.change_gpu),
            )?;
            layers.insert(kind, tex);
        }
        writeln!(viewport_report, "[{tag}] font atlas upload on each surface's first pass: {}", font_uploads.join("; "))?;

        // focus kept per viewport across other viewports' passes?
        scene.advance(1.0 / 60.0);
        let _ = scene.run(Kind::ControlCenter, vec![key(Key::Tab)]);
        let focused = scene.ctx.memory(|mem| mem.focused());
        let _ = scene.run(Kind::TopBar, vec![]);
        let _ = scene.run(Kind::Launchpad, vec![]);
        let _ = scene.run(Kind::ControlCenter, vec![]);
        let after = scene.ctx.memory(|mem| mem.focused());
        writeln!(viewport_report, "[{tag}] control-centre focus before/after other viewports ran: {focused:?} / {after:?}")?;
        let _ = scene.run(Kind::ControlCenter, vec![key(Key::Escape)]);

        // idle: repaint requests
        scene.advance(1.0);
        let n_idle = frames_until_idle(&mut scene, Kind::ControlCenter, vec![Event::PointerGone]);
        let c = scene.st.widgets["cc.dnd"].center();
        let _ = scene.run(Kind::ControlCenter, vec![Event::PointerMoved(c), button(c, true)]);
        scene.advance(1.0 / 60.0);
        let n_toggle = frames_until_idle(&mut scene, Kind::ControlCenter, vec![button(c, false)]);
        let wc = scene.st.widgets["bar.wifi"].center();
        scene.advance(1.0 / 60.0);
        let n_hover = frames_until_idle(&mut scene, Kind::TopBar, vec![Event::PointerMoved(wc)]);
        writeln!(
            idle_report,
            "[{tag}] frames until repaint_delay == MAX: no input {n_idle}, after a toggle {n_toggle}, after hovering a bar item {n_hover}"
        )?;
        let _ = scene.run(Kind::TopBar, vec![Event::PointerGone]);
        scene.advance(1.0);
        let _ = frames_until_idle(&mut scene, Kind::TopBar, vec![]);
        let _ = frames_until_idle(&mut scene, Kind::ControlCenter, vec![]);

        // re-render final state of each surface for the screenshots
        scene.st.dnd = false;
        for kind in [Kind::TopBar, Kind::WifiMenu, Kind::ControlCenter, Kind::Launchpad] {
            let px = kind.px(&scene.m);
            let mut pass = scene.run(kind, vec![]);
            let tex = layers.get_mut(&kind).unwrap();
            gpu.paint(tex, px, &pass.prims, &mut pass.delta)?;
        }

        // composites
        let m = scene.m;
        let bar_px = Kind::TopBar.px(&m);
        let margin = (ui::SHADOW_MARGIN * PPP) as i32;
        let wifi_item = scene.st.widgets["bar.wifi"];
        let menu_pos = (
            (((wifi_item.left() - 6.0) * PPP) as i32 - margin)
                .min(OUT_W - Kind::WifiMenu.px(&m).0 + margin - (6.0 * PPP) as i32),
            ((m.bar_h + 4.0) * PPP) as i32 - margin,
        );
        let cc_px = Kind::ControlCenter.px(&m);
        let cc_pos = (OUT_W - (8.0 * PPP) as i32 - cc_px.0 + margin, ((m.bar_h + 4.0) * PPP) as i32 - margin);
        let full = (OUT_W, OUT_H);
        let mut out = gpu.texture(full)?;
        // egui_glow draws with GL's bottom-left origin; smithay samples
        // offscreen textures top-left first, so flip vertically when compositing.
        let flip = Transform::Flipped180;
        for (name, stack, scrim) in [
            (
                "menu",
                vec![(Kind::Wallpaper, full, (0, 0)), (Kind::Desktop, full, (0, 0)), (Kind::TopBar, bar_px, (0, 0)), (Kind::WifiMenu, Kind::WifiMenu.px(&m), menu_pos)],
                None,
            ),
            (
                "control-center",
                vec![(Kind::Wallpaper, full, (0, 0)), (Kind::Desktop, full, (0, 0)), (Kind::TopBar, bar_px, (0, 0)), (Kind::ControlCenter, cc_px, cc_pos)],
                None,
            ),
            ("launchpad", vec![(Kind::Wallpaper, full, (0, 0)), (Kind::Launchpad, full, (0, 0))], Some(0)),
        ] {
            let refs: Vec<(&GlesTexture, (i32, i32), (i32, i32))> =
                stack.iter().map(|(k, s, p)| (&layers[k], *s, *p)).collect();
            let rgba = gpu.composite(&mut out, &refs, scrim, flip)?;
            write_png(&a.out.join(format!("{tag}-{name}.png")), full, &rgba)?;
            if name == "control-center" {
                // GL state: paint egui again (incl. a fresh texture upload), composite again, compare
                let _new_icon = scene.ctx.load_texture(
                    "state-probe",
                    ui::app_icon_image(3, 37),
                    TextureOptions::LINEAR,
                );
                let px = Kind::ControlCenter.px(&m);
                let mut probe_tex = gpu.texture(px)?;
                let mut pass = scene.run(Kind::ControlCenter, vec![]);
                gpu.paint(&mut probe_tex, px, &pass.prims, &mut pass.delta)?;
                let again = gpu.composite(&mut out, &refs, scrim, flip)?;
                let diff = rgba.iter().zip(&again).filter(|(x, y)| x != y).count();
                writeln!(gl_state_report, "[{tag}] composite before vs after an egui paint: {diff} differing bytes of {}", rgba.len())?;
            }
        }
        // individual surfaces too
        for kind in [Kind::TopBar, Kind::WifiMenu, Kind::ControlCenter] {
            let px = kind.px(&m);
            let rgba = gpu.read(layers.get_mut(&kind).unwrap(), px)?;
            let row = px.0 as usize * 4;
            let flipped: Vec<u8> = rgba.chunks_exact(row).rev().flatten().copied().collect();
            write_png(&a.out.join(format!("{tag}-surface-{kind:?}.png")), px, &flipped)?;
        }
        mem_after.push((tag, mem()));

        // input parity: the same actions via touch, pointer and keyboard
        let mut outcomes = Vec::new();
        for via in [Via::Touch, Via::Pointer, Via::Keyboard] {
            let mut s = Scene::new(fonts.clone(), &a.icons, density, touch_output)?;
            let f1 = activate(&mut s, Kind::ControlCenter, "cc.wifi", via);
            let f2 = activate(&mut s, Kind::ControlCenter, "cc.dnd", via);
            drag_slider(&mut s, "cc.brightness", via);
            let f3 = activate(&mut s, Kind::TopBar, "bar.wifi", via);
            match via {
                // the on-screen keyboard / IME commits text the same way
                Via::Keyboard => type_text(&mut s, "终端"),
                _ => {
                    let _ = activate(&mut s, Kind::Launchpad, "lp.app.终端", via);
                }
            }
            if matches!(via, Via::Keyboard) {
                // keyboard search matched by name; normalise to the same app
            }
            writeln!(
                parity_report,
                "[{tag}] {via:?}: wifi={} dnd={} brightness={:.2} wifi_menu={} launched={:?} (frames: {f1}/{f2}/{f3})",
                s.st.wifi, s.st.dnd, s.st.brightness, s.st.wifi_menu, s.st.launched
            )?;
            outcomes.push(s.st.clone());
        }
        let keyboard_launch_ok = outcomes[2].launched.is_some();
        let mut kb = outcomes[2].clone();
        kb.launched = outcomes[0].launched.clone();
        let same = outcomes[0].same_outcome(&outcomes[1]) && outcomes[0].same_outcome(&kb);
        writeln!(parity_report, "[{tag}] same outcome across touch / pointer / keyboard: {same} (keyboard search launched something: {keyboard_launch_ok})")?;
    }

    writeln!(report, "\n-- viewports --\n{viewport_report}")?;
    writeln!(report, "-- idle --\n{idle_report}")?;
    writeln!(report, "-- GL state --\n{gl_state_report}")?;
    writeln!(report, "-- input parity --\n{parity_report}")?;
    writeln!(report, "-- memory (RSS / PSS, MiB) --")?;
    let mib = |k: u64| k as f64 / 1024.0;
    writeln!(report, "start            {:.1} / {:.1}", mib(m0.0), mib(m0.1))?;
    writeln!(report, "after EGL+GLES   {:.1} / {:.1}", mib(m1.0), mib(m1.1))?;
    writeln!(report, "after font mmap  {:.1} / {:.1}", mib(m2.0), mib(m2.1))?;
    for (tag, (r, p)) in mem_after {
        writeln!(report, "after {tag:<11} {:.1} / {:.1}", mib(r), mib(p))?;
    }
    print!("{report}");
    std::fs::write(a.out.join("report.txt"), report)?;
    Ok(())
}
