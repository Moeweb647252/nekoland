mod common;

use std::{io::Read, process::Stdio, time::Duration};

use nekoland_ipc::{Command, InjectCommand, KeyCommand, PointerCommand, TouchCommand};

fn settled_stats(compositor: &common::Compositor) -> nekoland_ipc::Stats {
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut last = compositor.stats().unwrap();
    let mut stable_since = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(20));
        let current = compositor.stats().unwrap();
        if current.timer_registration_total != last.timer_registration_total
            || current.armed_timers != last.armed_timers
        {
            last = current;
            stable_since = std::time::Instant::now();
        } else if stable_since.elapsed() >= Duration::from_millis(80) {
            return current;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "compositor timers did not settle: {last:?}"
        );
    }
}

fn avoid_minute_boundary() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        % 60;
    if seconds >= 52 {
        std::thread::sleep(Duration::from_secs(61 - seconds));
    }
}

#[test]
fn headless_starts_and_reports_output() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].name, "headless-1");
    assert_eq!(outputs[0].stage, "canvas");
    let stats = compositor.stats().unwrap();
    assert!(stats.armed_timers.is_empty() || stats.armed_timers.len() <= 3);
}

#[test]
fn testclient_maps_and_screenshot_has_color() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.test", "--color", "255,0,0,255"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.test"))
        .unwrap();
    assert_eq!(windows.len(), 1);
    let window = &windows[0];
    assert!(window.rect.width < 640);
    assert!(window.rect.height < 452);
    assert!(window.states.iter().any(|state| state == "activated"));

    let shot = compositor.runtime_dir().join("mapped.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    assert!(shot.exists());

    compositor
        .msg(Command::Inject(InjectCommand::Key(KeyCommand::Tap {
            key: "a".to_owned(),
        })))
        .unwrap();

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn headless_output_can_declare_touchscreen() {
    let compositor = common::Compositor::start_with_output(&[], "800x600@60:touch").unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["input"]["touchscreens"].as_array().unwrap().len(), 1);
    assert_eq!(
        dump["input"]["touchscreens"][0]["output"].as_str(),
        Some("headless-1")
    );
    assert_eq!(dump["input"]["physical_keyboard"].as_bool(), Some(false));
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 400.0,
            y: 300.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["input"]["touchscreens"].as_array().unwrap().len(), 1);
}

#[test]
fn ipc_roundtrip_and_quit() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let version = compositor.msg(Command::Version).unwrap();
    assert_eq!(version["protocol"], 1);
}

#[test]
fn ipc_rejects_entity_bits_that_do_not_decode() {
    let compositor = common::Compositor::start(&[]).unwrap();
    for bits in [0, 1 << 32, 0xdead_beef_0000_0000] {
        let error = compositor
            .msg(Command::Close { id: bits })
            .expect_err("close with invalid entity bits must return an error");
        assert!(
            error.to_string().contains("no such window"),
            "unexpected error for {bits:#x}: {error}"
        );
        let version = compositor
            .msg(Command::Version)
            .expect("compositor must stay alive after invalid entity bits");
        assert_eq!(version["protocol"], 1);
    }
}

#[test]
fn idle_does_not_spin_the_loop() {
    let compositor = common::Compositor::start(&["--clock", "real"]).unwrap();
    avoid_minute_boundary();
    let first = settled_stats(&compositor);
    std::thread::sleep(Duration::from_secs(5));
    let second = compositor.stats().unwrap();
    assert!(
        second.loop_iterations <= first.loop_iterations + 3,
        "loop advanced from {} to {} while idle; timers {:?} -> {:?}",
        first.loop_iterations,
        second.loop_iterations,
        first.armed_timers,
        second.armed_timers,
    );
    let pid = compositor.pid();
    let main = second
        .threads
        .iter()
        .find(|thread| thread.tid == pid)
        .unwrap();
    let before = first
        .threads
        .iter()
        .find(|thread| thread.tid == pid)
        .unwrap();
    assert!(
        main.voluntary_ctxt_switches <= before.voluntary_ctxt_switches + 4,
        "main thread voluntarily switched from {} to {} while idle; loops {} -> {}, timers {:?} -> {:?}, threads {:?} -> {:?}",
        before.voluntary_ctxt_switches,
        main.voluntary_ctxt_switches,
        first.loop_iterations,
        second.loop_iterations,
        first.armed_timers,
        second.armed_timers,
        first.threads,
        second.threads,
    );
}

