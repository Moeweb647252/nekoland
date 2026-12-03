//! Post-update exports from shell state to the runtime (02 §1, U0-14).

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    components::{
        LastConfigured, LayoutRect, OnOutput, OutputMode, OutputStage, ParentWindow, TargetRect,
        TargetStates, Unmapped, Visual, Window, WorkArea,
    },
    geometry::Size,
    ops::{PendingConfigures, PendingOutputChanges, RedrawRequest},
    stage::StageMode,
    ui::UiSurface,
};

/// Recompute activated/suspended projections from the stage before exporting
/// the corresponding xdg configure requests.
pub fn sync_window_states(world: &mut World) {
    let stages: Vec<(Entity, StageMode)> = world
        .query::<(Entity, &OutputStage)>()
        .iter(world)
        .map(|(entity, stage)| (entity, stage.0.mode.clone()))
        .collect();
    let windows: Vec<(Entity, Entity)> = world
        .query_filtered::<(Entity, &OnOutput), (With<Window>, Without<Unmapped>)>()
        .iter(world)
        .map(|(entity, output)| (entity, output.0))
        .collect();

    for (entity, output) in windows {
        let Some((_, mode)) = stages.iter().find(|(candidate, _)| *candidate == output) else {
            continue;
        };
        let mut root = entity;
        while let Some(parent) = world.get::<ParentWindow>(root).map(|parent| parent.0) {
            root = parent;
        }
        let (activated, suspended) = match mode {
            StageMode::Canvas => (true, false),
            StageMode::Single(focused) => (root == *focused, root != *focused),
            StageMode::Split { first, second, .. } => {
                let visible = root == *first || root == *second;
                (visible, !visible)
            }
            StageMode::Overview { .. } => (false, true),
        };
        if let Some(mut states) = world.get_mut::<TargetStates>(entity)
            && (states.activated != activated || states.suspended != suspended)
        {
            states.activated = activated;
            states.suspended = suspended;
        }
    }
}

/// Emit one configure whenever the target rectangle or window states differ
/// from the last acknowledged request. The runtime marks the window as
/// configured only after `send_configure` succeeds, so a missing protocol
/// handle retries on the next update instead of dropping the configure.
pub fn export_configures(world: &mut World) {
    sync_window_states(world);
    let rows: Vec<(Entity, crate::geometry::Rect, TargetStates, Option<LastConfigured>)> = world
        .query_filtered::<
            (Entity, &TargetRect, &TargetStates, Option<&LastConfigured>),
            (With<Window>, Without<Unmapped>),
        >()
        .iter(world)
        .map(|(entity, rect, states, configured)| {
            (entity, rect.0, *states, configured.copied())
        })
        .collect();

    let mut configures = Vec::new();
    for (entity, rect, states, configured) in rows {
        if configured == Some(LastConfigured { rect, states }) {
            continue;
        }
        let bounds = world
            .get::<OnOutput>(entity)
            .and_then(|output| world.get::<WorkArea>(output.0))
            .map(|area| Size::new(area.0.width.max(1.0), area.0.height.max(1.0)))
            .unwrap_or_else(|| Size::new(rect.width.max(1.0), rect.height.max(1.0)));
        let title = if states.fullscreen {
            0.0
        } else {
            window_title_height(world, entity)
        };
        configures.push(crate::Configure {
            entity,
            size: Size::new(rect.width.max(1.0), (rect.height - title).max(1.0)),
            states,
            bounds,
        });
    }
    if !configures.is_empty() {
        world
            .resource_mut::<PendingConfigures>()
            .0
            .extend(configures);
    }
}

fn window_title_height(world: &World, entity: Entity) -> f64 {
    let Some(output) = world.get::<OnOutput>(entity).map(|on| on.0) else {
        return 0.0;
    };
    if world.get::<ParentWindow>(entity).is_some() {
        return 0.0;
    }
    let config = world.get_resource::<crate::ShellConfig>();
    let devices = world.get_resource::<crate::components::InputDevices>();
    let touchscreen = devices.is_some_and(|devices| {
        devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output)
    });
    let density = config
        .map(|config| crate::ui::Density::resolve(&config.0, touchscreen, false))
        .unwrap_or(crate::ui::Density::Compact);
    crate::ui::UiMetrics::of(density).title_bar_height as f64
}

/// Mark a configure as successfully handed to the Wayland client.
pub fn mark_configured(
    world: &mut World,
    entity: Entity,
    rect: crate::geometry::Rect,
    states: TargetStates,
) {
    if let Ok(mut entity) = world.get_entity_mut(entity) {
        entity.insert(LastConfigured { rect, states });
    }
}

