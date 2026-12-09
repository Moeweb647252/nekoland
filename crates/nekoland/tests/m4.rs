mod common;

use std::{
    path::Path,
    time::{Duration, Instant},
};

use common::{Compositor, ensure_testclient_by_name};
use nekoland_ipc::TouchCommand;

fn wait_for_osk(compositor: &Compositor) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let dump = compositor.dump().unwrap();
        if dump["osk"]["visible"].as_bool() == Some(true) {
            return dump;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("OSK did not become visible");
}

fn wait_for_file_contains(path: &Path, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if std::fs::read_to_string(path).is_ok_and(|text| text.contains(needle)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{} never contained {needle}", path.display());
}

fn key_center(dump: &serde_json::Value, label: &str) -> (f64, f64) {
    let key = dump["osk"]["keys"]
        .as_array()
        .unwrap()
        .iter()
        .find(|key| key["label"].as_str() == Some(label))
        .unwrap_or_else(|| panic!("key {label:?} missing"));
    let rect = &key["rect"];
    (
        rect["x"].as_i64().unwrap() as f64 + rect["width"].as_i64().unwrap() as f64 / 2.0,
        rect["y"].as_i64().unwrap() as f64 + rect["height"].as_i64().unwrap() as f64 / 2.0,
    )
}

fn tap_key(compositor: &Compositor, dump: &serde_json::Value, label: &str) {
    let (x, y) = key_center(dump, label);
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
}

fn tap_key_slot(compositor: &Compositor, dump: &serde_json::Value, label: &str, slot: u32) {
    let (x, y) = key_center(dump, label);
    compositor
        .inject_touch(TouchCommand::Down { slot, x, y })
        .unwrap();
    compositor.inject_touch(TouchCommand::Up { slot }).unwrap();
}

fn widget_center(dump: &serde_json::Value, text: &str) -> (f64, f64) {
    let widget = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|widget| widget["text"].as_str() == Some(text))
        .unwrap_or_else(|| panic!("widget {text:?} missing"));
    let (origin_x, origin_y) = ui_origin(dump, widget);
    let rect = &widget["rect"];
    (
        origin_x
            + rect["x"].as_i64().unwrap() as f64
            + rect["width"].as_i64().unwrap() as f64 / 2.0,
        origin_y
            + rect["y"].as_i64().unwrap() as f64
            + rect["height"].as_i64().unwrap() as f64 / 2.0,
    )
}

fn ui_origin(dump: &serde_json::Value, node: &serde_json::Value) -> (f64, f64) {
    let layer = node["layer"].as_str().unwrap_or_default();
    let kind = if layer.starts_with("Menu(") {
        "Menu"
    } else {
        layer
    };
    dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"].as_str() == Some(kind))
        })
        .map(|surface| {
            (
                surface["rect"]["x"].as_f64().unwrap_or(0.0),
                surface["rect"]["y"].as_f64().unwrap_or(0.0),
            )
        })
        .unwrap_or((0.0, 0.0))
}

fn tap_widget(compositor: &Compositor, dump: &serde_json::Value, text: &str) {
    let (x, y) = widget_center(dump, text);
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
}

fn wait_for_widget(compositor: &Compositor, text: &str) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let dump = compositor.dump().unwrap();
        if dump["ui"].as_array().is_some_and(|widgets| {
            widgets
                .iter()
                .any(|widget| widget["text"].as_str() == Some(text))
        }) {
            return dump;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("widget {text:?} never appeared");
}

fn assert_osk_texture_fits_content(dump: &serde_json::Value) {
    let surface = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| surfaces.iter().find(|surface| surface["kind"] == "Osk"))
        .unwrap_or_else(|| panic!("OSK surface missing: {dump:#?}"));
    let pixels_w = surface["pixels"][0].as_u64().expect("OSK texture width");
    let pixels_h = surface["pixels"][1].as_u64().expect("OSK texture height");
    assert!(
        pixels_w * pixels_h <= 640 * 480 / 2,
        "floating OSK still allocates nearly the whole screen: {pixels_w}x{pixels_h}"
    );
    assert_eq!(
        surface["rect"]["width"].as_i64(),
        Some(pixels_w as i64),
        "OSK surface rectangle and texture must agree: {surface:#?}"
    );
    assert_eq!(surface["rect"]["height"].as_i64(), Some(pixels_h as i64));
}

#[test]
fn text_input_client_shows_osk_and_receives_commit_string() {
    ensure_testclient_by_name("toplevel").unwrap();
    let compositor = Compositor::start(&[]).unwrap();
    let report = compositor.runtime_dir().join("text-input.log");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.text-input",
                "--title",
                "Text Input",
                "--size",
                "320x240",
                "--text-input-report",
                &report.to_string_lossy(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.text-input")
        })
        .unwrap();
    wait_for_file_contains(&report, "enable");
    let dump = wait_for_osk(&compositor);
    assert_eq!(dump["osk"]["layout"].as_str(), Some("us"));
    assert_eq!(dump["osk"]["text_input_active"].as_bool(), Some(true));
    assert_eq!(
        dump["outputs"][0]["work_area"]["height"].as_i64(),
        Some(480 - 28)
    );

    tap_key(&compositor, &dump, "h");
    wait_for_file_contains(&report, "commit:h");
}

