use super::*;

pub(crate) fn sync_output_mode(
    state: &mut Nekoland,
    entity: Entity,
    mode: nekoland_shell::components::OutputMode,
) {
    let (exclusive, position) = {
        let world = state.shell.world();
        let previous_full = world
            .get::<nekoland_shell::components::OutputMode>(entity)
            .map(|previous| previous.logical_size())
            .unwrap_or_default();
        let next_full = mode.logical_size();
        (
            world
                .get::<nekoland_shell::components::ExclusiveZones>(entity)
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
                }),
            world
                .get::<nekoland_shell::components::OutputPosition>(entity)
                .map(|position| position.0)
                .unwrap_or_default(),
        )
    };
    state.shell.sync_output(entity, mode, exclusive, position);
}

pub(crate) fn sync_output_position(
    state: &mut Nekoland,
    entity: Entity,
    position: nekoland_shell::geometry::Point,
) {
    let (mode, exclusive) = {
        let world = state.shell.world();
        (
            world
                .get::<nekoland_shell::components::OutputMode>(entity)
                .cloned(),
            world
                .get::<nekoland_shell::components::ExclusiveZones>(entity)
                .map(|zones| zones.0)
                .unwrap_or_default(),
        )
    };
    if let Some(mode) = mode {
        state.shell.sync_output(entity, mode, exclusive, position);
    }
}
use nekoland_shell::geometry::Scale120;
use smithay::output::{Mode, Output, Scale};

impl Nekoland {
    pub(crate) fn apply_output_change(&mut self, change: nekoland_shell::OutputChange) {
        let Some(output) = self
            .outputs
            .iter()
            .find(|(entity, _)| *entity == change.entity)
            .map(|(_, output)| output.clone())
        else {
            return;
        };
        let Some(current) = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputMode>(change.entity)
            .cloned()
        else {
            return;
        };
        if self
            .transaction
            .transactions
            .active()
            .is_some_and(|active| active.output == change.entity && active.transform.is_some())
        {
            return;
        }
        if let Some(transform) = change.transform
            && current.transform != transform
        {
            crate::transaction::apply_output_transform(self, change.entity, transform);
        }
        if let Some(scale) = change.scale
            && current.scale != scale
        {
            self.apply_output_scale_value(change.entity, &output, scale);
        }
    }

    fn apply_output_scale_value(&mut self, entity: Entity, output: &Output, scale: Scale120) {
        let Some(name) = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputInfo>(entity)
            .map(|info| info.name.clone())
        else {
            return;
        };
        let old_logical = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputMode>(entity)
            .map(|mode| mode.logical_size())
            .unwrap_or_default();
        let scale = scale.to_f64();
        match &mut self.backend {
            Backend::Headless(backend) => {
                if let Some(headless) = backend
                    .outputs
                    .iter_mut()
                    .find(|candidate| candidate.name == name)
                {
                    headless.set_scale(scale);
                }
            }
            Backend::Tty(backend) => {
                if let Some(tty_output) = backend
                    .outputs
                    .iter_mut()
                    .find(|candidate| candidate.name == name)
                {
                    tty_output.set_scale(scale);
                }
            }
        }
        output.change_current_state(None, None, Some(Scale::Fractional(scale)), None);
        let Some(mut mode) = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputMode>(entity)
            .cloned()
        else {
            return;
        };
        mode.scale = Scale120::from_f64(scale);
        sync_output_mode(self, entity, mode.clone());
        self.reflow_output(entity, old_logical, mode.logical_size());
    }

    /// 06 §10: bring back a cached output when its `[output.*].enabled` flips
    /// back to true. The backend rebuilds the physical output; the bridge re-
    /// registers the wl_output global and the shell entity, then lets the
    /// normal per-output pass below apply mode/scale/position/rotation.
    fn restore_disabled_outputs(&mut self, config: &nekoland_config::Config) {
        let disabled = self.backend.disabled_outputs();
        for cached in disabled {
            if !config
                .output
                .settings_for(&cached.name, cached.internal)
                .enabled
            {
                continue;
            }
            let name = cached.name;
            let Some((output, internal, headless_touch)) =
                self.backend.restore_output(&name, config)
            else {
                tracing::warn!(output = %name, "failed to restore a disabled output");
                continue;
            };
            self.register_restored_output(&name, output, internal, headless_touch);
        }
    }

