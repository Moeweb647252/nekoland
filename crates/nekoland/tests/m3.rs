mod common;

use std::time::{Duration, Instant};

use common::{Compositor, assert_golden, ensure_testclient_by_name};
use nekoland_ipc::{Command, InjectCommand, TouchCommand};

fn pointer(compositor: &Compositor, command: nekoland_ipc::PointerCommand) {
    compositor
        .msg(nekoland_ipc::Command::Inject(
            nekoland_ipc::InjectCommand::Pointer(command),
        ))
        .unwrap();
}

fn advance_and_render(compositor: &Compositor, ms: u64) {
    let rendered = |compositor: &Compositor| {
        compositor
            .stats()
            .unwrap()
            .frames
            .values()
            .map(|frame| frame.rendered)
            .sum::<u64>()
    };
    let before = rendered(compositor);
    compositor.clock_advance(ms).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if rendered(compositor) > before {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("compositor did not render after advancing the clock");
}

fn settle(compositor: &Compositor, ms: u64) {
    let rendered = |compositor: &Compositor| {
        compositor
            .stats()
            .unwrap()
            .frames
            .values()
            .map(|frame| frame.rendered)
            .sum::<u64>()
    };
    for _ in 0..ms.div_ceil(16) {
        let before = rendered(compositor);
        compositor.clock_advance(16).unwrap();
        let deadline = Instant::now() + Duration::from_millis(50);
        while Instant::now() < deadline {
            if rendered(compositor) > before {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn content_bounds(
    width: u32,
    height: u32,
    pixels: &[u8],
    is_content: impl Fn(u8, u8, u8) -> bool,
) -> Option<(i32, i32, i32, i32)> {
    let mut bounds: Option<(i32, i32, i32, i32)> = None;
    for y in 0..height {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let [r, g, b, _] = &pixels[offset..offset + 4] else {
                continue;
            };
            if !is_content(*r, *g, *b) {
                continue;
            }
            let x = x as i32;
            let y = y as i32;
            bounds = Some(match bounds {
                Some((left, top, right, bottom)) => {
                    (left.min(x), top.min(y), right.max(x), bottom.max(y))
                }
                None => (x, y, x, y),
            });
        }
    }
    bounds
}

#[test]
fn canvas_matches_golden() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor.clock_advance(16).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let shot = compositor.runtime_dir().join("canvas-m3.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    assert_golden(&shot, "canvas.png").unwrap();
}

#[test]
fn touch_output_shows_a_resize_grip_on_floating_windows() {
    let compositor = Compositor::start_with_output(&[], "640x480@60:touch").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.grip",
                "--title",
                "Grip",
                "--color",
                "30,90,200,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.grip"))
        .unwrap();
    let rect = windows
        .iter()
        .find(|window| window.app_id == "neko.grip")
        .unwrap()
        .rect;
    compositor
        .wait_until(
            |dump| {
                dump["ui_cache"]["icon_bytes"]
                    .as_u64()
                    .is_some_and(|bytes| bytes > 0)
            },
            Duration::from_secs(2),
        )
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let shot = compositor.runtime_dir().join("touch-grip.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let right = (rect.x + rect.width).clamp(0, width as i32) as u32;
    let bottom = (rect.y + rect.height).clamp(0, height as i32) as u32;
    let grip_visible = (bottom.saturating_sub(26)..bottom).any(|y| {
        (right.saturating_sub(26)..right).any(|x| {
            let offset = ((y * width + x) * 4) as usize;
            pixels[offset..offset + 4]
                .iter()
                .take(3)
                .all(|channel| *channel > 150)
        })
    });
    assert!(
        grip_visible,
        "touch output did not draw the resize grip at the window corner"
    );
}

#[test]
fn client_decorated_windows_round_all_four_corners() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.round-client",
                "--title",
                "Round",
                "--decoration",
                "none",
                "--color",
                "220,30,30,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.round-client")
        })
        .unwrap();
    settle(&compositor, 1_000);
    let shot = compositor.runtime_dir().join("round-client.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/round-client.png"),
    )
    .unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        let [r, g, b, _] = &pixels[offset..offset + 4] else {
            panic!("pixel ({x}, {y}) outside the screenshot");
        };
        (*r, *g, *b)
    };
    let is_content = |(r, g, b): (u8, u8, u8)| r > 150 && g < 90 && b < 90;
    let (left, top, right, bottom) =
        content_bounds(width, height, &pixels, |r, g, b| is_content((r, g, b)))
            .expect("client-decorated content did not render");

    assert!(
        is_content(pixel(left + 5, top + 5)),
        "upper-left corner was clipped too far"
    );
    assert!(
        is_content(pixel(right - 5, top + 5)),
        "upper-right corner was clipped too far"
    );
    assert!(
        is_content(pixel(left + 5, bottom - 5)),
        "lower-left corner was clipped too far"
    );
    assert!(
        is_content(pixel(right - 5, bottom - 5)),
        "lower-right corner was clipped too far"
    );
    for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
        assert!(
            !is_content(pixel(x, y)),
            "client-decorated window corner ({x}, {y}) was not rounded"
        );
    }
}

#[test]
fn server_decorated_windows_round_only_the_content_bottom_corners() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.round-server",
                "--title",
                "Round Server",
                "--color",
                "220,30,30,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.round-server")
        })
        .unwrap();
    settle(&compositor, 1_000);
    let shot = compositor.runtime_dir().join("round-server.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/round-server.png"),
    )
    .unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        let [r, g, b, _] = &pixels[offset..offset + 4] else {
            panic!("pixel ({x}, {y}) outside the screenshot");
        };
        (*r, *g, *b)
    };
    let is_content = |(r, g, b): (u8, u8, u8)| r > 150 && g < 90 && b < 90;
    let (left, _, right, bottom) =
        content_bounds(width, height, &pixels, |r, g, b| is_content((r, g, b)))
            .expect("server-decorated content did not render");

    assert!(is_content(pixel(left + 5, bottom - 5)));
    assert!(is_content(pixel(right - 5, bottom - 5)));
    for (x, y) in [(left, bottom), (right, bottom)] {
        assert!(
            !is_content(pixel(x, y)),
            "server-decorated content corner ({x}, {y}) was not rounded"
        );
    }
}