#[test]
fn repeated_input_does_not_leak_loop_timers() {
    avoid_minute_boundary();
    let compositor = common::Compositor::start(&["--clock", "real"]).unwrap();
    let initial = settled_stats(&compositor);
    assert_eq!(initial.registered_timers, 1);
    compositor
        .msg(Command::Inject(InjectCommand::Pointer(
            PointerCommand::Motion { x: 20.0, y: 30.0 },
        )))
        .unwrap();
    let settle_deadline = std::time::Instant::now() + Duration::from_secs(2);
    let steady = loop {
        let stats = compositor.stats().unwrap();
        if !stats.armed_timers.iter().any(|timer| {
            timer.starts_with("HeadlessVBlank") || timer.starts_with("EstimatedVBlank")
        }) {
            break stats;
        }
        assert!(
            std::time::Instant::now() < settle_deadline,
            "headless VBlank timer did not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(
        steady.timer_registration_total <= initial.timer_registration_total + 2,
        "first input registered more than one loop timer: {:?} -> {:?}",
        initial,
        steady
    );
    let mut registrations = steady.timer_registration_total;

    for step in 1..40 {
        compositor
            .msg(Command::Inject(InjectCommand::Pointer(
                PointerCommand::Motion {
                    x: 20.0 + step as f64 * 5.0,
                    y: 30.0 + step as f64 * 5.0,
                },
            )))
            .unwrap();
        let stats = compositor.stats().unwrap();
        assert!(
            stats.registered_timers <= 1,
            "loop timer registrations grew to {}: {:?}",
            stats.registered_timers,
            stats.armed_timers
        );
        assert!(
            stats.timer_registration_total <= registrations + 2,
            "input registered more than two loop timers: {} -> {}",
            registrations,
            stats.timer_registration_total
        );
        registrations = stats.timer_registration_total;
    }
}

#[test]
fn real_clock_advances_frames_with_a_single_loop_timer() {
    let compositor = common::Compositor::start(&["--clock", "real"]).unwrap();
    let client = common::ensure_testclient_by_name("animated").unwrap();
    let report = compositor.runtime_dir().join("real-clock-frames.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &["--animated", "--report", report.to_str().unwrap()],
        )
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if std::fs::read_to_string(&report)
            .is_ok_and(|text| text.lines().filter(|line| !line.is_empty()).count() >= 4)
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "compositor did not advance four real-clock frames"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let stats = compositor.stats().unwrap();
    assert!(
        stats.registered_timers <= 1,
        "real-clock animation registered {} loop timers",
        stats.registered_timers
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn repeated_touch_activity_does_not_rearm_idle_timer() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "[output.internal]\ntransform = \"normal\"\n\n[power]\ndim_after = 120\n",
    )
    .unwrap();
    let compositor =
        common::Compositor::start(&["--clock", "real", "--config", config.to_str().unwrap()])
            .unwrap();
    let initial = settled_stats(&compositor);
    assert!(
        initial.armed_timers.iter().any(|timer| timer == "Idle"),
        "idle timer was not armed: {:?}",
        initial.armed_timers
    );

    for _ in 0..20 {
        compositor
            .msg(Command::Inject(InjectCommand::Touch(TouchCommand::Frame)))
            .unwrap();
    }

    let after = compositor.stats().unwrap();
    assert_eq!(
        after.timer_registration_total, initial.timer_registration_total,
        "touch input re-registered the loop timer"
    );
}

#[test]
fn window_states_and_layout_match_initial_configure() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.states", "--color", "0,255,0,255"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.states"))
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.states")
        .unwrap();
    assert_eq!(window.output, "headless-1");
    assert!(window.rect.width < 640);
    assert!(window.rect.height < 452);
    assert!(window.states.iter().any(|state| state == "activated"));
    assert!(!window.states.iter().any(|state| state == "maximized"));
    assert!(!window.states.iter().any(|state| state == "tiled"));

    let shot = compositor.runtime_dir().join("states.png");
    compositor.clock_advance(20).unwrap();
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    assert_eq!((width, height), (640, 480));
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[1] > 180 && pixel[0] < 120 && pixel[2] < 120),
        "canvas window was not rendered: {width}x{height}"
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn stats_are_available_after_rendering() {
    let compositor = common::Compositor::start(&[]).unwrap();
    compositor.clock_advance(20).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let stats = compositor.stats().unwrap();
    let frame = stats.frames.get("headless-1").unwrap();
    assert!(frame.rendered >= 1);
    assert!(frame.cpu_us_avg > 0);
    let _ = frame;
}

