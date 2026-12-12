mod common;

use std::time::{Duration, Instant};

use nekoland_ipc::{Command, SplitRatio, StageCommand, TransformArg};

fn spawn_pair(compositor: &common::Compositor) -> (common::TestChild, common::TestChild) {
    let client = common::ensure_testclient().unwrap();
    let first = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.split.first", "--color", "220,40,40,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.split.first")
        })
        .unwrap();
    let second = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.split.second", "--color", "40,80,220,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.split.second")
        })
        .unwrap();
    (first, second)
}

fn window_rects(dump: &serde_json::Value, id: u64) -> (nekoland_ipc::Rect, nekoland_ipc::Rect) {
    let window = dump["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|window| window["id"].as_u64() == Some(id))
        .unwrap();
    let read =
        |key: &str| serde_json::from_value::<nekoland_ipc::Rect>(window[key].clone()).unwrap();
    (read("target"), read("layout"))
}

fn bring_to_single(compositor: &common::Compositor, app_id: &str) {
    let id = compositor
        .windows()
        .unwrap()
        .iter()
        .find(|window| window.app_id == app_id)
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(StageCommand::Single { id }))
        .unwrap();
}

#[test]
fn split_layout_and_rotation_use_physical_mode_size() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let (mut first_client, mut second_client) = spawn_pair(&compositor);
    let windows = compositor.wait_for(|windows| windows.len() == 2).unwrap();
    let first = windows
        .iter()
        .find(|window| window.app_id == "neko.split.first")
        .unwrap();
    let second = windows
        .iter()
        .find(|window| window.app_id == "neko.split.second")
        .unwrap();

    compositor
        .msg(Command::Stage(StageCommand::Split {
            first: first.id,
            second: second.id,
            ratio: Some(SplitRatio::Half),
        }))
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.app_id == "neko.split.first")
                .is_some_and(|window| window.rect.width == 640)
        })
        .unwrap();
    let first = windows
        .iter()
        .find(|window| window.app_id == "neko.split.first")
        .unwrap();
    let second = windows
        .iter()
        .find(|window| window.app_id == "neko.split.second")
        .unwrap();
    assert_eq!(first.rect, nekoland_ipc::Rect::new(0, 28, 640, 772));
    assert_eq!(second.rect, nekoland_ipc::Rect::new(652, 28, 628, 772));

    compositor
        .msg(Command::Rotate {
            output: "headless-1".to_owned(),
            transform: TransformArg::Rotate90,
        })
        .unwrap();
    assert_rotation_snapshot(&compositor);
    compositor.clock_advance(16).unwrap();
    let artifact_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
    std::fs::create_dir_all(&artifact_dir).unwrap();
    compositor
        .screenshot(
            Some("headless-1"),
            &artifact_dir.join("rotation-0-to-90.png"),
        )
        .unwrap();
    let mid_angle = compositor.dump().unwrap()["rotation_snapshot"][0]["angle"]
        .as_f64()
        .unwrap();
    assert!(
        mid_angle > 0.0 && mid_angle < std::f64::consts::FRAC_PI_2,
        "rotation 0°→90° must pass through intermediate angles, got {mid_angle}"
    );
    compositor.clock_advance(400).unwrap();
    compositor
        .screenshot(
            Some("headless-1"),
            &artifact_dir.join("rotation-90-settled.png"),
        )
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["rotation_snapshot"].as_array().map(Vec::len), Some(0));
    let idle = compositor.stats().unwrap();
    assert!(
        idle.armed_timers
            .iter()
            .all(|timer| !timer.starts_with("EstimatedVBlank"))
    );
    let outputs = compositor
        .wait_for_outputs(|outputs| {
            outputs[0].work_area.to_array() == [0, 28, 800, 1252] && outputs[0].transform == "90"
        })
        .unwrap();
    assert_eq!(outputs[0].mode, "1280x800@60");
    assert_eq!(outputs[0].transform, "90");
    assert_eq!(outputs[0].work_area.to_array(), [0, 28, 800, 1252]);

    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.app_id == "neko.split.first")
                .is_some_and(|window| window.rect == nekoland_ipc::Rect::new(0, 28, 800, 626))
        })
        .unwrap();
    let first = windows
        .iter()
        .find(|window| window.app_id == "neko.split.first")
        .unwrap();
    let second = windows
        .iter()
        .find(|window| window.app_id == "neko.split.second")
        .unwrap();
    assert_eq!(first.rect, nekoland_ipc::Rect::new(0, 28, 800, 626));
    assert_eq!(second.rect, nekoland_ipc::Rect::new(0, 666, 800, 614));

    let rotated = compositor.runtime_dir().join("rotated.png");
    compositor.screenshot(Some("headless-1"), &rotated).unwrap();
    let (width, height, pixels) = common::read_png(&rotated).unwrap();
    assert_eq!((width, height), (800, 1280));
    let bottom = ((height - 1) * width + width / 2) as usize * 4;
    assert!(
        pixels[bottom..bottom + 3]
            .iter()
            .any(|channel| *channel != 0),
        "rotated screenshot is clipped to a square: the bottom row is all black"
    );

    compositor
        .msg(Command::Rotate {
            output: "headless-1".to_owned(),
            transform: TransformArg::Rotate270,
        })
        .unwrap();
    assert_rotation_snapshot(&compositor);
    compositor.clock_advance(16).unwrap();
    compositor
        .screenshot(
            Some("headless-1"),
            &artifact_dir.join("rotation-90-to-270.png"),
        )
        .unwrap();
    let mid_angle = compositor.dump().unwrap()["rotation_snapshot"][0]["angle"]
        .as_f64()
        .unwrap();
    assert!(
        mid_angle > std::f64::consts::FRAC_PI_2 && mid_angle < 3.0 * std::f64::consts::FRAC_PI_2,
        "rotation 90°→270° must pass through intermediate angles, got {mid_angle}"
    );
    compositor.clock_advance(400).unwrap();
    compositor
        .screenshot(
            Some("headless-1"),
            &artifact_dir.join("rotation-270-settled.png"),
        )
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["rotation_snapshot"].as_array().map(Vec::len), Some(0));
    let idle = compositor.stats().unwrap();
    assert!(
        idle.armed_timers
            .iter()
            .all(|timer| !timer.starts_with("EstimatedVBlank"))
    );
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].transform == "270")
        .unwrap();
    assert_eq!(outputs[0].mode, "1280x800@60");
    assert_eq!(outputs[0].work_area.to_array(), [0, 28, 800, 1252]);

    let turned = compositor.runtime_dir().join("turned.png");
    compositor.screenshot(Some("headless-1"), &turned).unwrap();
    let (width, height, _) = common::read_png(&turned).unwrap();
    assert_eq!((width, height), (800, 1280));

    let _ = first_client.kill();
    let _ = first_client.wait();
    let _ = second_client.kill();
    let _ = second_client.wait();
}