#[test]
fn fullscreen_windows_are_not_corner_clipped() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.round-fullscreen",
                "--title",
                "Round Fullscreen",
                "--fullscreen",
                "--decoration",
                "none",
                "--color",
                "220,30,30,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.app_id == "neko.round-fullscreen"
                    && window.states.iter().any(|state| state == "fullscreen")
            })
        })
        .unwrap();
    settle(&compositor, 1_000);
    let shot = compositor.runtime_dir().join("round-fullscreen.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/round-fullscreen.png"),
    )
    .unwrap();
    let (_, _, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: u32, y: u32| {
        let offset = ((y * 640 + x) * 4) as usize;
        (pixels[offset], pixels[offset + 1], pixels[offset + 2])
    };
    let is_content = |(r, g, b): (u8, u8, u8)| r > 150 && g < 90 && b < 90;
    assert!(
        is_content(pixel(0, 0)),
        "fullscreen content was clipped at the output corner"
    );
}

#[test]
fn window_list_thumbnails_are_rounded() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.round-thumbnail",
                "--title",
                "Round Thumbnail",
                "--size",
                "460x280",
                "--decoration",
                "none",
                "--color",
                "220,30,30,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.round-thumbnail")
        })
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    compositor.wait_for_stage("overview").unwrap();
    settle(&compositor, 1_000);
    let shot = compositor.runtime_dir().join("overview-round.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/overview-round.png"),
    )
    .unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let is_content = |r: u8, g: u8, b: u8| {
        r > 90 && u16::from(r) > u16::from(g) * 2 && u16::from(r) > u16::from(b) * 2
    };
    let (left, top, right, bottom) = content_bounds(width, height, &pixels, is_content)
        .expect("window thumbnail did not render");
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        let [r, g, b, _] = &pixels[offset..offset + 4] else {
            panic!("pixel ({x}, {y}) outside the screenshot");
        };
        (*r, *g, *b)
    };
    let content = |(r, g, b): (u8, u8, u8)| is_content(r, g, b);
    assert!(content(pixel(left + 5, top + 5)));
    assert!(content(pixel(right - 5, top + 5)));
    assert!(content(pixel(left + 5, bottom - 5)));
    assert!(content(pixel(right - 5, bottom - 5)));
    for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
        assert!(
            !content(pixel(x, y)),
            "thumbnail corner ({x}, {y}) was not rounded"
        );
    }
}

#[test]
fn overview_matches_golden_and_shows_window_preview() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.overview",
                "--title",
                "Overview Window",
                "--color",
                "220,90,60,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.overview")
        })
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    compositor
        .wait_for_stage_with("overview", |dump| {
            dump.get("windows")
                .and_then(|windows| windows.as_array())
                .is_some_and(|windows| {
                    !windows.is_empty()
                        && windows.iter().all(|window| {
                            window
                                .get("states")
                                .and_then(|states| states.as_array())
                                .is_some_and(|states| {
                                    !states.iter().any(|state| state == "activated")
                                })
                        })
                })
        })
        .unwrap();
    for _ in 0..120 {
        compositor.clock_advance(16).unwrap();
        let dump = compositor.msg(nekoland_ipc::Command::Dump).unwrap();
        if dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress >= 0.999)
        {
            break;
        }
    }
    let shot = compositor.runtime_dir().join("overview-m3.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    assert_golden(&shot, "overview.png").unwrap();
}

#[test]
fn overview_card_tap_restores_floating_window() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.card",
                "--title",
                "Card",
                "--color",
                "80,120,220,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.card"))
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    compositor.wait_for_stage("overview").unwrap();
    let dump = compositor
        .wait_for_stage_with("overview", |dump| {
            dump["window_list"]["thumbnails"]
                .as_array()
                .is_some_and(|thumbnails| !thumbnails.is_empty())
        })
        .unwrap();
    let thumb = &dump["window_list"]["thumbnails"][0];
    let rect = serde_json::from_value::<[f64; 4]>(thumb["rect"].clone()).unwrap();
    let x = rect[0] + rect[2] * 0.5;
    let y = rect[1] + rect[3] * 0.5;
    compositor.clock_advance(16).unwrap();
    compositor
        .inject_touch(TouchCommand::Down { slot: 0, x, y })
        .unwrap();
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    compositor.wait_for_stage("canvas").unwrap();
}

#[test]
fn opening_launchpad_from_overview_closes_the_window_list() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.launchpad-overview",
                "--title",
                "Launchpad Overview",
                "--color",
                "60,140,220,255",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.launchpad-overview")
        })
        .unwrap();
    compositor
        .msg(nekoland_ipc::Command::Stage(
            nekoland_ipc::StageCommand::Overview,
        ))
        .unwrap();
    settle(&compositor, 480);
    let dump = compositor
        .wait_for_stage_with("overview", |dump| {
            dump["window_list"]["progress"]
                .as_f64()
                .is_some_and(|progress| progress >= 0.99)
        })
        .unwrap();
    assert!(
        dump["window_list"]["thumbnails"]
            .as_array()
            .is_some_and(|thumbnails| !thumbnails.is_empty())
    );

    compositor
        .msg(nekoland_ipc::Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Show,
        })
        .unwrap();
    settle(&compositor, 480);
    let dump = compositor
        .wait_until(
            |dump| {
                dump["launchpad"]["open"].as_bool() == Some(true)
                    && dump["window_list"]["progress"]
                        .as_f64()
                        .is_some_and(|progress| progress <= 0.001)
                    && dump["outputs"].as_array().is_some_and(|outputs| {
                        outputs
                            .iter()
                            .all(|output| output["stage"].as_str() != Some("overview"))
                    })
            },
            Duration::from_secs(5),
        )
        .unwrap();
    assert!(
        dump["window_list"]["progress"]
            .as_f64()
            .is_some_and(|progress| progress <= 0.001)
    );
}

