mod common;

use std::{
    io::{BufRead, BufReader},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use common::{Compositor, DbusMock, TestChild, ensure_testclient_by_name};

fn wait_for_json(
    compositor: &Compositor,
    predicate: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    compositor
        .wait_until(predicate, Duration::from_secs(5))
        .unwrap()
}

fn wait_for_ui(
    compositor: &Compositor,
    predicate: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    wait_for_json(compositor, predicate)
}

fn busctl(address: &str, args: &[&str]) -> String {
    let output = Command::new("busctl")
        .arg(format!("--address={address}"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "busctl failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn wait_for_bus_name(address: &str, name: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let output = Command::new("busctl")
            .arg(format!("--address={address}"))
            .args([
                "call",
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                "s",
                name,
            ])
            .output()
            .unwrap();
        if output.status.success() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "D-Bus name {name} did not appear: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn notify(address: &str, summary: &str, replaces: u32, actions: &str, hints: &str) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(5);
    let output = loop {
        let output = Command::new("gdbus")
            .arg("call")
            .arg(format!("--address={address}"))
            .args([
                "-d",
                "org.freedesktop.Notifications",
                "-o",
                "/org/freedesktop/Notifications",
                "-m",
                "org.freedesktop.Notifications.Notify",
                "TestApp",
            ])
            .arg(replaces.to_string())
            .args(["", summary, "Body", actions, hints, "5000"])
            .output()
            .unwrap();
        if output.status.success() {
            break output;
        }
        assert!(
            Instant::now() < deadline,
            "gdbus Notify failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    String::from_utf8_lossy(&output.stdout)
        .rsplit(|ch: char| !ch.is_ascii_digit())
        .find_map(|part| part.parse().ok())
        .unwrap_or_else(|| {
            panic!(
                "unexpected Notify reply: {}",
                String::from_utf8_lossy(&output.stdout)
            )
        })
}

#[test]
fn notifications_are_exposed_on_the_session_bus_and_expire() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_bus_name(&dbus.address, "org.freedesktop.Notifications");
    let capabilities = busctl(
        &dbus.address,
        &[
            "call",
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "GetCapabilities",
        ],
    );
    assert!(capabilities.contains("body"));
    assert!(capabilities.contains("actions"));

    let reply = busctl(
        &dbus.address,
        &[
            "call",
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "Notify",
            "susssasa{sv}i",
            "TestApp",
            "0",
            "",
            "Build complete",
            "All milestones are green",
            "0",
            "0",
            "5000",
        ],
    );
    let id: u32 = reply
        .split_whitespace()
        .last()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| panic!("unexpected Notify reply: {reply}"));
    assert!(id > 0);
    wait_for_json(&compositor, |dump| {
        dump["notifications"]["items"]
            .as_array()
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item["summary"].as_str() == Some("Build complete"))
            })
    });
    let dump = wait_for_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(true)
            && dump["notifications"]["banner_id"].as_u64() == Some(id as u64)
    });
    assert_eq!(dump["notifications"]["banner_id"].as_u64(), Some(id as u64));

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Pointer(nekoland_ipc::PointerCommand::Motion {
                x: 630.0,
                y: 60.0,
            }),
        ))
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(true)
    });
    compositor.clock_advance(5_500).unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(
        dump["notifications"]["banner_id"].as_u64(),
        Some(id as u64),
        "hovering did not pause the banner timer"
    );
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Pointer(nekoland_ipc::PointerCommand::Motion {
                x: 10.0,
                y: 300.0,
            }),
        ))
        .unwrap();
    compositor.clock_advance(5_000).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(false)
    });
}