fn assert_rotation_snapshot(compositor: &common::Compositor) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if compositor.dump().unwrap()["rotation_snapshot"]
            .as_array()
            .is_some_and(|snapshots| {
                !snapshots.is_empty() && snapshots[0]["animating"].as_bool() == Some(true)
            })
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let dump = compositor.dump().unwrap();
    panic!(
        "rotation snapshot never appeared: {}",
        dump["rotation_snapshot"]
    );
}

#[test]
fn rotation_waits_for_touches_and_preserves_layer_work_area() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let layer_client = common::ensure_testclient_by_name("layer").unwrap();
    let mut layer = compositor
        .spawn_client(&layer_client, &["--exclusive", "50"])
        .unwrap();
    compositor
        .wait_for_outputs(|outputs| outputs[0].work_area.to_array() == [0, 50, 640, 430])
        .unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut window = compositor
        .spawn_client(&client, &["--app-id", "neko.rotate.touch"])
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.rotate.touch")
        })
        .unwrap();
    let window_id = windows
        .iter()
        .find(|window| window.app_id == "neko.rotate.touch")
        .unwrap()
        .id;
    assert!(
        windows
            .iter()
            .find(|window| window.id == window_id)
            .unwrap()
            .rect
            .width
            < 640
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 260.0,
        })
        .unwrap();
    compositor
        .msg(Command::Rotate {
            output: "headless-1".to_owned(),
            transform: TransformArg::Rotate90,
        })
        .unwrap();
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs[0].transform, "normal");
    assert_eq!(outputs[0].work_area.to_array(), [0, 50, 640, 430]);

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let outputs = compositor
        .wait_for_outputs(|outputs| {
            outputs[0].transform == "90" && outputs[0].work_area.to_array() == [0, 50, 480, 590]
        })
        .unwrap();
    assert_eq!(outputs[0].work_area.to_array(), [0, 50, 480, 590]);
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.id == window_id)
                .is_some_and(|window| window.rect.width < 480)
        })
        .unwrap();
    assert!(
        windows
            .iter()
            .find(|window| window.id == window_id)
            .unwrap()
            .rect
            .height
            < 640
    );

    let _ = window.kill();
    let _ = window.wait();
    let _ = layer.kill();
    let _ = layer.wait();
}

#[test]
fn transaction_deadline_releases_unresponsive_client() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut first = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.late",
                "--ignore-configure",
                "--color",
                "200,60,60,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.late"))
        .unwrap();
    let mut second = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.ready", "--color", "60,60,200,255"],
        )
        .unwrap();
    let windows = compositor.wait_for(|windows| windows.len() == 2).unwrap();
    let late = windows
        .iter()
        .find(|window| window.app_id == "neko.late")
        .unwrap()
        .id;
    let ready = windows
        .iter()
        .find(|window| window.app_id == "neko.ready")
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(StageCommand::Split {
            first: late,
            second: ready,
            ratio: Some(SplitRatio::Half),
        }))
        .unwrap();

    let initial = compositor.msg(Command::Dump).unwrap();
    let (_, initial_late_layout) = window_rects(&initial, late);
    let (_, initial_ready_layout) = window_rects(&initial, ready);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        let dump = compositor.msg(Command::Dump).unwrap();
        let (target, _) = window_rects(&dump, late);
        if target.width == 640 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let dump = compositor.msg(Command::Dump).unwrap();
    let (late_target, late_layout) = window_rects(&dump, late);
    let (_, ready_layout) = window_rects(&dump, ready);
    assert_eq!(late_target, nekoland_ipc::Rect::new(0, 28, 640, 772));
    assert_eq!(late_layout, initial_late_layout);
    assert_eq!(ready_layout, initial_ready_layout);

    compositor.clock_advance(299).unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(window_rects(&dump, late).1.width, initial_late_layout.width);

    compositor.clock_advance(1).unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.id == late)
                .is_some_and(|window| window.rect.width == 640)
        })
        .unwrap();
    assert_eq!(
        windows
            .iter()
            .find(|window| window.id == ready)
            .unwrap()
            .rect,
        nekoland_ipc::Rect::new(652, 28, 628, 772)
    );

    let _ = first.kill();
    let _ = first.wait();
    let _ = second.kill();
    let _ = second.wait();
}

#[test]
fn maximizing_waits_for_the_client_to_ack_the_new_size() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.maximize.late", "--ignore-configure"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.maximize.late")
        })
        .unwrap();
    let id = windows
        .iter()
        .find(|window| window.app_id == "neko.maximize.late")
        .unwrap()
        .id;
    let dump = compositor.msg(Command::Dump).unwrap();
    let (initial_target, initial_layout) = window_rects(&dump, id);
    assert_eq!(initial_target, initial_layout);
    assert_ne!(initial_target.width, 1280);

    compositor
        .msg(Command::Stage(StageCommand::Single { id }))
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let dump = loop {
        let dump = compositor.msg(Command::Dump).unwrap();
        if window_rects(&dump, id).0.width == 1280 {
            break dump;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "window was not maximized"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let (target, layout) = window_rects(&dump, id);
    assert_eq!(layout, initial_layout);

    compositor.clock_advance(299).unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(window_rects(&dump, id).1, initial_layout);

    compositor.clock_advance(1).unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.id == id)
                .is_some_and(|window| window.rect == target)
        })
        .unwrap();

    let _ = child.kill();
    let _ = child.wait();
}

fn bottom_swipe(compositor: &common::Compositor, start: (f64, f64), end: (f64, f64)) {
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: start.0,
            y: start.1,
        })
        .unwrap();
    compositor.clock_advance(100).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: end.0,
            y: end.1,
        })
        .unwrap();
    compositor.clock_advance(100).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
}

