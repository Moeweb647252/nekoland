use super::*;

pub(crate) fn set_keyboard_focus(state: &mut Nekoland, target: FocusTarget) {
    if let FocusTarget::Window(entity) = target {
        state
            .shell
            .send(nekoland_shell::policy::ClientMsg::Focus(entity));
    }
}

pub(crate) fn close_window(state: &mut Nekoland, entity: Entity) {
    if let Some(toplevel) = state.handles.toplevels.get(&entity) {
        toplevel.send_close();
    }
}

pub(crate) fn update_foreign_toplevel(state: &mut Nekoland, entity: Entity) {
    let Some(info) = state.shell.world().get::<AppInfo>(entity) else {
        return;
    };
    let (app_id, title) = (info.app_id.clone(), info.title.clone());
    let Some(handle) = state.session.foreign_toplevels.get(&entity) else {
        return;
    };
    let changed = handle.title() != title || handle.app_id() != app_id;
    if changed {
        handle.send_title(&title);
        handle.send_app_id(&app_id);
        handle.send_done();
    }
}

pub(crate) fn set_fullscreen(state: &mut Nekoland, entity: Entity, on: bool) {
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::FullscreenRequest(
            entity, on,
        ));
    if let Some(output) = state.shell.world().get::<OnOutput>(entity).map(|on| on.0) {
        let split = state
            .shell
            .world()
            .get::<OutputStage>(output)
            .is_some_and(|stage| stage.0.mode.kind() == StageKind::Split);
        if split {
            tracing::debug!("ignoring fullscreen request while split");
            return;
        }
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::HideStatusBar);
    }
    crate::transaction::finish(state, "superseded by fullscreen");
    state.arm_clock_timer();
}

pub(crate) fn focus_window(state: &mut Nekoland, entity: Entity) {
    let Some(output) = state.shell.world().get::<OnOutput>(entity).map(|on| on.0) else {
        return;
    };
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::Focus(entity));
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::Raised(entity));
    set_keyboard_focus(state, FocusTarget::Window(entity));
    state.queue_redraw(output);
}

pub(crate) fn raise_window(state: &mut Nekoland, entity: Entity) {
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::Raised(entity));
}

pub(crate) fn move_window(
    state: &mut Nekoland,
    entity: Entity,
    output_name: &str,
) -> Result<(), String> {
    let Some(target) = state.outputs.output_entities.get(output_name).copied() else {
        return Err(format!("no such output: {output_name}"));
    };
    if state
        .shell
        .world()
        .get::<nekoland_shell::components::Window>(entity)
        .is_none()
    {
        return Err("no such window".to_owned());
    }
    let old_output = state.shell.world().get::<OnOutput>(entity).map(|on| on.0);
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::MoveToOutput(
            entity, target,
        ));
    if let Some(old) = old_output {
        state.queue_redraw(old);
    }
    state.queue_redraw(target);
    Ok(())
}

pub(crate) fn rotate_output(
    state: &mut Nekoland,
    output_name: &str,
    transform: nekoland_ipc::TransformArg,
) -> Result<(), String> {
    let Some(entity) = state.outputs.output_entities.get(output_name).copied() else {
        return Err(format!("no such output: {output_name}"));
    };
    let transform = match transform {
        nekoland_ipc::TransformArg::Normal => nekoland_config::Transform::Normal,
        nekoland_ipc::TransformArg::Rotate90 => nekoland_config::Transform::Rotate90,
        nekoland_ipc::TransformArg::Rotate180 => nekoland_config::Transform::Rotate180,
        nekoland_ipc::TransformArg::Rotate270 => nekoland_config::Transform::Rotate270,
    };
    request_rotation(state, entity, transform);
    Ok(())
}

pub(crate) fn request_rotation(
    state: &mut Nekoland,
    entity: Entity,
    transform: nekoland_config::Transform,
) {
    if state
        .shell
        .world()
        .get::<OutputMode>(entity)
        .is_some_and(|mode| mode.transform == transform)
    {
        return;
    }
    if !state.touch_gestures.active.is_empty() {
        state.transaction.pending_rotation = Some(PendingRotation {
            output: entity,
            transform,
        });
        return;
    }
    apply_rotation(state, entity, transform);
}

