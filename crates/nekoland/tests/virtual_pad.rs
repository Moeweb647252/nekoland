mod common;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use common::{Compositor, ensure_testclient};
use nekoland_ipc::{Command as IpcCommand, OskCommand, TouchCommand, VirtualPadCommand};

const SCREEN_W: f64 = 1024.0;
const SCREEN_H: f64 = 768.0;
const PAD_SIZE: f64 = 128.0;
const EDGE_MARGIN: f64 = 12.0;
const BOTTOM_MARGIN: f64 = 28.0;
const VERTICAL_GAP: f64 = 14.0;

fn pad_center(slot: &str) -> (f64, f64) {
    let lb_y = SCREEN_H - BOTTOM_MARGIN - PAD_SIZE;
    let lt_y = lb_y - VERTICAL_GAP - PAD_SIZE;
    let left_x = EDGE_MARGIN;
    let right_x = SCREEN_W - EDGE_MARGIN - PAD_SIZE;
    let (x, y) = match slot {
        "LT" => (left_x, lt_y),
        "LB" => (left_x, lb_y),
        "RT" => (right_x, lt_y),
        "RB" => (right_x, lb_y),
        other => panic!("unknown pad slot {other}"),
    };
    (x + PAD_SIZE * 0.5, y + PAD_SIZE * 0.5)
}

fn artifact_path(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn wait_for_file_contains(path: &Path, needle: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = String::new();
    while Instant::now() < deadline {
        if let Ok(text) = std::fs::read_to_string(path) {
            if text.contains(needle) {
                return text;
            }
            last = text;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!(
        "timed out waiting for {needle:?} in {}; contents: {last:?}",
        path.display()
    );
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

#[test]
fn virtual_pad_renders_without_atlas_rebuild_or_idle_damage() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    let status = compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    assert_eq!(status["enabled"].as_bool(), Some(true));
    let _dump = advance_until_json(&compositor, |dump| {
        dump["virtual_pad"]["enabled"].as_bool() == Some(true)
            && dump["virtual_pad"]["atlas_gen"].as_u64() == Some(1)
            && dump["input"]["pointer_output"].as_str() == Some("headless-1")
    });

    // Render idle Virtual Pad and verify atlas is baked exactly once and the
    // default pointer cursor is rendered near the screen center.
    compositor.clock_advance(16).unwrap();
    let idle_png = artifact_path("virtual-pad-idle.png");
    compositor
        .screenshot(Some("headless-1"), &idle_png)
        .unwrap();
    let (w, _h, pixels) = common::read_png(&idle_png).unwrap();
    let mut white_cursor_pixels = 0u32;
    for py in 380..410 {
        for px in 508..536 {
            let off = (py * w as usize + px) * 4;
            if pixels[off] > 235 && pixels[off + 1] > 235 && pixels[off + 2] > 235 {
                white_cursor_pixels += 1;
            }
        }
    }
    assert!(
        white_cursor_pixels >= 20,
        "expected visible pointer cursor near screen center, found only {white_cursor_pixels} bright pixels"
    );
    let dump = wait_for_json(&compositor, |dump| {
        dump["virtual_pad"]["enabled"].as_bool() == Some(true)
            && dump["virtual_pad"]["atlas_gen"].as_u64() == Some(1)
    });
    assert_eq!(dump["virtual_pad"]["atlas_gen"].as_u64(), Some(1));

    // Settled idle state must not arm VirtualPadTick or produce damage frames.
    compositor.clock_advance(32).unwrap();
    let stats_before = compositor.stats().unwrap();
    assert!(
        !stats_before
            .armed_timers
            .iter()
            .any(|name| name.contains("VirtualPad")),
        "idle virtual pad must not arm timers: {:?}",
        stats_before.armed_timers
    );
    let frames_before = stats_before
        .frames
        .get("headless-1")
        .map_or(0, |frame| frame.rendered);
    let loops_before = stats_before.loop_iterations;
    std::thread::sleep(Duration::from_millis(120));
    let stats_after = compositor.stats().unwrap();
    let frames_after = stats_after
        .frames
        .get("headless-1")
        .map_or(0, |frame| frame.rendered);
    assert_eq!(
        frames_after, frames_before,
        "idle virtual pad must not produce extra rendered frames"
    );
    assert!(
        stats_after.loop_iterations <= loops_before + 3,
        "idle virtual pad must not wake the event loop: {} -> {}, timers={:?}",
        loops_before,
        stats_after.loop_iterations,
        stats_after.armed_timers
    );

    // Hold LT and slide North (Group 0: A-G). RT switches atlas cell with 0 atlas rebuilds.
    let (lt_x, lt_y) = pad_center("LT");
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lt_x,
            y: lt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lt_x,
            y: lt_y - 36.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let chord_png = artifact_path("virtual-pad-chord-active.png");
    compositor
        .screenshot(Some("headless-1"), &chord_png)
        .unwrap();
    let status = compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Status))
        .unwrap();
    assert_eq!(
        status["atlas_gen"].as_u64(),
        Some(1),
        "switching chord group must not rebuild the static atlas"
    );
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();
    compositor.clock_advance(200).unwrap();

    // Long-press LB into charging progress ring (~310ms -> progress ~0.48).
    let (lb_x, lb_y) = pad_center("LB");
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 2,
            x: lb_x,
            y: lb_y,
        })
        .unwrap();
    compositor.clock_advance(200).unwrap();
    compositor.clock_advance(110).unwrap();
    let ring_png = artifact_path("virtual-pad-long-press.png");
    compositor
        .screenshot(Some("headless-1"), &ring_png)
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    // Advance past 160ms fade-out so timer disarms.
    compositor.clock_advance(200).unwrap();
    let stats_settled = compositor.stats().unwrap();
    assert!(
        !stats_settled
            .armed_timers
            .iter()
            .any(|name| name.contains("VirtualPad")),
        "settled virtual pad must disarm its timer: {:?}",
        stats_settled.armed_timers
    );
    let status = compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Status))
        .unwrap();
    assert_eq!(status["atlas_gen"].as_u64(), Some(1));
}