#[test]
fn pointer_drags_the_title_bar_and_double_click_maximizes() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.pointer",
                "--title",
                "Pointer",
                "--color",
                "70,140,90,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.pointer"))
        .unwrap();
    let before = windows
        .iter()
        .find(|window| window.app_id == "neko.pointer")
        .unwrap()
        .rect;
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
            Duration::from_secs(2),
        )
        .unwrap();
    let title_bar_paints = |dump: &serde_json::Value| {
        dump["ui_stats"]["egui_paints"]
            .as_array()
            .and_then(|paints| paints.iter().find(|paint| paint["kind"] == "TitleBar"))
            .and_then(|paint| paint["paints"].as_u64())
            .unwrap_or(0)
    };
    let shot = compositor.runtime_dir().join("title-bar-pointer.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let artifact = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-artifacts/title-bar-pointer.png");
    std::fs::copy(&shot, &artifact).unwrap();
    let x = before.x as f64 + before.width as f64 * 0.5;
    let y = before.y as f64 + 20.0;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    compositor.clock_advance(16).unwrap();
    let paints_before_drag = title_bar_paints(&compositor.dump().unwrap());
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion {
            x: x + 80.0,
            y: y + 60.0,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    let moved = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.app_id == "neko.pointer")
                .is_some_and(|window| window.rect.x > before.x + 40)
        })
        .unwrap();
    let moved = moved
        .iter()
        .find(|window| window.app_id == "neko.pointer")
        .unwrap()
        .rect;
    let after_dump = compositor.dump().unwrap();
    assert_eq!(
        title_bar_paints(&after_dump),
        paints_before_drag,
        "moving a window repainted its title bar"
    );
    let x = moved.x as f64 + moved.width as f64 * 0.5;
    let y = moved.y as f64 + 20.0;
    for _ in 0..2 {
        pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
        pointer(
            &compositor,
            nekoland_ipc::PointerCommand::Button {
                button: "left".to_owned(),
                action: nekoland_ipc::ButtonAction::Press,
            },
        );
        pointer(
            &compositor,
            nekoland_ipc::PointerCommand::Button {
                button: "left".to_owned(),
                action: nekoland_ipc::ButtonAction::Release,
            },
        );
    }
    compositor.wait_for_stage("single").unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui"].as_array().is_some_and(|nodes| {
                    nodes.iter().any(|node| {
                        node["layer"] == "TitleBar" && node["text"].as_str() == Some("▢")
                    })
                })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    let origin = dump["ui_stats"]["surfaces"]
        .as_array()
        .and_then(|surfaces| {
            surfaces.iter().find(|surface| {
                surface["kind"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("TitleBar"))
            })
        })
        .and_then(|surface| {
            Some((
                surface["rect"]["x"].as_f64()?,
                surface["rect"]["y"].as_f64()?,
            ))
        })
        .unwrap();
    let restore = dump["ui"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["layer"] == "TitleBar" && node["text"].as_str() == Some("▢"))
        .unwrap();
    let restore_x = origin.0
        + restore["rect"]["x"].as_f64().unwrap()
        + restore["rect"]["width"].as_f64().unwrap() * 0.5;
    let restore_y = origin.1
        + restore["rect"]["y"].as_f64().unwrap()
        + restore["rect"]["height"].as_f64().unwrap() * 0.5;
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion {
            x: restore_x,
            y: restore_y,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    compositor.wait_for_stage("canvas").unwrap();
}

#[test]
fn clicking_single_content_keeps_the_stage_single() {
    let compositor = Compositor::start_with_output(&[], "1280x800@60").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.single-content",
                "--title",
                "Single Content",
                "--color",
                "80,150,90,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.single-content")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.single-content")
        .unwrap()
        .clone();
    compositor
        .msg(Command::Stage(nekoland_ipc::StageCommand::Single {
            id: window.id,
        }))
        .unwrap();
    compositor.wait_for_stage("single").unwrap();
    let x = window.rect.x as f64 + window.rect.width as f64 * 0.5;
    let y = window.rect.y as f64 + window.rect.height as f64 * 0.5;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    compositor.clock_advance(16).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs[0].stage, "single");
}

#[test]
fn decoration_created_before_first_commit_gets_a_sized_initial_configure() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let report = compositor.runtime_dir().join("decoration-configures.txt");
    let mut child = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.decoration",
                "--title",
                "Decoration",
                "--decoration-report",
                report.to_str().unwrap(),
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let first = loop {
        if let Ok(text) = std::fs::read_to_string(&report)
            && let Some(first) = text.lines().next()
        {
            break first.to_owned();
        }
        assert!(
            Instant::now() < deadline,
            "decoration client received no toplevel configure"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut parts = first.split_whitespace();
    let size = parts.next().unwrap();
    assert_eq!(parts.next(), Some("server"));
    let (width, height) = size.split_once('x').unwrap();
    let width: i32 = width.parse().unwrap();
    let height: i32 = height.parse().unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces
                            .iter()
                            .any(|surface| surface["kind"].as_str() == Some("TitleBar"))
                    })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    let title_height = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]["height"]
        .as_i64()
        .unwrap() as i32;
    assert_eq!(
        (width, height),
        (window.rect.width, window.rect.height - title_height),
        "the first configure after creating a decoration did not use the initial layout size"
    );
    let _ = child.kill();
    let _ = child.wait();
}

