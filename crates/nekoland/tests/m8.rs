mod common;

use std::{path::Path, time::Duration};

use common::{Compositor, ensure_testclient_by_name};

fn write_config(path: &Path, second_enabled: bool, internal_enabled: bool) {
    std::fs::write(
        path,
        format!(
            "autostart = []\n\n\
             [output.internal]\ntransform = \"normal\"\nenabled = {internal_enabled}\n\n\
             [output.\"headless-2\"]\nenabled = {second_enabled}\n"
        ),
    )
    .unwrap();
}

/// Waits for the compositor to report exactly one active output and one
/// disabled `headless-2`.
fn wait_second_disabled(compositor: &Compositor) -> serde_json::Value {
    compositor
        .wait_until(
            |dump| {
                let outputs = dump["outputs"].as_array();
                outputs.is_some_and(|outputs| {
                    outputs
                        .iter()
                        .any(|output| output["name"] == "headless-2" && output["enabled"] == false)
                        && outputs
                            .iter()
                            .filter(|output| output["enabled"] == true)
                            .count()
                            == 1
                })
            },
            Duration::from_secs(5),
        )
        .unwrap()
}

fn wait_second_enabled(compositor: &Compositor) -> serde_json::Value {
    compositor
        .wait_until(
            |dump| {
                dump["outputs"].as_array().is_some_and(|outputs| {
                    outputs
                        .iter()
                        .any(|output| output["name"] == "headless-2" && output["enabled"] == true)
                        && outputs
                            .iter()
                            .filter(|output| output["enabled"] == true)
                            .count()
                            == 2
                })
            },
            Duration::from_secs(5),
        )
        .unwrap()
}

fn sample_window(
    compositor: &Compositor,
    output: &str,
    window: &nekoland_ipc::WindowInfo,
) -> [u8; 3] {
    let path = compositor
        .runtime_dir()
        .join(format!("disabled-{output}.png"));
    compositor.screenshot(Some(output), &path).unwrap();
    let (width, _height, pixels) = common::read_png(&path).unwrap();
    let x = (window.rect.x + window.rect.width / 2) as usize;
    let y = (window.rect.y + window.rect.height / 2) as usize;
    let offset = (y * width as usize + x) * 4;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

fn is_window_color(pixel: [u8; 3]) -> bool {
    // ct: a suspended/background window is dimmed, so accept the red family
    // rather than one exact shade.
    pixel[0] > 150 && pixel[1] < 90 && pixel[2] < 100
}

#[test]
fn disabled_outputs_migrate_windows_and_restore_on_reload() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    write_config(&config, false, true);
    let compositor = Compositor::start_with_output(
        &[
            "--config",
            config.to_str().unwrap(),
            "--output",
            "800x600@60",
        ],
        "1024x768@60",
    )
    .unwrap();
    wait_second_disabled(&compositor);

    // 06 §10: the disabled output still reports its cached spec through IPC,
    // but no window can be moved onto it.
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs.len(), 2);
    let disabled = outputs
        .iter()
        .find(|output| output.name == "headless-2")
        .expect("disabled output is still listed");
    assert!(!disabled.enabled);
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _window = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.disabled", "--color", "230,40,50,255"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.disabled")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.disabled")
        .unwrap();
    assert_eq!(window.output, "headless-1");
    let error = compositor
        .msg(nekoland_ipc::Command::MoveWindow {
            id: window.id,
            output: "headless-2".to_owned(),
        })
        .expect_err("moving to a disabled output must be refused");
    assert!(
        error.to_string().contains("no such output"),
        "moving to a disabled output must be refused: {error}"
    );

    // A reload that turns the output back on rebuilds it and allows windows.
    write_config(&config, true, true);
    compositor.msg(nekoland_ipc::Command::ReloadConfig).unwrap();
    wait_second_enabled(&compositor);
    let scene = compositor.outputs().unwrap();
    assert!(
        scene
            .iter()
            .any(|output| output.name == "headless-2" && output.enabled)
    );
    compositor
        .msg(nekoland_ipc::Command::MoveWindow {
            id: window.id,
            output: "headless-2".to_owned(),
        })
        .unwrap();
    let moved = compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.disabled"
                    && window.output == "headless-2"
                    && window.states.iter().any(|state| state == "activated")
            })
        })
        .unwrap();
    let moved = moved
        .iter()
        .find(|window| window.app_id == "neko.disabled")
        .unwrap();
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    let second_pixel = sample_window(&compositor, "headless-2", moved);
    assert!(
        is_window_color(second_pixel),
        "restored output did not render the window: {second_pixel:?}"
    );
    let first_pixel = sample_window(&compositor, "headless-1", moved);
    assert!(
        !is_window_color(first_pixel),
        "window stayed on the old output: {first_pixel:?}"
    );

    // 06 §10: disabling an output migrates its windows to the remaining one
    // in the background — they join the target MRU at the end and are not
    // raised. (A newly mapped window would be first.) The MRU tail also
    // proves the earlier explicit move put this window in front.
    write_config(&config, false, true);
    compositor.msg(nekoland_ipc::Command::ReloadConfig).unwrap();
    wait_second_disabled(&compositor);
    let migrated = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.disabled" && window.output == "headless-1")
        })
        .unwrap();
    let migrated = migrated
        .iter()
        .find(|window| window.app_id == "neko.disabled")
        .unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["outputs"].as_array().is_some_and(|outputs| {
                    outputs.iter().any(|output| {
                        output["name"] == "headless-1"
                            && output["mru"].as_array().is_some_and(|mru| {
                                mru.last().and_then(|entry| entry.as_u64()) == Some(migrated.id)
                            })
                    })
                })
            },
            Duration::from_secs(5),
        )
        .unwrap();
    let mru = dump["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|output| output["name"] == "headless-1")
        .unwrap()["mru"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        mru.last().and_then(|entry| entry.as_u64()),
        Some(migrated.id),
        "06 §10: the migrated window must sit at the MRU tail: {mru:?}"
    );
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    let pixel = sample_window(&compositor, "headless-1", migrated);
    assert!(
        is_window_color(pixel),
        "migrated window is not rendered on the remaining output: {pixel:?}"
    );
}

#[test]
fn disabling_the_last_enabled_output_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    write_config(&config, false, true);
    let compositor = Compositor::start_with_output(
        &[
            "--config",
            config.to_str().unwrap(),
            "--output",
            "800x600@60",
        ],
        "1024x768@60",
    )
    .unwrap();
    wait_second_disabled(&compositor);

    // Both outputs disabled would leave nothing to render on (06 §10).
    write_config(&config, false, false);
    compositor.msg(nekoland_ipc::Command::ReloadConfig).unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["outputs"].as_array().is_some_and(|outputs| {
                    outputs
                        .iter()
                        .any(|output| output["name"] == "headless-1" && output["enabled"] == true)
                })
            },
            Duration::from_secs(5),
        )
        .unwrap();
    let enabled: Vec<&serde_json::Value> = dump["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|output| output["enabled"] == true)
        .collect();
    assert_eq!(
        enabled.len(),
        1,
        "the last usable output must stay enabled: {dump:#?}"
    );
    assert_eq!(enabled[0]["name"], "headless-1");

    // Rendering still works after the refused reload.
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _window = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.last-output", "--color", "230,40,50,255"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.last-output")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.last-output")
        .unwrap();
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    let pixel = sample_window(&compositor, "headless-1", window);
    assert!(
        is_window_color(pixel),
        "refused disable broke rendering: {pixel:?}"
    );
}
