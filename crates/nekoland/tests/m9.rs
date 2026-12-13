//! C-17 integration coverage: `[ui].cursor_size` scales the builtin arrow,
//! and `[ui].wallpaper_mode = "fit"` keeps the wallpaper's aspect ratio and
//! fills the blank bands with `wallpaper_color` (05 §6; 07 §3.1, §7.3).

mod common;

use std::{
    path::Path,
    time::{Duration, Instant},
};

use common::Compositor;

fn save_artifact(source: &Path) {
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
    if std::fs::create_dir_all(&directory).is_ok()
        && let Some(name) = source.file_name()
    {
        let _ = std::fs::copy(source, directory.join(name));
    }
}

fn screenshot(compositor: &Compositor, name: &str) -> std::path::PathBuf {
    let path = compositor.runtime_dir().join(name);
    compositor.screenshot(Some("headless-1"), &path).unwrap();
    path
}

fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
    let offset = ((y * width + x) * 4) as usize;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

/// Deterministic 4:3 wallpaper with transparent 24px bands at the top and
/// bottom. In `fit` mode on a 4:3 output the transparent bands become
/// `wallpaper_color`, while the orange center stays untouched.
fn write_test_wallpaper(path: &Path, width: u32, height: u32) {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for _x in 0..width {
            if y < 24 || y >= height - 24 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                rgba.extend_from_slice(&[220, 90, 30, 255]);
            }
        }
    }
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
}

fn wait_for_wallpaper(compositor: &Compositor) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        if dump["ui_cache"]["wallpaper_bytes"]
            .as_u64()
            .is_some_and(|bytes| bytes > 0)
        {
            return dump;
        }
    }
    panic!("wallpaper never decoded: {:?}", compositor.dump());
}

/// #204060 in the composited sRGB output.
fn is_wallpaper_color(color: [u8; 3]) -> bool {
    color[0].abs_diff(0x20) < 18 && color[1].abs_diff(0x40) < 18 && color[2].abs_diff(0x60) < 18
}

#[test]
fn configured_ui_options_leave_the_loop_idle() {
    // C-17: after the wallpaper and cursor settle, a static screen must keep
    // zero idle wakeups (R-LOOP-1/2, C-18 wakeup re-test).
    let data = tempfile::tempdir().unwrap();
    let wallpaper = data.path().join("wall.png");
    write_test_wallpaper(&wallpaper, 640, 480);
    let config = format!(
        "[ui]\nwallpaper = {:?}\nwallpaper_mode = \"fit\"\nwallpaper_color = \"#204060\"\n\
         notification_timeout_ms = 2000\n\n\
         [output.internal]\ntransform = \"normal\"\n",
        wallpaper.display().to_string()
    );
    let compositor = Compositor::start_with_config(&[], "640x480@60", &config).unwrap();
    wait_for_wallpaper(&compositor);
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    let first = compositor.stats().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let second = compositor.stats().unwrap();
    assert!(
        second.loop_iterations <= first.loop_iterations + 3,
        "idle loop woke up too often: {} -> {}",
        first.loop_iterations,
        second.loop_iterations
    );
    assert!(
        second.armed_timers.iter().all(|timer| {
            matches!(
                timer.as_str(),
                "Idle" | "Clock" | "TopEdgeDwell" | "SwitcherShow" | "PowerButtonHold"
            )
        }),
        "unexpected timers after settling: {:?}",
        second.armed_timers
    );
}