#[test]
fn shift_and_symbol_layer_commit_uppercase_and_symbols() {
    ensure_testclient_by_name("toplevel").unwrap();
    let compositor = Compositor::start(&[]).unwrap();
    let report = compositor.runtime_dir().join("shift.log");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.shift",
                "--title",
                "Shift",
                "--text-input",
                "--text-input-report",
                &report.to_string_lossy(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.shift"))
        .unwrap();
    wait_for_file_contains(&report, "enable");
    let dump = wait_for_osk(&compositor);

    tap_key(&compositor, &dump, "Shift");
    let dump = wait_for_widget(&compositor, "A");
    assert!(
        dump["osk"]["shift"].as_bool() == Some(true),
        "Shift did not latch: {dump:#?}"
    );
    tap_key_slot(&compositor, &dump, "A", 1);
    wait_for_file_contains(&report, "commit:A");

    let dump = compositor.dump().unwrap();
    tap_key(&compositor, &dump, "Symbols");
    let dump = wait_for_widget(&compositor, "!");
    tap_key_slot(&compositor, &dump, "!", 2);
    wait_for_file_contains(&report, "commit:!");
}

#[test]
fn osk_uses_key_events_without_text_input() {
    ensure_testclient_by_name("toplevel").unwrap();
    let compositor = Compositor::start(&[]).unwrap();
    let report = compositor.runtime_dir().join("keys.log");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.keys",
                "--title",
                "Keys",
                "--report",
                &report.to_string_lossy(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.keys"))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Show))
        .unwrap();
    let dump = wait_for_osk(&compositor);
    tap_key(&compositor, &dump, "l");
    tap_key(&compositor, &dump, "s");
    tap_key(&compositor, &dump, "回车");
    wait_for_file_contains(&report, "38");
    wait_for_file_contains(&report, "31");
    wait_for_file_contains(&report, "28");
}

#[test]
fn password_input_stays_local_and_commit_still_reaches_client() {
    ensure_testclient_by_name("toplevel").unwrap();
    let compositor = Compositor::start(&[]).unwrap();
    let report = compositor.runtime_dir().join("password.log");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.password",
                "--title",
                "Password",
                "--text-input-password",
                "--text-input-report",
                &report.to_string_lossy(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.password")
        })
        .unwrap();
    wait_for_file_contains(&report, "enable");
    let dump = wait_for_osk(&compositor);
    assert_eq!(dump["osk"]["purpose"].as_str(), Some("Password"));
    assert_eq!(dump["osk"]["sensitive"].as_bool(), Some(true));

    let (x, y) = key_center(&dump, "h");
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert!(dump["osk"]["preview"].is_null());
    compositor.clock_advance(400).unwrap();
    let dump = compositor.dump().unwrap();
    assert!(dump["osk"]["alternate"].is_null());
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    wait_for_file_contains(&report, "commit:h");
}

#[test]
fn long_press_selects_alternate_and_downward_swipe_hides() {
    ensure_testclient_by_name("toplevel").unwrap();
    let compositor = Compositor::start(&[]).unwrap();
    let report = compositor.runtime_dir().join("alternate.log");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.alternate",
                "--title",
                "Alternate",
                "--text-input",
                "--text-input-report",
                &report.to_string_lossy(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.alternate")
        })
        .unwrap();
    wait_for_file_contains(&report, "enable");
    let dump = wait_for_osk(&compositor);
    let (x, y) = key_center(&dump, "e");
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor.clock_advance(400).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let option = loop {
        let dump = compositor.dump().unwrap();
        if let Some(option) = dump["ui"].as_array().and_then(|nodes| {
            nodes
                .iter()
                .find_map(|node| (node["text"].as_str() == Some("è")).then(|| node["rect"].clone()))
        }) {
            break option;
        }
        assert!(Instant::now() < deadline, "alternate popup did not appear");
        std::thread::sleep(Duration::from_millis(10));
    };
    let (origin_x, origin_y) = ui_origin(&dump, &serde_json::json!({ "layer": "Osk" }));
    let option_x = origin_x
        + option["x"].as_i64().unwrap() as f64
        + option["width"].as_i64().unwrap() as f64 / 2.0;
    let option_y = origin_y
        + option["y"].as_i64().unwrap() as f64
        + option["height"].as_i64().unwrap() as f64 / 2.0;
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 0,
            x: option_x,
            y: option_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    wait_for_file_contains(&report, "commit:è");

    let dump = compositor.dump().unwrap();
    let (x, y) = key_center(&dump, "q");
    compositor
        .inject_touch(TouchCommand::Down { slot: 1, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x,
            y: y + 120.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let dump = compositor.dump().unwrap();
        if dump["osk"]["visible"].as_bool() == Some(false) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        compositor.dump().unwrap()["osk"]["visible"].as_bool(),
        Some(false)
    );
}

#[test]
fn backspace_repeat_emits_key_events() {
    ensure_testclient_by_name("toplevel").unwrap();
    let compositor = Compositor::start(&[]).unwrap();
    let report = compositor.runtime_dir().join("repeat.log");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.repeat",
                "--title",
                "Repeat",
                "--report",
                &report.to_string_lossy(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.repeat"))
        .unwrap();
    compositor.wait_for_stage("canvas").unwrap();
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Show))
        .unwrap();
    let dump = wait_for_osk(&compositor);
    let (x, y) = key_center(&dump, "退格");
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor.clock_advance(410).unwrap();
    compositor.clock_advance(80).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let count = std::fs::read_to_string(&report)
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == "14")
            .count();
        if count >= 3 {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!(
        "backspace was not repeated: {:?}",
        std::fs::read_to_string(&report)
    );
}

