use std::time::Duration;

use bevy_app::App;
use bevy_ecs::prelude::*;

use crate::{
    components::*,
    geometry::{Point, Rect, Size},
    ops::{Op, PendingOps, RedrawRequest},
    time::FrameClock,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameInput {
    pub now: Duration,
    pub next_present: Vec<(Entity, Duration)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Configure {
    pub entity: Entity,
    pub size: Size,
    pub states: TargetStates,
    pub decoration: Decoration,
    pub bounds: Size,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputChange {
    pub entity: Entity,
    pub transform: Option<nekoland_config::Transform>,
    pub scale: Option<crate::geometry::Scale120>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpdateOutput {
    pub configures: Vec<Configure>,
    pub outputs: Vec<OutputChange>,
    pub redraw: Vec<Entity>,
    pub ops: Vec<Op>,
    pub transaction: Option<crate::ops::PendingTransaction>,
}

impl UpdateOutput {
    pub fn clear(&mut self) {
        self.configures.clear();
        self.outputs.clear();
        self.redraw.clear();
        self.ops.clear();
        self.transaction = None;
    }
}

pub struct Shell {
    app: App,
    last_transaction: Option<crate::ops::PendingTransaction>,
}

impl Shell {
    pub fn new(
        config: nekoland_config::Config,
        saved: crate::osk::OskState,
        user_layouts: Vec<crate::osk::OskLayout>,
        clock_mode: crate::time::ClockMode,
    ) -> Self {
        let mut app = crate::shell_app();
        app.insert_resource(FrameClock::new(clock_mode));
        app.insert_resource(crate::ShellConfig(config.clone()));
        let now = app.world().resource::<FrameClock>().now;
        let active = app
            .world()
            .get_resource::<crate::components::ActiveOutput>()
            .copied()
            .unwrap_or_default();
        app.world_mut().insert_resource(active);
        app.world_mut()
            .insert_resource(crate::system::LastActivity(now));
        {
            let mut rotation = *app.world().resource::<Rotation>();
            rotation.auto = config.rotation.applies_sensor();
            rotation.locked = config.rotation.locked;
            app.world_mut().insert_resource(rotation);
        }
        {
            let mut osk = app.world_mut().resource_mut::<crate::osk::Osk>();
            for layout in user_layouts {
                osk.library.insert(layout);
            }
            osk.apply_config(&config);
            osk.apply_state(saved);
        }
        {
            let mut pad = app
                .world_mut()
                .resource_mut::<crate::virtual_pad::VirtualPad>();
            // Startup has no earlier config: diff `enabled` against the
            // freshly defaulted resource (false) so `enabled = true` shows.
            let was_enabled = pad.enabled;
            pad.apply_config(&config.virtual_pad, was_enabled);
        }
        app.world_mut()
            .resource_mut::<crate::components::InputDevices>()
            .touch_mode = match config.input.touchscreen.mode {
            nekoland_config::TouchscreenMode::Mixed => crate::components::TouchMode::Mixed,
            nekoland_config::TouchscreenMode::Touchpad => crate::components::TouchMode::Touchpad,
        };
        app.world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .do_not_disturb = config.ui.dnd;
        app.finish();
        app.cleanup();
        Self {
            app,
            last_transaction: None,
        }
    }

    pub fn world(&self) -> &World {
        self.app.world()
    }

    pub fn resource<R: Resource>(&self) -> Option<&R> {
        self.app.world().get_resource::<R>()
    }

    pub fn send<M: bevy_ecs::message::Message>(&mut self, msg: M) {
        self.app.world_mut().write_message(msg);
    }

    pub fn clock(&self) -> Duration {
        self.app.world().resource::<FrameClock>().now
    }

    pub fn update(&mut self, frame: &FrameInput, out: &mut UpdateOutput) {
        out.clear();
        if let Some(mut stats) = self
            .app
            .world_mut()
            .get_resource_mut::<crate::ops::LayoutStats>()
        {
            stats.last_updates = 0;
            stats.last_work_area_updates = 0;
            stats.last_thumbnail_updates = 0;
        }
        {
            let mut clock = self.app.world_mut().resource_mut::<FrameClock>();
            clock.set_now(frame.now);
            for (output, at) in &frame.next_present {
                clock.set_next_present(*output, *at);
            }
        }
        self.app.update();
        let ops = self.app.world_mut().resource_mut::<PendingOps>().take();
        out.ops.extend(ops);
        out.redraw
            .extend(self.app.world_mut().resource_mut::<RedrawRequest>().take());
        out.configures.extend(
            self.app
                .world_mut()
                .resource_mut::<crate::ops::PendingConfigures>()
                .take(),
        );
        out.outputs.extend(
            self.app
                .world_mut()
                .resource_mut::<crate::ops::PendingOutputChanges>()
                .take(),
        );
        let transaction = self
            .app
            .world()
            .get_resource::<crate::ops::PendingTransaction>()
            .cloned()
            .filter(|transaction| transaction.reason.is_some());
        if transaction != self.last_transaction {
            out.transaction = transaction.clone();
            self.last_transaction = transaction;
        }
    }

    pub fn spawn_output(&mut self, info: OutputInfo, mode: OutputMode, position: Point) -> Entity {
        let logical = mode.logical_size();
        let status_height = f64::from(
            crate::system::Density::resolve(
                &self.app.world().resource::<crate::ShellConfig>().0,
                info.internal,
                false,
            )
            .bar_height(),
        )
        .min(logical.height);
        let entity = self
            .app
            .world_mut()
            .spawn((
                info,
                mode,
                OutputPosition(position),
                OutputPower(PowerLevel::On),
                crate::policy::OutputGesture::default(),
                CanvasViewport::default(),
                OutputStage(crate::stage::Stage::new()),
                ExclusiveZones(Rect::new(0.0, 0.0, logical.width, logical.height)),
                WorkArea(Rect::new(
                    position.x,
                    position.y + status_height,
                    logical.width,
                    (logical.height - status_height).max(1.0),
                )),
            ))
            .id();
        let world = self.app.world_mut();
        let mut active =
            *world.get_resource_or_insert_with(crate::components::ActiveOutput::default);
        if active
            .0
            .is_none_or(|output| world.get_entity(output).is_err())
        {
            active.0 = Some(entity);
            world.insert_resource(active);
        }
        entity
    }

    pub fn spawn_window(&mut self) -> Entity {
        let window = self
            .app
            .world_mut()
            .spawn((
                Window,
                Unmapped,
                FloatingWindow,
                CommitCount::default(),
                AppInfo::default(),
                SizeHints::default(),
                TargetStates::default(),
                Stacking::default(),
                Visual::default(),
                WantsDecoration::default(),
                Decoration::default(),
            ))
            .id();
        let world = self.app.world_mut();
        let active = world
            .get_resource::<crate::components::ActiveOutput>()
            .and_then(|active| active.0);
        if let Some(output) = active {
            world.entity_mut(window).insert(OnOutput(output));
        }
        window
    }

    pub fn spawn_layer(
        &mut self,
        namespace: String,
        output: Entity,
        level: LayerLevel,
        keyboard: KeyboardInteractivity,
    ) -> Entity {
        self.app
            .world_mut()
            .spawn((
                LayerInfo {
                    namespace,
                    level,
                    keyboard,
                },
                OnOutput(output),
            ))
            .id()
    }

    pub fn despawn(&mut self, entity: Entity) {
        let world = self.app.world_mut();
        if world.get_entity(entity).is_err() {
            return;
        }
        let mut moved_windows = Vec::new();
        let mut migration_roots = Vec::new();
        let mut migration_target_entity = None;
        if world.get::<OutputInfo>(entity).is_some() {
            let surfaces: Vec<Entity> = world
                .try_query::<(Entity, &crate::ui::UiSurface)>()
                .map(|mut query| {
                    query
                        .iter(world)
                        .filter(|(_, surface)| surface.output == entity)
                        .map(|(surface, _)| surface)
                        .collect()
                })
                .unwrap_or_default();
            for surface in surfaces {
                world.entity_mut(surface).despawn();
            }
            let target = migration_target(world, entity);
            if let Some(target) = target {
                let roots: Vec<Entity> = world
                    .get::<OutputStage>(entity)
                    .map(|stage| {
                        let mut windows = stage.0.mode.windows();
                        for recent in &stage.0.recents {
                            windows.extend(recent.windows());
                        }
                        windows.sort_unstable();
                        windows.dedup();
                        windows
                    })
                    .unwrap_or_default();
                let descendants = window_descendants(world, entity, &roots);
                moved_windows = roots
                    .iter()
                    .copied()
                    .chain(descendants)
                    .map(|window| (window, target))
                    .collect();
                migration_roots = roots;
                migration_target_entity = Some(target);
            }
        }
        world.entity_mut(entity).despawn();
        // 06 §10: a window moved because its output disappeared joins the
        // target MRU at the end and stays in the background. Unlike the
        // user-facing "move to display", it must not raise the window or
        // switch the target stage back to `Canvas`.
        for (window, output) in moved_windows {
            world.entity_mut(window).insert(OnOutput(output));
        }
        if let Some(target) = migration_target_entity
            && let Some(mut stage) = world.get_mut::<OutputStage>(target)
        {
            for root in migration_roots {
                if !stage.0.recents.iter().any(|item| item.contains(root)) {
                    stage.0.recents.push(crate::stage::RecentItem::Single(root));
                }
            }
        }
        if world
            .get_resource::<crate::components::ActiveOutput>()
            .is_some_and(|active| active.0 == Some(entity))
        {
            let fallback = world
                .try_query::<(Entity, &OutputInfo)>()
                .and_then(|mut query| {
                    query
                        .iter(world)
                        .find(|(_, info)| info.internal)
                        .or_else(|| query.iter(world).next())
                        .map(|(output, _)| output)
                });
            world.insert_resource(crate::components::ActiveOutput(fallback));
        }
        self.app
            .world_mut()
            .write_message(crate::policy::ClientMsg::Destroyed(entity));
    }

    /// Update the projected window state.
    ///
    /// `icon` is a patch: `None` keeps the current icon, `Some(None)` clears
    /// it, and `Some(Some(name))` sets the xdg icon name.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_window(
        &mut self,
        entity: Entity,
        output: Option<Entity>,
        app_id: Option<&str>,
        title: Option<&str>,
        icon: Option<Option<String>>,
        size: Option<Size>,
        hints: Option<SizeHints>,
        parent: ParentChange,
        wants_decoration: Option<WantsDecoration>,
        commit: bool,
    ) {
        let world = self.app.world_mut();
        if world.get_entity(entity).is_err() {
            return;
        }
        if let Some(output) = output
            && world
                .get::<OnOutput>(entity)
                .is_none_or(|current| current.0 != output)
        {
            world.entity_mut(entity).insert(OnOutput(output));
        }
        if let Some(mut info) = world.get_mut::<AppInfo>(entity) {
            let icon_changed = icon
                .as_ref()
                .is_some_and(|next_icon| info.icon != *next_icon);
            let app_id_changed = app_id.is_some_and(|app_id| info.app_id != app_id);
            let title_changed = title.is_some_and(|title| info.title != title);
            if app_id_changed || title_changed || icon_changed {
                if let Some(app_id) = app_id {
                    info.app_id = app_id.to_owned();
                }
                if let Some(title) = title {
                    info.title = title.to_owned();
                }
                if let Some(next_icon) = icon {
                    info.icon = next_icon;
                }
            }
        }
        if commit && let Some(mut count) = world.get_mut::<CommitCount>(entity) {
            count.0 = count.0.saturating_add(1);
        }
        if let Some(size) = size
            && world
                .get::<ClientSize>(entity)
                .is_none_or(|current| current.0 != size)
        {
            world.entity_mut(entity).insert(ClientSize(size));
        }
        if let Some(hints) = hints
            && world
                .get::<SizeHints>(entity)
                .is_none_or(|current| *current != hints)
        {
            world.entity_mut(entity).insert(hints);
        }
        match parent {
            ParentChange::Keep => {}
            ParentChange::Set(parent) => {
                if world
                    .get::<ParentWindow>(entity)
                    .is_none_or(|current| current.0 != parent)
                {
                    world.entity_mut(entity).insert(ParentWindow(parent));
                }
            }
            ParentChange::Clear => {
                if world.get::<ParentWindow>(entity).is_some() {
                    world.entity_mut(entity).remove::<ParentWindow>();
                }
            }
        }
        if let Some(wants_decoration) = wants_decoration
            && world
                .get::<WantsDecoration>(entity)
                .is_none_or(|current| *current != wants_decoration)
        {
            world.entity_mut(entity).insert(wants_decoration);
        }
    }

    pub fn sync_layer(
        &mut self,
        entity: Entity,
        output: Entity,
        rect: Rect,
        level: LayerLevel,
        keyboard: KeyboardInteractivity,
    ) {
        if self.app.world().get_entity(entity).is_err() {
            return;
        }
        let world = self.app.world_mut();
        if world
            .get::<OnOutput>(entity)
            .is_none_or(|current| current.0 != output)
        {
            world.entity_mut(entity).insert(OnOutput(output));
        }
        if world
            .get::<LayoutRect>(entity)
            .is_none_or(|current| current.0 != rect)
        {
            world.entity_mut(entity).insert(LayoutRect(rect));
        }
        if world
            .get::<LayerInfo>(entity)
            .is_none_or(|current| current.level != level || current.keyboard != keyboard)
            && let Some(mut info) = world.get_mut::<LayerInfo>(entity)
        {
            info.level = level;
            info.keyboard = keyboard;
        }
    }

    pub fn sync_output(
        &mut self,
        entity: Entity,
        mode: OutputMode,
        exclusive: Rect,
        position: Point,
    ) {
        let world = self.app.world_mut();
        if world.get_entity(entity).is_err() {
            return;
        }
        if world
            .get::<OutputMode>(entity)
            .is_none_or(|current| *current != mode)
        {
            world.entity_mut(entity).insert(mode);
        }
        if world
            .get::<ExclusiveZones>(entity)
            .is_none_or(|current| current.0 != exclusive)
        {
            world.entity_mut(entity).insert(ExclusiveZones(exclusive));
        }
        if world
            .get::<OutputPosition>(entity)
            .is_none_or(|current| current.0 != position)
        {
            world.entity_mut(entity).insert(OutputPosition(position));
        }
    }

    pub fn mark_configured(&mut self, entity: Entity, rect: Rect, states: TargetStates) {
        crate::export::mark_configured(self.app.world_mut(), entity, rect, states);
    }

    pub fn layout_updates(&self) -> u64 {
        self.app
            .world()
            .get_resource::<crate::ops::LayoutStats>()
            .map_or(0, |stats| stats.max_updates)
    }

    pub fn find_text_field(&self, prefix: &str) -> Option<(Entity, crate::ui::UiTextField)> {
        let world = self.app.world();
        world
            .try_query::<(Entity, &crate::ui::UiTextField)>()
            .and_then(|mut query| {
                query
                    .iter(world)
                    .find(|(_, field)| field.key.starts_with(prefix))
                    .map(|(entity, field)| (entity, field.clone()))
            })
    }

    pub fn osk_highlight_alternate(&mut self, index: usize) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.set_alternate_selected(index);
        }
    }

    pub fn set_ui_rect(&mut self, entity: Entity, rect: Rect) {
        let world = self.app.world_mut();
        let Some(mut surface) = world.get_mut::<crate::ui::UiSurface>(entity) else {
            return;
        };
        if surface.rect == rect {
            return;
        }
        surface.rect = rect;
        if let Some(transition) = world.get::<crate::ui::UiTransition>(entity).copied()
            && let Some(mut offset) = world.get_mut::<UiOffset>(entity)
        {
            offset.set_if_neq(transition.composite(rect).offset);
        }
    }

    /// 06 §2: the `[window]`/`[[window_rule]]` mode for a window's first
    /// configure. Public so the bin can put `maximized`/`fullscreen` into the
    /// first xdg configure instead of sending a floating size first.
    pub fn initial_rule_mode(&self, entity: Entity) -> Option<crate::policy::WindowRuleMode> {
        if self.app.world().get::<ParentWindow>(entity).is_some() {
            return None;
        }
        let config = self.app.world().get_resource::<crate::ShellConfig>()?;
        let mode =
            crate::policy::resolve_window_policy_for(self.app.world(), entity, &config.0).mode;
        (!matches!(mode, crate::policy::WindowRuleMode::Floating)).then_some(mode)
    }

    pub fn initial_configure(&mut self, entity: Entity) -> Option<(Size, Size, Point)> {
        let parented = self.app.world().get::<ParentWindow>(entity).is_some();
        // 06 §2: an enabled `[[window_rule]]` output moves the window before
        // its first configure; a missing/disabled output keeps the active one.
        if !parented && let Some(output) = self.rule_output_for(entity) {
            self.app
                .world_mut()
                .entity_mut(entity)
                .insert(OnOutput(output));
        }
        let area = {
            let world = self.app.world();
            let output = world.get::<OnOutput>(entity)?.0;
            world.get::<WorkArea>(output)?.0
        };
        let viewport = {
            let world = self.app.world();
            let output = world.get::<OnOutput>(entity)?.0;
            world
                .get::<CanvasViewport>(output)
                .copied()
                .unwrap_or_default()
        };
        let size = if parented {
            Size::new(0.0, 0.0)
        } else {
            let rule = self.rule_size_for(entity, area);
            rule.unwrap_or_else(|| {
                Size::new(
                    (area.width * 0.72).clamp(320.0, (area.width - 48.0).max(320.0)),
                    (area.height * 0.62).clamp(240.0, (area.height - 48.0).max(240.0)),
                )
            })
        };
        let decoration = {
            let world = self.app.world();
            if parented {
                let wants = world
                    .get::<WantsDecoration>(entity)
                    .copied()
                    .unwrap_or_default();
                crate::policy::decoration_for(wants)
            } else {
                crate::policy::effective_decoration(world, entity)
            }
        };
        let title_height = if decoration != Decoration::Server {
            0.0
        } else {
            self.title_bar_height(entity)
        };
        let bounds = Size::new(area.width.max(1.0), area.height.max(1.0));
        let at = Point::new(
            area.x + (area.width - size.width) * 0.5,
            area.y + (area.height - size.height) * 0.5,
        );
        let canvas = Point::new(viewport.x + at.x, viewport.y + at.y);
        let states = TargetStates {
            activated: true,
            ..TargetStates::default()
        };
        let rect = crate::geometry::Rect::from_size(size, at);
        let client_size = if parented {
            Size::new(0.0, 0.0)
        } else {
            Size::new(size.width.max(1.0), (size.height - title_height).max(1.0))
        };
        {
            let mut entity_mut = self.app.world_mut().entity_mut(entity);
            entity_mut.insert((
                states,
                TargetRect(rect),
                decoration,
                LastConfigured {
                    size: client_size,
                    states,
                    decoration,
                    bounds,
                },
            ));
            if !parented {
                entity_mut.insert((
                    CanvasRect(crate::geometry::Rect::from_size(size, canvas)),
                    LayoutRect(rect),
                    crate::policy::WindowModePending,
                ));
            }
        }
        self.app
            .world_mut()
            .resource_mut::<crate::policy::LayoutRectDirty>()
            .0 = true;
        Some((client_size, bounds, at))
    }

    fn rule_output_for(&self, entity: Entity) -> Option<Entity> {
        let world = self.app.world();
        let config = world.get_resource::<crate::ShellConfig>()?;
        crate::policy::rule_output(world, entity, &config.0)
    }

    /// Title-bar height for a window's output (06 §2, 05 §6): touchscreens
    /// get the touch density, everything else the configured one.
    fn title_bar_height(&self, entity: Entity) -> f64 {
        let world = self.app.world();
        let output = world.get::<OnOutput>(entity).map(|on| on.0);
        let touchscreen = output.is_some_and(|output| {
            world
                .get_resource::<crate::components::InputDevices>()
                .is_some_and(|devices| {
                    devices
                        .touchscreens
                        .values()
                        .any(|mapped| *mapped == output)
                })
        });
        let density = world
            .get_resource::<crate::ShellConfig>()
            .map(|config| crate::ui::Density::resolve(&config.0, touchscreen, false))
            .unwrap_or(crate::ui::Density::Compact);
        crate::ui::UiMetrics::of(density).title_bar_height as f64
    }

    fn rule_size_for(&self, entity: Entity, area: crate::geometry::Rect) -> Option<Size> {
        let world = self.app.world();
        let config = world.get_resource::<crate::ShellConfig>()?;
        let [width, height] =
            crate::policy::resolve_window_policy_for(world, entity, &config.0).size?;
        Some(Size::new(
            width.clamp(1.0, area.width.max(1.0)),
            height.clamp(1.0, area.height.max(1.0)),
        ))
    }

    pub fn touch_owner(&self, output: Entity, point: Point, pressed: usize) -> TouchOwner {
        let world = self.app.world();
        let Some(mode) = world.get::<OutputMode>(output) else {
            return TouchOwner::Client;
        };
        let whole_screen_touchpad = world
            .get_resource::<InputDevices>()
            .is_some_and(|devices| devices.touch_mode == TouchMode::Touchpad);
        let pressed = pressed.saturating_sub(
            world
                .get_resource::<crate::osk::Osk>()
                .map(|osk| {
                    osk.touches
                        .values()
                        .filter(|touch| touch.output == output)
                        .count()
                })
                .unwrap_or(0)
                + world
                    .get_resource::<crate::virtual_pad::VirtualPad>()
                    .map(|pad| pad.active_touch_count(output))
                    .unwrap_or(0),
        );
        let display = mode.logical_size();
        if point.x < 0.0 || point.y < 0.0 || point.x >= display.width || point.y >= display.height {
            return TouchOwner::Client;
        }
        if touch_is_locked(world) {
            if let Some(entity) = touch_on_power_dialog(world, output, point, false) {
                return entity;
            }
            if touch_on_osk(world, display, point) {
                return TouchOwner::Osk;
            }
            return TouchOwner::LockSurface;
        }
        if let Some(entity) = touch_on_power_dialog(world, output, point, true) {
            return entity;
        }
        if touch_on_virtual_pad(world, output, display, point) {
            return TouchOwner::VirtualPad;
        }
        if whole_screen_touchpad {
            if touch_on_layer(world, output, point, LayerLevel::Overlay) {
                return TouchOwner::Client;
            }
            if touch_on_osk(world, display, point) {
                return TouchOwner::Osk;
            }
            return TouchOwner::Stage;
        }
        if touch_is_shell_busy(world, output) {
            return TouchOwner::Gesture;
        }
        if touch_in_shell_zone(world, display, point) {
            return TouchOwner::Gesture;
        }
        if touch_on_layer(world, output, point, LayerLevel::Overlay) {
            return TouchOwner::Client;
        }
        if touch_on_osk(world, display, point) {
            return TouchOwner::Osk;
        }
        if pressed >= 2 {
            return TouchOwner::TakeOver;
        }
        match touch_on_popup(world, output, point) {
            Some(TouchOwner::Dismiss(entity))
                if world
                    .get::<crate::ui::UiSurface>(entity)
                    .is_some_and(|surface| surface.opened_by == crate::ui::InputKind::Pointer)
                    && touch_on_stage_content(world, output, point).is_none() =>
            {
                TouchOwner::Stage
            }
            Some(owner) => owner,
            None => touch_on_stage_content(world, output, point).unwrap_or(TouchOwner::Stage),
        }
    }

    /// Mapped windows on one output in paint order: roots first by
    /// `(Stacking, Entity)`, then each root's subtree by the same key at
    /// every depth. `ParentWindow` is the only hierarchy fact; children on
    /// another output or still `Unmapped` are omitted, and cycles are cut.
    pub fn visible_window_order(&self, output: Entity) -> Vec<Entity> {
        let world = self.app.world();
        if let Some(entry) = world
            .get_resource::<crate::window_tree::VisibleWindowOrderCache>()
            .and_then(|cache| cache.order(output))
        {
            return entry.ordered.clone();
        }
        let Some(stage) = world.get::<OutputStage>(output) else {
            return Vec::new();
        };
        let roots = stage_root_windows(world, output, &stage.0.mode);
        let tree = WindowTree::build(world, output);
        tree.ordered(&roots)
    }

    pub fn pointer_owner(&self, output: Entity, point: Point) -> TouchOwner {
        let world = self.app.world();
        let Some(mode) = world.get::<OutputMode>(output) else {
            return TouchOwner::Client;
        };
        let display = mode.logical_size();
        if point.x < 0.0 || point.y < 0.0 || point.x >= display.width || point.y >= display.height {
            return TouchOwner::Client;
        }
        if touch_is_locked(world) {
            if let Some(entity) = touch_on_power_dialog(world, output, point, false) {
                return entity;
            }
            if touch_on_osk(world, display, point) {
                return TouchOwner::Osk;
            }
            return TouchOwner::LockSurface;
        }
        if let Some(entity) = touch_on_power_dialog(world, output, point, true) {
            return entity;
        }
        if touch_on_layer(world, output, point, LayerLevel::Overlay) {
            return TouchOwner::Client;
        }
        if touch_on_osk(world, display, point) {
            return TouchOwner::Osk;
        }
        if let Some(entity) = touch_on_popup(world, output, point) {
            return entity;
        }
        touch_on_stage_content(world, output, point).unwrap_or(TouchOwner::Stage)
    }

    pub fn key_owner(&self, keysym: u32, mods: KeyModifiers) -> KeyOwner {
        let world = self.app.world();
        if touch_is_locked(world) {
            return KeyOwner::LockSurface;
        }
        let switcher = world
            .get_resource::<crate::switcher::Switcher>()
            .is_some_and(|switcher| switcher.active);
        if switcher && switcher_owns(keysym, mods) {
            return KeyOwner::Switcher;
        }
        // 05 §5: only intercept Alt/Super+Tab when `[bindings]` still maps a
        // `switcher` action there; `"none"` unbinds it like any other key.
        if keysym == 0xff09
            && (mods.alt || mods.logo)
            && world
                .get_resource::<crate::ShellConfig>()
                .is_some_and(|config| switcher_tab_binding(&config.0, mods))
        {
            return KeyOwner::Switcher;
        }
        if world
            .get_resource::<crate::focus::KeyboardFocus>()
            .is_some_and(|focus| focus.0 == crate::focus::FocusTarget::Internal)
            && let Some(entity) = active_internal_ui_surface(world)
        {
            return KeyOwner::Ui(entity);
        }
        KeyOwner::Client
    }

    pub fn popup_constraint(&self, entity: Entity) -> Rect {
        let world = self.app.world();
        world
            .get::<OnOutput>(entity)
            .and_then(|output| world.get::<WorkArea>(output.0))
            .map(|area| area.0)
            .unwrap_or(Rect::new(0.0, 0.0, 800.0, 600.0))
    }
}

fn touch_is_locked(world: &World) -> bool {
    world
        .get_resource::<crate::system::SessionLock>()
        .is_some_and(|lock| lock.state != crate::system::LockState::Unlocked)
}

fn active_internal_ui_surface(world: &World) -> Option<Entity> {
    let active = world
        .get_resource::<crate::components::ActiveOutput>()
        .and_then(|active| active.0);
    world
        .try_query::<(Entity, &crate::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .filter(|(_, surface)| active.is_none_or(|output| surface.output == output))
                .filter(|(_, surface)| internal_ui_visible(world, surface.kind, surface.output))
                .map(|(entity, surface)| (surface_layer(surface.kind), entity))
                .max()
                .map(|(_, entity)| entity)
        })
}

