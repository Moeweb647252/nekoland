//! Per-tick overhead of a compositor-like bevy_ecs 0.20 schedule.
//!
//! Setup: single-threaded executor (the `multi_threaded` feature is off), 35 systems,
//! 64 "window" entities + 1 "output" entity. Also measures observer triggers, cached one-shot
//! systems, and how memory behaves with and without `World::clear_trackers()`.
//!
//! Run: `cargo run --release` (see docs/research/implementation-path.md, appendix B).
use bevy_ecs::prelude::*;
use std::hint::black_box;
use std::time::Instant;

const N: u32 = 200_000;

#[derive(Component, Clone, Copy, PartialEq, Debug, Default)]
struct Geometry {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
#[derive(Component, Clone, Copy, PartialEq, Debug, Default)]
struct ZIndex(u32);
#[derive(Component, Default)]
struct Mapped;
#[derive(Component, Clone, Copy, PartialEq, Default)]
struct Opacity(f32);
#[derive(Component, Default)]
struct OutputTag;
#[derive(Component, Default)]
struct NeedsRedraw(bool);

#[derive(Resource, Default)]
struct WorkArea(Geometry);
#[derive(Resource, Default)]
struct Dirty(u64);

#[derive(Event)]
struct Committed {
    entity: Entity,
}

/// 32 copies of a "policy" system that only does work when something changed (the idle case).
fn changed_sys<const N: usize>(
    q: Query<(&Geometry, &ZIndex), Changed<Geometry>>,
    mut d: ResMut<Dirty>,
) {
    for (g, z) in &q {
        d.bypass_change_detection().0 += (g.w as u64) ^ (z.0 as u64) ^ N as u64;
    }
}

/// Walks every mapped window each tick and writes only when the target geometry differs.
fn layout(mut q: Query<(&mut Geometry, &ZIndex), With<Mapped>>, wa: Res<WorkArea>) {
    for (mut g, z) in &mut q {
        let half = wa.0.h / 2;
        let target = Geometry { x: wa.0.x, y: wa.0.y + (z.0 as i32 % 2) * half, w: wa.0.w, h: half };
        g.set_if_neq(target);
    }
}

fn animate(mut q: Query<&mut Opacity, With<Mapped>>) {
    for mut o in &mut q {
        if o.0 < 1.0 {
            o.0 = (o.0 + 0.1).min(1.0);
        }
    }
}

/// Marks outputs dirty when any visual component of a mapped window changed.
fn detect_redraw(
    changed: Query<(), (With<Mapped>, Or<(Changed<Geometry>, Changed<Opacity>, Changed<ZIndex>)>)>,
    mut outputs: Query<&mut NeedsRedraw, With<OutputTag>>,
) {
    if !changed.is_empty() {
        for mut n in &mut outputs {
            n.0 = true;
        }
    }
}

/// Stand-in for a synchronous policy query made from inside a protocol handler.
fn decide_size(In(e): In<Entity>, q: Query<&Geometry>) -> (i32, i32) {
    q.get(e).map(|g| (g.w, g.h)).unwrap_or((0, 0))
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

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").map(|d| d.count()).unwrap_or(0)
}

fn ns_per_iter(n: u32, mut f: impl FnMut(u32)) -> f64 {
    let t = Instant::now();
    for i in 0..n {
        f(i);
    }
    t.elapsed().as_nanos() as f64 / n as f64
}

fn main() {
    let rss_start = rss_kib();

    let mut world = World::new();
    world.insert_resource(WorkArea(Geometry { x: 0, y: 0, w: 2560, h: 1600 }));
    world.init_resource::<Dirty>();
    world.spawn((OutputTag, NeedsRedraw(false)));
    let windows: Vec<Entity> = (0..64u32)
        .map(|i| world.spawn((Geometry::default(), ZIndex(i), Mapped, Opacity(1.0))).id())
        .collect();
    world.add_observer(|on: On<Committed>, mut q: Query<&mut Opacity>| {
        if let Ok(mut o) = q.get_mut(on.event().entity) {
            o.bypass_change_detection().0 = 1.0;
        }
    });

    let mut schedule = Schedule::default();
    schedule.add_systems((
        changed_sys::<0>, changed_sys::<1>, changed_sys::<2>, changed_sys::<3>,
        changed_sys::<4>, changed_sys::<5>, changed_sys::<6>, changed_sys::<7>,
        changed_sys::<8>, changed_sys::<9>, changed_sys::<10>, changed_sys::<11>,
        changed_sys::<12>, changed_sys::<13>, changed_sys::<14>, changed_sys::<15>,
    ));
    schedule.add_systems((
        changed_sys::<16>, changed_sys::<17>, changed_sys::<18>, changed_sys::<19>,
        changed_sys::<20>, changed_sys::<21>, changed_sys::<22>, changed_sys::<23>,
        changed_sys::<24>, changed_sys::<25>, changed_sys::<26>, changed_sys::<27>,
        changed_sys::<28>, changed_sys::<29>, changed_sys::<30>, changed_sys::<31>,
    ));
    schedule.add_systems((layout, animate, detect_redraw).chain());

    // Warm-up: builds the schedule and performs the initial layout.
    for _ in 0..10 {
        schedule.run(&mut world);
    }
    let rss_setup = rss_kib();

    // 1) Idle tick: nothing changed since the last run.
    let idle_ns = ns_per_iter(N, |_| schedule.run(&mut world));

    // 2) Active tick: the work area changes, so all 64 windows are re-laid out.
    let active_ns = ns_per_iter(N, |i| {
        world.resource_mut::<WorkArea>().0.h = 1600 + (i % 2) as i32 * 8;
        schedule.run(&mut world);
    });

    // 3) Observer trigger (protocol callback -> immediate ECS reaction).
    let trigger_ns =
        ns_per_iter(N, |i| world.trigger(Committed { entity: windows[(i % 64) as usize] }));

    // 4) Cached one-shot system with input.
    let rss_before_oneshot = rss_kib();
    let mut acc = 0i64;
    let oneshot_ns = ns_per_iter(N, |i| {
        let (w, h) = world.run_system_cached_with(decide_size, windows[(i % 64) as usize]).unwrap();
        acc += (w + h) as i64;
    });
    let rss_after_n = rss_kib();

    // 5) Another N one-shot calls without clear_trackers(): removal trackers keep accumulating.
    ns_per_iter(N, |i| {
        let _ = world.run_system_cached_with(decide_size, windows[(i % 64) as usize]);
    });
    let rss_after_2n = rss_kib();

    // 6) 2N more calls, now clearing trackers periodically like `App::update()` does per frame.
    ns_per_iter(2 * N, |i| {
        let _ = world.run_system_cached_with(decide_size, windows[(i % 64) as usize]);
        if i % 64 == 0 {
            world.clear_trackers();
        }
    });
    world.clear_trackers();
    let rss_after_cleared = rss_kib();

    black_box(acc);
    black_box(world.resource::<Dirty>().0);

    println!("bevy_ecs schedule: 35 systems, 65 entities, single-threaded executor");
    println!("threads                        : {}", threads());
    println!("idle tick (no changes)         : {idle_ns:>7.0} ns");
    println!("active tick (relayout 64 wins) : {active_ns:>7.0} ns");
    println!("world.trigger (observer)       : {trigger_ns:>7.0} ns");
    println!("run_system_cached_with         : {oneshot_ns:>7.0} ns");
    println!("RSS start / after setup        : {rss_start} / {rss_setup} KiB");
    println!("RSS before one-shots           : {rss_before_oneshot} KiB");
    println!("RSS after {N} one-shots       : {rss_after_n} KiB   (no clear_trackers)");
    println!("RSS after {} one-shots       : {rss_after_2n} KiB   (no clear_trackers)", 2 * N);
    println!("RSS after {} more, cleared   : {rss_after_cleared} KiB   (clear_trackers every 64 calls)", 2 * N);
}
