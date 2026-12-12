mod common;

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use common::{Compositor, DbusMock, ensure_testclient_by_name};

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

fn notify(address: &str, summary: &str, body: &str, actions: &str, urgency: u8) -> u32 {
    let _ = urgency;
    let reply = busctl(
        address,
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
            summary,
            body,
            if actions.is_empty() { "0" } else { actions },
            "0",
            "5000",
        ],
    );
    reply
        .split_whitespace()
        .last()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| panic!("unexpected Notify reply: {reply}"))
}

fn wait_for_json(
    compositor: &Compositor,
    predicate: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = None;
    while Instant::now() < deadline {
        let dump = compositor.dump().unwrap();
        if predicate(&dump) {
            return dump;
        }
        last = Some(dump);
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for compositor state; last dump: {last:#?}");
}

fn advance_until_json(
    compositor: &Compositor,
    predicate: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = None;
    while Instant::now() < deadline {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        if predicate(&dump) {
            return dump;
        }
        last = Some(dump);
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out advancing compositor state; last dump: {last:#?}");
}

fn control(address: &str, args: &[&str]) {
    let status = Command::new("busctl")
        .arg(format!("--address={address}"))
        .args(["call", "net.nekoland.TestControl"])
        .arg("/net/nekoland/TestControl")
        .arg("net.nekoland.TestControl")
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "busctl control call failed: {args:?}");
}

fn control_value(address: &str, args: &[&str]) -> String {
    let output = Command::new("busctl")
        .arg(format!("--address={address}"))
        .args(["call", "net.nekoland.TestControl"])
        .arg("/net/nekoland/TestControl")
        .arg("net.nekoland.TestControl")
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "busctl control call failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn tap_ui_text(
    compositor: &Compositor,
    dump: &serde_json::Value,
    needle: &str,
    slot: u32,
) -> serde_json::Value {
    let layer = dump["ui"]
        .as_array()
        .and_then(|nodes| {
            nodes.iter().find(|node| {
                node["visible"].as_bool() == Some(true)
                    && node["text"]
                        .as_str()
                        .is_some_and(|text| text.contains(needle))
            })
        })
        .map(|node| node["layer"].clone())
        .unwrap_or_else(|| panic!("UI node containing {needle:?} missing: {dump:#?}"));
    let node = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| {
            node["visible"].as_bool() == Some(true)
                && node["layer"] == layer
                && node["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(needle))
        })
        .unwrap_or_else(|| panic!("UI node containing {needle:?} missing: {dump:#?}"));
    let (origin_x, origin_y) = ui_origin(dump, node);
    let rect = &node["rect"];
    let x = origin_x
        + rect["x"].as_i64().unwrap() as f64
        + rect["width"].as_i64().unwrap() as f64 / 2.0;
    let y = origin_y
        + rect["y"].as_i64().unwrap() as f64
        + rect["height"].as_i64().unwrap() as f64 * 0.3;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    node.clone()
}

fn tap_ui_action(
    compositor: &Compositor,
    dump: &serde_json::Value,
    action: &str,
    fraction: f64,
    slot: u32,
) {
    tap_ui_action_matching(compositor, dump, action, None, fraction, slot);
}

fn tap_ui_action_matching(
    compositor: &Compositor,
    dump: &serde_json::Value,
    action: &str,
    text: Option<&str>,
    fraction: f64,
    slot: u32,
) {
    let (x, y) = ui_action_location(dump, action, text, fraction);
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot })
        .unwrap();
    compositor.clock_advance(16).unwrap();
}

fn ui_action_location(
    dump: &serde_json::Value,
    action: &str,
    text: Option<&str>,
    fraction: f64,
) -> (f64, f64) {
    let node = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| {
            node["visible"].as_bool() == Some(true)
                && node["action"]
                    .as_str()
                    .is_some_and(|candidate| candidate.contains(action))
                && text.is_none_or(|text| {
                    node["text"]
                        .as_str()
                        .is_some_and(|candidate| candidate.contains(text))
                })
        })
        .unwrap_or_else(|| panic!("UI action {action:?} with text {text:?} missing"));
    let (origin_x, origin_y) = ui_origin(dump, node);
    let rect = &node["rect"];
    let x = origin_x
        + rect["x"].as_i64().unwrap() as f64
        + rect["width"].as_i64().unwrap() as f64 * fraction;
    let y = origin_y
        + rect["y"].as_i64().unwrap() as f64
        + rect["height"].as_i64().unwrap() as f64 / 2.0;
    (x, y)
}

fn ui_origin(dump: &serde_json::Value, node: &serde_json::Value) -> (f64, f64) {
    let layer = node["layer"].as_str().unwrap_or_default();
    let kind = if layer == "ControlCenter" {
        Some("ControlCenter")
    } else if layer == "NotificationCenter" {
        Some("NotificationCenter")
    } else if layer == "PowerDialog" {
        Some("PowerDialog")
    } else if layer == "Banner" {
        Some("Banner")
    } else if layer == "Launchpad" {
        Some("Launchpad")
    } else if layer == "Osd" {
        Some("Osd")
    } else if layer.starts_with("Menu(") || layer == "Menu" {
        Some("Menu")
    } else {
        None
    };
    let Some(kind) = kind else {
        return (0.0, 0.0);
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
                surface["rect"]["x"].as_f64().unwrap(),
                surface["rect"]["y"].as_f64().unwrap(),
            )
        })
        .unwrap_or_else(|| panic!("{kind} surface missing: {dump:#?}"))
}

fn key_event(compositor: &Compositor, key: &str, pressed: bool) {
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
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(command),
        ))
        .unwrap();
}

fn screenshot(compositor: &Compositor, name: &str) -> std::path::PathBuf {
    let path = compositor.runtime_dir().join(name);
    compositor.screenshot(Some("headless-1"), &path).unwrap();
    path
}

#[test]
fn control_center_touch_uses_surface_local_coordinates() {
    for output in ["640x480@60", "640x480@60:1.5"] {
        let dbus = DbusMock::start().unwrap();
        let compositor = Compositor::start_with_env(&[], output, &dbus.compositor_env()).unwrap();
        wait_for_json(&compositor, |dump| {
            dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
        });
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Down {
                slot: 0,
                x: 200.0,
                y: 2.0,
            })
            .unwrap();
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
        let dump = advance_until_json(&compositor, |dump| {
            dump["control_center"]["open"].as_bool() == Some(true)
                && dump["control_center"]["progress"]
                    .as_f64()
                    .is_some_and(|progress| progress >= 0.99)
        });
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
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 1, x, y })
            .unwrap();
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 1 })
            .unwrap();
        wait_for_json(&compositor, |dump| {
            dump["system"]["do_not_disturb"].as_bool() == Some(true)
        });
    }
}

#[test]
fn control_center_ignores_pointer_motion_without_press() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Down {
                slot: 0,
                x: 200.0,
                y: 2.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Motion {
                slot: 0,
                x: 200.0,
                y: 200.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Up { slot: 0 }),
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"] == "ControlCenter")
        })
        .expect("control center surface");
    let start = egui_paint_count(&dump, "ControlCenter").expect("control center paint count");
    let panel_rect = &panel["rect"];
    let inside_x = panel_rect["x"].as_f64().unwrap() + panel_rect["width"].as_f64().unwrap() * 0.5;
    let inside_y = panel_rect["y"].as_f64().unwrap() + panel_rect["height"].as_f64().unwrap() * 0.5;
    for step in 0..20 {
        let x = inside_x + (step % 4) as f64 * 4.0;
        let y = inside_y + (step / 4) as f64 * 4.0;
        pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
        compositor.clock_advance(16).unwrap();
    }
    let after = compositor.dump().unwrap();
    assert_eq!(
        egui_paint_count(&after, "ControlCenter"),
        Some(start),
        "pointer moves over a non-hover panel repainted egui: {after:#?}"
    );
}

#[test]
fn identical_top_bar_hover_frame_skips_the_fbo_paint() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("system"))
        })
    });
    let system = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["action"].as_str() == Some("system"))
        .unwrap();
    let rect = &system["rect"];
    let x = rect["x"].as_f64().unwrap() + rect["width"].as_f64().unwrap() / 2.0;
    let y = rect["y"].as_f64().unwrap() + rect["height"].as_f64().unwrap() / 2.0;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    // Let the hover animation settle so the next frame has the same shapes.
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let settled = compositor.dump().unwrap();
    let before = egui_paint_count(&settled, "TopBar").expect("top bar paint count");
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion { x: x + 1.0, y },
    );
    compositor.clock_advance(16).unwrap();
    let after = compositor.dump().unwrap();
    assert_eq!(
        egui_paint_count(&after, "TopBar"),
        Some(before),
        "an identical top bar frame repainted the FBO: {after:#?}"
    );
}

#[test]
fn clock_opens_notification_center_and_touch_reaches_its_controls() {
    let compositor = common::Compositor::start(&[]).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|node| node["action"] == "clock"))
    });
    tap_ui_action(&compositor, &dump, "clock", 0.5, 1);
    let dump = advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(true)
            && dump["notification_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "NotificationCenter")
                })
    });
    assert!(
        dump["ui"].as_array().is_some_and(|nodes| nodes
            .iter()
            .any(|node| node["action"] == "notification-center.dnd")),
        "notification center controls missing"
    );
    tap_ui_action(&compositor, &dump, "notification-center.dnd", 0.5, 2);
    wait_for_json(&compositor, |dump| {
        dump["system"]["do_not_disturb"].as_bool() == Some(true)
    });
}

#[test]
fn right_edge_swipe_opens_notification_center() {
    let compositor = common::Compositor::start(&[]).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 637.0,
            y: 240.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 430.0,
            y: 240.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(true)
            && dump["notification_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
}

#[test]
fn system_status_tracks_private_dbus_services() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["battery"]["percent"].as_f64() == Some(73.0)
            && dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
    });
    assert_eq!(dump["system"]["battery"]["present"].as_bool(), Some(true));
    assert_eq!(dump["system"]["bluetooth"]["enabled"].as_bool(), Some(true));
    assert_eq!(
        dump["system"]["bluetooth"]["devices"]
            .as_array()
            .and_then(|devices| devices.first()),
        Some(&serde_json::json!({
            "name": "Neko Headset",
            "address": "AA:BB:CC:DD:EE:FF",
            "connected": false,
        }))
    );
    assert_eq!(dump["system"]["network"]["strength"].as_u64(), Some(74));
    assert!(
        dump["system"]["network"]["networks"]
            .as_array()
            .is_some_and(|networks| networks
                .iter()
                .any(|network| network["ssid"].as_str() == Some("Nekoland"))),
        "the managed wlan0 must be selected over the unmanaged ap0: {dump:#?}"
    );

    control(&dbus.address, &["SetBattery", "d", "44"]);
    wait_for_json(&compositor, |dump| {
        dump["system"]["battery"]["percent"].as_f64() == Some(44.0)
    });
    control(&dbus.address, &["SetBluetooth", "b", "false"]);
    wait_for_json(&compositor, |dump| {
        dump["system"]["bluetooth"]["enabled"].as_bool() == Some(false)
    });
    control(&dbus.address, &["SetWifiConnected", "s", "Cafe"]);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Cafe")
    });
    assert_eq!(dump["system"]["network"]["strength"].as_u64(), Some(81));

    control(&dbus.address, &["SetBluetoothConnected", "b", "true"]);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["bluetooth"]["connected"].as_u64() == Some(1)
    });
    assert_eq!(
        dump["system"]["bluetooth"]["devices"][0]["connected"].as_bool(),
        Some(true)
    );

    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 200.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    assert_eq!(dump["system"]["battery"]["percent"].as_f64(), Some(44.0));
    compositor.clock_advance(16).unwrap();
    let path = screenshot(&compositor, "quick-settings.png");
    let (width, height, _) = common::read_png(&path).unwrap();
    assert_eq!((width, height), (640, 480));
}

#[test]
fn ime_menu_lists_and_switches_input_methods() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["osk"]["ime_group"]
            .as_array()
            .is_some_and(|entries| entries.len() == 2)
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .any(|node| node["action"].as_str() == Some("ime"))
            })
    });
    tap_ui_action(&compositor, &dump, "ime", 0.5, 1);
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["text"].as_str() == Some("英语（美国）")
                    && node["action"].as_str() == Some("menu:ime")
            })
        })
    });
    let ime_x = dump["ui"]
        .as_array()
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|node| node["action"].as_str() == Some("ime"))
        })
        .and_then(|node| node["rect"]["x"].as_f64())
        .expect("IME top bar widget x");
    let menu_x = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"].as_str() == Some("Menu"))
        })
        .and_then(|surface| surface["rect"]["x"].as_f64())
        .expect("IME menu surface rect");
    assert!(
        (menu_x - ime_x).abs() <= 8.0,
        "menu surface must use the rendered anchor: menu x={menu_x}, ime x={ime_x}"
    );
    tap_ui_text(&compositor, &dump, "英语（美国）", 2);
    wait_for_json(&compositor, |dump| {
        dump["osk"]["current_ime"].as_str() == Some("keyboard-us")
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .all(|node| node["text"].as_str() != Some("英语（美国）"))
            })
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let value = control_value(&dbus.address, &["LastSetIme"]);
        if value.contains("keyboard-us") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "SetCurrentIM was not sent: {value}; dump={:#?}",
            compositor.dump().unwrap()["osk"],
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn pointer(compositor: &Compositor, command: nekoland_ipc::PointerCommand) {
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Pointer(command),
        ))
        .unwrap();
}