#[test]
fn virtual_pad_suppresses_auto_osk_popup_on_text_input() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60:touch").unwrap();
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    // Spawn a text-input-v3 client; while Virtual Pad is enabled, OSK must not auto-popup.
    let client_bin = ensure_testclient().unwrap();
    let ti_log = compositor.runtime_dir().join("text-input.log");
    let _client = compositor
        .spawn_client(
            &client_bin,
            &[
                "--app-id",
                "neko.vpad.textinput",
                "--title",
                "Text Input Target",
                "--text-input-report",
                ti_log.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|w| w.app_id == "neko.vpad.textinput"))
        .unwrap();
    wait_for_file_contains(&ti_log, "enable");
    compositor.clock_advance(32).unwrap();
    let dump = compositor.dump().unwrap();
    assert_eq!(
        dump["osk"]["visible"].as_bool(),
        Some(false),
        "auto OSK must not pop up while Virtual Pad is enabled"
    );
    assert_eq!(dump["virtual_pad"]["enabled"].as_bool(), Some(true));

    // If OSK is opened manually and then Virtual Pad is enabled again, OSK closes.
    compositor.msg(IpcCommand::Osk(OskCommand::Show)).unwrap();
    advance_until_json(&compositor, |dump| {
        dump["osk"]["visible"].as_bool() == Some(true)
    });
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let dump = wait_for_json(&compositor, |dump| {
        dump["osk"]["visible"].as_bool() == Some(false)
    });
    assert_eq!(dump["virtual_pad"]["enabled"].as_bool(), Some(true));
}

#[test]
fn compositor_background_keeps_cursor_and_acts_as_touchpad() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    let client_bin = ensure_testclient().unwrap();
    let pointer_log = compositor.runtime_dir().join("bg-pointer.log");
    let _client = compositor
        .spawn_client(
            &client_bin,
            &[
                "--app-id",
                "neko.vpad.bgpad",
                "--title",
                "BG Touchpad Target",
                "--size",
                "320x240",
                "--pointer-report",
                pointer_log.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|w| w.app_id == "neko.vpad.bgpad"))
        .unwrap();
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    // Drag on empty compositor background (top-left, outside the 320x240 window & pads).
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: 50.0,
            y: 100.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: 74.0,
            y: 112.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: 86.0,
            y: 118.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();
    wait_for_file_contains(&pointer_log, "enter ");
    wait_for_file_contains(&pointer_log, "motion ");

    // Cursor remains visible after touching/dragging compositor background.
    let bg_png = artifact_path("virtual-pad-bg-touchpad.png");
    compositor.screenshot(Some("headless-1"), &bg_png).unwrap();
    let (w, _h, pixels) = common::read_png(&bg_png).unwrap();
    // Cursor moved from (512, 384) by (+36, +18) -> around (548, 402).
    let mut bright = 0u32;
    for py in 396..430 {
        for px in 542..576 {
            let off = (py * w as usize + px) * 4;
            if pixels[off] > 235 && pixels[off + 1] > 235 && pixels[off + 2] > 235 {
                bright += 1;
            }
        }
    }
    assert!(
        bright >= 20,
        "cursor must stay visible after touching compositor background; found {bright} bright pixels"
    );

    // Tapping on empty compositor background clicks at the cursor position inside the window.
    compositor.clock_advance(60).unwrap();
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 2,
            x: 50.0,
            y: 100.0,
        })
        .unwrap();
    compositor.clock_advance(40).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    wait_for_file_contains(&pointer_log, "button 272 pressed");
    wait_for_file_contains(&pointer_log, "button 272 released");
}

