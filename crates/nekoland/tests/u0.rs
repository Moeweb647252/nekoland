mod common;

use nekoland_ipc::TouchCommand;

fn source_files(root: &std::path::Path, out: &mut Vec<(std::path::PathBuf, String)>) {
    for entry in std::fs::read_dir(root).expect("read source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            source_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = std::fs::read_to_string(&path).expect("read source file");
            out.push((path, text));
        }
    }
}

fn function_block<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source.find(signature).expect("function signature");
    let open = start + source[start..].find('{').expect("function body");
    let mut depth = 0usize;
    for (offset, character) in source[open..].char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &source[open..open + offset + 1];
                }
            }
            _ => {}
        }
    }
    panic!("unterminated function body for {signature}");
}

#[test]
fn shell_update_is_the_only_dispatch_entry() {
    let mut sources = Vec::new();
    source_files(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let count: usize = sources
        .iter()
        .map(|(_, source)| source.matches("shell.update(").count())
        .sum();
    let dispatch = sources
        .iter()
        .filter_map(|(_, source)| {
            source
                .find("pub fn after_dispatch(")
                .map(|_| function_block(source, "pub fn after_dispatch("))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        dispatch.len(),
        1,
        "after_dispatch must have exactly one definition"
    );
    assert_eq!(
        dispatch[0].matches("shell.update(").count(),
        1,
        "after_dispatch must run the shell scheduler exactly once"
    );
    assert_eq!(
        count, 1,
        "bin must run the shell scheduler only from after_dispatch"
    );
}

#[test]
fn ui_action_messages_only_come_from_egui_output_conversion() {
    let mut sources = Vec::new();
    source_files(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let mut hits = Vec::new();
    for (path, source) in &sources {
        for line in source.lines() {
            if line.contains("UiActionMsg {") {
                hits.push((path.clone(), line.trim().to_owned()));
            }
        }
    }
    assert_eq!(
        hits.len(),
        1,
        "UiActionMsg must only be constructed by the egui output conversion: {hits:?}"
    );
    assert!(
        hits[0].0.ends_with("bridge/ui_actions.rs"),
        "UiActionMsg was constructed outside bridge/ui_actions.rs: {hits:?}"
    );

    let ui_actions = sources
        .iter()
        .find(|(path, _)| path.ends_with("bridge/ui_actions.rs"))
        .map(|(_, source)| source.as_str())
        .expect("bridge/ui_actions.rs");
    let translate = function_block(ui_actions, "fn process_pending_ui_actions(");
    assert_eq!(
        translate.matches("perform_ui_action(").count(),
        1,
        "the egui conversion must be the only caller of perform_ui_action"
    );
    let wrapper_calls: usize = sources
        .iter()
        .map(|(_, source)| {
            source
                .lines()
                .filter(|line| {
                    line.contains("perform_ui_action(") && !line.contains("fn perform_ui_action(")
                })
                .count()
        })
        .sum();
    assert_eq!(
        wrapper_calls, 1,
        "perform_ui_action may only be called by the egui output conversion"
    );

    let ipc = sources
        .iter()
        .find(|(path, _)| path.ends_with("bridge/ipc.rs"))
        .map(|(_, source)| source.as_str())
        .expect("bridge/ipc.rs");
    assert!(
        !ipc.contains("push_action("),
        "the IPC bridge must report a request instead of fabricating UiAction"
    );
}

#[test]
fn ui_pages_keep_layout_out_of_hand_computed_absolute_coordinates() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../nekoland-ui/src");
    let page_files = [
        "control_center.rs",
        "notification_center.rs",
        "banner.rs",
        "menu.rs",
        "osd.rs",
        "power_dialog.rs",
        "switcher.rs",
        "launchpad.rs",
    ];
    for name in page_files {
        let path = root.join(name);
        let source = std::fs::read_to_string(&path).expect("read UI page source");
        let production = source
            .split("#[cfg(test)]")
            .next()
            .expect("production section before tests");
        let offenders = production
            .lines()
            .enumerate()
            .filter(|line| {
                let (index, line) = *line;
                let absolute_pos2 = line.contains("Pos2::new(")
                    && !line.contains("Pos2::ZERO")
                    && !line.contains("state.width")
                    && !line.contains("state.height")
                    && !line.contains("rect.left()")
                    && !line.contains("rect.right()")
                    && !line.contains("rect.center()")
                    && !line.contains("view.width")
                    && !line.contains("view.height")
                    && !line.contains("cell.")
                    && !line.contains("icon.");
                let next_line = production.lines().nth(index + 1).unwrap_or_default();
                let absolute_from_min = line.contains("Rect::from_min_size(")
                    && !line.contains("Rect::from_min_size(Pos2::ZERO")
                    && !line.contains("ui.cursor()")
                    && !line.contains("ui.max_rect()")
                    && !line.contains("state.width")
                    && !line.contains("state.height")
                    && !line.contains("grid_top")
                    && !line.contains("dot_row")
                    && !line.contains("rect.min")
                    && !line.contains("cell.")
                    && !line.contains("rect.left()")
                    && !line.contains("rect.right()")
                    && !line.contains("rect.center()")
                    && !line.contains("cell.")
                    && !next_line.contains("state.width")
                    && !next_line.contains("state.height")
                    && !next_line.contains("grid_top")
                    && !next_line.contains("dot_row")
                    && !next_line.contains("rect.left()")
                    && !next_line.contains("rect.right()")
                    && !next_line.contains("rect.center()")
                    && !next_line.contains("cell.")
                    && !next_line.contains("ui.cursor()")
                    && !next_line.contains("ui.max_rect()");
                absolute_pos2 || absolute_from_min
            })
            .map(|(_, line)| line)
            .collect::<Vec<_>>();
        assert!(
            offenders.iter().all(|line| {
                line.contains("view.size()")
                    || line.contains("ui.cursor()")
                    || line.contains("ui.max_rect()")
                    || line.contains("Pos2::ZERO")
                    || line.contains("rect.")
            }),
            "{name} still computes page layout with absolute coordinates: {offenders:#?}"
        );
    }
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