fn apply_rotation(state: &mut Nekoland, entity: Entity, transform: nekoland_config::Transform) {
    if let Some(handle) = state.seat.get_touch() {
        handle.cancel(state);
    }
    state.touch_gestures = TouchGestures::default();
    let output_name = state
        .shell
        .world()
        .get::<OutputInfo>(entity)
        .map(|info| info.name.clone());
    if let Some(texture) = output_name
        .as_deref()
        .and_then(|name| state.backend.output_texture(name))
    {
        state.transaction.rotation_snapshot = Some(RotationSnapshot {
            output: entity,
            texture,
            id: ElementId::new(),
            started: None,
        });
    }
    crate::transaction::finish(state, "superseded by rotation");
    let old_logical = state
        .shell
        .world()
        .get::<OutputMode>(entity)
        .map(|mode| mode.logical_size())
        .unwrap_or_default();
    let area = state
        .shell
        .world()
        .get::<OutputMode>(entity)
        .map(|mode| mode.logical_size_for(transform))
        .unwrap_or_default();
    let work_area = work_area_after_resize(state, entity, old_logical, area);
    state.shell.set_work_area(entity, work_area);
    crate::transaction::begin(state, entity, "rotation", Some(transform));
    state.queue_redraw(entity);
}

pub(crate) fn work_area_after_resize(
    state: &Nekoland,
    entity: Entity,
    old_size: ShellSize,
    new_size: ShellSize,
) -> ShellRect {
    let status_height = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| {
            nekoland_shell::system::Density::resolve(
                &config.0,
                output_has_touchscreen(state, entity),
                false,
            )
            .bar_height() as f64
        })
        .unwrap_or(28.0);
    let margins = state
        .outputs
        .iter()
        .find(|(id, _)| *id == entity)
        .map(|(_, output)| {
            let map = layer_map_for_output(output);
            if map.layers().next().is_none() {
                return (0.0, status_height, 0.0, 0.0);
            }
            let zone = map.non_exclusive_zone();
            (
                zone.loc.x as f64,
                (zone.loc.y as f64).max(status_height),
                old_size.width - (zone.loc.x + zone.size.w) as f64,
                old_size.height - (zone.loc.y + zone.size.h) as f64,
            )
        })
        .unwrap_or((0.0, status_height, 0.0, 0.0));
    ShellRect::new(
        margins.0,
        margins.1,
        (new_size.width - margins.0 - margins.2).max(1.0),
        (new_size.height - margins.1 - margins.3).max(1.0),
    )
}

pub(crate) fn finish_pending_rotation(state: &mut Nekoland) {
    if !state.touch_gestures.active.is_empty() {
        return;
    }
    if let Some(pending) = state.transaction.pending_rotation.take() {
        apply_rotation(state, pending.output, pending.transform);
    }
}

pub(crate) fn set_output_power(state: &mut Nekoland, entity: Entity, on: bool) {
    let was_on = state.shell.set_output_power_level(entity, on);
    if on {
        state.queue_redraw(entity);
    } else {
        state
            .outputs
            .redraw
            .insert(entity, crate::bridge::RedrawState::Idle);
        if was_on {
            clear_drm_output(state, entity);
        }
    }
}

fn clear_drm_output(state: &mut Nekoland, entity: Entity) {
    let Some(name) = state
        .shell
        .world()
        .get::<OutputInfo>(entity)
        .map(|info| info.name.clone())
    else {
        return;
    };
    let Some(tty) = state.backend.tty_mut() else {
        return;
    };
    if let Some(output) = tty.outputs.iter_mut().find(|output| output.name == name)
        && let Err(error) = output.clear()
    {
        tracing::warn!(%error, output = %name, "failed to switch the output off");
    }
}
