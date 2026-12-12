//! Post-update exports from shell state to the runtime (02 §1, U0-14).

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    components::{
        ConfigurePending, Decoration, LastConfigured, LayoutRect, OnOutput, OutputMode,
        ParentWindow, TargetRect, TargetStates, Unmapped, Visual, Window, WorkArea,
    },
    geometry::Size,
    ops::{PendingConfigures, PendingOutputChanges, RedrawRequest},
    ui::UiSurface,
};

pub fn configure_export_inputs_changed(
    windows: Query<
        Entity,
        (
            With<Window>,
            Or<(
                Changed<TargetRect>,
                Changed<TargetStates>,
                Changed<Decoration>,
                Changed<OnOutput>,
                Changed<ParentWindow>,
            )>,
        ),
    >,
    pending: Query<Entity, With<ConfigurePending>>,
    areas: Query<Entity, Changed<WorkArea>>,
    unmapped: Query<Entity, Changed<Unmapped>>,
    config: Res<crate::ShellConfig>,
    devices: Res<crate::components::InputDevices>,
    removed_targets: RemovedComponents<TargetRect>,
    removed_states: RemovedComponents<TargetStates>,
    removed_decorations: RemovedComponents<Decoration>,
    removed_outputs: RemovedComponents<OnOutput>,
    removed_parents: RemovedComponents<ParentWindow>,
    removed_areas: RemovedComponents<WorkArea>,
) -> bool {
    !windows.is_empty()
        || !pending.is_empty()
        || !areas.is_empty()
        || !unmapped.is_empty()
        || config.is_changed()
        || devices.is_changed()
        || !removed_targets.is_empty()
        || !removed_states.is_empty()
        || !removed_decorations.is_empty()
        || !removed_outputs.is_empty()
        || !removed_parents.is_empty()
        || !removed_areas.is_empty()
}

/// Emit one configure whenever the target rectangle or window states differ
/// from the last acknowledged request. A `ConfigurePending` marker keeps a
/// failed send in the dirty set; the runtime removes it only after
/// `send_configure` succeeds.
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
            Has<ConfigurePending>,
        ),
        (With<Window>, Without<Unmapped>),
    >,
    areas: Query<&WorkArea>,
    config: Res<crate::ShellConfig>,
    devices: Res<crate::components::InputDevices>,
    unmapped: Query<Entity, (With<Unmapped>, With<ConfigurePending>)>,
    mut commands: Commands,
    mut pending: ResMut<PendingConfigures>,
) {
    for entity in &unmapped {
        commands.entity(entity).remove::<ConfigurePending>();
    }
    for (entity, target, states, configured, output, parent, decoration, pending_marker) in &windows
    {
        let rect = target.0;
        let states = *states;
        let decoration = decoration.copied().unwrap_or_default();
        let bounds = output
            .and_then(|output| areas.get(output.0).ok())
            .map(|area| Size::new(area.0.width.max(1.0), area.0.height.max(1.0)))
            .unwrap_or_else(|| Size::new(rect.width.max(1.0), rect.height.max(1.0)));
        let size = configured_size(
            rect,
            states,
            parent.is_some(),
            decoration,
            output.map(|output| output.0),
            &config,
            &devices,
        );
        if configured.copied()
            == Some(LastConfigured {
                size,
                states,
                decoration,
                bounds,
            })
        {
            if pending_marker {
                commands.entity(entity).remove::<ConfigurePending>();
            }
            continue;
        }
        pending.0.push(crate::Configure {
            entity,
            size,
            states,
            decoration,
            bounds,
        });
        commands.entity(entity).insert(ConfigurePending);
    }
}