    /// 06 §10: turn off outputs whose `[output.*].enabled` is false. Refuses
    /// (with a warning) when that would leave no usable output. Windows move
    /// to the remaining output through `Shell::despawn`.
    fn disable_disabled_outputs(&mut self, config: &nekoland_config::Config) {
        let candidates: Vec<(Entity, String, bool)> = self
            .outputs
            .iter()
            .filter_map(|(entity, _)| {
                let info = self
                    .shell
                    .world()
                    .get::<nekoland_shell::components::OutputInfo>(*entity)?;
                Some((*entity, info.name.clone(), info.internal))
            })
            .collect();
        for (entity, name, internal) in candidates {
            let settings = config.output.settings_for(&name, internal);
            if settings.enabled {
                continue;
            }
            if !self.some_output_stays_enabled(entity, config) {
                tracing::warn!(
                    output = %name,
                    "refusing to disable the last enabled output (06 §10)"
                );
                continue;
            }
            self.disable_output_entity(entity, &name);
        }
    }

    fn some_output_stays_enabled(
        &self,
        excluding: Entity,
        config: &nekoland_config::Config,
    ) -> bool {
        self.outputs.iter().any(|(entity, _)| {
            *entity != excluding
                && self
                    .shell
                    .world()
                    .get::<nekoland_shell::components::OutputInfo>(*entity)
                    .is_some_and(|info| {
                        config
                            .output
                            .settings_for(&info.name, info.internal)
                            .enabled
                    })
        })
    }

    fn disable_output_entity(&mut self, entity: Entity, name: &str) {
        // Clean up even if no wl_output global was ever registered for this
        // entity: the active/disabled bookkeeping must still be consistent.
        if let Some(global) = self.outputs.output_globals.remove(name) {
            self.dh.remove_global::<Self>(global);
        }
        if let Some((_, output)) = self.outputs.iter().find(|(id, _)| *id == entity) {
            output.leave_all();
        }
        self.outputs.retain(|(id, _)| *id != entity);
        self.outputs.output_entities.remove(name);
        if let Some(redraw) = self.outputs.redraw.remove(&entity)
            && let Some(key) = redraw.timer_key()
        {
            self.timers.disarm(key);
        }
        self.timers
            .disarm(&nekoland_shell::ops::TimerKey::HeadlessVBlank(
                entity.to_bits(),
            ));
        self.timers
            .disarm(&nekoland_shell::ops::TimerKey::EstimatedVBlank(
                entity.to_bits(),
            ));
        self.outputs.last_vblank.remove(&entity);
        self.outputs.pending_presentation.remove(&entity);
        self.outputs.element_buffers.remove(&entity);
        self.runtime.rotation_animation.forget(entity);
        if self.pointer_output == Some(entity) {
            self.pointer_output = None;
        }
        if self.tablet_output == Some(entity) {
            self.tablet_output = None;
        }
        self.touch_outputs.retain(|_, output| *output != entity);
        self.touch_device_outputs
            .retain(|_, output| *output != entity);
        if self
            .transaction
            .pending_rotation
            .as_ref()
            .is_some_and(|pending| pending.output == entity)
        {
            self.transaction.pending_rotation = None;
        }
        if self
            .transaction
            .transactions
            .active()
            .is_some_and(|active| active.output == entity)
        {
            crate::transaction::finish(self, "output disabled");
        }
        self.backend.disable_output(name);
        {
            let Nekoland { shell, runtime, .. } = self;
            runtime.ui.remove_output(entity);
            shell.despawn(entity);
        }
        // Removing the output drops keyboard focus; re-pick it now so no
        // client keeps focus from a dead output.
        crate::runtime::sync_keyboard_focus(self);
    }