#[test]
fn top_bar_pointer_keyboard_and_outside_click_follow_menu_rules() {
    use nekoland_ipc::{ButtonAction, PointerCommand};

    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["osk"]["ime_group"]
            .as_array()
            .is_some_and(|entries| entries.len() == 2)
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .any(|node| node["action"].as_str() == Some("system"))
            })
    });
    let rect = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["action"].as_str() == Some("system"))
        .unwrap()["rect"]
        .clone();
    let x = rect["x"].as_f64().unwrap() + rect["width"].as_f64().unwrap() / 2.0;
    let y = rect["y"].as_f64().unwrap() + rect["height"].as_f64().unwrap() / 2.0;
    pointer(&compositor, PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        PointerCommand::Button {
            button: "right".to_owned(),
            action: ButtonAction::Tap,
        },
    );
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("menu:system"))
        })
    });

    compositor.inject_key("Right").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["action"].as_str() == Some("menu:ime")
                    && node["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("拼音"))
            })
        })
    });

    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().all(|node| {
                !node["action"]
                    .as_str()
                    .is_some_and(|action| action.starts_with("menu:"))
            })
        })
    });

    pointer(&compositor, PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        PointerCommand::Button {
            button: "left".to_owned(),
            action: ButtonAction::Tap,
        },
    );
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("menu:system"))
        })
    });
    pointer(&compositor, PointerCommand::Motion { x: 320.0, y: 300.0 });
    pointer(
        &compositor,
        PointerCommand::Button {
            button: "left".to_owned(),
            action: ButtonAction::Tap,
        },
    );
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().all(|node| {
                !node["action"]
                    .as_str()
                    .is_some_and(|action| action.starts_with("menu:"))
            })
        })
    });
}

#[test]
fn escape_closes_control_center_and_power_dialog_before_the_menu() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });

    tap_ui_action(&compositor, &dump, "control-center", 0.5, 0);
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });

    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "system", 0.5, 1);
    wait_for_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("System")
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Press),
        ))
        .unwrap();
    compositor.clock_advance(900).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(true)
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Release),
        ))
        .unwrap();

    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(false)
    });
    assert_eq!(
        dump["top_bar_menu"]["open"].as_str(),
        Some("System"),
        "Escape closed the menu before the higher power dialog"
    );

    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| dump["top_bar_menu"]["open"].is_null());
}

#[test]
fn touching_outside_the_power_dialog_closes_it() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Press),
        ))
        .unwrap();
    compositor.clock_advance(900).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(true)
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Release),
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| {
                surfaces
                    .iter()
                    .any(|surface| surface["kind"] == "PowerDialog")
            })
    });
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"] == "PowerDialog")
        })
        .expect("power dialog surface");
    let panel_rect = &panel["rect"];
    assert_eq!(
        panel["pixels"][0].as_u64(),
        panel_rect["width"].as_u64(),
        "power dialog texture must cover only the panel: {panel:#?}"
    );
    assert_eq!(panel["pixels"][1].as_u64(), panel_rect["height"].as_u64());
    assert!(
        panel_rect["width"].as_u64().unwrap() < 640 && panel_rect["height"].as_u64().unwrap() < 480,
        "power dialog must not allocate a full-screen texture: {panel:#?}"
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 10.0,
            y: 10.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(false)
    });
}

#[test]
fn top_bar_rasterizes_at_output_scale() {
    let compositor = Compositor::start_with_output(&[], "640x480@60:1.5").unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["top_bars"]
            .as_array()
            .is_some_and(|bars| !bars.is_empty())
    });
    let bar = &dump["ui_stats"]["top_bars"][0];
    assert_eq!(bar["rect"]["width"].as_i64(), Some(426));
    assert_eq!(bar["rect"]["height"].as_i64(), Some(28));
    assert_eq!(bar["pixels"].as_array().map(Vec::len), Some(2));
    assert_eq!(bar["pixels"][0].as_u64(), Some(640));
    assert_eq!(bar["pixels"][1].as_u64(), Some(42));

    let path = screenshot(&compositor, "top-bar-scale.png");
    save_artifact(&path, "top-bar-scale.png");
    let (width, height, _) = common::read_png(&path).unwrap();
    assert_eq!((width, height), (640, 480));
    let (_, _, pixels) = common::read_png(&path).unwrap();
    let bar = &dump["ui_stats"]["top_bars"][0];
    let bar_right = bar["rect"]["width"].as_f64().unwrap_or(0.0) * 1.5;
    let clock = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| {
            node["layer"].as_str() == Some("TopBar") && node["action"].as_str() == Some("clock")
        })
        .expect("top bar clock must be registered");
    let clock_right =
        clock["rect"]["x"].as_f64().unwrap_or(0.0) + clock["rect"]["width"].as_f64().unwrap_or(0.0);
    assert!(
        clock_right <= bar_right,
        "clock escapes the top bar: clock_right={clock_right}, bar_right={bar_right}"
    );
    assert!(
        text_pixels(&pixels, 640, &clock["rect"]),
        "1.5x top bar clock is missing from the composed frame; the UI texture was clipped"
    );
}

#[test]
fn popup_panels_render_at_fractional_scale() {
    let dbus = DbusMock::start().unwrap();
    let compositor =
        Compositor::start_with_env(&[], "640x480@60:1.5", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });
    let top_bar = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| surfaces.iter().find(|surface| surface["kind"] == "TopBar"))
        .unwrap();
    assert_eq!(
        top_bar["pixels"]
            .as_array()
            .map(|pixels| { (pixels[0].as_u64().unwrap(), pixels[1].as_u64().unwrap(),) }),
        Some((640, 42)),
        "1.5x top bar texture does not match its logical rect"
    );
    let path = compositor.runtime_dir().join("top-bar-1.5x.png");
    compositor.screenshot(Some("headless-1"), &path).unwrap();
    save_artifact(&path, "top-bar-1.5x.png");

    tap_ui_action(&compositor, &dump, "control-center", 0.5, 0);
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"] == "ControlCenter")
        })
        .unwrap();
    let rect = &panel["rect"];
    let pixels = &panel["pixels"];
    let (width, height) = (pixels[0].as_u64().unwrap(), pixels[1].as_u64().unwrap());
    assert_eq!(width, (rect["width"].as_f64().unwrap() * 1.5).ceil() as u64);
    assert!(
        height >= (rect["height"].as_f64().unwrap() * 1.5).ceil() as u64,
        "1.5x control center texture is shorter than its visible rect: {width}x{height}, rect={rect:#?}"
    );
    let path = compositor.runtime_dir().join("control-center-1.5x.png");
    compositor.screenshot(Some("headless-1"), &path).unwrap();
    save_artifact(&path, "control-center-1.5x.png");

    let toggle = dump["ui"]
        .as_array()
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|node| node["action"].as_str() == Some("control-center"))
        })
        .unwrap();
    let top_bar = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| surfaces.iter().find(|surface| surface["kind"] == "TopBar"))
        .unwrap();
    let x = toggle["rect"]["x"].as_f64().unwrap()
        + top_bar["rect"]["x"].as_f64().unwrap()
        + toggle["rect"]["width"].as_f64().unwrap() / 2.0;
    let y = toggle["rect"]["y"].as_f64().unwrap()
        + top_bar["rect"]["y"].as_f64().unwrap()
        + toggle["rect"]["height"].as_f64().unwrap() / 2.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 1, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 1 })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    assert_surface_stays_idle(&compositor, "TopBar", "1.5x closed control center");
}

#[test]
fn surfaces_share_one_painter_and_keep_their_glyphs() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });
    let bar = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "TopBar")
        .unwrap()
        .clone();
    compositor.clock_advance(16).unwrap();
    let first = screenshot(&compositor, "shared-painter-top-bar.png");
    save_artifact(&first, "shared-painter-top-bar.png");
    let (_, _, pixels) = common::read_png(&first).unwrap();
    assert!(
        text_pixels(&pixels, 640, &bar["rect"]),
        "top bar rendered without glyph pixels: {first:?}"
    );

    tap_ui_action(&compositor, &dump, "control-center", 0.5, 0);
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    compositor.clock_advance(16).unwrap();
    let second = screenshot(&compositor, "shared-painter-control-center.png");
    save_artifact(&second, "shared-painter-control-center.png");
    let (_, _, pixels) = common::read_png(&second).unwrap();
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()
        .clone();
    assert!(
        text_pixels(&pixels, 640, &panel["rect"]),
        "control center lost shared glyph atlas: {second:?}"
    );

    tap_ui_action(&compositor, &dump, "system", 0.5, 1);
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    tap_ui_action(&compositor, &dump, "system", 0.5, 2);
    let dump = advance_until_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("System")
    });
    compositor.clock_advance(16).unwrap();
    let third = screenshot(&compositor, "shared-painter-menu.png");
    save_artifact(&third, "shared-painter-menu.png");
    let (_, _, pixels) = common::read_png(&third).unwrap();
    let menu_rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces.iter().find(|surface| {
                surface["kind"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("Menu"))
            })
        })
        .map(|surface| surface["rect"].clone())
        .unwrap_or_else(|| {
            serde_json::json!({
                "x": 8.0,
                "y": bar["rect"]["height"].as_f64().unwrap_or(0.0),
                "width": 232.0,
                "height": 100.0,
            })
        });
    assert!(
        text_pixels(&pixels, 640, &menu_rect),
        "menu lost shared glyph atlas: {third:?}"
    );
}

#[test]
fn closing_menu_stays_rendered_during_its_fade() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("system"))
        })
    });
    tap_ui_action(&compositor, &dump, "system", 0.5, 0);
    let dump = advance_until_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("System")
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| {
            surface["kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("Menu"))
        })
        .expect("menu surface")["rect"]
        .clone();
    let x = (rect["x"].as_f64().unwrap() + rect["width"].as_f64().unwrap() - 12.0) as usize;
    let y = (rect["y"].as_f64().unwrap() + 10.0) as usize;
    let pixel = |path: &std::path::Path| {
        let (_, _, pixels) = common::read_png(path).unwrap();
        let offset = (y * 640 + x) * 4;
        [
            pixels[offset],
            pixels[offset + 1],
            pixels[offset + 2],
            pixels[offset + 3],
        ]
    };
    let menu_paints = |dump: &serde_json::Value| -> u64 {
        dump["ui_stats"]["egui_paints"]
            .as_array()
            .and_then(|entries| {
                entries.iter().find(|entry| {
                    entry["kind"]
                        .as_str()
                        .is_some_and(|kind| kind.starts_with("Menu"))
                })
            })
            .and_then(|entry| entry["paints"].as_u64())
            .unwrap_or(0)
    };
    let open = screenshot(&compositor, "menu-open.png");
    let open_pixel = pixel(&open);
    let open_paints = menu_paints(&compositor.dump().unwrap());

    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    let fade_start_dump = compositor.dump().unwrap();
    assert!(fade_start_dump["top_bar_menu"]["open"].is_null());
    let fade_start_paints = menu_paints(&fade_start_dump);
    assert_eq!(
        fade_start_paints, open_paints,
        "closing must not paint the menu"
    );

    compositor.clock_advance(16).unwrap();
    compositor.clock_advance(16).unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = compositor.dump().unwrap();
    assert!(dump["top_bar_menu"]["open"].is_null());
    assert_eq!(
        menu_paints(&dump),
        fade_start_paints,
        "menu fade-out must reuse its cached texture without repainting egui"
    );
    assert!(
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.iter().any(|surface| {
                surface["kind"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("Menu"))
            })),
        "menu surface disappeared before the fade finished: {dump:#?}"
    );
    let fading = screenshot(&compositor, "menu-fading.png");
    let fading_pixel = pixel(&fading);

    compositor.clock_advance(200).unwrap();
    let closed = screenshot(&compositor, "menu-closed.png");
    let closed_pixel = pixel(&closed);
    let distance = |a: [u8; 4], b: [u8; 4]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(b) as usize)
            .sum::<usize>()
    };
    assert!(
        distance(fading_pixel, closed_pixel) > 2,
        "menu was not rendered during the fade: open={open_pixel:?} fading={fading_pixel:?} closed={closed_pixel:?}"
    );
}

fn text_pixels(pixels: &[u8], width: u32, rect: &serde_json::Value) -> bool {
    let x = rect["x"].as_f64().unwrap_or(0.0) as u32;
    let y = rect["y"].as_f64().unwrap_or(0.0) as u32;
    let w = rect["width"].as_f64().unwrap_or(0.0) as u32;
    let h = rect["height"].as_f64().unwrap_or(0.0) as u32;
    let mut light = 0u32;
    let mut dark = 0u32;
    for row in y..(y + h).min(480) {
        for column in x..(x + w).min(width) {
            let index = ((row * width + column) * 4) as usize;
            let rgb = &pixels[index..index + 3];
            if rgb.iter().map(|value| u32::from(*value)).sum::<u32>() > 600 {
                light += 1;
            } else {
                dark += 1;
            }
        }
    }
    light > 20 && dark > 20
}

fn save_artifact(source: &std::path::Path, name: &str) {
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
    if std::fs::create_dir_all(&directory).is_ok() {
        let _ = std::fs::copy(source, directory.join(name));
    }
}

