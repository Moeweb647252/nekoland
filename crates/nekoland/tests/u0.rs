mod common;

use nekoland_ipc::TouchCommand;

#[test]
fn twenty_touch_moves_show_repeated_scheduling() {
    let compositor = common::Compositor::start_with_output(&[], "640x480@60:touch").unwrap();
    let client = common::ensure_testclient_by_name("toplevel").unwrap();
    let _first = compositor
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
    let _second = compositor
        .spawn_client(
            &client,
            &[
                "--app-id",
                "neko.u0-other",
                "--title",
                "U0 Other",
                "--color",
                "140,90,70,255",
            ],
        )
        .unwrap();
    let windows = compositor
        .wait_for(|windows| {
            windows
                .iter()
                .any(|window| window.app_id == "neko.u0-other")
        })
        .unwrap();
    let window = windows
        .iter()
        .find(|window| window.app_id == "neko.u0-other")
        .unwrap();
    for _ in 0..20 {
        compositor.clock_advance(16).unwrap();
    }

    let x0 = window.rect.x as f64 + window.rect.width as f64 * 0.5;
    let y0 = window.rect.y as f64 - 10.0;
    compositor
        .inject_touch(TouchCommand::Down {
            slot: 0,
            x: x0,
            y: y0,
        })
        .unwrap();
    let mut max_schedule = 0;
    let mut max_layout = 0;
    for step in 0..20 {
        let x = x0 + (step as f64) * 3.0;
        let y = y0 + (step as f64) * 2.0;
        compositor
            .inject_touch(TouchCommand::Motion { slot: 0, x, y })
            .unwrap();
        let stats = compositor.stats().unwrap();
        max_schedule = max_schedule.max(stats.schedule_runs);
        max_layout = max_layout.max(stats.layout_updates);
    }
    compositor
        .inject_touch(TouchCommand::Up { slot: 0 })
        .unwrap();
    let stats = compositor.stats().unwrap();
    max_schedule = max_schedule.max(stats.schedule_runs);
    max_layout = max_layout.max(stats.layout_updates);
    eprintln!("20 touch moves: max schedule_runs={max_schedule}, max layout_updates={max_layout}");
    assert!(
        max_schedule == 1,
        "schedule_runs was {max_schedule}; one main-loop turn must schedule once"
    );
    assert!(
        max_layout <= 1,
        "layout_updates was {max_layout}; one input batch must lay out at most once"
    );
}