fn decoration_configures(path: &std::path::Path, expected: usize) -> Vec<(i32, i32, String)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let lines: Vec<(i32, i32, String)> = text
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let size = parts.next()?;
                let mode = parts.next().unwrap_or("none");
                let (width, height) = size.split_once('x')?;
                Some((width.parse().ok()?, height.parse().ok()?, mode.to_owned()))
            })
            .collect();
        if lines.len() >= expected {
            return lines;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {expected} decoration configures; got {lines:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn title_bar_height(dump: &serde_json::Value) -> Option<i64> {
    dump["ui_stats"]["surfaces"]
        .as_array()?
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .map(|surface| surface["rect"]["height"].as_i64().unwrap())
}

fn write_theme_icon(compositor: &Compositor, name: &str) {
    let directory = compositor
        .runtime_dir()
        .join(".local/share/icons/hicolor/64x64/apps");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join(format!("{name}.svg")),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
<rect width="64" height="64" fill="#fa14c8"/>
</svg>"##,
    )
    .unwrap();
}

fn spawn_decoration_client(
    compositor: &Compositor,
    app_id: &str,
    args: &[&str],
) -> (common::TestChild, std::path::PathBuf) {
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let report = compositor
        .runtime_dir()
        .join(format!("{app_id}-decoration.txt"));
    let mut full = vec![
        "--app-id".to_owned(),
        app_id.to_owned(),
        "--decoration-report".to_owned(),
        report.to_str().unwrap().to_owned(),
    ];
    full.extend(args.iter().map(|arg| (*arg).to_owned()));
    let child = compositor
        .spawn_client(
            &client,
            &full.iter().map(String::as_str).collect::<Vec<_>>(),
        )
        .unwrap();
    (child, report)
}

fn spawn_kde_decoration_client(
    compositor: &Compositor,
    app_id: &str,
    args: &[&str],
) -> (common::TestChild, std::path::PathBuf) {
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let report = compositor
        .runtime_dir()
        .join(format!("{app_id}-kde-decoration.txt"));
    let mut full = vec![
        "--app-id".to_owned(),
        app_id.to_owned(),
        "--kde-decoration-report".to_owned(),
        report.to_str().unwrap().to_owned(),
    ];
    full.extend(args.iter().map(|arg| (*arg).to_owned()));
    let child = compositor
        .spawn_client(
            &client,
            &full.iter().map(String::as_str).collect::<Vec<_>>(),
        )
        .unwrap();
    (child, report)
}

#[test]
fn decoration_server_before_map_deducts_the_title_bar() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.server",
        &["--decoration", "server"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.server")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.server")
        .unwrap();
    let configures = decoration_configures(&report, 1);
    assert_eq!(configures[0].2, "server");
    let dump = compositor
        .wait_until(
            |dump| title_bar_height(dump).is_some(),
            Duration::from_secs(2),
        )
        .unwrap();
    let title = title_bar_height(&dump).unwrap();
    assert_eq!(configures[0].0, window.rect.width);
    assert_eq!(configures[0].1 + title as i32, window.rect.height);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn decoration_client_before_map_keeps_the_full_frame() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.client",
        &["--decoration", "client"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.client")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.client")
        .unwrap();
    let configures = decoration_configures(&report, 1);
    assert_eq!(configures[0].2, "client");
    assert_eq!(
        (configures[0].0, configures[0].1),
        (window.rect.width, window.rect.height)
    );
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| !surfaces.is_empty())
            },
            Duration::from_secs(2),
        )
        .unwrap();
    assert!(title_bar_height(&dump).is_none());
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn decoration_unset_before_map_defaults_to_server() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.unset",
        &["--decoration", "unset"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.unset")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.unset")
        .unwrap();
    let configures = decoration_configures(&report, 1);
    assert_eq!(configures[0].2, "server");
    let dump = compositor
        .wait_until(
            |dump| title_bar_height(dump).is_some(),
            Duration::from_secs(2),
        )
        .unwrap();
    let title = title_bar_height(&dump).unwrap();
    assert_eq!(configures[0].1 + title as i32, window.rect.height);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn no_decoration_object_uses_client_decoration() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.none",
        &["--decoration", "none"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.none")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.none")
        .unwrap();
    let configures = decoration_configures(&report, 1);
    assert_eq!(configures[0].2, "none");
    assert_eq!(
        (configures[0].0, configures[0].1),
        (window.rect.width, window.rect.height)
    );
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| !surfaces.is_empty())
            },
            Duration::from_secs(2),
        )
        .unwrap();
    assert!(title_bar_height(&dump).is_none());
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn decoration_switches_from_server_to_client_after_map() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.switch",
        &["--decoration", "server", "--decoration-after-map", "client"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.switch")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.switch")
        .unwrap();
    let configures = decoration_configures(&report, 2);
    let server = configures
        .iter()
        .find(|configure| configure.2 == "server")
        .expect("missing server configure");
    let client = configures
        .iter()
        .rev()
        .find(|configure| configure.2 == "client")
        .expect("missing client configure");
    let dump = compositor
        .wait_until(
            |dump| title_bar_height(dump).is_none(),
            Duration::from_secs(2),
        )
        .unwrap();
    assert!(title_bar_height(&dump).is_none());
    assert_eq!(client.0, server.0);
    assert_eq!(client.1, window.rect.height);
    assert!(client.1 > server.1);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn destroying_the_decoration_after_map_falls_back_to_client() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.destroy",
        &["--decoration", "server", "--decoration-after-map", "none"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.destroy")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.destroy")
        .unwrap();
    let configures = decoration_configures(&report, 2);
    let server = configures
        .iter()
        .find(|configure| configure.2 == "server")
        .expect("missing server configure");
    let client = configures
        .iter()
        .rev()
        .find(|configure| configure.2 == "none")
        .expect("missing post-destroy configure");
    assert_eq!(client.1, window.rect.height);
    assert!(client.1 > server.1);
    compositor
        .wait_until(
            |dump| title_bar_height(dump).is_none(),
            Duration::from_secs(2),
        )
        .unwrap();
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn decoration_switches_from_client_to_server_after_map() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.client.server",
        &["--decoration", "client", "--decoration-after-map", "server"],
    );
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.client.server")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.decoration.client.server")
        .unwrap();
    let configures = decoration_configures(&report, 2);
    let client = configures
        .iter()
        .find(|configure| configure.2 == "client")
        .expect("missing initial client configure");
    let server = configures
        .iter()
        .rev()
        .find(|configure| configure.2 == "server")
        .expect("missing server configure");
    assert_eq!(client.0, server.0);
    assert_eq!(client.1, window.rect.height);
    assert!(client.1 > server.1);
    compositor
        .wait_until(
            |dump| title_bar_height(dump).is_some(),
            Duration::from_secs(2),
        )
        .unwrap();
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn unset_after_map_falls_back_to_server() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, report) = spawn_decoration_client(
        &compositor,
        "neko.decoration.unset",
        &["--decoration", "client", "--decoration-after-map", "unset"],
    );
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.unset")
        })
        .unwrap();
    let configures = decoration_configures(&report, 2);
    assert!(
        configures.iter().any(|configure| configure.2 == "client"),
        "missing initial client configure: {configures:?}"
    );
    assert_eq!(
        configures.last().map(|configure| configure.2.as_str()),
        Some("server"),
        "unset mode did not return to server decoration: {configures:?}"
    );
    compositor
        .wait_until(
            |dump| title_bar_height(dump).is_some(),
            Duration::from_secs(2),
        )
        .unwrap();
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn kde_decoration_client_and_server_modes_are_honored() {
    for (app_id, request, expect_title_bar) in [
        ("neko.decoration.kde.client", "client", false),
        ("neko.decoration.kde.server", "server", true),
    ] {
        let compositor = Compositor::start(&[]).unwrap();
        let (mut child, report) = spawn_kde_decoration_client(
            &compositor,
            app_id,
            &["--decoration", "none", "--kde-decoration", request],
        );
        compositor
            .wait_for(|windows| windows.iter().any(|window| window.app_id == app_id))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let text = std::fs::read_to_string(&report).unwrap_or_default();
            if text.lines().last() == Some(request) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let modes = std::fs::read_to_string(&report).unwrap_or_default();
        assert_eq!(
            modes.lines().last(),
            Some(request),
            "KDE decoration did not acknowledge {request}: {modes:?}"
        );
        let dump = compositor
            .wait_until(
                |dump| title_bar_height(dump).is_some() == expect_title_bar,
                Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(title_bar_height(&dump).is_some(), expect_title_bar);
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
fn destroying_xdg_decoration_falls_back_to_the_kde_request() {
    let compositor = Compositor::start(&[]).unwrap();
    let (mut child, _report) = spawn_kde_decoration_client(
        &compositor,
        "neko.decoration.kde.fallback",
        &[
            "--decoration",
            "client",
            "--decoration-after-map",
            "none",
            "--kde-decoration",
            "server",
        ],
    );
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.decoration.kde.fallback")
        })
        .unwrap();
    let dump = compositor
        .wait_until(
            |dump| title_bar_height(dump).is_some(),
            Duration::from_secs(3),
        )
        .unwrap();
    assert!(title_bar_height(&dump).is_some());
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn title_bar_matches_the_window_rect_while_the_open_animation_settles() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.align",
                "--title",
                "Align",
                "--color",
                "70,140,90,255",
            ],
        )
        .unwrap();
    for _ in 0..40 {
        compositor.clock_advance(16).unwrap();
    }
    let windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.align"))
        .unwrap();
    let rect = windows
        .iter()
        .find(|window| window.app_id == "neko.align")
        .unwrap()
        .rect;
    let dump = compositor.dump().unwrap();
    let title = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]
        .clone();
    let title_height = title["height"].as_i64().unwrap() as i32;

    let shot = compositor.runtime_dir().join("title-bar-align.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        pixels[offset..offset + 4]
            .try_into()
            .map(|rgba: [u8; 4]| rgba)
            .unwrap()
    };
    let center_x = rect.x + rect.width / 2;
    let top = rect.y;
    let title = pixel(center_x, top + 8);
    assert!(
        title[0] < 120 && title[1] < 120 && title[2] < 120,
        "title bar is missing at the window's top edge: {title:?}"
    );
    let outside = pixel(center_x, (top - 8).max(0));
    assert!(
        outside != title,
        "title bar is shifted {top}px down from the window's top edge"
    );
    let content_top = top + title_height;
    let title_edge = pixel(center_x, content_top - 2);
    let content_edge = pixel(center_x, content_top + 2);
    assert!(
        title_edge[0] < 120 && title_edge[1] < 120 && title_edge[2] < 120,
        "title bar is missing above the content seam: {title_edge:?}"
    );
    assert!(
        content_edge[1] > content_edge[0] + 20 && content_edge[1] > content_edge[2],
        "window content does not start at the title bar seam: {content_edge:?}"
    );
    let _ = height;
}