#[test]
fn occupied_fcitx_virtual_keyboard_name_does_not_break_notifications() {
    let dbus = DbusMock::start().unwrap();
    let owner = ensure_testclient_by_name("name-owner").unwrap();
    let mut owner = TestChild {
        child: Command::new(owner)
            .env("DBUS_SESSION_BUS_ADDRESS", &dbus.address)
            .arg("org.fcitx.Fcitx5.VirtualKeyboard")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    };
    let mut ready = String::new();
    BufReader::new(owner.child.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready.trim(), "ready");

    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_bus_name(&dbus.address, "org.freedesktop.Notifications");
    let id = notify(&dbus.address, "Bus still works", 0, "[]", "{}");
    let dump = wait_for_json(&compositor, |dump| {
        dump["notifications"]["items"]
            .as_array()
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item["id"].as_u64() == Some(id as u64))
            })
    });
    assert_eq!(dump["notifications"]["banner_id"].as_u64(), Some(id as u64));
}

#[test]
fn xwayland_satellite_starts_only_after_an_x11_connection() {
    let runtime = tempfile::tempdir().unwrap();
    let report = runtime.path().join("satellite-args.txt");
    let pidfile = runtime.path().join("satellite-pid.txt");
    let launches = runtime.path().join("satellite-launches.txt");
    let satellite = runtime.path().join("fake-satellite");
    std::fs::write(
        &satellite,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--test-listenfd-support\" ]; then exit 0; fi\n\
             printf 'start\\n' >> '{}'\n\
             printf '%s\\n' \"$@\" > '{}'\n\
             printf '%s\\n' \"$$\" > '{}'\n\
             exec /bin/sleep 30\n",
            launches.display(),
            report.display(),
            pidfile.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&satellite).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&satellite, permissions).unwrap();
    let config = runtime.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[output.internal]\ntransform = \"normal\"\n\n\
             [xwayland]\nenable = true\nsatellite = \"{}\"\n",
            satellite.display()
        ),
    )
    .unwrap();
    let environment = [
        (
            "DBUS_SESSION_BUS_ADDRESS".to_owned(),
            "unix:path=/tmp/nekoland-test-no-session-bus".to_owned(),
        ),
        ("PATH".to_owned(), "/nonexistent".to_owned()),
    ];
    let compositor = Compositor::start_with_env(
        &["--config", config.to_str().unwrap()],
        "640x480@60",
        &environment,
    )
    .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["xwayland"]["display"].as_u64().is_some()
    });
    let display = dump["xwayland"]["display"].as_u64().unwrap();
    assert_eq!(dump["xwayland"]["running"].as_bool(), Some(false));
    assert!(!report.exists(), "satellite started before an X11 client");

    let socket = format!("/tmp/.X11-unix/X{display}");
    let _connection = UnixStream::connect(&socket).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !report.exists() {
        assert!(
            Instant::now() < deadline,
            "satellite was not launched after X11 connect"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_for_json(&compositor, |dump| {
        dump["xwayland"]["running"].as_bool() == Some(true)
    });
    let args = std::fs::read_to_string(&report).unwrap();
    assert!(args.starts_with(&format!(":{display}\n")));
    assert_eq!(args.lines().filter(|line| *line == "-listenfd").count(), 2);
    assert_eq!(
        std::fs::read_to_string(&launches).unwrap().lines().count(),
        1
    );

    let pid = std::fs::read_to_string(&pidfile).unwrap();
    assert!(
        Command::new("kill")
            .args(["-KILL", pid.trim()])
            .status()
            .unwrap()
            .success()
    );
    wait_for_json(&compositor, |dump| {
        dump["xwayland"]["running"].as_bool() == Some(false)
    });

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match UnixStream::connect(&socket) {
            Ok(_connection) => break,
            Err(error) => {
                assert!(
                    Instant::now() < deadline,
                    "X11 listener did not recover after satellite exit: {error}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    wait_for_json(&compositor, |dump| {
        dump["xwayland"]["running"].as_bool() == Some(true)
    });
    while std::fs::read_to_string(&launches).is_ok_and(|text| text.lines().count() < 2) {
        assert!(
            Instant::now() < deadline,
            "satellite was not relaunched after the next X11 connection"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = Path::new(&socket);
}

#[test]
fn xwayland_autostart_does_not_receive_display_before_a_client() {
    let runtime = tempfile::tempdir().unwrap();
    let report = runtime.path().join("autostart-environment.txt");
    let satellite_report = runtime.path().join("satellite-started.txt");
    let autostart = runtime.path().join("autostart.sh");
    std::fs::write(
        &autostart,
        format!(
            "#!/bin/sh\n\
             if [ \"${{DISPLAY+x}}\" = x ]; then\n\
               printf 'display=%s\\n' \"$DISPLAY\" > '{}'\n\
             else\n\
               printf 'display=unset\\n' > '{}'\n\
             fi\n",
            report.display(),
            report.display()
        ),
    )
    .unwrap();
    let satellite = runtime.path().join("fake-satellite");
    std::fs::write(
        &satellite,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--test-listenfd-support\" ]; then exit 0; fi\n\
             printf '%s\\n' \"$@\" > '{}'\n\
             exec /bin/sleep 30\n",
            satellite_report.display()
        ),
    )
    .unwrap();
    for path in [&autostart, &satellite] {
        let mut permissions = std::fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).unwrap();
    }
    let config = runtime.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[output.internal]\ntransform = \"normal\"\n\n\
             [xwayland]\nenable = true\nsatellite = \"{}\"\n\n\
             [[autostart]]\ncommand = [\"{}\"]\n",
            satellite.display(),
            autostart.display()
        ),
    )
    .unwrap();
    let environment = [
        (
            "DBUS_SESSION_BUS_ADDRESS".to_owned(),
            "unix:path=/tmp/nekoland-test-no-session-bus".to_owned(),
        ),
        ("PATH".to_owned(), "/nonexistent".to_owned()),
    ];
    let compositor = Compositor::start_with_env(
        &["--config", config.to_str().unwrap()],
        "640x480@60",
        &environment,
    )
    .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["xwayland"]["display"].as_u64().is_some()
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while !report.exists() {
        assert!(
            Instant::now() < deadline,
            "autostart did not produce an environment report"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        std::fs::read_to_string(&report).unwrap().trim(),
        "display=unset"
    );
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        !satellite_report.exists(),
        "autostart triggered XWayland before an X11 application"
    );
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["xwayland"]["running"].as_bool(), Some(false));
}