fn page_screenshot(compositor: &Compositor, name: &str, surface_rect: &serde_json::Value) {
    let path = screenshot(compositor, name);
    save_artifact(&path, name);
    let (width, height, pixels) = common::read_png(&path).unwrap();
    let x = surface_rect["x"].as_f64().unwrap_or(0.0).max(0.0) as u32;
    let y = surface_rect["y"].as_f64().unwrap_or(0.0).max(0.0) as u32;
    let w = (surface_rect["width"].as_f64().unwrap_or(0.0) as u32).min(width.saturating_sub(x));
    let h = (surface_rect["height"].as_f64().unwrap_or(0.0) as u32).min(height.saturating_sub(y));
    let mut opaque = 0usize;
    for row in y..y + h {
        for column in x..x + w {
            let index = ((row * width + column) * 4) as usize;
            if pixels[index..index + 3].iter().any(|channel| *channel > 20) {
                opaque += 1;
            }
        }
    }
    assert!(
        opaque >= ((w as usize * h as usize) / 100).max(400),
        "{name}: visible panel is blank ({opaque} opaque pixels)"
    );
}

fn scaled_page_screenshot(
    compositor: &Compositor,
    name: &str,
    surface_rect: &serde_json::Value,
    scale: f64,
) {
    let path = screenshot(compositor, name);
    save_artifact(&path, name);
    let (width, height, pixels) = common::read_png(&path).unwrap();
    let x = (surface_rect["x"].as_f64().unwrap_or(0.0).max(0.0) * scale) as u32;
    let y = (surface_rect["y"].as_f64().unwrap_or(0.0).max(0.0) * scale) as u32;
    let w = ((surface_rect["width"].as_f64().unwrap_or(0.0) * scale).ceil() as u32)
        .min(width.saturating_sub(x));
    let h = ((surface_rect["height"].as_f64().unwrap_or(0.0) * scale).ceil() as u32)
        .min(height.saturating_sub(y));
    let mut opaque = 0usize;
    for row in y..y + h {
        for column in x..x + w {
            let index = ((row * width + column) * 4) as usize;
            if pixels[index..index + 3].iter().any(|channel| *channel > 20) {
                opaque += 1;
            }
        }
    }
    assert!(
        opaque >= ((w as usize * h as usize) / 100).max(400),
        "{name}: visible panel is blank ({opaque} opaque pixels)"
    );
}

fn crop_artifact(source: &std::path::Path, name: &str, rect: &serde_json::Value, scale: f64) {
    let (width, height, pixels) = common::read_png(source).unwrap();
    let x = (rect["x"].as_f64().unwrap_or(0.0).max(0.0) * scale) as u32;
    let y = (rect["y"].as_f64().unwrap_or(0.0).max(0.0) * scale) as u32;
    let w = ((rect["width"].as_f64().unwrap_or(0.0) * scale).ceil() as u32)
        .min(width.saturating_sub(x));
    let h = ((rect["height"].as_f64().unwrap_or(0.0) * scale).ceil() as u32)
        .min(height.saturating_sub(y));
    assert!(w > 0 && h > 0, "{name}: empty crop rect {rect:#?}");
    let mut cropped = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * width + x) * 4) as usize;
        let end = start + (w * 4) as usize;
        cropped.extend_from_slice(&pixels[start..end]);
    }
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
    let path = directory.join(name);
    let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&cropped)
        .unwrap();
}

fn assert_surface_texture_covers_rect(dump: &serde_json::Value, kind: &str, scale: f64) {
    let surface = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"].as_str() == Some(kind))
        })
        .unwrap_or_else(|| panic!("missing {kind} surface: {dump:#?}"));
    let rect = &surface["rect"];
    let pixels = &surface["pixels"];
    let expected_width = (rect["width"].as_f64().unwrap() * scale).ceil() as u64;
    let expected_height = (rect["height"].as_f64().unwrap() * scale).ceil() as u64;
    assert!(
        pixels[0]
            .as_u64()
            .is_some_and(|pixels| pixels >= expected_width),
        "{kind} texture width does not cover its rect: {surface:#?}"
    );
    assert!(
        pixels[1]
            .as_u64()
            .is_some_and(|pixels| pixels >= expected_height),
        "{kind} texture height does not cover its rect: {surface:#?}"
    );
}

fn assert_surface_texture_matches_rect(dump: &serde_json::Value, kind: &str, scale: f64) {
    let surface = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces
                .iter()
                .find(|surface| surface["kind"].as_str() == Some(kind))
        })
        .unwrap_or_else(|| panic!("missing {kind} surface: {dump:#?}"));
    let rect = &surface["rect"];
    let pixels = &surface["pixels"];
    let expected_width = (rect["width"].as_f64().unwrap() * scale).round() as u64;
    let expected_height = (rect["height"].as_f64().unwrap() * scale).round() as u64;
    assert_eq!(
        pixels[0].as_u64(),
        Some(expected_width),
        "{kind} texture width drifted from its rect: {surface:#?}"
    );
    assert_eq!(
        pixels[1].as_u64(),
        Some(expected_height),
        "{kind} texture height drifted from its rect (stretching regression): {surface:#?}"
    );
}

fn artifact_has_pixels(path: &std::path::Path, min_pixels: usize) {
    let (width, height, pixels) = common::read_png(path).unwrap();
    let opaque = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel.iter().take(3).any(|channel| *channel > 20))
        .count();
    assert!(
        opaque >= min_pixels,
        "{path:?} is effectively blank: {width}x{height}, {opaque} opaque pixels"
    );
}

#[test]
fn power_off_disarms_periodic_work_and_touch_does_not_wake() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor.clock_advance(16).unwrap();
    let before = compositor.stats().unwrap();
    assert!(
        before.armed_timers.iter().any(|timer| timer == "Clock"),
        "clock timer missing: {:?}",
        before.armed_timers
    );

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Tap),
        ))
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["power"]["state"].as_str() == Some("Off")
    });
    assert_eq!(dump["power"]["state"].as_str(), Some("Off"));
    let stats = compositor.stats().unwrap();
    assert!(
        stats.armed_timers.iter().all(|timer| timer == "Idle"),
        "off state still has periodic timers: {:?}",
        stats.armed_timers
    );

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 200.0,
            y: 200.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    assert_eq!(
        compositor.dump().unwrap()["power"]["state"].as_str(),
        Some("Off")
    );

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Tap),
        ))
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power"]["state"].as_str() == Some("Active")
    });
}

#[test]
fn control_center_network_page_lists_access_points() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["networks"]
            .as_array()
            .is_some_and(|networks| networks.len() >= 2)
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Down {
                slot: 0,
                x: 320.0,
                y: 2.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Motion {
                slot: 0,
                x: 320.0,
                y: 200.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Up { slot: 0 }),
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    tap_ui_action_matching(
        &compositor,
        &dump,
        "control-center.page",
        Some("Wi-Fi"),
        0.9,
        1,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Network")
    });
    assert!(dump["ui"].as_array().unwrap().iter().any(|node| {
        node["text"]
            .as_str()
            .is_some_and(|text| text.contains("Other"))
    }));
}

#[test]
fn control_center_bluetooth_page_connects_a_device() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["bluetooth"]["devices"]
            .as_array()
            .is_some_and(|devices| !devices.is_empty())
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Down {
                slot: 0,
                x: 320.0,
                y: 2.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Motion {
                slot: 0,
                x: 320.0,
                y: 200.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Up { slot: 0 }),
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    tap_ui_action_matching(
        &compositor,
        &dump,
        "control-center.page",
        Some("蓝牙"),
        0.9,
        1,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Bluetooth")
    });
    assert!(dump["ui"].as_array().unwrap().iter().any(|node| {
        node["text"]
            .as_str()
            .is_some_and(|text| text.contains("Neko Headset"))
    }));
    tap_ui_action(
        &compositor,
        &dump,
        "control-center.bluetooth-device",
        0.5,
        2,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["bluetooth"]["devices"][0]["connected"].as_bool() == Some(true)
    });
    assert_eq!(dump["system"]["bluetooth"]["connected"].as_u64(), Some(1));
}

#[test]
fn private_dbus_orientation_rotates_output() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    control(&dbus.address, &["SetOrientation", "s", "left-up"]);
    let outputs = compositor
        .wait_for_outputs(|outputs| {
            outputs[0].transform == "90" && outputs[0].work_area.to_array() == [0, 28, 480, 612]
        })
        .unwrap();
    assert_eq!(outputs[0].mode, "640x480@60");
    assert_eq!(outputs[0].work_area.to_array(), [0, 28, 480, 612]);
    let _: &Path = Path::new("");
}

#[test]
fn session_lock_waits_for_first_frame_and_survives_locker_exit() {
    let lock_client = ensure_testclient_by_name("lock-client").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("lock-report.txt");
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[output.internal]\ntransform = \"normal\"\n\n\
             [lock]\ncommand = [\"{}\", \"--report\", \"{}\", \"--color\", \"80,30,140,255\"]\n\n\
             [power]\nlock_on_off = true\n",
            lock_client.display(),
            report.display(),
        ),
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Tap),
        ))
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["lock"]["state"].as_str() == Some("Locked")
    });
    let pid = dump["lock"]["pid"].as_u64().unwrap() as i32;
    assert!(pid > 0);
    // The tap also switched the output off, which renders nothing and sends no
    // frame callbacks (04 R-RENDER-5), so wake it to see the lock surface.
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Tap),
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(&report)
        .is_ok_and(|text| text.contains("locked") && text.contains("frame"))
    {
        assert!(
            Instant::now() < deadline,
            "lock client did not report a frame"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let shot = screenshot(&compositor, "locked.png");
    let (_, _, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: usize, y: usize| {
        let offset = (y * 640 + x) * 4;
        [
            pixels[offset],
            pixels[offset + 1],
            pixels[offset + 2],
            pixels[offset + 3],
        ]
    };
    let center = pixel(320, 240);
    assert_eq!(center, [140, 30, 80, 255]);
    assert_eq!(
        pixel(2, 2),
        center,
        "status bar was drawn above the lock surface"
    );

    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    wait_for_json(&compositor, |dump| {
        dump["lock"]["state"].as_str() == Some("LockerDied")
    });
    let frames_before: u64 = compositor
        .stats()
        .unwrap()
        .frames
        .values()
        .map(|frame| frame.rendered)
        .sum();
    let mut frames_after = frames_before;
    for _ in 0..4 {
        compositor.clock_advance(16).unwrap();
        frames_after = compositor
            .stats()
            .unwrap()
            .frames
            .values()
            .map(|frame| frame.rendered)
            .sum();
        if frames_after > frames_before {
            break;
        }
    }
    assert!(
        frames_after > frames_before,
        "the compositor did not render after the locker died"
    );
    let shot = screenshot(&compositor, "locker-died.png");
    let (_, _, pixels) = common::read_png(&shot).unwrap();
    let non_black = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] >= 5 || pixel[1] >= 5 || pixel[2] >= 5)
        .count();
    assert!(
        non_black == 0,
        "locker crash left {non_black} non-black pixels"
    );

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Tap),
        ))
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["lock"]["state"].as_str() == Some("Locked")
    });
    let restarted = dump["lock"]["pid"].as_u64().unwrap() as i32;
    assert_ne!(restarted, pid);
    unsafe {
        libc::kill(restarted, libc::SIGKILL);
    }
}

#[test]
fn network_password_uses_osk_and_reaches_network_manager() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["networks"]
            .as_array()
            .is_some_and(|networks| {
                networks
                    .iter()
                    .any(|network| network["ssid"].as_str() == Some("Other"))
            })
    });
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 220.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["system"]["page"].as_str() == Some("Main")
    });
    tap_ui_action_matching(
        &compositor,
        &dump,
        "control-center.page",
        Some("Wi-Fi"),
        0.9,
        1,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while compositor.dump().unwrap()["system"]["page"].as_str() != Some("Network") {
        assert!(
            Instant::now() < deadline,
            "control center did not open the network page"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Network")
    });
    tap_ui_text(&compositor, &dump, "Other", 2);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["password_ssid"].as_str() == Some("Other")
            && dump["osk"]["visible"].as_bool() == Some(true)
    });
    assert_eq!(dump["osk"]["purpose"].as_str(), Some("Password"));
    assert_eq!(dump["osk"]["sensitive"].as_bool(), Some(true));

    for (index, label) in ["p", "w"].into_iter().enumerate() {
        let use_slot = 3 + index as u32;
        let dump = compositor.dump().unwrap();
        let key = dump["osk"]["keys"]
            .as_array()
            .unwrap()
            .iter()
            .find(|key| key["label"].as_str() == Some(label))
            .unwrap();
        let rect = &key["rect"];
        let x = rect["x"].as_i64().unwrap() as f64 + rect["width"].as_i64().unwrap() as f64 / 2.0;
        let y = rect["y"].as_i64().unwrap() as f64 + rect["height"].as_i64().unwrap() as f64 / 2.0;
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Down {
                slot: use_slot,
                x,
                y,
            })
            .unwrap();
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Up { slot: use_slot })
            .unwrap();
        compositor.clock_advance(16).unwrap();
    }
    let dump = compositor.dump().unwrap();
    assert_eq!(
        dump["internal_field"]["length"].as_u64(),
        Some(2),
        "OSK input did not reach the password field: {dump:#?}"
    );
    tap_ui_action(&compositor, &dump, "wifi.connect", 0.5, 5);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let value = control_value(&dbus.address, &["WifiPassword"]);
        if value.contains("pw") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "NetworkManager did not receive the OSK password: {value}; ssid={}; state={:#?}",
            control_value(&dbus.address, &["WifiSsid"]),
            compositor.dump().unwrap()["system"],
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(control_value(&dbus.address, &["WifiSsid"]), "s \"Other\"");
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["osk"]["visible"].as_bool(), Some(false));
}