#[test]
fn xdg_toplevel_icon_is_composited_into_the_title_bar() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.xdg-icon",
                "--title",
                "Icon",
                "--color",
                "40,50,60,255",
                "--icon-color",
                "250,20,200,255",
                "--icon-size",
                "64",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.xdg-icon")
        })
        .unwrap();
    settle(&compositor, 1_000);
    let dump = compositor.dump().unwrap();
    let title = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]
        .clone();
    let title_x = title["x"].as_f64().unwrap();
    let title_y = title["y"].as_f64().unwrap();
    let title_height = title["height"].as_f64().unwrap();

    let shot = compositor.runtime_dir().join("xdg-toplevel-icon.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/xdg-toplevel-icon.png"),
    )
    .unwrap();
    let (width, _, pixels) = common::read_png(&shot).unwrap();
    let icon_x = title_x.round() as u32 + 10 + 9;
    let icon_y = title_y.round() as u32 + (title_height.round() as u32 - 18) / 2 + 9;
    let offset = ((icon_y * width + icon_x) * 4) as usize;
    let [red, green, blue, _] = pixels[offset..offset + 4] else {
        panic!("icon center is outside the screenshot");
    };
    assert!(
        red > 200 && green < 80 && blue > 150,
        "xdg-toplevel-icon was not composited above the title bar placeholder: {red},{green},{blue}"
    );
}

#[test]
fn xdg_toplevel_icon_name_resolves_through_the_icon_theme() {
    let compositor = Compositor::start(&[]).unwrap();
    write_theme_icon(&compositor, "neko-theme-icon");
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.xdg-icon-name",
                "--title",
                "Named Icon",
                "--color",
                "40,50,60,255",
                "--icon-name",
                "neko-theme-icon",
            ],
        )
        .unwrap();
    compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.xdg-icon-name")
        })
        .unwrap();
    compositor
        .wait_until(
            |dump| {
                dump["ui_cache"]["icon_bytes"]
                    .as_u64()
                    .is_some_and(|bytes| bytes > 0)
            },
            Duration::from_secs(2),
        )
        .unwrap();
    settle(&compositor, 500);
    let dump = compositor.dump().unwrap();
    let title = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]
        .clone();
    let title_x = title["x"].as_f64().unwrap();
    let title_y = title["y"].as_f64().unwrap();
    let title_height = title["height"].as_f64().unwrap();

    let shot = compositor.runtime_dir().join("xdg-toplevel-icon-name.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/xdg-toplevel-icon-name.png"),
    )
    .unwrap();
    let (width, _, pixels) = common::read_png(&shot).unwrap();
    let icon_x = title_x.round() as u32 + 10 + 9;
    let icon_y = title_y.round() as u32 + (title_height.round() as u32 - 18) / 2 + 9;
    let offset = ((icon_y * width + icon_x) * 4) as usize;
    let [red, green, blue, _] = pixels[offset..offset + 4] else {
        panic!("icon center is outside the screenshot");
    };
    assert!(
        red > 200 && green < 80 && blue > 150,
        "xdg icon name did not resolve to the theme icon: {red},{green},{blue}"
    );
}

#[test]
fn title_bar_stays_attached_to_the_window_during_the_switch_animation() {
    let compositor = Compositor::start_with_output(&[], "1200x800@60").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _first = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.anim-a",
                "--title",
                "Animation A",
                "--color",
                "70,180,90,255",
                "--size",
                "1200x740",
            ],
        )
        .unwrap();
    let _second = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.anim-b",
                "--title",
                "Animation B",
                "--color",
                "70,180,90,255",
                "--size",
                "1200x740",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            ["neko.anim-a", "neko.anim-b"]
                .into_iter()
                .all(|app_id| windows.iter().any(|window| window.app_id == app_id))
        })
        .unwrap();
    let first_id = windows
        .iter()
        .find(|window| window.app_id == "neko.anim-a")
        .unwrap()
        .id;
    compositor
        .msg(Command::Stage(nekoland_ipc::StageCommand::Single {
            id: first_id,
        }))
        .unwrap();
    compositor.wait_for_stage("single").unwrap();
    for _ in 0..10 {
        compositor.clock_advance(16).unwrap();
    }

    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::SwipeBegin { fingers: 4 },
    );
    compositor.clock_advance(16).unwrap();
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::SwipeUpdate {
            dx: -200.0,
            dy: 0.0,
        },
    );
    compositor.clock_advance(16).unwrap();
    pointer(&compositor, nekoland_ipc::PointerCommand::SwipeEnd);
    advance_and_render(&compositor, 16);

    let dump = compositor.dump().unwrap();
    let (window_id, offset_y) = dump["visuals"]
        .as_array()
        .and_then(|visuals| {
            visuals.iter().find_map(|visual| {
                let offset = visual["offset"][1].as_f64()?;
                (offset > 1.0).then_some((visual["window"].as_u64()?, offset))
            })
        })
        .expect("switching apps did not start a visual animation");
    let window = dump["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|window| window["id"].as_u64() == Some(window_id))
        .expect("animated window is missing from the dump");
    let layout = window["layout_exact"].as_array().unwrap();
    let layout_y = layout[1].as_f64().unwrap();
    let layout_x = layout[0].as_f64().unwrap();
    let layout_width = layout[2].as_f64().unwrap();
    let title_height = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]["height"]
        .as_f64()
        .unwrap();
    let seam = (layout_y + offset_y + title_height).round() as i32;

    let shot = compositor.runtime_dir().join("title-bar-animation.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/title-bar-animation.png"),
    )
    .unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        pixels[offset..offset + 4]
            .try_into()
            .map(|rgba: [u8; 4]| rgba)
            .unwrap()
    };
    let x = (layout_x + layout_width * 0.5).round() as i32;
    assert!(seam > 0 && seam + 2 < height as i32);
    let title_edge = pixel(x, seam - 2);
    let content_edge = pixel(x, seam + 2);
    assert!(
        title_edge[0] < 140 && title_edge[1] < 140 && title_edge[2] < 140,
        "title bar did not reach the animated window seam: {title_edge:?}"
    );
    assert!(
        content_edge[1] > content_edge[0] + 20,
        "window content separated from the animated title bar: {content_edge:?}"
    );
}

