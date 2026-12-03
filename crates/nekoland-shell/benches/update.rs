use criterion::{Criterion, criterion_group, criterion_main};
use nekoland_shell::{
    components::*,
    geometry::{Point, Rect, Scale120, Size},
    stage::{Ratio, Stage},
};

fn app_benchmark(criterion: &mut Criterion) {
    let mut app = nekoland_shell::shell_app();
    let output = app
        .world_mut()
        .spawn((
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
            OutputPosition(Point::ZERO),
            OutputPower(PowerLevel::On),
            OutputStage(Stage::new()),
            ExclusiveZones(Rect::new(0.0, 0.0, 1280.0, 800.0)),
            WorkArea(Rect::new(0.0, 0.0, 1280.0, 800.0)),
        ))
        .id();
    let windows: Vec<bevy_ecs::entity::Entity> = (0..100)
        .map(|index| {
            app.world_mut()
                .spawn((
                    Window,
                    OnOutput(output),
                    AppInfo {
                        app_id: format!("bench.{index}"),
                        title: index.to_string(),
                    },
                    TargetStates::default(),
                    Visual::default(),
                ))
                .id()
        })
        .collect();
    if let Some(mut stage) = app.world_mut().get_mut::<OutputStage>(output) {
        stage.0.mode = nekoland_shell::stage::StageMode::Split {
            first: windows[0],
            second: windows[1],
            ratio: Ratio::ONE_HALF,
            focused: nekoland_shell::stage::Side::First,
        };
        for window in &windows {
            stage
                .0
                .recents
                .push(nekoland_shell::stage::RecentItem::Single(*window));
        }
    }
    app.finish();
    app.cleanup();
    criterion.bench_function("shell_update_100_windows", |bencher| {
        bencher.iter(|| app.update())
    });
}

criterion_group!(benches, app_benchmark);
criterion_main!(benches);