fn internal_ui_visible(world: &World, kind: crate::ui::SurfaceKind, output: Entity) -> bool {
    use crate::ui::SurfaceKind;
    match kind {
        SurfaceKind::Menu(kind) => world
            .get_resource::<crate::ui::TopBarMenu>()
            .is_some_and(|menu| menu.open == Some(kind)),
        SurfaceKind::PowerDialog => world
            .get_resource::<crate::ui::PowerMenu>()
            .is_some_and(|menu| menu.open),
        SurfaceKind::Switcher => world
            .get_resource::<crate::switcher::Switcher>()
            .is_some_and(|switcher| switcher.visible),
        SurfaceKind::Launchpad => world
            .get_resource::<crate::apps::Launchpad>()
            .is_some_and(|launchpad| launchpad.open),
        SurfaceKind::NotificationCenter => world
            .get_resource::<crate::system::NotificationPanel>()
            .is_some_and(|panel| panel.open),
        SurfaceKind::ControlCenter => world
            .get_resource::<crate::ControlCenter>()
            .is_some_and(|panel| panel.open),
        SurfaceKind::Osd => world
            .get_resource::<crate::ui::Osd>()
            .is_some_and(|osd| osd.visible),
        SurfaceKind::WindowList => {
            stage_is_overview(world, output)
                || world
                    .get_resource::<crate::components::WindowListState>()
                    .is_some_and(|list| list.open)
        }
        SurfaceKind::Banner => world
            .get_resource::<crate::system::NotificationBanner>()
            .is_some_and(|banner| banner.visible),
        SurfaceKind::TopBar | SurfaceKind::TitleBar(_) | SurfaceKind::Osk => false,
    }
}

fn ui_surface_on_output(
    world: &World,
    output: Entity,
    kind: crate::ui::SurfaceKind,
) -> Option<Entity> {
    ui_surface_with_output(world, kind, Some(output))
}

fn ui_surface_with_output(
    world: &World,
    kind: crate::ui::SurfaceKind,
    output: Option<Entity>,
) -> Option<Entity> {
    world
        .try_query::<(Entity, &crate::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .find(|(_, surface)| {
                    surface.kind == kind && output.is_none_or(|output| surface.output == output)
                })
                .map(|(entity, _)| entity)
        })
}

fn touch_is_shell_busy(world: &World, output: Entity) -> bool {
    world
        .get::<crate::policy::OutputGesture>(output)
        .is_some_and(crate::policy::OutputGesture::is_busy)
        || world
            .get_resource::<crate::policy::PointerGestures>()
            .is_some_and(|gestures| {
                gestures
                    .window_drag
                    .is_some_and(|drag| drag.output == output)
                    || gestures.divider.is_some_and(|drag| drag.output == output)
            })
}

fn touch_in_shell_zone(world: &World, display: Size, point: Point) -> bool {
    let Some(config) = world.get_resource::<crate::ShellConfig>() else {
        return false;
    };
    let gestures = &config.0.gestures;
    point.y < gestures.top_edge as f64
        || point.y >= display.height - gestures.bottom_edge as f64
        || point.x >= display.width - gestures.right_edge as f64
}

fn touch_on_osk(world: &World, display: Size, point: Point) -> bool {
    world
        .get_resource::<crate::osk::Osk>()
        .filter(|osk| osk.visible)
        .is_some_and(|osk| {
            let screen = Rect::new(0.0, 0.0, display.width, display.height);
            crate::osk::keyboard_rect(screen, osk).contains(point)
        })
}

fn touch_on_virtual_pad(world: &World, output: Entity, display: Size, point: Point) -> bool {
    let Some(pad) = world.get_resource::<crate::virtual_pad::VirtualPad>() else {
        return false;
    };
    let locked = touch_is_locked(world);
    let power_off = world
        .get_resource::<crate::system::Power>()
        .is_some_and(|power| {
            matches!(
                power.state,
                crate::system::PowerState::Off | crate::system::PowerState::Suspending
            )
        });
    let osk_visible = world
        .get_resource::<crate::osk::Osk>()
        .is_some_and(|osk| osk.visible);
    if !pad.is_active(locked, power_off, osk_visible) {
        return false;
    }
    if matches!(
        touch_on_popup(world, output, point),
        Some(TouchOwner::Ui(_))
    ) {
        return false;
    }
    let touchscreen = world.get_resource::<InputDevices>().is_some_and(|devices| {
        devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output)
    });
    let bar_h = world
        .get_resource::<crate::ShellConfig>()
        .map(|config| {
            f64::from(crate::ui::Density::resolve(&config.0, touchscreen, false).bar_height())
        })
        .unwrap_or(36.0);
    pad.hit(display, bar_h, point).is_some()
}

fn touch_on_ui_surface(world: &World, output: Entity, point: Point) -> Option<Entity> {
    use crate::ui::SurfaceKind;
    let present = |entity: Entity| {
        let Some(surface) = world.get::<crate::ui::UiSurface>(entity) else {
            return false;
        };
        crate::ui::UiSurface::composited_rect(
            surface.rect,
            crate::ui::UiComposite::of(world, entity),
        )
        .contains(point)
    };
    world
        .try_query::<(Entity, &crate::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .filter(|(entity, surface)| surface.output == output && present(*entity))
                .filter(|(_, surface)| match surface.kind {
                    SurfaceKind::TitleBar(_) | SurfaceKind::Osk => false,
                    kind @ (SurfaceKind::ControlCenter
                    | SurfaceKind::NotificationCenter
                    | SurfaceKind::Launchpad
                    | SurfaceKind::WindowList
                    | SurfaceKind::Menu(_)) => internal_ui_visible(world, kind, output),
                    _ => true,
                })
                .map(|(entity, surface)| (surface_layer(surface.kind), entity))
                .max()
                .map(|(_, entity)| entity)
        })
}

fn touch_on_window_list(world: &World, output: Entity, point: Point) -> Option<TouchOwner> {
    if !internal_ui_visible(world, crate::ui::SurfaceKind::WindowList, output) {
        return None;
    }
    let entity = ui_surface_on_output(world, output, crate::ui::SurfaceKind::WindowList)?;
    let surface = world.get::<crate::ui::UiSurface>(entity)?;
    (surface.output == output
        && crate::ui::UiSurface::composited_rect(
            surface.rect,
            crate::ui::UiComposite::of(world, entity),
        )
        .contains(point))
    .then_some(TouchOwner::Ui(entity))
}

fn touch_on_power_dialog(
    world: &World,
    output: Entity,
    point: Point,
    dismiss_outside: bool,
) -> Option<TouchOwner> {
    let menu = world.get_resource::<crate::ui::PowerMenu>()?;
    if !menu.open {
        return None;
    }
    let entity = ui_surface_on_output(world, output, crate::ui::SurfaceKind::PowerDialog)?;
    let surface = world.get::<crate::ui::UiSurface>(entity)?;
    if surface.output != output {
        return None;
    }
    let mode = world.get::<OutputMode>(output)?;
    let panel = crate::ui::power_dialog_panel(mode.logical_size(), menu.confirm.is_some());
    if panel.contains(point) {
        Some(TouchOwner::Ui(entity))
    } else {
        dismiss_outside.then_some(TouchOwner::Dismiss(entity))
    }
}

fn touch_on_popup(world: &World, output: Entity, point: Point) -> Option<TouchOwner> {
    let mut candidates: Vec<(u32, Entity)> = Vec::new();
    if let Some(kind) = world
        .get_resource::<crate::ui::TopBarMenu>()
        .and_then(|menu| menu.open)
        && let Some(entity) =
            ui_surface_on_output(world, output, crate::ui::SurfaceKind::Menu(kind))
    {
        candidates.push((3, entity));
    }
    if internal_ui_visible(world, crate::ui::SurfaceKind::ControlCenter, output)
        && let Some(entity) =
            ui_surface_on_output(world, output, crate::ui::SurfaceKind::ControlCenter)
    {
        candidates.push((2, entity));
    }
    if internal_ui_visible(world, crate::ui::SurfaceKind::NotificationCenter, output)
        && let Some(entity) =
            ui_surface_on_output(world, output, crate::ui::SurfaceKind::NotificationCenter)
    {
        candidates.push((2, entity));
    }
    if world
        .get_resource::<crate::switcher::Switcher>()
        .is_some_and(|switcher| switcher.visible)
        && let Some(entity) = ui_surface_on_output(world, output, crate::ui::SurfaceKind::Switcher)
    {
        candidates.push((4, entity));
    }
    candidates.sort_by_key(|(layer, entity)| (*layer, *entity));
    let (_, entity) = candidates.pop()?;
    let present = world
        .get::<crate::ui::UiSurface>(entity)
        .is_some_and(|surface| {
            surface.output == output
                && crate::ui::UiSurface::composited_rect(
                    surface.rect,
                    crate::ui::UiComposite::of(world, entity),
                )
                .contains(point)
        });
    if present {
        Some(TouchOwner::Ui(entity))
    } else {
        Some(TouchOwner::Dismiss(entity))
    }
}

fn touch_on_stage_content(world: &World, output: Entity, point: Point) -> Option<TouchOwner> {
    if let Some(owner) = touch_on_launchpad(world, output, point) {
        return Some(owner);
    }
    if let Some(entity) = touch_on_top_band(world, output, point) {
        return Some(TouchOwner::Ui(entity));
    }
    if let Some(owner) = touch_on_window_list(world, output, point) {
        return Some(owner);
    }
    if touch_on_layer(world, output, point, LayerLevel::Top) {
        return Some(TouchOwner::Client);
    }
    if stage_is_overview(world, output) {
        return Some(TouchOwner::Stage);
    }
    if let Some(entity) = touch_on_ui_surface(world, output, point) {
        return Some(TouchOwner::Ui(entity));
    }
    if touch_on_divider(world, output, point) {
        return Some(TouchOwner::Stage);
    }
    if let Some(owner) = touch_on_window(world, output, point) {
        return Some(owner);
    }
    (touch_on_layer(world, output, point, LayerLevel::Bottom)
        || touch_on_layer(world, output, point, LayerLevel::Background))
    .then_some(TouchOwner::Client)
}

fn touch_on_launchpad(world: &World, output: Entity, point: Point) -> Option<TouchOwner> {
    if !internal_ui_visible(world, crate::ui::SurfaceKind::Launchpad, output) {
        return None;
    }
    let entity = ui_surface_on_output(world, output, crate::ui::SurfaceKind::Launchpad)?;
    let surface = world.get::<crate::ui::UiSurface>(entity)?;
    (surface.output == output
        && crate::ui::UiSurface::composited_rect(
            surface.rect,
            crate::ui::UiComposite::of(world, entity),
        )
        .contains(point))
    .then_some(TouchOwner::Ui(entity))
}

fn stage_is_overview(world: &World, output: Entity) -> bool {
    world
        .get::<crate::components::OutputStage>(output)
        .is_some_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview)
}

fn touch_on_layer(world: &World, output: Entity, point: Point, level: LayerLevel) -> bool {
    world
        .try_query::<(Entity, &LayerInfo, &OnOutput, &LayoutRect)>()
        .is_some_and(|mut query| {
            query.iter(world).any(|(_, info, on, rect)| {
                info.level == level && on.0 == output && rect.0.contains(point)
            })
        })
}

fn touch_on_top_band(world: &World, output: Entity, point: Point) -> Option<Entity> {
    world
        .try_query::<(Entity, &crate::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .filter(|(_, surface)| {
                    surface.output == output
                        && matches!(
                            surface.kind,
                            crate::ui::SurfaceKind::TopBar | crate::ui::SurfaceKind::Banner
                        )
                })
                .filter(|(entity, surface)| {
                    crate::ui::UiSurface::composited_rect(
                        surface.rect,
                        crate::ui::UiComposite::of(world, *entity),
                    )
                    .contains(point)
                })
                .map(|(entity, _)| entity)
                .max()
        })
}

fn title_bar_owner(
    entity: Entity,
    rect: Rect,
    density: crate::ui::Density,
    point: Point,
) -> TouchOwner {
    let local_x = point.x - rect.x;
    let local_y = point.y - rect.y;
    let buttons = crate::ui::title_bar_button_rects(rect.width as f32, rect.height as f32, density);
    let local = Point::new(local_x, local_y);
    if buttons.close_hit.contains(local) || buttons.maximize_hit.contains(local) {
        TouchOwner::Ui(entity)
    } else {
        TouchOwner::Stage
    }
}

fn surface_layer(kind: crate::ui::SurfaceKind) -> u32 {
    use crate::ui::SurfaceKind;
    match kind {
        SurfaceKind::Menu(_) => 3,
        SurfaceKind::ControlCenter
        | SurfaceKind::NotificationCenter
        | SurfaceKind::Launchpad
        | SurfaceKind::WindowList => 2,
        SurfaceKind::Switcher | SurfaceKind::Osd => 4,
        SurfaceKind::Banner => 5,
        SurfaceKind::PowerDialog => 6,
        SurfaceKind::TitleBar(_) => 0,
        SurfaceKind::Osk => 7,
        SurfaceKind::TopBar => 1,
    }
}

fn touch_on_window(world: &World, output: Entity, point: Point) -> Option<TouchOwner> {
    let stage = world.get::<OutputStage>(output)?;
    let windows = world
        .get_resource::<crate::window_tree::VisibleWindowOrderCache>()
        .and_then(|cache| cache.order(output))
        .map(|entry| entry.ordered.clone())
        .unwrap_or_else(|| {
            let roots = stage_root_windows(world, output, &stage.0.mode);
            WindowTree::build(world, output).ordered(&roots)
        });
    let title_bars: Vec<(Entity, Rect, Entity)> = world
        .try_query::<(Entity, &crate::ui::UiSurface)>()
        .map(|mut query| {
            query
                .iter(world)
                .filter_map(|(entity, surface)| {
                    let crate::ui::SurfaceKind::TitleBar(window) = surface.kind else {
                        return None;
                    };
                    (surface.output == output).then_some((entity, surface.rect, window))
                })
                .collect()
        })
        .unwrap_or_default();
    for entity in windows.into_iter().rev() {
        let Some(rect) = world.get::<LayoutRect>(entity).map(|rect| rect.0) else {
            continue;
        };
        if let Some((bar, bar_rect, _)) = title_bars
            .iter()
            .find(|(_, bar_rect, window)| *window == entity && bar_rect.contains(point))
        {
            let density = world
                .get::<crate::ui::UiSurface>(*bar)
                .map(|surface| surface.density)
                .unwrap_or(crate::ui::Density::Compact);
            return Some(title_bar_owner(*bar, *bar_rect, density, point));
        }
        if rect.contains(point) {
            return Some(TouchOwner::Client);
        }
    }
    None
}

fn touch_on_divider(world: &World, output: Entity, point: Point) -> bool {
    let Some(stage) = world.get::<OutputStage>(output) else {
        return false;
    };
    let crate::stage::StageMode::Split { ratio, .. } = &stage.0.mode else {
        return false;
    };
    let Some(area) = world.get::<WorkArea>(output) else {
        return false;
    };
    let vertical = area.0.height > area.0.width;
    crate::stage::divider_hit(area.0, *ratio, vertical, point)
}