    fn register_restored_output(
        &mut self,
        name: &str,
        output: Output,
        internal: bool,
        headless_touch: bool,
    ) {
        let physical = output.physical_properties();
        let mode = output
            .current_mode()
            .unwrap_or_else(|| smithay::output::Mode {
                size: Size::from((1, 1)),
                refresh: 60_000,
            });
        let scale = output.current_scale().fractional_scale();
        let global = output.create_global::<Self>(&self.dh);
        let entity = self.shell.spawn_output(
            nekoland_shell::components::OutputInfo {
                name: name.to_owned(),
                make: physical.make,
                model: physical.model,
                size_mm: (physical.size.w.max(0) as u32, physical.size.h.max(0) as u32),
                internal,
                enabled: true,
            },
            nekoland_shell::components::OutputMode {
                size_px: ShellSize::new(mode.size.w as f64, mode.size.h as f64),
                refresh_mhz: mode.refresh as u32,
                scale: Scale120::from_f64(scale),
                transform: nekoland_config::Transform::Normal,
            },
            ShellPoint::ZERO,
        );
        if headless_touch {
            self.shell
                .send(nekoland_shell::policy::SystemMsg::InputDevice(
                    nekoland_shell::policy::InputDeviceMsg::TouchscreenAdded {
                        device: format!("headless-touch:{name}"),
                        output: entity,
                    },
                ));
        }
        self.outputs.push((entity, output));
        self.outputs.output_entities.insert(name.to_owned(), entity);
        self.outputs.output_globals.insert(name.to_owned(), global);
        self.outputs
            .redraw
            .insert(entity, crate::bridge::RedrawState::Idle);
        // The config reload and startup paths both queue redraws after
        // `apply_output_config`, so the restored output gets its first frame
        // without a separate call here.
    }

    pub(crate) fn apply_output_config(
        &mut self,
        config: &nekoland_config::Config,
    ) -> Result<(), String> {
        if let Some(transform) = config.rotation.fixed_transform()
            && let Some((entity, _)) = self
                .outputs
                .first()
                .map(|(entity, output)| (*entity, output.clone()))
        {
            crate::bridge::request_rotation(self, entity, transform);
        }
        self.restore_disabled_outputs(config);
        self.disable_disabled_outputs(config);
        let outputs: Vec<(
            Entity,
            Output,
            String,
            bool,
            nekoland_shell::components::OutputMode,
        )> = self
            .outputs
            .iter()
            .filter_map(|(entity, output)| {
                let mode = self.shell.world().get::<OutputMode>(*entity).cloned()?;
                let info = self
                    .shell
                    .world()
                    .get::<nekoland_shell::components::OutputInfo>(*entity)?;
                Some((
                    *entity,
                    output.clone(),
                    info.name.clone(),
                    info.internal,
                    mode,
                ))
            })
            .collect();
        for (entity, output, name, internal, mut mode) in outputs {
            let settings = config.output.settings_for(&name, internal);
            let old_logical = mode.logical_size();
            let mut reflow =
                self.apply_output_mode(entity, &output, &name, &settings, &mut mode)?;
            reflow |= self.apply_output_scale(entity, &output, &name, &settings, &mut mode);
            self.apply_output_position(entity, &output, &settings);
            if reflow {
                self.reflow_output(entity, old_logical, mode.logical_size());
            }
            if settings.transform != mode.transform {
                crate::bridge::request_rotation(self, entity, settings.transform);
            }
        }
        Ok(())
    }

    fn apply_output_mode(
        &mut self,
        entity: Entity,
        output: &Output,
        name: &str,
        settings: &nekoland_config::OutputSettings,
        mode: &mut nekoland_shell::components::OutputMode,
    ) -> Result<bool, String> {
        let Some(new_mode) = settings.mode else {
            return Ok(false);
        };
        if mode.size_px.width == new_mode.width as f64
            && mode.size_px.height == new_mode.height as f64
            && mode.refresh_mhz == new_mode.refresh_mhz
        {
            return Ok(false);
        }
        let physical = Size::<i32, smithay::utils::Physical>::from((
            new_mode.width as i32,
            new_mode.height as i32,
        ));
        match &mut self.backend {
            Backend::Headless(backend) => {
                if let Some(headless) = backend
                    .outputs
                    .iter_mut()
                    .find(|output| output.name == name)
                {
                    headless
                        .set_mode(&mut backend.renderer, physical, new_mode.refresh_mhz)
                        .map_err(|error| error.to_string())?;
                }
            }
            Backend::Tty(backend) => {
                if let Some(tty_output) = backend
                    .outputs
                    .iter_mut()
                    .find(|output| output.name == name)
                {
                    tty_output
                        .set_mode(&mut backend.renderer, physical, new_mode.refresh_mhz)
                        .map_err(|error| error.to_string())?;
                    tty_output.mode = Mode {
                        size: physical,
                        refresh: new_mode.refresh_mhz as i32,
                    };
                }
            }
        }
        let smithay_mode = Mode {
            size: physical,
            refresh: new_mode.refresh_mhz as i32,
        };
        output.change_current_state(Some(smithay_mode), None, None, None);
        output.set_preferred(smithay_mode);
        mode.size_px = ShellSize::new(new_mode.width as f64, new_mode.height as f64);
        mode.refresh_mhz = new_mode.refresh_mhz;
        sync_output_mode(self, entity, mode.clone());
        Ok(true)
    }

