//! Post-update exports from shell state to the runtime (02 §1, U0-14).

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    components::{
        Decoration, LastConfigured, LayoutRect, OnOutput, OutputMode, ParentWindow, TargetRect,
        TargetStates, Unmapped, Visual, Window, WorkArea,
    },
    geometry::Size,
    ops::{PendingConfigures, PendingOutputChanges, RedrawRequest},
    ui::UiSurface,
};

/// Emit one configure whenever the target rectangle or window states differ
/// from the last acknowledged request. The runtime marks the window as
/// configured only after `send_configure` succeeds, so a missing protocol
/// handle retries on the next update instead of dropping the configure.
pub fn export_configures(
    windows: Query<
        (
            Entity,
            &TargetRect,
            &TargetStates,
            Option<&LastConfigured>,
            Option<&OnOutput>,
            Option<&ParentWindow>,
            Option<&Decoration>,
        ),
        (With<Window>, Without<Unmapped>),
    >,
    areas: Query<&WorkArea>,
    config: Res<crate::ShellConfig>,
    devices: Res<crate::components::InputDevices>,
    mut pending: ResMut<PendingConfigures>,
) {
    for (entity, target, states, configured, output, parent, decoration) in &windows {
        let rect = target.0;
        let states = *states;
        let decoration = decoration.copied().unwrap_or_default();
        let bounds = output
            .and_then(|output| areas.get(output.0).ok())
            .map(|area| Size::new(area.0.width.max(1.0), area.0.height.max(1.0)))
            .unwrap_or_else(|| Size::new(rect.width.max(1.0), rect.height.max(1.0)));
        if configured.copied()
            == Some(LastConfigured {
                rect,
                states,
                decoration,
                bounds,
            })
        {
            continue;
        }
        let title = if states.fullscreen || parent.is_some() || decoration != Decoration::Server {
            0.0
        } else {
            window_title_height(output.map(|output| output.0), &config, &devices)
        };
        pending.0.push(crate::Configure {
            entity,
            size: Size::new(rect.width.max(1.0), (rect.height - title).max(1.0)),
            states,
            decoration,
            bounds,
        });
    }
}

fn window_title_height(
    output: Option<Entity>,
    config: &crate::ShellConfig,
    devices: &crate::components::InputDevices,
) -> f64 {
    let Some(output) = output else {
        return 0.0;
    };
    let touchscreen = devices
        .touchscreens
        .values()
        .any(|mapped| *mapped == output);
    let density = crate::ui::Density::resolve(&config.0, touchscreen, false);
    crate::ui::UiMetrics::of(density).title_bar_height as f64
}

/// Mark a configure as successfully handed to the Wayland client.
pub fn mark_configured(
    world: &mut World,
    entity: Entity,
    rect: crate::geometry::Rect,
    states: TargetStates,
) {
    let decoration = world.get::<Decoration>(entity).copied().unwrap_or_default();
    let bounds = world
        .get::<OnOutput>(entity)
        .and_then(|output| world.get::<WorkArea>(output.0))
        .map(|area| Size::new(area.0.width.max(1.0), area.0.height.max(1.0)))
        .unwrap_or_else(|| Size::new(rect.width.max(1.0), rect.height.max(1.0)));
    if let Ok(mut entity) = world.get_entity_mut(entity) {
        entity.insert(LastConfigured {
            rect,
            states,
            decoration,
            bounds,
        });
    }
}

pub fn export_outputs(
    changed: Query<(Entity, &OutputMode), Changed<OutputMode>>,
    mut pending: ResMut<PendingOutputChanges>,
) {
    for (entity, mode) in &changed {
        pending.0.push(crate::OutputChange {
            entity,
            transform: Some(mode.transform),
            scale: Some(mode.scale),
        });
    }
}

#[derive(SystemParam)]
pub struct DamageState<'w> {
    pub app_list: Res<'w, crate::apps::AppList>,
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
    presentation: Query<
        &UiSurface,
        Or<(
            Changed<crate::components::UiOffset>,
            Changed<crate::components::UiOpacity>,
            Changed<crate::components::UiScale>,
        )>,
    >,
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
    for surface in &presentation {
        redraw.queue(surface.output);
    }
    for output in &outputs {
        redraw.queue(output);
    }
    let global_changed = state.app_list.is_changed()
        || state.osd.is_changed()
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
        components::{OutputInfo, OutputPosition, OutputPower, OutputStage, WorkArea},
        geometry::{Point, Rect, Scale120},
        ops::PendingConfigures,
        stage::Stage,
    };

    #[test]
    fn configure_export_waits_for_a_real_target_change() {
        use bevy_ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<PendingConfigures>();
        world.init_resource::<crate::ShellConfig>();
        world.init_resource::<crate::components::InputDevices>();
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

        world.run_system_once(export_configures).unwrap();
        let first = world.resource_mut::<PendingConfigures>().take();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].entity, window);
        let rect = world.get::<TargetRect>(window).unwrap().0;
        mark_configured(&mut world, window, rect, first[0].states);

        world.run_system_once(export_configures).unwrap();
        assert!(world.resource_mut::<PendingConfigures>().take().is_empty());

        world.get_mut::<WorkArea>(output).unwrap().0 = Rect::new(0.0, 0.0, 640.0, 480.0);
        world.run_system_once(export_configures).unwrap();
        let bounds_changed = world.resource_mut::<PendingConfigures>().take();
        assert_eq!(bounds_changed.len(), 1);
        assert_eq!(bounds_changed[0].entity, window);
        assert_eq!(bounds_changed[0].bounds, Size::new(640.0, 480.0));
    }
}
