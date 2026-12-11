use std::{collections::HashMap, time::Duration};

use bevy_ecs::prelude::{Entity, With, Without};
use nekoland_shell::{
    components::{LayoutRect, OnOutput, TargetRect, Unmapped, Window},
    geometry::Rect,
    ops::TimerKey,
};
use smithay::{
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::Transform,
    wayland::{
        compositor::{Barrier, add_blocker, with_states},
        seat::WaylandFocus,
        shell::xdg::ToplevelCachedState,
    },
};

use crate::{protocols::ClientState, state::Nekoland};

const DEADLINE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Transactions {
    next_id: u64,
    active: Option<ActiveTransaction>,
}

pub struct ActiveTransaction {
    pub id: u64,
    pub output: Entity,
    pub reason: String,
    pub transform: Option<nekoland_config::Transform>,
    members: HashMap<Entity, Member>,
}

struct Member {
    surface: WlSurface,
    serial: Option<smithay::utils::Serial>,
    ready: bool,
    barrier: Barrier,
}

impl Transactions {
    pub fn active(&self) -> Option<&ActiveTransaction> {
        self.active.as_ref()
    }
}

pub fn begin(
    state: &mut Nekoland,
    output: Entity,
    reason: impl Into<String>,
    transform: Option<nekoland_config::Transform>,
) {
    if state.transaction.transactions.active.is_some() {
        finish(state, "superseded");
    }

    let windows: Vec<(Entity, Rect, Rect, Option<WlSurface>)> =
        transaction_candidates(state.shell.world(), output)
            .into_iter()
            .filter_map(|(entity, target, layout)| {
                let handle = state.handles.windows.get(&entity)?;
                Some((
                    entity,
                    target,
                    layout,
                    handle.wl_surface().map(|surface| surface.into_owned()),
                ))
            })
            .collect();

    let mut members = HashMap::new();
    for (entity, target, layout, surface) in windows {
        if target.width == layout.width && target.height == layout.height {
            continue;
        }
        let Some(surface) = surface else {
            continue;
        };
        members.insert(
            entity,
            Member {
                surface,
                serial: None,
                ready: false,
                barrier: Barrier::new(false),
            },
        );
    }

    let reason = reason.into();
    if members.is_empty() {
        if let Some(transform) = transform {
            apply_output_transform(state, output, transform);
        }
        state
            .shell
            .send(nekoland_shell::policy::ClientMsg::TransactionFinished);
        return;
    }

    let id = state.transaction.transactions.next_id;
    state.transaction.transactions.next_id =
        state.transaction.transactions.next_id.saturating_add(1);
    state.transaction.transactions.active = Some(ActiveTransaction {
        id,
        output,
        reason,
        transform,
        members,
    });
}

