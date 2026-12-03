use super::*;

fn active_internal_surface(state: &Nekoland, output: Entity) -> Option<Entity> {
    let switcher = state
        .shell
        .world()
        .get_resource::<nekoland_shell::switcher::Switcher>()
        .is_some_and(|switcher| switcher.visible)
        .then(|| {
            state
                .ui
                .surface_for(output, ui::SurfaceKind::Switcher)
                .map(|surface| surface.entity)
        })
        .flatten();
    let launchpad = state
        .shell
        .world()
        .get_resource::<nekoland_shell::apps::Launchpad>()
        .is_some_and(|launchpad| launchpad.open || launchpad.progress > 0.0)
        .then(|| {
            state
                .ui
                .surface_for(output, ui::SurfaceKind::Launchpad)
                .map(|surface| surface.entity)
        })
        .flatten();
    let window_list = state
        .shell
        .world()
        .get::<nekoland_shell::components::OutputStage>(output)
        .is_some_and(|stage| stage.0.mode.kind() == nekoland_shell::stage::StageKind::Overview)
        .then(|| {
            state
                .ui
                .surface_for(output, ui::SurfaceKind::WindowList)
                .map(|surface| surface.entity)
        })
        .flatten();
    let menu = state
        .shell
        .world()
        .get_resource::<ui::TopBarMenu>()
        .and_then(|menu| menu.open)
        .and_then(|kind| {
            state
                .ui
                .surface_for(output, ui::SurfaceKind::Menu(kind))
                .map(|surface| surface.entity)
        });
    let control_center_open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .is_some_and(|panel| panel.open || panel.progress > 0.0);
    let notification_open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationPanel>()
        .is_some_and(|panel| panel.open || panel.progress > 0.0);
    switcher
        .or(launchpad)
        .or(window_list)
        .or(menu)
        .or_else(|| {
            notification_open
                .then(|| {
                    state
                        .ui
                        .surface_for(output, ui::SurfaceKind::NotificationCenter)
                        .map(|surface| surface.entity)
                })
                .flatten()
        })
        .or_else(|| {
            control_center_open
                .then(|| {
                    state
                        .ui
                        .surface_for(output, ui::SurfaceKind::ControlCenter)
                        .map(|surface| surface.entity)
                })
                .flatten()
        })
        .or_else(|| {
            state
                .ui
                .surface_for(output, ui::SurfaceKind::TopBar)
                .map(|surface| surface.entity)
        })
}

pub(crate) fn switch_top_bar_menu(state: &mut Nekoland, output: Entity, delta: isize) -> bool {
    let switched = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .is_some_and(|menu| menu.open.is_some());
    if switched {
        state.shell.send(nekoland_shell::policy::UiActionMsg {
            output,
            surface: None,
            opened_by: state.ui.last_input(output),
            action: nekoland_shell::ui::UiAction::SwitchTopBarMenu(delta),
        });
        state.queue_redraw(output);
    }
    switched
}

pub(crate) fn pointer_moved(state: &mut Nekoland, output: Entity, x: f64, y: f64) {
    let Some(entity) = state.ui.surface_at(output, x, y) else {
        return;
    };
    let Some(pos) = state.ui.surface(entity).map(|surface| surface.local(x, y)) else {
        return;
    };
    state.ui.queue_events(
        entity,
        [egui::Event::PointerMoved(pos)],
        ui::InputKind::Pointer,
    );
    state.queue_redraw(output);
}

pub(crate) fn pointer_button(
    state: &mut Nekoland,
    output: Entity,
    x: f64,
    y: f64,
    button: egui::PointerButton,
    pressed: bool,
) {
    let Some(entity) = state.ui.surface_at(output, x, y) else {
        return;
    };
    let Some(pos) = state.ui.surface(entity).map(|surface| surface.local(x, y)) else {
        return;
    };
    state.ui.queue_events(
        entity,
        [egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::default(),
        }],
        ui::InputKind::Pointer,
    );
    state.queue_redraw(output);
}

pub(crate) fn pointer_axis(state: &mut Nekoland, output: Entity, dx: f64, dy: f64) {
    let Some(entity) =
        state
            .ui
            .surface_at(output, state.pointer_location.x, state.pointer_location.y)
    else {
        return;
    };
    state.ui.queue_events(
        entity,
        [egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(dx as f32, dy as f32),
            modifiers: egui::Modifiers::default(),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        }],
        ui::InputKind::Pointer,
    );
    state.queue_redraw(output);
}

pub(crate) fn touch_event(
    state: &mut Nekoland,
    output: Entity,
    slot: u32,
    x: f64,
    y: f64,
    phase: egui::TouchPhase,
) {
    let Some(surface) = state.ui.top_bar(output) else {
        return;
    };
    let entity = surface.entity;
    let pos = surface.local(x, y);
    let mut events = vec![egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(slot as u64),
        phase,
        pos,
        force: None,
    }];
    match phase {
        egui::TouchPhase::Start => {
            events.push(egui::Event::PointerMoved(pos));
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            });
        }
        egui::TouchPhase::Move => events.push(egui::Event::PointerMoved(pos)),
        egui::TouchPhase::End | egui::TouchPhase::Cancel => {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            });
            events.push(egui::Event::PointerGone);
        }
    }
    state.ui.queue_events(entity, events, ui::InputKind::Touch);
    state.queue_redraw(output);
}

pub(crate) fn touch_long_press(state: &mut Nekoland, output: Entity, slot: u32, x: f64, y: f64) {
    let Some(surface) = state.ui.top_bar(output) else {
        return;
    };
    let entity = surface.entity;
    let pos = surface.local(x, y);
    state.ui.queue_events(
        entity,
        [
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            },
            egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(slot as u64),
                phase: egui::TouchPhase::Cancel,
                pos,
                force: None,
            },
        ],
        ui::InputKind::Touch,
    );
    state.queue_redraw(output);
}

pub(crate) fn key_event(
    state: &mut Nekoland,
    output: Entity,
    key: egui::Key,
    pressed: bool,
    repeat: bool,
    modifiers: egui::Modifiers,
) {
    let Some(entity) = active_internal_surface(state, output) else {
        return;
    };
    state.ui.queue_events(
        entity,
        [egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers,
        }],
        ui::InputKind::Keyboard,
    );
    state.queue_redraw(output);
}

pub(crate) fn text_event(state: &mut Nekoland, output: Entity, text: String) {
    let Some(entity) = active_internal_surface(state, output) else {
        return;
    };
    if state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::InternalFocus>()
        .and_then(|focus| focus.0)
        .is_some()
    {
        edit_internal_field(state, InternalEdit::Insert(text));
        return;
    }
    state
        .ui
        .queue_events(entity, [egui::Event::Text(text)], ui::InputKind::Keyboard);
    state.queue_redraw(output);
}
