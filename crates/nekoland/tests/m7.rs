mod common;

use std::time::{Duration, Instant};

use common::{Compositor, ensure_testclient_by_name};

/// Waits until the toplevel decoration report has a line that carries the
/// negotiated mode (`WxH mode flags`), and returns the last such line.
fn wait_for_decoration(path: &std::path::Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(path) {
            let line = text.lines().rfind(|line| {
                let mut parts = line.split_whitespace();
                parts.next().is_some_and(|size| size.contains('x')) && parts.next().is_some()
            });
            if let Some(line) = line {
                return line.to_owned();
            }
        }
        assert!(
            Instant::now() < deadline,
            "decoration report never carried a mode: {path:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Returns the first configure line the client recorded (before mapping).
fn first_decoration_configure(path: &std::path::Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        if let Some(line) = text.lines().find(|line| {
            line.split_whitespace()
                .next()
                .is_some_and(|s| s.contains('x'))
        }) {
            return line.to_owned();
        }
        assert!(
            Instant::now() < deadline,
            "decoration report never recorded a configure: {path:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_json(
    compositor: &Compositor,
    predicate: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    compositor
        .wait_until(predicate, Duration::from_secs(5))
        .unwrap()
}

fn sample(pixels: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
    let offset = (y * width + x) * 4;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

#[test]
fn window_rules_apply_the_mode_and_size_before_mapping() {
    let runtime = tempfile::tempdir().unwrap();
    let config = runtime.path().join("config.toml");
    let maximized_report = runtime.path().join("maximized-configures.txt");
    let fullscreen_report = runtime.path().join("fullscreen-configures.txt");
    std::fs::write(
        &config,
        "autostart = []\n\n\
         [output.internal]\ntransform = \"normal\"\n\n\
         [[window_rule]]\napp_id = \"neko.rule.max\"\nmode = \"maximized\"\nsize = [500, 300]\n\n\
         [[window_rule]]\napp_id = \"neko.rule.full\"\nmode = \"fullscreen\"\n\n\
         [[window_rule]]\napp_id = \"neko.rule.float\"\nsize = [420, 260]\n",
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let maximized = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.rule.max",
                "--title",
                "Maximized rule",
                "--color",
                "40,140,200,255",
                "--decoration-report",
                maximized_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    // 06 §2: the first configure (the one before the client maps) must
    // already carry `maximized`, together with the rule size.
    let first = first_decoration_configure(&maximized_report);
    assert!(
        first
            .split_whitespace()
            .nth(2)
            .is_some_and(|flags| flags.split(',').any(|flag| flag == "maximized")),
        "the first configure did not carry maximized: {first}"
    );
    assert!(
        first
            .split_whitespace()
            .next()
            .is_some_and(|size| size != "0x0"),
        "the first configure had no size: {first}"
    );
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.rule.max")
        })
        .unwrap();
    let windows = wait_for_json(&compositor, |dump| {
        dump["windows"].as_array().is_some_and(|windows| {
            windows.iter().any(|window| {
                window["app_id"] == "neko.rule.max"
                    && window["states"]
                        .as_array()
                        .is_some_and(|states| states.iter().any(|state| state == "maximized"))
            })
        })
    });
    let window = &windows["windows"].as_array().unwrap()[0];
    assert_eq!(
        window["states"],
        serde_json::json!(["activated", "maximized"])
    );
    let outputs = wait_for_json(&compositor, |dump| {
        dump["outputs"]
            .as_array()
            .is_some_and(|outputs| outputs.iter().any(|output| output["stage"] == "single"))
    });
    assert_eq!(outputs["outputs"][0]["stage"], "single");

    let _floating = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.rule.float",
                "--title",
                "Floating rule",
                "--color",
                "200,80,40,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.rule.float")
        })
        .unwrap();
    let floating = windows
        .iter()
        .find(|window| window.app_id == "neko.rule.float")
        .unwrap();
    assert!(
        (floating.rect.width - 420).abs() <= 1,
        "rule size must drive the outer width: {floating:?}"
    );
    assert!((floating.rect.height - 260).abs() <= 1);
    let _ = maximized;

    // 06 §2: `fullscreen` also applies from the first configure.
    let _fullscreen = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.rule.full",
                "--title",
                "Fullscreen rule",
                "--color",
                "120,60,220,255",
                "--decoration-report",
                fullscreen_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let first = first_decoration_configure(&fullscreen_report);
    assert!(
        first
            .split_whitespace()
            .nth(2)
            .is_some_and(|flags| flags.split(',').any(|flag| flag == "fullscreen")),
        "the first configure did not carry fullscreen: {first}"
    );
}

#[test]
fn a_rule_can_force_client_side_decoration_and_zero_corner_radius() {
    let runtime = tempfile::tempdir().unwrap();
    let report = runtime.path().join("decoration.txt");
    let config = runtime.path().join("config.toml");
    std::fs::write(
        &config,
        "autostart = []\n\n\
         [output.internal]\ntransform = \"normal\"\n\n\
         [[window_rule]]\napp_id = \"neko.rule.client\"\ndecoration = \"client\"\ncorner_radius = 0\n",
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.rule.client",
                "--title",
                "Client decoration",
                "--decoration",
                "server",
                "--decoration-report",
                report.to_str().unwrap(),
                "--color",
                "30,180,60,255",
            ],
        )
        .unwrap();
    let decoration = wait_for_decoration(&report);
    assert!(
        decoration.contains("client"),
        "the rule must downgrade server-side requests to client: {decoration}"
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["windows"].as_array().is_some_and(|windows| {
            windows
                .iter()
                .any(|window| window["app_id"] == "neko.rule.client")
        })
    });
    assert!(
        !dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("TitleBar")))),
        "a client-decorated window must not draw a title bar"
    );
}

#[test]
fn server_decoration_still_negotiates_with_the_client_request() {
    let runtime = tempfile::tempdir().unwrap();
    let report = runtime.path().join("decoration.txt");
    let config = runtime.path().join("config.toml");
    std::fs::write(
        &config,
        "autostart = []\n\n\
         [output.internal]\ntransform = \"normal\"\n\n\
         [[window_rule]]\napp_id = \"neko.rule.server\"\ndecoration = \"server\"\ncorner_radius = 20\n",
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.rule.server",
                "--title",
                "Server decoration",
                "--decoration",
                "client",
                "--decoration-report",
                report.to_str().unwrap(),
                "--color",
                "220,200,40,255",
            ],
        )
        .unwrap();
    let decoration = wait_for_decoration(&report);
    assert!(
        decoration.contains("server"),
        "the server policy must override a client-side request: {decoration}"
    );
    compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces.iter().any(|surface| {
                            surface["kind"]
                                .as_str()
                                .is_some_and(|kind| kind.starts_with("TitleBar"))
                        })
                    })
            },
            Duration::from_secs(5),
        )
        .unwrap();
    let shot = compositor.runtime_dir().join("rule-corner-20.png");
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let artifact = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-artifacts/rule-corner-20.png");
    std::fs::copy(&shot, &artifact).unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    assert_eq!((width, height), (640, 480));
    // The window is centered; its top-left outside the 20 dp radius must
    // show the wallpaper rather than the yellow client fill.
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.rule.server")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.rule.server")
        .unwrap();
    let corner = sample(
        &pixels,
        width as usize,
        (window.rect.x + 2) as usize,
        (window.rect.y + 2) as usize,
    );
    assert!(
        !(corner[0] > 200 && corner[1] > 180 && corner[2] < 80),
        "corner pixel at {corner:?} was not rounded (window {window:?})"
    );
}
