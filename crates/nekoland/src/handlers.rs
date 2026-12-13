use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    input::{SeatHandler, pointer::CursorImageStatus, tablet::TabletSeatHandler},
    output::Output,
    reexports::wayland_server::{
        Client, Resource,
        protocol::{wl_output, wl_seat, wl_surface::WlSurface},
    },
    utils::{Logical, Point, Rectangle, Serial},
    wayland::{buffer::BufferHandler, pointer_constraints::PointerConstraintsHandler},
    wayland::{
        compositor::{CompositorClientState, CompositorHandler, CompositorState},
        output::OutputHandler,
        seat::WaylandFocus,
        shell::{
            wlr_layer::{
                LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
                WlrLayerShellState,
            },
            xdg::{Configure, PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler},
        },
        shm::{ShmHandler, ShmState},
    },
};

use bevy_ecs::prelude::*;
use nekoland_shell::components::*;

use crate::{protocols::ClientState, runtime, state::Nekoland};

impl BufferHandler for Nekoland {
    fn buffer_destroyed(
        &mut self,
        _buffer: &smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer,
    ) {
    }
}

impl ShmHandler for Nekoland {
    fn shm_state(&self) -> &ShmState {
        &self.proto.shm
    }
}

impl SeatHandler for Nekoland {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut smithay::input::SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &smithay::input::Seat<Self>, focused: Option<&WlSurface>) {
        use smithay::wayland::selection::{
            data_device::set_data_device_focus, primary_selection::set_primary_focus,
        };
        let focus = focused.and_then(|surface| self.dh.get_client(surface.id()).ok());
        set_data_device_focus(&self.dh, seat, focus.clone());
        set_primary_focus(&self.dh, seat, focus);
        use smithay::wayland::text_input::TextInputSeat;
        let mut text_inputs = 0usize;
        seat.text_input().with_focused_text_input(|_, _| {
            text_inputs += 1;
        });
        let changed = self
            .shell
            .world()
            .get_resource::<nekoland_shell::osk::Osk>()
            .is_none_or(|osk| osk.focused_has_text_input != (text_inputs > 0));
        let message = if text_inputs > 0 {
            let physical_keyboard = self
                .shell
                .world()
                .get_resource::<nekoland_shell::components::InputDevices>()
                .is_some_and(|devices| devices.has_physical_keyboard());
            let tablet_mode = self
                .shell
                .world()
                .get_resource::<nekoland_shell::components::InputDevices>()
                .is_some_and(|devices| devices.tablet_mode);
            nekoland_shell::policy::SystemMsg::TextInput(
                nekoland_shell::policy::TextInputMsg::Activated {
                    content: nekoland_shell::osk::OskContentType::default(),
                    physical_keyboard,
                    tablet_mode,
                },
            )
        } else {
            nekoland_shell::policy::SystemMsg::TextInput(
                nekoland_shell::policy::TextInputMsg::Deactivated,
            )
        };
        self.shell.send(message);
        let _ = changed;
    }

    fn cursor_image(&mut self, _seat: &smithay::input::Seat<Self>, image: CursorImageStatus) {
        self.cursor_image = image;
    }
}

impl OutputHandler for Nekoland {}

impl TabletSeatHandler for Nekoland {
    type ToolFocus = WlSurface;
}