fn configured_size(
    rect: crate::geometry::Rect,
    states: TargetStates,
    parented: bool,
    decoration: Decoration,
    output: Option<Entity>,
    config: &crate::ShellConfig,
    devices: &crate::components::InputDevices,
) -> Size {
    let title = if states.fullscreen || parented || decoration != Decoration::Server {
        0.0
    } else {
        window_title_height(output, config, devices)
    };
    Size::new(rect.width.max(1.0), (rect.height - title).max(1.0))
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
    let parented = world.get::<ParentWindow>(entity).is_some();
    let output = world.get::<OnOutput>(entity).map(|output| output.0);
    let bounds = output
        .and_then(|output| world.get::<WorkArea>(output))
        .map(|area| Size::new(area.0.width.max(1.0), area.0.height.max(1.0)))
        .unwrap_or_else(|| Size::new(rect.width.max(1.0), rect.height.max(1.0)));
    let size = world
        .get_resource::<crate::ShellConfig>()
        .zip(world.get_resource::<crate::components::InputDevices>())
        .map(|(config, devices)| {
            configured_size(rect, states, parented, decoration, output, config, devices)
        })
        .unwrap_or_else(|| Size::new(rect.width.max(1.0), rect.height.max(1.0)));
    if let Ok(mut entity) = world.get_entity_mut(entity) {
        entity.insert(LastConfigured {
            size,
            states,
            decoration,
            bounds,
        });
        entity.remove::<ConfigurePending>();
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
    pub virtual_pad: Res<'w, crate::virtual_pad::VirtualPad>,
}

pub fn export_damage_inputs_changed(
    windows: Query<
        Entity,
        (
            With<Window>,
            Or<(
                Changed<TargetRect>,
                Changed<TargetStates>,
                Changed<LayoutRect>,
                Changed<Visual>,
                Changed<crate::components::ThumbnailRect>,
            )>,
        ),
    >,
    surfaces: Query<
        Entity,
        (
            With<UiSurface>,
            Or<(
                Changed<UiSurface>,
                Changed<crate::components::UiOffset>,
                Changed<crate::components::UiOpacity>,
                Changed<crate::components::UiScale>,
            )>,
        ),
    >,
    outputs: Query<Entity, Changed<OutputMode>>,
    state: DamageState,
) -> bool {
    !windows.is_empty()
        || !surfaces.is_empty()
        || !outputs.is_empty()
        || state.app_list.is_changed()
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
        || state.osk.is_changed()
        || state.virtual_pad.is_changed()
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
    all_surfaces: Query<&UiSurface>,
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
    export_resource_damage(&all_outputs, &all_surfaces, &state, &mut redraw);
}

fn export_resource_damage(
    all_outputs: &Query<Entity, With<OutputMode>>,
    all_surfaces: &Query<&UiSurface>,
    state: &DamageState,
    redraw: &mut RedrawRequest,
) {
    if state.app_list.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(kind, crate::ui::SurfaceKind::Launchpad)
        });
    }
    if state.osd.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(kind, crate::ui::SurfaceKind::Osd)
        });
    }
    if state.power_menu.is_changed()
        && let Some(output) = state.power_menu.output
    {
        redraw.queue(output);
    }
    if state.top_bar_menu.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(
                kind,
                crate::ui::SurfaceKind::TopBar | crate::ui::SurfaceKind::Menu(_)
            )
        });
    }
    if state.control_center.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(kind, crate::ui::SurfaceKind::ControlCenter)
        });
    }
    if state.notification_panel.is_changed() || state.notifications.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(
                kind,
                crate::ui::SurfaceKind::NotificationCenter | crate::ui::SurfaceKind::TopBar
            )
        });
    }
    if state.banner.is_changed()
        && let Some(output) = state.banner.output
    {
        redraw.queue(output);
    }
    if state.system.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(
                kind,
                crate::ui::SurfaceKind::TopBar
                    | crate::ui::SurfaceKind::ControlCenter
                    | crate::ui::SurfaceKind::NotificationCenter
            )
        });
    }
    if state.lock.is_changed() || state.reveal.is_changed() {
        for output in all_outputs {
            redraw.queue(output);
        }
    }
    if state.launchpad.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(kind, crate::ui::SurfaceKind::Launchpad)
        });
    }
    if state.window_list.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(kind, crate::ui::SurfaceKind::WindowList)
        });
    }
    if state.switcher.is_changed()
        && let Some(output) = state.switcher.output
    {
        redraw.queue(output);
    }
    if state.osk.is_changed() {
        queue_kind(all_surfaces, redraw, |kind| {
            matches!(
                kind,
                crate::ui::SurfaceKind::Osk
                    | crate::ui::SurfaceKind::TopBar
                    | crate::ui::SurfaceKind::Menu(crate::ui::TopBarMenuKind::Ime)
            )
        });
        if state.virtual_pad.enabled
            && let Some(output) = state.virtual_pad.active_output
        {
            redraw.queue(output);
        }
    }
    if state.virtual_pad.is_changed() {
        let outputs = state
            .virtual_pad
            .active_output
            .into_iter()
            .filter(|output| all_outputs.contains(*output))
            .collect::<Vec<_>>();
        for output in outputs {
            redraw.queue(output);
        }
    }
}

fn queue_kind(
    surfaces: &Query<&UiSurface>,
    redraw: &mut RedrawRequest,
    matches: impl Fn(crate::ui::SurfaceKind) -> bool,
) {
    for surface in surfaces {
        if matches(surface.kind) {
            redraw.queue(surface.output);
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
                    enabled: true,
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
        assert!(
            world.get::<ConfigurePending>(window).is_some(),
            "failed configure must stay in the dirty set"
        );
        world.run_system_once(export_configures).unwrap();
        let retry = world.resource_mut::<PendingConfigures>().take();
        assert_eq!(retry.len(), 1, "configure did not retry while pending");
        let rect = world.get::<TargetRect>(window).unwrap().0;
        mark_configured(&mut world, window, rect, first[0].states);
        assert!(world.get::<ConfigurePending>(window).is_none());

        world.run_system_once(export_configures).unwrap();
        assert!(world.resource_mut::<PendingConfigures>().take().is_empty());

        world.get_mut::<WorkArea>(output).unwrap().0 = Rect::new(0.0, 0.0, 640.0, 480.0);
        world.run_system_once(export_configures).unwrap();
        let bounds_changed = world.resource_mut::<PendingConfigures>().take();
        assert_eq!(bounds_changed.len(), 1);
        assert_eq!(bounds_changed[0].entity, window);
        assert_eq!(bounds_changed[0].bounds, Size::new(640.0, 480.0));
    }

    #[test]
    fn panning_window_position_does_not_reexport_configure() {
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
                    enabled: true,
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
        let rect = world.get::<TargetRect>(window).unwrap().0;
        mark_configured(&mut world, window, rect, first[0].states);
        assert!(world.get::<ConfigurePending>(window).is_none());

        world.get_mut::<TargetRect>(window).unwrap().0 = Rect::new(-140.0, 95.0, 300.0, 200.0);
        world.run_system_once(export_configures).unwrap();
        assert!(
            world.resource_mut::<PendingConfigures>().take().is_empty(),
            "position-only pan must not re-export configure"
        );
        assert!(
            world.get::<ConfigurePending>(window).is_none(),
            "position-only pan must not leave ConfigurePending set"
        );

        world.get_mut::<TargetRect>(window).unwrap().0 = Rect::new(-140.0, 95.0, 360.0, 220.0);
        world.run_system_once(export_configures).unwrap();
        let resized = world.resource_mut::<PendingConfigures>().take();
        assert_eq!(resized.len(), 1);
        assert_eq!(resized[0].entity, window);
    }
}
