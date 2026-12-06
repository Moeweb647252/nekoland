use smithay::{
    desktop::layer_map_for_output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::Serial,
    wayland::{
        compositor::with_states,
        shell::{
            wlr_layer::{KeyboardInteractivity, Layer},
            xdg::ToplevelSurface,
        },
    },
};

use bevy_ecs::prelude::*;
use nekoland_shell::components::*;

use crate::state::Nekoland;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceEntity(pub Entity);

pub fn set_surface_entity(surface: &WlSurface, entity: Entity) {
    with_states(surface, |states| {
        states
            .data_map
            .insert_if_missing_threadsafe(|| SurfaceEntity(entity));
    });
}

pub fn surface_entity(surface: &WlSurface) -> Option<Entity> {
    with_states(surface, |states| {
        states.data_map.get::<SurfaceEntity>().map(|value| value.0)
    })
}

pub fn entity_for_toplevel(_state: &Nekoland, surface: &ToplevelSurface) -> Option<Entity> {
    surface_entity(surface.wl_surface())
}

pub fn sync_window_info(state: &mut Nekoland, surface: &ToplevelSurface) {
    let Some(entity) = entity_for_toplevel(state, surface) else {
        return;
    };
    let (app_id, title, parent) = with_states(surface.wl_surface(), |states| {
        let data = states
            .data_map
            .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap();
        (
            data.app_id.clone().unwrap_or_default(),
            data.title.clone().unwrap_or_default(),
            data.parent.clone(),
        )
    });
    let parent_entity = parent
        .and_then(|surface| surface_entity(&surface))
        .filter(|parent| {
            state
                .shell
                .world()
                .get::<ParentWindow>(entity)
                .is_none_or(|current| current.0 != *parent)
        });
    state.shell.sync_window(
        entity,
        Some(output_of(state, entity)),
        &app_id,
        &title,
        None,
        None,
        parent_entity.map(Some),
        None,
        false,
    );
    crate::bridge::update_foreign_toplevel(state, entity);
}

pub fn after_commit(state: &mut Nekoland, surface: &WlSurface) {
    let root = std::iter::successors(Some(surface.clone()), |surface| {
        smithay::wayland::compositor::get_parent(surface)
    })
    .last()
    .unwrap_or_else(|| surface.clone());
    if let Some(window) = state
        .handles
        .windows
        .get(&surface_entity(&root).unwrap_or(Entity::PLACEHOLDER))
    {
        window.on_commit();
    }
    let Some(entity) = surface_entity(&root) else {
        return;
    };
    let Some(_toplevel) = state.handles.toplevels.get(&entity).cloned() else {
        return;
    };
    let (app_id, title, hints) = with_states(&root, |states| {
        let data = states
            .data_map
            .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap();
        let mut cached = states
            .cached_state
            .get::<smithay::wayland::shell::xdg::SurfaceCachedState>();
        let cached = cached.current();
        (
            data.app_id.clone().unwrap_or_default(),
            data.title.clone().unwrap_or_default(),
            Some(SizeHints {
                min: nekoland_shell::geometry::Size::new(
                    cached.min_size.w.max(0) as f64,
                    cached.min_size.h.max(0) as f64,
                ),
                max: nekoland_shell::geometry::Size::new(
                    cached.max_size.w.max(0) as f64,
                    cached.max_size.h.max(0) as f64,
                ),
            }),
        )
    });
    state.shell.sync_window(
        entity,
        Some(output_of(state, entity)),
        &app_id,
        &title,
        None,
        hints,
        None,
        None,
        false,
    );
    crate::bridge::update_foreign_toplevel(state, entity);
    let has_buffer =
        smithay::backend::renderer::utils::with_renderer_surface_state(&root, |state| {
            state.buffer().is_some()
        })
        .unwrap_or(false);
    let client_size =
        smithay::backend::renderer::utils::with_renderer_surface_state(&root, |state| {
            state.surface_size()
        })
        .flatten();
    let mapped = state.shell.world().get::<Unmapped>(entity).is_none();
    if has_buffer && !mapped && !enter_mapped_window(state, entity) {
        return;
    }
    if !has_buffer && mapped {
        leave_mapped_window(state, entity);
    }

    let size =
        client_size.map(|size| nekoland_shell::geometry::Size::new(size.w as f64, size.h as f64));
    let size_changed = size.is_some_and(|size| {
        state
            .shell
            .world()
            .get::<ClientSize>(entity)
            .is_none_or(|current| current.0 != size)
    });
    state.shell.sync_window(
        entity,
        Some(output_of(state, entity)),
        &app_id,
        &title,
        size,
        hints,
        None,
        None,
        true,
    );
    let _ = size_changed;
}