#[test]
fn osk_layout_and_sensitive_purpose_are_reported() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Show))
        .unwrap();
    let dump = wait_for_osk(&compositor);
    assert_eq!(dump["osk"]["visible"].as_bool(), Some(true));
    assert!(dump["osk"]["keys"].as_array().unwrap().len() > 20);
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Hide))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let dump = compositor.dump().unwrap();
        if dump["osk"]["visible"].as_bool() == Some(false) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("OSK did not hide");
}

#[test]
fn osk_form_switches_to_docked_us_wide_and_persists() {
    ensure_testclient_by_name("toplevel").unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let config_path = config_dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        "[output.internal]\ntransform = \"normal\"\n\n[osk]\nresize_apps = true\n",
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config_path.to_str().unwrap()]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.osk-form", "--title", "OSK Form"],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.osk-form")
        })
        .unwrap();
    let id = compositor
        .windows()
        .unwrap()
        .into_iter()
        .find(|window| window.app_id == "neko.osk-form")
        .unwrap()
        .id;
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Single { id },
        ))
        .unwrap();
    compositor.wait_for_stage("single").unwrap();
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Show))
        .unwrap();
    let dump = wait_for_osk(&compositor);
    assert_eq!(dump["osk"]["form"].as_str(), Some("Floating"));
    assert_eq!(dump["osk"]["layout"].as_str(), Some("us"));
    assert_eq!(
        dump["outputs"][0]["work_area"]["height"].as_i64(),
        Some(480 - 28)
    );
    assert_osk_texture_fits_content(&dump);

    tap_widget(&compositor, &dump, "键盘形态");
    let dump = wait_for_widget(&compositor, "停靠");
    tap_widget(&compositor, &dump, "停靠");

    let deadline = Instant::now() + Duration::from_secs(5);
    let dump = loop {
        let dump = compositor.dump().unwrap();
        if dump["osk"]["form"].as_str() == Some("Docked") {
            break dump;
        }
        assert!(Instant::now() < deadline, "OSK never switched to docked");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(dump["osk"]["layout"].as_str(), Some("us-wide"));
    compositor.clock_advance(16).unwrap();
    let shot = compositor.runtime_dir().join("osk-docked.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let artifact = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-artifacts/osk-docked.png");
    let _ = std::fs::copy(&shot, artifact);
    common::read_png(&shot).unwrap();
    let state = compositor
        .runtime_dir()
        .join(".local/state/nekoland/osk.toml");
    wait_for_file_contains(&state, "docked");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let dump = compositor.dump().unwrap();
        let height = dump["outputs"][0]["work_area"]["height"].as_i64().unwrap();
        if (200..400).contains(&height) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "docked OSK did not shrink the work area: {height}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Hide))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let dump = compositor.dump().unwrap();
        if dump["outputs"][0]["work_area"]["height"].as_i64() == Some(480 - 28) {
            break;
        }
        assert!(Instant::now() < deadline, "work area was not restored");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn split_form_draws_two_panels_and_keeps_work_area() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Osk(nekoland_ipc::OskCommand::Show))
        .unwrap();
    let dump = wait_for_osk(&compositor);
    tap_widget(&compositor, &dump, "键盘形态");
    let dump = wait_for_widget(&compositor, "分离");
    tap_widget(&compositor, &dump, "分离");
    let deadline = Instant::now() + Duration::from_secs(5);
    let dump = loop {
        let dump = compositor.dump().unwrap();
        if dump["osk"]["form"].as_str() == Some("Split") {
            break dump;
        }
        assert!(Instant::now() < deadline, "OSK never switched to split");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(dump["osk"]["layout"].as_str(), Some("us"));
    let keys = dump["osk"]["keys"].as_array().unwrap();
    let left = keys
        .iter()
        .filter(|key| key["rect"]["x"].as_i64().unwrap() < 320)
        .count();
    let right = keys
        .iter()
        .filter(|key| key["rect"]["x"].as_i64().unwrap() >= 320)
        .count();
    assert!(left > 0 && right > 0, "split halves not laid out");
    assert_eq!(
        dump["outputs"][0]["work_area"]["height"].as_i64(),
        Some(480 - 28)
    );
    let shot = compositor.runtime_dir().join("osk-split.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let artifact = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-artifacts/osk-split.png");
    let _ = std::fs::copy(&shot, artifact);
    common::read_png(&shot).unwrap();
}