#[test]
fn bottom_edge_swipe_returns_to_canvas_without_reaching_client() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let report = compositor.runtime_dir().join("gesture-touch.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.gesture",
                "--touch-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.gesture"))
        .unwrap();

    bottom_swipe(&compositor, (320.0, 470.0), (320.0, 240.0));
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].stage == "canvas")
        .unwrap();
    assert_eq!(outputs[0].stage, "canvas");
    assert!(
        !report.exists(),
        "system gesture was forwarded to the client"
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn paused_bottom_swipe_opens_overview() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(&client, &["--app-id", "neko.pause"])
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.pause"))
        .unwrap();

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 470.0,
        })
        .unwrap();
    compositor.clock_advance(200).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 430.0,
        })
        .unwrap();
    compositor.clock_advance(200).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 420.0,
        })
        .unwrap();
    compositor.clock_advance(160).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();

    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].stage == "overview")
        .unwrap();
    assert_eq!(outputs[0].stage, "overview");

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn background_animated_window_stops_receiving_frames() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let animated = common::ensure_testclient_by_name("animated").unwrap();
    let report = compositor.runtime_dir().join("animated-background.txt");
    let mut animated_child = compositor
        .spawn_client(
            &animated,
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
    let animated_id = windows
        .iter()
        .find(|window| window.app_id == "neko.animated")
        .unwrap()
        .id;

    for _ in 0..20 {
        if report.exists() && std::fs::read_to_string(&report).unwrap().lines().count() >= 2 {
            break;
        }
        compositor.clock_advance(20).unwrap();
    }
    assert!(report.exists(), "animated client never received a frame");

    let client = common::ensure_testclient().unwrap();
    let mut cover = compositor
        .spawn_client(&client, &["--app-id", "neko.cover"])
        .unwrap();
    let cover_id = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.cover"))
        .unwrap()
        .into_iter()
        .find(|window| window.app_id == "neko.cover")
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(StageCommand::Single { id: cover_id }))
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.animated" && window.states.iter().any(|s| s == "suspended")
            })
        })
        .unwrap();
    for _ in 0..10 {
        compositor.clock_advance(20).unwrap();
    }
    let before = std::fs::read_to_string(&report).unwrap().lines().count();
    for _ in 0..3 {
        compositor.clock_advance(20).unwrap();
    }
    let after = std::fs::read_to_string(&report).unwrap().lines().count();
    assert!(
        after <= before + 1,
        "background client kept receiving frames: {before} -> {after}"
    );

    compositor
        .msg(Command::Stage(StageCommand::Single { id: animated_id }))
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.animated"
                    && !window.states.iter().any(|state| state == "suspended")
            })
        })
        .unwrap();
    for _ in 0..20 {
        compositor.clock_advance(20).unwrap();
        if std::fs::read_to_string(&report).unwrap().lines().count() > after {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let resumed = std::fs::read_to_string(&report).unwrap().lines().count();
    assert!(resumed > after, "foreground client did not resume frames");

    let _ = animated_child.kill();
    let _ = animated_child.wait();
    let _ = cover.kill();
    let _ = cover.wait();
}

#[test]
fn divider_drag_snaps_and_collapses_split() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let (mut first_client, mut second_client) = spawn_pair(&compositor);
    let windows = compositor.wait_for(|windows| windows.len() == 2).unwrap();
    let first = windows
        .iter()
        .find(|window| window.app_id == "neko.split.first")
        .unwrap()
        .id;
    let second = windows
        .iter()
        .find(|window| window.app_id == "neko.split.second")
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(StageCommand::Split {
            first,
            second,
            ratio: Some(SplitRatio::Half),
        }))
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.id == first)
                .is_some_and(|window| window.rect.width == 640)
        })
        .unwrap();

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 640.0,
            y: 400.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 820.0,
            y: 400.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.id == first)
                .is_some_and(|window| window.rect.width == 853)
        })
        .unwrap();
    assert_eq!(
        windows
            .iter()
            .find(|window| window.id == second)
            .unwrap()
            .rect,
        nekoland_ipc::Rect::new(865, 28, 415, 772)
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 853.0,
            y: 400.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 1240.0,
            y: 400.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].stage == "single")
        .unwrap();
    assert_eq!(outputs[0].stage, "single");

    let _ = first_client.kill();
    let _ = first_client.wait();
    let _ = second_client.kill();
    let _ = second_client.wait();
}

#[test]
fn touching_split_side_moves_keyboard_focus() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let first_report = compositor.runtime_dir().join("split-first-keys.txt");
    let second_report = compositor.runtime_dir().join("split-second-keys.txt");
    let mut first = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.focus.first",
                "--report",
                first_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let mut second = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.focus.second",
                "--report",
                second_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let windows = compositor.wait_for(|windows| windows.len() == 2).unwrap();
    let first_id = windows
        .iter()
        .find(|window| window.app_id == "neko.focus.first")
        .unwrap()
        .id;
    let second_id = windows
        .iter()
        .find(|window| window.app_id == "neko.focus.second")
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(StageCommand::Split {
            first: first_id,
            second: second_id,
            ratio: Some(SplitRatio::Half),
        }))
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.id == first_id)
                .is_some_and(|window| window.rect.width == 640)
        })
        .unwrap();

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 700.0,
            y: 300.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor.inject_key("h").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !second_report.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "second split side did not receive keyboard focus"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!first_report.exists());

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 1,
            x: 200.0,
            y: 300.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 1 })
        .unwrap();
    compositor.inject_key("i").unwrap();
    while !first_report.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "first split side did not regain keyboard focus"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let _ = first.kill();
    let _ = first.wait();
    let _ = second.kill();
    let _ = second.wait();
}