fn enter_mapped_window(state: &mut Nekoland, entity: Entity) -> bool {
    let output = output_of(state, entity);
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::Mapped(entity));
    if state
        .shell
        .world()
        .get::<OutputPower>(output)
        .is_some_and(|power| power.0 == PowerLevel::Off)
    {
        return false;
    }
    state.queue_redraw(output);
    sync_keyboard_focus(state);
    if let Some((_, smithay_output)) = state.outputs.iter().find(|(id, _)| *id == output) {
        use smithay::{desktop::space::SpaceElement, wayland::seat::WaylandFocus};
        if let Some(handle) = state.handles.windows.get(&entity) {
            if let Some(surface) = handle.wl_surface() {
                smithay_output.enter(&surface);
            }
            let area = state
                .shell
                .world()
                .get::<LayoutRect>(entity)
                .map(|rect| rect.0)
                .unwrap_or_default();
            handle.output_enter(
                smithay_output,
                smithay::utils::Rectangle::new(
                    smithay::utils::Point::from((area.x as i32, area.y as i32)),
                    smithay::utils::Size::from((area.width as i32, area.height as i32)),
                ),
            );
        }
    }
    true
}

fn leave_mapped_window(state: &mut Nekoland, entity: Entity) {
    let output = output_of(state, entity);
    crate::transaction::unmap_window(state, entity);
    state
        .shell
        .send(nekoland_shell::policy::ClientMsg::Unmapped(entity));
    state.queue_redraw(output);
    sync_keyboard_focus(state);
}

fn output_of(state: &Nekoland, entity: Entity) -> Entity {
    state
        .shell
        .world()
        .get::<OnOutput>(entity)
        .map(|value| value.0)
        .or_else(|| state.outputs.first().map(|(output, _)| *output))
        .unwrap_or(Entity::PLACEHOLDER)
}

pub fn sync_keyboard_focus(state: &mut Nekoland) {
    use smithay::wayland::seat::WaylandFocus;
    let target = *state
        .shell
        .world()
        .get_resource::<nekoland_shell::KeyboardFocus>()
        .unwrap_or(&nekoland_shell::KeyboardFocus(
            nekoland_shell::focus::FocusTarget::None,
        ));
    let active_output = state
        .shell
        .world()
        .get_resource::<nekoland_shell::components::ActiveOutput>()
        .and_then(|active| active.0);
    let layer_focus = state
        .outputs
        .iter()
        .filter(|(entity, _)| active_output.is_none_or(|active| *entity == active))
        .find_map(|(_, output)| {
            let map = layer_map_for_output(output);
            [Layer::Overlay, Layer::Top].into_iter().find_map(|layer| {
                map.layers_on(layer)
                    .rev()
                    .find(|surface| {
                        surface.cached_state().keyboard_interactivity
                            == KeyboardInteractivity::Exclusive
                    })
                    .map(|surface| surface.wl_surface().clone())
            })
        });
    let lock_focus = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SessionLock>()
        .filter(|lock| lock.state != nekoland_shell::system::LockState::Unlocked)
        .and_then(|_| {
            state
                .lock
                .surfaces
                .values()
                .next()
                .map(|surface| surface.wl_surface().clone())
        });
    let surface = lock_focus.or(layer_focus).or_else(|| match target.0 {
        nekoland_shell::focus::FocusTarget::Window(entity) => state
            .handles
            .windows
            .get(&entity)
            .and_then(|handle| handle.wl_surface().map(|surface| surface.into_owned())),
        _ => None,
    });
    let currently_focused = state
        .seat
        .get_keyboard()
        .and_then(|keyboard| keyboard.current_focus());
    if currently_focused != surface
        && let Some(keyboard) = state.seat.get_keyboard()
    {
        let serial = Serial::from(state.next_serial);
        state.next_serial = state.next_serial.saturating_add(1);
        keyboard.set_focus(state, surface, serial);
    }
}

pub fn output_enter(state: &mut Nekoland) {
    for (entity, output) in state.outputs.iter() {
        let stage = state
            .shell
            .world()
            .get::<OutputStage>(*entity)
            .map(|s| s.0.clone());
        let Some(stage) = stage else {
            continue;
        };
        for window in stage.mode.windows() {
            if let Some(handle) = state.handles.windows.get(&window) {
                let _ = handle;
            }
        }
        let _ = output;
    }
}

pub fn focus(state: &mut Nekoland) {
    sync_keyboard_focus(state);
}