#[test]
fn physical_keyboard_edits_the_network_password_field() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["networks"]
            .as_array()
            .is_some_and(|networks| {
                networks
                    .iter()
                    .any(|network| network["ssid"].as_str() == Some("Other"))
            })
    });
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 220.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["system"]["page"].as_str() == Some("Main")
    });
    tap_ui_action_matching(
        &compositor,
        &dump,
        "control-center.page",
        Some("Wi-Fi"),
        0.9,
        1,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Network")
    });
    tap_ui_text(&compositor, &dump, "Other", 2);
    wait_for_json(&compositor, |dump| {
        dump["system"]["password_ssid"].as_str() == Some("Other")
            && dump["internal_field"]["focused"].as_bool() == Some(true)
    });

    for key in ["p", "w"] {
        key_event(&compositor, key, true);
        key_event(&compositor, key, false);
    }
    let dump = wait_for_json(&compositor, |dump| {
        dump["internal_field"]["length"].as_u64() == Some(2)
    });
    assert_eq!(dump["internal_field"]["length"].as_u64(), Some(2));

    key_event(&compositor, "BackSpace", true);
    key_event(&compositor, "BackSpace", false);
    wait_for_json(&compositor, |dump| {
        dump["internal_field"]["length"].as_u64() == Some(1)
    });

    key_event(&compositor, "a", true);
    key_event(&compositor, "a", false);
    key_event(&compositor, "Left", true);
    key_event(&compositor, "Left", false);
    key_event(&compositor, "Shift_L", true);
    key_event(&compositor, "1", true);
    key_event(&compositor, "1", false);
    key_event(&compositor, "Shift_L", false);
    let dump = wait_for_json(&compositor, |dump| {
        dump["internal_field"]["length"].as_u64() == Some(3)
    });
    assert_eq!(dump["internal_field"]["length"].as_u64(), Some(3));

    tap_ui_action(&compositor, &dump, "wifi.connect", 0.5, 5);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let value = control_value(&dbus.address, &["WifiPassword"]);
        if value.contains("pa!") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "NetworkManager did not receive the physical-keyboard password: {value}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn brightness_and_volume_sliders_apply_values() {
    let dbus = DbusMock::start().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let backlight = temp.path().join("backlight");
    std::fs::create_dir(&backlight).unwrap();
    std::fs::write(backlight.join("type"), "firmware\n").unwrap();
    std::fs::write(backlight.join("max_brightness"), "100\n").unwrap();
    std::fs::write(backlight.join("brightness"), "50\n").unwrap();
    let bin = temp.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let wpctl = bin.join("wpctl");
    std::fs::write(
        &wpctl,
        "#!/bin/sh\n\
         state=\"${WPCTL_STATE}\"\n\
         last=\"${WPCTL_LAST}\"\n\
         case \"$1\" in\n\
           get-volume)\n\
             p=50; [ -f \"$state\" ] && p=$(cat \"$state\")\n\
             awk \"BEGIN { printf \\\"Volume: %.2f\\\\n\\\", $p / 100 }\"\n\
             ;;\n\
           set-volume)\n\
             p=${3%\\%}; echo \"$p\" > \"$state\"; echo \"$@\" > \"$last\"\n\
             ;;\n\
           set-mute)\n\
             echo \"$@\" > \"$last\"\n\
             ;;\n\
         esac\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&wpctl).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&wpctl, permissions).unwrap();
    }
    let state = temp.path().join("wpctl-state");
    let last = temp.path().join("wpctl-last");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut environment = dbus.compositor_env();
    environment.push((
        "NEKOLAND_TEST_BACKLIGHT".to_owned(),
        backlight.to_string_lossy().into_owned(),
    ));
    environment.push((
        "WPCTL_STATE".to_owned(),
        state.to_string_lossy().into_owned(),
    ));
    environment.push(("WPCTL_LAST".to_owned(), last.to_string_lossy().into_owned()));
    environment.push(("PATH".to_owned(), path));
    let compositor = Compositor::start_with_env(&[], "640x480@60", &environment).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["backlight"]["available"].as_bool() == Some(true)
            && dump["system"]["volume"]["available"].as_bool() == Some(true)
    });
    assert_eq!(control_value(&dbus.address, &["Brightness"]), "u 50");
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: 320.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: 320.0,
            y: 220.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    tap_ui_action(
        &compositor,
        &dump,
        "control-center.slider.brightness",
        0.25,
        1,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["backlight"]["percent"]
            .as_f64()
            .is_some_and(|value| (value - 0.25).abs() < 0.01)
    });
    assert_eq!(dump["osd"]["visible"], false);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let value = control_value(&dbus.address, &["Brightness"]);
        if value == "u 5" {
            let raw: u64 = value
                .split_whitespace()
                .next_back()
                .and_then(|value| value.parse().ok())
                .unwrap();
            assert!(
                (1..=100).contains(&raw),
                "invalid backlight raw value {raw}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "logind expected 25% perceptual brightness (raw 5), received {value}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "control-center.slider.volume", 0.20, 2);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["volume"]["percent"]
            .as_f64()
            .is_some_and(|value| (value - 0.20).abs() < 0.02)
    });
    assert_eq!(dump["osd"]["visible"], false);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(&last).is_ok_and(|value| value.contains("20%")) {
        assert!(
            Instant::now() < deadline,
            "wpctl did not receive the volume: {:?}",
            std::fs::read_to_string(&last)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    compositor.clock_advance(500).unwrap();
    let path = screenshot(&compositor, "control-center-levels.png");
    save_artifact(&path, "control-center-levels.png");
    let (width, _, pixels) = common::read_png(&path).unwrap();
    for (action, fraction) in [
        ("control-center.slider.brightness", 0.25),
        ("control-center.slider.volume", 0.20),
    ] {
        let node = dump["ui"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["action"] == action)
            .unwrap();
        let (origin_x, origin_y) = ui_origin(&dump, node);
        let rect = &node["rect"];
        let column =
            origin_x + rect["x"].as_f64().unwrap() + rect["width"].as_f64().unwrap() * fraction;
        let row = origin_y + rect["y"].as_f64().unwrap() + rect["height"].as_f64().unwrap() * 0.5;
        let offset = (row as usize * width as usize + column as usize) * 4;
        let thumb = &pixels[offset..offset + 3];
        assert!(
            thumb.iter().all(|channel| *channel > 190),
            "{action} thumb missing at {fraction}: {thumb:?}"
        );
    }
    let slider = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["action"] == "control-center.slider.brightness")
        .unwrap();
    let (origin_x, origin_y) = ui_origin(&dump, slider);
    let rect = &slider["rect"];
    let left = origin_x + rect["x"].as_f64().unwrap();
    let width = rect["width"].as_f64().unwrap();
    let middle = origin_y + rect["y"].as_f64().unwrap() + rect["height"].as_f64().unwrap() * 0.5;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 0,
            x: left + width * 0.4,
            y: middle,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let pressed = compositor.dump().unwrap();
    assert!((pressed["system"]["backlight"]["percent"].as_f64().unwrap() - 0.4).abs() < 0.001);
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: left + width * 0.5,
            y: middle,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 0,
            x: left + width * 0.75,
            y: middle,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor.clock_advance(32).unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["osd"]["visible"], false);
    assert_eq!(dump["system"]["backlight"]["percent"], 0.75);
    tap_ui_action(&compositor, &dump, "control-center.mute", 0.5, 3);
    assert_eq!(compositor.dump().unwrap()["osd"]["visible"], false);
    compositor.inject_key("Escape").unwrap();
    advance_until_json(&compositor, |dump| dump["control_center"]["open"] == false);
    compositor.inject_key("XF86MonBrightnessUp").unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["osd"]["text"].as_str(), Some("亮度"));
    assert_eq!(dump["osd"]["visible"], true);
    compositor.inject_key("XF86AudioRaiseVolume").unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["osd"]["text"].as_str(), Some("音量"));
    assert_eq!(dump["osd"]["visible"], true);
}

#[test]
fn system_keys_adjust_volume_brightness_and_repeat() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Press {
                key: "XF86AudioRaiseVolume".to_owned(),
            }),
        ))
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["volume"]["percent"]
            .as_f64()
            .is_some_and(|value| (value - 0.05).abs() < 0.001)
    });
    assert_eq!(dump["osd"]["text"].as_str(), Some("音量"));
    compositor.clock_advance(410).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["volume"]["percent"]
            .as_f64()
            .is_some_and(|value| (value - 0.10).abs() < 0.001)
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Release {
                key: "XF86AudioRaiseVolume".to_owned(),
            }),
        ))
        .unwrap();
    compositor.clock_advance(500).unwrap();
    let percent = compositor.dump().unwrap()["system"]["volume"]["percent"]
        .as_f64()
        .unwrap();
    assert!(
        (percent - 0.10).abs() < 0.001,
        "volume kept repeating: {percent}"
    );

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Tap {
                key: "XF86MonBrightnessUp".to_owned(),
            }),
        ))
        .unwrap();
    let dump = compositor.dump().unwrap();
    assert!(
        dump["system"]["backlight"]["percent"]
            .as_f64()
            .is_some_and(|value| (value - 0.05).abs() < 0.001),
        "brightness key did not work: {dump:#?}"
    );
    assert_eq!(dump["osd"]["text"].as_str(), Some("亮度"));

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Tap {
                key: "XF86PowerOff".to_owned(),
            }),
        ))
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power"]["state"].as_str() == Some("Off")
    });
}

#[test]
fn status_bar_uses_bundled_icons_and_updates_clock() {
    let dbus = DbusMock::start().unwrap();
    let compositor =
        Compositor::start_with_env(&[], "640x480@60:touch", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["layer"].as_str() == Some("TopBar") && node["action"].as_str() == Some("wifi")
            })
        })
    });
    let actions: Vec<&str> = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["action"].as_str())
        .collect();
    assert!(actions.contains(&"control-center"), "{actions:?}");
    assert!(actions.contains(&"wifi"), "{actions:?}");
    assert!(actions.contains(&"clock"), "{actions:?}");
    let clock = dump["ui"].as_array().unwrap().iter().find(|node| {
        node["layer"].as_str() == Some("TopBar")
            && node["text"]
                .as_str()
                .is_some_and(|text| text.contains("00:00"))
    });
    assert!(clock.is_some(), "top bar clock missing");
    compositor.clock_advance(60_000).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("00:01"))
            })
        })
    });
    assert!(
        dump["ui"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| { node["text"].as_str() == Some("73%") })
    );
    let stats = compositor.stats().unwrap();
    assert!(
        stats.armed_timers.iter().any(|timer| timer == "Clock"),
        "clock was not re-armed after the first minute: {:?}",
        stats.armed_timers
    );
    compositor.clock_advance(60_000).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("00:02"))
            })
        })
    });
    let shot = compositor.runtime_dir().join("status-bar.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    save_artifact(&shot, "status-bar.png");
    let (width, _, pixels) = common::read_png(&shot).unwrap();
    for action in ["system", "osk", "battery", "control-center"] {
        let node = dump["ui"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["layer"] == "TopBar" && node["action"] == action)
            .unwrap();
        assert!(text_pixels(&pixels, width, &node["icon_rect"]), "{node}");
    }
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| { pixel[0] > 80 && pixel[1] > 80 && pixel[2] > 80 })
    );
    control(&dbus.address, &["SetBatteryStatus", "bu", "true", "1"]);
    wait_for_json(&compositor, |dump| {
        dump["system"]["battery"]["state"] == "Charging"
    });
    compositor.clock_advance(32).unwrap();
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    save_artifact(&shot, "status-bar-charging.png");
    let (_, _, charging) = common::read_png(&shot).unwrap();
    let battery = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["action"] == "battery")
        .unwrap();
    let bounds = &battery["icon_rect"];
    let left = bounds["x"].as_u64().unwrap() as usize;
    let top = bounds["y"].as_u64().unwrap() as usize;
    let size = bounds["width"].as_u64().unwrap() as usize;
    assert!(text_pixels(&charging, width, bounds));
    assert!(
        (top..top + size).any(|row| {
            let start = (row * width as usize + left) * 4;
            let range = start..start + size * 4;
            pixels[range.clone()] != charging[range]
        }),
        "charging did not change the battery icon"
    );
}

#[test]
fn status_bar_estimates_only_when_upower_has_no_battery() {
    use std::os::unix::fs::PermissionsExt;

    let dbus = DbusMock::start().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let helper = temp.path().join("battery");
    let sample = temp.path().join("sample");
    std::fs::write(
        &helper,
        "#!/bin/sh\ntest \"$1\" = -p && cat \"${0%/*}/sample\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(&sample, "68\n").unwrap();
    let mut env = dbus.compositor_env();
    env.push((
        "NEKOLAND_BATTERY_HELPER".to_owned(),
        helper.display().to_string(),
    ));
    let compositor = Compositor::start_with_env(&[], "640x480@60", &env).unwrap();
    let label = |dump: &serde_json::Value, expected: &str| {
        dump["ui"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["action"] == "battery" && node["text"] == expected)
    };
    wait_for_json(&compositor, |dump| label(dump, "73%"));
    control(&dbus.address, &["SetBatteryStatus", "bu", "false", "0"]);
    let dump = wait_for_json(&compositor, |dump| label(dump, "≈68%"));
    assert_eq!(dump["system"]["battery"]["estimated"], true);
    assert_eq!(dump["system"]["battery"]["state"], "Unknown");
    let shot = screenshot(&compositor, "battery-estimate.png");
    save_artifact(&shot, "battery-estimate.png");
    std::fs::write(&sample, "100\n").unwrap();
    compositor.clock_advance(60_000).unwrap();
    wait_for_json(&compositor, |dump| label(dump, "≈100%"));
    std::fs::write(&sample, "101\n").unwrap();
    compositor.clock_advance(60_000).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["battery"]["present"] == false
            && !dump["ui"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["action"] == "battery")
    });
    control(&dbus.address, &["SetBatteryStatus", "bu", "true", "2"]);
    let dump = wait_for_json(&compositor, |dump| label(dump, "73%"));
    assert_eq!(dump["system"]["battery"]["estimated"], false);
}

