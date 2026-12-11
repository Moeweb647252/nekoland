use super::*;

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
    if on
        && let Some(output) = state.shell.world().get::<OnOutput>(entity).map(|on| on.0)
        && state
            .shell
            .world()
            .get::<OutputStage>(output)
            .is_some_and(|stage| stage.0.mode.kind() == StageKind::Split)
    {
        tracing::debug!("ignoring fullscreen request while split");
        return;
    }
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::FullscreenRequest(
            entity, on,
        ));
    crate::transaction::finish(state, "superseded by fullscreen");
}

pub(crate) fn focus_window(state: &mut Nekoland, entity: Entity) {
    let Some(_output) = state.shell.world().get::<OnOutput>(entity).map(|on| on.0) else {
        return;
    };
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::InteractedWith(entity));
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
    state
        .shell
        .send(nekoland_shell::policy::StageCmd::MoveToOutput {
            window: entity,
            output: target,
        });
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
    if !state.touch_owners.is_empty() {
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
    state.touch_owners.clear();
    state.touch_positions.clear();
    state.touch_outputs.clear();
    state.client_touch_handover.clear();
    state.client_pointer_handover = false;
    state.ui.clear_ui_touches();
    let output_name = state
        .shell
        .world()
        .get::<OutputInfo>(entity)
        .map(|info| info.name.clone());
    let old = state
        .shell
        .world()
        .get::<OutputMode>(entity)
        .map_or(Transform::Normal, |mode| {
            super::input_device::transform_from_config(mode.transform)
        });
    let new = super::input_device::transform_from_config(transform);
    if state.backend.tty().is_some() {
        if state
            .runtime
            .rotation_animation
            .request_capture(entity, old, new)
            && let Err(error) = super::capture_rotation_frame(state, entity)
        {
            tracing::warn!(%error, "failed to capture rotation snapshot");
            state.runtime.rotation_animation.cancel_capture(entity);
        }
    } else if let Some(texture) = output_name
        .as_deref()
        .and_then(|name| state.backend.output_texture(name))
    {
        state
            .runtime
            .rotation_animation
            .capture(entity, texture, old, new, state.clock_now());
    }
    crate::transaction::finish(state, "superseded by rotation");
    crate::transaction::begin(state, entity, "rotation", Some(transform));
    state.queue_redraw(entity);
}

pub(crate) fn finish_pending_rotation(state: &mut Nekoland) {
    if !state.touch_owners.is_empty() {
        return;
    }
    if let Some(pending) = state.transaction.pending_rotation.take() {
        apply_rotation(state, pending.output, pending.transform);
    }
}

pub(crate) fn set_output_power(state: &mut Nekoland, entity: Entity, on: bool, was_on: bool) {
    if on {
        state.queue_redraw(entity);
    } else {
        crate::bridge::reset_redraw(state, entity);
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