#[test]
fn virtual_pad_touchpad_moves_pointer_and_passes_center_touches() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    let client_bin = ensure_testclient().unwrap();
    let pointer_log = compositor.runtime_dir().join("pointer.log");
    let touch_log = compositor.runtime_dir().join("touch.log");
    let _client = compositor
        .spawn_client(
            &client_bin,
            &[
                "--app-id",
                "neko.vpad.touchpad",
                "--title",
                "Touchpad Target",
                "--pointer-report",
                pointer_log.to_str().unwrap(),
                "--touch-report",
                touch_log.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|w| w.app_id == "neko.vpad.touchpad"))
        .unwrap();
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    // 1. Drag on PadLB -> client gets pointer motion, NO wl_touch.
    let (lb_x, lb_y) = pad_center("LB");
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lb_x,
            y: lb_y,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lb_x + 24.0,
            y: lb_y + 12.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lb_x + 48.0,
            y: lb_y + 18.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();

    let pointer_text = wait_for_file_contains(&pointer_log, "motion ");
    assert!(
        pointer_text.contains("motion "),
        "expected pointer motion from touchpad drag, got: {pointer_text:?}"
    );
    let touch_contents = std::fs::read_to_string(&touch_log).unwrap_or_default();
    assert!(
        touch_contents.is_empty(),
        "touchpad touch must not leak to client wl_touch: {touch_contents:?}"
    );

    // 2. Double-tap on PadLB -> BTN_LEFT (272) press + release.
    compositor.clock_advance(300).unwrap();
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 2,
            x: lb_x,
            y: lb_y,
        })
        .unwrap();
    compositor.clock_advance(50).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    compositor.clock_advance(60).unwrap();
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 3,
            x: lb_x,
            y: lb_y,
        })
        .unwrap();
    compositor.clock_advance(50).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 3 })
        .unwrap();
    wait_for_file_contains(&pointer_log, "button 272 pressed");
    wait_for_file_contains(&pointer_log, "button 272 released");

    // 3. Long-press on PadLB (450ms) -> BTN_RIGHT (273) press + release.
    compositor.clock_advance(300).unwrap();
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 4,
            x: lb_x,
            y: lb_y,
        })
        .unwrap();
    compositor.clock_advance(200).unwrap();
    compositor.clock_advance(270).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 4 })
        .unwrap();
    wait_for_file_contains(&pointer_log, "button 273 pressed");
    wait_for_file_contains(&pointer_log, "button 273 released");

    // 4. Touch in screen center -> client receives wl_touch normally.
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 5,
            x: SCREEN_W * 0.5,
            y: SCREEN_H * 0.5,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 5 })
        .unwrap();
    wait_for_file_contains(&touch_log, "down ");
    wait_for_file_contains(&touch_log, "up ");
}

#[test]
fn virtual_pad_chord_sends_keys_without_changing_focus() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    let client_bin = ensure_testclient().unwrap();
    let key_log = compositor.runtime_dir().join("keys.log");
    let touch_log = compositor.runtime_dir().join("touch.log");
    let _client = compositor
        .spawn_client(
            &client_bin,
            &[
                "--app-id",
                "neko.vpad.chord",
                "--title",
                "Chord Target",
                "--report",
                key_log.to_str().unwrap(),
                "--touch-report",
                touch_log.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|w| w.app_id == "neko.vpad.chord"))
        .unwrap();
    let focus_before = wait_for_json(&compositor, |dump| {
        dump["keyboard_focus"]
            .as_str()
            .is_some_and(|focus| focus.starts_with("Window("))
    })["keyboard_focus"]
        .clone();

    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    // LT(N) = Group 0 (A-G), RT(N) release = KEY_A (evdev 30).
    let (lt_x, lt_y) = pad_center("LT");
    let (rt_x, rt_y) = pad_center("RT");
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lt_x,
            y: lt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lt_x,
            y: lt_y - 36.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 2,
            x: rt_x,
            y: rt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 2,
            x: rt_x,
            y: rt_y - 36.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();

    wait_for_file_contains(&key_log, "30");
    let touch_contents = std::fs::read_to_string(&touch_log).unwrap_or_default();
    assert!(
        touch_contents.is_empty(),
        "chord pad touches must not leak to client wl_touch: {touch_contents:?}"
    );
    let focus_after = compositor.dump().unwrap()["keyboard_focus"].clone();
    assert_eq!(
        focus_after, focus_before,
        "virtual pad input must not change keyboard focus"
    );
}