#[test]
fn a_front_window_content_covers_the_rear_windows_title_bar() {
    let compositor = Compositor::start(&[]).unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _rear = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.stack-rear",
                "--title",
                "Rear",
                "--color",
                "220,60,60,255",
            ],
        )
        .unwrap();
    let _front = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.stack-front",
                "--title",
                "Front",
                "--color",
                "220,60,60,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            ["neko.stack-rear", "neko.stack-front"]
                .into_iter()
                .all(|app_id| windows.iter().any(|window| window.app_id == app_id))
        })
        .unwrap();
    let first = windows
        .iter()
        .find(|window| window.app_id == "neko.stack-rear")
        .unwrap()
        .clone();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces
                            .iter()
                            .filter(|surface| surface["kind"].as_str() == Some("TitleBar"))
                            .count()
                            == 2
                    })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    let title_height = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]["height"]
        .as_f64()
        .unwrap();

    let start_x = first.rect.x as f64 + first.rect.width as f64 * 0.5;
    let start_y = first.rect.y as f64 + 20.0;
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion {
            x: start_x,
            y: start_y,
        },
    );
    compositor.clock_advance(16).unwrap();
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion {
            x: start_x + 100.0,
            y: start_y - 60.0,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    for _ in 0..10 {
        compositor.clock_advance(16).unwrap();
    }
    let moved = compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.rect.x > first.rect.x + 80 && window.rect.y < first.rect.y - 40
            })
        })
        .unwrap();
    let moved = moved
        .iter()
        .find(|window| window.rect.x > first.rect.x + 80 && window.rect.y < first.rect.y - 40)
        .unwrap();
    let rear = windows.iter().find(|window| window.id != moved.id).unwrap();
    assert!(
        moved.rect.y <= rear.rect.y,
        "front window content does not overlap the rear title bar"
    );
    compositor.clock_advance(16).unwrap();
    let shot = compositor.runtime_dir().join("title-bar-stacking.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/title-bar-stacking.png"),
    )
    .unwrap();
    let (width, _, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        pixels[offset..offset + 4]
            .try_into()
            .map(|rgba: [u8; 4]| rgba)
            .unwrap()
    };
    let y = rear.rect.y + title_height as i32 - 6;
    let rear_visible_x = rear.rect.x + 8;
    let covered_x = rear.rect.x + rear.rect.width / 2;
    let rear_title = pixel(rear_visible_x, y);
    assert!(
        rear_title[0] < 120 && rear_title[1] < 120 && rear_title[2] < 120,
        "rear title bar is missing outside the front window: {rear_title:?}"
    );
    let covered = pixel(covered_x, y);
    assert!(
        covered[0] > covered[1] + 40 && covered[0] > covered[2] + 40,
        "rear title bar was drawn above the front window content: {covered:?}"
    );
}

#[test]
fn title_bar_and_content_have_no_seam_at_fractional_scale() {
    let compositor = Compositor::start_with_output(&[], "640x481@60:1.5").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.fractional",
                "--title",
                "Fractional",
                "--color",
                "70,190,80,255",
                "--size",
                "321x241",
            ],
        )
        .unwrap();
    compositor
        .wait_until(
            |dump| {
                dump["windows"]
                    .as_array()
                    .is_some_and(|windows| !windows.is_empty())
                    && dump["ui_stats"]["surfaces"]
                        .as_array()
                        .is_some_and(|surfaces| {
                            surfaces
                                .iter()
                                .any(|surface| surface["kind"].as_str() == Some("TitleBar"))
                        })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    let dump = compositor.dump().unwrap();
    let window = &dump["windows"][0];
    let layout = window["layout_exact"].as_array().unwrap();
    let layout_y = layout[1].as_f64().unwrap();
    let layout_x = layout[0].as_f64().unwrap();
    let layout_width = layout[2].as_f64().unwrap();
    assert!(
        (layout_y * 1.5).fract().abs() > 0.01,
        "test window does not have a fractional physical y: {layout_y}"
    );
    let title_height = dump["ui_stats"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|surface| surface["kind"].as_str() == Some("TitleBar"))
        .unwrap()["rect"]["height"]
        .as_f64()
        .unwrap();
    let seam = ((layout_y + title_height) * 1.5).round() as i32;
    let shot = compositor
        .runtime_dir()
        .join("title-bar-fractional-scale.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/title-bar-fractional-scale.png"),
    )
    .unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let pixel = |x: i32, y: i32| {
        let offset = ((y as u32 * width + x as u32) * 4) as usize;
        pixels[offset..offset + 4]
            .try_into()
            .map(|rgba: [u8; 4]| rgba)
            .unwrap()
    };
    let x = ((layout_x + layout_width * 0.5) * 1.5).round() as i32;
    assert!(seam > 0 && seam + 1 < height as i32);
    let title_edge = pixel(x, seam - 1);
    let content_edge = pixel(x, seam + 1);
    assert!(
        title_edge[0] < 140 && title_edge[1] < 140 && title_edge[2] < 140,
        "title bar is missing above the fractional seam: {title_edge:?}"
    );
    assert!(
        content_edge[1] > content_edge[0] + 20,
        "fractional scaled content does not start at the title bar seam: {content_edge:?}"
    );
}