#[test]
fn wifi_top_bar_opens_its_menu_with_access_points() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["visible"].as_bool() == Some(true) && node["action"].as_str() == Some("wifi")
            })
        })
    });
    tap_ui_action(&compositor, &dump, "wifi", 0.5, 0);
    let dump = wait_for_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("Wifi")
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"].as_str() == Some("Menu"))
                })
    });
    assert!(
        dump["ui"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["action"].as_str() == Some("wifi.network")),
        "Wi-Fi menu did not register access points: {dump:#?}"
    );
    let other = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| {
            node["action"].as_str() == Some("wifi.network")
                && node["text"].as_str() == Some("Other")
        })
        .cloned()
        .expect("Other access point missing");
    let (origin_x, origin_y) = ui_origin(&dump, &other);
    let rect = &other["rect"];
    let x = origin_x
        + rect["x"].as_i64().unwrap() as f64
        + rect["width"].as_i64().unwrap() as f64 / 2.0;
    let y = origin_y
        + rect["y"].as_i64().unwrap() as f64
        + rect["height"].as_i64().unwrap() as f64 / 2.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 1, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 1 })
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["password_ssid"].as_str() == Some("Other")
    });
    assert!(
        dump["ui"].as_array().unwrap().iter().any(|node| {
            node["action"].as_str() == Some("wifi.password")
                && node["visible"].as_bool() == Some(true)
        }),
        "Wi-Fi password field missing: {dump:#?}"
    );
}

#[test]
fn status_icons_do_not_spin_when_idle() {
    let dbus = DbusMock::start().unwrap();
    let compositor =
        Compositor::start_with_env(&["--clock", "real"], "640x480@60", &dbus.compositor_env())
            .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let before = compositor.stats().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let after = compositor.stats().unwrap();
    assert!(
        after.loop_iterations <= before.loop_iterations + 3,
        "main loop advanced {} -> {} with a static status bar",
        before.loop_iterations,
        after.loop_iterations
    );
    let loader_before = before
        .threads
        .iter()
        .find(|thread| thread.name == "loader")
        .map_or(0, |thread| thread.voluntary_ctxt_switches);
    let loader_after = after
        .threads
        .iter()
        .find(|thread| thread.name == "loader")
        .map_or(0, |thread| thread.voluntary_ctxt_switches);
    assert!(
        loader_after <= loader_before + 2,
        "loader woke {loader_before} -> {loader_after} with a static status bar"
    );
}

#[test]
fn unrelated_system_bus_signals_do_not_wake_the_compositor() {
    let dbus = DbusMock::start().unwrap();
    let compositor =
        Compositor::start_with_env(&["--clock", "real"], "640x480@60", &dbus.compositor_env())
            .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let before = compositor.stats().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    control(&dbus.address, &["EmitNoise", "u", "50"]);
    std::thread::sleep(Duration::from_secs(1));
    let after = compositor.stats().unwrap();
    assert!(
        after.loop_iterations <= before.loop_iterations + 3,
        "unrelated signals advanced the main loop: {} -> {}",
        before.loop_iterations,
        after.loop_iterations
    );
}

#[test]
fn network_manager_signals_are_debounced() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
    });
    let started = Instant::now();
    control(&dbus.address, &["SetWifiConnected", "s", "Cafe"]);
    let updated = wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Cafe")
    });
    assert_eq!(
        updated["system"]["network"]["networks"]
            .as_array()
            .map(Vec::len),
        Some(2),
        "the debounced refresh keeps the already enumerated networks"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "network refresh ran without the 250 ms debounce: {:?}",
        started.elapsed()
    );
}

#[test]
fn external_wifi_toggle_refreshes_the_summary_and_network_list() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
    });
    control(&dbus.address, &["SetWifiEnabled", "b", "false"]);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["enabled"].as_bool() == Some(false)
    });
    assert_eq!(
        dump["system"]["network"]["connected"],
        serde_json::Value::Null
    );
    assert_eq!(dump["system"]["network"]["strength"].as_u64(), Some(0));
    assert_eq!(
        dump["system"]["network"]["networks"],
        serde_json::json!([]),
        "关闭 Wi-Fi 后必须丢弃旧 AP 列表: {dump:#?}"
    );
    control(&dbus.address, &["SetWifiEnabled", "b", "true"]);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["enabled"].as_bool() == Some(true)
            && dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
    });
    assert!(
        dump["system"]["network"]["networks"]
            .as_array()
            .is_some_and(|networks| networks
                .iter()
                .any(|network| network["ssid"].as_str() == Some("Nekoland"))),
        "the re-enabled summary kept a stale access-point list: {dump:#?}"
    );
    control(&dbus.address, &["SetWifiEnabled", "b", "false"]);
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["enabled"].as_bool() == Some(false)
    });
    control(&dbus.address, &["SetWifiEnabled", "b", "true"]);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["enabled"].as_bool() == Some(true)
            && dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
    });
    assert!(
        dump["system"]["network"]["networks"]
            .as_array()
            .is_some_and(|networks| !networks.is_empty()),
        "re-enabling Wi-Fi must restore the access-point list: {dump:#?}"
    );
}

#[test]
fn slow_system_bus_queries_do_not_block_fcitx() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["osk"]["ime_group"]
            .as_array()
            .is_some_and(|entries| entries.len() == 2)
    });
    control(&dbus.address, &["SetSlowScan", "t", "5000"]);
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Down {
                slot: 0,
                x: 320.0,
                y: 2.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Motion {
                slot: 0,
                x: 320.0,
                y: 222.0,
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Touch(nekoland_ipc::TouchCommand::Up { slot: 0 }),
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["system"]["page"].as_str() == Some("Main")
    });
    tap_ui_action_matching(
        &compositor,
        &dump,
        "control-center.page",
        Some("Wi-Fi"),
        0.9,
        1,
    );
    wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Network")
    });
    let scan_started = Instant::now();
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "ime", 0.5, 2);
    compositor.clock_advance(16).unwrap();
    let menu_dump = wait_for_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("Ime")
    });
    assert!(
        menu_dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["text"].as_str() == Some("英语（美国）")
                    && node["action"].as_str() == Some("menu:ime")
            })
        }),
        "IME menu did not open over the slow system-bus scan: {menu_dump:#?}"
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes.iter().any(|node| {
                node["text"].as_str() == Some("英语（美国）")
                    && node["action"].as_str() == Some("menu:ime")
            })
        })
    });
    tap_ui_text(&compositor, &dump, "英语（美国）", 3);
    wait_for_json(&compositor, |dump| {
        dump["osk"]["current_ime"].as_str() == Some("keyboard-us")
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .all(|node| node["text"].as_str() != Some("英语（美国）"))
            })
    });
    assert!(
        scan_started.elapsed() < Duration::from_secs(3),
        "Fcitx input method switch waited behind the slow system-bus scan: {:?}",
        scan_started.elapsed()
    );
}

#[test]
fn switcher_shows_only_after_the_show_timer_and_then_stays_quiet() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _first = compositor
        .spawn_client(&client, &["--app-id", "neko.switcher-before"])
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.switcher-before")
        })
        .unwrap();
    let _second = compositor
        .spawn_client(&client, &["--app-id", "neko.switcher-after"])
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.switcher-after")
        })
        .unwrap();

    key_event(&compositor, "Alt_L", true);
    key_event(&compositor, "Tab", true);
    key_event(&compositor, "Tab", false);

    let early = wait_for_json(&compositor, |dump| {
        dump["switcher"]["active"].as_bool() == Some(true)
    });
    assert_eq!(early["switcher"]["visible"].as_bool(), Some(false));
    assert!(
        !has_switcher_surface(&early),
        "switcher surface appeared before the timer: {early:#?}"
    );
    assert!(
        !has_switcher_ui(&early),
        "switcher UI appeared before the timer: {early:#?}"
    );
    assert!(
        early["ui_stats"]["egui_paints"]
            .as_array()
            .is_some_and(|paints| paints
                .iter()
                .all(|paint| paint["kind"].as_str() != Some("Switcher"))),
        "switcher was painted before the timer: {early:#?}"
    );
    let early_stats = compositor.stats().unwrap();
    assert!(
        early_stats
            .armed_timers
            .iter()
            .any(|timer| timer == "SwitcherShow"),
        "SwitcherShow timer was not armed: {:?}",
        early_stats.armed_timers
    );

    compositor.clock_advance(149).unwrap();
    let before_timer = compositor.dump().unwrap();
    assert_eq!(before_timer["switcher"]["visible"].as_bool(), Some(false));
    assert!(!has_switcher_surface(&before_timer));
    assert!(!has_switcher_ui(&before_timer));

    compositor.clock_advance(1).unwrap();
    let shown = wait_for_json(&compositor, |dump| {
        dump["switcher"]["visible"].as_bool() == Some(true)
    });
    assert!(has_switcher_surface(&shown), "switcher surface missing");
    assert!(has_switcher_ui(&shown), "switcher UI missing");
    assert!(
        shown["ui_stats"]["egui_paints"]
            .as_array()
            .is_some_and(|paints| paints
                .iter()
                .any(|paint| paint["kind"].as_str() == Some("Switcher"))),
        "switcher was not painted after the timer: {shown:#?}"
    );
    let switcher = screenshot(&compositor, "switcher.png");
    save_artifact(&switcher, "switcher.png");
    let shown_paint_count =
        egui_paint_count(&shown, "Switcher").expect("switcher paint count missing after the timer");
    let shown_stats = compositor.stats().unwrap();
    assert!(
        !shown_stats
            .armed_timers
            .iter()
            .any(|timer| timer == "SwitcherShow"),
        "SwitcherShow timer was not disarmed: {:?}",
        shown_stats.armed_timers
    );

    compositor.clock_advance(2_000).unwrap();
    let after = compositor.dump().unwrap();
    let stats = compositor.stats().unwrap();
    assert!(
        stats
            .armed_timers
            .iter()
            .all(|timer| !timer.starts_with("UiRepaint(")),
        "switcher left a UiRepaint timer armed: {:?}",
        stats.armed_timers
    );
    assert_eq!(
        egui_paint_count(&after, "Switcher"),
        Some(shown_paint_count),
        "switcher repainted while idle: {shown:#?} -> {after:#?}"
    );

    let idle_before = compositor.stats().unwrap();
    std::thread::sleep(Duration::from_millis(250));
    let idle_after = compositor.stats().unwrap();
    assert!(
        idle_after.loop_iterations <= idle_before.loop_iterations + 1,
        "main loop advanced {} -> {} with a static switcher",
        idle_before.loop_iterations,
        idle_after.loop_iterations
    );
    assert!(
        idle_after
            .armed_timers
            .iter()
            .all(|timer| !timer.starts_with("UiRepaint(")),
        "switcher woke itself with a UiRepaint timer: {:?}",
        idle_after.armed_timers
    );
    let idle_dump = compositor.dump().unwrap();
    assert_eq!(
        egui_paint_count(&idle_dump, "Switcher"),
        Some(shown_paint_count),
        "switcher repainted during the idle window: {shown:#?} -> {idle_dump:#?}"
    );

    key_event(&compositor, "Alt_L", false);
    wait_for_json(&compositor, |dump| {
        dump["switcher"]["active"].as_bool() == Some(false)
    });
}

fn has_switcher_surface(dump: &serde_json::Value) -> bool {
    dump["ui_stats"]["surfaces"]
        .as_array()
        .is_some_and(|surfaces| {
            surfaces
                .iter()
                .any(|surface| surface["kind"].as_str() == Some("Switcher"))
        })
}

fn has_switcher_ui(dump: &serde_json::Value) -> bool {
    dump["ui"].as_array().is_some_and(|nodes| {
        nodes.iter().any(|node| {
            node["layer"].as_str() == Some("Switcher")
                && node["action"].as_str() == Some("switcher.select")
        })
    })
}

fn egui_paint_count(dump: &serde_json::Value, kind: &str) -> Option<u64> {
    dump["ui_stats"]["egui_paints"]
        .as_array()
        .and_then(|paints| {
            paints
                .iter()
                .find(|paint| paint["kind"].as_str() == Some(kind))
        })
        .and_then(|paint| paint["paints"].as_u64())
}

fn assert_surface_stays_idle(compositor: &Compositor, kind: &str, context: &str) {
    compositor.clock_advance(2_000).unwrap();
    let before = compositor.stats().unwrap();
    let paints_before = compositor
        .dump()
        .ok()
        .and_then(|dump| egui_paint_count(&dump, kind));
    std::thread::sleep(Duration::from_millis(250));
    let after = compositor.stats().unwrap();
    assert!(
        after.loop_iterations <= before.loop_iterations + 3,
        "{context}: main loop advanced {} -> {}",
        before.loop_iterations,
        after.loop_iterations
    );
    assert!(
        after
            .armed_timers
            .iter()
            .all(|timer| !timer.starts_with("UiRepaint(")),
        "{context}: UiRepaint timer armed: {:?}",
        after.armed_timers
    );
    if let Some(before) = paints_before {
        let after = compositor
            .dump()
            .ok()
            .and_then(|dump| egui_paint_count(&dump, kind));
        assert_eq!(
            after,
            Some(before),
            "{context}: egui surface repainted while idle"
        );
    }
}