    fn apply_output_scale(
        &mut self,
        entity: Entity,
        output: &Output,
        name: &str,
        settings: &nekoland_config::OutputSettings,
        mode: &mut nekoland_shell::components::OutputMode,
    ) -> bool {
        let Some(scale) = settings.scale else {
            return false;
        };
        if (mode.scale.to_f64() - scale).abs() <= f64::EPSILON {
            return false;
        }
        match &mut self.backend {
            Backend::Headless(backend) => {
                if let Some(headless) = backend
                    .outputs
                    .iter_mut()
                    .find(|output| output.name == name)
                {
                    headless.set_scale(scale);
                }
            }
            Backend::Tty(backend) => {
                if let Some(tty_output) = backend
                    .outputs
                    .iter_mut()
                    .find(|output| output.name == name)
                {
                    tty_output.set_scale(scale);
                }
            }
        }
        output.change_current_state(None, None, Some(Scale::Fractional(scale)), None);
        mode.scale = Scale120::from_f64(scale);
        sync_output_mode(self, entity, mode.clone());
        true
    }

    fn apply_output_position(
        &mut self,
        entity: Entity,
        output: &Output,
        settings: &nekoland_config::OutputSettings,
    ) {
        let position = ShellPoint::new(settings.position[0] as f64, settings.position[1] as f64);
        let changed_position = self
            .shell
            .world()
            .get::<OutputPosition>(entity)
            .is_none_or(|current| current.0 != position);
        if !changed_position {
            return;
        }
        output.change_current_state(
            None,
            None,
            None,
            Some(Point::from((settings.position[0], settings.position[1]))),
        );
        sync_output_position(self, entity, position);
    }

    fn reflow_output(&mut self, entity: Entity, old_logical: ShellSize, new_logical: ShellSize) {
        let _ = (old_logical, new_logical);
        crate::transaction::finish(self, "superseded by output config");
        self.queue_redraw(entity);
    }

    pub(crate) fn on_headless_vblank(&mut self, bits: u64) {
        let Some(entity) = Entity::try_from_bits(bits) else {
            return;
        };
        let now = self.clock_now();
        self.outputs.last_vblank.insert(entity, now);
        if let Some(refresh) = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputInfo>(entity)
            .and_then(|info| self.backend.output_refresh(&info.name))
        {
            let _ = refresh;
        }
        crate::bridge::present_headless_vblank(self, entity);
        if let Some(redraw) = self.outputs.redraw.get_mut(&entity)
            && redraw.on_vblank()
        {
            self.queue_redraw(entity);
        }
    }

    pub(crate) fn on_estimated_vblank(&mut self, key: nekoland_shell::ops::TimerKey) {
        let nekoland_shell::ops::TimerKey::EstimatedVBlank(bits) = &key else {
            return;
        };
        let Some(entity) = Entity::try_from_bits(*bits) else {
            return;
        };
        crate::bridge::complete_estimated_vblank(self, entity, &key);
    }

    pub fn on_drm_event(
        &mut self,
        event: smithay::backend::drm::DrmEvent,
        metadata: &mut Option<smithay::backend::drm::DrmEventMetadata>,
    ) {
        use smithay::backend::drm::DrmEvent;
        match event {
            DrmEvent::VBlank(crtc) => self.on_drm_vblank(crtc, metadata),
            DrmEvent::Error(error) => {
                tracing::warn!(%error, "DRM event error");
            }
        }
    }