fn stage_root_windows(
    world: &World,
    output: Entity,
    mode: &crate::stage::StageMode,
) -> Vec<Entity> {
    match mode {
        crate::stage::StageMode::Canvas => {
            let mut roots = world
                .try_query::<(Entity, &OnOutput, Option<&Stacking>)>()
                .map(|mut query| {
                    query
                        .iter(world)
                        .filter(|(entity, on, _)| {
                            on.0 == output
                                && world.get::<crate::components::Window>(*entity).is_some()
                                && world.get::<ParentWindow>(*entity).is_none()
                                && world.get::<Unmapped>(*entity).is_none()
                                && world.get::<LayoutRect>(*entity).is_some()
                        })
                        .map(|(entity, _, stacking)| {
                            (entity, stacking.map_or(0, |stacking| stacking.0))
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            roots.sort_by_key(|(entity, stacking)| (*stacking, *entity));
            roots.into_iter().map(|(entity, _)| entity).collect()
        }
        crate::stage::StageMode::Single(window) => vec![*window],
        crate::stage::StageMode::Split { first, second, .. } => vec![*first, *second],
        crate::stage::StageMode::Overview { .. } => Vec::new(),
    }
}

use crate::window_tree::WindowTree;

impl Shell {
    /// The window whose application the top bar and window menu describe.
    /// Canvas uses the highest root stack; Single uses its window; Split uses
    /// the focused side; Overview has no foreground window.
    pub fn front_window(&self, output: Entity) -> Option<Entity> {
        let world = self.app.world();
        let stage = world.get::<OutputStage>(output)?;
        match &stage.0.mode {
            crate::stage::StageMode::Canvas => stage_root_windows(world, output, &stage.0.mode)
                .into_iter()
                .filter(|window| {
                    world
                        .get::<TargetStates>(*window)
                        .is_some_and(|states| states.activated)
                })
                .last(),
            crate::stage::StageMode::Single(_) | crate::stage::StageMode::Split { .. } => {
                stage.0.mode.focused()
            }
            crate::stage::StageMode::Overview { .. } => None,
        }
    }

    /// Root windows of one application on one output, in visible order.
    pub fn windows_for_app(&self, output: Entity, app_id: &str) -> Vec<Entity> {
        let world = self.app.world();
        let stage = world.get::<OutputStage>(output);
        let roots = match stage.map(|stage| &stage.0.mode) {
            Some(crate::stage::StageMode::Single(window)) => vec![*window],
            Some(crate::stage::StageMode::Split { first, second, .. }) => {
                vec![*first, *second]
            }
            Some(crate::stage::StageMode::Overview { .. }) => Vec::new(),
            _ => stage_root_windows(world, output, &crate::stage::StageMode::Canvas),
        };
        roots
            .into_iter()
            .filter(|window| {
                world
                    .get::<AppInfo>(*window)
                    .is_some_and(|info| info.app_id == app_id)
                    && world.get::<Unmapped>(*window).is_none()
                    && world.get::<ParentWindow>(*window).is_none()
            })
            .collect()
    }
}

fn window_descendants(world: &World, output: Entity, roots: &[Entity]) -> Vec<Entity> {
    WindowTree::build(world, output).descendants(roots)
}

/// 06 §10: pick the output windows move to when `removing` is disabled.
/// Outputs that the current config also disables must not be chosen, otherwise
/// disabling two outputs in one reload could send windows to a dead screen.
fn migration_target(world: &World, removing: Entity) -> Option<Entity> {
    let config = world.get_resource::<crate::ShellConfig>()?.0.clone();
    world
        .try_query::<(Entity, &OutputInfo)>()
        .and_then(|mut query| {
            let survivors: Vec<(Entity, OutputInfo)> = query
                .iter(world)
                .filter(|(candidate, _)| *candidate != removing)
                .map(|(entity, info)| (entity, info.clone()))
                .collect();
            survivors
                .iter()
                .find(|(_, info)| {
                    config
                        .output
                        .settings_for(&info.name, info.internal)
                        .enabled
                })
                .or_else(|| survivors.first())
                .map(|(entity, _)| *entity)
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchOwner {
    Client,
    LockSurface,
    Ui(Entity),
    Dismiss(Entity),
    Osk,
    VirtualPad,
    Gesture,
    Stage,
    TakeOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub logo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOwner {
    Client,
    LockSurface,
    Switcher,
    Ui(Entity),
}

fn switcher_owns(keysym: u32, mods: KeyModifiers) -> bool {
    const KEY_ESCAPE: u32 = 0xff1b;
    const KEY_TAB: u32 = 0xff09;
    const KEY_ALT_L: u32 = 0xffe9;
    const KEY_ALT_R: u32 = 0xffea;
    const KEY_SUPER_L: u32 = 0xffeb;
    const KEY_SUPER_R: u32 = 0xffec;
    keysym == KEY_TAB
        || keysym == KEY_ESCAPE
        || ((keysym == KEY_ALT_L || keysym == KEY_ALT_R) && !mods.alt)
        || ((keysym == KEY_SUPER_L || keysym == KEY_SUPER_R) && !mods.logo)
}

/// 05 §5: `Alt+Tab`/`Super+Tab` only start the switcher while `[bindings]`
/// maps one of them to `switcher`.
fn switcher_tab_binding(config: &nekoland_config::Config, mods: KeyModifiers) -> bool {
    let key = if mods.alt {
        "Alt+Tab"
    } else if mods.logo {
        "Super+Tab"
    } else {
        return false;
    };
    matches!(
        config.bindings.get(key),
        Some(nekoland_config::BindingAction::Builtin(
            nekoland_config::BuiltinBinding::Switcher
        ))
    )
}

#[cfg(test)]
mod tests {
    use crate::ui::{InputKind, UiAction};
    const WRITE_API: &[&str] = &[
        "despawn",
        "initial_configure",
        "mark_configured",
        "osk_highlight_alternate",
        "send",
        "set_ui_rect",
        "spawn_layer",
        "spawn_output",
        "spawn_window",
        "sync_layer",
        "sync_output",
        "sync_window",
        "update",
    ];

    #[test]
    fn shell_write_api_matches_the_whitelist() {
        let source = include_str!("shell.rs");
        let mut found = Vec::new();
        let lines: Vec<&str> = source.lines().collect();
        let start = lines
            .iter()
            .position(|line| line.trim_start().starts_with("impl Shell {"))
            .expect("impl Shell");
        let end = lines[start + 1..]
            .iter()
            .position(|line| *line == "}")
            .map(|offset| start + 1 + offset)
            .expect("end of impl Shell");
        for (index, line) in lines.iter().enumerate().take(end).skip(start) {
            let Some(rest) = line.trim_start().strip_prefix("pub fn ") else {
                continue;
            };
            let Some(name) = rest.split(['(', '<']).next() else {
                continue;
            };
            let mut signature = String::new();
            let mut cursor = index;
            while cursor < lines.len() {
                signature.push_str(lines[cursor]);
                signature.push(' ');
                let stopped = lines[cursor].contains('{');
                cursor += 1;
                if stopped {
                    break;
                }
            }
            if signature.contains("&mut self") {
                found.push(name.trim().to_owned());
            }
        }
        found.sort();
        let mut whitelist: Vec<String> = WRITE_API.iter().map(|name| (*name).to_owned()).collect();
        whitelist.sort();
        assert_eq!(
            found, whitelist,
            "Shell write API changed; update spec 02 §6 before changing the whitelist"
        );
    }

    fn source_texts(root: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(root).expect("read source directory") {
            let path = entry.expect("source entry").path();
            if path.is_dir() {
                source_texts(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(std::fs::read_to_string(path).expect("read source file"));
            }
        }
    }

    #[test]
    fn shell_update_is_the_only_scheduler_entry() {
        let mut sources = Vec::new();
        source_texts(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut sources,
        );
        let needle = ["self.app", ".update()"].concat();
        let count: usize = sources
            .iter()
            .map(|source| source.matches(&needle).count())
            .sum();
        assert_eq!(
            count, 1,
            "nekoland-shell must run the ECS scheduler only from Shell::update"
        );
    }

    #[test]
    fn shell_production_code_has_no_file_io() {
        let mut sources = Vec::new();
        source_texts(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut sources,
        );
        let needles = [["std::fs", "::"].concat()];
        let hits: usize = sources
            .iter()
            .map(|source| {
                let production = source.split("#[cfg(test)]").next().unwrap_or(source);
                production
                    .lines()
                    .filter(|line| {
                        needles.iter().any(|needle| line.contains(needle))
                            && !line.trim_start().starts_with("//")
                    })
                    .count()
            })
            .sum();
        assert_eq!(
            hits, 0,
            "shell production code must not read or write files"
        );
    }

    use super::*;
    use crate::ops::TimerKey;

    fn shell() -> Shell {
        Shell::new(
            nekoland_config::Config::default(),
            crate::osk::OskState::default(),
            Vec::new(),
            crate::time::ClockMode::Manual,
        )
    }

    #[test]
    fn shell_keeps_the_requested_clock_mode() {
        let shell = Shell::new(
            nekoland_config::Config::default(),
            crate::osk::OskState::default(),
            Vec::new(),
            crate::time::ClockMode::Real,
        );
        assert_eq!(
            shell.world().resource::<FrameClock>().mode,
            crate::time::ClockMode::Real
        );
    }

    fn output_shell() -> (Shell, Entity) {
        shell_with_output_mode(Size::new(800.0, 600.0), Rect::new(0.0, 0.0, 800.0, 600.0))
    }

    fn shell_with_config(config: nekoland_config::Config) -> Shell {
        Shell::new(
            config,
            crate::osk::OskState::default(),
            Vec::new(),
            crate::time::ClockMode::Manual,
        )
    }

    fn spawn_test_output(shell: &mut Shell, name: &str, w: f64, h: f64, internal: bool) -> Entity {
        shell.spawn_output(
            OutputInfo {
                name: name.to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(w, h),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        )
    }

    fn window_info(shell: &mut Shell, output: Entity, app_id: &str, title: &str) -> Entity {
        let window = shell.spawn_window();
        shell.sync_window(
            window,
            Some(output),
            Some(app_id),
            Some(title),
            None,
            None,
            None,
            ParentChange::Keep,
            None,
            false,
        );
        window
    }

    #[test]
    fn initial_configure_applies_rule_size_mode_output_and_decoration() {
        let config = nekoland_config::Config {
            window: nekoland_config::WindowConfig {
                decoration: nekoland_config::DecorationPolicy::Client,
                ..nekoland_config::WindowConfig::default()
            },
            window_rule: vec![
                nekoland_config::WindowRule {
                    app_id: Some("neko.rule".to_owned()),
                    size: Some([500.0, 300.0]),
                    output: Some("second".to_owned()),
                    mode: Some(nekoland_config::WindowRuleMode::Maximized),
                    corner_radius: Some(20),
                    ..nekoland_config::WindowRule::default()
                },
                nekoland_config::WindowRule {
                    app_id: Some("neko.dialog".to_owned()),
                    size: Some([100.0, 100.0]),
                    mode: Some(nekoland_config::WindowRuleMode::Fullscreen),
                    ..nekoland_config::WindowRule::default()
                },
            ],
            ..nekoland_config::Config::default()
        };
        let mut shell = shell_with_config(config);
        let first = spawn_test_output(&mut shell, "first", 800.0, 600.0, true);
        let second = spawn_test_output(&mut shell, "second", 1024.0, 768.0, false);
        let window = window_info(&mut shell, first, "neko.rule", "Rule");
        shell.initial_configure(window).expect("initial configure");
        let target = shell.world().get::<TargetRect>(window).unwrap().0;
        assert_eq!(shell.world().get::<OnOutput>(window).unwrap().0, second);
        assert_eq!((target.width, target.height), (500.0, 300.0));
        assert_eq!(
            shell.world().get::<Decoration>(window).copied(),
            Some(Decoration::Client)
        );
        assert_eq!(
            shell
                .world()
                .get::<crate::policy::WindowModePending>(window)
                .copied(),
            Some(crate::policy::WindowModePending)
        );
        // 06 §2: the bin puts the rule mode into the *first* configure, so
        // the shell must expose it before the window maps.
        assert_eq!(
            shell.initial_rule_mode(window),
            Some(crate::policy::WindowRuleMode::Maximized)
        );
        // The rule's output wins, so the window lays out on the second output.
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::ClientMsg::Mapped(window));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .get::<TargetStates>(window)
                .is_some_and(|states| states.maximized),
            "mapping a maximized rule must enter Single"
        );
        assert!(
            shell
                .world()
                .get::<crate::policy::WindowModePending>(window)
                .is_none(),
            "the pending mode is consumed once"
        );
    }

    #[test]
    fn a_second_rule_maximized_window_takes_the_single_screen() {
        let config = nekoland_config::Config {
            window_rule: vec![nekoland_config::WindowRule {
                app_id: Some("neko.max".to_owned()),
                mode: Some(nekoland_config::WindowRuleMode::Maximized),
                ..nekoland_config::WindowRule::default()
            }],
            ..nekoland_config::Config::default()
        };
        let mut shell = shell_with_config(config);
        let output = spawn_test_output(&mut shell, "first", 800.0, 600.0, true);
        let first = window_info(&mut shell, output, "neko.max", "One");
        shell.initial_configure(first).expect("first configure");
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::ClientMsg::Mapped(first));
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(first)
        );

        // The second maximized window maps while the first still owns
        // `Single`; 06 §2 says it must take the screen, not stay behind.
        let second = window_info(&mut shell, output, "neko.max", "Two");
        shell.initial_configure(second).expect("second configure");
        shell.send(crate::policy::ClientMsg::Mapped(second));
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(second),
            "the second rule-maximized window must become the Single window"
        );
        assert_eq!(
            shell.world().get::<OutputStage>(output).unwrap().0.recents[0],
            crate::stage::RecentItem::Single(second),
            "the new window must be first in the MRU"
        );
    }

    #[test]
    fn a_missing_rule_output_keeps_the_active_output() {
        let config = nekoland_config::Config {
            window_rule: vec![nekoland_config::WindowRule {
                app_id: Some("neko.ghost".to_owned()),
                output: Some("HDMI-A-9".to_owned()),
                ..nekoland_config::WindowRule::default()
            }],
            ..nekoland_config::Config::default()
        };
        let mut shell = shell_with_config(config);
        let output = spawn_test_output(&mut shell, "first", 800.0, 600.0, true);
        let window = window_info(&mut shell, output, "neko.ghost", "Ghost");
        shell.initial_configure(window).expect("initial configure");
        assert_eq!(shell.world().get::<OnOutput>(window).unwrap().0, output);
    }

    #[test]
    fn child_dialogs_ignore_mode_size_and_output_rules() {
        let config = nekoland_config::Config {
            window_rule: vec![nekoland_config::WindowRule {
                app_id: Some("neko.dialog".to_owned()),
                size: Some([100.0, 100.0]),
                mode: Some(nekoland_config::WindowRuleMode::Fullscreen),
                ..nekoland_config::WindowRule::default()
            }],
            ..nekoland_config::Config::default()
        };
        let mut shell = shell_with_config(config);
        let output = spawn_test_output(&mut shell, "first", 800.0, 600.0, true);
        let parent = window_info(&mut shell, output, "neko.dialog", "Parent");
        shell.initial_configure(parent);
        let child = shell.spawn_window();
        shell.sync_window(
            child,
            Some(output),
            Some("neko.dialog"),
            Some("Dialog"),
            None,
            None,
            None,
            ParentChange::Set(parent),
            None,
            false,
        );
        let (width, height, _, _) = shell.initial_configure(child).map_or_else(
            || (f64::NAN, f64::NAN, 0.0, 0.0),
            |(size, _, _)| (size.width, size.height, 0.0, 0.0),
        );
        assert_eq!((width, height), (0.0, 0.0));
        assert!(
            shell
                .world()
                .get::<crate::policy::WindowModePending>(child)
                .is_none(),
            "child dialogs never owe a rule mode"
        );
    }

    #[test]
    fn initial_configure_uses_output_local_targets_with_a_nonzero_viewport() {
        let mut shell = shell();
        let output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        shell.send(crate::policy::StageCmd::PanCanvas {
            output,
            delta: Point::new(37.0, 19.0),
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let window = shell.spawn_window();
        let (_, _, at) = shell.initial_configure(window).expect("initial configure");
        let target = shell.world().get::<TargetRect>(window).unwrap().0;
        let canvas = shell.world().get::<CanvasRect>(window).unwrap().0;
        let layout = shell.world().get::<LayoutRect>(window).unwrap().0;
        let viewport = shell.world().get::<CanvasViewport>(output).unwrap();
        assert_eq!(at, Point::new(target.x, target.y));
        assert_eq!(layout, target);
        assert_eq!(
            canvas,
            crate::geometry::Rect::new(
                target.x + viewport.x,
                target.y + viewport.y,
                target.width,
                target.height
            )
        );
    }

    #[test]
    fn spawn_output_starts_with_the_top_bar_inset() {
        let mut shell = shell();
        let output = shell.spawn_output(
            OutputInfo {
                name: "internal".to_owned(),
                enabled: true,
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let area = shell.world().get::<WorkArea>(output).unwrap().0;
        let density = crate::ui::Density::resolve(
            &shell.world().resource::<crate::ShellConfig>().0,
            true,
            false,
        );
        assert_eq!(area.y, f64::from(density.bar_height()));
        assert_eq!(area.height, 600.0 - f64::from(density.bar_height()));
    }

    #[test]
    fn work_area_recomputes_only_when_its_inputs_change() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let insets = shell.world().get::<WorkArea>(output).unwrap().0;
        assert!(
            shell
                .world()
                .resource::<crate::ops::LayoutStats>()
                .last_work_area_updates
                > 0
        );
        for _ in 0..3 {
            shell.update(&FrameInput::default(), &mut out);
            assert_eq!(
                shell
                    .world()
                    .resource::<crate::ops::LayoutStats>()
                    .last_work_area_updates,
                0,
                "an idle round must not rerun work-area layout"
            );
        }
        shell
            .app
            .world_mut()
            .get_mut::<ExclusiveZones>(output)
            .unwrap()
            .0 = Rect::new(insets.x, insets.y + 8.0, insets.width, insets.height - 8.0);
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::ops::LayoutStats>()
                .last_work_area_updates,
            1,
            "an input change must rerun work-area layout exactly once"
        );
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::SessionLock>()
            .state = crate::system::LockState::Locked;
        shell.send(crate::policy::SystemMsg::Lock(
            crate::policy::LockMsg::Locked,
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::ops::LayoutStats>()
                .last_work_area_updates,
            1,
            "changing the lock input must rerun work-area layout exactly once"
        );
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::ops::LayoutStats>()
                .last_work_area_updates,
            0,
            "the following idle round must not rerun work-area layout"
        );
    }

    fn shell_with_output_mode(size: Size, work_area: Rect) -> (Shell, Entity) {
        let mut shell = shell();
        let output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
                enabled: true,
            },
            OutputMode {
                size_px: size,
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        shell
            .app
            .world_mut()
            .entity_mut(output)
            .insert(WorkArea(work_area));
        (shell, output)
    }

    fn canvas_window(shell: &mut Shell, output: Entity, rect: Rect) -> Entity {
        let window = shell.spawn_window();
        let world = shell.app.world_mut();
        world.entity_mut(window).remove::<Unmapped>().insert((
            OnOutput(output),
            LayoutRect(rect),
            TargetStates::default(),
        ));
        window
    }

    #[test]
    fn touch_owner_row_11_client_window() {
        let (mut shell, output) = output_shell();
        canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 200.0, 200.0));
        assert_eq!(
            shell.touch_owner(output, Point::new(200.0, 200.0), 0),
            TouchOwner::Client
        );
    }

    #[test]
    fn canvas_order_keeps_children_out_of_the_root_layer() {
        let (mut shell, output) = output_shell();
        let back = canvas_window(&mut shell, output, Rect::new(20.0, 20.0, 700.0, 500.0));
        let front = canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        let child = shell.spawn_window();
        shell
            .app
            .world_mut()
            .entity_mut(child)
            .remove::<Unmapped>()
            .insert((
                OnOutput(output),
                ParentWindow(back),
                LayoutRect(Rect::new(150.0, 150.0, 200.0, 160.0)),
                Stacking(2),
            ));
        shell.app.world_mut().get_mut::<Stacking>(back).unwrap().0 = 1;
        shell.app.world_mut().get_mut::<Stacking>(front).unwrap().0 = 3;

        assert_eq!(
            shell.visible_window_order(output),
            vec![back, child, front],
            "canvas roots must exclude children and append each subtree only after its root"
        );
    }

    #[test]
    fn visible_order_walks_a_deep_child_chain_once() {
        let (mut shell, output) = output_shell();
        let mut chain = Vec::new();
        let mut parent = None;
        for _ in 0..100 {
            let window = canvas_window(&mut shell, output, Rect::new(10.0, 10.0, 200.0, 150.0));
            if let Some(parent) = parent {
                shell
                    .app
                    .world_mut()
                    .entity_mut(window)
                    .insert(ParentWindow(parent));
            }
            parent = Some(window);
            chain.push(window);
        }
        let order = shell.visible_window_order(output);
        assert_eq!(order.len(), chain.len());
        assert_eq!(order, chain);
    }

    #[test]
    fn single_and_split_hit_trees_include_descendants() {
        for split in [false, true] {
            let (mut shell, output) = output_shell();
            let first = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 400.0, 400.0));
            let second = canvas_window(&mut shell, output, Rect::new(400.0, 0.0, 400.0, 400.0));
            let child = shell.spawn_window();
            shell
                .app
                .world_mut()
                .entity_mut(child)
                .remove::<Unmapped>()
                .insert((
                    OnOutput(output),
                    ParentWindow(first),
                    LayoutRect(Rect::new(100.0, 100.0, 240.0, 160.0)),
                    Stacking(5),
                ));
            let grandchild = shell.spawn_window();
            shell
                .app
                .world_mut()
                .entity_mut(grandchild)
                .remove::<Unmapped>()
                .insert((
                    OnOutput(output),
                    ParentWindow(child),
                    LayoutRect(Rect::new(140.0, 140.0, 120.0, 90.0)),
                    Stacking(6),
                ));
            {
                let stage = &mut shell
                    .app
                    .world_mut()
                    .get_mut::<OutputStage>(output)
                    .unwrap()
                    .0;
                if split {
                    stage
                        .split(
                            first,
                            second,
                            crate::stage::Ratio::ONE_HALF,
                            Rect::new(0.0, 0.0, 800.0, 600.0),
                            |_| 0.0,
                        )
                        .unwrap();
                } else {
                    stage.activate_single(first);
                }
            }

            let expected = if split {
                vec![first, child, grandchild, second]
            } else {
                vec![first, child, grandchild]
            };
            assert_eq!(
                shell.visible_window_order(output),
                expected,
                "titled roots must carry their child hit/render tree"
            );
            assert_eq!(
                shell.touch_owner(output, Point::new(190.0, 190.0), 0),
                TouchOwner::Client,
                "nested children covering the root must stay hittable"
            );
        }
    }

    #[test]
    fn raising_a_child_keeps_the_root_tree_above_other_roots() {
        let (mut shell, output) = output_shell();
        let parent = canvas_window(&mut shell, output, Rect::new(20.0, 20.0, 700.0, 500.0));
        let child = shell.spawn_window();
        shell
            .app
            .world_mut()
            .entity_mut(child)
            .remove::<Unmapped>()
            .insert((
                OnOutput(output),
                ParentWindow(parent),
                LayoutRect(Rect::new(150.0, 150.0, 200.0, 160.0)),
            ));
        let other = canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 400.0, 300.0));
        shell.app.world_mut().get_mut::<Stacking>(other).unwrap().0 = 9;

        shell.send(crate::policy::ClientMsg::InteractedWith(child));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        assert_eq!(
            shell.visible_window_order(output),
            vec![other, parent, child],
            "raising the parent root must also bring its subtree above later roots"
        );
    }

    #[test]
    fn a_hundred_level_dialog_chain_keeps_root_order_and_tree_shape() {
        let (mut shell, output) = output_shell();
        let parent = canvas_window(&mut shell, output, Rect::new(20.0, 20.0, 700.0, 500.0));
        let mut chain = vec![parent];
        for index in 0..100 {
            let child = shell.spawn_window();
            shell
                .app
                .world_mut()
                .entity_mut(child)
                .remove::<Unmapped>()
                .insert((
                    OnOutput(output),
                    ParentWindow(chain.last().copied().unwrap()),
                    LayoutRect(Rect::new(40.0 + index as f64, 40.0, 300.0, 200.0)),
                ));
            chain.push(child);
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let order = shell.visible_window_order(output);
        assert_eq!(order.first(), Some(&parent));
        assert_eq!(order.len(), chain.len());
        assert_eq!(order, chain);
        let tree = crate::window_tree::WindowTree::build(shell.world(), output);
        let descendants = tree.descendants(&[parent]);
        assert_eq!(descendants.len(), 100);
        assert_eq!(descendants.last(), Some(&chain[100]));
    }

    #[test]
    fn pointer_owner_reads_the_cached_window_order_without_rebuilding_it() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 200.0, 200.0));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let before = shell
            .world()
            .resource::<crate::window_tree::VisibleWindowOrderCache>()
            .rebuilds;
        for _ in 0..100 {
            assert_eq!(
                shell.pointer_owner(output, Point::new(200.0, 200.0)),
                TouchOwner::Client
            );
        }
        let after = shell
            .world()
            .resource::<crate::window_tree::VisibleWindowOrderCache>()
            .rebuilds;
        assert_eq!(
            after, before,
            "pointer_owner must not rebuild WindowTree between updates"
        );
        assert_eq!(
            shell.visible_window_order(output),
            vec![window],
            "cached order must still match the live tree"
        );
    }

    #[test]
    fn cache_rebuilds_when_a_window_unmaps_or_a_parent_changes() {
        let (mut shell, output) = output_shell();
        let parent = canvas_window(&mut shell, output, Rect::new(10.0, 10.0, 700.0, 500.0));
        let child = canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 200.0, 150.0));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.visible_window_order(output),
            vec![child, parent],
            "canvas roots sort by (Stacking, Entity)"
        );
        shell
            .app
            .world_mut()
            .entity_mut(child)
            .insert(ParentWindow(parent));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.visible_window_order(output),
            vec![parent, child],
            "attaching the child under the earlier root keeps the root order"
        );
        shell.app.world_mut().entity_mut(child).insert(Unmapped);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.visible_window_order(output),
            vec![parent],
            "unmapping a child must remove it from the cached order"
        );
    }

    #[test]
    fn touch_owner_row_13_canvas_background() {
        let (shell, output) = output_shell();
        assert_eq!(
            shell.touch_owner(output, Point::new(700.0, 500.0), 0),
            TouchOwner::Stage
        );
    }

    #[test]
    fn touchpad_mode_owns_window_touches_but_keeps_osk_and_pad() {
        let (mut shell, output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<InputDevices>()
            .touch_mode = TouchMode::Touchpad;
        canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 200.0, 200.0));
        assert_eq!(
            shell.touch_owner(output, Point::new(200.0, 200.0), 0),
            TouchOwner::Stage
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(150.0, 101.0), 0),
            TouchOwner::Stage
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(290.0, 101.0), 0),
            TouchOwner::Stage
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 4.0), 0),
            TouchOwner::Stage,
            "the top gesture strip must also be touchpad input in whole-screen mode"
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 590.0), 0),
            TouchOwner::Stage,
            "the bottom gesture strip must also be touchpad input in whole-screen mode"
        );

        let mut osk = shell.app.world_mut().resource_mut::<crate::osk::Osk>();
        osk.visible = true;
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 560.0), 0),
            TouchOwner::Osk
        );
        shell
            .app
            .world_mut()
            .resource_mut::<crate::osk::Osk>()
            .visible = false;

        shell
            .app
            .world_mut()
            .resource_mut::<crate::virtual_pad::VirtualPad>()
            .set_enabled(true);
        assert_eq!(
            shell.touch_owner(output, Point::new(76.0, 492.0), 0),
            TouchOwner::VirtualPad
        );
    }

    #[test]
    fn closing_control_center_does_not_own_pointer_outside_its_panel() {
        let (mut shell, output, _entity) = with_ui_surface(crate::ui::SurfaceKind::ControlCenter);
        shell
            .app
            .world_mut()
            .entity_mut(_entity)
            .insert(crate::ui::UiSurface {
                output,
                kind: crate::ui::SurfaceKind::ControlCenter,
                rect: Rect::new(500.0, 40.0, 320.0, 300.0),
                density: crate::ui::Density::Comfortable,
                opened_by: InputKind::Keyboard,
            });
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .open = true;
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.pointer_owner(output, Point::new(100.0, 300.0)),
            TouchOwner::Dismiss(_entity),
            "an open popup must dismiss on an outside pointer press"
        );
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .open = false;
        assert_eq!(
            shell.pointer_owner(output, Point::new(100.0, 300.0)),
            TouchOwner::Stage,
            "a closing popup must not consume pointer input after it is dismissed"
        );
    }

    #[test]
    fn touch_owner_row_2_gesture_zone() {
        let (shell, output) = output_shell();
        assert_eq!(
            shell.touch_owner(output, Point::new(5.0, 5.0), 0),
            TouchOwner::Gesture
        );
    }

    #[test]
    fn touch_owner_row_5_osk() {
        let (mut shell, output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::osk::Osk>()
            .visible = true;
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 560.0), 0),
            TouchOwner::Osk
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 560.0), 2),
            TouchOwner::Osk
        );
    }

    #[test]
    fn osk_touches_do_not_count_toward_multi_finger_takeover() {
        let (mut shell, output) = output_shell();
        {
            let mut osk = shell.app.world_mut().resource_mut::<crate::osk::Osk>();
            osk.visible = true;
            for slot in 0..2 {
                osk.touches.insert(
                    slot,
                    crate::osk::OskTouch {
                        output,
                        start: Point::new(400.0, 560.0),
                        last: Point::new(400.0, 560.0),
                        started: Duration::from_millis(0),
                        key: None,
                        drag: false,
                        form_button: false,
                        form_picker: false,
                        form_choice: None,
                        candidate: false,
                        valid: true,
                    },
                );
            }
        }

        assert_eq!(
            shell.touch_owner(output, Point::new(700.0, 500.0), 2),
            TouchOwner::Stage
        );
    }

    #[test]
    fn power_dialog_owns_only_its_panel_and_dismisses_outside() {
        let (mut shell, output, entity) = with_ui_surface(crate::ui::SurfaceKind::PowerDialog);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .open = true;
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .output = Some(output);

        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 300.0), 0),
            TouchOwner::Ui(entity)
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(100.0, 100.0), 0),
            TouchOwner::Dismiss(entity)
        );
        assert_eq!(
            shell.pointer_owner(output, Point::new(100.0, 100.0)),
            TouchOwner::Dismiss(entity)
        );

        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .confirm = Some(crate::ui::PowerAction::Suspend);
        assert_eq!(
            shell.touch_owner(output, Point::new(200.0, 300.0), 0),
            TouchOwner::Dismiss(entity)
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 300.0), 0),
            TouchOwner::Ui(entity)
        );
    }

    #[test]
    fn locked_power_dialog_outside_belongs_to_the_lock_surface() {
        let (mut shell, output, entity) = with_ui_surface(crate::ui::SurfaceKind::PowerDialog);
        {
            let world = shell.app.world_mut();
            world.resource_mut::<crate::ui::PowerMenu>().open = true;
            world.resource_mut::<crate::ui::PowerMenu>().output = Some(output);
            world.resource_mut::<crate::system::SessionLock>().state =
                crate::system::LockState::Locked;
        }
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 300.0), 0),
            TouchOwner::Ui(entity)
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(100.0, 100.0), 0),
            TouchOwner::LockSurface
        );
    }

    #[test]
    fn dismissing_the_power_dialog_closes_it() {
        let (mut shell, output, entity) = with_ui_surface(crate::ui::SurfaceKind::PowerDialog);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .open = true;
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .output = Some(output);
        shell.send(crate::policy::Dismiss {
            output,
            surface: entity,
            opened_by: InputKind::Touch,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(!shell.world().resource::<crate::ui::PowerMenu>().open);
    }

    #[test]
    fn osk_full_screen_surface_only_owns_keyboard_rect() {
        let (mut shell, output) = output_shell();
        canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 800.0, 600.0));
        shell
            .app
            .world_mut()
            .resource_mut::<crate::osk::Osk>()
            .visible = true;
        shell.app.world_mut().spawn(crate::ui::UiSurface {
            output,
            kind: crate::ui::SurfaceKind::Osk,
            rect: Rect::new(0.0, 0.0, 800.0, 600.0),
            density: crate::ui::Density::Comfortable,
            opened_by: InputKind::Touch,
        });

        let above_keyboard = Point::new(400.0, 100.0);
        assert_eq!(
            shell.touch_owner(output, above_keyboard, 0),
            TouchOwner::Client
        );
        assert_eq!(
            shell.pointer_owner(output, above_keyboard),
            TouchOwner::Client
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 560.0), 0),
            TouchOwner::Osk
        );
    }

    #[test]
    fn touch_owner_row_8_banner_ui() {
        let (mut shell, output) = output_shell();
        let entity = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiSurface {
                output,
                kind: crate::ui::SurfaceKind::Banner,
                rect: Rect::new(500.0, 100.0, 280.0, 80.0),
                density: crate::ui::Density::Compact,
                opened_by: InputKind::Touch,
            })
            .id();
        assert_eq!(
            shell.touch_owner(output, Point::new(600.0, 120.0), 0),
            TouchOwner::Ui(entity)
        );
    }

    #[test]
    fn touch_owner_row_6_dismisses_outside_popup() {
        let (mut shell, output) = output_shell();
        let entity = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiSurface {
                output,
                kind: crate::ui::SurfaceKind::ControlCenter,
                rect: Rect::new(500.0, 40.0, 280.0, 200.0),
                density: crate::ui::Density::Compact,
                opened_by: InputKind::Touch,
            })
            .id();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .open = true;
        assert_eq!(
            shell.touch_owner(output, Point::new(100.0, 100.0), 0),
            TouchOwner::Dismiss(entity)
        );
    }

    #[test]
    fn exiting_ui_returns_hit_testing_and_focus_before_its_surface_disappears() {
        use crate::ui::{SurfaceKind, TopBarMenuKind};

        for (kind, open, close) in [
            (
                SurfaceKind::ControlCenter,
                UiAction::ToggleControlCenter,
                UiAction::CloseControlCenter,
            ),
            (
                SurfaceKind::NotificationCenter,
                UiAction::OpenNotificationCenter,
                UiAction::CloseNotificationCenter,
            ),
            (
                SurfaceKind::Launchpad,
                UiAction::OpenLaunchpad,
                UiAction::CloseLaunchpad,
            ),
            (
                SurfaceKind::WindowList,
                UiAction::Overview,
                UiAction::CloseWindowList,
            ),
            (
                SurfaceKind::Menu(TopBarMenuKind::System),
                UiAction::OpenSystemMenu,
                UiAction::CloseTopBarMenu,
            ),
        ] {
            assert_exiting_ui_returns_focus(kind, open, close);
        }
    }

    fn assert_exiting_ui_returns_focus(
        kind: crate::ui::SurfaceKind,
        open: UiAction,
        close: UiAction,
    ) {
        use crate::{
            focus::{FocusTarget, KeyboardFocus},
            policy::{InputCmd, LaunchpadRequest, UiActionMsg},
        };

        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(0.0, 40.0, 800.0, 560.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        let update = |shell: &mut Shell, ms| {
            let now = Duration::from_millis(ms);
            shell.update(
                &FrameInput {
                    now,
                    next_present: vec![(output, now + Duration::from_millis(16))],
                },
                &mut UpdateOutput::default(),
            );
        };
        let send = |shell: &mut Shell, action| match action {
            UiAction::OpenLaunchpad => shell.send(InputCmd::Launchpad(LaunchpadRequest::Show)),
            UiAction::CloseLaunchpad => shell.send(InputCmd::Launchpad(LaunchpadRequest::Hide)),
            _ => shell.send(UiActionMsg {
                output,
                surface: None,
                opened_by: InputKind::Pointer,
                action,
            }),
        };
        update(&mut shell, 0);
        send(&mut shell, open.clone());
        for frame in 1..=30 {
            update(&mut shell, frame * 16);
        }
        let surface = ui_surface_on_output(shell.world(), output, kind).unwrap();
        assert_eq!(
            shell.world().resource::<KeyboardFocus>().0,
            FocusTarget::Internal,
            "{kind:?}"
        );

        send(&mut shell, close);
        update(&mut shell, 481);
        assert_eq!(
            ui_surface_on_output(shell.world(), output, kind),
            Some(surface)
        );
        assert_eq!(
            shell.world().resource::<KeyboardFocus>().0,
            FocusTarget::Window(window),
            "{kind:?}"
        );
        let point = Point::new(620.0, 200.0);
        assert_eq!(
            shell.touch_owner(output, point, 0),
            TouchOwner::Client,
            "{kind:?}"
        );
        assert_eq!(
            shell.pointer_owner(output, point),
            TouchOwner::Client,
            "{kind:?}"
        );
        assert_eq!(
            shell.key_owner(u32::from(b'a'), KeyModifiers::default()),
            KeyOwner::Client,
            "{kind:?}"
        );

        send(&mut shell, open);
        update(&mut shell, 482);
        assert_eq!(
            ui_surface_on_output(shell.world(), output, kind),
            Some(surface)
        );
        assert_eq!(
            shell.world().resource::<KeyboardFocus>().0,
            FocusTarget::Internal,
            "{kind:?}"
        );
    }

    #[test]
    fn ui_scale_expands_the_shell_hit_box() {
        let (mut shell, output) = output_shell();
        let entity = shell
            .app
            .world_mut()
            .spawn((
                crate::ui::UiSurface {
                    output,
                    kind: crate::ui::SurfaceKind::ControlCenter,
                    rect: Rect::new(500.0, 40.0, 200.0, 100.0),
                    density: crate::ui::Density::Compact,
                    opened_by: InputKind::Touch,
                },
                crate::components::UiScale(1.1),
            ))
            .id();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .open = true;
        assert_eq!(
            shell.touch_owner(output, Point::new(490.0, 35.0), 0),
            TouchOwner::Ui(entity)
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(480.0, 35.0), 0),
            TouchOwner::Dismiss(entity)
        );
    }

    fn layer(shell: &mut Shell, output: Entity, level: LayerLevel, rect: Rect) -> Entity {
        shell
            .app
            .world_mut()
            .spawn((
                LayerInfo {
                    namespace: format!("test.{level:?}"),
                    level,
                    keyboard: KeyboardInteractivity::None,
                },
                OnOutput(output),
                LayoutRect(rect),
            ))
            .id()
    }

    #[test]
    fn spawn_and_sync_layer_keep_runtime_metadata() {
        let (mut shell, output) = output_shell();
        let entity = shell.spawn_layer(
            "test.metadata".to_owned(),
            output,
            LayerLevel::Top,
            KeyboardInteractivity::Exclusive,
        );
        let info = shell.world().get::<LayerInfo>(entity).unwrap();
        assert_eq!(info.namespace, "test.metadata");
        assert_eq!(info.level, LayerLevel::Top);
        assert_eq!(info.keyboard, KeyboardInteractivity::Exclusive);
        assert_eq!(shell.world().get::<OnOutput>(entity).unwrap().0, output);

        shell.sync_layer(
            entity,
            output,
            Rect::new(10.0, 20.0, 30.0, 40.0),
            LayerLevel::Overlay,
            KeyboardInteractivity::OnDemand,
        );
        let info = shell.world().get::<LayerInfo>(entity).unwrap();
        assert_eq!(info.level, LayerLevel::Overlay);
        assert_eq!(info.keyboard, KeyboardInteractivity::OnDemand);
        assert_eq!(
            shell.world().get::<LayoutRect>(entity).unwrap().0,
            Rect::new(10.0, 20.0, 30.0, 40.0)
        );
    }

    #[test]
    fn layer_surfaces_are_hit_at_their_screen_level() {
        let (mut shell, output) = output_shell();
        layer(
            &mut shell,
            output,
            LayerLevel::Overlay,
            Rect::new(100.0, 100.0, 120.0, 80.0),
        );
        layer(
            &mut shell,
            output,
            LayerLevel::Top,
            Rect::new(300.0, 100.0, 120.0, 80.0),
        );
        layer(
            &mut shell,
            output,
            LayerLevel::Bottom,
            Rect::new(500.0, 100.0, 120.0, 80.0),
        );
        layer(
            &mut shell,
            output,
            LayerLevel::Background,
            Rect::new(500.0, 300.0, 120.0, 80.0),
        );

        for point in [
            Point::new(160.0, 140.0),
            Point::new(360.0, 140.0),
            Point::new(560.0, 140.0),
            Point::new(560.0, 340.0),
        ] {
            assert_eq!(shell.pointer_owner(output, point), TouchOwner::Client);
            assert_eq!(shell.touch_owner(output, point, 0), TouchOwner::Client);
        }
    }

    #[test]
    fn a_lower_entity_layer_is_still_hit_in_the_same_level() {
        let (mut shell, output) = output_shell();
        layer(
            &mut shell,
            output,
            LayerLevel::Top,
            Rect::new(100.0, 100.0, 120.0, 80.0),
        );
        layer(
            &mut shell,
            output,
            LayerLevel::Top,
            Rect::new(400.0, 300.0, 120.0, 80.0),
        );

        assert_eq!(
            shell.touch_owner(output, Point::new(160.0, 140.0), 0),
            TouchOwner::Client
        );
    }

    #[test]
    fn title_bar_hits_follow_window_stacking() {
        let (mut shell, output) = output_shell();
        let top = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 800.0, 600.0));
        let lower = canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 300.0, 200.0));
        {
            let world = shell.app.world_mut();
            world.entity_mut(top).insert(Stacking(10));
            world.entity_mut(lower).insert(Stacking(1));
            world.spawn(crate::ui::UiSurface {
                output,
                kind: crate::ui::SurfaceKind::TitleBar(lower),
                rect: Rect::new(100.0, 100.0, 300.0, 200.0),
                density: crate::ui::Density::Compact,
                opened_by: InputKind::Pointer,
            });
        }

        assert_eq!(
            shell.touch_owner(output, Point::new(350.0, 110.0), 0),
            TouchOwner::Client
        );
        assert_eq!(
            shell.pointer_owner(output, Point::new(350.0, 110.0)),
            TouchOwner::Client
        );
    }

    #[test]
    fn title_bar_buttons_accept_their_full_hit_slot() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(100.0, 100.0, 300.0, 200.0));
        shell.app.world_mut().spawn(crate::ui::UiSurface {
            output,
            kind: crate::ui::SurfaceKind::TitleBar(window),
            rect: Rect::new(100.0, 100.0, 300.0, 40.0),
            density: crate::ui::Density::Comfortable,
            opened_by: InputKind::Touch,
        });
        let buttons =
            crate::ui::title_bar_button_rects(300.0, 40.0, crate::ui::Density::Comfortable);

        // Four pixels left of the 32 px close visual, still inside the 44 px
        // touch slot. This is exactly the strip the old visual-sized owner
        // dropped on the floor.
        let point = Point::new(
            100.0 + buttons.close_visual.x - 2.0,
            100.0 + buttons.close_visual.y + 10.0,
        );
        assert!(matches!(
            shell.touch_owner(output, point, 0),
            TouchOwner::Ui(_)
        ));
        assert!(matches!(
            shell.pointer_owner(output, point),
            TouchOwner::Ui(_)
        ));

        let outside = Point::new(
            100.0 + buttons.maximize_hit.x - 1.0,
            100.0 + buttons.close_hit.y + 10.0,
        );
        assert_eq!(shell.touch_owner(output, outside, 0), TouchOwner::Stage);
    }

    #[test]
    fn split_divider_wins_over_the_windows_it_overlaps() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 400.0, 600.0));
        let second = canvas_window(&mut shell, output, Rect::new(412.0, 0.0, 388.0, 600.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .split(
                first,
                second,
                crate::stage::Ratio::ONE_HALF,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                |_| 0.0,
            )
            .unwrap();

        // The divider hit area is +/-12 px around x=400, so it overlaps 12 px
        // into the first window and 12 px past the gap into the second.
        for x in [392.0, 400.0, 408.0] {
            assert_eq!(
                shell.touch_owner(output, Point::new(x, 300.0), 0),
                TouchOwner::Stage,
                "touch at {x} must drag the divider, not forward to the client"
            );
            assert_eq!(
                shell.pointer_owner(output, Point::new(x, 300.0)),
                TouchOwner::Stage,
                "pointer at {x} must drag the divider, not forward to the client"
            );
        }
    }

    #[test]
    fn duplicate_ui_surfaces_hit_the_active_outputs_copy() {
        let (mut shell, first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let (first_surface, second_surface) = {
            let world = shell.app.world_mut();
            let first_surface = world
                .spawn(crate::ui::UiSurface {
                    output: first,
                    kind: crate::ui::SurfaceKind::Launchpad,
                    rect: Rect::new(0.0, 0.0, 800.0, 600.0),
                    density: crate::ui::Density::Comfortable,
                    opened_by: InputKind::Keyboard,
                })
                .id();
            let second_surface = world
                .spawn(crate::ui::UiSurface {
                    output: second,
                    kind: crate::ui::SurfaceKind::Launchpad,
                    rect: Rect::new(0.0, 0.0, 800.0, 600.0),
                    density: crate::ui::Density::Comfortable,
                    opened_by: InputKind::Keyboard,
                })
                .id();
            world.resource_mut::<crate::apps::Launchpad>().open = true;
            world.insert_resource(crate::components::ActiveOutput(Some(second)));
            (first_surface, second_surface)
        };

        shell
            .app
            .world_mut()
            .resource_mut::<crate::apps::Launchpad>()
            .open = true;
        assert_eq!(
            shell.touch_owner(second, Point::new(400.0, 300.0), 0),
            TouchOwner::Ui(second_surface)
        );
        shell
            .app
            .world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(first)));
        assert_eq!(
            shell.touch_owner(first, Point::new(400.0, 300.0), 0),
            TouchOwner::Ui(first_surface)
        );
    }

    #[test]
    fn power_dialog_and_banner_stay_on_their_opening_output() {
        let (mut shell, first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        {
            let world = shell.app.world_mut();
            world.insert_resource(crate::components::ActiveOutput(Some(second)));
            world.resource_mut::<crate::ui::PowerMenu>().open = true;
            world.resource_mut::<crate::ui::PowerMenu>().output = Some(second);
            world
                .resource_mut::<crate::system::NotificationBanner>()
                .visible = true;
            world
                .resource_mut::<crate::system::NotificationBanner>()
                .output = Some(second);
            world
                .resource_mut::<crate::system::NotificationBanner>()
                .notification = Some(crate::system::Notification {
                id: 1,
                app_name: "test".to_owned(),
                summary: "banner".to_owned(),
                body: String::new(),
                urgency: 1,
                actions: Vec::new(),
                received: std::time::Duration::ZERO,
            });
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let surfaces = shell
            .app
            .world()
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .map(|mut query| {
                query
                    .iter(shell.world())
                    .map(|(_, surface)| (surface.output, surface.kind))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        assert!(surfaces.contains(&(second, crate::ui::SurfaceKind::PowerDialog)));
        assert!(surfaces.contains(&(second, crate::ui::SurfaceKind::Banner)));
        assert!(!surfaces.contains(&(first, crate::ui::SurfaceKind::PowerDialog)));

        shell
            .app
            .world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(first)));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let surfaces = shell
            .app
            .world()
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .map(|mut query| {
                query
                    .iter(shell.world())
                    .map(|(_, surface)| (surface.output, surface.kind))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        assert!(surfaces.contains(&(second, crate::ui::SurfaceKind::PowerDialog)));
        assert!(surfaces.contains(&(second, crate::ui::SurfaceKind::Banner)));
        assert!(!surfaces.contains(&(first, crate::ui::SurfaceKind::PowerDialog)));
    }

    #[test]
    fn new_windows_start_on_the_active_output() {
        let (mut shell, first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        shell
            .app
            .world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(second)));
        let window = shell.spawn_window();
        assert_eq!(shell.world().get::<OnOutput>(window).unwrap().0, second);

        shell
            .app
            .world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(first)));
        let window = shell.spawn_window();
        assert_eq!(shell.world().get::<OnOutput>(window).unwrap().0, first);
    }

    #[test]
    fn overlay_layer_is_above_popups_and_top_layer_is_below_them() {
        let (mut shell, output) = output_shell();
        let popup = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiSurface {
                output,
                kind: crate::ui::SurfaceKind::ControlCenter,
                rect: Rect::new(480.0, 40.0, 300.0, 220.0),
                density: crate::ui::Density::Compact,
                opened_by: InputKind::Touch,
            })
            .id();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .open = true;
        layer(
            &mut shell,
            output,
            LayerLevel::Overlay,
            Rect::new(500.0, 60.0, 80.0, 80.0),
        );
        layer(
            &mut shell,
            output,
            LayerLevel::Top,
            Rect::new(650.0, 60.0, 80.0, 80.0),
        );

        assert_eq!(
            shell.touch_owner(output, Point::new(520.0, 80.0), 0),
            TouchOwner::Client
        );
        assert_eq!(
            shell.touch_owner(output, Point::new(680.0, 80.0), 0),
            TouchOwner::Ui(popup)
        );
    }

    #[test]
    fn touch_owner_lock_surface() {
        let (mut shell, output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::SessionLock>()
            .state = crate::system::LockState::Locked;
        assert_eq!(
            shell.touch_owner(output, Point::new(200.0, 200.0), 0),
            TouchOwner::LockSurface
        );
    }

    #[test]
    fn touch_owner_takeover_only_on_third_contact_same_output() {
        let (mut shell, first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::new(800.0, 0.0),
        );
        assert_eq!(
            shell.touch_owner(first, Point::new(700.0, 500.0), 2),
            TouchOwner::TakeOver
        );
        assert_ne!(
            shell.touch_owner(second, Point::new(700.0, 500.0), 0),
            TouchOwner::TakeOver
        );
    }

    fn overview_with_two_windows() -> (Shell, Entity, Entity, Entity) {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 240.0, 180.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 200.0, 240.0, 180.0));
        {
            let world = shell.app.world_mut();
            let mut stage = world.get_mut::<OutputStage>(output).unwrap();
            stage.0.recents = vec![
                crate::stage::RecentItem::Single(first),
                crate::stage::RecentItem::Single(second),
            ];
            stage.0.mode = crate::stage::StageMode::Overview {
                from: Box::new(crate::stage::StageMode::Single(first)),
            };
            world
                .resource_mut::<crate::components::WindowListState>()
                .open = true;
        }
        let mut out = UpdateOutput::default();
        snap_open_transition(&mut shell, output, crate::ui::SurfaceKind::WindowList);
        shell.update(&FrameInput::default(), &mut out);
        (shell, output, first, second)
    }

    fn transition_progress(shell: &Shell, output: Entity, kind: crate::ui::SurfaceKind) -> f64 {
        ui_surface_on_output(shell.world(), output, kind)
            .and_then(|entity| shell.world().get::<crate::ui::UiTransition>(entity))
            .map_or(0.0, |transition| transition.driver.position())
    }

    fn snap_open_transition(shell: &mut Shell, output: Entity, kind: crate::ui::SurfaceKind) {
        shell.send(crate::policy::UiMotionCmd::Track {
            output,
            kind,
            progress: 1.0,
        });
        shell.send(crate::policy::UiMotionCmd::Commit {
            output,
            kind,
            open: true,
            velocity: 0.0,
        });
    }

    fn owned_touch(
        slot: u32,
        phase: crate::gesture::TouchPhase,
        pos: Point,
        output: Entity,
        millis: u64,
    ) -> crate::policy::OwnedTouch {
        crate::policy::OwnedTouch {
            slot: crate::gesture::TouchSlot(slot),
            phase,
            pos,
            output,
            time: Duration::from_millis(millis),
            owner: TouchOwner::Stage,
        }
    }

    #[test]
    fn thumbnail_tap_opens_window_from_overview() {
        let (mut shell, output, _first, second) = overview_with_two_windows();
        let thumb = shell
            .world()
            .get::<ThumbnailRect>(second)
            .map(|thumb| thumb.0)
            .expect("thumbnail");
        let center = Point::new(thumb.x + thumb.width * 0.5, thumb.y + thumb.height * 0.5);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Down,
            center,
            output,
            0,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Up,
            center,
            output,
            20,
        ));
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert_ne!(
            shell
                .world()
                .get::<OutputStage>(output)
                .unwrap()
                .0
                .mode
                .kind(),
            crate::stage::StageKind::Overview
        );
    }

    #[test]
    fn clicking_an_overview_card_collapses_the_window_list_overlay() {
        let (mut shell, output, _first, _second) = overview_with_two_windows();
        let window = shell
            .world()
            .resource::<crate::components::WindowListState>()
            .open
            .then_some(())
            .and_then(|_| {
                shell
                    .world()
                    .try_query::<(Entity, &crate::components::ThumbnailRect)>()
                    .and_then(|mut query| {
                        query
                            .iter(shell.world())
                            .min_by_key(|(_, thumb)| thumb.0.y.to_bits())
                            .map(|(entity, _)| entity)
                    })
            });
        let window = window.expect("overview window");
        shell.send(crate::policy::StageCmd::OpenFromOverview { output, window });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            !shell
                .world()
                .resource::<crate::components::WindowListState>()
                .open
        );
        for index in 1..=160u64 {
            shell.update(
                &FrameInput {
                    now: Duration::from_millis(index * 16),
                    ..FrameInput::default()
                },
                &mut out,
            );
            if transition_progress(&shell, output, crate::ui::SurfaceKind::WindowList) <= 0.0 {
                break;
            }
        }
        assert!(
            shell
                .world()
                .try_query::<&crate::ui::UiSurface>()
                .is_some_and(|mut query| {
                    query
                        .iter(shell.world())
                        .all(|surface| !matches!(surface.kind, crate::ui::SurfaceKind::WindowList))
                }),
            "window list overlay stayed after opening an overview card"
        );
    }

    #[test]
    fn window_list_close_animates_thumbnails_back_and_keeps_its_surface() {
        let (mut shell, output, first, _second) = overview_with_two_windows();
        let tiled = shell
            .world()
            .get::<ThumbnailRect>(first)
            .map(|thumb| thumb.0)
            .expect("thumbnail");
        let from = shell
            .world()
            .get::<crate::components::ThumbnailFrom>(first)
            .map(|from| from.0)
            .expect("thumbnail origin");
        assert_ne!(
            tiled, from,
            "overview helper needs distinct canvas and tiled rects"
        );

        shell.send(crate::policy::StageCmd::ExitOverview { output });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let state = *shell
            .world()
            .resource::<crate::components::WindowListState>();
        assert!(!state.open);
        let kind = crate::ui::SurfaceKind::WindowList;
        assert!(transition_progress(&shell, output, kind) > 0.0);
        assert!(
            shell
                .world()
                .try_query::<&crate::ui::UiSurface>()
                .is_some_and(|mut query| {
                    query
                        .iter(shell.world())
                        .any(|surface| matches!(surface.kind, crate::ui::SurfaceKind::WindowList))
                }),
            "window list surface disappeared before its close animation"
        );
        let early = shell
            .world()
            .get::<ThumbnailRect>(first)
            .map(|thumb| thumb.0)
            .expect("thumbnail during close");
        assert!(
            (early.x - tiled.x).abs() < 1.0 && (early.y - tiled.y).abs() < 1.0,
            "thumbnail should start at its tiled rect, got {early:?} vs {tiled:?}"
        );

        for index in 1..=160u64 {
            shell.update(
                &FrameInput {
                    now: Duration::from_millis(index * 16),
                    ..FrameInput::default()
                },
                &mut out,
            );
            if transition_progress(&shell, output, kind) <= 0.0 {
                break;
            }
        }
        assert_eq!(transition_progress(&shell, output, kind), 0.0);
        shell.update(
            &FrameInput {
                now: Duration::from_secs(10),
                ..FrameInput::default()
            },
            &mut out,
        );
        assert!(shell.world().get::<ThumbnailRect>(first).is_none());
        assert!(
            shell
                .world()
                .try_query::<&crate::ui::UiSurface>()
                .is_some_and(|mut query| {
                    query
                        .iter(shell.world())
                        .all(|surface| !matches!(surface.kind, crate::ui::SurfaceKind::WindowList))
                }),
            "window list surface stayed after the close finished"
        );
    }

    #[test]
    fn window_list_close_animation_clears_the_open_flag() {
        let (mut shell, output, _first, _second) = overview_with_two_windows();
        shell.send(crate::policy::StageCmd::ExitOverview { output });
        let mut out = crate::UpdateOutput::default();
        settle_window_list_close(&mut shell, output, &mut out);
        let state = shell
            .world()
            .resource::<crate::components::WindowListState>();
        assert!(
            !state.open,
            "window list stayed open after the close animation"
        );
        assert_eq!(
            transition_progress(&shell, output, crate::ui::SurfaceKind::WindowList),
            0.0
        );
    }

    #[test]
    fn overview_fade_interpolates_without_rerunning_layout_or_focus() {
        use crate::{ops::LayoutStats, policy::UiMotionCmd, ui::SurfaceKind::WindowList};
        let (mut shell, output, window, _) = overview_with_two_windows();
        let from = shell.world().get::<ThumbnailFrom>(window).unwrap().0;
        let target = shell.world().get::<ThumbnailTarget>(window).unwrap().0;
        shell.send(UiMotionCmd::Track {
            output,
            kind: WindowList,
            progress: 0.5,
        });
        shell.send(crate::policy::StageCmd::ExitOverview { output });
        shell.send(UiMotionCmd::Commit {
            output,
            kind: WindowList,
            open: false,
            velocity: 0.0,
        });
        let mut update = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut update);
        let surface = ui_surface_on_output(shell.world(), output, WindowList).unwrap();
        assert_eq!(
            shell.world().get::<UiOpacity>(surface),
            Some(&UiOpacity(0.5))
        );
        let rect = shell.world().get::<ThumbnailRect>(window).unwrap().0;
        assert_eq!(
            rect,
            Rect::new(
                f64::midpoint(from.x, target.x),
                f64::midpoint(from.y, target.y),
                f64::midpoint(from.width, target.width),
                f64::midpoint(from.height, target.height),
            )
        );
        let baseline = *shell.world().resource::<LayoutStats>();
        for frame in 1..=20 {
            shell.update(
                &FrameInput {
                    now: Duration::from_millis(frame * 11),
                    ..FrameInput::default()
                },
                &mut update,
            );
            let stats = shell.world().resource::<LayoutStats>();
            assert_eq!(
                (
                    stats.last_updates,
                    stats.last_work_area_updates,
                    stats.last_thumbnail_updates
                ),
                (0, 0, 0)
            );
            assert_eq!(stats.thumbnail_updates, baseline.thumbnail_updates);
            assert_eq!(stats.ui_surface_updates, baseline.ui_surface_updates);
            assert_eq!(stats.focus_updates, baseline.focus_updates);
        }
        assert_eq!(
            shell.world().get::<ThumbnailTarget>(window),
            Some(&ThumbnailTarget(target))
        );
        assert_ne!(
            shell.world().get::<ThumbnailRect>(window),
            Some(&ThumbnailRect(rect))
        );

        for frame in 21..=60 {
            shell.update(
                &FrameInput {
                    now: Duration::from_millis(frame * 11),
                    ..FrameInput::default()
                },
                &mut update,
            );
        }
        assert!(shell.world().get::<UiOpacity>(surface).is_none());
        assert!(shell.world().get::<ThumbnailFrom>(window).is_none());
        assert!(shell.world().get::<ThumbnailTarget>(window).is_none());
        assert!(shell.world().get::<ThumbnailRect>(window).is_none());
    }

    #[test]
    fn ui_transitions_advance_without_rerunning_layout_or_focus() {
        for kind in [
            crate::ui::SurfaceKind::ControlCenter,
            crate::ui::SurfaceKind::NotificationCenter,
            crate::ui::SurfaceKind::Launchpad,
            crate::ui::SurfaceKind::WindowList,
        ] {
            let (mut shell, output) = output_shell();
            let window = canvas_window(&mut shell, output, Rect::new(20.0, 40.0, 260.0, 180.0));
            shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0
                .activate_single(window);
            let mut update = UpdateOutput::default();
            let frame = |ms| FrameInput {
                now: Duration::from_millis(ms),
                next_present: vec![(output, Duration::from_millis(ms + 11))],
            };
            shell.update(&frame(0), &mut update);
            let action = match kind {
                crate::ui::SurfaceKind::ControlCenter => crate::ui::UiAction::ToggleControlCenter,
                crate::ui::SurfaceKind::NotificationCenter => {
                    crate::ui::UiAction::OpenNotificationCenter
                }
                crate::ui::SurfaceKind::Launchpad => crate::ui::UiAction::OpenLaunchpad,
                crate::ui::SurfaceKind::WindowList => crate::ui::UiAction::Overview,
                _ => unreachable!(),
            };
            shell.send(crate::policy::UiActionMsg {
                output,
                surface: None,
                opened_by: InputKind::Touch,
                action,
            });
            shell.update(&frame(11), &mut update);
            let surface = ui_surface_on_output(shell.world(), output, kind)
                .unwrap_or_else(|| panic!("{kind:?} did not open a surface"));
            let baseline = shell.world().resource::<crate::ops::LayoutStats>();
            let baseline = *baseline;
            for step in 2..=12 {
                shell.update(&frame(step * 11), &mut update);
                let stats = shell.world().resource::<crate::ops::LayoutStats>();
                assert_eq!(
                    (
                        stats.last_updates,
                        stats.last_work_area_updates,
                        stats.last_thumbnail_updates
                    ),
                    (0, 0, 0),
                    "{kind:?} reran layout at step {step}"
                );
                assert_eq!(
                    stats.thumbnail_updates, baseline.thumbnail_updates,
                    "{kind:?} reran thumbnail layout at step {step}"
                );
                assert_eq!(
                    stats.ui_surface_updates, baseline.ui_surface_updates,
                    "{kind:?} resynced UI surfaces at step {step}"
                );
                assert_eq!(
                    stats.focus_updates, baseline.focus_updates,
                    "{kind:?} reran focus at step {step}"
                );
            }
            assert!(
                shell
                    .world()
                    .get::<crate::ui::UiTransition>(surface)
                    .is_some_and(|transition| transition.driver.is_animating()),
                "{kind:?} was not animating after the tracked frames"
            );
        }
    }

    #[test]
    fn config_reload_retunes_an_in_flight_control_center_transition() {
        use crate::policy::UiMotionCmd;
        let (mut shell, output) = output_shell();
        let kind = crate::ui::SurfaceKind::ControlCenter;
        let mut update = UpdateOutput::default();
        let frame = |ms| FrameInput {
            now: Duration::from_millis(ms),
            next_present: vec![(output, Duration::from_millis(ms + 16))],
        };
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action: UiAction::ToggleControlCenter,
        });
        shell.update(&frame(0), &mut update);
        shell.send(UiMotionCmd::Track {
            output,
            kind,
            progress: 0.8,
        });
        shell.update(&frame(16), &mut update);
        shell.send(UiMotionCmd::Commit {
            output,
            kind,
            open: true,
            velocity: 0.0,
        });
        shell.update(&frame(32), &mut update);
        let fast = {
            let mut config = nekoland_config::Config::default();
            config.animation.slowdown = 1.0;
            shell.send(crate::policy::SystemMsg::ConfigReloaded(config));
            for frame_index in 0..4 {
                shell.update(&frame(48 + frame_index * 16), &mut update);
            }
            transition_progress(&shell, output, kind)
        };
        let slow = {
            let mut config = nekoland_config::Config::default();
            config.animation.slowdown = 0.25;
            shell.send(crate::policy::SystemMsg::ConfigReloaded(config));
            for frame_index in 0..4 {
                shell.update(&frame(112 + frame_index * 16), &mut update);
            }
            transition_progress(&shell, output, kind)
        };
        assert!(
            slow > fast,
            "slowdown reload did not retune the animation: {fast} vs {slow}"
        );
    }

    #[test]
    fn opening_the_launchpad_closes_the_window_list_and_leaves_overview() {
        let (mut shell, output, _first, _second) = overview_with_two_windows();
        shell.send(crate::policy::KeyAction(
            nekoland_config::BuiltinBinding::Launchpad.into(),
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(shell.world().resource::<crate::apps::Launchpad>().open);
        let window_list = shell
            .world()
            .resource::<crate::components::WindowListState>();
        assert!(!window_list.open, "window list stayed open under Launchpad");
        settle_window_list_close(&mut shell, output, &mut out);
        assert_eq!(
            transition_progress(&shell, output, crate::ui::SurfaceKind::WindowList),
            0.0
        );
        assert_eq!(
            shell
                .world()
                .get::<OutputStage>(output)
                .unwrap()
                .0
                .mode
                .kind(),
            crate::stage::StageKind::Single
        );
    }

    #[test]
    fn config_reload_applies_rotation_lock() {
        let mut shell = shell();
        let mut out = UpdateOutput::default();
        let mut config = nekoland_config::Config::default();
        config.rotation.locked = true;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(config));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::components::Rotation>()
                .locked
        );

        let mut config = nekoland_config::Config::default();
        config.rotation.locked = false;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(config));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            !shell
                .world()
                .resource::<crate::components::Rotation>()
                .locked
        );
    }

    #[test]
    fn touchscreen_mode_starts_from_config_and_reloads_only_on_change() {
        let mut config = nekoland_config::Config::default();
        config.input.touchscreen.mode = nekoland_config::TouchscreenMode::Touchpad;
        let mut shell = crate::Shell::new(
            config,
            crate::osk::OskState::default(),
            Vec::new(),
            crate::time::ClockMode::Manual,
        );
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell
                .world()
                .resource::<crate::components::InputDevices>()
                .touch_mode,
            crate::components::TouchMode::Touchpad
        );

        // The control center switches back to Mixed; a reload that only
        // changes touchpad_speed must keep that runtime choice.
        shell
            .app
            .world_mut()
            .resource_mut::<crate::components::InputDevices>()
            .touch_mode = crate::components::TouchMode::Mixed;
        let mut out = UpdateOutput::default();
        let mut config = nekoland_config::Config::default();
        config.input.touchscreen.mode = nekoland_config::TouchscreenMode::Touchpad;
        config.input.touchscreen.touchpad_speed = 2.0;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(config.clone()));
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::components::InputDevices>()
                .touch_mode,
            crate::components::TouchMode::Mixed,
            "unchanged mode must not override the control center"
        );

        // An explicit mode change is followed.
        config.input.touchscreen.mode = nekoland_config::TouchscreenMode::Mixed;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(config));
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::components::InputDevices>()
                .touch_mode,
            crate::components::TouchMode::Mixed
        );
    }

    #[test]
    fn super_tap_follows_the_configured_binding() {
        let (mut shell, output) = output_shell();
        let world = shell.app.world_mut();
        let mut config = world.resource::<crate::ShellConfig>().0.clone();
        // Unbind: a bare Super tap must do nothing.
        config
            .bindings
            .insert("Super".to_owned(), nekoland_config::BindingAction::None);
        world.insert_resource(crate::ShellConfig(config));
        shell.send(crate::policy::SystemMsg::SuperPressed);
        shell.send(crate::policy::SystemMsg::SuperReleased);
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            !shell.world().resource::<crate::apps::Launchpad>().open,
            "unbound Super opened the Launchpad"
        );

        // Remap to `window-list`: the tap opens the overview.
        let mut config = shell.world().resource::<crate::ShellConfig>().0.clone();
        config.bindings.insert(
            "Super".to_owned(),
            nekoland_config::BuiltinBinding::WindowList.into(),
        );
        shell
            .app
            .world_mut()
            .insert_resource(crate::ShellConfig(config));
        shell.send(crate::policy::SystemMsg::SuperPressed);
        shell.send(crate::policy::SystemMsg::SuperReleased);
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .get::<crate::components::OutputStage>(output)
                .unwrap()
                .0
                .mode
                .kind(),
            crate::stage::StageKind::Overview
        );
    }

    #[test]
    fn spawn_binding_requests_a_detached_command() {
        let mut shell = shell();
        shell.send(crate::policy::KeyAction(
            nekoland_config::BindingAction::Spawn(vec!["foot".to_owned()]),
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.ops.iter().any(|op| matches!(
                op,
                crate::ops::Op::Spawn(crate::ops::SpawnRequest::Command { argv, .. })
                    if argv == &vec!["foot".to_owned()]
            )),
            "spawn binding produced no Spawn op: {:?}",
            out.ops
        );
    }

    #[test]
    fn toggle_and_media_bindings_reach_their_channels() {
        let mut shell = shell();
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::KeyAction(
            nekoland_config::BuiltinBinding::ToggleOsk.into(),
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell.world().resource::<crate::osk::Osk>().visible,
            "toggle-osk did not show the OSK"
        );

        shell.send(crate::policy::KeyAction(
            nekoland_config::BuiltinBinding::ToggleVirtualPad.into(),
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::virtual_pad::VirtualPad>()
                .enabled,
            "toggle-virtual-pad did not enable the pad"
        );

        // Volume steps use [power].volume_step, not a hard-coded 0.05.
        let mut config = nekoland_config::Config::default();
        config.power.volume_step = 0.1;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(config));
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::KeyAction(
            nekoland_config::BuiltinBinding::VolumeUp.into(),
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.ops.iter().any(|op| matches!(
                op,
                crate::ops::Op::Dbus(crate::ops::DbusRequest::SetVolume(volume))
                    if (volume - 0.1).abs() < 1e-6
            )),
            "volume-up must step by 0.1: {:?}",
            out.ops
        );

        shell.send(crate::policy::KeyAction(
            nekoland_config::BuiltinBinding::ToggleRotationLock.into(),
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::components::Rotation>()
                .locked,
            "toggle-rotation-lock did not lock rotation"
        );
    }

    #[test]
    fn super_tap_closes_the_window_list_without_another_key_binding() {
        let (mut shell, output, _first, _second) = overview_with_two_windows();
        shell.send(crate::policy::SystemMsg::SuperPressed);
        shell.send(crate::policy::SystemMsg::SuperReleased);
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(shell.world().resource::<crate::apps::Launchpad>().open);
        let window_list = shell
            .world()
            .resource::<crate::components::WindowListState>();
        assert!(!window_list.open, "Super tap left the window list open");
        settle_window_list_close(&mut shell, output, &mut out);
        assert_eq!(
            transition_progress(&shell, output, crate::ui::SurfaceKind::WindowList),
            0.0
        );
        assert_eq!(
            shell
                .world()
                .get::<OutputStage>(output)
                .unwrap()
                .0
                .mode
                .kind(),
            crate::stage::StageKind::Single
        );
    }

    fn settle_window_list_close(shell: &mut Shell, output: Entity, update: &mut UpdateOutput) {
        for index in 0..=45 {
            shell.update(
                &FrameInput {
                    now: Duration::from_millis(index * 16),
                    ..FrameInput::default()
                },
                update,
            );
            if ui_surface_on_output(shell.world(), output, crate::ui::SurfaceKind::WindowList)
                .is_none()
            {
                break;
            }
        }
    }

    #[test]
    fn overview_thumbnails_stay_put_between_updates() {
        let (mut shell, output, _first, second) = overview_with_two_windows();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let idle_before = shell
            .world()
            .resource::<crate::ops::LayoutStats>()
            .thumbnail_updates;
        for _ in 0..3 {
            shell.update(&FrameInput::default(), &mut out);
            out.clear();
        }
        assert_eq!(
            shell
                .world()
                .resource::<crate::ops::LayoutStats>()
                .thumbnail_updates,
            idle_before
        );
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.redraw.is_empty(),
            "idle overview kept re-emitting thumbnail damage: {:?}",
            out.redraw
        );
        let thumb = shell
            .world()
            .get::<ThumbnailRect>(second)
            .map(|thumb| thumb.0)
            .expect("thumbnail");
        let center = Point::new(thumb.x + thumb.width * 0.5, thumb.y + thumb.height * 0.5);

        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Down,
            center,
            output,
            0,
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(shell.world().get::<ThumbnailRect>(second).is_some());
        assert!(matches!(
            shell
                .world()
                .get::<crate::policy::OutputGesture>(output)
                .unwrap()
                .kind,
            crate::policy::OutputGestureKind::Thumbnail(_)
        ));

        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Motion,
            Point::new(center.x + 20.0, center.y),
            output,
            16,
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(shell.world().get::<ThumbnailRect>(second).is_some());
        assert!(matches!(
            shell
                .world()
                .get::<crate::policy::OutputGesture>(output)
                .unwrap()
                .kind,
            crate::policy::OutputGestureKind::Thumbnail(_)
        ));
    }

    #[test]
    fn thumbnail_swipe_up_closes_window() {
        let (mut shell, output, _first, second) = overview_with_two_windows();
        let thumb = shell
            .world()
            .get::<ThumbnailRect>(second)
            .map(|thumb| thumb.0)
            .expect("thumbnail");
        let start = Point::new(thumb.x + thumb.width * 0.5, thumb.y + thumb.height * 0.5);
        let end = Point::new(start.x, start.y - thumb.height * 0.6);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Down,
            start,
            output,
            0,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Motion,
            end,
            output,
            200,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Up,
            end,
            output,
            400,
        ));
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::CloseWindow(window) if *window == second)),
            "swipe-up did not close the dragged thumbnail: {:?}",
            out.ops
        );
    }

    #[test]
    fn cancelling_a_title_drag_clears_the_snap_preview() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 240.0, 180.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 200.0, 240.0, 180.0));
        {
            let mut stage = shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap();
            stage.0.recents = vec![
                crate::stage::RecentItem::Single(first),
                crate::stage::RecentItem::Single(second),
            ];
        }
        let start = Point::new(150.0, 101.0);
        let edge = Point::new(2.0, 200.0);

        shell.send(owned_touch(
            0,
            crate::gesture::TouchPhase::Down,
            start,
            output,
            0,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(owned_touch(
            0,
            crate::gesture::TouchPhase::Motion,
            edge,
            output,
            16,
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell.world().get::<SnapPreview>(first).is_some(),
            "dragging to the edge did not create a snap preview"
        );

        shell.send(owned_touch(
            0,
            crate::gesture::TouchPhase::Cancel,
            edge,
            output,
            32,
        ));
        shell.update(&FrameInput::default(), &mut out);

        assert!(shell.world().get::<SnapPreview>(first).is_none());
        assert!(matches!(
            shell
                .world()
                .get::<crate::policy::OutputGesture>(output)
                .unwrap()
                .kind,
            crate::policy::OutputGestureKind::Idle
        ));
    }

    #[test]
    fn thumbnail_drag_to_left_edge_enters_split() {
        let (mut shell, output, first, second) = overview_with_two_windows();
        let thumb = shell
            .world()
            .get::<ThumbnailRect>(second)
            .map(|thumb| thumb.0)
            .expect("thumbnail");
        let start = Point::new(thumb.x + thumb.width * 0.5, thumb.y + thumb.height * 0.5);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Down,
            start,
            output,
            0,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let end = Point::new(10.0, start.y);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Motion,
            end,
            output,
            200,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Up,
            end,
            output,
            400,
        ));
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            matches!(
                &shell.world().get::<OutputStage>(output).unwrap().0.mode,
                crate::stage::StageMode::Split { first: left, second: right, .. }
                    if *left == second && *right == first
            ),
            "left-edge thumbnail drag did not split the two windows: {:?}",
            shell.world().get::<OutputStage>(output).unwrap().0.mode
        );
    }

    #[test]
    fn thumbnail_drag_to_right_edge_enters_split() {
        let (mut shell, output, first, second) = overview_with_two_windows();
        let thumb = shell
            .world()
            .get::<ThumbnailRect>(second)
            .map(|thumb| thumb.0)
            .expect("thumbnail");
        let start = Point::new(thumb.x + thumb.width * 0.5, thumb.y + thumb.height * 0.5);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Down,
            start,
            output,
            0,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let area = shell.world().get::<WorkArea>(output).unwrap().0;
        let end = Point::new(area.x + area.width - 10.0, start.y);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Motion,
            end,
            output,
            200,
        ));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Up,
            end,
            output,
            400,
        ));
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            matches!(
                &shell.world().get::<OutputStage>(output).unwrap().0.mode,
                crate::stage::StageMode::Split { first: left, second: right, .. }
                    if *left == first && *right == second
            ),
            "right-edge thumbnail drag did not split the two windows: {:?}",
            shell.world().get::<OutputStage>(output).unwrap().0.mode
        );
    }

    #[test]
    fn brightness_key_updates_status_and_dbus() {
        let (mut shell, _output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .backlight
            .percent = 1.0;
        shell.send(crate::policy::SystemMsg::BrightnessKey {
            up: false,
            pressed: true,
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let status = shell.world().resource::<crate::system::SystemStatus>();
        assert!(
            (status.backlight.percent - 0.95).abs() < 1e-6,
            "backlight was {}; ops: {:?}",
            status.backlight.percent,
            out.ops
        );
        assert!(out.ops.iter().any(|op| matches!(
            op,
            Op::Dbus(crate::ops::DbusRequest::SetBrightness(value))
                if (*value as f64 - 0.95).abs() < 1e-6
        )));
    }

    #[test]
    fn volume_and_brightness_steps_come_from_config() {
        let (mut shell, _output) = output_shell();
        let mut config = nekoland_config::Config::default();
        config.power.volume_step = 0.1;
        config.power.brightness_step = 0.08;
        shell
            .app
            .world_mut()
            .insert_resource(crate::ShellConfig(config));
        {
            let mut status = shell
                .app
                .world_mut()
                .resource_mut::<crate::system::SystemStatus>();
            status.volume.percent = 0.5;
            status.backlight.percent = 0.5;
        }
        shell.send(crate::policy::SystemMsg::VolumeKey {
            up: true,
            pressed: true,
        });
        shell.send(crate::policy::SystemMsg::BrightnessKey {
            up: true,
            pressed: true,
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let status = shell.world().resource::<crate::system::SystemStatus>();
        assert!((status.volume.percent - 0.6).abs() < 1e-6);
        assert!((status.backlight.percent - 0.58).abs() < 1e-6);
    }

    #[test]
    fn mute_key_toggles_mute_and_dbus() {
        let (mut shell, _output) = output_shell();
        shell.send(crate::policy::SystemMsg::MuteKey { pressed: true });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .volume
                .muted
        );
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::Dbus(crate::ops::DbusRequest::ToggleMute)))
        );
    }

    #[test]
    fn wifi_toggle_waits_for_the_backend_confirmation() {
        let (mut shell, _output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .network
            .enabled = true;
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::ToggleWifi,
        });
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .network
                .enabled,
            "the toggle must not flip the visible state before D-Bus accepts it"
        );
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::Dbus(crate::ops::DbusRequest::SetWifi(false))))
        );
    }

    #[test]
    fn bluetooth_toggle_waits_for_the_backend_confirmation() {
        let (mut shell, _output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .bluetooth
            .enabled = true;
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::ToggleBluetooth,
        });
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .bluetooth
                .enabled,
            "the toggle must not flip the visible state before BlueZ accepts it"
        );
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::Dbus(crate::ops::DbusRequest::SetBluetooth(false))))
        );
    }

    fn with_ui_surface(kind: crate::ui::SurfaceKind) -> (Shell, Entity, Entity) {
        let (mut shell, output) = output_shell();
        let entity = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiSurface {
                output,
                kind,
                rect: Rect::new(0.0, 0.0, 800.0, 600.0),
                density: crate::ui::Density::Comfortable,
                opened_by: InputKind::Keyboard,
            })
            .id();
        (shell, output, entity)
    }

    const ESCAPE: u32 = 0xff1b;

    #[test]
    fn escape_routes_to_top_bar_menu() {
        let (mut shell, _output, entity) = with_ui_surface(crate::ui::SurfaceKind::Menu(
            crate::ui::TopBarMenuKind::System,
        ));
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::TopBarMenu>()
            .open = Some(crate::ui::TopBarMenuKind::System);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(entity)
        );
    }

    #[test]
    fn alt_tab_is_owned_only_while_switcher_stays_bound() {
        let (mut shell, _output) = output_shell();
        assert_eq!(
            shell.key_owner(
                0xff09,
                KeyModifiers {
                    alt: true,
                    ..KeyModifiers::default()
                }
            ),
            KeyOwner::Switcher
        );
        // 05 §5: `"Alt+Tab" = "none"` releases the key again.
        let mut config = nekoland_config::Config::default();
        config.bindings.remove("Alt+Tab");
        shell.app.world_mut().resource_mut::<crate::ShellConfig>().0 = config;
        assert_eq!(
            shell.key_owner(
                0xff09,
                KeyModifiers {
                    alt: true,
                    ..KeyModifiers::default()
                }
            ),
            KeyOwner::Client
        );
        // Rebinding it to another action also releases the hard-coded path.
        let mut config = nekoland_config::Config::default();
        config.bindings.insert(
            "Alt+Tab".to_owned(),
            nekoland_config::BuiltinBinding::WindowList.into(),
        );
        shell.app.world_mut().resource_mut::<crate::ShellConfig>().0 = config;
        assert_eq!(
            shell.key_owner(
                0xff09,
                KeyModifiers {
                    alt: true,
                    ..KeyModifiers::default()
                }
            ),
            KeyOwner::Client
        );
    }

    #[test]
    fn super_release_is_owned_by_the_active_switcher() {
        let (mut shell, _output) = output_shell();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::switcher::Switcher>()
            .active = true;
        assert_eq!(
            shell.key_owner(0xffeb, KeyModifiers::default()),
            KeyOwner::Switcher
        );
    }

    #[test]
    fn escape_routes_to_control_center() {
        let (mut shell, _output, entity) = with_ui_surface(crate::ui::SurfaceKind::ControlCenter);
        {
            let mut panel = shell.app.world_mut().resource_mut::<crate::ControlCenter>();
            panel.open = true;
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(entity)
        );
    }

    #[test]
    fn internal_text_field_routes_keys_to_its_surface() {
        let (mut shell, _output, surface) = with_ui_surface(crate::ui::SurfaceKind::ControlCenter);
        {
            let mut panel = shell.app.world_mut().resource_mut::<crate::ControlCenter>();
            panel.open = true;
        }
        shell
            .app
            .world_mut()
            .resource_mut::<crate::focus::KeyboardFocus>()
            .0 = crate::focus::FocusTarget::Internal;
        let field = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiTextField {
                key: "network-password:test".to_owned(),
                value: String::new(),
                secret: true,
                placeholder: String::new(),
            })
            .id();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::InternalFocus>()
            .0 = Some(field);

        assert_eq!(
            shell.key_owner(0x70, KeyModifiers::default()),
            KeyOwner::Ui(surface)
        );
        assert_eq!(
            shell.key_owner(0xff51, KeyModifiers::default()),
            KeyOwner::Ui(surface)
        );
    }

    #[test]
    fn opening_launchpad_clears_internal_text_focus_and_password_osk() {
        let (mut shell, output, _surface) = with_ui_surface(crate::ui::SurfaceKind::ControlCenter);
        {
            let mut panel = shell.app.world_mut().resource_mut::<crate::ControlCenter>();
            panel.open = true;
            panel.page = crate::system::QuickPage::Network;
        }
        let field = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiTextField {
                key: "network-password:test".to_owned(),
                value: String::new(),
                secret: true,
                placeholder: String::new(),
            })
            .id();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::InternalFocus>()
            .0 = Some(field);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::osk::Osk>()
            .internal_activated(true);

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Touch,
            action: crate::ui::UiAction::OpenLaunchpad,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        assert_eq!(
            shell
                .app
                .world()
                .resource::<crate::system::InternalFocus>()
                .0,
            None,
            "opening Launchpad must drop the internal text field focus"
        );
        assert!(
            !shell.app.world().resource::<crate::osk::Osk>().visible,
            "opening Launchpad must not leave the password OSK visible"
        );
    }

    #[test]
    fn closing_the_wifi_menu_releases_internal_text_focus_and_osk() {
        let (mut shell, output, _surface) = with_ui_surface(crate::ui::SurfaceKind::Menu(
            crate::ui::TopBarMenuKind::Wifi,
        ));
        {
            let mut menu = shell
                .app
                .world_mut()
                .resource_mut::<crate::ui::TopBarMenu>();
            menu.open = Some(crate::ui::TopBarMenuKind::Wifi);
        }
        let field = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiTextField {
                key: "network-password:test".to_owned(),
                value: String::new(),
                secret: true,
                placeholder: String::new(),
            })
            .id();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::InternalFocus>()
            .0 = Some(field);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::osk::Osk>()
            .internal_activated(true);

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Touch,
            action: crate::ui::UiAction::CloseTopBarMenu,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        assert_eq!(
            shell
                .app
                .world()
                .resource::<crate::system::InternalFocus>()
                .0,
            None,
            "closing the Wi-Fi menu must drop the internal text field focus"
        );
        assert!(
            !shell.app.world().resource::<crate::osk::Osk>().visible,
            "closing the Wi-Fi menu must hide the password OSK"
        );
    }

    #[test]
    fn consuming_a_banner_clears_it_and_disarms_the_hide_timer() {
        let (mut shell, output) = output_shell();
        let notification = crate::system::Notification {
            id: 7,
            app_name: "test".to_owned(),
            summary: "banner".to_owned(),
            body: String::new(),
            urgency: 1,
            actions: vec!["default".to_owned(), "Open".to_owned()],
            received: Duration::ZERO,
        };
        {
            let world = shell.app.world_mut();
            world
                .resource_mut::<crate::system::NotificationCenter>()
                .items
                .push(notification.clone());
            let mut banner = world.resource_mut::<crate::system::NotificationBanner>();
            banner.visible = true;
            banner.output = Some(output);
            banner.notification = Some(notification);
        }
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Touch,
            action: crate::ui::UiAction::NotificationDefault(7),
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let world = shell.app.world();
        let banner = world.resource::<crate::system::NotificationBanner>();
        assert!(!banner.visible);
        assert_eq!(banner.notification, None);
        assert!(
            out.ops.contains(&crate::ops::Op::DisarmTimer(
                crate::ops::TimerKey::NotificationHide
            )),
            "default action did not disarm the banner timer: {:?}",
            out.ops
        );
    }

    #[test]
    fn escape_routes_to_power_dialog() {
        let (mut shell, output, entity) = with_ui_surface(crate::ui::SurfaceKind::PowerDialog);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .open = true;
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::PowerMenu>()
            .output = Some(output);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(entity)
        );
    }

    #[test]
    fn escape_uses_surface_layer_when_power_dialog_and_menu_are_both_open() {
        let (mut shell, output, _menu) = with_ui_surface(crate::ui::SurfaceKind::Menu(
            crate::ui::TopBarMenuKind::System,
        ));
        let power = shell
            .app
            .world_mut()
            .spawn(crate::ui::UiSurface {
                output,
                kind: crate::ui::SurfaceKind::PowerDialog,
                rect: Rect::new(200.0, 150.0, 400.0, 300.0),
                density: crate::ui::Density::Comfortable,
                opened_by: InputKind::Keyboard,
            })
            .id();
        {
            let world = shell.app.world_mut();
            world.resource_mut::<crate::ui::TopBarMenu>().open =
                Some(crate::ui::TopBarMenuKind::System);
            world.resource_mut::<crate::ui::PowerMenu>().open = true;
            world.resource_mut::<crate::ui::PowerMenu>().output = Some(output);
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(power)
        );
    }

    #[test]
    fn escape_routes_to_notification_center_and_switcher() {
        let (mut shell, _output, notifications) =
            with_ui_surface(crate::ui::SurfaceKind::NotificationCenter);
        {
            let mut panel = shell
                .app
                .world_mut()
                .resource_mut::<crate::system::NotificationPanel>();
            panel.open = true;
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(notifications)
        );

        let (mut shell, _output, _switcher) = with_ui_surface(crate::ui::SurfaceKind::Switcher);
        {
            let mut state = shell
                .app
                .world_mut()
                .resource_mut::<crate::switcher::Switcher>();
            state.active = true;
            state.show();
        }
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Switcher
        );
    }

    #[test]
    fn escape_routes_to_launchpad() {
        let (mut shell, _output, entity) = with_ui_surface(crate::ui::SurfaceKind::Launchpad);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::apps::Launchpad>()
            .open = true;
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(entity)
        );
    }

    #[test]
    fn escape_routes_to_window_list() {
        let (mut shell, output, entity) = with_ui_surface(crate::ui::SurfaceKind::WindowList);
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .show_overview();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::components::WindowListState>()
            .open = true;
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Ui(entity)
        );
    }

    #[test]
    fn overview_window_list_owns_touch_before_stage() {
        let (shell, output, _first, _second) = overview_with_two_windows();
        let window_list = shell
            .app
            .world()
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .and_then(|mut query| {
                query
                    .iter(shell.world())
                    .find(|(_, surface)| surface.kind == crate::ui::SurfaceKind::WindowList)
                    .map(|(entity, _)| entity)
            })
            .expect("overview did not create a window list surface");
        assert_eq!(
            shell.touch_owner(output, Point::new(400.0, 300.0), 0),
            TouchOwner::Ui(window_list)
        );
    }

    #[test]
    fn escape_cancels_switcher() {
        let (mut shell, _output, _entity) = with_ui_surface(crate::ui::SurfaceKind::Switcher);
        {
            let mut switcher = shell
                .app
                .world_mut()
                .resource_mut::<crate::switcher::Switcher>();
            switcher.active = true;
            switcher.show();
        }
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Switcher
        );
        shell.send(crate::policy::KeyPress {
            keysym: ESCAPE,
            pressed: true,
            shift: false,
            alt: false,
            ctrl: false,
            logo: false,
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(!shell.world().resource::<crate::switcher::Switcher>().active);
    }

    #[test]
    fn escape_with_no_internal_surface_goes_to_client() {
        let (shell, _output) = output_shell();
        assert_eq!(
            shell.key_owner(ESCAPE, KeyModifiers::default()),
            KeyOwner::Client
        );
    }

    #[test]
    fn pointer_at_top_edge_arms_and_disarms_dwell() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 800.0, 600.0));
        shell
            .app
            .world_mut()
            .entity_mut(window)
            .insert(WantsFullscreen(true));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        shell.send(crate::policy::PointerAt {
            output,
            pos: Point::new(400.0, 3.0),
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let armed = shell
            .app
            .world()
            .resource::<crate::policy::TopEdgeDwellArmed>()
            .0;
        assert!(
            out.ops.iter().any(|op| matches!(
                op,
                Op::ArmTimer(TimerKey::TopEdgeDwell, duration)
                    if *duration == Duration::from_millis(500)
            )),
            "ops: {:?}, armed: {armed}",
            out.ops
        );
        shell.send(crate::policy::PointerAt {
            output,
            pos: Point::new(400.0, 200.0),
        });
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::DisarmTimer(TimerKey::TopEdgeDwell)))
        );
    }

    #[test]
    fn update_sets_clock_and_releases_ops() {
        let mut shell = shell();
        let mut out = UpdateOutput::default();
        shell.update(
            &FrameInput {
                now: Duration::from_millis(5),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert_eq!(shell.clock(), Duration::from_millis(5));
        assert!(out.ops.is_empty());
    }

    #[test]
    fn update_clears_every_reused_output_field() {
        let mut shell = shell();
        let mut out = UpdateOutput {
            configures: vec![Configure {
                entity: Entity::PLACEHOLDER,
                size: Size::new(1.0, 2.0),
                states: TargetStates::default(),
                decoration: Decoration::default(),
                bounds: Size::new(3.0, 4.0),
            }],
            outputs: vec![OutputChange {
                entity: Entity::PLACEHOLDER,
                transform: None,
                scale: None,
            }],
            redraw: vec![Entity::PLACEHOLDER],
            ops: vec![Op::CloseWindow(Entity::PLACEHOLDER)],
            transaction: Some(crate::ops::PendingTransaction {
                output: Some(Entity::PLACEHOLDER),
                reason: Some("stale".to_owned()),
                output_transform: None,
            }),
        };
        shell.update(&FrameInput::default(), &mut out);
        assert!(out.configures.is_empty());
        assert!(out.outputs.is_empty());
        assert!(out.redraw.is_empty());
        assert!(out.ops.is_empty());
        assert_eq!(out.transaction, None);
    }

    #[test]
    fn idle_update_does_no_layout_work() {
        let mut shell = shell();
        let _output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        for _ in 0..4 {
            shell.update(&FrameInput::default(), &mut out);
        }
        let stats = *shell.world().resource::<crate::ops::LayoutStats>();
        assert_eq!(stats.last_updates, 0);
    }

    fn layout_window(
        shell: &mut Shell,
        output: Entity,
        parent: Option<Entity>,
        target: Rect,
        canvas: Option<Rect>,
    ) -> Entity {
        let window = shell.spawn_window();
        let mut entity = shell.app.world_mut().entity_mut(window);
        entity.remove::<Unmapped>().insert((
            OnOutput(output),
            LayoutRect(target),
            TargetRect(target),
        ));
        if let Some(parent) = parent {
            entity.insert(ParentWindow(parent));
        }
        if let Some(canvas) = canvas {
            entity.insert(CanvasRect(canvas));
        }
        window
    }

    fn update_until_layout_idle(shell: &mut Shell) {
        let mut idle_rounds = 0;
        for _ in 0..12 {
            shell.update(&FrameInput::default(), &mut UpdateOutput::default());
            let stats = *shell.world().resource::<crate::ops::LayoutStats>();
            if stats.last_updates == 0 {
                idle_rounds += 1;
                if idle_rounds == 2 {
                    return;
                }
            } else {
                idle_rounds = 0;
            }
        }
        panic!("layout did not converge");
    }

    #[test]
    fn child_layout_tracks_parent_without_repeating() {
        for child_count in [1, 100] {
            let (mut shell, output) = output_shell();
            let parent_canvas = Rect::new(100.0, 80.0, 400.0, 300.0);
            let parent =
                layout_window(&mut shell, output, None, parent_canvas, Some(parent_canvas));
            let children = (0..child_count)
                .map(|_| {
                    let child = layout_window(
                        &mut shell,
                        output,
                        Some(parent),
                        Rect::new(0.0, 0.0, 200.0, 150.0),
                        None,
                    );
                    shell
                        .app
                        .world_mut()
                        .entity_mut(child)
                        .insert(ClientSize(Size::new(200.0, 150.0)));
                    child
                })
                .collect::<Vec<_>>();
            update_until_layout_idle(&mut shell);

            let moved = Rect::new(260.0, 150.0, 400.0, 300.0);
            shell
                .app
                .world_mut()
                .get_mut::<CanvasRect>(parent)
                .unwrap()
                .0 = moved;
            shell.update(&FrameInput::default(), &mut UpdateOutput::default());
            assert_eq!(shell.world().get::<TargetRect>(parent).unwrap().0, moved);
            let child_target = Rect::new(360.0, 225.0, 200.0, 150.0);
            for child in &children {
                assert_eq!(
                    shell.world().get::<TargetRect>(*child).unwrap().0,
                    child_target
                );
            }

            update_until_layout_idle(&mut shell);
            shell
                .app
                .world_mut()
                .entity_mut(children[0])
                .remove::<ParentWindow>();
            update_until_layout_idle(&mut shell);
            shell.update(&FrameInput::default(), &mut UpdateOutput::default());
            assert_eq!(
                shell
                    .world()
                    .resource::<crate::ops::LayoutStats>()
                    .last_updates,
                0
            );
        }
    }

    #[test]
    fn nested_dialogs_inherit_the_root_stage_activation() {
        let (mut shell, output) = output_shell();
        let parent = layout_window(
            &mut shell,
            output,
            None,
            Rect::new(100.0, 80.0, 400.0, 300.0),
            Some(Rect::new(100.0, 80.0, 400.0, 300.0)),
        );
        let child = layout_window(
            &mut shell,
            output,
            Some(parent),
            Rect::new(0.0, 0.0, 200.0, 150.0),
            None,
        );
        let grandchild = layout_window(
            &mut shell,
            output,
            Some(child),
            Rect::new(0.0, 0.0, 120.0, 90.0),
            None,
        );
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(parent);
        update_until_layout_idle(&mut shell);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        for window in [parent, child, grandchild] {
            let states = shell
                .world()
                .get::<TargetStates>(window)
                .copied()
                .expect("window states");
            assert!(
                states.activated && !states.suspended,
                "nested dialog did not inherit the root stage: {window:?} {states:?}"
            );
        }
        assert!(
            shell
                .world()
                .get::<TargetStates>(parent)
                .is_some_and(|states| states.maximized)
        );
        for window in [child, grandchild] {
            assert!(
                !shell
                    .world()
                    .get::<TargetStates>(window)
                    .is_some_and(|states| states.maximized),
                "child dialogs must not be marked maximized: {window:?}"
            );
        }
    }

    #[test]
    fn ui_action_closes_control_center_in_shell() {
        let mut shell = shell();
        let output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let surface = shell.app.world_mut().spawn(crate::ui::UiSurface {
            output,
            kind: crate::ui::SurfaceKind::ControlCenter,
            rect: Rect::new(0.0, 36.0, 320.0, 280.0),
            density: crate::ui::Density::Comfortable,
            opened_by: InputKind::Touch,
        });
        let entity = surface.id();
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: Some(entity),
            opened_by: InputKind::Touch,
            action: UiAction::ToggleControlCenter,
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let panel = shell
            .world()
            .get_resource::<crate::ControlCenter>()
            .copied()
            .unwrap();
        assert!(panel.open);
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::Dbus(crate::ops::DbusRequest::RefreshNetwork))),
            "opening the control center must refresh the network summary: {:?}",
            out.ops
        );
    }

    #[test]
    fn control_center_keyboard_focus_wraps_and_visibility_is_synced() {
        let (mut shell, output, entity) = with_ui_surface(crate::ui::SurfaceKind::ControlCenter);
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: Some(entity),
            opened_by: InputKind::Keyboard,
            action: UiAction::ToggleControlCenter,
        });
        shell.update(&FrameInput::default(), &mut out);
        let panel = *shell.world().resource::<crate::ControlCenter>();
        assert!(panel.open);
        assert!(panel.focus_visible);

        for focus in [1, 4, 0] {
            shell.send(crate::policy::UiActionMsg {
                output,
                surface: Some(entity),
                opened_by: InputKind::Keyboard,
                action: UiAction::ControlCenterFocus(focus),
            });
            shell.update(&FrameInput::default(), &mut out);
            let panel = *shell.world().resource::<crate::ControlCenter>();
            assert_eq!(panel.focus, focus);
            assert!(panel.focus_visible);
        }

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: Some(entity),
            opened_by: InputKind::Pointer,
            action: UiAction::ControlCenterFocusVisible(false),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            !shell
                .world()
                .resource::<crate::ControlCenter>()
                .focus_visible
        );
    }

    #[test]
    fn send_uses_the_public_message_path() {
        let mut shell = shell();
        shell.send(crate::policy::SystemMsg::TabletMode(true));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::components::InputDevices>()
                .tablet_mode
        );
    }

    #[test]
    fn sync_window_after_despawn_is_a_no_op() {
        let mut shell = shell();
        let output = shell.spawn_output(
            OutputInfo {
                name: "test".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: true,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let window = shell.spawn_window();
        shell.despawn(window);
        assert!(shell.world().get_entity(window).is_err());
        shell.sync_window(
            window,
            Some(output),
            Some("app"),
            Some("title"),
            None,
            None,
            None,
            ParentChange::Keep,
            None,
            true,
        );
    }

    #[test]
    fn sync_window_can_set_and_clear_the_icon_name() {
        let mut shell = shell();
        let window = shell.spawn_window();
        shell.sync_window(
            window,
            None,
            Some("app"),
            Some("title"),
            Some(Some("app-icon".to_owned())),
            None,
            None,
            ParentChange::Keep,
            None,
            false,
        );
        assert_eq!(
            shell
                .world()
                .get::<AppInfo>(window)
                .and_then(|info| info.icon.as_deref()),
            Some("app-icon")
        );

        shell.sync_window(
            window,
            None,
            Some("app"),
            Some("title"),
            Some(None),
            None,
            None,
            ParentChange::Keep,
            None,
            false,
        );
        assert_eq!(
            shell
                .world()
                .get::<AppInfo>(window)
                .and_then(|info| info.icon.as_deref()),
            None
        );
    }

    #[test]
    fn sync_window_without_icon_keeps_metadata_change_tracking_exact() {
        let mut shell = shell();
        let window = shell.spawn_window();
        shell.sync_window(
            window,
            None,
            Some("app"),
            Some("title"),
            Some(Some("app-icon".to_owned())),
            None,
            None,
            ParentChange::Keep,
            None,
            false,
        );
        let before = shell
            .world()
            .get::<AppInfo>(window)
            .cloned()
            .expect("window has AppInfo");
        shell.sync_window(
            window,
            None,
            Some("app"),
            Some("title"),
            None,
            None,
            None,
            ParentChange::Keep,
            None,
            false,
        );
        assert_eq!(shell.world().get::<AppInfo>(window), Some(&before));
    }

    #[test]
    fn despawn_moves_windows_to_the_remaining_output() {
        let mut shell = shell();
        let output = |name: &str| OutputInfo {
            name: name.to_owned(),
            make: String::new(),
            model: String::new(),
            size_mm: (0, 0),
            internal: false,
            enabled: true,
        };
        let mode = OutputMode {
            size_px: Size::new(800.0, 600.0),
            refresh_mhz: 60_000,
            scale: crate::geometry::Scale120::default(),
            transform: nekoland_config::Transform::Normal,
        };
        let left = shell.spawn_output(output("left"), mode, Point::ZERO);
        let right = shell.spawn_output(
            output("right"),
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::new(800.0, 0.0),
        );
        let window = shell.spawn_window();
        shell.sync_window(
            window,
            Some(left),
            Some(""),
            Some(""),
            None,
            None,
            None,
            ParentChange::Keep,
            None,
            false,
        );
        shell.send(crate::policy::ClientMsg::Mapped(window));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);

        shell.despawn(left);
        shell.update(&FrameInput::default(), &mut out);

        assert!(shell.world().get_entity(left).is_err());
        assert_eq!(
            shell.world().get::<OnOutput>(window).map(|on| on.0),
            Some(right)
        );
    }

    #[test]
    fn disabling_several_outputs_moves_windows_to_a_surviving_one() {
        // 06 §10: when two of three outputs are disabled in one reload, the
        // first disable must not migrate its windows to the output that is
        // about to be removed.
        let mut shell = shell();
        let output = |name: &str| OutputInfo {
            name: name.to_owned(),
            make: String::new(),
            model: String::new(),
            size_mm: (0, 0),
            internal: false,
            enabled: true,
        };
        let mode = || OutputMode {
            size_px: Size::new(800.0, 600.0),
            refresh_mhz: 60_000,
            scale: crate::geometry::Scale120::default(),
            transform: nekoland_config::Transform::Normal,
        };
        let first = shell.spawn_output(output("left"), mode(), Point::ZERO);
        let second = shell.spawn_output(output("middle"), mode(), Point::new(800.0, 0.0));
        let third = shell.spawn_output(output("right"), mode(), Point::new(1600.0, 0.0));
        let on_first = canvas_window(&mut shell, first, Rect::new(40.0, 40.0, 300.0, 200.0));
        let on_second = canvas_window(&mut shell, second, Rect::new(40.0, 40.0, 300.0, 200.0));
        // Windows must be in the stage MRU for `despawn` to find and migrate
        // them, so map them through the normal client flow first.
        for (window, output) in [(on_first, first), (on_second, second)] {
            shell.send(crate::policy::ClientMsg::Mapped(window));
            let mut out = UpdateOutput::default();
            shell.update(&FrameInput::default(), &mut out);
            assert_eq!(
                shell.world().get::<OnOutput>(window).map(|on| on.0),
                Some(output)
            );
        }
        let mut config = nekoland_config::Config::default();
        for name in ["left", "middle"] {
            config.output.outputs.insert(
                name.to_owned(),
                nekoland_config::OutputSettings {
                    enabled: false,
                    ..nekoland_config::OutputSettings::default()
                },
            );
        }
        shell
            .app
            .world_mut()
            .insert_resource(crate::ShellConfig(config.clone()));
        // With the config marking two outputs off, the shell must migrate
        // everything to the one that survives before despawning them (06 §10).
        shell.despawn(first);
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell.world().get::<OnOutput>(on_first).map(|on| on.0),
            Some(third),
            "a window from the first disabled output must move to the surviving one"
        );
        // The second output still holds its own window when it is removed.
        shell.despawn(second);
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell.world().get::<OnOutput>(on_second).map(|on| on.0),
            Some(third)
        );
    }

    #[test]
    fn moving_a_parent_output_moves_its_descendant_tree() {
        let (mut shell, first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(800.0, 600.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::ZERO,
        );
        let parent = canvas_window(&mut shell, first, Rect::new(40.0, 40.0, 420.0, 320.0));
        let child = canvas_window(&mut shell, first, Rect::new(120.0, 120.0, 240.0, 180.0));
        let grandchild = canvas_window(&mut shell, first, Rect::new(180.0, 180.0, 120.0, 90.0));
        for (window, rect) in [
            (parent, Rect::new(40.0, 40.0, 420.0, 320.0)),
            (child, Rect::new(120.0, 120.0, 240.0, 180.0)),
            (grandchild, Rect::new(180.0, 180.0, 120.0, 90.0)),
        ] {
            shell
                .app
                .world_mut()
                .entity_mut(window)
                .insert(TargetRect(rect));
        }
        shell
            .app
            .world_mut()
            .entity_mut(child)
            .insert(ParentWindow(parent));
        shell
            .app
            .world_mut()
            .entity_mut(grandchild)
            .insert(ParentWindow(child));
        {
            let stage = &mut shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(first)
                .unwrap()
                .0;
            stage.recents = vec![
                crate::stage::RecentItem::Single(child),
                crate::stage::RecentItem::Single(parent),
            ];
        }
        shell.send(crate::policy::StageCmd::MoveToOutput {
            window: parent,
            output: second,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        for window in [parent, child, grandchild] {
            assert_eq!(
                shell.world().get::<OnOutput>(window).map(|output| output.0),
                Some(second),
                "the whole ParentWindow subtree must follow its root"
            );
        }
        assert_eq!(shell.visible_window_order(first), Vec::<Entity>::new());
        assert_eq!(
            shell.visible_window_order(second),
            vec![parent, child, grandchild]
        );
        assert!(
            !shell
                .world()
                .get::<OutputStage>(first)
                .unwrap()
                .0
                .recents
                .iter()
                .any(|item| item.contains(child)),
            "a moved descendant must not remain in the old stage's MRU"
        );
        let target = shell
            .world()
            .get::<TargetRect>(child)
            .map(|rect| rect.0)
            .expect("child target");
        let parent_target = shell
            .world()
            .get::<TargetRect>(parent)
            .map(|rect| rect.0)
            .expect("parent target");
        assert!(
            target.x >= parent_target.x
                && target.y >= parent_target.y
                && target.x + target.width <= parent_target.x + parent_target.width
                && target.y + target.height <= parent_target.y + parent_target.height,
            "child must be laid out inside the moved parent on the target output: {target:?} vs {parent_target:?}"
        );
    }

    fn app_window(shell: &mut Shell, output: Entity, app_id: &str, stacking: u32) -> Entity {
        let window = canvas_window(
            shell,
            output,
            Rect::new(stacking as f64, 100.0, 300.0, 200.0),
        );
        shell.app.world_mut().entity_mut(window).insert((
            AppInfo {
                app_id: app_id.to_owned(),
                title: app_id.to_owned(),
                icon: None,
            },
            Stacking(stacking),
            TargetStates {
                activated: true,
                ..TargetStates::default()
            },
        ));
        window
    }

    #[test]
    fn front_window_and_app_queries_follow_the_stage() {
        let (mut shell, output) = output_shell();
        let first = app_window(&mut shell, output, "first", 1);
        let second = app_window(&mut shell, output, "second", 2);
        assert_eq!(shell.front_window(output), Some(second));
        assert_eq!(shell.windows_for_app(output, "first"), vec![first]);

        shell.send(crate::policy::StageCmd::Split {
            output,
            first,
            second,
            ratio: crate::stage::Ratio::ONE_HALF,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.front_window(output), Some(first));
        assert_eq!(shell.windows_for_app(output, "second"), vec![second]);

        shell.send(crate::policy::StageCmd::FocusSide {
            output,
            side: crate::stage::Side::Second,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.front_window(output), Some(second));

        shell.send(crate::policy::StageCmd::ShowOverview { output });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.front_window(output), None);
        assert!(shell.windows_for_app(output, "first").is_empty());
    }

    #[test]
    fn window_menu_request_keeps_the_single_and_split_stage() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 40.0, 300.0, 200.0));
        {
            let stage = &mut shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0;
            stage.activate_single(first);
        }
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(window) if window == first
        ));
        shell.send(crate::policy::ClientMsg::WindowMenuRequest {
            window: first,
            pos: Point::ZERO,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(window) if window == first
        ));

        shell.send(crate::policy::StageCmd::Split {
            output,
            first,
            second,
            ratio: crate::stage::Ratio::ONE_HALF,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        shell.send(crate::policy::ClientMsg::WindowMenuRequest {
            window: second,
            pos: Point::ZERO,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Split { .. }
        ));
    }

    #[test]
    fn window_menu_keeps_the_target_it_was_opened_for() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 40.0, 300.0, 200.0));
        shell.send(crate::policy::ClientMsg::WindowMenuRequest {
            window: first,
            pos: Point::new(120.0, 18.0),
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, Some(crate::ui::TopBarMenuKind::Window));
        assert_eq!(menu.opened_by, InputKind::Pointer);
        assert_eq!(menu.target, Some(first));
        assert_eq!(menu.anchor, Some(Point::new(160.0, 58.0)));

        shell
            .app
            .world_mut()
            .get_mut::<crate::components::Stacking>(second)
            .unwrap()
            .0 = 99;
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.front_window(output), Some(second));
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.target, Some(first));

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action: UiAction::CloseTopBarMenu,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, None);
        assert_eq!(menu.target, None);
        assert_eq!(menu.anchor, None);
        let kind = crate::ui::SurfaceKind::Menu(crate::ui::TopBarMenuKind::Window);
        let surface = ui_surface_on_output(shell.world(), output, kind).unwrap();
        assert!(
            !shell
                .world()
                .get::<crate::ui::UiTransition>(surface)
                .unwrap()
                .logical_open
        );
    }

    #[test]
    fn closing_menu_fades_out_then_removes_its_surface() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ui::TopBarMenu>()
            .set(Some(crate::ui::TopBarMenuKind::System), InputKind::Pointer);
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        let kind = crate::ui::SurfaceKind::Menu(crate::ui::TopBarMenuKind::System);
        let entity = ui_surface_on_output(shell.world(), output, kind).unwrap();
        assert_eq!(transition_progress(&shell, output, kind), 1.0);
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action: UiAction::CloseTopBarMenu,
        });
        shell.update(&FrameInput::default(), &mut out);
        let menu = shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, None);
        assert!(
            !shell
                .world()
                .get::<crate::ui::UiTransition>(entity)
                .unwrap()
                .logical_open
        );
        for index in 1..=8u64 {
            shell.update(
                &FrameInput {
                    now: Duration::from_millis(index * 16),
                    ..FrameInput::default()
                },
                &mut out,
            );
            if index == 3 {
                let opacity = transition_progress(&shell, output, kind) as f32;
                assert!(
                    (opacity - 0.52).abs() < 0.02,
                    "menu fade should be linear and half done at 48 ms, got {opacity}"
                );
                let surface_opacity = shell
                    .world()
                    .try_query::<(Entity, &crate::ui::UiSurface)>()
                    .and_then(|mut query| {
                        query
                            .iter(shell.world())
                            .find(|(_, surface)| {
                                matches!(surface.kind, crate::ui::SurfaceKind::Menu(_))
                            })
                            .map(|(entity, _)| entity)
                    })
                    .and_then(|entity| {
                        shell
                            .world()
                            .get::<crate::components::UiOpacity>(entity)
                            .copied()
                    })
                    .expect("menu surface while fading");
                assert!(
                    (surface_opacity.0 - opacity).abs() < 0.001,
                    "menu UiOpacity must follow the fade: {surface_opacity:?} vs {opacity}"
                );
            }
        }
        assert!(
            shell
                .world()
                .get::<crate::ui::UiTransition>(entity)
                .is_none()
        );
        assert!(
            shell
                .world()
                .try_query::<&crate::ui::UiSurface>()
                .is_some_and(|mut q| {
                    q.iter(shell.world())
                        .all(|surface| !matches!(surface.kind, crate::ui::SurfaceKind::Menu(_)))
                })
        );
    }

    #[test]
    fn removing_a_title_bar_queues_the_output_in_the_same_update() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 400.0, 300.0));
        shell.sync_window(
            window,
            Some(output),
            Some("test"),
            Some("test"),
            None,
            Some(Size::new(400.0, 300.0)),
            None,
            ParentChange::Keep,
            Some(WantsDecoration::Server),
            true,
        );
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .try_query::<&crate::ui::UiSurface>()
                .is_some_and(|mut query| {
                    query.iter(shell.world()).any(|surface| {
                        matches!(
                            surface.kind,
                            crate::ui::SurfaceKind::TitleBar(candidate) if candidate == window
                        )
                    })
                }),
            "server decoration must create a title bar surface"
        );
        out.clear();

        shell.sync_window(
            window,
            Some(output),
            Some("test"),
            Some("test"),
            None,
            Some(Size::new(400.0, 300.0)),
            None,
            ParentChange::Keep,
            Some(WantsDecoration::Client),
            true,
        );
        shell.update(&FrameInput::default(), &mut out);

        assert!(
            out.redraw.contains(&output),
            "removing the title bar must queue its output: {:?}",
            out.redraw
        );
        assert!(
            shell
                .world()
                .try_query::<&crate::ui::UiSurface>()
                .is_some_and(|mut query| {
                    query.iter(shell.world()).all(|surface| {
                        !matches!(
                            surface.kind,
                            crate::ui::SurfaceKind::TitleBar(candidate) if candidate == window
                        )
                    })
                }),
            "client decoration must remove the title bar surface"
        );
    }

    #[test]
    fn clearing_a_parent_restores_the_title_bar_surface() {
        let (mut shell, output) = output_shell();
        // A real toplevel gets its layout components from the first
        // configure; build that state directly so the test focuses on the
        // parent edge instead of the map sequence.
        let parent = layout_window(
            &mut shell,
            output,
            None,
            Rect::new(40.0, 40.0, 500.0, 400.0),
            None,
        );
        let child = layout_window(
            &mut shell,
            output,
            Some(parent),
            Rect::new(160.0, 140.0, 200.0, 150.0),
            None,
        );
        shell
            .app
            .world_mut()
            .entity_mut(child)
            .insert((WantsDecoration::Server, Decoration::Server));
        update_until_layout_idle(&mut shell);
        assert!(
            !has_title_bar(&shell, output, child),
            "a parented window must not draw its own title bar"
        );

        shell
            .app
            .world_mut()
            .entity_mut(child)
            .remove::<ParentWindow>();
        update_until_layout_idle(&mut shell);
        assert!(
            has_title_bar(&shell, output, child),
            "clearing ParentWindow must bring the server title bar back"
        );
    }

    fn has_title_bar(shell: &Shell, output: Entity, window: Entity) -> bool {
        shell
            .world()
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .is_some_and(|mut query| {
                query.iter(shell.world()).any(|(_, surface)| {
                    surface.output == output
                        && matches!(
                            surface.kind,
                            crate::ui::SurfaceKind::TitleBar(candidate) if candidate == window
                        )
                })
            })
    }

    #[test]
    fn control_center_close_settles_on_the_frame_clock() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::ToggleControlCenter,
        });
        shell.update(&FrameInput::default(), &mut out);
        let kind = crate::ui::SurfaceKind::ControlCenter;
        snap_open_transition(&mut shell, output, kind);
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::CloseControlCenter,
        });
        shell.update(&FrameInput::default(), &mut out);
        let mut progress = 1.0;
        for index in 1..=40u64 {
            let frame = FrameInput {
                now: Duration::from_millis(index * 16),
                ..FrameInput::default()
            };
            shell.update(&frame, &mut out);
            progress = transition_progress(&shell, output, kind);
        }
        assert!(progress < 0.01, "control center did not settle: {progress}");
    }

    #[test]
    fn near_zero_control_center_exit_releases_focus_and_surface_in_one_update() {
        use crate::{
            focus::{FocusTarget, KeyboardFocus},
            policy::{UiActionMsg, UiMotionCmd},
            ui::SurfaceKind::ControlCenter,
        };

        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(0.0, 40.0, 800.0, 560.0));
        let panel_action = |action| UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Touch,
            action,
        };
        let mut update = UpdateOutput::default();
        for progress in [0.0001, 0.001, 0.0019] {
            shell.send(panel_action(UiAction::ToggleControlCenter));
            shell.send(UiMotionCmd::Track {
                output,
                kind: ControlCenter,
                progress,
            });
            shell.update(&FrameInput::default(), &mut update);
            let entity = ui_surface_on_output(shell.world(), output, ControlCenter).unwrap();
            assert_eq!(transition_progress(&shell, output, ControlCenter), progress);
            assert_eq!(
                shell.world().resource::<KeyboardFocus>().0,
                FocusTarget::Internal
            );

            shell.send(panel_action(UiAction::CloseControlCenter));
            shell.update(&FrameInput::default(), &mut update);
            assert!(shell.world().get_entity(entity).is_err());
            assert_eq!(
                shell.world().resource::<KeyboardFocus>().0,
                FocusTarget::Window(window)
            );
            assert!(update.redraw.contains(&output));
            shell.update(&FrameInput::default(), &mut update);
            assert!(update.redraw.is_empty());
        }
    }

    #[test]
    fn control_center_samples_its_first_presentation_and_goes_quiet_after_exit() {
        use crate::ui::SurfaceKind::ControlCenter;

        let (mut shell, output) = output_shell();
        let mut update = UpdateOutput::default();
        let frame = |ms| FrameInput {
            now: Duration::from_millis(ms),
            next_present: vec![(output, Duration::from_millis(ms + 16))],
        };
        let panel_action = |action| crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action,
        };

        shell.send(panel_action(UiAction::ToggleControlCenter));
        shell.update(&frame(0), &mut update);
        let entity = ui_surface_on_output(shell.world(), output, ControlCenter).unwrap();
        let first = transition_progress(&shell, output, ControlCenter);
        assert!(first > 0.0 && first < 1.0);
        assert!(update.redraw.contains(&output));
        let measured = Rect::new(312.0, 40.0, 320.0, 522.0);
        shell.set_ui_rect(entity, measured);
        let pose = crate::ui::UiComposite::of(shell.world(), entity);
        let drawn = crate::ui::UiSurface::composited_rect(measured, pose);
        assert!((drawn.y + drawn.height - first * (measured.y + measured.height)).abs() < 1e-9);

        shell.send(panel_action(UiAction::CloseControlCenter));
        shell.update(&frame(16), &mut update);
        assert_eq!(
            ui_surface_on_output(shell.world(), output, ControlCenter),
            Some(entity)
        );
        let exiting = transition_progress(&shell, output, ControlCenter);
        assert!(exiting > 0.0 && exiting < first);

        shell.send(panel_action(UiAction::ToggleControlCenter));
        shell.update(&frame(32), &mut update);
        assert_eq!(
            ui_surface_on_output(shell.world(), output, ControlCenter),
            Some(entity)
        );
        let reopening = transition_progress(&shell, output, ControlCenter);
        assert!(reopening > exiting && reopening < 1.0);

        shell.send(panel_action(UiAction::CloseControlCenter));
        for index in 3..=60 {
            shell.update(&frame(index * 16), &mut update);
        }
        assert!(ui_surface_on_output(shell.world(), output, ControlCenter).is_none());
        assert!(update.redraw.is_empty());
    }

    #[test]
    fn top_bar_window_menu_binds_the_front_window_at_open() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 40.0, 300.0, 200.0));
        shell
            .app
            .world_mut()
            .get_mut::<crate::components::Stacking>(first)
            .unwrap()
            .0 = 1;
        shell
            .app
            .world_mut()
            .get_mut::<crate::components::Stacking>(second)
            .unwrap()
            .0 = 2;
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action: UiAction::OpenWindowMenu,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, Some(crate::ui::TopBarMenuKind::Window));
        assert_eq!(menu.target, Some(second));
        assert_eq!(menu.anchor, None);

        shell
            .app
            .world_mut()
            .get_mut::<crate::components::Stacking>(first)
            .unwrap()
            .0 = 99;
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.front_window(output), Some(first));
        assert_eq!(
            shell.world().resource::<crate::ui::TopBarMenu>().target,
            Some(second),
            "the top bar menu must not follow a later front window change"
        );

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action: UiAction::OpenSystemMenu,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, Some(crate::ui::TopBarMenuKind::System));
        assert_eq!(menu.target, None);
        assert_eq!(menu.anchor, None);

        shell.send(crate::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: InputKind::Pointer,
            action: UiAction::OpenWindowMenu,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, Some(crate::ui::TopBarMenuKind::Window));
        assert_eq!(menu.target, Some(first));
    }

    #[test]
    fn destroying_the_window_menu_target_closes_the_menu() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        shell.send(crate::policy::ClientMsg::WindowMenuRequest {
            window,
            pos: Point::ZERO,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.world().resource::<crate::ui::TopBarMenu>().target,
            Some(window)
        );
        shell.send(crate::policy::ClientMsg::Destroyed(window));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let menu = *shell.world().resource::<crate::ui::TopBarMenu>();
        assert_eq!(menu.open, None);
        assert_eq!(menu.target, None);
        assert_eq!(menu.anchor, None);
    }

    #[test]
    fn popup_constraint_uses_the_parents_output_work_area() {
        let (mut shell, output) = shell_with_output_mode(
            Size::new(1200.0, 800.0),
            Rect::new(0.0, 36.0, 1200.0, 764.0),
        );
        let parent = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 400.0, 300.0));
        let area = shell.world().get::<WorkArea>(output).unwrap().0;
        assert_eq!(shell.popup_constraint(parent), area);
        assert_eq!(
            shell.popup_constraint(Entity::PLACEHOLDER),
            Rect::new(0.0, 0.0, 800.0, 600.0)
        );
    }

    #[test]
    fn destroying_a_single_window_removes_it_from_the_stage() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 240.0, 180.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 200.0, 240.0, 180.0));
        {
            let mut stage = shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap();
            stage.0.recents = vec![
                crate::stage::RecentItem::Single(first),
                crate::stage::RecentItem::Single(second),
            ];
            stage.0.mode = crate::stage::StageMode::Single(first);
        }

        shell.despawn(first);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        let stage = shell.world().get::<OutputStage>(output).unwrap();
        assert_eq!(stage.0.mode, crate::stage::StageMode::Single(second));
        assert!(!stage.0.recents.iter().any(|item| item.contains(first)));
    }

    #[test]
    fn destroying_a_split_window_promotes_the_other_side() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 240.0, 180.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 200.0, 240.0, 180.0));
        {
            let mut stage = shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap();
            stage.0.recents = vec![crate::stage::RecentItem::Split {
                first,
                second,
                ratio: crate::stage::Ratio::ONE_HALF,
            }];
            stage.0.mode = crate::stage::StageMode::Split {
                first,
                second,
                ratio: crate::stage::Ratio::ONE_HALF,
                focused: crate::stage::Side::First,
            };
        }

        shell.despawn(first);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        let stage = shell.world().get::<OutputStage>(output).unwrap();
        assert_eq!(stage.0.mode, crate::stage::StageMode::Single(second));
        assert!(!stage.0.recents.iter().any(|item| item.contains(first)));
    }

    #[test]
    fn destroying_a_canvas_window_removes_its_recent_entry() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 240.0, 180.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 200.0, 240.0, 180.0));
        {
            let mut stage = shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap();
            stage.0.recents = vec![
                crate::stage::RecentItem::Single(first),
                crate::stage::RecentItem::Single(second),
            ];
            stage.0.mode = crate::stage::StageMode::Canvas;
        }

        shell.despawn(first);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        let stage = shell.world().get::<OutputStage>(output).unwrap();
        assert_eq!(stage.0.mode, crate::stage::StageMode::Canvas);
        assert!(!stage.0.recents.iter().any(|item| item.contains(first)));
        assert!(stage.0.recents.iter().any(|item| item.contains(second)));
    }

    #[test]
    fn destroying_an_overview_window_leaves_the_remaining_window_single() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 240.0, 180.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 200.0, 240.0, 180.0));
        {
            let mut stage = shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap();
            stage.0.recents = vec![
                crate::stage::RecentItem::Single(first),
                crate::stage::RecentItem::Single(second),
            ];
            stage.0.mode = crate::stage::StageMode::Overview {
                from: Box::new(crate::stage::StageMode::Single(first)),
            };
        }

        shell.despawn(first);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        let stage = shell.world().get::<OutputStage>(output).unwrap();
        assert_eq!(stage.0.mode, crate::stage::StageMode::Single(second));
        assert!(!stage.0.recents.iter().any(|item| item.contains(first)));
    }

    #[test]
    fn destroying_a_parent_window_clears_the_surviving_childs_parent() {
        let (mut shell, output) = output_shell();
        let parent = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 400.0, 300.0));
        let child = shell.spawn_window();
        {
            let world = shell.app.world_mut();
            world.entity_mut(child).remove::<Unmapped>().insert((
                OnOutput(output),
                ParentWindow(parent),
                LayoutRect(Rect::new(140.0, 120.0, 240.0, 180.0)),
                TargetStates::default(),
            ));
        }

        shell.despawn(parent);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        assert!(shell.world().get_entity(child).is_ok());
        assert!(shell.world().get::<ParentWindow>(child).is_none());
    }

    #[test]
    fn clearing_parent_reflows_the_child_back_to_the_canvas() {
        let (mut shell, output) = output_shell();
        let parent = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 400.0, 300.0));
        let child = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 100.0, 100.0));
        shell.app.world_mut().entity_mut(child).insert((
            ParentWindow(parent),
            ClientSize(Size::new(200.0, 150.0)),
            TargetRect(Rect::new(140.0, 120.0, 200.0, 150.0)),
        ));
        update_until_layout_idle(&mut shell);
        let child_rect = shell.world().get::<TargetRect>(child).unwrap().0;
        assert_ne!(child_rect, Rect::new(0.0, 0.0, 100.0, 100.0));

        shell.sync_window(
            child,
            Some(output),
            Some(""),
            Some(""),
            None,
            None,
            None,
            ParentChange::Clear,
            None,
            false,
        );
        let out = shell.app.world().resource::<crate::ops::LayoutStats>();
        let _ = out;
        update_until_layout_idle(&mut shell);
        assert!(
            shell.world().get::<ParentWindow>(child).is_none(),
            "ParentWindow survived an explicit clear"
        );
    }

    #[test]
    fn a_split_window_cannot_request_fullscreen() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(40.0, 80.0, 340.0, 300.0));
        let second = canvas_window(&mut shell, output, Rect::new(420.0, 80.0, 340.0, 300.0));
        {
            let mut stage = shell
                .app
                .world_mut()
                .get_mut::<OutputStage>(output)
                .unwrap();
            stage
                .0
                .split(
                    first,
                    second,
                    crate::stage::Ratio::ONE_HALF,
                    Rect::new(0.0, 0.0, 800.0, 600.0),
                    |_| 0.0,
                )
                .unwrap();
        }

        shell.send(crate::policy::ClientMsg::FullscreenRequest(first, true));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(shell.world().get::<WantsFullscreen>(first).is_none());
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Split { .. }
        ));

        shell.send(crate::policy::ClientMsg::FullscreenRequest(first, false));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.world().get::<WantsFullscreen>(first).map(|w| w.0),
            Some(false)
        );
    }

    #[test]
    fn dragging_a_split_title_bar_to_the_top_restores_instead_of_fullscreen() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(40.0, 80.0, 340.0, 300.0));
        let second = canvas_window(&mut shell, output, Rect::new(420.0, 80.0, 340.0, 300.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .split(
                first,
                second,
                crate::stage::Ratio::ONE_HALF,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                |_| 0.0,
            )
            .unwrap();
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        let title = {
            let rect = shell.world().get::<LayoutRect>(first).unwrap().0;
            Point::new(rect.x + rect.width * 0.5, rect.y + 8.0)
        };
        let start = title;
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Down,
            start,
            output,
            0,
        ));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Motion,
            Point::new(start.x, 4.0),
            output,
            100,
        ));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell
                .world()
                .get::<SnapPreview>(first)
                .is_some_and(|preview| preview.maximized),
            "dragging to the top edge must show the maximize preview first"
        );
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Split { .. }
        ));
        shell.send(owned_touch(
            1,
            crate::gesture::TouchPhase::Up,
            Point::new(start.x, 4.0),
            output,
            200,
        ));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(window) if window == first
        ));
    }

    #[test]
    fn leaving_split_does_not_enable_a_stale_fullscreen_request() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 400.0, 400.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 0.0, 400.0, 400.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .split(
                first,
                second,
                crate::stage::Ratio::ONE_HALF,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                |_| 0.0,
            )
            .unwrap();
        shell.send(crate::policy::ClientMsg::FullscreenRequest(first, true));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(shell.world().get::<WantsFullscreen>(first).is_none());

        shell.send(crate::policy::StageCmd::LeaveSplit {
            output,
            keep: first,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let states = shell
            .world()
            .get::<TargetStates>(first)
            .copied()
            .unwrap_or_default();
        assert!(!states.fullscreen);
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(window) if window == first
        ));
    }

    #[test]
    fn fullscreen_single_entering_split_clears_the_fullscreen_request() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 400.0, 400.0));
        let second = canvas_window(&mut shell, output, Rect::new(400.0, 0.0, 400.0, 400.0));
        {
            let world = shell.app.world_mut();
            world.entity_mut(first).insert(WantsFullscreen(true));
            world
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0
                .activate_single(first);
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell.world().get::<WantsFullscreen>(first).is_some(),
            "the single window should start with a fullscreen request"
        );
        let area = shell.world().get::<WorkArea>(output).unwrap().0;
        assert_eq!(area.y, 0.0);

        shell.send(crate::policy::StageCmd::Split {
            output,
            first,
            second,
            ratio: crate::stage::Ratio::ONE_HALF,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell.world().get::<WantsFullscreen>(first).is_none(),
            "entering split must clear the stale fullscreen request"
        );
        let states = *shell.world().get::<TargetStates>(first).unwrap();
        assert!(!states.fullscreen, "split window must not stay fullscreen");
        let area = shell.world().get::<WorkArea>(output).unwrap().0;
        assert!(
            area.y > 0.0,
            "the top bar must come back after leaving fullscreen"
        );
        assert!(matches!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Split { .. }
        ));
    }

    #[test]
    fn removed_fullscreen_request_reruns_layout() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        shell
            .app
            .world_mut()
            .entity_mut(window)
            .insert(WantsFullscreen(true));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell
                .world()
                .get::<TargetStates>(window)
                .unwrap()
                .fullscreen
        );

        shell
            .app
            .world_mut()
            .entity_mut(window)
            .remove::<WantsFullscreen>();
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            !shell
                .world()
                .get::<TargetStates>(window)
                .unwrap()
                .fullscreen,
            "removing WantsFullscreen must rerun layout and clear fullscreen state"
        );
        assert!(
            shell.world().get::<WorkArea>(output).unwrap().0.y > 0.0,
            "the top bar must return after the fullscreen request is removed"
        );
    }

    #[test]
    fn canvas_fullscreen_request_survives_the_startup_layout() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        shell
            .app
            .world_mut()
            .entity_mut(window)
            .insert(WantsFullscreen(true));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell.world().get::<WantsFullscreen>(window).is_some(),
            "a first-frame fullscreen request must not be cleared on the canvas"
        );
        assert!(
            shell
                .world()
                .get::<TargetStates>(window)
                .unwrap()
                .fullscreen
        );
    }

    #[test]
    fn remapping_does_not_leave_fullscreen_single() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(40.0, 40.0, 300.0, 200.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        shell
            .app
            .world_mut()
            .entity_mut(window)
            .insert(WantsFullscreen(true));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell
                .world()
                .get::<TargetStates>(window)
                .unwrap()
                .fullscreen
        );

        shell.send(crate::policy::ClientMsg::Mapped(window));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        assert_eq!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Single(window),
            "a buffer remap must not drop the single stage"
        );
        assert!(
            shell.world().get::<WantsFullscreen>(window).is_some(),
            "a buffer remap must not clear the fullscreen request"
        );
        assert!(
            shell
                .world()
                .get::<TargetStates>(window)
                .unwrap()
                .fullscreen,
            "the window must stay fullscreen across a remap"
        );
    }

    #[test]
    fn split_windows_get_tiled_edge_states() {
        let (mut shell, output) = output_shell();
        let first = canvas_window(&mut shell, output, Rect::new(40.0, 80.0, 340.0, 300.0));
        let second = canvas_window(&mut shell, output, Rect::new(420.0, 80.0, 340.0, 300.0));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .split(
                first,
                second,
                crate::stage::Ratio::ONE_HALF,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                |_| 0.0,
            )
            .unwrap();

        shell.update(&FrameInput::default(), &mut UpdateOutput::default());

        let first_states = shell.world().get::<TargetStates>(first).unwrap().tiled;
        assert!(first_states.left && first_states.top && first_states.bottom);
        assert!(!first_states.right);
        let second_states = shell.world().get::<TargetStates>(second).unwrap().tiled;
        assert!(second_states.right && second_states.top && second_states.bottom);
        assert!(!second_states.left);
    }

    #[test]
    fn fullscreen_and_locked_outputs_keep_the_full_work_area() {
        let (mut shell, output) = output_shell();
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let inset = shell.world().get::<WorkArea>(output).unwrap().0;
        assert!(inset.y > 0.0);

        let window = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 400.0, 300.0));
        shell
            .app
            .world_mut()
            .entity_mut(window)
            .insert(WantsFullscreen(true));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let full = shell.world().get::<WorkArea>(output).unwrap().0;
        assert_eq!(full.y, 0.0);
        assert_eq!(full.height, 600.0);

        shell
            .app
            .world_mut()
            .entity_mut(window)
            .insert(WantsFullscreen(false));
        shell
            .app
            .world_mut()
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .focus_floating(window);
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.world().get::<WorkArea>(output).unwrap().0, inset);

        {
            let world = shell.app.world_mut();
            world.resource_mut::<crate::system::SessionLock>().state =
                crate::system::LockState::Locked;
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(shell.world().get::<WorkArea>(output).unwrap().0.y, 0.0);
    }

    #[test]
    fn a_fullscreen_exclusive_zone_starts_at_its_own_top() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 400.0, 300.0));
        {
            let world = shell.app.world_mut();
            world.get_mut::<ExclusiveZones>(output).unwrap().0 = Rect::new(0.0, 10.0, 800.0, 590.0);
            world.entity_mut(window).insert(WantsFullscreen(true));
            world
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0
                .activate_single(window);
        }
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        let area = shell.world().get::<WorkArea>(output).unwrap().0;
        assert_eq!(area, Rect::new(0.0, 10.0, 800.0, 590.0));
    }

    #[test]
    fn input_method_changes_redraw_the_bar_with_the_keyboard_hidden() {
        use crate::policy::{FcitxMsg, SystemMsg};

        let (mut shell, output) = output_shell();
        let mut update = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut update);
        assert!(!shell.world().resource::<crate::osk::Osk>().visible);
        let changed = SystemMsg::Fcitx(FcitxMsg::CurrentIme("keyboard-us".to_owned()));
        shell.send(changed.clone());
        shell.update(&FrameInput::default(), &mut update);
        assert_eq!(update.redraw, vec![output]);
        shell.send(changed);
        shell.update(&FrameInput::default(), &mut update);
        assert!(update.redraw.is_empty());
    }

    #[test]
    fn ui_timers_without_visible_changes_do_not_redraw() {
        let (mut shell, _output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        for timer in [
            TimerKey::GesturePause(9),
            TimerKey::LongPress(9),
            TimerKey::KeyRepeat,
        ] {
            shell.send(crate::time::TimerFired(timer));
        }
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.redraw.is_empty(),
            "timer without a UI change queued a redraw: {:?}",
            out.redraw
        );
    }

    #[test]
    fn ui_surface_sync_skips_idle_updates() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.update(&FrameInput::default(), &mut out);
        let before = shell
            .world()
            .resource::<crate::ops::LayoutStats>()
            .ui_surface_updates;
        for _ in 0..3 {
            shell.update(&FrameInput::default(), &mut out);
        }
        let idle = shell
            .world()
            .resource::<crate::ops::LayoutStats>()
            .ui_surface_updates;
        assert_eq!(idle, before, "idle updates resynced the UI surfaces");

        shell
            .app
            .world_mut()
            .get_mut::<OutputMode>(output)
            .unwrap()
            .size_px = Size::new(1024.0, 768.0);
        shell.update(&FrameInput::default(), &mut out);
        let changed = shell
            .world()
            .resource::<crate::ops::LayoutStats>()
            .ui_surface_updates;
        assert!(changed > idle, "output change did not resync UI surfaces");
    }

    #[test]
    fn condition_gated_hot_systems_skip_idle_rounds() {
        let (mut shell, output) = output_shell();
        let window = canvas_window(&mut shell, output, Rect::new(80.0, 80.0, 300.0, 220.0));
        update_until_layout_idle(&mut shell);
        let before_layout = *shell.world().resource::<crate::ops::LayoutStats>();
        for _ in 0..3 {
            shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        }
        let idle = *shell.world().resource::<crate::ops::LayoutStats>();
        assert_eq!(idle.last_updates, before_layout.last_updates);
        assert_eq!(
            idle.last_work_area_updates, before_layout.last_work_area_updates,
            "idle rounds must not rerun work-area layout"
        );
        assert_eq!(
            idle.last_thumbnail_updates, before_layout.last_thumbnail_updates,
            "idle rounds must not rerun thumbnail layout"
        );
        assert_eq!(
            idle.ui_surface_updates, before_layout.ui_surface_updates,
            "idle rounds must not resync UI surfaces"
        );
        assert_eq!(
            shell.world().get::<LayoutRect>(window).unwrap().0,
            Rect::new(80.0, 80.0, 300.0, 220.0)
        );
    }

    #[test]
    fn empty_split_ratio_does_not_create_a_transaction_but_a_real_change_does() {
        let (mut shell, output) = output_shell();
        let first = layout_window(
            &mut shell,
            output,
            None,
            Rect::new(0.0, 0.0, 400.0, 600.0),
            Some(Rect::new(0.0, 0.0, 400.0, 600.0)),
        );
        let second = layout_window(
            &mut shell,
            output,
            None,
            Rect::new(400.0, 0.0, 400.0, 600.0),
            Some(Rect::new(400.0, 0.0, 400.0, 600.0)),
        );
        {
            let world = shell.app.world_mut();
            let mut stage = world.get_mut::<OutputStage>(output).unwrap();
            stage.0.mode = crate::stage::StageMode::Split {
                first,
                second,
                ratio: crate::stage::Ratio::ONE_HALF,
                focused: crate::stage::Side::First,
            };
        }
        update_until_layout_idle(&mut shell);
        shell.send(crate::policy::StageCmd::SetSplitRatio {
            output,
            ratio: crate::stage::Ratio::ONE_HALF,
        });
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert_eq!(
            shell.world().get::<OutputStage>(output).unwrap().0.mode,
            crate::stage::StageMode::Split {
                first,
                second,
                ratio: crate::stage::Ratio::ONE_HALF,
                focused: crate::stage::Side::First,
            }
        );
        shell.send(crate::policy::StageCmd::SetSplitRatio {
            output,
            ratio: crate::stage::Ratio::TWO_THIRDS,
        });
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            out.transaction
                .as_ref()
                .and_then(|transaction| transaction.reason.as_deref()),
            Some("split ratio")
        );
        let first_rect = shell.world().get::<TargetRect>(first).unwrap().0;
        assert!((first_rect.width - 800.0 * 2.0 / 3.0).abs() < 1.0);
    }

    #[test]
    fn system_prompts_use_the_banner_but_stay_out_of_the_center() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::SystemMsg::NotificationReceived(
            crate::system::Notification {
                id: 0,
                app_name: "系统".to_owned(),
                summary: "配置有误".to_owned(),
                body: String::new(),
                urgency: 1,
                actions: Vec::new(),
                received: Duration::ZERO,
            },
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::system::NotificationCenter>()
                .items
                .is_empty(),
            "system prompt entered the notification center"
        );
        assert!(
            shell
                .world()
                .resource::<crate::system::NotificationBanner>()
                .visible
        );
        assert!(
            out.redraw.contains(&output),
            "system prompt did not redraw the active output"
        );
    }

    #[test]
    fn banner_damage_only_targets_its_output() {
        let (mut shell, first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(640.0, 480.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::new(800.0, 0.0),
        );
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        {
            let mut banner = shell
                .app
                .world_mut()
                .resource_mut::<crate::system::NotificationBanner>();
            banner.visible = true;
            banner.output = Some(second);
            banner.notification = Some(crate::system::Notification {
                id: 1,
                app_name: "test".to_owned(),
                summary: "hello".to_owned(),
                body: String::new(),
                urgency: 0,
                actions: Vec::new(),
                received: Duration::ZERO,
            });
        }
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.redraw.contains(&second),
            "banner output was not redrawn: {:?}",
            out.redraw
        );
        assert!(
            !out.redraw.contains(&first),
            "banner damage leaked to the other output: {:?}",
            out.redraw
        );
    }

    #[test]
    fn notification_banner_uses_configured_timeout() {
        let (mut shell, output) = output_shell();
        shell.app.world_mut().insert_resource(crate::ShellConfig({
            let mut config = nekoland_config::Config::default();
            config.ui.notification_timeout_ms = 2000;
            config
        }));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::SystemMsg::NotificationReceived(
            crate::system::Notification {
                id: 3,
                app_name: "test".to_owned(),
                summary: "hello".to_owned(),
                body: String::new(),
                urgency: 0,
                actions: Vec::new(),
                received: Duration::ZERO,
            },
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.redraw.contains(&output),
            "banner did not redraw the active output"
        );
        assert!(
            out.ops.contains(&crate::ops::Op::ArmTimer(
                crate::ops::TimerKey::NotificationHide,
                Duration::from_millis(2000),
            )),
            "configured 2000 ms timeout was not armed: {:?}",
            out.ops
        );
    }

    #[test]
    fn zero_notification_timeout_never_auto_hides() {
        let (mut shell, _output) = output_shell();
        shell.app.world_mut().insert_resource(crate::ShellConfig({
            let mut config = nekoland_config::Config::default();
            config.ui.notification_timeout_ms = 0;
            config
        }));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::SystemMsg::NotificationReceived(
            crate::system::Notification {
                id: 4,
                app_name: "test".to_owned(),
                summary: "stays".to_owned(),
                body: String::new(),
                urgency: 0,
                actions: Vec::new(),
                received: Duration::ZERO,
            },
        ));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            shell
                .world()
                .resource::<crate::system::NotificationBanner>()
                .visible
        );
        assert!(
            !out.ops.iter().any(|op| matches!(
                op,
                crate::ops::Op::ArmTimer(crate::ops::TimerKey::NotificationHide, _)
            )),
            "timeout 0 armed a hide timer: {:?}",
            out.ops
        );
    }

    #[test]
    fn dnd_starts_from_config_and_reload_keeps_runtime_toggle() {
        let mut config = nekoland_config::Config::default();
        config.ui.dnd = true;
        let mut shell = shell_with_config(config);
        assert!(
            shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .do_not_disturb
        );
        // The control center turns DND off by itself.
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .do_not_disturb = false;

        // A reload that leaves `ui.dnd` unchanged must not clobber it.
        let mut next = nekoland_config::Config::default();
        next.ui.dnd = true;
        next.ui.notification_timeout_ms = 3000;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(next));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            !shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .do_not_disturb,
            "unchanged ui.dnd overrode the runtime toggle"
        );

        // An explicit change is followed.
        let mut next = nekoland_config::Config::default();
        next.ui.dnd = false;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(next));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            !shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .do_not_disturb
        );
        let mut next = nekoland_config::Config::default();
        next.ui.dnd = true;
        next.ui.notification_timeout_ms = 2000;
        shell.send(crate::policy::SystemMsg::ConfigReloaded(next));
        shell.update(&FrameInput::default(), &mut UpdateOutput::default());
        assert!(
            shell
                .world()
                .resource::<crate::system::SystemStatus>()
                .do_not_disturb,
            "explicit ui.dnd change was not applied"
        );
    }

    #[test]
    fn sensor_rotation_targets_active_output_through_a_transaction() {
        let (mut shell, _first) = output_shell();
        let second = shell.spawn_output(
            OutputInfo {
                name: "second".to_owned(),
                make: String::new(),
                model: String::new(),
                size_mm: (0, 0),
                internal: false,
                enabled: true,
            },
            OutputMode {
                size_px: Size::new(640.0, 480.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            },
            Point::new(800.0, 0.0),
        );
        shell
            .app
            .world_mut()
            .resource_mut::<crate::components::ActiveOutput>()
            .0 = Some(second);
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::ClientMsg::TransactionFinished);
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::InputCmd::SetRotationLock(true));
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::InputCmd::SetRotationLock(false));
        shell.update(&FrameInput::default(), &mut out);
        shell.send(crate::policy::SystemMsg::Orientation(
            crate::policy::SensorOrientation::LeftUp,
        ));
        shell.update(&FrameInput::default(), &mut out);
        let transaction = out.transaction.as_ref().expect("rotation transaction");
        assert_eq!(transaction.output, Some(second));
        assert_eq!(
            transaction.output_transform,
            Some(nekoland_config::Transform::Rotate90)
        );
        assert_eq!(
            shell.world().get::<OutputMode>(second).unwrap().transform,
            nekoland_config::Transform::Normal,
            "shell must not apply the transform before the transaction finishes"
        );

        shell.send(crate::policy::ClientMsg::TransactionFinished);
        shell.update(&FrameInput::default(), &mut out);
        assert!(out.transaction.is_none());
    }

    #[test]
    fn clock_timer_redraws_only_a_visible_top_bar() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        shell.send(crate::time::TimerFired(TimerKey::Clock));
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(out.redraw, vec![output]);

        let window = canvas_window(&mut shell, output, Rect::new(0.0, 0.0, 800.0, 600.0));
        {
            let world = shell.app.world_mut();
            world
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0
                .activate_single(window);
            world.entity_mut(window).insert(WantsFullscreen(true));
        }
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        shell.send(crate::time::TimerFired(TimerKey::Clock));
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.redraw.is_empty(),
            "clock redrew a hidden top bar: {:?}",
            out.redraw
        );
    }

    #[test]
    fn turning_the_screen_off_reports_it_was_on() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        shell
            .app
            .world_mut()
            .resource_mut::<crate::system::Power>()
            .state = crate::system::PowerState::Off;
        shell.update(&FrameInput::default(), &mut out);
        assert!(
            out.ops.iter().any(|op| matches!(
                op,
                Op::SetOutputPower {
                    output: target,
                    on: false,
                    was_on: true,
                } if *target == output
            )),
            "shell must remember the output was on before writing OutputPower: {:?}",
            out.ops
        );
    }

    #[test]
    fn ui_repaint_timer_targets_its_surface_without_redrawing_every_output() {
        let (mut shell, output) = output_shell();
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        shell
            .app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .open = true;
        shell.update(&FrameInput::default(), &mut out);
        snap_open_transition(&mut shell, output, crate::ui::SurfaceKind::ControlCenter);
        shell.update(&FrameInput::default(), &mut out);
        out.clear();
        let surface = shell
            .world()
            .try_query::<(bevy_ecs::prelude::Entity, &crate::ui::UiSurface)>()
            .and_then(|mut query| {
                query
                    .iter(shell.world())
                    .find(|(_, surface)| {
                        surface.output == output
                            && surface.kind == crate::ui::SurfaceKind::ControlCenter
                    })
                    .map(|(entity, _)| entity)
            })
            .expect("control center surface");
        shell.send(crate::time::TimerFired(TimerKey::UiRepaint(surface)));
        shell.update(&FrameInput::default(), &mut out);
        assert!(out.redraw.is_empty());
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, Op::UiRepaint(entity) if *entity == surface))
        );
    }

    #[test]
    fn power_hold_opens_menu_through_timer_service() {
        let mut shell = shell();
        shell.send(crate::policy::SystemMsg::power_button(true));
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let delay = shell
            .world()
            .resource::<crate::ShellConfig>()
            .0
            .power
            .menu_hold_ms as u64;
        assert!(
            out.ops
                .iter()
                .any(|op| matches!(op, crate::ops::Op::ArmTimer(TimerKey::PowerButtonHold, _)))
        );
        let _ = delay;
        shell.send(crate::time::TimerFired(TimerKey::PowerButtonHold));
        shell.update(
            &FrameInput {
                now: Duration::from_millis(10),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<crate::ui::PowerMenu>().open);
    }

    #[test]
    fn power_menu_keyboard_focus_wraps_and_calendar_actions_update_month() {
        let mut shell = shell();
        let mut out = UpdateOutput::default();
        shell.send(crate::policy::SystemMsg::power_button(true));
        shell.update(&FrameInput::default(), &mut out);
        let delay = shell
            .world()
            .resource::<crate::ShellConfig>()
            .0
            .power
            .menu_hold_ms as u64;
        let _ = delay;
        shell.send(crate::time::TimerFired(TimerKey::PowerButtonHold));
        shell.update(
            &FrameInput {
                now: Duration::from_millis(10),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<crate::ui::PowerMenu>().open);
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Keyboard,
            action: UiAction::PowerMenuFocus(1),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 1);
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Keyboard,
            action: UiAction::PowerMenuFocus(-1),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 0);
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Keyboard,
            action: UiAction::PowerMenuFocus(-1),
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 3);

        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::CalendarNext,
        });
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::system::NotificationPanel>()
                .calendar_month_offset,
            1
        );
        shell.send(crate::policy::UiActionMsg {
            output: Entity::PLACEHOLDER,
            surface: None,
            opened_by: InputKind::Touch,
            action: UiAction::CalendarPrevious,
        });
        out.clear();
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::system::NotificationPanel>()
                .calendar_month_offset,
            0
        );
    }
}