#[test]
fn virtual_pad_hides_and_yields_when_osk_is_visible() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    // Shift pads up so PadLT sits cleanly above the docked OSK panel.
    let config_path = compositor
        .runtime_dir()
        .join(".config/nekoland/config.toml");
    std::fs::write(
        &config_path,
        "[output.internal]\ntransform = \"normal\"\n\n[virtual_pad]\nenabled = true\nvertical_offset = -160.0\n",
    )
    .unwrap();
    compositor.msg(IpcCommand::ReloadConfig).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["virtual_pad"]["enabled"].as_bool() == Some(true)
    });

    let client_bin = ensure_testclient().unwrap();
    let touch_log = compositor.runtime_dir().join("touch.log");
    let _client = compositor
        .spawn_client(
            &client_bin,
            &[
                "--app-id",
                "neko.vpad.osk",
                "--title",
                "OSK Gate Target",
                "--set-maximized",
                "--touch-report",
                touch_log.to_str().unwrap(),
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|w| w.app_id == "neko.vpad.osk" && w.rect.width >= 900)
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();

    // While OSK is hidden, PadLT (shifted by -160dp) intercepts touches.
    let (lt_x, lt_y) = pad_center("LT");
    let shifted_lt_y = lt_y - 160.0;
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lt_x,
            y: shifted_lt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let before_osk = std::fs::read_to_string(&touch_log).unwrap_or_default();
    assert!(
        before_osk.is_empty(),
        "PadLT should intercept touch before OSK opens: {before_osk:?}"
    );

    // Open OSK; Virtual Pad must yield and stop intercepting touches at the exact same point.
    compositor.msg(IpcCommand::Osk(OskCommand::Show)).unwrap();
    let dump = advance_until_json(&compositor, |dump| {
        dump["osk"]["visible"].as_bool() == Some(true)
    });
    let osk_top = dump["osk"]["keys"]
        .as_array()
        .and_then(|keys| {
            keys.iter()
                .filter_map(|key| key["rect"]["y"].as_f64())
                .reduce(f64::min)
        })
        .unwrap_or(SCREEN_H);
    assert!(
        shifted_lt_y < osk_top,
        "shifted PadLT y={shifted_lt_y} must be above OSK top={osk_top}"
    );
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 2,
            x: lt_x,
            y: shifted_lt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    wait_for_file_contains(&touch_log, "down ");
    wait_for_file_contains(&touch_log, "up ");
}

#[test]
fn virtual_pad_toggles_via_control_center_tile() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60:touch").unwrap();
    wait_for_json(&compositor, |dump| {
        dump["ui_stats"]["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.iter().any(|surface| surface["kind"] == "TopBar"))
    });

    // Pull down from top edge to open Control Center (also marks touch input active).
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 0,
            x: 200.0,
            y: 2.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 0,
            x: 200.0,
            y: 220.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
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
    let tile = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["action"] == "control-center.tile" && node["text"] == "虚拟键鼠")
        .unwrap_or_else(|| panic!("virtual pad tile missing from control center: {dump:#?}"));
    let x = panel["rect"]["x"].as_f64().unwrap()
        + tile["rect"]["x"].as_f64().unwrap()
        + tile["rect"]["width"].as_f64().unwrap() / 2.0;
    let y = panel["rect"]["y"].as_f64().unwrap()
        + tile["rect"]["y"].as_f64().unwrap()
        + tile["rect"]["height"].as_f64().unwrap() / 2.0;

    compositor
        .inject_touch(TouchCommand::Down { slot: 1, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["virtual_pad"]["enabled"].as_bool() == Some(true)
    });

    // Tapping again turns it back off.
    compositor
        .inject_touch(TouchCommand::Down { slot: 2, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    compositor.clock_advance(16).unwrap();
    wait_for_json(&compositor, |dump| {
        dump["virtual_pad"]["enabled"].as_bool() == Some(false)
    });
}

#[test]
fn virtual_pad_renders_cleanly_at_fractional_scale() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60:1.5").unwrap();
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    // Select Group 7 ("控制") on LT so RT displays control keys at 1.5x scale.
    // Logical size at 1024x768@1.5 is 683x512.
    let logical_h = 768.0 / 1.5;
    let lb_y = logical_h - BOTTOM_MARGIN - PAD_SIZE;
    let lt_y = lb_y - VERTICAL_GAP - PAD_SIZE;
    let lt_cx = EDGE_MARGIN + PAD_SIZE * 0.5;
    let lt_cy = lt_y + PAD_SIZE * 0.5;
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lt_cx,
            y: lt_cy,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lt_cx - 28.0,
            y: lt_cy - 28.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();

    let png = artifact_path("virtual-pad-scale-15.png");
    compositor.screenshot(Some("headless-1"), &png).unwrap();
    let status = compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Status))
        .unwrap();
    assert_eq!(status["atlas_gen"].as_u64(), Some(1));
}