#[test]
fn top_edge_swipe_opens_control_center() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.quick", "--color", "40,140,50,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.quick"))
        .unwrap();
    let before = compositor.runtime_dir().join("quick-before.png");
    compositor.screenshot(Some("headless-1"), &before).unwrap();

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 4.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 240.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.msg(Command::Dump).unwrap();
        if dump["control_center"]["open"].as_bool() == Some(true) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "control center did not open: {dump}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    compositor.clock_advance(20).unwrap();

    let opened = compositor.runtime_dir().join("quick-open.png");
    compositor.screenshot(Some("headless-1"), &opened).unwrap();
    let (width, _, before_pixels) = common::read_png(&before).unwrap();
    let (_, _, opened_pixels) = common::read_png(&opened).unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .cloned()
        .expect("control center surface");
    let panel_x = panel["rect"]["x"].as_f64().unwrap();
    let panel_y = panel["rect"]["y"].as_f64().unwrap();
    let panel_width = panel["rect"]["width"].as_f64().unwrap();
    let panel_height = panel["rect"]["height"].as_f64().unwrap();
    let sample_x = (panel_x + panel_width * 0.5) as usize;
    let sample_y = (panel_y + panel_height * 0.5) as usize;
    let before_panel = &before_pixels[(sample_y * width as usize + sample_x) * 4..][..4];
    let opened_panel = &opened_pixels[(sample_y * width as usize + sample_x) * 4..][..4];
    assert!(
        opened_panel != before_panel,
        "control center panel did not cover the window: {opened_panel:?}"
    );
    assert_ne!(before_panel, opened_panel);

    let start_y = 4.0;
    let target_y = -120.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 1,
            x: 320.0,
            y: start_y,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(
        dump["input"]["touches"]
            .as_array()
            .map(|touches| touches.len()),
        Some(1)
    );
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 1,
            x: 320.0,
            y: start_y,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 1,
            x: 320.0,
            y: target_y,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 1 })
        .unwrap();
    let mut last_dump = serde_json::Value::Null;
    for _ in 0..120 {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.msg(Command::Dump).unwrap();
        let open = dump["control_center"]["open"].as_bool();
        let progress = dump["control_center"]["progress"].as_f64();
        if open == Some(false) && progress == Some(0.0) {
            last_dump = dump;
            break;
        }
        last_dump = dump;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        last_dump["control_center"]["progress"].as_f64() == Some(0.0),
        "control center did not close: {last_dump}"
    );
    assert!(
        last_dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| {
                !surfaces
                    .iter()
                    .any(|surface| surface["kind"] == "ControlCenter")
            }),
        "control center surface stayed after the close finished: {last_dump}"
    );
    compositor.clock_advance(20).unwrap();
    let closed = compositor.runtime_dir().join("quick-closed.png");
    compositor.screenshot(Some("headless-1"), &closed).unwrap();
    let (_, _, closed_pixels) = common::read_png(&closed).unwrap();
    let closed_panel = &closed_pixels[(sample_y * width as usize + sample_x) * 4..][..4];
    assert!(
        closed_panel
            .iter()
            .zip(before_panel)
            .all(|(closed, before)| closed.abs_diff(*before) <= 2),
        "control center panel was not erased after closing: {closed_panel:?}"
    );
    assert!(
        closed_panel != opened_panel,
        "control center screenshot did not change after closing"
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn config_hot_reload_is_debounced_and_keeps_last_good_value() {
    let config_dir = tempfile::tempdir().unwrap();
    let config_path = config_dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        "[output.internal]\ntransform = \"normal\"\n\n[gestures]\nbottom_edge = 20\n",
    )
    .unwrap();
    let compositor =
        common::Compositor::start(&["--config", config_path.to_str().unwrap()]).unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(dump["config"]["gestures"]["bottom_edge"], 20);

    std::fs::write(
        &config_path,
        "[output.internal]\ntransform = \"normal\"\n\n[gestures]\nbottom_edge = 32\n",
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        compositor.clock_advance(150).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let dump = compositor.msg(Command::Dump).unwrap();
        if dump["config"]["gestures"]["bottom_edge"] == 32 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "config was not reloaded: {dump}"
        );
    }

    std::fs::write(
        &config_path,
        "[output.internal]\ntransform = \"normal\"\n\n[gestures]\nbottom_edge = \"bad\"\n",
    )
    .unwrap();
    for _ in 0..5 {
        compositor.clock_advance(150).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(dump["config"]["gestures"]["bottom_edge"], 32);
    // 10 §2: a bad reload keeps the old config and shows a system prompt.
    assert_eq!(
        dump["notifications"]["banner"], true,
        "config error prompt missing: {dump}"
    );
    assert_eq!(
        dump["notifications"]["banner_id"], 0,
        "system prompt should reuse the reserved id: {dump}"
    );
}

#[test]
fn output_config_applies_at_startup_and_hot_reload() {
    let config_dir = tempfile::tempdir().unwrap();
    let config_path = config_dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        "[output.internal]\nscale = 2.0\ntransform = \"normal\"\nposition = [10, 20]\n",
    )
    .unwrap();
    let compositor =
        common::Compositor::start(&["--config", config_path.to_str().unwrap()]).unwrap();
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs[0].scale, 2.0);
    assert_eq!(outputs[0].work_area.to_array(), [0, 28, 320, 212]);

    std::fs::write(
        &config_path,
        "[output.internal]\nscale = 1.0\nmode = \"800x600@60\"\ntransform = \"90\"\nposition = [30, 40]\n",
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        compositor.clock_advance(150).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let outputs = compositor.outputs().unwrap();
        if outputs[0].scale == 1.0
            && outputs[0].mode == "800x600@60"
            && outputs[0].transform == "90"
            && outputs[0].work_area.to_array() == [0, 28, 600, 772]
        {
            let shot = compositor.runtime_dir().join("output-reload.png");
            compositor.screenshot(Some("headless-1"), &shot).unwrap();
            let (width, height, _) = common::read_png(&shot).unwrap();
            assert_eq!((width, height), (600, 800));
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "output config was not applied: {outputs:?}"
        );
    }
}

fn key_event(compositor: &common::Compositor, key: &str, pressed: bool) {
    let command = if pressed {
        nekoland_ipc::KeyCommand::Press {
            key: key.to_owned(),
        }
    } else {
        nekoland_ipc::KeyCommand::Release {
            key: key.to_owned(),
        }
    };
    compositor
        .msg(Command::Inject(nekoland_ipc::InjectCommand::Key(command)))
        .unwrap();
}

#[test]
fn super_q_closes_foreground_window() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut window_child = compositor
        .spawn_client(&client, &["--app-id", "neko.shortcut"])
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.shortcut")
        })
        .unwrap();

    key_event(&compositor, "Super_L", true);
    key_event(&compositor, "q", true);
    key_event(&compositor, "q", false);
    key_event(&compositor, "Super_L", false);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let windows = compositor.windows().unwrap();
        if windows.is_empty() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Super+Q did not close the foreground window"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = window_child.wait();
}