impl WlrLayerShellHandler for Nekoland {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.proto.layer_shell
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        wl_output: Option<wl_output::WlOutput>,
        layer_kind: smithay::wayland::shell::wlr_layer::Layer,
        namespace: String,
    ) {
        let output = wl_output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| {
                let active = self
                    .shell
                    .world()
                    .get_resource::<nekoland_shell::components::ActiveOutput>()
                    .and_then(|active| active.0);
                active
                    .and_then(|entity| {
                        self.outputs
                            .iter()
                            .find(|(candidate, _)| *candidate == entity)
                            .map(|(_, output)| output.clone())
                    })
                    .or_else(|| self.outputs.first().map(|(_, output)| output.clone()))
            });
        let Some(output) = output else {
            return;
        };
        let Some(output_entity) = self
            .outputs
            .iter()
            .find_map(|(entity, candidate)| (*candidate == output).then_some(*entity))
        else {
            return;
        };
        let layer = LayerSurface::new(surface, namespace);
        let _ = layer_map_for_output(&output).map_layer(&layer);
        let level = shell_layer_level(layer_kind);
        let keyboard = shell_layer_keyboard(layer.cached_state().keyboard_interactivity);
        let layer_entity =
            self.shell
                .spawn_layer(layer.namespace().to_owned(), output_entity, level, keyboard);
        self.handles.layers.insert(layer_entity, layer);
        self.shell
            .send(nekoland_shell::policy::ClientMsg::LayerMapped(layer_entity));
        sync_layer_work_area(self, output_entity);
        self.queue_redraw(output_entity);
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        let _ = self.popups.track_popup(popup.into());
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        for (entity, output) in self.outputs.clone() {
            let layer = layer_map_for_output(&output)
                .layers()
                .find(|layer| layer.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = layer {
                let layer_entity = self
                    .handles
                    .layers
                    .iter()
                    .find(|(_, candidate)| candidate.layer_surface() == &surface)
                    .map(|(entity, _)| *entity);
                if let Some(layer_entity) = layer_entity {
                    self.handles.layers.remove(&layer_entity);
                    self.shell
                        .send(nekoland_shell::policy::ClientMsg::LayerDestroyed(
                            layer_entity,
                        ));
                    self.shell.despawn(layer_entity);
                }
                layer_map_for_output(&output).unmap_layer(&layer);
                sync_layer_work_area(self, entity);
                self.queue_redraw(entity);
                runtime::sync_keyboard_focus(self);
                break;
            }
        }
    }
}

pub(crate) fn sync_layer_work_area(state: &mut Nekoland, output_entity: Entity) {
    let Some((_, output)) = state
        .outputs
        .iter()
        .find(|(entity, _)| *entity == output_entity)
    else {
        return;
    };
    let zone = layer_map_for_output(output).non_exclusive_zone();
    tracing::debug!(?zone, "layer exclusive zone updated");
    let raw = nekoland_shell::geometry::Rect::new(
        zone.loc.x as f64,
        zone.loc.y as f64,
        zone.size.w as f64,
        zone.size.h as f64,
    );
    let (mode, position) = {
        let world = state.shell.world();
        (
            world
                .get::<nekoland_shell::components::OutputMode>(output_entity)
                .cloned(),
            world
                .get::<nekoland_shell::components::OutputPosition>(output_entity)
                .map(|position| position.0)
                .unwrap_or_default(),
        )
    };
    if let Some(mode) = mode {
        state.shell.sync_output(output_entity, mode, raw, position);
    }
}

fn ensure_layer_configured(state: &mut Nekoland, surface: &WlSurface) {
    let Some((output_entity, output)) = state
        .outputs
        .iter()
        .find(|(_, output)| {
            layer_map_for_output(output)
                .layer_for_surface(surface, WindowSurfaceType::ALL)
                .is_some()
        })
        .map(|(entity, output)| (*entity, output.clone()))
    else {
        return;
    };
    let layer = {
        let mut map = layer_map_for_output(&output);
        map.arrange();
        map.layer_for_surface(surface, WindowSurfaceType::ALL)
            .cloned()
    };
    let Some(layer) = layer else {
        return;
    };
    let initial = smithay::wayland::compositor::with_states(surface, |states| {
        states
            .data_map
            .get::<LayerSurfaceData>()
            .is_some_and(|data| data.lock().unwrap().initial_configure_sent)
    });
    if !initial {
        layer.layer_surface().send_configure();
    }
    if let Some(entity) = state
        .handles
        .layers
        .iter()
        .find(|(_, candidate)| candidate.layer_surface() == layer.layer_surface())
        .map(|(entity, _)| *entity)
    {
        let geometry = layer.geometry();
        let level = shell_layer_level(layer.layer());
        let keyboard = shell_layer_keyboard(layer.cached_state().keyboard_interactivity);
        state.shell.sync_layer(
            entity,
            output_entity,
            nekoland_shell::geometry::Rect::new(
                geometry.loc.x as f64,
                geometry.loc.y as f64,
                geometry.size.w as f64,
                geometry.size.h as f64,
            ),
            level,
            keyboard,
        );
    }
    sync_layer_work_area(state, output_entity);
    state.queue_redraw(output_entity);
}