#[test]
fn injected_key_reaches_focused_client() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let report = compositor.runtime_dir().join("keys.txt");
    let mut child = compositor
        .spawn_client_with_stderr(
            &client,
            &[
                "--app-id",
                "neko.keys",
                "--report",
                report.to_str().unwrap(),
            ],
            Stdio::piped(),
        )
        .unwrap();
    if let Err(error) =
        compositor.wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.keys"))
    {
        let mut stderr = String::new();
        if let Some(mut pipe) = child.child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        panic!("{error}; client stderr: {stderr}");
    }
    std::thread::sleep(Duration::from_millis(100));
    compositor.inject_key("h").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if report.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(report.exists(), "key was never reported by the client");
    let code: u32 = std::fs::read_to_string(&report)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(code > 0);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn screenshot_matches_golden_with_tolerance() {
    let compositor = common::Compositor::start(&[]).unwrap();
    compositor.clock_advance(20).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let shot = compositor.runtime_dir().join("golden-canvas.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    common::assert_golden(&shot, "canvas.png").unwrap();
}

#[test]
fn idle_test_client_does_not_block_shutdown() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let idle = common::ensure_testclient_by_name("idle").unwrap();
    let mut child = compositor.spawn_client(&idle, &[]).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    compositor.clock_advance(20).unwrap();
    let stats = compositor.stats().unwrap();
    assert!(stats.loop_iterations > 0);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn animated_client_receives_frame_callbacks() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient_by_name("animated").unwrap();
    let report = compositor.runtime_dir().join("frames.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &["--animated", "--report", report.to_str().unwrap()],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.animated")
        })
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if report.exists() {
            break;
        }
        compositor.clock_advance(20).unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        report.exists(),
        "animated client never received a frame callback"
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn offscreen_animated_client_gets_estimated_frame_callbacks() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient_by_name("animated").unwrap();
    let report = compositor.runtime_dir().join("offscreen-frames.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &["--animated", "--report", report.to_str().unwrap()],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.animated")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.animated")
        .unwrap();
    assert!(window.rect.width > 0);

    let count_frames = || {
        std::fs::read_to_string(&report)
            .map(|text| text.lines().count() as u64)
            .unwrap_or(0)
    };
    let before_pan = count_frames();
    for command in [
        PointerCommand::SwipeBegin { fingers: 3 },
        PointerCommand::SwipeUpdate {
            dx: -2000.0,
            dy: 0.0,
        },
        PointerCommand::SwipeEnd,
    ] {
        compositor
            .msg(Command::Inject(InjectCommand::Pointer(command)))
            .unwrap();
        compositor.clock_advance(16).unwrap();
    }
    let dump = compositor.dump().unwrap();
    let moved = dump["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|window| window["app_id"] == "neko.animated")
        .unwrap()["layout"]["x"]
        .as_f64()
        .unwrap();
    assert!(
        moved < 0.0,
        "canvas pan did not move the window offscreen: {dump}"
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline && count_frames() < before_pan + 3 {
        compositor.clock_advance(16).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        count_frames() >= before_pan + 3,
        "offscreen animated client stopped receiving frame callbacks"
    );

    let _ = child.kill();
    let _ = child.wait();
    for _ in 0..10 {
        compositor.clock_advance(16).unwrap();
    }
    std::thread::sleep(Duration::from_millis(100));
    let before = compositor.stats().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let after = compositor.stats().unwrap();
    let rendered = |stats: &nekoland_ipc::Stats| {
        stats
            .frames
            .values()
            .map(|frame| frame.rendered)
            .sum::<u64>()
    };
    assert_eq!(
        rendered(&after),
        rendered(&before),
        "an idle offscreen client kept rendering"
    );
    assert!(
        !after
            .armed_timers
            .iter()
            .any(|timer| timer.starts_with("EstimatedVBlank")),
        "idle offscreen client left an estimated vblank timer armed: {:?}",
        after.armed_timers
    );
}

#[test]
fn injected_touch_reaches_focused_client() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let report = compositor.runtime_dir().join("touch.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.touch",
                "--touch-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.touch"))
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.touch")
        .unwrap();
    let x = window.rect.x as f64 + 80.0;
    let y = window.rect.y as f64 + 32.0 + 60.0;
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if std::fs::read_to_string(&report).is_ok_and(|text| text.contains("up")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("down"), "unexpected touch report: {text}");
    assert!(text.contains("up"), "unexpected touch report: {text}");
    let down = text
        .lines()
        .find(|line| line.starts_with("down "))
        .expect("down event missing");
    let coords: Vec<f64> = down
        .split_whitespace()
        .skip(1)
        .map(|value| value.parse().unwrap())
        .collect();
    assert!(
        (coords[0] - 80.0).abs() < 1.5 && (coords[1] - 60.0).abs() < 1.5,
        "touch coordinates were not surface-local: {coords:?}"
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn small_client_is_centered_and_input_is_clipped_to_its_buffer() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let report = compositor.runtime_dir().join("small-touch.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.small",
                "--size",
                "320x240",
                "--color",
                "255,0,0,255",
                "--touch-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.small"))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    compositor.clock_advance(20).unwrap();
    let shot = compositor.runtime_dir().join("small.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let (width, _, pixels) = common::read_png(&shot).unwrap();
    let windows = compositor.windows().unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.small")
        .unwrap();
    let mut bounds = (u32::MAX, u32::MAX, 0, 0);
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60 {
            let x = (index as u32) % width;
            let y = (index as u32) / width;
            bounds = (
                bounds.0.min(x),
                bounds.1.min(y),
                bounds.2.max(x),
                bounds.3.max(y),
            );
        }
    }
    let content_left = window.rect.x + (window.rect.width - 320) / 2;
    let content_area_top = window.rect.y + 36;
    let content_top = content_area_top + ((window.rect.height - 36 - 240) / 2).max(0);
    let expected = (
        content_left.max(window.rect.x) as u32,
        content_top.max(content_area_top) as u32,
        (content_left + 319) as u32,
        (content_top + 239) as u32,
    );
    for (actual, expected) in [
        (bounds.0, expected.0),
        (bounds.1, expected.1),
        (bounds.2, expected.2),
        (bounds.3, expected.3),
    ] {
        assert!(
            actual.abs_diff(expected) <= 2,
            "client content was not centered and clipped to its buffer: {bounds:?} != {expected:?}, window={:?}",
            window.rect
        );
    }

    let outside_x = (window.rect.x - 10) as f64;
    let outside_y = (content_top + 60) as f64;
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 0,
            x: outside_x,
            y: outside_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !report.exists()
            || std::fs::read_to_string(&report).is_ok_and(|text| !text.contains("down")),
        "touch outside the client buffer was delivered"
    );

    let inside_x = content_left as f64 + 100.0;
    let inside_y = content_top as f64 + 80.0;
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 0,
            x: inside_x,
            y: inside_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if std::fs::read_to_string(&report).is_ok_and(|text| text.contains("up")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = std::fs::read_to_string(&report).unwrap();
    let down = text
        .lines()
        .find(|line| line.starts_with("down "))
        .expect("down event missing");
    let coords: Vec<f64> = down
        .split_whitespace()
        .skip(1)
        .map(|value| value.parse().unwrap())
        .collect();
    assert!(
        (coords[0] - 100.0).abs() < 2.0 && (coords[1] - 80.0).abs() < 2.0,
        "{text}; window={:?}",
        window.rect
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn rapid_canvas_pan_coalesces_renders_until_vblank() {
    let compositor = common::Compositor::start(&["--clock", "real"]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut children = Vec::new();
    for index in 0..3 {
        let app_id = format!("neko.pan.{index}");
        let child = compositor
            .spawn_client(&client, &["--app-id", &app_id])
            .unwrap();
        children.push(child);
    }
    compositor.wait_for(|windows| windows.len() == 3).unwrap();
    let settled = settled_stats(&compositor);
    let rendered_before: u64 = settled.frames.values().map(|frame| frame.rendered).sum();

    compositor
        .msg(Command::Inject(InjectCommand::Pointer(
            PointerCommand::SwipeBegin { fingers: 3 },
        )))
        .unwrap();
    for _ in 0..12 {
        compositor
            .msg(Command::Inject(InjectCommand::Pointer(
                PointerCommand::SwipeUpdate { dx: -8.0, dy: 0.0 },
            )))
            .unwrap();
    }
    compositor
        .msg(Command::Inject(InjectCommand::Pointer(
            PointerCommand::SwipeEnd,
        )))
        .unwrap();

    let immediately_after = compositor.stats().unwrap();
    let rendered_immediately: u64 = immediately_after
        .frames
        .values()
        .map(|frame| frame.rendered)
        .sum();
    assert!(
        rendered_immediately.saturating_sub(rendered_before) <= 4,
        "rapid pan burst bypassed vblank pacing: {rendered_before} -> {rendered_immediately}"
    );

    std::thread::sleep(Duration::from_millis(50));
    let dump = compositor.dump().unwrap();
    let windows = dump["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 3);

    for mut child in children {
        let _ = child.kill();
        let _ = child.wait();
    }
}