#[test]
fn control_center_and_notification_center_are_quiet_when_open_and_closed() {
    let compositor = Compositor::start(&[]).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|node| node["action"] == "control-center"))
    });
    tap_ui_action(&compositor, &dump, "control-center", 0.5, 0);
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    assert_surface_stays_idle(&compositor, "ControlCenter", "open control center");
    let shot = screenshot(&compositor, "control-center-open.png");
    save_artifact(&shot, "control-center-open.png");

    key_event(&compositor, "Escape", true);
    key_event(&compositor, "Escape", false);
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    assert_surface_stays_idle(&compositor, "TopBar", "closed control center");

    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|node| node["action"] == "clock"))
    });
    tap_ui_action(&compositor, &dump, "clock", 0.5, 1);
    advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(true)
            && dump["notification_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    assert_surface_stays_idle(
        &compositor,
        "NotificationCenter",
        "open notification center",
    );
    let shot = screenshot(&compositor, "notification-center-open.png");
    save_artifact(&shot, "notification-center-open.png");

    let dump = compositor.dump().unwrap();
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "NotificationCenter")
        .unwrap();
    let x = panel["rect"]["x"].as_f64().unwrap() - 8.0;
    let y = panel["rect"]["y"].as_f64().unwrap() + 24.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 3, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 3 })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "NotificationCenter")
                })
    });
    assert_surface_stays_idle(&compositor, "TopBar", "closed notification center");
}

#[test]
fn window_list_is_quiet_when_open_and_closed() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _first = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.window-list-quiet",
                "--title",
                "Window List Quiet",
                "--color",
                "80,120,220,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.window-list-quiet")
        })
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "WindowList")
                })
    });
    assert_surface_stays_idle(&compositor, "WindowList", "open window list");
    let shot = screenshot(&compositor, "window-list.png");
    save_artifact(&shot, "window-list.png");

    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Canvas,
        ))
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress <= 0.01)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "WindowList")
                })
    });
    assert_surface_stays_idle(&compositor, "TopBar", "closed window list");
}

#[test]
fn fullscreen_status_bar_reveals_temporarily() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.fullscreen",
                "--fullscreen",
                "--size",
                "640x480",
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
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        let visible = dump["ui"].as_array().unwrap().iter().any(|node| {
            node["layer"].as_str() == Some("TopBar") && node["visible"].as_bool() == Some(true)
        });
        if !visible {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "status bar remained visible in fullscreen"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down {
            slot: 2,
            x: 320.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Motion {
            slot: 2,
            x: 320.0,
            y: 60.0,
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.dump().unwrap();
        let visible = dump["ui"].as_array().unwrap().iter().any(|node| {
            node["layer"].as_str() == Some("TopBar") && node["visible"].as_bool() == Some(true)
        });
        if visible {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "status bar did not reveal from the top edge"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 2 })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        compositor.clock_advance(3_100).unwrap();
        let dump = compositor.dump().unwrap();
        let visible = dump["ui"].as_array().unwrap().iter().any(|node| {
            node["layer"].as_str() == Some("TopBar") && node["visible"].as_bool() == Some(true)
        });
        if !visible {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "revealed status bar did not hide after three seconds"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn autostart_receives_session_environment() {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("environment.txt");
    let script = dir.path().join("autostart.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nenv > '{}.tmp' && mv '{}.tmp' '{}'\n",
            report.display(),
            report.display(),
            report.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();
    }
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[output.internal]\ntransform = \"normal\"\n\n\
             [xwayland]\nenable = false\n\n[[autostart]]\ncommand = [\"{}\"]\n",
            script.display()
        ),
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(environment) = std::fs::read_to_string(&report) {
            for expected in [
                "WAYLAND_DISPLAY=",
                "XDG_CURRENT_DESKTOP=nekoland",
                "XDG_SESSION_TYPE=wayland",
                "NEKOLAND_SOCKET=",
            ] {
                assert!(
                    environment.lines().any(|line| line.starts_with(expected)),
                    "autostart environment missing {expected}: {environment}"
                );
            }
            assert!(
                environment
                    .lines()
                    .any(|line| line.starts_with("NEKOLAND_SOCKET=") && line.ends_with(".sock"))
            );
            let _ = compositor;
            return;
        }
        assert!(
            Instant::now() < deadline,
            "autostart did not run: {}",
            report.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

const ENV_PROBE: &str = r#"#!/bin/sh
for name in "$@"; do
  eval "value=\${$name-<unset>}"
  printf '%s=%s\n' "$name" "$value"
done
"#;

fn write_probe(dir: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let probe = dir.join("env-probe.sh");
    std::fs::write(&probe, ENV_PROBE).unwrap();
    let mut permissions = std::fs::metadata(&probe).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&probe, permissions).unwrap();
    probe
}

fn write_wrapper(dir: &Path, name: &str, report: &Path, variables: &[&str]) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let wrapper = dir.join(name);
    let report_tmp = report.with_extension("tmp");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n'{}' {} > '{}'\nmv '{}' '{}'\n",
            dir.join("env-probe.sh").display(),
            variables.join(" "),
            report_tmp.display(),
            report_tmp.display(),
            report.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&wrapper).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&wrapper, permissions).unwrap();
    wrapper
}

fn wait_for_file(path: &Path, what: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(Instant::now() < deadline, "{what} did not produce {path:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::read_to_string(path).unwrap()
}

/// 09 §7: `[env]` and an explicit `ui.cursor_size` reach children.
#[test]
fn spawn_children_receive_env_and_cursor_settings() {
    let dir = tempfile::tempdir().unwrap();
    write_probe(dir.path());
    let report = dir.path().join("spawn-env.txt");
    let wrapper = write_wrapper(
        dir.path(),
        "spawn-wrapper.sh",
        &report,
        &[
            "NEKOLAND_TEST_ENV",
            "XCURSOR_SIZE",
            "WAYLAND_DISPLAY",
            "NEKOLAND_SOCKET",
        ],
    );
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "autostart = []\n\n\
         [output.internal]\ntransform = \"normal\"\n\n\
         [xwayland]\nenable = false\n\n\
         [env]\nNEKOLAND_TEST_ENV = \"from-config\"\n\n\
         [ui]\ncursor_size = 32\n",
    )
    .unwrap();
    let environment = [
        ("XCURSOR_SIZE".to_owned(), "48".to_owned()),
        ("NEKOLAND_TEST_ENV".to_owned(), "from-parent".to_owned()),
    ];
    let compositor = Compositor::start_with_env(
        &["--config", config.to_str().unwrap()],
        "640x480@60",
        &environment,
    )
    .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Spawn {
            argv: vec![wrapper.to_string_lossy().into_owned()],
        })
        .unwrap();
    let child_env = wait_for_file(&report, "spawn");
    assert!(
        child_env
            .lines()
            .any(|line| line == "NEKOLAND_TEST_ENV=from-config"),
        "[env] must override the inherited value: {child_env}"
    );
    assert!(
        child_env.lines().any(|line| line == "XCURSOR_SIZE=32"),
        "explicit cursor_size must be injected: {child_env}"
    );
    assert!(
        child_env
            .lines()
            .any(|line| line.starts_with("WAYLAND_DISPLAY="))
            && child_env
                .lines()
                .any(|line| line.starts_with("NEKOLAND_SOCKET=")),
        "compositor variables missing: {child_env}"
    );
}

#[test]
fn unconfigured_cursor_size_keeps_the_parent_value() {
    let dir = tempfile::tempdir().unwrap();
    write_probe(dir.path());
    let report = dir.path().join("spawn-cursor.txt");
    let wrapper = write_wrapper(dir.path(), "spawn-wrapper.sh", &report, &["XCURSOR_SIZE"]);
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "autostart = []\n\n[output.internal]\ntransform = \"normal\"\n\n[xwayland]\nenable = false\n",
    )
    .unwrap();
    let environment = [("XCURSOR_SIZE".to_owned(), "48".to_owned())];
    let compositor = Compositor::start_with_env(
        &["--config", config.to_str().unwrap()],
        "640x480@60",
        &environment,
    )
    .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Spawn {
            argv: vec![wrapper.to_string_lossy().into_owned()],
        })
        .unwrap();
    // The probe writes atomically; `wait_for_file` can still see the empty
    // file between creation and the rename, so poll for content.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let child_env = std::fs::read_to_string(&report).unwrap_or_default();
        if !child_env.trim().is_empty() {
            assert!(
                child_env.trim() == "XCURSOR_SIZE=48",
                "unconfigured cursor_size must preserve the parent value: {child_env}"
            );
            break;
        }
        assert!(Instant::now() < deadline, "spawn produced no environment");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn autostart_entry_env_layers_over_session_env_without_display() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("autostart-env.txt");
    let reporter = dir.path().join("autostart-env.sh");
    std::fs::write(
        &reporter,
        format!(
            "#!/bin/sh\n\
             printf 'AUTO_A=%s\\nAUTO_B=%s\\nDISPLAY=%s\\n' \
             \"${{AUTO_A-<unset>}}\" \"${{AUTO_B-<unset>}}\" \"${{DISPLAY-<unset>}}\" \
             > '{}.tmp'\n\
             mv '{}.tmp' '{}'\n",
            report.display(),
            report.display(),
            report.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&reporter).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&reporter, permissions).unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[output.internal]\ntransform = \"normal\"\n\n\
             [xwayland]\nenable = false\n\n\
             [env]\nAUTO_A = \"session\"\nAUTO_B = \"session\"\n\n\
             [[autostart]]\ncommand = [\"{}\"]\n\
             [autostart.env]\nAUTO_A = \"entry\"\n",
            reporter.display()
        ),
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    let autostart_env = wait_for_file(&report, "autostart");
    assert!(
        autostart_env.contains("AUTO_A=entry"),
        "entry env must win over [env]: {autostart_env}"
    );
    assert!(
        autostart_env.contains("AUTO_B=session"),
        "[env] keys must reach autostart: {autostart_env}"
    );
    assert!(
        autostart_env.contains("DISPLAY=<unset>"),
        "autostart must not receive DISPLAY before XWayland: {autostart_env}"
    );
    // Without `[xwayland].enable` the compositor does not run XWayland at
    // all, and the autostart environment above proves no `DISPLAY` leaked.
    assert!(
        compositor.dump().unwrap()["xwayland"].is_null(),
        "autostart triggered XWayland"
    );
}