#[test]
fn dragging_to_the_left_edge_shows_a_snap_preview() {
    let compositor = Compositor::start_with_output(&[], "1200x800@60").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.snap",
                "--title",
                "Snap",
                "--color",
                "70,140,90,255",
            ],
        )
        .unwrap();
    let _windows = compositor
        .wait_for(|windows| windows.iter().any(|window| window.app_id == "neko.snap"))
        .unwrap();
    let _second = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.snap-other",
                "--title",
                "Snap Other",
                "--color",
                "140,90,70,255",
            ],
        )
        .unwrap();
    let all = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.snap-other")
        })
        .unwrap();
    let dragged = all
        .iter()
        .find(|window| window.app_id == "neko.snap-other")
        .unwrap()
        .clone();
    compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces
                            .iter()
                            .filter(|surface| surface["kind"].as_str() == Some("TitleBar"))
                            .count()
                            == 2
                    })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    let rect = dragged.rect;
    let x = rect.x as f64 + rect.width as f64 * 0.5;
    let y = rect.y as f64 + 15.0;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion { x: 6.0, y },
    );
    let dump = compositor
        .wait_until(
            |dump| {
                dump["snap_previews"]
                    .as_array()
                    .is_some_and(|previews| !previews.is_empty())
            },
            Duration::from_secs(2),
        )
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let shot = compositor.runtime_dir().join("snap-preview.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let artifact = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-artifacts/snap-preview.png");
    std::fs::copy(&shot, &artifact).unwrap();
    let (width, height, pixels) = common::read_png(&shot).unwrap();
    let mut accent_pixels = 0;
    for y in 0..height {
        for x in 0..width / 2 {
            let offset = ((y * width + x) * 4) as usize;
            let [r, g, b, _] = &pixels[offset..offset + 4] else {
                continue;
            };
            if *b > *r && *b > *g && (*g as u16) < 140 {
                accent_pixels += 1;
            }
        }
    }
    assert!(
        accent_pixels > 400,
        "left-edge snap preview did not render ({accent_pixels} accent pixels)"
    );
    let rendered = |compositor: &Compositor| {
        compositor
            .stats()
            .unwrap()
            .frames
            .values()
            .map(|frame| frame.rendered)
            .sum::<u64>()
    };
    let before = rendered(&compositor);
    for _ in 0..6 {
        compositor.clock_advance(16).unwrap();
    }
    std::thread::sleep(Duration::from_millis(120));
    let after = rendered(&compositor);
    assert_eq!(
        after, before,
        "a stationary snap preview kept producing damage ({} -> {})",
        before, after
    );
    let dragged_id = dump["snap_previews"]
        .as_array()
        .and_then(|previews| previews.first())
        .and_then(|preview| preview["window"].as_u64())
        .expect("snap preview did not name the dragged window");
    compositor.msg(Command::Focus { id: dragged_id }).unwrap();
    compositor.clock_advance(16).unwrap();
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    let output = compositor
        .wait_for_stage("split")
        .expect("left-edge drop did not enter split");
    let work = output[0].work_area;
    let vertical = work.height > work.width;
    let window = compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.id == dragged_id
                    && if vertical {
                        window.rect.y == work.y && window.rect.height == work.height / 2
                    } else {
                        window.rect.x == work.x && window.rect.width == work.width / 2
                    }
            })
        })
        .unwrap()
        .into_iter()
        .find(|window| window.id == dragged_id)
        .unwrap();
    if vertical {
        assert_eq!(window.rect.y, work.y);
        assert_eq!(window.rect.height, work.height / 2);
        assert_eq!(window.rect.x, work.x);
        assert_eq!(window.rect.width, work.width);
    } else {
        assert_eq!(window.rect.x, work.x);
        assert_eq!(window.rect.width, work.width / 2);
        assert_eq!(window.rect.y, work.y);
        assert_eq!(window.rect.height, work.height);
    }
}

#[test]
fn dragging_to_the_top_edge_previews_maximize_before_release() {
    let compositor = Compositor::start_with_output(&[], "1200x800@60").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _client = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.top-snap",
                "--title",
                "Top Snap",
                "--color",
                "70,140,90,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.top-snap")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.top-snap")
        .unwrap()
        .clone();
    let outputs = compositor.outputs().unwrap();
    compositor
        .wait_until(
            |dump| {
                dump["ui_stats"]["surfaces"]
                    .as_array()
                    .is_some_and(|surfaces| {
                        surfaces
                            .iter()
                            .any(|surface| surface["kind"].as_str() == Some("TitleBar"))
                    })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    let rect = window.rect;
    let x = rect.x as f64 + rect.width as f64 * 0.5;
    let y = rect.y as f64 + 15.0;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion {
            x,
            y: outputs[0].work_area.y as f64 + 8.0,
        },
    );
    let dump = compositor
        .wait_until(
            |dump| {
                dump["snap_previews"].as_array().is_some_and(|previews| {
                    previews
                        .iter()
                        .any(|preview| preview["maximized"].as_bool() == Some(true))
                })
            },
            Duration::from_secs(2),
        )
        .unwrap();
    compositor.clock_advance(16).unwrap();
    let shot = compositor.runtime_dir().join("top-snap-preview.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    std::fs::copy(
        &shot,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-artifacts/top-snap-preview.png"),
    )
    .unwrap();
    let staged = compositor.windows().unwrap();
    let staged = staged
        .iter()
        .find(|window| window.app_id == "neko.top-snap")
        .unwrap();
    assert!(
        !staged.states.iter().any(|state| state == "maximized"),
        "window maximized before the drag was released: {dump:#?}"
    );
    assert_ne!(
        staged.rect.height, outputs[0].work_area.height,
        "window already occupied the full work area before release"
    );

    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    let maximized = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .find(|window| window.app_id == "neko.top-snap")
                .is_some_and(|window| {
                    window.states.iter().any(|state| state == "maximized")
                        && window.rect == outputs[0].work_area
                })
        })
        .unwrap();
    assert!(
        maximized
            .iter()
            .any(|window| window.app_id == "neko.top-snap"),
        "top-edge release did not maximize"
    );
}

