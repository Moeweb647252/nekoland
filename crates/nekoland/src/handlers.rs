use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    input::{SeatHandler, pointer::CursorImageStatus, tablet::TabletSeatHandler},
    output::Output,
    reexports::wayland_server::{
        Client, Resource,
        protocol::{wl_output, wl_seat, wl_surface::WlSurface},
    },
    utils::{Logical, Point, Serial},
    wayland::{buffer::BufferHandler, pointer_constraints::PointerConstraintsHandler},
    wayland::{
        compositor::{CompositorClientState, CompositorHandler, CompositorState},
        output::OutputHandler,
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
        let changed = self.shell.set_osk_text_input_presence(text_inputs > 0);
        if changed {
            crate::bridge::refresh_osk_work_area(
                self,
                self.outputs
                    .first()
                    .map(|(entity, _)| *entity)
                    .unwrap_or(Entity::PLACEHOLDER),
            );
            self.queue_all_outputs();
        }
    }

    fn cursor_image(&mut self, _seat: &smithay::input::Seat<Self>, _image: CursorImageStatus) {}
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
        _layer: smithay::wayland::shell::wlr_layer::Layer,
        namespace: String,
    ) {
        let output = wl_output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.outputs.first().map(|(_, output)| output.clone()));
        let Some(output) = output else {
            return;
        };
        let layer = LayerSurface::new(surface, namespace);
        let _ = layer_map_for_output(&output).map_layer(&layer);
        let output_entity = self
            .outputs
            .iter()
            .find_map(|(entity, candidate)| (*candidate == output).then_some(*entity));
        if let Some(output_entity) = output_entity {
            sync_layer_work_area(self, output_entity);
            self.queue_redraw(output_entity);
        }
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
    let area = nekoland_shell::geometry::Rect::new(
        zone.loc.x as f64,
        zone.loc.y as f64,
        zone.size.w as f64,
        zone.size.h as f64,
    );
    state.shell.sync_exclusive_zone(output_entity, area);
    crate::bridge::refresh_work_area(state, output_entity, "layer exclusive zone");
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
    sync_layer_work_area(state, output_entity);
    state.queue_redraw(output_entity);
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
        ensure_layer_configured(self, surface);
        self.popups.commit(surface);
        if let Some(smithay::desktop::PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
        {
            let _ = popup.send_configure();
        }
        runtime::after_commit(self, surface);
        let root = std::iter::successors(Some(surface.clone()), |surface| {
            smithay::wayland::compositor::get_parent(surface)
        })
        .last()
        .unwrap_or_else(|| surface.clone());
        if let Some(entity) = runtime::surface_entity(&root)
            && let Some(toplevel) = self.handles.toplevels.get(&entity).cloned()
            && !toplevel.is_initial_configure_sent()
        {
            toplevel_initial_configure(self, &toplevel);
        }
        if let Some(output) = runtime::surface_entity(surface)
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
        runtime::sync_keyboard_focus(self);
    }
}

impl XdgShellHandler for Nekoland {
    fn xdg_shell_state(&mut self) -> &mut smithay::wayland::shell::xdg::XdgShellState {
        &mut self.proto.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = smithay::desktop::Window::new_wayland_window(surface.clone());
        let output = self
            .outputs
            .first()
            .map(|(entity, _)| *entity)
            .unwrap_or(Entity::PLACEHOLDER);
        let entity = self.shell.spawn_window();
        self.handles.windows.insert(entity, window);
        self.handles.toplevels.insert(entity, surface.clone());
        self.shell.sync_output_assignment(entity, output);
        runtime::set_surface_entity(surface.wl_surface(), entity);
        smithay::wayland::compositor::add_pre_commit_hook::<Nekoland, _>(
            surface.wl_surface(),
            |state, _dh, surface| crate::transaction::pre_commit(state, surface),
        );
        self.handles.runtime.insert(entity, entity.to_bits());
        let foreign = self.proto.foreign_toplevels.new_toplevel::<Self>("", "");
        self.session.foreign_toplevels.insert(entity, foreign);
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let _ = positioner;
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
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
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
            self.shell.sync_fullscreen_request(entity, true);
            crate::bridge::set_fullscreen(self, entity, true);
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            self.shell.sync_fullscreen_request(entity, false);
            crate::bridge::set_fullscreen(self, entity, false);
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(entity) = runtime::entity_for_toplevel(self, &surface) {
            self.shell.set_unmapped(entity, true);
            if let Some(output) = self.shell.world().get::<OnOutput>(entity).map(|on| on.0) {
                self.shell.remove_from_stage(output, entity);
            }
        }
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let _ = (surface, seat, serial);
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
    ) {
        let _ = (surface, seat, serial, edges);
    }