#[test]
fn ipc_spawn_receives_xwayland_display() {
    let runtime = tempfile::tempdir().unwrap();
    let report = runtime.path().join("spawn-environment.txt");
    let satellite = runtime.path().join("fake-satellite");
    let script = runtime.path().join("spawn-report.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             printf 'DISPLAY=%s\\nWAYLAND_DISPLAY=%s\\nNEKOLAND_SOCKET=%s\\n' \
             \"$DISPLAY\" \"$WAYLAND_DISPLAY\" \"$NEKOLAND_SOCKET\" > '{}.tmp'\n\
             mv '{}.tmp' '{}'\n",
            report.display(),
            report.display(),
            report.display()
        ),
    )
    .unwrap();
    std::fs::write(
        &satellite,
        "#!/bin/sh\nif [ \"$1\" = \"--test-listenfd-support\" ]; then exit 0; fi\nexit 1\n",
    )
    .unwrap();
    for path in [&script, &satellite] {
        let mut permissions = std::fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).unwrap();
    }
    let config = runtime.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "autostart = []\n\n\
             [output.internal]\ntransform = \"normal\"\n\n\
             [xwayland]\nenable = true\nsatellite = \"{}\"\n",
            satellite.display()
        ),
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["xwayland"]["display"].as_u64().is_some()
    });
    let display = dump["xwayland"]["display"].as_u64().unwrap();
    compositor
        .msg(nekoland_ipc::Command::Spawn {
            argv: vec![script.to_string_lossy().into_owned()],
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !report.exists() {
        assert!(
            Instant::now() < deadline,
            "IPC spawn did not produce an environment report"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let environment = std::fs::read_to_string(&report).unwrap();
    let expected = [
        format!("DISPLAY=:{display}"),
        format!("WAYLAND_DISPLAY={}", compositor.socket_name()),
        format!("NEKOLAND_SOCKET={}", compositor.ipc_path.display()),
    ];
    for line in expected {
        assert!(
            environment.lines().any(|value| value == line),
            "spawn environment missing {line}: {environment}"
        );
    }
}

#[test]
fn image_copy_capture_copies_the_output_into_client_shm() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("image-copy-client").unwrap();
    let report = compositor.runtime_dir().join("capture.txt");
    let mut child = compositor
        .spawn_client(&client, &["--report", report.to_str().unwrap()])
        .unwrap();
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while !std::fs::read_to_string(&report).is_ok_and(|text| text.starts_with("ready")) {
        if let Ok(Some(status)) = child.try_wait() {
            panic!(
                "capture client exited with {status}; stderr is inherited; report: {:?}",
                std::fs::read_to_string(&report)
            );
        }
        assert!(
            Instant::now() < deadline,
            "capture client did not produce a frame: {:?}",
            std::fs::read_to_string(&report)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("ready 640x480"), "{text}");
    assert!(!text.contains("failed"), "{text}");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn tablet_v2_forwards_pen_axes_and_buttons_to_clients() {
    use nekoland_ipc::TabletCommand;

    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let report = compositor.runtime_dir().join("tablet-report.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.tablet",
                "--tablet-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.tablet"))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(&report).is_ok_and(|text| text.contains("seat")) {
        assert!(Instant::now() < deadline, "tablet seat was not advertised");
        std::thread::sleep(Duration::from_millis(10));
    }

    compositor
        .inject_tablet(TabletCommand::ProximityIn { x: 300.0, y: 200.0 })
        .unwrap();
    compositor
        .inject_tablet(TabletCommand::Motion {
            x: 310.0,
            y: 230.0,
            pressure: 0.5,
            tilt_x: 20.0,
            tilt_y: -10.0,
        })
        .unwrap();
    compositor.inject_tablet(TabletCommand::TipDown).unwrap();
    compositor
        .inject_tablet(TabletCommand::Button {
            button: 331,
            pressed: true,
        })
        .unwrap();
    compositor
        .inject_tablet(TabletCommand::Button {
            button: 331,
            pressed: false,
        })
        .unwrap();
    compositor.inject_tablet(TabletCommand::TipUp).unwrap();
    compositor
        .inject_tablet(TabletCommand::ProximityOut)
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(&report).is_ok_and(|text| text.contains("proximity-out")) {
        assert!(
            Instant::now() < deadline,
            "tablet events did not arrive: {:?}",
            std::fs::read_to_string(&report)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("tablet-added"), "{text}");
    assert!(text.contains("tool-added"), "{text}");
    assert!(text.contains("proximity-in"), "{text}");
    let motions: Vec<(f64, f64)> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            (parts.next() == Some("motion")).then(|| {
                (
                    parts.next().unwrap().parse().unwrap(),
                    parts.next().unwrap().parse().unwrap(),
                )
            })
        })
        .collect();
    assert!(motions.len() >= 2, "{text}");
    assert!((motions[1].0 - motions[0].0 - 10.0).abs() < 0.5, "{text}");
    assert!((motions[1].1 - motions[0].1 - 30.0).abs() < 0.5, "{text}");
    assert!(
        text.contains("pressure 32767") || text.contains("pressure 32768"),
        "{text}"
    );
    assert!(text.contains("tilt 20.000 -10.000"), "{text}");
    assert!(text.contains("down"), "{text}");
    assert!(text.contains("up"), "{text}");
    assert!(text.contains("button 331"), "{text}");
    assert!(text.contains("frame"), "{text}");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn notifications_replace_keep_actions_and_critical_banners() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_bus_name(&dbus.address, "org.freedesktop.Notifications");
    let first = notify(
        &dbus.address,
        "First notification",
        0,
        "['default', 'Open']",
        "{}",
    );
    let replaced = notify(
        &dbus.address,
        "Replacement",
        first,
        "['default', 'Open']",
        "{}",
    );
    assert_eq!(replaced, first);
    let dump = wait_for_json(&compositor, |dump| {
        dump["notifications"]["items"]
            .as_array()
            .is_some_and(|items| {
                items.len() == 1 && items[0]["summary"].as_str() == Some("Replacement")
            })
    });
    assert_eq!(
        dump["notifications"]["items"][0]["id"].as_u64(),
        Some(first as u64)
    );
    assert_eq!(
        dump["notifications"]["items"][0]["actions"][0].as_str(),
        Some("default")
    );

    let critical = notify(
        &dbus.address,
        "Critical alert",
        0,
        "[]",
        "{'urgency': <byte 2>}",
    );
    wait_for_json(&compositor, |dump| {
        dump["notifications"]["banner_id"].as_u64() == Some(critical as u64)
    });
    compositor.clock_advance(6_000).unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(
        dump["notifications"]["banner_id"].as_u64(),
        Some(critical as u64),
        "critical notification was auto-dismissed"
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 1,
            x: 320.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 1,
            x: 320.0,
            y: 300.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 1 })
        .unwrap();
    let _dump = wait_for_ui(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
    });
    let toggle = _dump["ui"]
        .as_array()
        .and_then(|nodes| {
            nodes.iter().find(|node| {
                node["layer"].as_str() == Some("TopBar")
                    && node["action"].as_str() == Some("control-center")
            })
        })
        .cloned()
        .expect("top bar control center button");
    let toggle_rect = &toggle["rect"];
    let top_bar = _dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"].as_str() == Some("TopBar"))
        })
        .expect("top bar surface");
    let x = toggle_rect["x"].as_i64().unwrap() as f64
        + top_bar["rect"]["x"].as_i64().unwrap() as f64
        + toggle_rect["width"].as_i64().unwrap() as f64 / 2.0;
    let y = toggle_rect["y"].as_i64().unwrap() as f64
        + top_bar["rect"]["y"].as_i64().unwrap() as f64
        + toggle_rect["height"].as_i64().unwrap() as f64 / 2.0;
    compositor.clock_advance(400).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 2, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 2 })
        .unwrap();
    let dump = wait_for_ui(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
    });
    if dump["notifications"]["banner_id"].is_u64() {
        busctl(
            &dbus.address,
            &[
                "call",
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
                "CloseNotification",
                "u",
                &dump["notifications"]["banner_id"]
                    .as_u64()
                    .unwrap()
                    .to_string(),
            ],
        );
        wait_for_json(&compositor, |dump| {
            dump["notifications"]["banner_id"].is_null()
        });
    }
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 3, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 3 })
        .unwrap();
    let dump = wait_for_ui(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .any(|node| node["text"].as_str() == Some("勿扰"))
            })
    });
    let dnd = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["text"].as_str() == Some("勿扰"))
        .cloned()
        .expect("Do Not Disturb tile");
    let surface = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("ControlCenter"))
        .unwrap();
    let rect = &dnd["rect"];
    let x = surface["rect"]["x"].as_i64().unwrap() as f64
        + rect["x"].as_i64().unwrap() as f64
        + rect["width"].as_i64().unwrap() as f64 / 2.0;
    let y = surface["rect"]["y"].as_i64().unwrap() as f64
        + rect["y"].as_i64().unwrap() as f64
        + rect["height"].as_i64().unwrap() as f64 / 2.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 4, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 4 })
        .unwrap();
    wait_for_ui(&compositor, |dump| {
        dump["system"]["do_not_disturb"].as_bool() == Some(true)
    });

    let quiet = notify(&dbus.address, "Quiet", 0, "[]", "{}");
    let dump = wait_for_json(&compositor, |dump| {
        dump["notifications"]["items"]
            .as_array()
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item["id"].as_u64() == Some(quiet as u64))
            })
    });
    assert_ne!(
        dump["notifications"]["banner_id"].as_u64(),
        Some(quiet as u64)
    );

    busctl(
        &dbus.address,
        &[
            "call",
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "CloseNotification",
            "u",
            &critical.to_string(),
        ],
    );
    wait_for_json(&compositor, |dump| {
        dump["notifications"]["items"]
            .as_array()
            .is_some_and(|items| {
                !items
                    .iter()
                    .any(|item| item["id"].as_u64() == Some(critical as u64))
            })
    });
}