#[test]
fn left_edge_snap_pairs_the_dragged_window_with_the_next_mru_window() {
    let compositor = Compositor::start_with_output(&[], "1200x800@60").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _a = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.mru-a",
                "--title",
                "MRU A",
                "--color",
                "70,140,90,255",
            ],
        )
        .unwrap();
    let _b = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.mru-b",
                "--title",
                "MRU B",
                "--color",
                "140,90,70,255",
            ],
        )
        .unwrap();
    let _c = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.mru-c",
                "--title",
                "MRU C",
                "--color",
                "90,70,140,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            ["neko.mru-a", "neko.mru-b", "neko.mru-c"]
                .into_iter()
                .all(|app_id| windows.iter().any(|window| window.app_id == app_id))
        })
        .unwrap();
    for app_id in ["neko.mru-a", "neko.mru-b", "neko.mru-c"] {
        let id = windows
            .iter()
            .find(|window| window.app_id == app_id)
            .unwrap()
            .id;
        compositor.msg(Command::Focus { id }).unwrap();
    }
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let c_id = windows
        .iter()
        .find(|window| window.app_id == "neko.mru-c")
        .unwrap()
        .id;
    compositor.msg(Command::Focus { id: c_id }).unwrap();
    for _ in 0..5 {
        compositor.clock_advance(16).unwrap();
    }
    let windows = compositor.windows().unwrap();
    let c = windows
        .iter()
        .find(|window| window.app_id == "neko.mru-c")
        .unwrap();
    let b = windows
        .iter()
        .find(|window| window.app_id == "neko.mru-b")
        .unwrap();
    let x = c.rect.x as f64 + c.rect.width as f64 * 0.5;
    let y = c.rect.y as f64 - 10.0;
    let c_id = c.id;
    let b_id = b.id;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion { x: 6.0, y },
    );
    compositor.clock_advance(16).unwrap();
    compositor
        .wait_until(
            |dump| {
                dump["snap_previews"]
                    .as_array()
                    .and_then(|previews| {
                        previews
                            .iter()
                            .find(|preview| preview["window"].as_u64() == Some(c_id))
                    })
                    .is_some()
            },
            Duration::from_secs(2),
        )
        .expect("valid snap did not show a preview");
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let outputs = compositor.wait_for_stage("split").unwrap();
    let work = outputs[0].work_area;
    let first_width = work.width / 2;
    let windows = compositor
        .wait_for(|windows| {
            windows.iter().any(|window| {
                window.id == c_id && window.rect.x == work.x && window.rect.width == first_width
            })
        })
        .unwrap();
    let c = windows.iter().find(|window| window.id == c_id).unwrap();
    let b = windows.iter().find(|window| window.id == b_id).unwrap();
    assert_eq!(c.rect.x, work.x);
    assert_eq!(c.rect.width, first_width);
    assert_eq!(b.rect.x, work.x + first_width + 12);
    assert_eq!(b.rect.width, work.width - first_width - 12);
}

#[test]
fn left_edge_snap_rejects_a_partner_that_is_too_wide_and_bounces_back() {
    let compositor = Compositor::start_with_output(&[], "1200x800@60").unwrap();
    let client = ensure_testclient_by_name("toplevel").unwrap();
    let _a = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.reject-a",
                "--title",
                "Reject A",
                "--color",
                "180,80,60,255",
            ],
        )
        .unwrap();
    let _b = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.reject-b",
                "--title",
                "Reject B",
                "--color",
                "80,180,60,255",
                "--min-size",
                "700x100",
            ],
        )
        .unwrap();
    let _c = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.reject-c",
                "--title",
                "Reject C",
                "--color",
                "200,140,40,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            ["neko.reject-a", "neko.reject-b", "neko.reject-c"]
                .into_iter()
                .all(|app_id| windows.iter().any(|window| window.app_id == app_id))
        })
        .unwrap();
    for app_id in ["neko.reject-a", "neko.reject-b", "neko.reject-c"] {
        let id = windows
            .iter()
            .find(|window| window.app_id == app_id)
            .unwrap()
            .id;
        compositor.msg(Command::Focus { id }).unwrap();
    }
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let c_id = windows
        .iter()
        .find(|window| window.app_id == "neko.reject-c")
        .unwrap()
        .id;
    compositor.msg(Command::Focus { id: c_id }).unwrap();
    for _ in 0..5 {
        compositor.clock_advance(16).unwrap();
    }
    let windows = compositor.windows().unwrap();
    let c = windows
        .iter()
        .find(|window| window.app_id == "neko.reject-c")
        .unwrap()
        .clone();
    let x = c.rect.x as f64 + c.rect.width as f64 * 0.5;
    let y = c.rect.y as f64 - 10.0;
    pointer(&compositor, nekoland_ipc::PointerCommand::Motion { x, y });
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Press,
        },
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Motion { x: 6.0, y },
    );
    compositor.clock_advance(16).unwrap();
    let dump = compositor
        .wait_until(
            |dump| {
                dump["windows"]
                    .as_array()
                    .and_then(|windows| {
                        windows
                            .iter()
                            .find(|window| window["id"].as_u64() == Some(c.id))
                    })
                    .and_then(|window| window["layout"]["x"].as_i64())
                    .is_some_and(|x| x != c.rect.x as i64)
            },
            Duration::from_secs(2),
        )
        .expect("drag did not move the window");
    let previews = dump["snap_previews"].as_array().unwrap();
    let preview = previews
        .iter()
        .find(|preview| preview["window"].as_u64() == Some(c.id))
        .cloned();
    assert!(
        preview.is_none(),
        "rejected snap still attached a preview: {preview:?}"
    );
    pointer(
        &compositor,
        nekoland_ipc::PointerCommand::Button {
            button: "left".to_owned(),
            action: nekoland_ipc::ButtonAction::Release,
        },
    );
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }
    let outputs = compositor.outputs().unwrap();
    assert_eq!(outputs[0].stage, "canvas");
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.id == c.id && window.rect == c.rect)
        })
        .unwrap();
    let c_after = windows.iter().find(|window| window.id == c.id).unwrap();
    assert_eq!(c_after.rect, c.rect, "rejected snap did not bounce back");
}

#[test]
fn long_power_press_opens_menu_framework() {
    let compositor = Compositor::start(&[]).unwrap();
    compositor
        .msg(nekoland_ipc::Command::Inject(InjectCommand::PowerButton(
            nekoland_ipc::PowerButtonCommand::Press,
        )))
        .unwrap();
    compositor.clock_advance(900).unwrap();
    compositor.msg(nekoland_ipc::Command::Dump).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let dump = compositor.dump().unwrap();
        if dump["power_menu"]["open"].as_bool() == Some(true) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let dump = compositor.dump().unwrap();
    assert_eq!(dump["power_menu"]["open"].as_bool(), Some(true));
    compositor
        .msg(nekoland_ipc::Command::Inject(InjectCommand::PowerButton(
            nekoland_ipc::PowerButtonCommand::Release,
        )))
        .unwrap();
    let shot = compositor.runtime_dir().join("power-menu.png");
    compositor.screenshot(Some("headless-1"), &shot).unwrap();
    let (_, _, pixels) = common::read_png(&shot).unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 120 && pixel[1] < 90 && pixel[2] < 90),
        "power menu did not render"
    );
}