fn shell_layer_level(
    layer: smithay::wayland::shell::wlr_layer::Layer,
) -> nekoland_shell::components::LayerLevel {
    use nekoland_shell::components::LayerLevel;
    use smithay::wayland::shell::wlr_layer::Layer;
    match layer {
        Layer::Background => LayerLevel::Background,
        Layer::Bottom => LayerLevel::Bottom,
        Layer::Top => LayerLevel::Top,
        Layer::Overlay => LayerLevel::Overlay,
    }
}

fn shell_layer_keyboard(
    keyboard: smithay::wayland::shell::wlr_layer::KeyboardInteractivity,
) -> nekoland_shell::components::KeyboardInteractivity {
    use nekoland_shell::components::KeyboardInteractivity;
    use smithay::wayland::shell::wlr_layer::KeyboardInteractivity as WlrKeyboardInteractivity;
    match keyboard {
        WlrKeyboardInteractivity::None => KeyboardInteractivity::None,
        WlrKeyboardInteractivity::Exclusive => KeyboardInteractivity::Exclusive,
        WlrKeyboardInteractivity::OnDemand => KeyboardInteractivity::OnDemand,
    }
}

impl PointerConstraintsHandler for Nekoland {}

impl CompositorHandler for Nekoland {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.proto.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        let root = std::iter::successors(Some(surface.clone()), |surface| {
            smithay::wayland::compositor::get_parent(surface)
        })
        .last()
        .unwrap_or_else(|| surface.clone());
        let root_toplevel = runtime::surface_entity(&root)
            .is_some_and(|entity| self.handles.toplevels.contains_key(&entity));
        if !root_toplevel {
            ensure_layer_configured(self, surface);
        }
        self.popups.commit(surface);
        if let Some(smithay::desktop::PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
        {
            let _ = popup.send_configure();
        }
        runtime::after_commit(self, &root);
        if let Some(entity) = runtime::surface_entity(&root)
            && let Some(toplevel) = self.handles.toplevels.get(&entity).cloned()
            && !toplevel.is_initial_configure_sent()
        {
            toplevel_initial_configure(self, &toplevel);
        }
        if let Some(output) = runtime::surface_entity(&root)
            .and_then(|entity| {
                self.shell
                    .world()
                    .get::<OnOutput>(entity)
                    .map(|value| value.0)
            })
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
        {
            self.queue_redraw(output);
        }
    }
}

