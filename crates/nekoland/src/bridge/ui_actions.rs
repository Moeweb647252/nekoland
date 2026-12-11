use super::*;

pub(crate) fn process_pending_ui_actions(state: &mut Nekoland) {
    let actions = state.ui.take_actions();
    for (output, surface, action) in actions {
        perform_ui_action(state, output, surface, action);
    }
}

pub(crate) fn perform_ui_action(
    state: &mut Nekoland,
    output: Entity,
    surface: Entity,
    action: ui::UiAction,
) {
    if action == ui::UiAction::ToggleTouchMode {
        state.ui.release_pointer_buttons();
    }
    let opened_by = state.ui.last_input_of(surface, output);
    state.shell.send(nekoland_shell::policy::UiActionMsg {
        output,
        surface: Some(surface),
        opened_by,
        action,
    });
}