/// 09 §7: reloading `[env]` affects processes spawned afterwards.
#[test]
fn reloaded_env_reaches_later_spawns() {
    let dir = tempfile::tempdir().unwrap();
    write_probe(dir.path());
    let first_report = dir.path().join("first.txt");
    let second_report = dir.path().join("second.txt");
    let first_wrapper = write_wrapper(
        dir.path(),
        "spawn-first.sh",
        &first_report,
        &["NEKOLAND_TEST_ENV"],
    );
    let second_wrapper = write_wrapper(
        dir.path(),
        "spawn-second.sh",
        &second_report,
        &["NEKOLAND_TEST_ENV"],
    );
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "autostart = []\n\n[output.internal]\ntransform = \"normal\"\n\n\
         [xwayland]\nenable = false\n\n[env]\nNEKOLAND_TEST_ENV = \"before\"\n",
    )
    .unwrap();
    let compositor = Compositor::start(&["--config", config.to_str().unwrap()]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Spawn {
            argv: vec![first_wrapper.to_string_lossy().into_owned()],
        })
        .unwrap();
    assert!(wait_for_file(&first_report, "first spawn").trim() == "NEKOLAND_TEST_ENV=before");
    std::fs::write(
        &config,
        "autostart = []\n\n[output.internal]\ntransform = \"normal\"\n\n\
         [xwayland]\nenable = false\n\n[env]\nNEKOLAND_TEST_ENV = \"after\"\n",
    )
    .unwrap();
    compositor.msg(nekoland_ipc::Command::ReloadConfig).unwrap();
    compositor
        .wait_until(
            |dump| dump["config"]["env"]["NEKOLAND_TEST_ENV"] == "after",
            Duration::from_secs(5),
        )
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Spawn {
            argv: vec![second_wrapper.to_string_lossy().into_owned()],
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let child_env = std::fs::read_to_string(&second_report).unwrap_or_default();
        if !child_env.trim().is_empty() {
            assert!(
                child_env.trim() == "NEKOLAND_TEST_ENV=after",
                "reloaded [env] did not reach the next spawn: {child_env}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "second spawn produced no environment"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn rotation_lock_stops_orientation_and_releases_sensor() {
    let dbus = DbusMock::start().unwrap();
    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !control_value(&dbus.address, &["AccelerometerClaimed"]).contains("true") {
        assert!(Instant::now() < deadline, "accelerometer was not claimed");
        std::thread::sleep(Duration::from_millis(10));
    }
    compositor
        .msg(nekoland_ipc::Command::RotationLock { on: true })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !control_value(&dbus.address, &["AccelerometerClaimed"]).contains("false") {
        assert!(
            Instant::now() < deadline,
            "rotation lock did not release the accelerometer"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    control(&dbus.address, &["SetOrientation", "s", "left-up"]);
    compositor.clock_advance(300).unwrap();
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs[0].transform, "normal");

    compositor
        .msg(nekoland_ipc::Command::RotationLock { on: false })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !control_value(&dbus.address, &["AccelerometerClaimed"]).contains("true") {
        assert!(
            Instant::now() < deadline,
            "unlocking rotation did not reclaim the accelerometer"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    control(&dbus.address, &["SetOrientation", "s", "right-up"]);
    compositor
        .wait_for_outputs(|outputs| outputs[0].transform == "270")
        .unwrap();
}

#[test]
fn powered_off_compositor_is_quiet_for_sixty_seconds() {
    use std::collections::HashMap;

    let compositor = Compositor::start(&["--clock", "real"]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Tap),
        ))
        .unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power"]["state"].as_str() == Some("Off")
    });
    std::thread::sleep(Duration::from_millis(500));
    let before = compositor.stats().unwrap();
    assert!(
        before.armed_timers.is_empty(),
        "powered off timer set: {:?}",
        before.armed_timers
    );
    std::thread::sleep(Duration::from_secs(60));
    let after = compositor.stats().unwrap();
    assert!(
        after.loop_iterations <= before.loop_iterations + 2,
        "main loop advanced {} -> {} while powered off",
        before.loop_iterations,
        after.loop_iterations
    );
    assert!(
        after.armed_timers.is_empty(),
        "powered off timer set: {:?}",
        after.armed_timers
    );
    let totals = |stats: &nekoland_ipc::Stats| {
        let mut result = HashMap::<(u32, String), u64>::new();
        for thread in &stats.threads {
            *result.entry((thread.tid, thread.name.clone())).or_default() +=
                thread.voluntary_ctxt_switches;
        }
        result
    };
    let before_threads = totals(&before);
    let after_threads = totals(&after);
    for ((tid, name), switches) in &before_threads {
        let current = after_threads
            .get(&(*tid, name.clone()))
            .copied()
            .unwrap_or(0);
        let allowed = if *tid == compositor.pid() { 2 } else { 0 };
        assert!(
            current <= switches + allowed,
            "thread {tid} ({name}) woke while powered off: {switches} -> {current}"
        );
    }
}

#[test]
fn stale_xdg_session_id_falls_back_to_the_active_local_session() {
    let dbus = DbusMock::start().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let backlight = temp.path().join("backlight");
    std::fs::create_dir(&backlight).unwrap();
    std::fs::write(backlight.join("type"), "firmware\n").unwrap();
    std::fs::write(backlight.join("max_brightness"), "100\n").unwrap();
    std::fs::write(backlight.join("brightness"), "50\n").unwrap();
    let mut environment: Vec<(String, String)> = dbus
        .compositor_env()
        .into_iter()
        .chain([("XDG_SESSION_ID".to_owned(), "999".to_owned())])
        .collect();
    environment.push((
        "NEKOLAND_TEST_BACKLIGHT".to_owned(),
        backlight.to_string_lossy().into_owned(),
    ));
    let compositor = Compositor::start_with_env(&[], "640x480@60", &environment).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["backlight"]["available"].as_bool() == Some(true)
    });
    compositor.inject_key("XF86MonBrightnessDown").unwrap();
    compositor.clock_advance(16).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let value = control_value(&dbus.address, &["Brightness"]);
        if value != "u 50" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "SetBrightness did not use the recovered local session"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn launchpad_composites_theme_icons_above_the_panel_and_centers_names() {
    let data = tempfile::tempdir().unwrap();
    let applications = data.path().join("applications");
    let icons = data.path().join("icons/hicolor/scalable/apps");
    std::fs::create_dir_all(&applications).unwrap();
    std::fs::create_dir_all(&icons).unwrap();
    std::fs::write(
        applications.join("demo.desktop"),
        "[Desktop Entry]\nType=Application\nName=Demo\nIcon=demo\nExec=true\n",
    )
    .unwrap();
    std::fs::write(
        icons.join("demo.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><circle cx="40" cy="40" r="36" fill="lime"/></svg>"#,
    )
    .unwrap();
    let compositor = Compositor::start_with_env(
        &[],
        "1200x800@60:touch",
        &[(
            "XDG_DATA_DIRS".to_owned(),
            data.path().display().to_string(),
        )],
    )
    .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["launchpad"]["progress"]
            .as_f64()
            .is_some_and(|value| value >= 0.999)
            && dump["ui_cache"]["icon_bytes"]
                .as_u64()
                .is_some_and(|bytes| bytes > 0)
            && dump["ui"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["text"] == "Demo")
    });
    compositor.clock_advance(500).unwrap();
    let app = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["text"] == "Demo")
        .unwrap();
    let rect = &app["icon_rect"];
    let left = rect["x"].as_u64().unwrap() as usize;
    let top = rect["y"].as_u64().unwrap() as usize;
    let size = rect["width"].as_u64().unwrap() as usize;
    let center = left + size / 2;
    let path = screenshot(&compositor, "launchpad-demo.png");
    save_artifact(&path, "launchpad-demo.png");
    let (width, _, pixels) = common::read_png(&path).unwrap();
    let pixel = |column, row| {
        let offset: usize = (row * width as usize + column) * 4;
        &pixels[offset..offset + 3]
    };
    let color = pixel(center, top + size / 2);
    assert!(
        color[1] > 230 && color[0] < 30 && color[2] < 30,
        "icon center {color:?}"
    );
    assert_eq!(pixel(left + 5, top + 5), pixel(left - 5, top + 5));
    let label: Vec<_> = (center - 72..center + 72)
        .filter(|column| (top + size..top + size + 28).any(|row| pixel(*column, row)[0] > 170))
        .collect();
    assert!(!label.is_empty());
    let midpoint = (label[0] + label[label.len() - 1]) / 2;
    assert!(
        midpoint.abs_diff(center) <= 2,
        "label {midpoint}, icon {center}"
    );
}

#[test]
fn menu_release_starts_launchpad_without_another_event() {
    for clock in ["manual", "real"] {
        assert_menu_release_starts_launchpad(clock);
    }
}

fn assert_menu_release_starts_launchpad(clock: &str) {
    let compositor = Compositor::start(&["--clock", clock]).unwrap();
    let bar = wait_for_json(&compositor, |dump| {
        dump["ui"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|node| node["action"] == "system"))
    });
    let tap = |(x, y)| {
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 0, x, y })
            .unwrap();
        std::thread::sleep(Duration::from_millis(90));
        compositor
            .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
            .unwrap();
    };
    tap(ui_action_location(&bar, "system", None, 0.5));
    let menu = wait_for_json(&compositor, |dump| {
        dump["ui"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|node| node["text"] == "Launchpad"))
    });
    tap(ui_action_location(
        &menu,
        "menu:system",
        Some("Launchpad"),
        0.5,
    ));
    std::thread::sleep(Duration::from_millis(180));
    let first = compositor.dump().unwrap();
    assert_eq!(first["launchpad"]["open"], true);
    assert!(first["launchpad"]["progress"].as_f64().unwrap() > 0.0);
}

#[test]
fn control_center_finishes_without_another_event() {
    use nekoland_ipc::TouchCommand::{Down, Motion, Up};

    let compositor = Compositor::start_with_output(&["--clock", "real"], "640x480@120").unwrap();
    for event in [
        Down {
            slot: 0,
            x: 320.0,
            y: 4.0,
        },
        Motion {
            slot: 0,
            x: 320.0,
            y: 240.0,
        },
        Up { slot: 0 },
    ] {
        compositor.inject_touch(event).unwrap();
    }
    std::thread::sleep(Duration::from_millis(750));
    let opened = compositor.dump().unwrap();
    assert_eq!(opened["control_center"]["progress"], 1.0);
    compositor
        .inject_touch(Down {
            slot: 0,
            x: 30.0,
            y: 200.0,
        })
        .unwrap();
    compositor.inject_touch(Up { slot: 0 }).unwrap();
    std::thread::sleep(Duration::from_millis(750));
    let closed = compositor.dump().unwrap();
    assert_eq!(closed["control_center"]["open"], false);
    assert_eq!(closed["control_center"]["progress"], 0.0);
    assert!(
        closed["ui_stats"]["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .all(|surface| surface["kind"] != "ControlCenter")
    );
    assert!(
        compositor
            .stats()
            .unwrap()
            .armed_timers
            .iter()
            .all(|timer| !timer.contains("VBlank"))
    );
}

#[test]
fn launchpad_open_animation_settles_and_stays_quiet() {
    let compositor = Compositor::start(&["--clock", "real"]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let before = compositor.stats().unwrap();
    let rendered_before = before
        .frames
        .values()
        .map(|frame| frame.rendered)
        .sum::<u64>();
    std::thread::sleep(Duration::from_secs(2));
    let after = compositor.stats().unwrap();
    let rendered_after = after
        .frames
        .values()
        .map(|frame| frame.rendered)
        .sum::<u64>();
    assert!(
        rendered_after <= rendered_before + 2,
        "launchpad kept rendering after its animation: {rendered_before} -> {rendered_after}"
    );
    assert!(
        after.loop_iterations <= before.loop_iterations + 3,
        "main loop advanced {} -> {} with an idle launchpad",
        before.loop_iterations,
        after.loop_iterations
    );
}

#[test]
fn launchpad_is_quiet_after_close() {
    let compositor = Compositor::start(&["--clock", "real"]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let shot = screenshot(&compositor, "launchpad.png");
    save_artifact(&shot, "launchpad.png");
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Hide,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let before = compositor.stats().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let after = compositor.stats().unwrap();
    assert!(
        after.loop_iterations <= before.loop_iterations + 3,
        "main loop advanced {} -> {} after closing the launchpad",
        before.loop_iterations,
        after.loop_iterations
    );
    assert!(
        after
            .armed_timers
            .iter()
            .all(|timer| !timer.starts_with("UiRepaint(")),
        "closed launchpad left a UiRepaint timer: {:?}",
        after.armed_timers
    );
}

#[test]
fn egui_refactor_artifacts_cover_all_panels_at_both_scales() {
    let dbus = DbusMock::start().unwrap();

    let compositor = Compositor::start_with_env(&[], "640x480@60", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
            && dump["osk"]["ime_group"]
                .as_array()
                .is_some_and(|entries| entries.len() == 2)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });
    let top_bar = screenshot(&compositor, "top-bar.png");
    save_artifact(&top_bar, "top-bar.png");
    artifact_has_pixels(&top_bar, 2_000);

    let dump = compositor.dump().unwrap();
    let cc_button = dump["ui"]
        .as_array()
        .and_then(|nodes| {
            nodes.iter().find(|node| {
                node["layer"] == "TopBar" && node["action"].as_str() == Some("control-center")
            })
        })
        .unwrap();
    let rect = &cc_button["rect"];
    let x = rect["x"].as_i64().unwrap() as f64 + rect["width"].as_i64().unwrap() as f64 / 2.0;
    let y = rect["y"].as_i64().unwrap() as f64 + rect["height"].as_i64().unwrap() as f64 / 2.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "control-center-main.png", &rect);
    tap_ui_action(&compositor, &dump, "control-center.page", 0.9, 5);
    let dump = advance_until_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Network")
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "control-center-network.png", &rect);
    tap_ui_action(&compositor, &dump, "control-center.back", 0.5, 6);
    let dump = advance_until_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Main")
    });
    tap_ui_action_matching(
        &compositor,
        &dump,
        "control-center.page",
        Some("蓝牙"),
        0.9,
        7,
    );
    compositor.clock_advance(16).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Bluetooth")
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "control-center-bluetooth.png", &rect);
    compositor.inject_key("Escape").unwrap();
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });

    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "system", 0.5, 8);
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("menu:system"))
        })
    });
    let menu_rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Menu")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "menu-system.png", &menu_rect);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| dump["top_bar_menu"]["open"].is_null());

    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "wifi", 0.5, 2);
    let dump = advance_until_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("Wifi")
            && dump["osk"]["ime_group"]
                .as_array()
                .is_some_and(|entries| entries.len() == 2)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "Menu"))
    });
    tap_ui_text(&compositor, &dump, "Other", 3);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["password_ssid"].as_str() == Some("Other")
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .any(|node| node["action"].as_str() == Some("wifi.password"))
            })
    });
    let menu_rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Menu")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "menu-wifi-password.png", &menu_rect);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| dump["top_bar_menu"]["open"].is_null());

    let unavailable = Compositor::start(&[]).unwrap();
    wait_for_json(&unavailable, |dump| {
        dump["system"]["network"]["available"].as_bool() == Some(false)
            && dump["system"]["bluetooth"]["available"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });
    let dump = unavailable.dump().unwrap();
    tap_ui_action(&unavailable, &dump, "control-center", 0.5, 9);
    let dump = advance_until_json(&unavailable, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&unavailable, "control-center-unavailable.png", &rect);

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Press),
        ))
        .unwrap();
    compositor.clock_advance(900).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(true)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "PowerDialog")
                })
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Release),
        ))
        .unwrap();
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "PowerDialog")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "PowerDialog", 1.0);
    page_screenshot(&compositor, "power-dialog.png", &rect);
    tap_ui_action_matching(
        &compositor,
        &dump,
        "power-dialog.action",
        Some("关机"),
        0.5,
        9,
    );
    let dump = advance_until_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(true)
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes.iter().any(|node| {
                    node["visible"].as_bool() == Some(true)
                        && node["action"].as_str() == Some("power-dialog.confirm")
                })
            })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "PowerDialog")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "PowerDialog", 1.0);
    page_screenshot(&compositor, "power-dialog-confirm.png", &rect);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(false)
    });

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Tap {
                key: "XF86AudioRaiseVolume".to_owned(),
            }),
        ))
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["osd"]["visible"].as_bool() == Some(true)
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Osd")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "Osd", 1.0);
    // The OSD rect must settle on the painted panel height.  The shell's
    // pre-paint estimate reserves extra rows and must not survive into the
    // composed surface, or the bottom row is stretched.
    let settled = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| {
                surfaces
                    .iter()
                    .find(|surface| surface["kind"] == "Osd")
                    .is_some_and(|surface| {
                        let rect = &surface["rect"];
                        let pixels = &surface["pixels"];
                        pixels[0].as_u64() == Some(rect["width"].as_u64().unwrap())
                            && pixels[1].as_u64() == Some(rect["height"].as_u64().unwrap())
                    })
            })
    });
    assert_surface_texture_matches_rect(&settled, "Osd", 1.0);
    page_screenshot(&compositor, "osd.png", &rect);
    advance_until_json(&compositor, |dump| {
        dump["osd"]["visible"].as_bool() == Some(false)
    });

    wait_for_bus_name(&dbus.address, "org.freedesktop.Notifications");
    notify(
        &dbus.address,
        "Build complete",
        "All milestones are green",
        "",
        1,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(true)
            && dump["notifications"]["items"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "Banner"))
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Banner")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "notification-banner.png", &rect);
    advance_until_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(false)
    });
    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "clock", 0.5, 10);
    let dump = advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(true)
            && dump["notification_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["notifications"]["banner"].as_bool() == Some(false)
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "NotificationCenter")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "notification-center.png", &rect);
    let dump = compositor.dump().unwrap();
    tap_ui_text(&compositor, &dump, "勿扰模式", 11);
    advance_until_json(&compositor, |dump| {
        dump["system"]["do_not_disturb"].as_bool() == Some(true)
    });
    let dump = compositor.dump().unwrap();
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "NotificationCenter")
        .unwrap();
    let x = panel["rect"]["x"].as_f64().unwrap() - 8.0;
    let y = panel["rect"]["y"].as_f64().unwrap() + 24.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 12, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 12 })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "NotificationCenter")
                })
    });

    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _first = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.artifacts",
                "--title",
                "A window title that is intentionally much longer than the bar and must truncate cleanly without covering the window buttons",
                "--color",
                "80,140,220,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.artifacts")
        })
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| {
                surfaces
                    .iter()
                    .any(|surface| surface["kind"].as_str() == Some("TitleBar"))
            })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "title-bar-long.png", &rect);
    let _second = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.artifacts.second",
                "--title",
                "Second window for the switcher artifact",
                "--color",
                "220,140,80,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.artifacts.second")
        })
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["launchpad"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress >= 0.99)
    });
    let dump = compositor.dump().unwrap();
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Launchpad")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "Launchpad", 1.0);
    page_screenshot(&compositor, "launchpad.png", &rect);
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Hide,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(false)
    });

    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "WindowList")
                })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "WindowList")
        .unwrap()["rect"]
        .clone();
    page_screenshot(&compositor, "window-list.png", &rect);
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Canvas,
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress <= 0.01)
    });

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Press {
                key: "Alt_L".to_owned(),
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Press {
                key: "Tab".to_owned(),
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Release {
                key: "Tab".to_owned(),
            }),
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor.clock_advance(150).unwrap();
    let dump = wait_for_json(&compositor, has_switcher_surface);
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Switcher")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "Switcher", 1.0);
    page_screenshot(&compositor, "switcher.png", &rect);
    let path = compositor.runtime_dir().join("switcher-panel.png");
    page_screenshot(&compositor, "switcher-panel.png", &rect);
    crop_artifact(&path, "switcher-panel.png", &rect, 1.0);
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Release {
                key: "Alt_L".to_owned(),
            }),
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["switcher"]["active"].as_bool() == Some(false)
    });
    let _ = (_first, _second);
}

