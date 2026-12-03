use std::time::Duration;

use bevy_app::App;
use bevy_ecs::prelude::*;

use crate::{
    animation::VisualAnimation,
    components::*,
    geometry::{Point, Rect, Size},
    ops::{Op, PendingOps, RedrawRequest, TimerKey},
    time::{FrameClock, TimerFired, TimerService},
    ui::{InputKind, UiAction},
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
}

impl UpdateOutput {
    pub fn clear(&mut self) {
        self.configures.clear();
        self.outputs.clear();
        self.redraw.clear();
        self.ops.clear();
    }
}

pub struct Shell {
    app: App,
    timers: TimerService,
    pending_backend: Vec<TimerKey>,
}

impl Shell {
    pub fn new(config: nekoland_config::Config, clock: crate::time::ClockMode) -> Self {
        let mut app = crate::shell_app();
        let timers = TimerService::default();
        app.insert_resource(FrameClock::new(clock));
        app.insert_resource(crate::ShellConfig(config.clone()));
        let now = app.world().resource::<FrameClock>().now;
        app.world_mut()
            .resource_mut::<crate::system::Power>()
            .last_activity = now;
        {
            let mut rotation = *app.world().resource::<Rotation>();
            rotation.auto = config.rotation.applies_sensor();
            rotation.locked = config.rotation.locked;
            app.world_mut().insert_resource(rotation);
        }
        {
            let mut osk = app.world_mut().resource_mut::<crate::osk::Osk>();
            osk.load_user_overrides();
            osk.apply_config(&config);
        }
        app.finish();
        app.cleanup();
        Self {
            app,
            timers,
            pending_backend: Vec::new(),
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

    pub fn timer(&self) -> &TimerService {
        &self.timers
    }

    pub fn timer_mut(&mut self) -> &mut TimerService {
        &mut self.timers
    }

    pub fn clock(&self) -> Duration {
        self.app.world().resource::<FrameClock>().now
    }

    pub fn set_clock_now(&mut self, now: Duration) {
        self.app
            .world_mut()
            .resource_mut::<FrameClock>()
            .set_now(now);
    }

    pub fn advance_clock(&mut self, by: Duration) {
        self.app
            .world_mut()
            .resource_mut::<FrameClock>()
            .advance(by);
    }

    pub fn set_next_present(&mut self, output: Entity, at: Duration) {
        self.app
            .world_mut()
            .resource_mut::<FrameClock>()
            .set_next_present(output, at);
    }

    pub fn update(&mut self, frame: &FrameInput, out: &mut UpdateOutput) {
        out.clear();
        self.note_schedule_run();
        {
            let mut clock = self.app.world_mut().resource_mut::<FrameClock>();
            clock.set_now(frame.now);
            for (output, at) in &frame.next_present {
                clock.set_next_present(*output, *at);
            }
        }
        let due = self.timers.remove_due(frame.now);
        self.collect_backend_timers(&due);
        for key in due {
            self.app.world_mut().write_message(TimerFired(key));
        }
        self.app.update();
        let now = self.clock();
        let ops = self.app.world_mut().resource_mut::<PendingOps>().take();
        let mut external = Vec::new();
        for op in ops {
            match op {
                Op::ArmTimer(key, delay) => self.timers.arm(key, now + delay),
                Op::DisarmTimer(key) => self.timers.disarm(&key),
                other => external.push(other),
            }
        }
        out.ops = external;
        out.redraw = self.app.world_mut().resource_mut::<RedrawRequest>().take();
        out.configures = self
            .app
            .world_mut()
            .resource_mut::<crate::ops::PendingConfigures>()
            .take();
        out.outputs = self
            .app
            .world_mut()
            .resource_mut::<crate::ops::PendingOutputChanges>()
            .take();
    }

    /// Runs one scheduler tick without draining inbound Messages or taking
    /// outbound operations. Used by bridge code that must observe a shell
    /// state change synchronously, such as touch ownership after a Down.
    pub fn dispatch(&mut self) {
        self.note_schedule_run();
        self.app.update();
    }

    fn note_schedule_run(&mut self) {
        if let Some(mut stats) = self
            .app
            .world_mut()
            .get_resource_mut::<crate::ops::LayoutStats>()
        {
            stats.schedule_runs = stats.schedule_runs.saturating_add(1);
            stats.max_schedule_runs = stats.max_schedule_runs.max(stats.schedule_runs);
        }
    }

    /// Starts a new main-loop iteration: layout and schedule counters restart.
    pub fn begin_loop_iteration(&mut self) {
        if let Some(mut stats) = self
            .app
            .world_mut()
            .get_resource_mut::<crate::ops::LayoutStats>()
        {
            stats.last_updates = 0;
            stats.schedule_runs = 0;
        }
    }

    pub fn schedule_runs(&self) -> u64 {
        self.app
            .world()
            .get_resource::<crate::ops::LayoutStats>()
            .map_or(0, |stats| stats.schedule_runs)
    }

    pub fn max_schedule_runs(&self) -> u64 {
        self.app
            .world()
            .get_resource::<crate::ops::LayoutStats>()
            .map_or(0, |stats| stats.max_schedule_runs)
    }

    pub fn fire_due_timers(&mut self, now: Duration) -> Vec<TimerKey> {
        self.timers.remove_due(now)
    }

    /// Removes all due timers and queues their `TimerFired` messages so the
    /// next `update()` can run the matching policy systems.
    pub fn take_due_timers(&mut self, now: Duration) -> Vec<TimerKey> {
        let due = self.timers.remove_due(now);
        self.collect_backend_timers(&due);
        for key in &due {
            self.deliver_timer(key.clone());
        }
        due
    }

    fn collect_backend_timers(&mut self, due: &[TimerKey]) {
        self.pending_backend.extend(
            due.iter()
                .filter(|key| {
                    matches!(
                        key,
                        TimerKey::HeadlessVBlank(_)
                            | TimerKey::EstimatedVBlank(_)
                            | TimerKey::TransactionDeadline(_)
                            | TimerKey::Debounce(_)
                    )
                })
                .cloned(),
        );
    }

    pub fn deliver_timer(&mut self, key: TimerKey) {
        self.app.world_mut().write_message(TimerFired(key));
    }

    pub fn drain_backend_timers(&mut self, _now: Duration) -> Vec<TimerKey> {
        std::mem::take(&mut self.pending_backend)
    }

    pub fn next_timer_deadline(&self) -> Option<Duration> {
        self.timers.next_deadline()
    }

    pub fn arm_timer(&mut self, key: TimerKey, delay: Duration) {
        let now = self.clock();
        self.timers.arm(key, now + delay);
    }

    pub fn arm_timer_at(&mut self, key: TimerKey, at: Duration) {
        self.timers.arm(key, at);
    }

    /// Re-runs the layout policy for every output. Used by bridge operations
    /// that change stage or work-area inputs synchronously.
    pub fn relayout(&mut self) {
        crate::layout::layout_single(self.app.world_mut());
        crate::layout::layout_thumbnails(self.app.world_mut());
        crate::layout::sync_layout_rects(self.app.world_mut());
    }

    pub fn spawn_output(&mut self, info: OutputInfo, mode: OutputMode, position: Point) -> Entity {
        let status_height = 0.0;
        let logical = mode.logical_size();
        self.app
            .world_mut()
            .spawn((
                info,
                mode,
                OutputPosition(position),
                OutputPower(PowerLevel::On),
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
            .id()
    }

    pub fn spawn_window(&mut self) -> Entity {
        self.app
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
            ))
            .id()
    }

    pub fn spawn_layer(&mut self, _namespace: String) -> Entity {
        self.app.world_mut().spawn(()).id()
    }

    pub fn despawn(&mut self, entity: Entity) {
        self.app.world_mut().entity_mut(entity).despawn();
    }

    pub fn remove_from_stage(&mut self, output: Entity, entity: Entity) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.remove(entity);
        }
    }

