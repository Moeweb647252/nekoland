use criterion::{Criterion, criterion_group, criterion_main};
use nekoland_shell::{
    FrameInput, Shell, UpdateOutput,
    components::*,
    geometry::{Point, Scale120, Size},
    osk::OskState,
};
use std::time::Duration;

fn bench_shell() -> (Shell, UpdateOutput) {
    let mut shell = Shell::new(
        nekoland_config::Config::default(),
        OskState::default(),
        Vec::new(),
    );
    let output = shell.spawn_output(
        OutputInfo {
            name: "bench".to_owned(),
            make: "nekoland".to_owned(),
            model: "bench".to_owned(),
            size_mm: (0, 0),
            internal: true,
        },
        OutputMode {
            size_px: Size::new(1280.0, 800.0),
            refresh_mhz: 60_000,
            scale: Scale120::ONE,
            transform: nekoland_config::Transform::Normal,
        },
        Point::ZERO,
    );
    for index in 0..40 {
        let window = shell.spawn_window();
        shell.sync_window(
            window,
            Some(output),
            &format!("bench.{index}"),
            &format!("Window {index}"),
            Some(Size::new(320.0, 200.0)),
            Some(SizeHints::default()),
            ParentChange::Keep,
            None,
            true,
        );
    }
    let mut out = UpdateOutput::default();
    let mut now = Duration::ZERO;
    for _ in 0..16 {
        now += Duration::from_millis(16);
        shell.update(
            &FrameInput {
                now,
                next_present: Vec::new(),
            },
            &mut out,
        );
    }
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
}

criterion_group!(benches, app_benchmark);
criterion_main!(benches);