#[test]
fn pen_tip_on_canvas_background_acts_as_touchpad() {
    use nekoland_ipc::TabletCommand;

    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .inject_tablet(TabletCommand::ProximityIn { x: 320.0, y: 300.0 })
        .unwrap();
    compositor.inject_tablet(TabletCommand::TipDown).unwrap();
    compositor.inject_tablet(TabletCommand::TipUp).unwrap();
    compositor
        .inject_tablet(TabletCommand::ProximityOut)
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| !nodes.is_empty())
    });
    assert_eq!(dump["outputs"][0]["stage"].as_str(), Some("canvas"));
}

#[test]
fn windows_move_between_outputs_and_each_output_can_be_captured() {
    let compositor =
        Compositor::start_with_output(&["--output", "800x600@60"], "640x480@60").unwrap();
    let outputs = compositor
        .wait_for_outputs(|outputs| outputs.len() == 2)
        .unwrap();
    assert_eq!(outputs[0].name, "headless-1");
    assert_eq!(outputs[1].name, "headless-2");
    assert_eq!(outputs[1].mode, "800x600@60");

    let client = ensure_testclient_by_name("toplevel").unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &["--app-id", "neko.multi-output", "--color", "230,40,50,255"],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.multi-output")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.multi-output")
        .unwrap();
    assert_eq!(window.output, "headless-1");
    compositor
        .msg(nekoland_ipc::Command::MoveWindow {
            id: window.id,
            output: "headless-2".to_owned(),
        })
        .unwrap();
    let moved_windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.multi-output" && window.output == "headless-2")
        })
        .unwrap();
    let moved_window = moved_windows
        .iter()
        .find(|window| window.app_id == "neko.multi-output")
        .unwrap();
    let sample_x = (moved_window.rect.x + moved_window.rect.width / 2) as usize;
    let sample_y = (moved_window.rect.y + moved_window.rect.height / 2) as usize;
    let outputs = compositor
        .wait_for_outputs(|outputs| {
            outputs
                .iter()
                .any(|output| output.name == "headless-2" && output.stage == "canvas")
                && outputs
                    .iter()
                    .any(|output| output.name == "headless-1" && output.stage == "canvas")
        })
        .unwrap();
    assert_eq!(outputs.len(), 2);

    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
    }
    let first = compositor.runtime_dir().join("output-one.png");
    let second = compositor.runtime_dir().join("output-two.png");
    compositor.screenshot(Some("headless-1"), &first).unwrap();
    compositor.screenshot(Some("headless-2"), &second).unwrap();
    let (first_w, first_h, first_pixels) = common::read_png(&first).unwrap();
    let (second_w, second_h, second_pixels) = common::read_png(&second).unwrap();
    assert_eq!((first_w, first_h), (640, 480));
    assert_eq!((second_w, second_h), (800, 600));
    let sample = |pixels: &[u8], width: usize, x: usize, y: usize| {
        let offset = (y * width + x) * 4;
        [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
    };
    let moved = sample(&second_pixels, second_w as usize, sample_x, sample_y);
    assert!(
        moved[0] > 180 && moved[1] < 90 && moved[2] < 100,
        "moved window was not visible on the second output: {moved:?}"
    );
    let emptied = sample(&first_pixels, first_w as usize, sample_x, sample_y);
    assert!(
        !(emptied[0] > 180 && emptied[1] < 90 && emptied[2] < 100),
        "window remained visible on the old output: {emptied:?}"
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn ipc_launchpad_requests_are_applied_once_across_outputs() {
    let compositor =
        Compositor::start_with_output(&["--output", "800x600@60"], "640x480@60").unwrap();
    compositor
        .wait_for_outputs(|outputs| outputs.len() == 2)
        .unwrap();

    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(true)
    });

    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Toggle,
        })
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(false)
    });

    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(true)
    });
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Hide,
        })
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(false)
    });
}