    fn show_window_menu(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        location: Point<i32, Logical>,
    ) {
        let _ = (surface, seat, serial, location);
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
        self.shell.remove_from_stage(output, entity);
        if let Some(handle) = self.session.foreign_toplevels.remove(&entity) {
            self.proto.foreign_toplevels.remove_toplevel(&handle);
        }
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

fn toplevel_initial_configure(state: &mut Nekoland, surface: &ToplevelSurface) {
    use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{
        State, WmCapabilities,
    };
    let output = state.outputs.first().map(|(entity, _)| *entity);
    let (size, bounds, x, y) = output
        .and_then(|entity| {
            let world = state.shell.world();
            let area = world.get::<WorkArea>(entity)?;
            let viewport = world
                .get::<CanvasViewport>(entity)
                .copied()
                .unwrap_or_default();
            let width = (area.0.width * 0.72).clamp(320.0, (area.0.width - 48.0).max(320.0));
            let height = (area.0.height * 0.62).clamp(240.0, (area.0.height - 48.0).max(240.0));
            Some((
                smithay::utils::Size::<i32, Logical>::from((
                    width.round().max(1.0) as i32,
                    height.round().max(1.0) as i32,
                )),
                smithay::utils::Size::<i32, Logical>::from((
                    area.0.width.max(1.0) as i32,
                    area.0.height.max(1.0) as i32,
                )),
                viewport.x + area.0.x + (area.0.width - width) * 0.5,
                viewport.y + area.0.y + (area.0.height - height) * 0.5,
            ))
        })
        .unwrap_or((
            smithay::utils::Size::from((576, 496)),
            smithay::utils::Size::from((800, 600)),
            112.0,
            52.0,
        ));
    let title_height = output
        .map(|entity| {
            let world = state.shell.world();
            let touchscreen = world.get_resource::<InputDevices>().is_some_and(|devices| {
                devices
                    .touchscreens
                    .values()
                    .any(|mapped| *mapped == entity)
            });
            let density = world
                .get_resource::<nekoland_shell::ShellConfig>()
                .map(|config| nekoland_shell::ui::Density::resolve(&config.0, touchscreen, false))
                .unwrap_or(nekoland_shell::ui::Density::Compact);
            nekoland_shell::ui::UiMetrics::of(density).title_bar_height as f64
        })
        .unwrap_or(36.0);
    let client_size = smithay::utils::Size::<i32, Logical>::from((
        size.w,
        (size.h as f64 - title_height).max(1.0).round() as i32,
    ));
    surface.with_pending_state(|pending| {
        pending.size = Some(client_size);
        pending.bounds = Some(bounds);
        pending.decoration_mode = Some(
            smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode::ServerSide,
        );
        pending.states.set(State::Activated);
    });
    surface.send_configure();
    if let Some(entity) = runtime::entity_for_toplevel(state, surface) {
        let states = TargetStates {
            activated: true,
            ..TargetStates::default()
        };
        let rect = nekoland_shell::geometry::Rect::new(x, y, size.w as f64, size.h as f64);
        let output = state
            .shell
            .world()
            .get::<OnOutput>(entity)
            .map(|on| on.0)
            .unwrap_or(Entity::PLACEHOLDER);
        let viewport = state
            .shell
            .world()
            .get::<CanvasViewport>(output)
            .copied()
            .unwrap_or_default();
        let screen = nekoland_shell::geometry::Rect::new(
            rect.x - viewport.x,
            rect.y - viewport.y,
            rect.width,
            rect.height,
        );
        state
            .shell
            .set_initial_window_layout(entity, states, rect, screen);
    }
    let _ = WmCapabilities::Fullscreen;
}