impl XdgShellHandler for Nekoland {
    fn xdg_shell_state(&mut self) -> &mut smithay::wayland::shell::xdg::XdgShellState {
        &mut self.proto.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = smithay::desktop::Window::new_wayland_window(surface.clone());
        let output = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::ActiveOutput>()
            .and_then(|active| active.0)
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
            .unwrap_or(Entity::PLACEHOLDER);
        let entity = self.shell.spawn_window();
        self.handles.windows.insert(entity, window);
        self.handles.toplevels.insert(entity, surface.clone());
        self.shell.sync_window(
            entity,
            Some(output),
            Some(""),
            Some(""),
            None,
            None,
            None,
            nekoland_shell::components::ParentChange::Keep,
            None,
            false,
        );
        runtime::set_surface_entity(surface.wl_surface(), entity);
        smithay::wayland::compositor::add_pre_commit_hook::<Nekoland, _>(
            surface.wl_surface(),
            |state, _dh, surface| crate::transaction::pre_commit(state, surface),
        );
        let foreign = self.proto.foreign_toplevels.new_toplevel::<Self>("", "");
        self.session.foreign_toplevels.insert(entity, foreign);
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let target = popup_target(self, &surface);
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_unconstrained_geometry(target);
            state.positioner = positioner;
        });
        let _ = self.popups.track_popup(surface.into());
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let Some(root) = smithay::desktop::find_popup_root_surface(&surface.clone().into()).ok()
        else {
            return;
        };
        let _ = self
            .popups
            .grab_popup(root, surface.into(), &self.seat, serial);
        let _ = seat;
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        let target = popup_target(self, &surface);
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_unconstrained_geometry(target);
            state.positioner = positioner;
        });
        let _ = surface.send_repositioned(token);
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            crate::bridge::set_fullscreen(self, entity, true);
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            crate::bridge::set_fullscreen(self, entity, false);
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            self.shell
                .send(nekoland_shell::policy::ClientMsg::MinimizeRequest(entity));
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            self.shell
                .send(nekoland_shell::policy::ClientMsg::MaximizeRequest(
                    entity, true,
                ));
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            self.shell
                .send(nekoland_shell::policy::ClientMsg::MaximizeRequest(
                    entity, false,
                ));
        }
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, serial: Serial) {
        let Some(entity) = runtime::entity_for_toplevel(self, &surface) else {
            return;
        };
        let Some(source) = begin_client_gesture(self, &surface, serial) else {
            return;
        };
        self.shell
            .send(nekoland_shell::policy::ClientMsg::MoveRequest {
                window: entity,
                source,
            });
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        serial: Serial,
        edges: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
    ) {
        let Some(entity) = runtime::entity_for_toplevel(self, &surface) else {
            return;
        };
        let Some(edges) = resize_edges(edges) else {
            return;
        };
        let Some(source) = begin_client_gesture(self, &surface, serial) else {
            return;
        };
        self.shell
            .send(nekoland_shell::policy::ClientMsg::ResizeRequest {
                window: entity,
                source,
                edges,
            });
    }

    fn show_window_menu(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        _serial: Serial,
        location: Point<i32, Logical>,
    ) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            self.shell
                .send(nekoland_shell::policy::ClientMsg::WindowMenuRequest {
                    window: entity,
                    pos: nekoland_shell::geometry::Point::new(location.x as f64, location.y as f64),
                });
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let Some(entity) = runtime::entity_for_toplevel(self, &surface) else {
            return;
        };
        let output = self
            .shell
            .world()
            .get::<OnOutput>(entity)
            .map(|on| on.0)
            .unwrap_or(Entity::PLACEHOLDER);
        if let Some(handle) = self.session.foreign_toplevels.remove(&entity) {
            self.proto.foreign_toplevels.remove_toplevel(&handle);
        }
        self.handles.windows.remove(&entity);
        self.handles.toplevels.remove(&entity);
        self.handles.window_icons.remove(&entity);
        self.handles.pending_window_icons.remove(&entity);
        crate::transaction::remove_window(self, entity);
        self.shell.despawn(entity);
        self.queue_redraw(output);
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        runtime::sync_window_info(self, &surface);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        runtime::sync_window_info(self, &surface);
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        runtime::sync_window_info(self, &surface);
    }

    fn ack_configure(&mut self, surface: WlSurface, configure: Configure) {
        let _ = (surface, configure);
    }
}

fn popup_target(
    state: &Nekoland,
    surface: &PopupSurface,
) -> Rectangle<i32, smithay::utils::Logical> {
    let empty = Rectangle::new((0, 0).into(), (800, 600).into());
    let Some(parent) = surface.get_parent_surface() else {
        return empty;
    };
    let root = std::iter::successors(Some(parent.clone()), |surface| {
        smithay::wayland::compositor::get_parent(surface)
    })
    .last()
    .unwrap_or(parent);
    let Some(entity) = runtime::surface_entity(&root) else {
        return empty;
    };
    let constraint = state.shell.popup_constraint(entity);
    Rectangle::new(
        (constraint.x as i32, constraint.y as i32).into(),
        (
            constraint.width.max(1.0) as i32,
            constraint.height.max(1.0) as i32,
        )
            .into(),
    )
}