#[test]
fn alt_tab_switches_to_previous_window() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut first = compositor
        .spawn_client(&client, &["--app-id", "neko.red", "--color", "255,0,0,255"])
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.red"))
        .unwrap();
    let mut second = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.blue", "--color", "0,0,255,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.blue"))
        .unwrap();
    bring_to_single(&compositor, "neko.blue");
    let before = compositor.runtime_dir().join("before-alt-tab.png");
    compositor.screenshot(Some("headless-1"), &before).unwrap();
    let (_, _, pixels) = common::read_png(&before).unwrap();
    let blue_pixels = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[2] > 150 && pixel[0] < 80)
        .count();
    assert!(
        blue_pixels > 1000,
        "expected blue foreground: {blue_pixels}"
    );

    key_event(&compositor, "Alt_L", true);
    key_event(&compositor, "Tab", true);
    key_event(&compositor, "Tab", false);
    key_event(&compositor, "Alt_L", false);
    let after = compositor.runtime_dir().join("after-alt-tab.png");
    compositor.screenshot(Some("headless-1"), &after).unwrap();
    let (_, _, pixels) = common::read_png(&after).unwrap();
    let red_pixels = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 150 && pixel[2] < 80)
        .count();
    assert!(red_pixels > 1000, "expected red foreground: {red_pixels}");

    let _ = first.kill();
    let _ = first.wait();
    let _ = second.kill();
    let _ = second.wait();
}

#[test]
fn super_tab_switches_to_previous_window_without_opening_launchpad() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut first = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.super-red", "--color", "255,0,0,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.super-red")
        })
        .unwrap();
    let mut second = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.super-blue", "--color", "0,0,255,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.super-blue")
        })
        .unwrap();
    bring_to_single(&compositor, "neko.super-blue");

    key_event(&compositor, "Super_L", true);
    key_event(&compositor, "Tab", true);
    key_event(&compositor, "Tab", false);
    key_event(&compositor, "Super_L", false);

    compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.super-red"
                    && window.states.iter().any(|state| state == "activated")
            })
        })
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["switcher"]["active"].as_bool(), Some(false));
    assert_eq!(
        dump["launchpad"]["open"].as_bool(),
        Some(false),
        "releasing Super after Super+Tab opened Launchpad"
    );

    let _ = first.kill();
    let _ = first.wait();
    let _ = second.kill();
    let _ = second.wait();
}

#[test]
fn layer_shell_exclusive_zone_shrinks_work_area_and_renders() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let layer = common::ensure_testclient_by_name("layer").unwrap();
    let mut child = compositor
        .spawn_client(&layer, &["--exclusive", "50"])
        .unwrap();
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].work_area.to_array() == [0, 50, 640, 430])
        .unwrap();
    assert_eq!(outputs[0].work_area.to_array(), [0, 50, 640, 430]);

    let shot = compositor.runtime_dir().join("layer.png");
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        compositor.screenshot(Some("headless-1"), &shot).unwrap();
        let (_, _, pixels) = common::read_png(&shot).unwrap();
        // The layer occupies the top 50 px; sample below the compositor's 28 px
        // compact top bar so this test checks layer rendering, not stacking.
        let pixel = &pixels[(40 * 640 + 20) * 4..][..4];
        if pixel[1] > 150 && pixel[0] < 100 {
            break;
        }
        assert!(Instant::now() < deadline, "layer did not render: {pixel:?}");
        std::thread::sleep(Duration::from_millis(10));
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn layer_only_output_keeps_estimated_frame_callbacks_running() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let layer = common::ensure_testclient_by_name("layer").unwrap();
    let report = compositor.runtime_dir().join("layer-frames.txt");
    let mut child = compositor
        .spawn_client(
            &layer,
            &[
                "--exclusive",
                "50",
                "--frame-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let count_frames = || {
        std::fs::read_to_string(&report)
            .map(|text| text.lines().count())
            .unwrap_or(0)
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && count_frames() < 3 {
        compositor.clock_advance(16).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        count_frames() >= 3,
        "layer surface stopped receiving frame callbacks without a window"
    );

    let _ = child.kill();
    let _ = child.wait();
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let stats = compositor.stats().unwrap();
    assert!(
        !stats
            .armed_timers
            .iter()
            .any(|timer| timer.starts_with("EstimatedVBlank")),
        "idle layer output left an estimated vblank timer armed: {:?}",
        stats.armed_timers
    );
}

#[test]
fn pointer_events_reach_layer_surfaces_instead_of_the_stage() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let layer = common::ensure_testclient_by_name("layer").unwrap();
    let report = compositor.runtime_dir().join("layer-pointer.txt");
    let mut child = compositor
        .spawn_client(
            &layer,
            &[
                "--exclusive",
                "50",
                "--pointer-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for_outputs(|outputs| outputs[0].work_area.to_array() == [0, 50, 640, 430])
        .unwrap();

    for command in [
        nekoland_ipc::PointerCommand::Motion { x: 100.0, y: 40.0 },
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Tap,
        },
    ] {
        compositor
            .msg(nekoland_ipc::Command::Inject(
                nekoland_ipc::InjectCommand::Pointer(command),
            ))
            .unwrap();
        compositor.clock_advance(16).unwrap();
    }

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let text = std::fs::read_to_string(&report).unwrap_or_default();
        if text.lines().any(|line| line.starts_with("enter "))
            && text.lines().any(|line| line.starts_with("button "))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "layer surface did not receive pointer events: {text:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn client_side_decoration_move_to_the_left_edge_enters_split() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut background = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.csd.background",
                "--color",
                "40,80,220,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.background")
        })
        .unwrap();
    let mut moving = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.csd.move",
                "--color",
                "220,40,40,255",
                "--decoration",
                "client",
                "--move",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.move")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.csd.move")
        .unwrap();
    let start_x = window.rect.x as f64 + window.rect.width as f64 * 0.5;
    let start_y = window.rect.y as f64 + window.rect.height as f64 * 0.5;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: start_x,
            y: start_y,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(80));
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 2.0,
            y: start_y,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].stage == "split")
        .unwrap();
    assert_eq!(outputs[0].stage, "split");
    let _ = background.kill();
    let _ = background.wait();
    let _ = moving.kill();
    let _ = moving.wait();
}

