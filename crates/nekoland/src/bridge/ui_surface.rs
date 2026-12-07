use super::*;

pub(super) fn queue_events(
    state: &mut Nekoland,
    entity: Entity,
    events: impl IntoIterator<Item = egui::Event>,
    input: nekoland_shell::ui::InputKind,
) -> bool {
    let Some(rect) = state.ui.surface(entity).map(|surface| surface.rect) else {
        return false;
    };
    let composite = state
        .ui
        .surface(entity)
        .map(|_| nekoland_shell::ui::UiComposite::of(state.shell.world(), entity))
        .unwrap_or_default();
    let transformed = nekoland_shell::ui::UiSurface::composited_rect(rect, composite);
    let offset = egui::vec2(transformed.x as f32, transformed.y as f32);
    let composite_scale = composite.scale.0.max(1e-4);
    let localize = |event: egui::Event| match event {
        egui::Event::PointerMoved(pos) => {
            egui::Event::PointerMoved((pos - offset) / composite_scale)
        }
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        } => egui::Event::PointerButton {
            pos: (pos - offset) / composite_scale,
            button,
            pressed,
            modifiers,
        },
        egui::Event::Touch {
            device_id,
            id,
            phase,
            pos,
            force,
        } => egui::Event::Touch {
            device_id,
            id,
            phase,
            pos: (pos - offset) / composite_scale,
            force,
        },
        other => other,
    };
    state
        .ui
        .queue_events(entity, events.into_iter().map(localize), input)
}

pub(super) fn pointer_axis(
    state: &mut Nekoland,
    _output: Entity,
    entity: Entity,
    dx: f64,
    dy: f64,
) {
    queue_events(
        state,
        entity,
        [egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(dx as f32, dy as f32),
            modifiers: egui::Modifiers::default(),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        }],
        nekoland_shell::ui::InputKind::Pointer,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn touch_event(
    state: &mut Nekoland,
    _output: Entity,
    entity: Entity,
    slot: u32,
    x: f64,
    y: f64,
    phase: egui::TouchPhase,
    input: nekoland_shell::ui::InputKind,
) {
    let pos = egui::pos2(x as f32, y as f32);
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
    queue_events(state, entity, events, input);
}