    fn on_drm_vblank(
        &mut self,
        crtc: smithay::reexports::drm::control::crtc::Handle,
        metadata: &Option<smithay::backend::drm::DrmEventMetadata>,
    ) {
        let now = metadata
            .as_ref()
            .and_then(|metadata| match metadata.time {
                smithay::backend::drm::DrmEventTime::Monotonic(time) => {
                    (!time.is_zero()).then_some(time)
                }
                smithay::backend::drm::DrmEventTime::Realtime(_) => None,
            })
            .unwrap_or_else(|| self.clock_now());
        let seq = metadata
            .as_ref()
            .map(|metadata| metadata.sequence)
            .unwrap_or(0);
        let Some(tty) = self.backend.tty_mut() else {
            return;
        };
        let Some(output) = tty.outputs.iter_mut().find(|output| output.crtc == crtc) else {
            return;
        };
        let name = output.name.clone();
        let refresh = Duration::from_micros(1_000_000_000 / output.refresh_mhz.max(1) as u64);
        let frame_submitted = output.frame_submitted();
        let submission_failed = frame_submitted.is_err();
        if let Err(error) = frame_submitted {
            tracing::warn!(%error, %name, "DRM frame submission failed");
        }
        output.last_vblank = Some(now);
        let Some(entity) = self.outputs.output_entities.get(&name).copied() else {
            return;
        };
        self.outputs.last_vblank.insert(entity, now);
        let _ = refresh;
        use smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback;
        crate::bridge::present_drm_vblank(
            self,
            entity,
            now,
            seq as u64,
            wp_presentation_feedback::Kind::Vsync
                | wp_presentation_feedback::Kind::HwClock
                | wp_presentation_feedback::Kind::HwCompletion,
        );
        if let Some(redraw) = self.outputs.redraw.get_mut(&entity) {
            if submission_failed {
                redraw.on_vblank_error();
            } else if redraw.on_vblank() {
                self.queue_redraw(entity);
            }
        }
    }

    pub fn on_udev_event(&mut self, event: smithay::backend::udev::UdevEvent) {
        use smithay::backend::udev::UdevEvent;
        let Some(dev_id) = self.backend.tty().map(|tty| tty.dev_id) else {
            return;
        };
        match event {
            UdevEvent::Added { device_id, path } => {
                tracing::debug!(device_id, path = %path.display(), "DRM device added");
            }
            UdevEvent::Changed { device_id } if device_id == dev_id => {
                self.rescan_outputs();
            }
            UdevEvent::Removed { device_id } if device_id == dev_id => {
                self.remove_all_outputs();
            }
            _ => {}
        }
    }

