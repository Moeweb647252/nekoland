mod common;

use nekoland_ipc::TouchCommand;

fn source_texts(root: &std::path::Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(root).expect("read source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            source_texts(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(std::fs::read_to_string(path).expect("read source file"));
        }
    }
}

#[test]
fn shell_update_is_the_only_dispatch_entry() {
    let mut sources = Vec::new();
    source_texts(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let count: usize = sources
        .iter()
        .map(|source| source.matches("shell.update(").count())
        .sum();
    assert_eq!(
        count, 1,
        "bin must run the shell scheduler only from after_dispatch"
    );
}

#[test]
fn ui_action_messages_only_come_from_egui_output_conversion() {
    let mut sources = Vec::new();
    source_texts(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let mut hits = Vec::new();
    for source in &sources {
        for line in source.lines() {
            if line.contains("UiActionMsg {") {
                hits.push(line.trim().to_owned());
            }
        }
    }
    assert_eq!(
        hits.len(),
        1,
        "UiActionMsg must only be constructed by the egui output conversion: {hits:?}"
    );
}

#[test]
fn touch_gestures_only_track_client_forwarding() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bridge/mod.rs"),
    )
    .expect("read bridge/mod.rs");
    let start = source
        .find("pub struct TouchGestures")
        .expect("TouchGestures");
    let end = source[start..]
        .find('}')
        .map(|offset| start + offset)
        .expect("end of TouchGestures");
    let fields: Vec<&str> = source[start..end]
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            (!line.is_empty()
                && !line.starts_with("pub struct")
                && !line.starts_with('#')
                && !line.starts_with("//"))
            .then_some(line)
        })
        .collect();
    assert_eq!(
        fields,
        vec!["forwarded: HashSet<TouchSlot>,"],
        "bin touch gestures must only remember which contacts were forwarded to clients"
    );
}

#[test]
fn touch_drag_moves_the_window_and_idle_stops_rendering() {
    let compositor = common::Compositor::start_with_output(&[], "640x480@60:touch").unwrap();
    let client = common::ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.u0",
                "--title",
                "U0",
                "--color",
                "70,140,90,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.u0"))
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.u0")
        .unwrap();
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }

    let before = window.rect;
    let x0 = before.x as f64 + before.width as f64 * 0.5;
    let y0 = before.y as f64 + 10.0;
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 0,
            x: x0,
            y: y0,
        })
        .unwrap();
    let mut max_layout = 0;
    for step in 0..20 {
        let x = x0 + (step as f64) * 3.0;
        let y = y0 + (step as f64) * 2.0;
        compositor
            .inject_touch(TouchCommand::Motion { slot: 0, x, y })
            .unwrap();
        compositor.clock_advance(16).unwrap();
        let stats = compositor.stats().unwrap();
        max_layout = max_layout.max(stats.layout_updates);
    }
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let after = compositor
        .windows()
        .unwrap()
        .into_iter()
        .find(|window| window.app_id == "neko.u0")
        .unwrap()
        .rect;
    assert!(
        after.x > before.x + 20 && after.y > before.y + 10,
        "touch drag did not move the window: {before:?} -> {after:?}"
    );
    assert!(
        max_layout <= 1,
        "layout_updates was {max_layout}; one input batch must lay out at most once"
    );

    let rendered = |stats: &nekoland_ipc::Stats| {
        stats
            .frames
            .values()
            .map(|frame| frame.rendered)
            .sum::<u64>()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut last = rendered(&compositor.stats().unwrap());
    let mut stable = 0;
    loop {
        compositor.clock_advance(16).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let current = rendered(&compositor.stats().unwrap());
        if current == last {
            stable += 1;
        } else {
            stable = 0;
            last = current;
        }
        if stable >= 5 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "rendering did not settle after the drag"
        );
    }
    for _ in 0..10 {
        compositor.clock_advance(16).unwrap();
    }
    assert_eq!(
        rendered(&compositor.stats().unwrap()),
        last,
        "an idle compositor kept rendering after the drag"
    );
}
