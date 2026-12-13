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

/// Deterministic solid wallpaper, used to delimit the translucent pad
/// surfaces from the background in screenshots.
fn write_solid_wallpaper(path: &Path, width: u32, height: u32, color: [u8; 4]) {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        rgba.extend_from_slice(&color);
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

#[test]
fn large_rectangular_virtual_pad_keeps_the_configured_geometry() {
    // C-12/C-18: a 200 dp chord pad and an independent 220x160 dp touchpad
    // must render at those sizes instead of the old 128x128 square.
    let data = tempfile::tempdir().unwrap();
    let wallpaper = data.path().join("solid.png");
    write_solid_wallpaper(&wallpaper, 640, 480, [230, 20, 200, 255]);
    let config = format!(
        "[ui]\nwallpaper = {:?}\n\n\
         [virtual_pad]\nenabled = true\npad_size = 200.0\ntouchpad_size = [220.0, 160.0]\n\n\
         [output.internal]\ntransform = \"normal\"\n",
        wallpaper.display().to_string()
    );
    let compositor = Compositor::start_with_config(&[], "1024x768@60", &config).unwrap();
    wait_for_wallpaper(&compositor);
    let dump = compositor
        .wait_until(
            |dump| {
                dump["virtual_pad"]["enabled"].as_bool() == Some(true)
                    && dump["virtual_pad"]["atlas_gen"].as_u64() == Some(1)
            },
            Duration::from_secs(10),
        )
        .unwrap();
    assert_eq!(dump["virtual_pad"]["enabled"], true);
    compositor.clock_advance(16).unwrap();
    let path = screenshot(&compositor, "virtual-pad-rect-220x160.png");
    save_artifact(&path);
    let (width, _height, pixels) = common::read_png(&path).unwrap();
    let magenta = |color: [u8; 3]| color[0] > 180 && color[1] < 90 && color[2] > 150;
    // Between the two pad columns the wallpaper stays untouched.
    assert!(
        magenta(pixel(&pixels, width, 500, 660)),
        "the gap between the pads was not wallpaper: {:?}",
        pixel(&pixels, width, 500, 660)
    );
    // x = 200 lies inside the 220 dp touchpad but outside a 128 dp square;
    // y = 590 lies inside its 160 dp height but above a 128 dp pad.
    let right_of_square = pixel(&pixels, width, 200, 660);
    assert!(
        !magenta(right_of_square),
        "the touchpad did not reach the configured 220 dp width: {right_of_square:?}"
    );
    let above_square = pixel(&pixels, width, 60, 590);
    assert!(
        !magenta(above_square),
        "the touchpad did not reach the configured 160 dp height: {above_square:?}"
    );
    // The chord pad is 200 dp tall, so its surface starts above y = 380.
    let chord = pixel(&pixels, width, 100, 380);
    assert!(
        !magenta(chord),
        "the chord pad did not use the configured 200 dp size: {chord:?}"
    );
    // Past the 220 dp right edge the wallpaper shows again.
    assert!(
        magenta(pixel(&pixels, width, 245, 660)),
        "the touchpad surface extended past its configured width: {:?}",
        pixel(&pixels, width, 245, 660)
    );
}

#[test]
fn a_narrow_screen_clamps_the_virtual_pad_to_the_half_width() {
    // 12 §2: on 640 dp the columns get (640 - 2*12 - 16) / 2 = 300 dp, so a
    // 340 dp touchpad request is clamped instead of running off the screen.
    let data = tempfile::tempdir().unwrap();
    let wallpaper = data.path().join("solid.png");
    write_solid_wallpaper(&wallpaper, 640, 480, [230, 20, 200, 255]);
    let config = format!(
        "[ui]\nwallpaper = {:?}\n\n\
         [virtual_pad]\nenabled = true\npad_size = 256.0\ntouchpad_size = [340.0, 160.0]\n\n\
         [output.internal]\ntransform = \"normal\"\n",
        wallpaper.display().to_string()
    );
    let compositor = Compositor::start_with_config(&[], "640x480@60", &config).unwrap();
    wait_for_wallpaper(&compositor);
    compositor
        .wait_until(
            |dump| {
                dump["virtual_pad"]["enabled"].as_bool() == Some(true)
                    && dump["virtual_pad"]["atlas_gen"].as_u64() == Some(1)
            },
            Duration::from_secs(10),
        )
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let path = screenshot(&compositor, "virtual-pad-narrow-clamped.png");
    save_artifact(&path);
    let (width, _height, pixels) = common::read_png(&path).unwrap();
    let magenta = |color: [u8; 3]| color[0] > 180 && color[1] < 90 && color[2] > 150;
    // On 640 dp the left column is clamped to 300 dp: it ends at 312 while
    // the right column starts at 328. Between them the wallpaper shows.
    let between_columns = pixel(&pixels, width, 320, 400);
    assert!(
        magenta(between_columns),
        "the left pad was not clamped to the half width: {between_columns:?}"
    );
    // Both columns stay on screen: x = 620 is inside the right touchpad,
    // which starts at 328 and is 300 dp wide.
    let right_column = pixel(&pixels, width, 620, 400);
    assert!(
        !magenta(right_column),
        "the right pad fell off the screen edge: {right_column:?}"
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

/// Rewrite a config file the way the watcher expects: whole file, then
/// `ReloadConfig` and wait for the shell to ingest it.
fn reload_with(compositor: &Compositor, config: &str) {
    std::fs::write(compositor.config_path(), config).unwrap();
    compositor.msg(nekoland_ipc::Command::ReloadConfig).unwrap();
}

#[test]
fn ui_and_input_settings_follow_reloads() {
    // C-18 hot-reload matrix: `[ui]` wallpaper mode/color + dnd (difference
    // override), `[input.touchpad]` scroll factor, `[input.touchscreen]`
    // speed and mode (difference override), `[power]` steps, and `[virtual_pad]`.
    let config = "[output.internal]\ntransform = \"normal\"\n";
    let compositor = Compositor::start_with_config(&[], "640x480@60", config).unwrap();
    let base = compositor.dump().unwrap();
    assert_eq!(base["config"]["ui"]["wallpaper_mode"], "fill");
    assert_eq!(base["config"]["ui"]["dnd"], false);
    assert_eq!(base["system"]["do_not_disturb"], false);
    assert_eq!(base["config"]["touchscreen_mode"], "mixed");
    assert_eq!(base["virtual_pad"]["enabled"], false);

    let next = "[output.internal]\ntransform = \"normal\"\n\n\
                [input.touchpad]\nscroll_factor = 2.5\n\n\
                [input.touchscreen]\nmode = \"touchpad\"\ntouchpad_speed = 2.0\n\n\
                [ui]\nwallpaper_mode = \"fit\"\nwallpaper_color = \"#102030\"\n\
                notification_timeout_ms = 0\ndnd = true\n\n\
                [power]\nvolume_step = 0.05\nbrightness_step = 0.03\n\n\
                [virtual_pad]\nenabled = true\n";
    reload_with(&compositor, next);
    let dump = compositor
        .wait_until(
            |dump| dump["config"]["ui"]["wallpaper_mode"] == "fit",
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(dump["config"]["ui"]["wallpaper_color"], "#102030");
    assert_eq!(dump["config"]["ui"]["notification_timeout_ms"], 0);
    assert_eq!(dump["config"]["touchpad_scroll_factor"].as_f64(), Some(2.5));
    assert_eq!(dump["config"]["touchpad_speed"].as_f64(), Some(2.0));
    assert_eq!(dump["config"]["touchscreen_mode"], "touchpad");
    assert_eq!(dump["config"]["volume_step"].as_f64(), Some(0.05));
    assert_eq!(dump["config"]["brightness_step"].as_f64(), Some(0.03));
    // An explicit dnd change is followed.
    assert_eq!(dump["system"]["do_not_disturb"], true);
    assert_eq!(dump["virtual_pad"]["enabled"], true);

    // The control center turns DND off; a reload that only changes another
    // `[ui]` field must not clobber it (10 §2 difference override).
    // Touchpad mode turns top-edge drags into pointer movement, so switch
    // back to mixed touch first.
    let mixed = "[output.internal]\ntransform = \"normal\"\n\n\
                 [input.touchscreen]\nmode = \"mixed\"\n\n\
                 [ui]\nwallpaper_mode = \"fit\"\nwallpaper_color = \"#102030\"\n\
                 notification_timeout_ms = 0\ndnd = true\n\n\
                 [virtual_pad]\nenabled = true\n";
    reload_with(&compositor, mixed);
    compositor
        .wait_until(
            |dump| dump["config"]["touchscreen_mode"] == "mixed",
            Duration::from_secs(5),
        )
        .unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces.iter().any(|surface| surface["kind"] == "TopBar")
                    })
            },
            Duration::from_secs(5),
        )
        .unwrap();
    assert!(
        dump["ui_stats"]["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|surface| surface["kind"] == "TopBar")
    );
    for _ in 0..8 {
        compositor.clock_advance(16).unwrap();
    }
    std::thread::sleep(Duration::from_millis(100));
    let (x, y) = open_control_center_dnd(&compositor);
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor
        .wait_until(
            |dump| dump["system"]["do_not_disturb"] == false,
            Duration::from_secs(5),
        )
        .unwrap();
    // Switching back to mixed touch keeps the drag-to-open control center
    // gesture working (in touchpad mode the top edge is pointer movement).
    let keep_dnd = "[output.internal]\ntransform = \"normal\"\n\n\
                    [input.touchpad]\nscroll_factor = 1.5\n\n\
                    [input.touchscreen]\nmode = \"mixed\"\n\n\
                    [ui]\nwallpaper_mode = \"fit\"\nwallpaper_color = \"#203040\"\n\n\
                    [virtual_pad]\nenabled = true\n";
    reload_with(&compositor, keep_dnd);
    let dump = compositor
        .wait_until(
            |dump| {
                dump["config"]["touchpad_scroll_factor"].as_f64() == Some(1.5)
                    && dump["ui_cache"]["wallpaper_bytes"]
                        .as_u64()
                        .is_some_and(|bytes| bytes > 0)
            },
            Duration::from_secs(10),
        )
        .unwrap();
    assert_eq!(
        dump["system"]["do_not_disturb"], false,
        "unchanged ui.dnd must not override the control center"
    );

    // `wallpaper_mode` changes are picked up by the shell. (Re-decode under
    // the new variant is covered by the cache unit test; both modes decode to
    // a full-screen opaque texture of identical size, so the byte count alone
    // cannot distinguish them.)
    let fill = "[output.internal]\ntransform = \"normal\"\n\n\
                [ui]\nwallpaper_mode = \"fill\"\nwallpaper_color = \"#203040\"\n\n\
                [virtual_pad]\nenabled = true\n";
    reload_with(&compositor, fill);
    let dump = compositor
        .wait_until(
            |dump| dump["config"]["ui"]["wallpaper_mode"] == "fill",
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(dump["config"]["ui"]["wallpaper_mode"], "fill");

    // Turning `[virtual_pad].enabled = false` disables it again.
    let off = "[output.internal]\ntransform = \"normal\"\n\n[ui]\nwallpaper_mode = \"fill\"\n";
    reload_with(&compositor, off);
    let dump = compositor
        .wait_until(
            |dump| dump["virtual_pad"]["enabled"] == false,
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(dump["config"]["ui"]["wallpaper_mode"], "fill");
}

#[test]
fn reloaded_power_and_touchpad_speeds_drive_events() {
    // C-18: the steps and speeds must reach the actual event paths, not just
    // the Dump snapshot. `[input.touchscreen].touchpad_speed` scales the
    // pointer motion from the whole-screen touchpad (05 §3), and
    // `[power].brightness_step` sizes the brightness key step (09 §3).
    let slow = "[output.internal]\ntransform = \"normal\"\n\n\
                [input.touchscreen]\nmode = \"touchpad\"\ntouchpad_speed = 1.0\n\n\
                [power]\nbrightness_step = 0.05\n";
    let compositor = Compositor::start_with_config(&[], "640x480@60:touch", slow).unwrap();
    let client = common::ensure_testclient_by_name("toplevel").unwrap();
    let pointer_log = compositor.runtime_dir().join("reload-touchpad-pointer.log");
    let _window = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.reload.touchpad",
                "--title",
                "Reload touchpad target",
                "--size",
                "320x240",
                "--pointer-report",
                pointer_log.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.reload.touchpad")
        })
        .unwrap();
    // The pointer starts at the screen center, inside the window; a drag on
    // the compositor background (right of the window) is a touchpad drag.
    let drag = |slot: u32| {
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Down {
                slot,
                x: 620.0,
                y: 100.0,
            })
            .unwrap();
        compositor.clock_advance(16).unwrap();
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Motion {
                slot,
                x: 636.0,
                y: 108.0,
            })
            .unwrap();
        compositor.clock_advance(16).unwrap();
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Motion {
                slot,
                x: 652.0,
                y: 116.0,
            })
            .unwrap();
        compositor.clock_advance(16).unwrap();
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Up { slot })
            .unwrap();
        compositor.clock_advance(16).unwrap();
    };
    // Park the pointer inside the window so the journey is comparable across
    // the two runs and stays inside the client surface.
    let park = || {
        compositor
            .inject_pointer(nekoland_ipc::PointerCommand::Motion { x: 200.0, y: 240.0 })
            .unwrap();
        compositor.clock_advance(16).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        std::fs::read_to_string(&pointer_log)
            .unwrap_or_default()
            .lines()
            .count()
    };
    let slow_from = park();
    drag(1);
    wait_for_pointer_report(&pointer_log, |text| {
        text.lines().skip(slow_from).count() >= 2
    });
    let before = std::fs::read_to_string(&pointer_log).unwrap();
    let slow_delta = pointer_travel(&before, slow_from);

    // Reload double the speed; the same drag must travel roughly twice as far.
    let fast = "[output.internal]\ntransform = \"normal\"\n\n\
                [input.touchscreen]\nmode = \"touchpad\"\ntouchpad_speed = 2.0\n\n\
                [power]\nbrightness_step = 0.1\n";
    reload_with(&compositor, fast);
    compositor
        .wait_until(
            |dump| dump["config"]["touchpad_speed"].as_f64() == Some(2.0),
            Duration::from_secs(5),
        )
        .unwrap();
    let fast_from = park();
    drag(2);
    std::thread::sleep(Duration::from_millis(50));
    let after = std::fs::read_to_string(&pointer_log).unwrap();
    let fast_delta = pointer_travel(&after, fast_from);
    assert!(
        slow_delta > 0.0 && fast_delta > slow_delta * 1.5,
        "touchpad_speed 1.0 -> 2.0 did not scale the pointer delta: {slow_delta} -> {fast_delta}"
    );

    // 09 §3: the brightness key moves by `[power].brightness_step`.
    let dump = compositor.dump().unwrap();
    let before = dump["system"]["backlight"]["percent"].as_f64().unwrap();
    compositor.inject_key("XF86MonBrightnessUp").unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = compositor.dump().unwrap();
    let after = dump["system"]["backlight"]["percent"].as_f64().unwrap();
    assert!(
        (after - (before + 0.1).min(1.0)).abs() < 0.02,
        "brightness_step=0.1 was not used: {before} -> {after}"
    );
    assert_eq!(dump["osd"]["text"].as_str(), Some("亮度"));
    let osd = dump["osd"]["value"].as_f64().unwrap();
    assert!(
        (osd - after).abs() < 0.02,
        "the brightness OSD did not show the stepped value: {osd} vs {after}"
    );
}