fn transaction_candidates(
    world: &bevy_ecs::world::World,
    output: Entity,
) -> Vec<(Entity, Rect, Rect)> {
    world
        .try_query_filtered::<(Entity, &TargetRect, Option<&LayoutRect>), (
            With<Window>,
            With<OnOutput>,
            Without<Unmapped>,
        )>()
        .map(|mut query| {
            query
                .iter(world)
                .filter_map(|(entity, target, layout)| {
                    let on_output = world.get::<OnOutput>(entity)?;
                    (on_output.0 == output).then_some((
                        entity,
                        target.0,
                        layout.map(|layout| layout.0).unwrap_or(target.0),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn record_configures(
    state: &mut Nekoland,
    configured: &[(Entity, Option<smithay::utils::Serial>)],
) {
    let Some(active) = state.transaction.transactions.active.as_mut() else {
        return;
    };
    let mut recorded = false;
    for (entity, serial) in configured {
        if let Some(member) = active.members.get_mut(entity)
            && member.serial.is_none()
            && let Some(serial) = serial
        {
            member.serial = Some(*serial);
            recorded = true;
        }
    }
    if !recorded {
        if active
            .members
            .values()
            .all(|member| member.serial.is_none())
        {
            finish(state, "no configure sent");
        }
        return;
    }
    let id = active.id;
    let key = TimerKey::TransactionDeadline(id);
    if !state.timers.has(&key) {
        state.arm_timer_after(key, DEADLINE);
    }
}

pub fn pre_commit(state: &mut Nekoland, surface: &WlSurface) {
    let Some(active) = state.transaction.transactions.active.as_mut() else {
        return;
    };
    let Some(member) = active
        .members
        .values_mut()
        .find(|member| member.surface == *surface)
    else {
        return;
    };
    if member.ready {
        return;
    }
    let Some(expected) = member.serial else {
        return;
    };
    let Some(acked) = acks_transaction_configure(surface, expected) else {
        return;
    };
    if !acked {
        return;
    }

    member.ready = true;
    add_blocker(surface, member.barrier.clone());
    let all_ready = active.members.values().all(|member| member.ready);
    if all_ready {
        finish(state, "committed");
    }
}

fn acks_transaction_configure(
    surface: &WlSurface,
    expected: smithay::utils::Serial,
) -> Option<bool> {
    with_states(surface, |states| {
        states
            .cached_state
            .get::<ToplevelCachedState>()
            .pending()
            .last_acked
            .as_ref()
            .map(|configure| configure.serial.is_no_older_than(&expected))
    })
}

pub fn deadline(state: &mut Nekoland, id: u64) {
    if state
        .transaction
        .transactions
        .active
        .as_ref()
        .is_some_and(|active| active.id == id)
    {
        finish(state, "timeout");
    }
}

pub fn remove_window(state: &mut Nekoland, entity: Entity) {
    remove_member(state, entity, "member destroyed");
}

pub fn unmap_window(state: &mut Nekoland, entity: Entity) {
    remove_member(state, entity, "member unmapped");
}

fn remove_member(state: &mut Nekoland, entity: Entity, why: &str) {
    let Some(active) = state.transaction.transactions.active.as_mut() else {
        return;
    };
    let Some(member) = active.members.remove(&entity) else {
        return;
    };
    member.barrier.signal();
    let done = active.members.is_empty() || active.members.values().all(|member| member.ready);
    if done {
        finish(state, why);
    }
}

pub fn finish(state: &mut Nekoland, why: &str) {
    let Some(active) = state.transaction.transactions.active.take() else {
        return;
    };
    state
        .timers
        .disarm(&TimerKey::TransactionDeadline(active.id));
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::TransactionFinished);

    if let Some(transform) = active.transform {
        apply_output_transform(state, active.output, transform);
    }
    state.queue_redraw(active.output);

    for member in active.members.values() {
        member.barrier.signal();
    }
    let surfaces: Vec<WlSurface> = active
        .members
        .values()
        .map(|member| member.surface.clone())
        .collect();
    let dh = state.dh.clone();
    for surface in surfaces {
        let Ok(client) = state.dh.get_client(surface.id()) else {
            continue;
        };
        let Some(client_state) = client.get_data::<ClientState>() else {
            continue;
        };
        client_state.compositor.blocker_cleared(state, &dh);
    }

    tracing::debug!(
        transaction = active.id,
        output = %active.output.to_bits(),
        reason = %active.reason,
        why,
        "transaction completed"
    );
}

fn output_projection(
    state: &Nekoland,
    output_entity: Entity,
    transform: nekoland_config::Transform,
) -> Option<(
    nekoland_shell::components::OutputMode,
    nekoland_shell::geometry::Rect,
    nekoland_shell::geometry::Point,
)> {
    let world = state.shell.world();
    world
        .get::<nekoland_shell::components::OutputMode>(output_entity)
        .cloned()
        .map(|mut mode| {
            let previous_full = mode.logical_size();
            mode.transform = transform;
            let next_full = mode.logical_size();
            let exclusive = world
                .get::<nekoland_shell::components::ExclusiveZones>(output_entity)
                .map(|zones| zones.0)
                .map(|zones| {
                    if (zones.x - 0.0).abs() <= f64::EPSILON
                        && (zones.y - 0.0).abs() <= f64::EPSILON
                        && (zones.width - previous_full.width).abs() <= f64::EPSILON
                        && (zones.height - previous_full.height).abs() <= f64::EPSILON
                    {
                        nekoland_shell::geometry::Rect::new(
                            0.0,
                            0.0,
                            next_full.width,
                            next_full.height,
                        )
                    } else {
                        zones
                    }
                })
                .unwrap_or_else(|| {
                    nekoland_shell::geometry::Rect::new(0.0, 0.0, next_full.width, next_full.height)
                });
            (
                mode,
                exclusive,
                world
                    .get::<nekoland_shell::components::OutputPosition>(output_entity)
                    .map(|position| position.0)
                    .unwrap_or_default(),
            )
        })
}

pub(crate) fn apply_output_transform(
    state: &mut Nekoland,
    output_entity: Entity,
    transform: nekoland_config::Transform,
) {
    let smithay_transform = match transform {
        nekoland_config::Transform::Normal => Transform::Normal,
        nekoland_config::Transform::Rotate90 => Transform::_90,
        nekoland_config::Transform::Rotate180 => Transform::_180,
        nekoland_config::Transform::Rotate270 => Transform::_270,
        nekoland_config::Transform::Flipped => Transform::Flipped,
        nekoland_config::Transform::Flipped90 => Transform::Flipped90,
        nekoland_config::Transform::Flipped180 => Transform::Flipped180,
        nekoland_config::Transform::Flipped270 => Transform::Flipped270,
    };
    let projection = output_projection(state, output_entity, transform);
    if let Some((mode, exclusive, position)) = projection {
        state
            .shell
            .sync_output(output_entity, mode, exclusive, position);
    }
    let output = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output_entity)
        .map(|(_, output)| output.clone());
    if let Some(output) = &output {
        output.change_current_state(None, Some(smithay_transform), None, None);
    }
    let output_name = state
        .shell
        .world()
        .get::<nekoland_shell::components::OutputInfo>(output_entity)
        .map(|info| info.name.clone());
    if let Some(output_name) = output_name {
        match &mut state.backend {
            crate::backend::Backend::Headless(backend) => {
                if let Some(headless) = backend
                    .outputs
                    .iter_mut()
                    .find(|output| output.name == output_name)
                    && let Err(error) =
                        headless.set_transform(&mut backend.renderer, smithay_transform)
                {
                    tracing::warn!(%error, "failed to resize headless output");
                }
            }
            crate::backend::Backend::Tty(backend) => {
                if let Some(output) = backend
                    .outputs
                    .iter_mut()
                    .find(|output| output.name == output_name)
                    && let Err(error) =
                        output.set_transform(&mut backend.renderer, smithay_transform)
                {
                    tracing::warn!(%error, "failed to resize DRM output");
                }
            }
        }
    }
    if let Some(output) = output {
        smithay::desktop::layer_map_for_output(&output).arrange();
    }
    let now = state.clock_now();
    let spring = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| nekoland_shell::animation::SpringConfig::from_config(&config.0.animation))
        .unwrap_or_default();
    state
        .runtime
        .rotation_animation
        .start(output_entity, now, spring);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::prelude::World;

    #[test]
    fn transaction_candidates_skip_unmapped_windows() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let other_output = world.spawn_empty().id();
        let target = Rect::new(10.0, 20.0, 300.0, 200.0);
        let layout = Rect::new(0.0, 0.0, 100.0, 80.0);
        let mapped = world
            .spawn((
                Window,
                OnOutput(output),
                TargetRect(target),
                LayoutRect(layout),
            ))
            .id();
        world.spawn((
            Window,
            OnOutput(output),
            TargetRect(target),
            LayoutRect(layout),
            Unmapped,
        ));
        world.spawn((
            Window,
            OnOutput(other_output),
            TargetRect(target),
            LayoutRect(layout),
        ));

        assert_eq!(
            transaction_candidates(&world, output),
            vec![(mapped, target, layout)]
        );
    }
}