fn begin_client_gesture(
    state: &mut Nekoland,
    surface: &ToplevelSurface,
    serial: Serial,
) -> Option<nekoland_shell::policy::GestureSource> {
    if let Some(touch) = state.seat.get_touch()
        && touch.has_grab(serial)
        && let Some(start) = touch.grab_start_data()
    {
        let slot = u32::try_from(i32::from(start.slot)).ok()?;
        if !state.touch_positions.contains_key(&slot) {
            return None;
        }
        if !start
            .focus
            .as_ref()
            .is_some_and(|(focus, _)| focus.same_client_as(&surface.wl_surface().id()))
        {
            return None;
        }
        let pos = state.touch_positions[&slot];
        let output = state.touch_outputs[&slot];
        state
            .touch_owners
            .insert(slot, nekoland_shell::TouchOwner::Gesture);
        state
            .touch_gestures
            .forget(nekoland_shell::gesture::TouchSlot(slot));
        state.client_touch_handover.insert(slot);
        state.shell.send(nekoland_shell::policy::OwnedTouch {
            slot: nekoland_shell::gesture::TouchSlot(slot),
            phase: nekoland_shell::gesture::TouchPhase::Down,
            pos,
            output,
            time: state.clock_now(),
            owner: nekoland_shell::TouchOwner::Gesture,
        });
        return Some(nekoland_shell::policy::GestureSource::Touch(
            nekoland_shell::gesture::TouchSlot(slot),
        ));
    }

    let pointer = state.seat.get_pointer()?;
    if !pointer.has_grab(serial) || state.pointer_owner_down.is_none() {
        return None;
    }
    let start = pointer.grab_start_data()?;
    if !start
        .focus
        .as_ref()
        .is_some_and(|(focus, _)| focus.same_client_as(&surface.wl_surface().id()))
    {
        return None;
    }
    let location = nekoland_shell::geometry::Point::new(start.location.x, start.location.y);
    let fallback = state.outputs.first()?.0;
    let (output, pos) =
        output_local_point(state.shell.world(), location).unwrap_or((fallback, location));
    state.pointer_owner_down = Some(nekoland_shell::TouchOwner::Gesture);
    state.client_pointer_handover = true;
    state
        .shell
        .send(nekoland_shell::policy::OwnedPointer::Move { output, pos });
    Some(nekoland_shell::policy::GestureSource::Pointer)
}

fn output_local_point(
    world: &World,
    location: nekoland_shell::geometry::Point,
) -> Option<(Entity, nekoland_shell::geometry::Point)> {
    let (entity, position, _mode) = world
        .try_query::<(Entity, &OutputPosition, &OutputMode)>()?
        .iter(world)
        .find(|(_, position, mode)| {
            let origin = position.0;
            let size = mode.logical_size();
            location.x >= origin.x
                && location.y >= origin.y
                && location.x < origin.x + size.width
                && location.y < origin.y + size.height
        })?;
    Some((
        entity,
        nekoland_shell::geometry::Point::new(location.x - position.0.x, location.y - position.0.y),
    ))
}

fn resize_edges(
    edge: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
) -> Option<nekoland_shell::policy::ResizeEdges> {
    use nekoland_shell::policy::ResizeEdges;
    use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge;
    Some(match edge {
        ResizeEdge::None => return None,
        ResizeEdge::Top => ResizeEdges::Top,
        ResizeEdge::Bottom => ResizeEdges::Bottom,
        ResizeEdge::Left => ResizeEdges::Left,
        ResizeEdge::TopLeft => ResizeEdges::TopLeft,
        ResizeEdge::BottomLeft => ResizeEdges::BottomLeft,
        ResizeEdge::Right => ResizeEdges::Right,
        ResizeEdge::TopRight => ResizeEdges::TopRight,
        ResizeEdge::BottomRight => ResizeEdges::BottomRight,
        _ => return None,
    })
}