#[test]
fn egui_refactor_artifacts_cover_all_panels_at_one_and_a_half_scale() {
    let dbus = DbusMock::start().unwrap();
    let compositor =
        Compositor::start_with_env(&[], "960x720@60:1.5", &dbus.compositor_env()).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["network"]["connected"].as_str() == Some("Nekoland")
            && dump["osk"]["ime_group"]
                .as_array()
                .is_some_and(|entries| entries.len() == 2)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });
    let top_bar = screenshot(&compositor, "top-bar-1.5x.png");
    save_artifact(&top_bar, "top-bar-1.5x.png");
    artifact_has_pixels(&top_bar, 2_000);

    let dump = compositor.dump().unwrap();
    let cc_button = dump["ui"]
        .as_array()
        .and_then(|nodes| {
            nodes.iter().find(|node| {
                node["layer"] == "TopBar" && node["action"].as_str() == Some("control-center")
            })
        })
        .unwrap();
    let rect = &cc_button["rect"];
    let x = rect["x"].as_i64().unwrap() as f64 + rect["width"].as_i64().unwrap() as f64 / 2.0;
    let y = rect["y"].as_i64().unwrap() as f64 + rect["height"].as_i64().unwrap() as f64 / 2.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "control-center-main-1.5x.png", &rect, 1.5);
    tap_ui_action(&compositor, &dump, "control-center.page", 0.9, 5);
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["system"]["page"].as_str() == Some("Network")
    });
    let dump = compositor.dump().unwrap();
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "control-center-network-1.5x.png", &rect, 1.5);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });

    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "wifi", 0.5, 2);
    let dump = advance_until_json(&compositor, |dump| {
        dump["top_bar_menu"]["open"].as_str() == Some("Wifi")
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "Menu"))
    });
    tap_ui_text(&compositor, &dump, "Other", 3);
    let dump = wait_for_json(&compositor, |dump| {
        dump["system"]["password_ssid"].as_str() == Some("Other")
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes
                    .iter()
                    .any(|node| node["action"].as_str() == Some("wifi.password"))
            })
    });
    let menu_rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Menu")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "menu-wifi-password-1.5x.png", &menu_rect, 1.5);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| dump["top_bar_menu"]["open"].is_null());

    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "system", 0.5, 8);
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("menu:system"))
        })
    });
    let menu_rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Menu")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "menu-system-1.5x.png", &menu_rect, 1.5);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| dump["top_bar_menu"]["open"].is_null());

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Press),
        ))
        .unwrap();
    compositor.clock_advance(900).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(true)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "PowerDialog")
                })
    });
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::PowerButton(nekoland_ipc::PowerButtonCommand::Release),
        ))
        .unwrap();
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "PowerDialog")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "PowerDialog", 1.5);
    scaled_page_screenshot(&compositor, "power-dialog-1.5x.png", &rect, 1.5);
    tap_ui_action_matching(
        &compositor,
        &dump,
        "power-dialog.action",
        Some("关机"),
        0.5,
        9,
    );
    let dump = advance_until_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(true)
            && dump["ui"].as_array().is_some_and(|nodes| {
                nodes.iter().any(|node| {
                    node["visible"].as_bool() == Some(true)
                        && node["action"].as_str() == Some("power-dialog.confirm")
                })
            })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "PowerDialog")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "PowerDialog", 1.5);
    scaled_page_screenshot(&compositor, "power-dialog-confirm-1.5x.png", &rect, 1.5);
    compositor.inject_key("Escape").unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["power_menu"]["open"].as_bool() == Some(false)
    });

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Tap {
                key: "XF86AudioRaiseVolume".to_owned(),
            }),
        ))
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["osd"]["visible"].as_bool() == Some(true)
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Osd")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "Osd", 1.5);
    let settled = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| {
                surfaces
                    .iter()
                    .find(|surface| surface["kind"] == "Osd")
                    .is_some_and(|surface| {
                        let rect = &surface["rect"];
                        let pixels = &surface["pixels"];
                        let width = (rect["width"].as_f64().unwrap() * 1.5).round() as u64;
                        let height = (rect["height"].as_f64().unwrap() * 1.5).round() as u64;
                        pixels[0].as_u64() == Some(width) && pixels[1].as_u64() == Some(height)
                    })
            })
    });
    assert_surface_texture_matches_rect(&settled, "Osd", 1.5);
    scaled_page_screenshot(&compositor, "osd-1.5x.png", &rect, 1.5);
    advance_until_json(&compositor, |dump| {
        dump["osd"]["visible"].as_bool() == Some(false)
    });

    wait_for_bus_name(&dbus.address, "org.freedesktop.Notifications");
    notify(
        &dbus.address,
        "Build complete",
        "All milestones are green",
        "",
        1,
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(true)
            && dump["notifications"]["items"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "Banner"))
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Banner")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "notification-banner-1.5x.png", &rect, 1.5);
    advance_until_json(&compositor, |dump| {
        dump["notifications"]["banner"].as_bool() == Some(false)
    });
    let dump = compositor.dump().unwrap();
    tap_ui_action(&compositor, &dump, "clock", 0.5, 10);
    let dump = advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(true)
            && dump["notification_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["notifications"]["banner"].as_bool() == Some(false)
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "NotificationCenter")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "notification-center-1.5x.png", &rect, 1.5);
    let dump = compositor.dump().unwrap();
    tap_ui_text(&compositor, &dump, "勿扰模式", 11);
    advance_until_json(&compositor, |dump| {
        dump["system"]["do_not_disturb"].as_bool() == Some(true)
    });
    let dump = compositor.dump().unwrap();
    let panel = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "NotificationCenter")
        .unwrap();
    let x = panel["rect"]["x"].as_f64().unwrap() - 8.0;
    let y = panel["rect"]["y"].as_f64().unwrap() + 24.0;
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Down { slot: 12, x, y })
        .unwrap();
    compositor
        .inject_touch(nekoland_ipc::TouchCommand::Up { slot: 12 })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["notification_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "NotificationCenter")
                })
    });

    let unavailable = Compositor::start_with_output(&[], "960x720@60:1.5").unwrap();
    wait_for_json(&unavailable, |dump| {
        dump["system"]["network"]["available"].as_bool() == Some(false)
            && dump["system"]["bluetooth"]["available"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });
    let dump = unavailable.dump().unwrap();
    tap_ui_action(&unavailable, &dump, "control-center", 0.5, 9);
    let dump = advance_until_json(&unavailable, |dump| {
        dump["control_center"]["open"].as_bool() == Some(true)
            && dump["control_center"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "ControlCenter")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(
        &unavailable,
        "control-center-unavailable-1.5x.png",
        &rect,
        1.5,
    );
    unavailable.inject_key("Escape").unwrap();
    advance_until_json(&unavailable, |dump| {
        dump["control_center"]["open"].as_bool() == Some(false)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    !surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "ControlCenter")
                })
    });
    let dump = unavailable.dump().unwrap();
    tap_ui_action(&unavailable, &dump, "system", 0.5, 13);
    let dump = wait_for_json(&unavailable, |dump| {
        dump["ui"].as_array().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node["action"].as_str() == Some("menu:system"))
        })
    });
    let menu_rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Menu")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&unavailable, "menu-system-1.5x.png", &menu_rect, 1.5);
    unavailable.inject_key("Escape").unwrap();
    unavailable.clock_advance(16).unwrap();
    wait_for_json(&unavailable, |dump| dump["top_bar_menu"]["open"].is_null());

    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _first = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.artifacts-scale",
                "--title",
                "A window title that is intentionally much longer than the bar and must truncate cleanly without covering the window buttons at fractional scale",
                "--color",
                "80,140,220,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.artifacts-scale")
        })
        .unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| {
                surfaces
                    .iter()
                    .any(|surface| surface["kind"].as_str() == Some("TitleBar"))
            })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "title-bar-long-1.5x.png", &rect, 1.5);
    let _second = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.artifacts-scale.second",
                "--title",
                "Second window for the fractional switcher artifact",
                "--color",
                "220,140,80,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.artifacts-scale.second")
        })
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    advance_until_json(&compositor, |dump| {
        dump["launchpad"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress >= 0.99)
    });
    let dump = compositor.dump().unwrap();
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Launchpad")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "Launchpad", 1.5);
    scaled_page_screenshot(&compositor, "launchpad-1.5x.png", &rect, 1.5);
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Hide,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(false)
    });

    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress >= 0.99)
            && dump["ui_stats"]["surfaces"]
                .as_array()
                .is_some_and(|surfaces| {
                    surfaces
                        .iter()
                        .any(|surface| surface["kind"] == "WindowList")
                })
    });
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "WindowList")
        .unwrap()["rect"]
        .clone();
    scaled_page_screenshot(&compositor, "window-list-1.5x.png", &rect, 1.5);
    let original = compositor.runtime_dir().join("window-list-1.5x.png");
    crop_artifact(&original, "window-list-panel-1.5x.png", &rect, 1.5);
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Canvas,
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress <= 0.01)
    });

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Press {
                key: "Alt_L".to_owned(),
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Press {
                key: "Tab".to_owned(),
            }),
        ))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Release {
                key: "Tab".to_owned(),
            }),
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor.clock_advance(150).unwrap();
    let dump = wait_for_json(&compositor, has_switcher_surface);
    let rect = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"] == "Switcher")
        .unwrap()["rect"]
        .clone();
    assert_surface_texture_covers_rect(&dump, "Switcher", 1.5);
    scaled_page_screenshot(&compositor, "switcher-1.5x.png", &rect, 1.5);
    let path = compositor.runtime_dir().join("switcher-panel-1.5x.png");
    scaled_page_screenshot(&compositor, "switcher-panel-1.5x.png", &rect, 1.5);
    crop_artifact(&path, "switcher-panel-1.5x.png", &rect, 1.5);
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Release {
                key: "Alt_L".to_owned(),
            }),
        ))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["switcher"]["active"].as_bool() == Some(false)
    });
    let _ = (_first, _second);
}

#[test]
fn launchpad_search_accepts_physical_keyboard_text() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["launchpad"]["open"].as_bool() == Some(true)
            && dump["launchpad"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
    });
    assert!(
        dump["launchpad"]["query"]
            .as_str()
            .is_some_and(str::is_empty)
    );

    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Key(nekoland_ipc::KeyCommand::Tap {
                key: "a".to_owned(),
            }),
        ))
        .unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["launchpad"]["query"].as_str() == Some("a")
    });
    assert_eq!(dump["launchpad"]["query"].as_str(), Some("a"));
}