pub fn export_outputs(world: &mut World) {
    let changed: Vec<(Entity, OutputMode)> = world
        .query_filtered::<(Entity, &OutputMode), Changed<OutputMode>>()
        .iter(world)
        .map(|(entity, mode)| (entity, mode.clone()))
        .collect();
    if changed.is_empty() {
        return;
    }
    let mut pending = world.resource_mut::<PendingOutputChanges>();
    for (entity, mode) in changed {
        pending.0.push(crate::OutputChange {
            entity,
            transform: Some(mode.transform),
            scale: Some(mode.scale),
        });
    }
}

#[derive(SystemParam)]
pub struct DamageState<'w> {
    pub osd: Res<'w, crate::ui::Osd>,
    pub power_menu: Res<'w, crate::ui::PowerMenu>,
    pub top_bar_menu: Res<'w, crate::ui::TopBarMenu>,
    pub control_center: Res<'w, crate::ControlCenter>,
    pub notification_panel: Res<'w, crate::system::NotificationPanel>,
    pub notifications: Res<'w, crate::system::NotificationCenter>,
    pub banner: Res<'w, crate::system::NotificationBanner>,
    pub system: Res<'w, crate::system::SystemStatus>,
    pub lock: Res<'w, crate::system::SessionLock>,
    pub reveal: Res<'w, crate::system::StatusBarReveal>,
    pub launchpad: Res<'w, crate::apps::Launchpad>,
    pub window_list: Res<'w, crate::components::WindowListState>,
    pub switcher: Res<'w, crate::switcher::Switcher>,
    pub osk: Res<'w, crate::osk::Osk>,
}

/// Queue a redraw for shell-owned visual changes. Backend-only reasons
/// (client commits, cursor, VBlank) continue to call the runtime directly.
#[allow(clippy::too_many_arguments)]
pub fn export_damage(
    window_rects: Query<&OnOutput, (Changed<TargetRect>, With<Window>)>,
    window_states: Query<&OnOutput, (Changed<TargetStates>, With<Window>)>,
    layouts: Query<&OnOutput, Changed<LayoutRect>>,
    visuals: Query<&OnOutput, Changed<Visual>>,
    thumbnails: Query<&OnOutput, Changed<crate::components::ThumbnailRect>>,
    surfaces: Query<&UiSurface, Changed<UiSurface>>,
    outputs: Query<Entity, (Changed<OutputMode>, Without<Unmapped>)>,
    all_outputs: Query<Entity, With<OutputMode>>,
    state: DamageState,
    mut redraw: ResMut<RedrawRequest>,
) {
    for output in &window_rects {
        redraw.queue(output.0);
    }
    for output in &window_states {
        redraw.queue(output.0);
    }
    for output in &layouts {
        redraw.queue(output.0);
    }
    for output in &visuals {
        redraw.queue(output.0);
    }
    for output in &thumbnails {
        redraw.queue(output.0);
    }
    for surface in &surfaces {
        redraw.queue(surface.output);
    }
    for output in &outputs {
        redraw.queue(output);
    }
    let global_changed = state.osd.is_changed()
        || state.power_menu.is_changed()
        || state.top_bar_menu.is_changed()
        || state.control_center.is_changed()
        || state.notification_panel.is_changed()
        || state.notifications.is_changed()
        || state.banner.is_changed()
        || state.system.is_changed()
        || state.lock.is_changed()
        || state.reveal.is_changed()
        || state.launchpad.is_changed()
        || state.window_list.is_changed()
        || state.switcher.is_changed()
        || state.osk.is_changed();
    if global_changed {
        for output in &all_outputs {
            redraw.queue(output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{OutputInfo, OutputPosition, OutputPower, WorkArea},
        geometry::{Point, Rect, Scale120},
        ops::PendingConfigures,
        stage::Stage,
    };

    #[test]
    fn configure_export_waits_for_a_real_target_change() {
        let mut world = World::new();
        world.init_resource::<PendingConfigures>();
        let output = world
            .spawn((
                OutputInfo {
                    name: "test".to_owned(),
                    make: String::new(),
                    model: String::new(),
                    size_mm: (0, 0),
                    internal: true,
                },
                OutputMode {
                    size_px: crate::geometry::Size::new(800.0, 600.0),
                    refresh_mhz: 60_000,
                    scale: Scale120::default(),
                    transform: nekoland_config::Transform::Normal,
                },
                OutputPosition(Point::ZERO),
                OutputPower(crate::components::PowerLevel::On),
                WorkArea(Rect::new(0.0, 0.0, 800.0, 600.0)),
                OutputStage(Stage::new()),
            ))
            .id();
        let window = world
            .spawn((
                Window,
                OnOutput(output),
                TargetRect(Rect::new(10.0, 20.0, 300.0, 200.0)),
                TargetStates::default(),
            ))
            .id();

        export_configures(&mut world);
        let first = world.resource_mut::<PendingConfigures>().take();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].entity, window);
        let rect = world.get::<TargetRect>(window).unwrap().0;
        mark_configured(&mut world, window, rect, first[0].states);

        export_configures(&mut world);
        assert!(world.resource_mut::<PendingConfigures>().take().is_empty());
    }
}
