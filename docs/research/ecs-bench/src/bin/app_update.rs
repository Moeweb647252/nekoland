//! Cost of `bevy_app::App::update()` driven manually (no runner), with a compositor-like
//! Update/PostUpdate setup. `App::update()` also calls `World::clear_trackers()` and updates
//! registered messages, so memory should stay flat over many frames.
//!
//! Run: `cargo run --release --bin app_update`
use bevy_app::prelude::*;
use bevy_ecs::prelude::*;
use std::time::Instant;

const N: u32 = 200_000;

#[derive(Component, Clone, Copy, PartialEq, Default)]
struct Geometry {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
#[derive(Component)]
struct Mapped;
#[derive(Resource, Default)]
struct WorkArea(Geometry);
#[derive(Message)]
struct SeatOp(#[allow(dead_code)] u32);

fn changed_sys<const N: usize>(q: Query<&Geometry, Changed<Geometry>>) {
    for g in &q {
        std::hint::black_box((g.w, N));
    }
}
fn layout(mut q: Query<&mut Geometry, With<Mapped>>, wa: Res<WorkArea>) {
    for mut g in &mut q {
        g.set_if_neq(wa.0);
    }
}
fn emit(mut w: MessageWriter<SeatOp>, wa: Res<WorkArea>) {
    if wa.is_changed() {
        w.write(SeatOp(1));
    }
}

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

fn main() {
    let mut app = App::new();
    app.init_resource::<WorkArea>()
        .add_message::<SeatOp>()
        .add_systems(
            Update,
            (
                changed_sys::<0>, changed_sys::<1>, changed_sys::<2>, changed_sys::<3>,
                changed_sys::<4>, changed_sys::<5>, changed_sys::<6>, changed_sys::<7>,
                changed_sys::<8>, changed_sys::<9>, changed_sys::<10>, changed_sys::<11>,
                changed_sys::<12>, changed_sys::<13>, changed_sys::<14>, changed_sys::<15>,
            ),
        )
        .add_systems(
            Update,
            (
                changed_sys::<16>, changed_sys::<17>, changed_sys::<18>, changed_sys::<19>,
                changed_sys::<20>, changed_sys::<21>, changed_sys::<22>, changed_sys::<23>,
                changed_sys::<24>, changed_sys::<25>, changed_sys::<26>, changed_sys::<27>,
                changed_sys::<28>, changed_sys::<29>, changed_sys::<30>, changed_sys::<31>,
            ),
        )
        .add_systems(PostUpdate, (layout, emit).chain());
    for _ in 0..64 {
        app.world_mut().spawn((Geometry::default(), Mapped));
    }
    app.finish();
    app.cleanup();
    for _ in 0..10 {
        app.update();
    }
    let rss_warm = rss_kib();

    let t = Instant::now();
    for _ in 0..N {
        app.update();
    }
    let idle = t.elapsed().as_nanos() as f64 / N as f64;

    let t = Instant::now();
    for i in 0..N {
        app.world_mut().resource_mut::<WorkArea>().0.h = (i % 2) as i32;
        app.update();
    }
    let active = t.elapsed().as_nanos() as f64 / N as f64;

    println!("App::update idle   : {idle:>7.0} ns  (34 systems + the empty Main sub-schedules)");
    println!("App::update active : {active:>7.0} ns  (relayout 64 windows + 1 message)");
    println!(
        "RSS after warm-up / after {} updates: {} / {} KiB, threads: {}",
        2 * N,
        rss_warm,
        rss_kib(),
        std::fs::read_dir("/proc/self/task").map(|d| d.count()).unwrap_or(0)
    );
}