    fn rescan_outputs(&mut self) {
        let config = self
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.clone())
            .unwrap_or_default();
        let result = self
            .backend
            .tty_mut()
            .ok_or_else(|| anyhow::anyhow!("TTY backend disappeared"))
            .and_then(|tty| tty.rescan_outputs(&config));
        match result {
            Ok((added, removed)) => {
                for name in removed {
                    self.unregister_output(&name);
                }
                for name in added {
                    // A reconnected connector may be disabled by config;
                    // `apply_output_config` runs the disable pass on reload,
                    // so turn it off immediately instead of flashing it.
                    let settings = {
                        let internal = self
                            .backend
                            .tty()
                            .and_then(|tty| tty.output(&name))
                            .is_some_and(|output| output.internal);
                        config.output.settings_for(&name, internal)
                    };
                    let entity = self.register_tty_output(&name);
                    if !settings.enabled
                        && let Some(entity) = entity
                        && self.some_output_stays_enabled(entity, &config)
                    {
                        self.disable_output_entity(entity, &name);
                    }
                }
                self.queue_all_outputs();
            }
            Err(error) => tracing::warn!(%error, "failed to rescan DRM outputs"),
        }
    }

    fn remove_all_outputs(&mut self) {
        let names: Vec<String> = self
            .backend
            .tty()
            .map(|tty| {
                tty.outputs
                    .iter()
                    .map(|output| output.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        for name in names {
            self.unregister_output(&name);
        }
        if let Some(tty) = self.backend.tty_mut() {
            tty.outputs.clear();
        }
    }

    fn register_tty_output(&mut self, name: &str) -> Option<Entity> {
        let (output, mode, scale, internal) = {
            let tty = self.backend.tty()?;
            let output = tty.output(name)?;
            (
                output.output.clone(),
                output.mode,
                output.scale,
                output.internal,
            )
        };
        if self.outputs.output_entities.contains_key(name) {
            return self.outputs.output_entities.get(name).copied();
        }
        let physical = output.physical_properties();
        let global = output.create_global::<Self>(&self.dh);
        let entity = self.shell.spawn_output(
            nekoland_shell::components::OutputInfo {
                name: name.to_owned(),
                make: physical.make,
                model: physical.model,
                size_mm: (physical.size.w.max(0) as u32, physical.size.h.max(0) as u32),
                internal,
                enabled: true,
            },
            nekoland_shell::components::OutputMode {
                size_px: ShellSize::new(mode.size.w as f64, mode.size.h as f64),
                refresh_mhz: mode.refresh as u32,
                scale: Scale120::from_f64(scale),
                transform: nekoland_config::Transform::Normal,
            },
            ShellPoint::ZERO,
        );
        self.outputs.push((entity, output));
        self.outputs.output_entities.insert(name.to_owned(), entity);
        self.outputs.output_globals.insert(name.to_owned(), global);
        self.outputs
            .redraw
            .insert(entity, crate::bridge::RedrawState::Idle);
        Some(entity)
    }

    fn unregister_output(&mut self, name: &str) {
        if let Some(global) = self.outputs.output_globals.remove(name) {
            self.dh.remove_global::<Self>(global);
        }
        if let Some(entity) = self.outputs.output_entities.remove(name) {
            self.outputs.retain(|(id, _)| *id != entity);
            if let Some(redraw) = self.outputs.redraw.remove(&entity)
                && let Some(key) = redraw.timer_key()
            {
                self.timers.disarm(key);
            }
            self.outputs.last_vblank.remove(&entity);
            self.outputs.pending_presentation.remove(&entity);
            {
                let Nekoland { shell, runtime, .. } = self;
                runtime.ui.remove_output(entity);
                shell.despawn(entity);
            }
        }
    }

    pub fn on_session_event(&mut self, event: smithay::backend::session::Event) {
        use smithay::backend::session::Event;
        match event {
            Event::PauseSession => {
                self.shell
                    .send(nekoland_shell::policy::SystemMsg::SessionActive(false));
                if let Some(tty) = self.backend.tty_mut() {
                    tty.pause();
                }
                let keys: Vec<_> = self
                    .outputs
                    .redraw
                    .values()
                    .filter_map(crate::bridge::RedrawState::timer_key)
                    .cloned()
                    .collect();
                for key in keys {
                    self.timers.disarm(&key);
                }
                self.outputs.redraw.clear();
            }
            Event::ActivateSession => {
                self.shell
                    .send(nekoland_shell::policy::SystemMsg::SessionActive(true));
                if let Some(tty) = self.backend.tty_mut()
                    && let Err(error) = tty.resume()
                {
                    tracing::warn!(%error, "failed to resume DRM session");
                }
                self.queue_all_outputs();
            }
        }
    }

    pub fn queue_redraw(&mut self, output: Entity) {
        self.outputs
            .redraw
            .entry(output)
            .or_insert(crate::bridge::RedrawState::Idle)
            .queue();
    }

    pub fn queue_all_outputs(&mut self) {
        let outputs: Vec<Entity> = self.outputs.iter().map(|(entity, _)| *entity).collect();
        for output in outputs {
            self.queue_redraw(output);
        }
    }

    pub fn queue_redraw_after_vblank(&mut self, output: Entity) {
        let state = self
            .outputs
            .redraw
            .entry(output)
            .or_insert(crate::bridge::RedrawState::Idle);
        *state = match *state {
            crate::bridge::RedrawState::WaitingForVBlank { .. } => {
                crate::bridge::RedrawState::WaitingForVBlank {
                    redraw_needed: true,
                }
            }
            _ => crate::bridge::RedrawState::Queued,
        };
    }
}