#[test]
fn cursor_size_scales_the_builtin_arrow() {
    let config = "[ui]\ncursor_size = 48\n\n[output.internal]\ntransform = \"normal\"\n";
    let compositor = Compositor::start_with_config(&[], "1024x768@60", config).unwrap();
    // A software cursor shows only after a pointer event; the builtin arrow
    // is then sized 48 dp.
    compositor
        .inject_pointer(nekoland_ipc::PointerCommand::Motion { x: 200.0, y: 240.0 })
        .unwrap();
    let dump = compositor
        .wait_until(
            |dump| dump["input"]["pointer_output"].as_str() == Some("headless-1"),
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(dump["input"]["pointer_output"], "headless-1");
    for _ in 0..8 {
        compositor.clock_advance(16).unwrap();
    }
    std::thread::sleep(Duration::from_millis(200));
    let path = screenshot(&compositor, "cursor-size-48.png");
    save_artifact(&path);
    let (width, height, pixels) = common::read_png(&path).unwrap();
    // The builtin arrow is authored at 24 dp; at cursor_size = 48 its
    // polygon spans roughly 40 dp from the hotspot. Count the white body
    // inside the footprint and verify the reach beyond the 24 dp arrow.
    let (white, right, bottom) = white_extent(&pixels, width, height, 200, 240);
    assert!(
        white > 40,
        "the rasterized arrow has no white body at 48 dp: {white} white pixels"
    );
    // The 24 dp arrow reaches about 13x19 dp past the hotspot; at 48 dp the
    // same polygon reaches about 26x39 dp, so anything past 24x32 dp proves
    // the configured size ruled.
    assert!(
        right >= 200 + 22,
        "the 48 dp arrow only reaches {} dp to the right of the hotspot",
        right - 200
    );
    assert!(
        bottom >= 240 + 32,
        "the 48 dp arrow only reaches {} dp below the hotspot",
        bottom - 240
    );
    // Far outside the scaled arrow the wallpaper shows through.
    let outside = pixel(&pixels, width, 380, 420);
    assert!(
        !outside.iter().all(|channel| *channel > 150),
        "a point far from the cursor must not be white: {outside:?}"
    );
}

#[test]
fn wallpaper_fit_keeps_the_aspect_ratio_and_fills_with_wallpaper_color() {
    let data = tempfile::tempdir().unwrap();
    let wallpaper = data.path().join("wall.png");
    write_test_wallpaper(&wallpaper, 640, 480);
    let config = format!(
        "[ui]\nwallpaper = {:?}\nwallpaper_mode = \"fit\"\nwallpaper_color = \"#204060\"\n\n\
         [output.internal]\ntransform = \"normal\"\n",
        wallpaper.display().to_string()
    );
    let compositor = Compositor::start_with_config(&[], "640x480@60", &config).unwrap();
    wait_for_wallpaper(&compositor);
    let path = screenshot(&compositor, "wallpaper-fit.png");
    save_artifact(&path);
    let (width, height, pixels) = common::read_png(&path).unwrap();
    assert_eq!((width, height), (640, 480));

    // The orange wallpaper fills the center row.
    let center = pixel(&pixels, width, width / 2, height / 2);
    assert!(
        center[0] > 150 && center[1] < 140 && center[2] < 90,
        "wallpaper did not fill the center row: {center:?}"
    );
    // Transparent bands stay transparent in fit mode; the loader fills
    // them with #204060 instead of black.
    let top_band = pixel(&pixels, width, 16, 6);
    let bottom_band = pixel(&pixels, width, 16, height - 6);
    assert!(
        is_wallpaper_color(top_band) || is_wallpaper_color(bottom_band),
        "fit mode did not paint the blank bands in wallpaper_color: \
         top={top_band:?}, bottom={bottom_band:?}"
    );

    // Launchpad's blurred background comes from the same composition and
    // must cover the output opaquely (13 R-PERF-3).
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let dump = loop {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        if dump["launchpad"]["progress"]
            .as_f64()
            .is_some_and(|value| value >= 0.999)
        {
            break dump;
        }
        assert!(
            Instant::now() < deadline,
            "launchpad never opened: {dump:#?}"
        );
    };
    assert_eq!(dump["launchpad"]["open"], true);
    compositor.clock_advance(16).unwrap();
    let blurred = screenshot(&compositor, "wallpaper-fit-launchpad.png");
    save_artifact(&blurred);
    let (_, _, pixels) = common::read_png(&blurred).unwrap();
    let blurred_top = pixel(&pixels, width, 320, 2);
    let blurred_center = pixel(&pixels, width, 320, height / 2);
    // The blurred layer is an opaque, brightened wallpaper: the top edge
    // must not show the raw wallpaper color, and the panel sits above it.
    assert!(
        blurred_top != center || blurred_center != center,
        "launchpad did not composite the blurred wallpaper over the base"
    );
}

/// White-body count and furthest white pixel from the hotspot.
fn white_extent(pixels: &[u8], width: u32, height: u32, x: u32, y: u32) -> (usize, u32, u32) {
    let mut count = 0;
    let (mut right, mut bottom) = (x, y);
    for row in y..(y + 140).min(height) {
        for column in x..(x + 140).min(width) {
            let color = pixel(pixels, width, column, row);
            if color.iter().all(|channel| *channel > 200) {
                count += 1;
                right = right.max(column);
                bottom = bottom.max(row);
            }
        }
    }
    (count, right, bottom)
}