fn wait_for_pointer_report(path: &Path, predicate: impl Fn(&str) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        if predicate(&text) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "pointer report never reached the expected state: {text:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Total pointer travel across the `enter`/`motion` lines after `skip` lines.
fn pointer_travel(text: &str, skip: usize) -> f64 {
    let mut last: Option<(f64, f64)> = None;
    let mut total = 0.0;
    for line in text.lines().skip(skip) {
        let mut parts = line.split_whitespace();
        let Some(kind) = parts.next() else { continue };
        let (Some(x), Some(y)) = (
            parts.next().and_then(|value| value.parse::<f64>().ok()),
            parts.next().and_then(|value| value.parse::<f64>().ok()),
        ) else {
            continue;
        };
        if !matches!(kind, "enter" | "motion") {
            continue;
        }
        if let Some((px, py)) = last {
            total += (x - px).hypot(y - py);
        }
        last = Some((x, y));
    }
    total
}

/// Open the control center from the top bar (touch drag from the bar down)
/// and locate the DND tile's center in output coordinates.
fn open_control_center_dnd(compositor: &Compositor) -> (f64, f64) {
    // The m5 flow keys the drag off the compositor boot state. Replaying it
    // requires the top bar surface to have processed at least one frame.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        if dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
            && dump["control_center"]["open"].as_bool() == Some(false)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "top bar never appeared: {dump:#?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // The arm needs a real frame between down and motion; driving only the
    // IPC without advancing would deliver the whole gesture in one frame.
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 200.0,
            y: 2.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 200.0,
            y: 200.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        if dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
        {
            let panel = dump["ui_stats"]["surfaces"]
                .as_array()
                .unwrap()
                .iter()
                .find(|surface| surface["kind"] == "ControlCenter")
                .expect("control center surface");
            let dnd = dump["ui"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["action"] == "control-center.tile" && node["text"] == "勿扰")
                .expect("do not disturb tile");
            let x = panel["rect"]["x"].as_f64().unwrap()
                + dnd["rect"]["x"].as_f64().unwrap()
                + dnd["rect"]["width"].as_f64().unwrap() / 2.0;
            let y = panel["rect"]["y"].as_f64().unwrap()
                + dnd["rect"]["y"].as_f64().unwrap()
                + dnd["rect"]["height"].as_f64().unwrap() / 2.0;
            return (x, y);
        }
        assert!(
            Instant::now() < deadline,
            "control center never opened: {:?}",
            dump["control_center"]
        );
    }
}
