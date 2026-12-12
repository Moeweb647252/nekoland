use bevy_ecs::entity::Entity;
use criterion::{Criterion, criterion_group, criterion_main};
use nekoland_shell::{
    FrameInput, Shell, UpdateOutput,
    components::*,
    geometry::{Point, Scale120, Size},
    osk::OskState,
    policy::UserActivity,
};
use std::time::{Duration, Instant};

fn bench_shell() -> (Shell, UpdateOutput) {
    let mut shell = Shell::new(
        nekoland_config::Config::default(),
        OskState::default(),
        Vec::new(),
        nekoland_shell::time::ClockMode::Manual,
    );
    let output = shell.spawn_output(
        OutputInfo {
            name: "bench".to_owned(),
            make: "nekoland".to_owned(),
            model: "bench".to_owned(),
            size_mm: (0, 0),
            internal: true,
            enabled: true,
        },
        OutputMode {
            size_px: Size::new(1280.0, 800.0),
            refresh_mhz: 60_000,
            scale: Scale120::ONE,
            transform: nekoland_config::Transform::Normal,
        },
        Point::ZERO,
    );
    let mut windows = Vec::new();
    for index in 0..40 {
        let window = shell.spawn_window();
        shell.sync_window(
            window,
            Some(output),
            Some(&format!("bench.{index}")),
            Some(&format!("Window {index}")),
            None,
            Some(Size::new(320.0, 200.0)),
            Some(SizeHints::default()),
            ParentChange::Keep,
            None,
            true,
        );
        shell.send(nekoland_shell::policy::ClientMsg::Mapped(window));
        windows.push(window);
    }
    let mut out = UpdateOutput::default();
    let mut now = Duration::ZERO;
    // The first update consumes the queued `Mapped` messages.
    now += Duration::from_millis(16);
    shell.update(
        &FrameInput {
            now,
            next_present: Vec::new(),
        },
        &mut out,
    );
    // Real clients get their first configure and layout components when the
    // surface is mapped; mirror that before measuring idle updates.
    for window in &windows {
        shell
            .initial_configure(*window)
            .expect("initial configure for the bench window");
    }
    let mut idle_rounds = 0;
    for _ in 0..32 {
        now += Duration::from_millis(16);
        shell.update(
            &FrameInput {
                now,
                next_present: Vec::new(),
            },
            &mut out,
        );
        let stats = *shell.world().resource::<nekoland_shell::ops::LayoutStats>();
        if stats.last_updates == 0 && out.configures.is_empty() && out.redraw.is_empty() {
            idle_rounds += 1;
            if idle_rounds == 2 {
                break;
            }
        } else {
            idle_rounds = 0;
        }
    }
    let world = shell.world();
    let mapped = world
        .try_query::<(
            Entity,
            &nekoland_shell::components::LayoutRect,
            Option<&nekoland_shell::components::Unmapped>,
        )>()
        .map(|mut query| {
            query
                .iter(world)
                .filter(|(_, _, unmapped)| unmapped.is_none())
                .count()
        })
        .unwrap_or(0);
    assert_eq!(
        mapped, 40,
        "the bench must run with 40 mapped, laid-out windows"
    );
    assert!(
        world
            .get_resource::<nekoland_shell::ops::LayoutStats>()
            .is_some_and(|stats| stats.max_updates > 0),
        "the bench never ran layout_windows"
    );
    assert!(
        out.configures.is_empty() && out.redraw.is_empty(),
        "the idle bench round still exported configure/redraw work: {out:?}"
    );
    (shell, out)
}

fn app_benchmark(criterion: &mut Criterion) {
    let (mut shell, mut out) = bench_shell();
    let mut now = Duration::from_millis(16 * 16);
    let mut best = Duration::MAX;
    for _ in 0..20 {
        let start = std::time::Instant::now();
        for _ in 0..200 {
            shell.update(
                &FrameInput {
                    now,
                    next_present: Vec::new(),
                },
                &mut out,
            );
        }
        best = best.min(start.elapsed() / 200);
    }
    assert!(
        best <= Duration::from_micros(10),
        "idle Shell::update with 40 real windows took {best:?}, over the 10 us budget"
    );
    criterion.bench_function("shell_update_idle_40_windows", |bencher| {
        bencher.iter(|| {
            now += Duration::from_millis(16);
            shell.update(
                &FrameInput {
                    now,
                    next_present: Vec::new(),
                },
                &mut out,
            );
        })
    });

    let (mut shell, mut out) = bench_shell();
    let mut now = Duration::ZERO;
    let mut best = Duration::MAX;
    for _ in 0..10 {
        let start = Instant::now();
        for _ in 0..200 {
            now += Duration::from_micros(11_111);
            shell.send(UserActivity(now));
            shell.update(
                &FrameInput {
                    now,
                    next_present: Vec::new(),
                },
                &mut out,
            );
            let stats = *shell.world().resource::<nekoland_shell::ops::LayoutStats>();
            assert_eq!(stats.last_updates, 0);
            assert_eq!(stats.last_work_area_updates, 0);
            assert!(out.configures.is_empty() && out.redraw.is_empty());
        }
        best = best.min(start.elapsed() / 200);
    }
    assert!(
        best <= Duration::from_micros(20),
        "90 Hz UserActivity Shell::update with 40 real windows took {best:?}, over the 20 us budget"
    );
    criterion.bench_function(
        "shell_update_40_windows_with_user_activity_90hz",
        |bencher| {
            bencher.iter(|| {
                now += Duration::from_micros(11_111);
                shell.send(UserActivity(now));
                shell.update(
                    &FrameInput {
                        now,
                        next_present: Vec::new(),
                    },
                    &mut out,
                );
            })
        },
    );
}

criterion_group!(benches, app_benchmark);
criterion_main!(benches);