#[test]
fn moving_a_parent_window_moves_its_dialog_between_outputs() {
    let compositor =
        Compositor::start_with_output(&["--output", "800x600@60"], "640x480@60").unwrap();
    compositor
        .wait_for_outputs(|outputs| outputs.len() == 2)
        .unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let mut child = compositor
        .spawn_client(&client, &["--app-id", "neko.move-tree", "--dialog"])
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.move-tree.dialog")
        })
        .unwrap();
    let parent = windows
        .iter()
        .find(|window| window.app_id == "neko.move-tree")
        .unwrap()
        .clone();
    let dialog = windows
        .iter()
        .find(|window| window.app_id == "neko.move-tree.dialog")
        .unwrap()
        .clone();
    assert_eq!(parent.output, "headless-1");
    assert_eq!(dialog.output, "headless-1");

    compositor
        .msg(nekoland_ipc::Command::MoveWindow {
            id: parent.id,
            output: "headless-2".to_owned(),
        })
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.id == parent.id && window.output == "headless-2")
        })
        .unwrap();
    let moved_parent = windows
        .iter()
        .find(|window| window.id == parent.id)
        .unwrap()
        .clone();
    let moved_dialog = windows
        .iter()
        .find(|window| window.id == dialog.id)
        .unwrap()
        .clone();
    assert_eq!(moved_dialog.output, "headless-2");
    assert!(
        moved_dialog.rect.x >= moved_parent.rect.x
            && moved_dialog.rect.y >= moved_parent.rect.y
            && moved_dialog.rect.x + moved_dialog.rect.width
                <= moved_parent.rect.x + moved_parent.rect.width
            && moved_dialog.rect.y + moved_dialog.rect.height
                <= moved_parent.rect.y + moved_parent.rect.height,
        "moved dialog must stay inside its moved parent: dialog={moved_dialog:?} parent={moved_parent:?}"
    );
    let dump = compositor.dump().unwrap();
    let dialog_dump = dump["windows"]
        .as_array()
        .and_then(|windows| {
            windows
                .iter()
                .find(|window| window["id"].as_u64() == Some(dialog.id))
        })
        .expect("dialog in dump");
    assert_eq!(
        dialog_dump["parent"].as_u64(),
        Some(parent.id),
        "dialog parent projection must survive the output move"
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn ipc_inputs_use_the_named_output() {
    let compositor =
        Compositor::start_with_output(&["--output", "800x600@60"], "640x480@60").unwrap();
    compositor
        .wait_for_outputs(|outputs| outputs.len() == 2)
        .unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let touch_report = compositor.runtime_dir().join("ipc-output-touch.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.ipc-output",
                "--touch-report",
                touch_report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.ipc-output")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.ipc-output")
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::MoveWindow {
            id: window.id,
            output: "headless-2".to_owned(),
        })
        .unwrap();
    let window = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.ipc-output" && window.output == "headless-2")
        })
        .unwrap()
        .into_iter()
        .find(|window| window.app_id == "neko.ipc-output")
        .unwrap();

    compositor
        .inject_pointer(nekoland_ipc::PointerCommand::MotionOn {
            output: Some("headless-2".to_owned()),
            x: (window.rect.x + window.rect.width / 2) as f64,
            y: (window.rect.y + window.rect.height / 2) as f64,
        })
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["input"]["pointer_output"].as_str(), Some("headless-2"));
    assert_eq!(
        dump["input"]["active_output"].as_str(),
        Some("headless-1"),
        "hover motion must not change ActiveOutput"
    );

    compositor
        .inject_pointer(nekoland_ipc::PointerCommand::SwipeBeginOn {
            output: Some("headless-2".to_owned()),
            fingers: 3,
        })
        .unwrap();
    compositor
        .inject_pointer(nekoland_ipc::PointerCommand::SwipeUpdate { dx: 20.0, dy: 0.0 })
        .unwrap();
    compositor
        .inject_pointer(nekoland_ipc::PointerCommand::SwipeEnd)
        .unwrap();
    let dump = compositor
        .wait_until(
            |dump| dump["input"]["active_output"].as_str() == Some("headless-2"),
            Duration::from_secs(2),
        )
        .unwrap();
    assert_eq!(dump["input"]["active_output"].as_str(), Some("headless-2"));

    let x = (window.rect.x + window.rect.width / 2) as f64;
    let y = (window.rect.y + window.rect.height / 2) as f64;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::DownOn {
            output: Some("headless-2".to_owned()),
            slot: 9,
            x,
            y,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::UpOn {
            output: Some("headless-2".to_owned()),
            slot: 9,
        })
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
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
            "touch sent to headless-2 never reached the client on that output"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let down = std::fs::read_to_string(&touch_report)
        .unwrap()
        .lines()
        .find(|line| line.starts_with("down "))
        .unwrap()
        .to_owned();
    let local_x: f64 = down.split_whitespace().nth(1).unwrap().parse().unwrap();
    let local_y: f64 = down.split_whitespace().nth(2).unwrap().parse().unwrap();
    assert!(
        local_x >= 0.0 && local_x <= window.rect.width as f64,
        "touch was not translated into the window on headless-2: {down}"
    );
    assert!(
        local_y >= 0.0 && local_y <= window.rect.height as f64,
        "touch was not translated into the window on headless-2: {down}"
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::DownOn {
            output: Some("headless-1".to_owned()),
            slot: 10,
            x: 4.0,
            y: 4.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::DownOn {
            output: Some("headless-2".to_owned()),
            slot: 11,
            x,
            y,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::CancelOn {
            output: Some("headless-2".to_owned()),
        })
        .unwrap();
    let dump = compositor.dump().unwrap();
    let touches = dump["input"]["touches"].as_array().unwrap();
    assert!(
        !touches
            .iter()
            .any(|touch| touch["slot"].as_u64() == Some(11)),
        "CancelOn headless-2 left its touch active: {touches:?}"
    );
    assert!(
        touches.iter().any(|touch| {
            touch["slot"].as_u64() == Some(10) && touch["output"].as_str() == Some("headless-1")
        }),
        "CancelOn headless-2 cancelled the touch on headless-1: {touches:?}"
    );
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Cancel)
        .unwrap();

    compositor
        .inject_pointer(nekoland_ipc::PointerCommand::MotionOn {
            output: Some("headless-2".to_owned()),
            x: (window.rect.x + window.rect.width / 2) as f64,
            y: (window.rect.y + window.rect.height / 2) as f64,
        })
        .unwrap();
    compositor
        .inject_tablet(nekoland_ipc::TabletCommand::ProximityIn {
            x: (window.rect.x + window.rect.width / 2) as f64,
            y: (window.rect.y + window.rect.height / 2) as f64,
        })
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["input"]["tablet_output"].as_str(), Some("headless-2"));
    compositor
        .inject_tablet(nekoland_ipc::TabletCommand::ProximityOut)
        .unwrap();

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn ipc_inputs_reject_unknown_outputs() {
    let compositor = Compositor::start(&[]).unwrap();
    assert!(
        compositor
            .inject_pointer(nekoland_ipc::PointerCommand::MotionOn {
                output: Some("missing".to_owned()),
                x: 1.0,
                y: 1.0,
            })
            .is_err()
    );
    assert!(
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::DownOn {
                output: Some("missing".to_owned()),
                slot: 0,
                x: 1.0,
                y: 1.0,
            })
            .is_err()
    );
    assert!(
        compositor
            .inject_pointer(nekoland_ipc::PointerCommand::SwipeBeginOn {
                output: Some("missing".to_owned()),
                fingers: 3,
            })
            .is_err()
    );
}