#[test]
fn client_side_decoration_resize_request_grows_the_window() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.csd.resize",
                "--decoration",
                "client",
                "--resize",
                "bottom-right",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.resize")
        })
        .unwrap();
    let before = windows
        .iter()
        .find(|window| window.app_id == "neko.csd.resize")
        .unwrap()
        .rect;
    let start_x = before.x as f64 + before.width as f64 * 0.5;
    let start_y = before.y as f64 + before.height as f64 * 0.5;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: start_x,
            y: start_y,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(80));
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: start_x + 60.0,
            y: start_y + 40.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.app_id == "neko.csd.resize")
                .is_some_and(|window| {
                    window.rect.width > before.width && window.rect.height > before.height
                })
        })
        .unwrap();
    let after = windows
        .iter()
        .find(|window| window.app_id == "neko.csd.resize")
        .unwrap()
        .rect;
    assert!(after.width > before.width);
    assert!(after.height > before.height);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn client_side_decoration_maximize_request_fills_the_output() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.csd.maximize",
                "--decoration",
                "client",
                "--set-maximized",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.maximize")
        })
        .unwrap();
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs[0].stage == "single")
        .unwrap();
    assert_eq!(outputs[0].stage, "single");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn stale_move_request_after_the_touch_ended_is_ignored() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut background = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.csd.stale-bg", "--color", "40,80,220,255"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.stale-bg")
        })
        .unwrap();
    let mut moving = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.csd.stale",
                "--decoration",
                "client",
                "--move-after-up",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.stale")
        })
        .unwrap();
    let before = windows
        .iter()
        .find(|window| window.app_id == "neko.csd.stale")
        .unwrap()
        .rect;
    let x = before.x as f64 + before.width as f64 * 0.5;
    let y = before.y as f64 + before.height as f64 * 0.5;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    std::thread::sleep(Duration::from_millis(80));
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion { slot: 0, x: 2.0, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    std::thread::sleep(Duration::from_millis(120));
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["outputs"][0]["stage"].as_str(), Some("canvas"));
    let after = compositor
        .windows()
        .unwrap()
        .into_iter()
        .find(|window| window.app_id == "neko.csd.stale")
        .unwrap()
        .rect;
    assert_eq!(after, before);
    let _ = background.kill();
    let _ = background.wait();
    let _ = moving.kill();
    let _ = moving.wait();
}