fn toplevel_initial_configure(state: &mut Nekoland, surface: &ToplevelSurface) {
    use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{
        State, WmCapabilities,
    };
    let entity = runtime::entity_for_toplevel(state, surface);
    let (size, bounds, at) = entity
        .and_then(|entity| state.shell.initial_configure(entity))
        .map(|(size, bounds, at)| {
            (
                smithay::utils::Size::<i32, Logical>::from((
                    size.width.trunc().max(0.0) as i32,
                    size.height.trunc().max(0.0) as i32,
                )),
                smithay::utils::Size::<i32, Logical>::from((
                    bounds.width.round().max(1.0) as i32,
                    bounds.height.round().max(1.0) as i32,
                )),
                at,
            )
        })
        .unwrap_or((
            smithay::utils::Size::from((576, 496)),
            smithay::utils::Size::from((800, 600)),
            nekoland_shell::geometry::Point::new(112.0, 52.0),
        ));
    let client_size = size;
    let decoration = entity
        .and_then(|entity| {
            state
                .shell
                .world()
                .get::<nekoland_shell::components::Decoration>(entity)
        })
        .copied()
        .unwrap_or_default();
    // 06 §2: the rule's `mode` applies from the first configure, so a
    // maximized/fullscreen window must not receive a floating size first.
    let rule_mode = entity.and_then(|entity| state.shell.initial_rule_mode(entity));
    surface.with_pending_state(|pending| {
        pending.size = Some(client_size);
        pending.bounds = Some(bounds);
        pending.decoration_mode = Some(crate::bridge::decoration_mode(decoration));
        pending.states.set(State::Activated);
        match rule_mode {
            Some(nekoland_shell::policy::WindowRuleMode::Maximized) => {
                pending.states.set(State::Maximized);
            }
            Some(nekoland_shell::policy::WindowRuleMode::Fullscreen) => {
                pending.states.set(State::Fullscreen);
            }
            Some(nekoland_shell::policy::WindowRuleMode::Floating) | None => {}
        }
    });
    surface.send_configure();
    let _ = at;
    let _ = WmCapabilities::Fullscreen;
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::{
        components::{OutputInfo, OutputMode, OutputPosition},
        geometry::{Point as ShellPoint, Scale120, Size},
    };

    fn output(world: &mut World, name: &str, position: ShellPoint) -> Entity {
        world
            .spawn((
                OutputInfo {
                    name: name.to_owned(),
                    make: String::new(),
                    model: String::new(),
                    size_mm: (0, 0),
                    internal: false,
                    enabled: true,
                },
                OutputPosition(position),
                OutputMode {
                    size_px: Size::new(640.0, 480.0),
                    refresh_mhz: 60_000,
                    scale: Scale120::ONE,
                    transform: nekoland_config::Transform::Normal,
                },
            ))
            .id()
    }

    #[test]
    fn client_gesture_uses_the_output_under_the_global_grab_location() {
        let mut world = World::new();
        let first = output(&mut world, "headless-1", ShellPoint::ZERO);
        let second = output(&mut world, "headless-2", ShellPoint::new(640.0, 0.0));

        assert_eq!(
            output_local_point(&world, ShellPoint::new(700.0, 120.0)),
            Some((second, ShellPoint::new(60.0, 120.0)))
        );
        assert_eq!(
            output_local_point(&world, ShellPoint::new(10.0, 20.0)),
            Some((first, ShellPoint::new(10.0, 20.0)))
        );
        assert_eq!(output_local_point(&world, ShellPoint::new(-1.0, 0.0)), None);
    }
}
