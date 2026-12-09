use super::*;

pub(crate) fn touch_long_press(
    state: &mut Nekoland,
    _output: Entity,
    entity: Entity,
    slot: u32,
    x: f64,
    y: f64,
) {
    let Some(surface) = state.ui.surface(entity) else {
        return;
    };
    let entity = surface.entity;
    let pos = surface.local(
        nekoland_shell::ui::UiComposite::of(state.shell.world(), entity),
        x,
        y,
    );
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
}

pub(crate) fn key_event_to(
    state: &mut Nekoland,
    entity: Entity,
    key: egui::Key,
    pressed: bool,
    repeat: bool,
    modifiers: egui::Modifiers,
) {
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
}

pub(crate) fn text_event_to(state: &mut Nekoland, output: Entity, entity: Entity, text: String) {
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
    let _ = (output, entity);
    state
        .ui
        .queue_events(entity, [egui::Event::Text(text)], ui::InputKind::Keyboard);
}