    pub fn set_unmapped(&mut self, entity: Entity, unmapped: bool) {
        let world = self.app.world_mut();
        if unmapped {
            if world.get::<Unmapped>(entity).is_none() {
                world.entity_mut(entity).insert(Unmapped);
            }
        } else if world.get::<Unmapped>(entity).is_some() {
            world.entity_mut(entity).remove::<Unmapped>();
        }
    }

    pub fn set_modal(&mut self, entity: Entity, modal: bool) {
        let world = self.app.world_mut();
        if modal {
            if world.get::<Modal>(entity).is_none() {
                world.entity_mut(entity).insert(Modal);
            }
        } else if world.get::<Modal>(entity).is_some() {
            world.entity_mut(entity).remove::<Modal>();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_window(
        &mut self,
        entity: Entity,
        app_id: &str,
        title: &str,
        size: Option<Size>,
        hints: Option<SizeHints>,
        parent: Option<Option<Entity>>,
        commit: bool,
    ) {
        let world = self.app.world_mut();
        if let Some(mut info) = world.get_mut::<AppInfo>(entity)
            && (info.app_id != app_id || info.title != title)
        {
            info.app_id = app_id.to_owned();
            info.title = title.to_owned();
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
        if let Some(parent) = parent {
            match parent {
                Some(parent) => {
                    world.entity_mut(entity).insert(ParentWindow(parent));
                }
                None => {
                    world.entity_mut(entity).remove::<ParentWindow>();
                }
            }
        }
    }

    pub fn sync_layer(&mut self, entity: Entity, rect: Rect) {
        if self
            .app
            .world()
            .get::<LayoutRect>(entity)
            .is_none_or(|current| current.0 != rect)
        {
            self.app
                .world_mut()
                .entity_mut(entity)
                .insert(LayoutRect(rect));
        }
    }

    pub fn sync_exclusive_zone(&mut self, entity: Entity, rect: Rect) {
        let world = self.app.world_mut();
        let changed = world
            .get::<ExclusiveZones>(entity)
            .is_none_or(|current| current.0 != rect);
        if changed {
            world.entity_mut(entity).insert(ExclusiveZones(rect));
        }
        let work_changed = world
            .get::<WorkArea>(entity)
            .is_none_or(|current| current.0 != rect);
        if work_changed {
            world.entity_mut(entity).insert(WorkArea(rect));
        }
    }

    pub fn sync_output_assignment(&mut self, entity: Entity, output: Entity) {
        if self
            .app
            .world()
            .get::<OnOutput>(entity)
            .is_none_or(|current| current.0 != output)
        {
            self.app
                .world_mut()
                .entity_mut(entity)
                .insert(OnOutput(output));
        }
    }

    pub fn sync_fullscreen_request(&mut self, entity: Entity, on: bool) {
        if self
            .app
            .world()
            .get::<WantsFullscreen>(entity)
            .is_none_or(|current| current.0 != on)
        {
            self.app
                .world_mut()
                .entity_mut(entity)
                .insert(WantsFullscreen(on));
        }
    }

    pub fn sync_output(&mut self, entity: Entity, mode: OutputMode, exclusive: Rect) {
        let world = self.app.world_mut();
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
    }

    pub fn set_work_area(&mut self, output: Entity, rect: Rect) -> bool {
        let changed = self
            .app
            .world()
            .get::<WorkArea>(output)
            .is_none_or(|current| current.0 != rect);
        if changed {
            self.app
                .world_mut()
                .entity_mut(output)
                .insert(WorkArea(rect));
        }
        changed
    }

    pub fn set_exclusive_zones(&mut self, output: Entity, rect: Rect) {
        if self
            .app
            .world()
            .get::<ExclusiveZones>(output)
            .is_none_or(|current| current.0 != rect)
        {
            self.app
                .world_mut()
                .entity_mut(output)
                .insert(ExclusiveZones(rect));
        }
    }

    pub fn despawn_output(&mut self, output: Entity) {
        let world = self.app.world_mut();
        let surfaces: Vec<Entity> = world
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .map(|mut query| {
                query
                    .iter(world)
                    .filter(|(_, surface)| surface.output == output)
                    .map(|(entity, _)| entity)
                    .collect()
            })
            .unwrap_or_default();
        for surface in surfaces {
            world.entity_mut(surface).despawn();
        }
        world.entity_mut(output).despawn();
    }

    pub fn pan_canvas(&mut self, output: Entity, dx: f64, dy: f64) {
        if let Some(mut viewport) = self.app.world_mut().get_mut::<CanvasViewport>(output) {
            viewport.x += dx;
            viewport.y += dy;
        }
    }

    pub fn set_window_canvas_geometry(&mut self, entity: Entity, canvas: Rect, target: Rect) {
        let world = self.app.world_mut();
        if let Some(mut current) = world.get_mut::<CanvasRect>(entity) {
            current.0 = canvas;
        }
        world.entity_mut(entity).insert(TargetRect(target));
    }

    pub fn set_osk_position(&mut self, position: Point) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.position = Some(position);
        }
    }

    pub fn osk_set_form(&mut self, form: crate::osk::OskForm) -> bool {
        self.app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .is_some_and(|mut osk| osk.set_form(form))
    }

    pub fn osk_toggle_form_picker(&mut self) -> bool {
        self.app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .is_some_and(|mut osk| osk.toggle_form_picker())
    }

    pub fn close_osk_form_picker(&mut self) -> bool {
        self.app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .is_some_and(|mut osk| osk.close_form_picker())
    }

    pub fn load_osk_state(&mut self) {
        let Some(path) = crate::osk::state_path() else {
            return;
        };
        let Ok(state) = crate::osk::load_state(&path) else {
            return;
        };
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.apply_state(state);
        }
    }