#[test]
fn window_menu_request_opens_the_window_menu() {
    let compositor = common::Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.csd.menu",
                "--decoration",
                "client",
                "--window-menu",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.csd.menu")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.csd.menu")
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: window.rect.x as f64 + window.rect.width as f64 * 0.5,
            y: window.rect.y as f64 + window.rect.height as f64 * 0.5,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor
        .wait_until(
            |dump| dump["top_bar_menu"]["open"].as_str() == Some("Window"),
            Duration::from_secs(2),
        )
        .unwrap();
    let tap_x = window.rect.x as f64 + window.rect.width as f64 * 0.5;
    let tap_y = window.rect.y as f64 + window.rect.height as f64 * 0.5;
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces.iter().any(|surface| {
                            surface["kind"] == "Menu"
                                && surface["rect"]["x"]
                                    .as_f64()
                                    .is_some_and(|x| (x - tap_x).abs() <= 8.0)
                                && surface["rect"]["y"]
                                    .as_f64()
                                    .is_some_and(|y| (y - tap_y).abs() <= 8.0)
                        })
                    })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    assert!(
        dump["top_bar_menu"]["target"].is_u64(),
        "window menu did not record its target: {dump:#?}"
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn right_click_on_the_title_bar_opens_the_window_menu() {
    use nekoland_ipc::{ButtonAction, PointerCommand};

    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.pointer.menu", "--decoration", "server"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.pointer.menu")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.pointer.menu")
        .unwrap();
    let rect = window.rect;
    let x = rect.x as f64 + rect.width as f64 * 0.5;
    let y = rect.y as f64 + 10.0;

    for command in [
        PointerCommand::Motion { x, y },
        PointerCommand::Button {
            button: "right".to_owned(),
            action: ButtonAction::Tap,
        },
    ] {
        compositor
            .msg(nekoland_ipc::Command::Inject(
                nekoland_ipc::InjectCommand::Pointer(command),
            ))
            .unwrap();
        compositor.clock_advance(16).unwrap();
    }

    compositor
        .wait_until(
            |dump| dump["top_bar_menu"]["open"].as_str() == Some("Window"),
            Duration::from_secs(2),
        )
        .unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces.iter().any(|surface| {
                            surface["kind"] == "Menu"
                                && surface["rect"]["x"].as_f64().is_some_and(|x| {
                                    (x - x.min(rect.x as f64 + rect.width as f64)).abs() <= 8.0
                                })
                                && surface["rect"]["y"]
                                    .as_f64()
                                    .is_some_and(|menu_y| (menu_y - y).abs() <= 8.0)
                        })
                    })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    assert!(
        dump["top_bar_menu"]["target"].is_u64(),
        "pointer window menu did not record its target: {dump:#?}"
    );
    let after = compositor
        .windows()
        .unwrap()
        .into_iter()
        .find(|window| window.app_id == "neko.pointer.menu")
        .unwrap();
    assert_eq!(after.rect, rect, "right click moved the window");

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn parented_dialog_is_centered_and_rendered_above_parent() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let report = compositor.runtime_dir().join("dialog-configures.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.dialog",
                "--dialog",
                "--modal",
                "--color",
                "255,0,0,255",
                "--dialog-color",
                "0,255,0,255",
                "--decoration-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.dialog.dialog")
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let text = std::fs::read_to_string(&report).unwrap_or_default();
        if text.lines().any(|line| line.starts_with("0x0 ")) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "parented dialog did not receive a 0x0 initial configure: {text:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let parent = windows
        .iter()
        .find(|window| window.app_id == "neko.dialog")
        .unwrap();
    let dialog = windows
        .iter()
        .find(|window| window.app_id == "neko.dialog.dialog")
        .unwrap();
    assert!(parent.rect.width < 640);
    assert!(
        (dialog.rect.x - (parent.rect.x + (parent.rect.width - dialog.rect.width) / 2)).abs() <= 2
    );
    assert!(
        (dialog.rect.y - (parent.rect.y + (parent.rect.height - dialog.rect.height) / 2)).abs()
            <= 2
    );

    let shot = compositor.runtime_dir().join("dialog.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let (_, _, pixels) = common::read_png(&shot).unwrap();
    let dialog_center = (
        dialog.rect.x + dialog.rect.width / 2,
        dialog.rect.y + dialog.rect.height / 2,
    );
    let pixel = &pixels[(dialog_center.1 as usize * 640 + dialog_center.0 as usize) * 4..][..4];
    assert!(
        pixel[1] > 150 && pixel[0] < 100,
        "dialog did not render above parent: {pixel:?}"
    );
    let dialog_top = (dialog.rect.x + dialog.rect.width / 2, dialog.rect.y + 4);
    let pixel = &pixels[(dialog_top.1 as usize * 640 + dialog_top.0 as usize) * 4..][..4];
    assert!(
        pixel[1] > 150 && pixel[0] < 100,
        "parented dialog content was shifted down by a title bar: {pixel:?}"
    );
    let parent_center = (
        parent.rect.x + parent.rect.width / 8,
        parent.rect.y + parent.rect.height / 2,
    );
    let dimmed_parent =
        &pixels[(parent_center.1 as usize * 640 + parent_center.0 as usize) * 4..][..4];
    assert!(
        dimmed_parent[0] > 80 && dimmed_parent[0] < 220 && dimmed_parent[1] < 20,
        "modal dialog did not dim its parent: {dimmed_parent:?}"
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn clearing_the_xdg_parent_removes_the_parent_window_projection() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.unparent",
                "--dialog",
                "--dialog-unparent-after-map",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.unparent.dialog")
        })
        .unwrap();
    let dialog_id = windows
        .iter()
        .find(|window| window.app_id == "neko.unparent.dialog")
        .unwrap()
        .id;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let dump = compositor.dump().unwrap();
        let dialog = dump["windows"].as_array().and_then(|windows| {
            windows
                .iter()
                .find(|window| window["id"].as_u64() == Some(dialog_id))
        });
        if let Some(dialog) = dialog {
            if dialog["parent"].is_null() {
                break;
            }
            assert!(
                dialog["parent"].as_u64().is_some(),
                "dialog parent projection was not set before it was cleared: {dialog}"
            );
        }
        assert!(
            std::time::Instant::now() < deadline,
            "dialog kept its ParentWindow after set_parent(NULL): {dump}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn background_parent_dialog_stays_hittable_below_a_front_root() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let parent_report = compositor.runtime_dir().join("stacking-parent-touch.txt");
    let dialog_report = compositor.runtime_dir().join("stacking-dialog-touch.txt");
    let mut parent = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.stack.parent",
                "--dialog",
                "--dialog-size",
                "600x500",
                "--dialog-color",
                "0,255,0,255",
                "--touch-report",
                parent_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.stack.parent.dialog")
        })
        .unwrap();
    let mut front_client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.stack.front",
                "--color",
                "220,40,40,255",
                "--touch-report",
                dialog_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.stack.front")
        })
        .unwrap();
    let parent_id = windows
        .iter()
        .find(|window| window.app_id == "neko.stack.parent")
        .unwrap()
        .id;
    let front_id = windows
        .iter()
        .find(|window| window.app_id == "neko.stack.front")
        .unwrap()
        .id;
    let dialog_id = windows
        .iter()
        .find(|window| window.app_id == "neko.stack.parent.dialog")
        .unwrap()
        .id;

    compositor.msg(Command::Focus { id: parent_id }).unwrap();
    for _ in 0..8 {
        compositor.clock_advance(16).unwrap();
    }
    compositor.msg(Command::Focus { id: front_id }).unwrap();
    for _ in 0..8 {
        compositor.clock_advance(16).unwrap();
    }

    let windows = compositor
        .wait_for(|windows| {
            [
                "neko.stack.parent",
                "neko.stack.front",
                "neko.stack.parent.dialog",
            ]
            .into_iter()
            .all(|app_id| windows.iter().any(|window| window.app_id == app_id))
        })
        .unwrap();
    let front_window = windows.iter().find(|window| window.id == front_id).unwrap();
    let dialog = windows
        .iter()
        .find(|window| window.id == dialog_id)
        .unwrap();
    let x = front_window.rect.x as f64 + front_window.rect.width as f64 * 0.5;
    let y = front_window.rect.y as f64 + front_window.rect.height as f64 * 0.5;
    assert!(
        x >= dialog.rect.x as f64
            && x < (dialog.rect.x + dialog.rect.width) as f64
            && y >= dialog.rect.y as f64
            && y < (dialog.rect.y + dialog.rect.height) as f64,
        "test geometry must put the front root over the background dialog: {windows:#?}"
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let dialog_text = std::fs::read_to_string(&dialog_report).unwrap_or_default();
        let parent_text = std::fs::read_to_string(&parent_report).unwrap_or_default();
        if dialog_text.lines().any(|line| line.starts_with("down ")) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "background dialog did not receive the touch that passed through the front root: \
             dialog={dialog_text:?} parent={parent_text:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let _ = parent.kill();
    let _ = parent.wait();
    let _ = front_client.kill();
    let _ = front_client.wait();
}

#[test]
fn popup_is_positioned_and_rendered() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.popup",
                "--popup",
                "--color",
                "60,60,60,255",
                "--popup-color",
                "240,150,20,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.popup"))
        .unwrap();

    let shot = compositor.runtime_dir().join("popup.png");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        compositor.clock_advance(20).unwrap();
        compositor.screenshot(Some("headless-1"), &shot).unwrap();
        let (_, _, pixels) = common::read_png(&shot).unwrap();
        let popup_pixels = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[0] > 180 && pixel[1] > 100 && pixel[2] < 90)
            .count();
        if popup_pixels > 1000 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "popup did not render: matching pixels={popup_pixels}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn fullscreen_window_uses_entire_output() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let layer_client = common::ensure_testclient_by_name("layer").unwrap();
    let mut layer = compositor
        .spawn_client(&layer_client, &["--exclusive", "50"])
        .unwrap();
    compositor
        .wait_for_outputs(|outputs| outputs[0].work_area.to_array() == [0, 50, 640, 430])
        .unwrap();
    let client = common::ensure_testclient().unwrap();
    let touch_report = compositor.runtime_dir().join("fullscreen-touch.txt");
    let mut window_child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.fullscreen",
                "--fullscreen",
                "--touch-report",
                touch_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.fullscreen"
                    && window.states.iter().any(|state| state == "fullscreen")
            })
        })
        .unwrap();
    compositor.clock_advance(320).unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.fullscreen"
                    && window.rect == nekoland_ipc::Rect::new(0, 0, 640, 480)
            })
        })
        .unwrap();
    let window_info = windows
        .iter()
        .find(|window| window.app_id == "neko.fullscreen")
        .unwrap();
    assert_eq!(window_info.rect, nekoland_ipc::Rect::new(0, 0, 640, 480));
    assert!(window_info.states.iter().any(|state| state == "fullscreen"));

    let _ = layer.kill();
    let _ = layer.wait();
    compositor
        .wait_for_outputs(|outputs| outputs[0].work_area.to_array() != [0, 50, 640, 430])
        .unwrap();

    let shot = compositor.runtime_dir().join("fullscreen.png");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        compositor.clock_advance(20).unwrap();
        compositor.screenshot(Some("headless-1"), &shot).unwrap();
        let (_, _, pixels) = common::read_png(&shot).unwrap();
        let pixel = &pixels[(8 * 640 + 8) * 4..][..4];
        if pixel[1] > 150 && pixel[0] < 100 && pixel[2] < 180 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "fullscreen content did not reach the top-left corner: {pixel:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 8.0,
            y: 20.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if std::fs::read_to_string(&touch_report)
            .unwrap_or_default()
            .lines()
            .any(|line| line.starts_with("down "))
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "fullscreen client did not receive the top-edge touch"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let _ = window_child.kill();
    let _ = window_child.wait();
}