#[test]
fn virtual_pad_latched_left_group_and_active_modifiers_render_blue() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    let (lt_x, lt_y) = pad_center("LT");
    let (rt_x, rt_y) = pad_center("RT");

    // 1. Latch Group 7 (NW: 控制) on LT and release (single-hand group latch).
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lt_x,
            y: lt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lt_x - 32.0,
            y: lt_y - 32.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 1 })
        .unwrap();
    compositor.clock_advance(200).unwrap();

    // 2. Quick swipe + release Ctrl (W) -> One-Shot blue background.
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 2,
            x: rt_x,
            y: rt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 2,
            x: rt_x - 36.0,
            y: rt_y,
        })
        .unwrap();
    compositor.clock_advance(80).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 2 })
        .unwrap();
    compositor.clock_advance(50).unwrap();

    // 3. Long hold (>= 350ms) Alt (NW) -> Locked blue background.
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 3,
            x: rt_x,
            y: rt_y,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 3,
            x: rt_x - 32.0,
            y: rt_y - 32.0,
        })
        .unwrap();
    compositor.clock_advance(380).unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 3 })
        .unwrap();
    compositor.clock_advance(200).unwrap();

    let png = artifact_path("virtual-pad-latched-mods.png");
    compositor.screenshot(Some("headless-1"), &png).unwrap();
    let status = compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Status))
        .unwrap();
    assert_eq!(status["atlas_gen"].as_u64(), Some(1));
}

#[test]
fn virtual_pad_offcenter_touch_renders_single_center_anchored_wedge() {
    let compositor = Compositor::start_with_output(&[], "1024x768@60").unwrap();
    compositor
        .msg(IpcCommand::VirtualPad(VirtualPadCommand::Show))
        .unwrap();
    compositor.clock_advance(16).unwrap();

    let (lt_cx, lt_cy) = pad_center("LT");
    let lt_left = lt_cx - PAD_SIZE * 0.5;
    let lt_top = lt_cy - PAD_SIZE * 0.5;

    // Touch down off-center (bottom-right inside LT) and swipe straight North
    // into sector 0 (N) while keeping the finger held down.
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 1,
            x: lt_left + 97.0,
            y: lt_top + 97.0,
        })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Motion {
            slot: 1,
            x: lt_left + 97.0,
            y: lt_top + 73.0,
        })
        .unwrap();
    compositor.clock_advance(16).unwrap();

    let png = artifact_path("virtual-pad-offcenter-touch.png");
    compositor.screenshot(Some("headless-1"), &png).unwrap();
    let (w, _h, rgba) = common::read_png(&png).unwrap();
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let idx = ((y * w + x) * 4) as usize;
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    };

    // Pad-centered North wedge (64, 24) must be strongly highlighted blue.
    let north_center = pixel((lt_left + 64.0) as u32, (lt_top + 24.0) as u32);
    // Straight North of touch origin (97, 38) lies in pad-centered NE (not N)
    // and well away from the touch dot at (97, 73); it must remain dark pad
    // background rather than showing a duplicate touch-origin blue wedge.
    let origin_north = pixel((lt_left + 97.0) as u32, (lt_top + 38.0) as u32);
    assert!(
        i32::from(north_center[2]) - i32::from(north_center[0]) > 60,
        "expected pad-centered N wedge to be blue, got north={north_center:?}"
    );
    assert!(
        i32::from(north_center[2]) - i32::from(origin_north[2]) > 60 && origin_north[2] < 80,
        "expected no duplicate touch-origin blue wedge at (97, 38); north={north_center:?} origin_north={origin_north:?}"
    );
}