    pub fn save_osk_state(&self) -> Result<(), String> {
        let Some(osk) = self.resource::<crate::osk::Osk>() else {
            return Ok(());
        };
        let Some(path) = crate::osk::state_path() else {
            return Ok(());
        };
        crate::osk::save_state(&path, osk.state())
    }

    pub fn focus_side(&mut self, output: Entity, side: crate::stage::Side) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.focus_side(side);
        }
    }

    pub fn stage_action(&mut self, output: Entity, action: crate::gesture::GestureKind) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            match action {
                crate::gesture::GestureKind::WindowList => stage.0.show_overview(),
                crate::gesture::GestureKind::Launchpad => {}
                crate::gesture::GestureKind::NextApp => stage.0.switch_relative(true),
                crate::gesture::GestureKind::PreviousApp => stage.0.switch_relative(false),
                _ => {}
            }
        }
    }

    pub fn stage_previous_app(&mut self, output: Entity) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.previous_app();
        }
    }

    pub fn activate_single(&mut self, output: Entity, window: Entity) {
        let world = self.app.world_mut();
        if let Some(mut stage) = world.get_mut::<OutputStage>(output) {
            stage.0.activate_single(window);
        }
        if let Some(mut states) = world.get_mut::<TargetStates>(window) {
            states.activated = true;
        }
    }

    pub fn maximize_window(&mut self, output: Entity, window: Entity) -> bool {
        let world = self.app.world_mut();
        let changed = world
            .get_mut::<OutputStage>(output)
            .is_some_and(|mut stage| stage.0.maximize(window));
        if changed && let Some(mut states) = world.get_mut::<TargetStates>(window) {
            states.activated = true;
            states.maximized = true;
            states.tiled = false;
        }
        changed
    }

    pub fn restore_window(&mut self, output: Entity, window: Entity) -> bool {
        let world = self.app.world_mut();
        let changed = world
            .get_mut::<OutputStage>(output)
            .is_some_and(|mut stage| {
                if !stage.0.mode.contains(window) {
                    return false;
                }
                stage.0.restore_floating(window);
                true
            });
        if changed && let Some(mut states) = world.get_mut::<TargetStates>(window) {
            states.activated = true;
            states.maximized = false;
            states.tiled = false;
        }
        changed
    }

    pub fn snap_window(&mut self, output: Entity, window: Entity, left: bool) -> bool {
        let world = self.app.world();
        let area = world
            .get::<WorkArea>(output)
            .map(|area| area.0)
            .unwrap_or_default();
        let minima: Vec<(Entity, f64)> = world
            .try_query::<(Entity, &SizeHints)>()
            .map(|mut query| {
                query
                    .iter(world)
                    .map(|(entity, hints)| {
                        (
                            entity,
                            if area.height > area.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let minimum = |entity| {
            minima
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map_or(0.0, |(_, min)| *min)
        };
        let world = self.app.world_mut();
        let changed = world
            .get_mut::<OutputStage>(output)
            .is_some_and(|mut stage| stage.0.snap(window, left, area, minimum).is_some());
        if changed {
            if let Some(mut states) = world.get_mut::<TargetStates>(window) {
                states.activated = true;
                states.tiled = true;
                states.maximized = false;
            }
            if let Some(stage) = world.get::<OutputStage>(output)
                && let Some(other) = stage
                    .0
                    .mode
                    .windows()
                    .into_iter()
                    .find(|candidate| *candidate != window)
                && let Some(mut states) = world.get_mut::<TargetStates>(other)
            {
                states.activated = false;
                states.tiled = true;
            }
        }
        changed
    }

    pub fn center_in_viewport(&mut self, output: Entity, window: Entity) -> bool {
        let world = self.app.world_mut();
        let Some(area) = world.get::<WorkArea>(output).map(|area| area.0) else {
            return false;
        };
        let Some(canvas) = world.get::<CanvasRect>(window).map(|canvas| canvas.0) else {
            return false;
        };
        let target = crate::geometry::Point::new(
            canvas.x + canvas.width * 0.5 - area.width * 0.5,
            canvas.y + canvas.height * 0.5 - area.height * 0.5,
        );
        if let Some(mut viewport) = world.get_mut::<CanvasViewport>(output) {
            viewport.x = target.x;
            viewport.y = target.y;
        }
        true
    }

    pub fn set_visual(&mut self, entity: Entity, visual: Visual) {
        self.app.world_mut().entity_mut(entity).insert(visual);
    }

    pub fn set_snap_preview(&mut self, entity: Entity, preview: Option<SnapPreview>) {
        match preview {
            Some(preview) => {
                self.app.world_mut().entity_mut(entity).insert(preview);
            }
            None => {
                self.app
                    .world_mut()
                    .entity_mut(entity)
                    .remove::<SnapPreview>();
            }
        }
    }

    pub fn clear_snap_previews(&mut self, output: Entity) {
        let windows: Vec<Entity> = self
            .app
            .world_mut()
            .try_query::<(Entity, &OnOutput, &SnapPreview)>()
            .map(|mut query| {
                query
                    .iter(self.app.world())
                    .filter(|(_, on, _)| on.0 == output)
                    .map(|(entity, _, _)| entity)
                    .collect()
            })
            .unwrap_or_default();
        for window in windows {
            self.app
                .world_mut()
                .entity_mut(window)
                .remove::<SnapPreview>();
        }
    }

    pub fn animate_visual(&mut self, entity: Entity, animation: VisualAnimation) {
        self.app.world_mut().entity_mut(entity).insert(animation);
    }

    pub fn set_visual_follow(&mut self, output: Entity, offset_y: f64, progress: f64) {
        let world = self.app.world_mut();
        let windows = world
            .get::<OutputStage>(output)
            .map(|stage| stage.0.mode.windows())
            .unwrap_or_default();
        for entity in windows {
            if let Some(mut visual) = world.get_mut::<Visual>(entity) {
                visual.offset = Point::new(0.0, offset_y);
                visual.scale = 1.0 - progress * 0.08;
            }
        }
    }

    pub fn reset_visuals(&mut self, output: Entity) {
        let world = self.app.world_mut();
        let windows = world
            .get::<OutputStage>(output)
            .map(|stage| stage.0.mode.windows())
            .unwrap_or_default();
        for entity in windows {
            world.entity_mut(entity).insert(Visual::default());
        }
    }

    pub fn set_split_ratio(&mut self, output: Entity, ratio: crate::stage::Ratio) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.set_split_ratio(ratio);
        }
    }

    pub fn leave_split(&mut self, output: Entity, keep: Entity) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.leave_split(keep);
        }
    }

    pub fn map_window(&mut self, entity: Entity, output: Entity, area: Rect) {
        let world = self.app.world_mut();
        if world.get::<Unmapped>(entity).is_some() {
            world.entity_mut(entity).remove::<Unmapped>();
        }
        world.entity_mut(entity).insert(OnOutput(output));
        if world
            .get::<WorkArea>(output)
            .is_none_or(|current| current.0 != area)
        {
            world.entity_mut(output).insert(WorkArea(area));
        }
        if world.get::<ParentWindow>(entity).is_none() {
            if let Some(mut stage) = world.get_mut::<OutputStage>(output) {
                stage.0.focus_floating(entity);
            }
            world.entity_mut(entity).insert(TargetStates {
                activated: true,
                ..TargetStates::default()
            });
        }
    }

    pub fn unmap_window(&mut self, entity: Entity) {
        let world = self.app.world_mut();
        world.entity_mut(entity).insert(Unmapped);
        world.entity_mut(entity).remove::<LayoutRect>();
        if let Some(output) = world.get::<OnOutput>(entity).map(|output| output.0)
            && let Some(mut stage) = world.get_mut::<OutputStage>(output)
        {
            stage.0.remove(entity);
        }
    }

    pub fn tick_commit(&mut self, entity: Entity) {
        if let Some(mut count) = self.app.world_mut().get_mut::<CommitCount>(entity) {
            count.0 = count.0.saturating_add(1);
        }
    }

    pub fn focus_floating(&mut self, output: Entity, entity: Entity) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.focus_floating(entity);
        }
    }

    pub fn set_keyboard_focus(&mut self, target: crate::focus::FocusTarget) {
        self.app
            .world_mut()
            .resource_mut::<crate::KeyboardFocus>()
            .0 = target;
    }

    pub fn set_window_fullscreen(&mut self, entity: Entity, fullscreen: bool) {
        if let Some(mut states) = self.app.world_mut().get_mut::<TargetStates>(entity) {
            states.fullscreen = fullscreen;
        }
    }

    pub fn activate_floating_window(&mut self, output: Entity, entity: Entity) {
        let world = self.app.world_mut();
        if let Some(mut stage) = world.get_mut::<OutputStage>(output) {
            stage.0.focus_floating(entity);
        }
        if let Some(mut states) = world.get_mut::<TargetStates>(entity) {
            states.activated = true;
        }
    }

    pub fn raise_window(&mut self, entity: Entity) {
        let world = self.app.world_mut();
        let max = world
            .try_query::<&Stacking>()
            .map(|mut query| query.iter(world).map(|stack| stack.0).max().unwrap_or(0))
            .unwrap_or(0);
        if let Some(mut stacking) = world.get_mut::<Stacking>(entity) {
            stacking.0 = max.saturating_add(1);
        }
    }

    pub fn reassign_window_output(&mut self, entity: Entity, target: Entity) {
        let world = self.app.world_mut();
        if let Some(old) = world.get::<OnOutput>(entity).map(|on| on.0)
            && let Some(mut stage) = world.get_mut::<OutputStage>(old)
        {
            stage.0.remove(entity);
        }
        world.entity_mut(entity).insert(OnOutput(target));
        if let Some(mut stage) = world.get_mut::<OutputStage>(target) {
            stage.0.focus_floating(entity);
        }
    }

    pub fn set_output_power_level(&mut self, output: Entity, on: bool) -> bool {
        match self.app.world_mut().get_mut::<OutputPower>(output) {
            Some(mut power) => {
                let was_on = power.0 != PowerLevel::Off;
                power.0 = if on { PowerLevel::On } else { PowerLevel::Off };
                was_on
            }
            None => true,
        }
    }

    pub fn update_focus(&mut self) {
        crate::focus::update_focus(self.app.world_mut());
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

    pub fn set_power_state(&mut self, state: crate::system::PowerState) -> bool {
        let mut power = self
            .app
            .world_mut()
            .get_resource_mut::<crate::system::Power>()
            .expect("Power resource");
        if power.state == state {
            return false;
        }
        power.state = state;
        true
    }

    pub fn set_power_inhibited(&mut self, inhibited: bool) -> bool {
        let mut power = self.app.world_mut().resource_mut::<crate::system::Power>();
        if power.inhibited == inhibited {
            return false;
        }
        power.inhibited = inhibited;
        true
    }

    pub fn set_rotation(&mut self, rotation: Rotation) {
        self.app.world_mut().insert_resource(rotation);
    }

    pub fn apply_config(&mut self, config: nekoland_config::Config) {
        let world = self.app.world_mut();
        world.insert_resource(crate::ShellConfig(config.clone()));
        if let Some(mut rotation) = world.get_resource_mut::<Rotation>() {
            rotation.auto = config.rotation.applies_sensor();
            rotation.locked = config.rotation.locked;
        }
    }

    pub fn set_volume_percent(&mut self, percent: f64) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .volume
            .percent = percent;
    }

    pub fn set_volume_muted(&mut self, muted: bool) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .volume
            .muted = muted;
    }

    pub fn set_bluetooth_enabled(&mut self, enabled: bool) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .bluetooth
            .enabled = enabled;
    }

    pub fn toggle_do_not_disturb(&mut self) -> bool {
        let mut system = self
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>();
        system.do_not_disturb = !system.do_not_disturb;
        system.do_not_disturb
    }

    pub fn set_network_scanning(&mut self, scanning: bool) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .network
            .scanning = scanning;
    }

    pub fn set_network_error(&mut self, error: Option<String>) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .network
            .error = error;
    }

    pub fn set_password_ssid(&mut self, ssid: Option<String>) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>()
            .password_ssid = ssid;
    }

    pub fn set_control_page(&mut self, page: crate::system::QuickPage) {
        self.app
            .world_mut()
            .resource_mut::<crate::ControlCenter>()
            .page = page;
    }

    pub fn remove_notification(&mut self, id: u32) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::NotificationCenter>()
            .items
            .retain(|notification| notification.id != id);
    }

    pub fn clear_notifications(&mut self) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::NotificationCenter>()
            .items
            .clear();
    }

    pub fn toggle_volume_muted(&mut self) {
        let mut system = self
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>();
        system.volume.muted = !system.volume.muted;
    }

    pub fn set_last_activity(&mut self, at: Duration) {
        self.app
            .world_mut()
            .get_resource_mut::<crate::system::Power>()
            .expect("Power resource")
            .last_activity = at;
    }

    pub fn set_backlight_percent(&mut self, percent: f64) -> Option<f32> {
        let mut system = self
            .app
            .world_mut()
            .get_resource_mut::<crate::system::SystemStatus>()
            .expect("SystemStatus resource");
        if (system.backlight.percent - percent).abs() <= f64::EPSILON {
            return None;
        }
        system.backlight.percent = percent;
        system.backlight.available.then_some(percent as f32)
    }

    pub fn set_suspended_windows(&mut self, suspended: bool) {
        let world = self.app.world_mut();
        let windows: Vec<Entity> = world
            .query_filtered::<Entity, (With<Window>, Without<Unmapped>)>()
            .iter(world)
            .collect();
        for window in windows {
            if let Some(mut states) = world.get_mut::<TargetStates>(window) {
                states.suspended = suspended;
            }
        }
    }

    pub fn set_target_states(&mut self, entity: Entity, update: impl FnOnce(&mut TargetStates)) {
        if let Some(mut states) = self.app.world_mut().get_mut::<TargetStates>(entity) {
            update(&mut states);
        }
    }

    pub fn set_output_mode(&mut self, output: Entity, mode: OutputMode) {
        if self
            .app
            .world()
            .get::<OutputMode>(output)
            .is_none_or(|current| *current != mode)
        {
            self.app.world_mut().entity_mut(output).insert(mode);
        }
    }

    pub fn set_output_transform(&mut self, output: Entity, transform: nekoland_config::Transform) {
        if let Some(mut mode) = self.app.world_mut().get_mut::<OutputMode>(output) {
            mode.transform = transform;
        }
    }

    pub fn set_layout_rect(&mut self, entity: Entity, rect: Rect) {
        self.app
            .world_mut()
            .entity_mut(entity)
            .insert(LayoutRect(rect));
    }

    pub fn set_pending_transaction(&mut self, pending: crate::ops::PendingTransaction) {
        self.app.world_mut().insert_resource(pending);
    }

    pub fn set_output_position(&mut self, output: Entity, position: Point) {
        if self
            .app
            .world()
            .get::<OutputPosition>(output)
            .is_none_or(|current| current.0 != position)
        {
            self.app
                .world_mut()
                .entity_mut(output)
                .insert(OutputPosition(position));
        }
    }

    pub fn add_touchscreen(&mut self, device: impl Into<String>, output: Entity) {
        self.app
            .world_mut()
            .resource_mut::<InputDevices>()
            .touchscreens
            .insert(device.into(), output);
    }

    pub fn osk_set_pressed(
        &mut self,
        key: crate::osk::OskKeyId,
    ) -> Option<(Vec<String>, u32, bool)> {
        let mut osk = self.app.world_mut().get_resource_mut::<crate::osk::Osk>()?;
        osk.set_pressed(Some(key));
        Some((
            osk.alternates_for(key),
            osk.long_press_ms,
            matches!(osk.action(key), Some(crate::osk::OskKeyAction::Backspace)),
        ))
    }

    pub fn osk_show_alternates(&mut self, key: crate::osk::OskKeyId, screen: Rect) -> bool {
        let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() else {
            return false;
        };
        let options = osk.alternates_for(key);
        if options.is_empty() {
            return false;
        }
        let geometry = crate::osk::geometry(screen, &osk);
        let anchor = geometry
            .keys
            .iter()
            .find(|visual| visual.id == key)
            .map(|visual| visual.rect)
            .unwrap_or(geometry.keyboard);
        osk.alternate = Some(crate::osk::AlternatePopup {
            key,
            options,
            selected: 0,
            anchor,
        });
        true
    }

    pub fn osk_hide(&mut self) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.visible = false;
            osk.reason = None;
            osk.set_pressed(None);
        }
    }

    pub fn osk_manual_show(&mut self) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.visible = true;
            osk.reason = Some(crate::osk::OskReason::Manual);
        }
    }

    pub fn osk_manual_hide(&mut self) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.visible = false;
            osk.reason = None;
        }
    }

    pub fn osk_manual_toggle(&mut self) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.manual_toggle();
        }
    }

    pub fn osk_release_key(
        &mut self,
        key: crate::osk::OskKeyId,
        now: Duration,
    ) -> crate::osk::OskOutcome {
        self.app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .map(|mut osk| osk.release_key(key, now))
            .unwrap_or(crate::osk::OskOutcome::Nothing)
    }

    pub fn osk_cycle_mode(&mut self) -> Option<nekoland_config::OskMode> {
        self.app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .map(|mut osk| {
                osk.cycle_mode();
                osk.mode
            })
    }

    pub fn osk_scroll_candidates(&mut self, delta: isize, window: usize) -> bool {
        self.app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .is_some_and(|mut osk| osk.scroll_candidates(delta, window))
    }

    pub fn set_text_field_value(&mut self, entity: Entity, value: String) {
        if let Some(mut field) = self
            .app
            .world_mut()
            .get_mut::<crate::ui::UiTextField>(entity)
        {
            field.value = value;
        }
    }

    pub fn close_osd(&mut self) {
        self.app
            .world_mut()
            .resource_mut::<crate::ui::Osd>()
            .visible = false;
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

    pub fn spawn_text_field(&mut self, field: crate::ui::UiTextField) -> Entity {
        self.app.world_mut().spawn(field).id()
    }

    pub fn clear_text_field(&mut self, entity: Entity, placeholder: String) {
        let world = self.app.world_mut();
        if let Some(mut field) = world.get_mut::<crate::ui::UiTextField>(entity) {
            field.value.clear();
        }
        let _ = placeholder;
    }

    pub fn edit_text_field(
        &mut self,
        entity: Entity,
        edit: crate::ui::TextFieldEdit,
    ) -> Option<(String, bool)> {
        let world = self.app.world_mut();
        let (display, secret) = {
            let mut field = world.get_mut::<crate::ui::UiTextField>(entity)?;
            match edit {
                crate::ui::TextFieldEdit::Insert(text) => field.value.push_str(&text),
                crate::ui::TextFieldEdit::Backspace => {
                    let mut graphemes = unicode_segmentation::UnicodeSegmentation::graphemes(
                        field.value.as_str(),
                        true,
                    )
                    .collect::<Vec<_>>();
                    graphemes.pop();
                    field.value = graphemes.concat();
                }
            }
            let display = if field.secret {
                "•".repeat(
                    unicode_segmentation::UnicodeSegmentation::graphemes(
                        field.value.as_str(),
                        true,
                    )
                    .count(),
                )
            } else if field.value.is_empty() {
                field.placeholder.clone()
            } else {
                field.value.clone()
            };
            (display, field.secret)
        };
        Some((display, secret))
    }

    pub fn set_password_draft(&mut self, key: String, value: String) {
        self.app
            .world_mut()
            .insert_resource(crate::ui::UiPasswordDraft { key, value });
    }

    pub fn set_lock_state(&mut self, state: crate::system::LockState) {
        self.app
            .world_mut()
            .get_resource_mut::<crate::system::SessionLock>()
            .expect("SessionLock resource")
            .state = state;
    }

    pub fn close_transient_ui(&mut self) {
        let world = self.app.world_mut();
        {
            let mut panel = world.resource_mut::<crate::ControlCenter>();
            panel.open = false;
            panel.progress = 0.0;
        }
        world.resource_mut::<crate::ui::PowerMenu>().open = false;
        world
            .resource_mut::<crate::system::StatusBarReveal>()
            .visible = false;
    }

    pub fn set_power_menu(&mut self, open: bool) {
        let mut menu = self.app.world_mut().resource_mut::<crate::ui::PowerMenu>();
        menu.open = open;
        if !open {
            menu.confirm = None;
            menu.focus = 0;
        }
    }

    pub fn show_power_confirm(&mut self, action: crate::ui::PowerAction) {
        let mut menu = self.app.world_mut().resource_mut::<crate::ui::PowerMenu>();
        menu.open = true;
        menu.confirm = Some(action);
        menu.focus = 1;
    }

    pub fn cycle_power_menu_focus(&mut self, delta: isize) {
        let mut menu = self.app.world_mut().resource_mut::<crate::ui::PowerMenu>();
        let count = if menu.confirm.is_some() { 2 } else { 4 };
        menu.focus = (menu.focus as isize + delta).rem_euclid(count as isize) as usize;
    }

    pub fn cancel_power_confirm(&mut self) -> bool {
        let mut menu = self.app.world_mut().resource_mut::<crate::ui::PowerMenu>();
        if menu.confirm.take().is_some() {
            menu.focus = 0;
            return true;
        }
        menu.open = false;
        true
    }

    pub fn set_status_bar_reveal(&mut self, visible: bool) {
        self.app
            .world_mut()
            .resource_mut::<crate::system::StatusBarReveal>()
            .visible = visible;
    }

    pub fn set_control_center_progress(&mut self, progress: f64) {
        let mut panel = self.app.world_mut().resource_mut::<crate::ControlCenter>();
        panel.progress = progress.clamp(0.0, 1.0);
    }

    pub fn set_control_center(&mut self, open: bool, progress: f64) {
        let mut panel = self.app.world_mut().resource_mut::<crate::ControlCenter>();
        panel.open = open;
        panel.progress = progress.clamp(0.0, 1.0);
    }

    pub fn finish_top_gesture(&mut self, open: bool) {
        let mut panel = self.app.world_mut().resource_mut::<crate::ControlCenter>();
        panel.open = open;
        panel.progress = if open { 1.0 } else { 0.0 };
        if open {
            panel.opened_by = InputKind::Touch;
        }
    }

    pub fn toggle_control_center(&mut self, opened_by: InputKind) -> bool {
        let mut panel = self.app.world_mut().resource_mut::<crate::ControlCenter>();
        panel.open = !panel.open;
        panel.progress = if panel.open { 1.0 } else { 0.0 };
        if panel.open {
            panel.opened_by = opened_by;
            panel.focus = 0;
        }
        panel.open
    }

    pub fn open_control_center(&mut self, page: crate::system::QuickPage, opened_by: InputKind) {
        let mut panel = self.app.world_mut().resource_mut::<crate::ControlCenter>();
        panel.open = true;
        panel.progress = 1.0;
        panel.page = page;
        panel.focus = 0;
        panel.opened_by = opened_by;
    }

    pub fn toggle_wifi(&mut self) -> (bool, bool) {
        let mut system = self
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>();
        let available = system.network.available;
        system.network.enabled = !system.network.enabled;
        system.network.connected = None;
        (available, system.network.enabled)
    }

    pub fn toggle_bluetooth(&mut self) -> (bool, bool) {
        let mut system = self
            .app
            .world_mut()
            .resource_mut::<crate::system::SystemStatus>();
        let enabled = !system.bluetooth.enabled;
        system.bluetooth.enabled = enabled;
        (system.bluetooth.available, enabled)
    }

    pub fn set_edge_gesture_start(&mut self, edge: crate::policy::EdgeGestureStart) {
        self.app.world_mut().insert_resource(edge);
    }

    pub fn split(
        &mut self,
        output: Entity,
        first: Entity,
        second: Entity,
        ratio: crate::stage::Ratio,
    ) -> bool {
        let world = self.app.world();
        let area = world
            .get::<WorkArea>(output)
            .map(|area| area.0)
            .unwrap_or_else(|| {
                world
                    .get::<OutputMode>(output)
                    .map(|mode| {
                        let size = mode.logical_size();
                        Rect::new(0.0, 0.0, size.width, size.height)
                    })
                    .unwrap_or_default()
            });
        let minima: Vec<(Entity, f64)> = world
            .try_query::<(Entity, &SizeHints)>()
            .map(|mut query| {
                query
                    .iter(world)
                    .map(|(entity, hints)| {
                        (
                            entity,
                            if area.height > area.width {
                                hints.min.height
                            } else {
                                hints.min.width
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let minimum = |entity| {
            minima
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map_or(0.0, |(_, min)| *min)
        };
        let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) else {
            return false;
        };
        stage
            .0
            .enter_split(first, second, ratio, true, area, minimum)
            .is_ok()
    }

    pub fn return_from_overview(&mut self, output: Entity) {
        if let Some(mut stage) = self.app.world_mut().get_mut::<OutputStage>(output) {
            stage.0.return_from_overview();
        }
    }

    pub fn osk_clear_pressed(&mut self) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.set_pressed(None);
        }
    }

    pub fn osk_set_pressed_key(&mut self, key: crate::osk::OskKeyId) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.set_pressed(Some(key));
        }
    }

    pub fn osk_set_alternate_selected(&mut self, index: usize) -> Option<crate::osk::OskOutcome> {
        let mut osk = self.app.world_mut().get_resource_mut::<crate::osk::Osk>()?;
        osk.set_alternate_selected(index);
        if let Some(popup) = osk.alternate.take()
            && let Some(option) = popup.options.get(index)
        {
            return Some(crate::osk::OskOutcome::Commit(option.clone()));
        }
        None
    }

    pub fn osk_highlight_alternate(&mut self, index: usize) {
        if let Some(mut osk) = self.app.world_mut().get_resource_mut::<crate::osk::Osk>() {
            osk.set_alternate_selected(index);
        }
    }

    pub fn set_osk_text_input_presence(&mut self, present: bool) -> bool {
        let mut osk = self
            .app
            .world_mut()
            .get_resource_mut::<crate::osk::Osk>()
            .expect("Osk resource");
        let changed = osk.focused_has_text_input != present;
        osk.focused_has_text_input = present;
        if !present {
            osk.content_deactivated();
        }
        changed
    }

    pub fn set_initial_window_layout(
        &mut self,
        entity: Entity,
        states: TargetStates,
        canvas: Rect,
        target: Rect,
    ) {
        self.app.world_mut().entity_mut(entity).insert((
            states,
            CanvasRect(canvas),
            TargetRect(target),
            LayoutRect(target),
            LastConfigured {
                rect: target,
                states,
            },
        ));
    }

    pub fn set_ui_rect(&mut self, entity: Entity, rect: Rect) {
        if let Some(mut surface) = self.app.world_mut().get_mut::<crate::ui::UiSurface>(entity) {
            surface.rect = rect;
        }
    }

    pub fn switch_menu(&mut self, output: Entity, delta: isize) -> bool {
        let world = self.app.world_mut();
        crate::ui::switch_menu(world, output, delta)
    }

    pub fn set_menu(&mut self, open: Option<crate::ui::TopBarMenuKind>, opened_by: InputKind) {
        let world = self.app.world_mut();
        if let Some(mut menu) = world.get_resource_mut::<crate::ui::TopBarMenu>() {
            menu.set(open, opened_by);
        }
        if open.is_some() {
            let mut panel = world.resource_mut::<crate::ControlCenter>();
            panel.open = false;
            panel.progress = 0.0;
        }
    }

    pub fn apply_ui_action(
        &mut self,
        action: &UiAction,
        opened_by: InputKind,
    ) -> crate::ui::UiActionOutcome {
        crate::ui::apply_state_action(self.app.world_mut(), action, opened_by, Entity::PLACEHOLDER)
    }

    pub fn dismiss_menu(&mut self) -> bool {
        crate::ui::dismiss_menu(self.app.world_mut())
    }

    pub fn initial_configure(&mut self, entity: Entity) -> Option<(Size, Size, Point)> {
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
        let size = Size::new(
            (area.width * 0.72).clamp(320.0, (area.width - 48.0).max(320.0)),
            (area.height * 0.62).clamp(240.0, (area.height - 48.0).max(240.0)),
        );
        let title_height = {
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
        };
        let bounds = Size::new(area.width.max(1.0), area.height.max(1.0));
        let at = Point::new(
            viewport.x + area.x + (area.width - size.width) * 0.5,
            viewport.y + area.y + (area.height - size.height) * 0.5,
        );
        let states = TargetStates {
            activated: true,
            ..TargetStates::default()
        };
        self.app.world_mut().entity_mut(entity).insert((
            states,
            CanvasRect(crate::geometry::Rect::from_size(size, at)),
            TargetRect(crate::geometry::Rect::from_size(size, at)),
        ));
        Some((
            Size::new(size.width, (size.height - title_height).max(1.0)),
            bounds,
            at,
        ))
    }

    pub fn touch_owner(&self, output: Entity, point: Point) -> TouchOwner {
        let world = self.app.world();
        let Some(mode) = world.get::<OutputMode>(output) else {
            return TouchOwner::Client;
        };
        let display = mode.logical_size();
        if point.x < 0.0 || point.y < 0.0 || point.x >= display.width || point.y >= display.height {
            return TouchOwner::Client;
        }
        let locked = world
            .get_resource::<crate::system::SessionLock>()
            .is_some_and(|lock| lock.state != crate::system::LockState::Unlocked);
        if locked {
            return TouchOwner::Client;
        }
        let power_off = world
            .get_resource::<crate::system::Power>()
            .is_some_and(|power| {
                matches!(
                    power.state,
                    crate::system::PowerState::Off | crate::system::PowerState::Suspending
                )
            });
        if power_off {
            return TouchOwner::Compositor;
        }
        let power_menu = world
            .get_resource::<crate::ui::PowerMenu>()
            .is_some_and(|menu| menu.open);
        if power_menu {
            return TouchOwner::Client;
        }
        let config = world
            .get_resource::<crate::ShellConfig>()
            .map(|config| config.0.gestures.clone())
            .unwrap_or_default();
        if point.y < config.top_edge as f64
            || point.y >= display.height - config.bottom_edge as f64
            || point.x >= display.width - config.right_edge as f64
        {
            return TouchOwner::Compositor;
        }
        if let Some(osk) = world
            .get_resource::<crate::osk::Osk>()
            .filter(|osk| osk.visible)
        {
            let screen = Rect::new(0.0, 0.0, display.width, display.height);
            if crate::osk::keyboard_rect(screen, osk).contains(point) {
                return TouchOwner::Client;
            }
        }
        if world
            .try_query::<(Entity, &crate::ui::UiSurface)>()
            .is_some_and(|mut query| {
                query
                    .iter(world)
                    .any(|(_, surface)| surface.output == output && surface.rect.contains(point))
            })
        {
            return TouchOwner::Client;
        }
        if let Some(stage) = world.get::<OutputStage>(output) {
            let windows: Vec<Entity> = world
                .try_query::<(Entity, &crate::components::OnOutput, &LayoutRect)>()
                .map(|mut query| {
                    query
                        .iter(world)
                        .filter(|(entity, on, _)| {
                            on.0 == output
                                && world.get::<crate::components::Window>(*entity).is_some()
                                && world.get::<crate::components::Unmapped>(*entity).is_none()
                        })
                        .filter(|(entity, _, _)| {
                            stage.0.mode.windows().contains(entity)
                                || matches!(&stage.0.mode, crate::stage::StageMode::Canvas)
                        })
                        .filter(|(_, _, rect)| rect.0.contains(point))
                        .map(|(entity, _, _)| entity)
                        .collect()
                })
                .unwrap_or_default();
            if !windows.is_empty() {
                return TouchOwner::Client;
            }
        }
        if world
            .try_query::<(Entity, &crate::components::OnOutput, &LayoutRect)>()
            .is_some_and(|mut query| {
                query.iter(world).any(|(entity, on, rect)| {
                    on.0 == output
                        && rect.0.contains(point)
                        && world.get::<crate::components::Window>(entity).is_none()
                })
            })
        {
            return TouchOwner::Client;
        }
        if let Some(stage) = world.get::<OutputStage>(output)
            && let crate::stage::StageMode::Split { ratio, .. } = &stage.0.mode
            && let Some(area) = world.get::<WorkArea>(output)
        {
            let vertical = area.0.height > area.0.width;
            if crate::stage::divider_hit(area.0, *ratio, vertical, point) {
                return TouchOwner::Client;
            }
        }
        TouchOwner::Compositor
    }

    pub fn popup_constraint(&self, _entity: Entity) -> Rect {
        Rect::new(0.0, 0.0, 800.0, 600.0)
    }

    pub fn action(&mut self, _entity: Entity, action: UiAction, opened_by: InputKind) {
        self.app
            .world_mut()
            .write_message(crate::policy::UiActionMsg {
                output: Entity::PLACEHOLDER,
                surface: Some(_entity),
                opened_by,
                action,
            });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchOwner {
    Client,
    Compositor,
}

#[cfg(test)]
mod tests {
    const WRITE_API: &[&str] = &[
        "action",
        "activate_floating_window",
        "activate_single",
        "add_touchscreen",
        "advance_clock",
        "animate_visual",
        "apply_config",
        "apply_ui_action",
        "arm_timer",
        "arm_timer_at",
        "begin_loop_iteration",
        "cancel_power_confirm",
        "center_in_viewport",
        "clear",
        "clear_notifications",
        "clear_snap_previews",
        "clear_text_field",
        "close_osd",
        "close_osk_form_picker",
        "close_transient_ui",
        "cycle_power_menu_focus",
        "deliver_timer",
        "despawn",
        "despawn_output",
        "dismiss_menu",
        "dispatch",
        "drain_backend_timers",
        "edit_text_field",
        "finish_top_gesture",
        "fire_due_timers",
        "focus_floating",
        "focus_side",
        "initial_configure",
        "leave_split",
        "load_osk_state",
        "map_window",
        "mark_configured",
        "maximize_window",
        "open_control_center",
        "osk_clear_pressed",
        "osk_cycle_mode",
        "osk_hide",
        "osk_highlight_alternate",
        "osk_manual_hide",
        "osk_manual_show",
        "osk_manual_toggle",
        "osk_release_key",
        "osk_scroll_candidates",
        "osk_set_alternate_selected",
        "osk_set_form",
        "osk_set_pressed",
        "osk_set_pressed_key",
        "osk_show_alternates",
        "osk_toggle_form_picker",
        "pan_canvas",
        "raise_window",
        "reassign_window_output",
        "relayout",
        "remove_from_stage",
        "remove_notification",
        "reset_visuals",
        "restore_window",
        "return_from_overview",
        "send",
        "set_backlight_percent",
        "set_bluetooth_enabled",
        "set_clock_now",
        "set_control_center",
        "set_control_center_progress",
        "set_control_page",
        "set_edge_gesture_start",
        "set_exclusive_zones",
        "set_initial_window_layout",
        "set_keyboard_focus",
        "set_last_activity",
        "set_layout_rect",
        "set_lock_state",
        "set_menu",
        "set_modal",
        "set_network_error",
        "set_network_scanning",
        "set_next_present",
        "set_osk_position",
        "set_osk_text_input_presence",
        "set_output_mode",
        "set_output_position",
        "set_output_power_level",
        "set_output_transform",
        "set_password_draft",
        "set_password_ssid",
        "set_pending_transaction",
        "set_power_inhibited",
        "set_power_menu",
        "set_power_state",
        "set_rotation",
        "set_snap_preview",
        "set_split_ratio",
        "set_status_bar_reveal",
        "set_suspended_windows",
        "set_target_states",
        "set_text_field_value",
        "set_ui_rect",
        "set_unmapped",
        "set_visual",
        "set_visual_follow",
        "set_volume_muted",
        "set_volume_percent",
        "set_window_canvas_geometry",
        "set_window_fullscreen",
        "set_work_area",
        "show_power_confirm",
        "snap_window",
        "spawn_layer",
        "spawn_output",
        "spawn_text_field",
        "spawn_window",
        "split",
        "stage_action",
        "stage_previous_app",
        "switch_menu",
        "sync_exclusive_zone",
        "sync_fullscreen_request",
        "sync_layer",
        "sync_output",
        "sync_output_assignment",
        "sync_window",
        "take_due_timers",
        "tick_commit",
        "timer_mut",
        "toggle_bluetooth",
        "toggle_control_center",
        "toggle_do_not_disturb",
        "toggle_volume_muted",
        "toggle_wifi",
        "unmap_window",
        "update",
        "update_focus",
    ];

    #[test]
    fn shell_write_api_matches_the_whitelist() {
        let source = include_str!("shell.rs");
        let mut found = Vec::new();
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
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

    use super::*;
    use crate::{ops::TimerKey, time::ClockMode, ui::UiAction};

    fn shell() -> Shell {
        Shell::new(nekoland_config::Config::default(), ClockMode::Manual)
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
    fn timer_messages_are_due_once() {
        let mut shell = shell();
        shell
            .timer_mut()
            .arm(TimerKey::Clock, Duration::from_millis(10));
        let fired = shell.fire_due_timers(Duration::from_millis(10));
        assert_eq!(fired, vec![TimerKey::Clock]);
        assert_eq!(shell.timer().armed_count(), 0);
    }

    #[test]
    fn due_timers_are_delivered_before_the_next_update() {
        let mut shell = shell();
        shell
            .timer_mut()
            .arm(TimerKey::Clock, Duration::from_millis(10));
        let due = shell.take_due_timers(Duration::from_millis(10));
        assert_eq!(due, vec![TimerKey::Clock]);
        assert_eq!(shell.timer().armed_count(), 0);

        let mut out = UpdateOutput::default();
        shell.update(
            &FrameInput {
                now: Duration::from_millis(10),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<FrameClock>().now >= Duration::from_millis(10));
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
        shell.action(entity, UiAction::ToggleControlCenter, InputKind::Touch);
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        let panel = shell
            .world()
            .get_resource::<crate::ControlCenter>()
            .copied()
            .unwrap();
        assert!(panel.open);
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
        shell.update(
            &FrameInput {
                now: Duration::from_millis(delay),
                next_present: Vec::new(),
            },
            &mut out,
        );
        assert!(shell.world().resource::<crate::ui::PowerMenu>().open);
    }

    #[test]
    fn power_menu_keyboard_focus_wraps_and_calendar_actions_update_month() {
        let mut shell = shell();
        shell.set_power_menu(true);
        shell.cycle_power_menu_focus(1);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 1);
        shell.cycle_power_menu_focus(-1);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 0);
        shell.cycle_power_menu_focus(-1);
        assert_eq!(shell.world().resource::<crate::ui::PowerMenu>().focus, 3);

        shell.action(
            Entity::PLACEHOLDER,
            UiAction::CalendarNext,
            InputKind::Touch,
        );
        let mut out = UpdateOutput::default();
        shell.update(&FrameInput::default(), &mut out);
        assert_eq!(
            shell
                .world()
                .resource::<crate::system::NotificationPanel>()
                .calendar_month_offset,
            1
        );
        shell.action(
            Entity::PLACEHOLDER,
            UiAction::CalendarPrevious,
            InputKind::Touch,
        );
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