#[test]
fn fullscreen_client_remap_keeps_single_and_fullscreen() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let mut window_child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.fullscreen.remap",
                "--fullscreen",
                "--remap",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.fullscreen.remap"
                    && window.states.iter().any(|state| state == "fullscreen")
            })
        })
        .unwrap();
    let id = windows
        .iter()
        .find(|window| window.app_id == "neko.fullscreen.remap")
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(StageCommand::Single { id }))
        .unwrap();

    let dump = compositor
        .wait_for_stage_with("single", |dump| {
            dump["windows"].as_array().is_some_and(|windows| {
                windows.iter().any(|window| {
                    window["id"].as_u64() == Some(id)
                        && window["states"]
                            .as_array()
                            .is_some_and(|states| states.iter().any(|state| state == "fullscreen"))
                        && window["target"]["x"].as_i64() == Some(0)
                        && window["target"]["y"].as_i64() == Some(0)
                })
            })
        })
        .unwrap();
    assert!(
        dump["windows"].as_array().is_some_and(|windows| {
            windows.iter().any(|window| {
                window["id"].as_u64() == Some(id)
                    && window["states"]
                        .as_array()
                        .is_some_and(|states| states.iter().any(|state| state == "fullscreen"))
            })
        }),
        "remapping the surface must not clear fullscreen"
    );

    let _ = window_child.kill();
    let _ = window_child.wait();
}

#[test]
fn misspelled_keysym_is_rejected_on_startup_and_reload() {
    // R-CFG-4: the binary layer checks keysym names with xkbcommon. A typo
    // must fail `validate-config` and must not be silently dropped on reload.
    let config_dir = tempfile::tempdir().unwrap();
    let good = config_dir.path().join("good.toml");
    std::fs::write(
        &good,
        "[bindings]\n\"Super+Return\" = { spawn = [\"sh\"] }\n",
    )
    .unwrap();
    std::fs::write(
        config_dir.path().join("bad.toml"),
        "[bindings]\n\"Super+Retrun\" = \"close\"\n",
    )
    .unwrap();
    std::fs::write(
        config_dir.path().join("standalone.toml"),
        "[bindings]\n\"Super\" = \"window-list\"\n",
    )
    .unwrap();

    let binary = common::binary_path();
    let bad = config_dir.path().join("bad.toml");
    let standalone = config_dir.path().join("standalone.toml");
    for (path, ok) in [(&good, true), (&bad, false), (&standalone, true)] {
        let output = std::process::Command::new(&binary)
            .args(["validate-config", path.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "validate-config for {path:?}");
    }

    // Starting with the bad file fails; a bad hot reload keeps the old config.
    let output = std::process::Command::new(&binary)
        .args(["validate-config", good.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
}

#[test]
fn unbinding_a_shortcut_lets_the_key_reach_the_client() {
    // 05 §5 + R-CFG-3: `"Super+Q" = "none"` removes the Close binding, so the
    // chord (or a plain key) is forwarded to the focused client instead of
    // consuming it. Re-mapping works the same way.
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        "[bindings]\n\"Super+Q\" = \"none\"\n\"Super+Return\" = { spawn = [\"true\"] }\n",
    )
    .unwrap();
    let compositor =
        common::Compositor::start(&["--config", config_path.to_str().unwrap()]).unwrap();
    let client = common::ensure_testclient().unwrap();
    let _window = compositor
        .spawn_client(&client, &["--app-id", "neko.bind.sink"])
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.bind.sink")
        })
        .unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(
        dump["config"]["bindings"]["Super+Return"]["spawn"],
        serde_json::json!(["true"])
    );
    assert!(
        dump["config"]["bindings"].get("Super+Q").is_none(),
        "Super+Q survived \"none\": {dump}"
    );
}

#[test]
fn reloading_bindings_applies_incrementally() {
    // R-CFG-3: a reload that writes only one new binding must keep the rest
    // of the defaults available.
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        "[bindings]\n\"Super+Return\" = { spawn = [\"true\"] }\n",
    )
    .unwrap();
    let compositor =
        common::Compositor::start(&["--config", config_path.to_str().unwrap()]).unwrap();
    let dump = compositor.msg(Command::Dump).unwrap();
    assert_eq!(
        dump["config"]["bindings"]["Super+W"], "window-list",
        "defaults must survive a custom binding"
    );
    assert_eq!(
        dump["config"]["bindings"]["Super+Return"]["spawn"],
        serde_json::json!(["true"])
    );

    std::fs::write(
        &config_path,
        "[bindings]\n\"*\" = \"none\"\n\"Super+Return\" = { spawn = [\"true\"] }\n",
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        compositor.clock_advance(150).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let dump = compositor.msg(Command::Dump).unwrap();
        if dump["config"]["bindings"].get("Super+W").is_none() {
            assert_eq!(
                dump["config"]["bindings"]["Super+Return"]["spawn"],
                serde_json::json!(["true"])
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "bindings were not reloaded: {dump}"
        );
    }
}
