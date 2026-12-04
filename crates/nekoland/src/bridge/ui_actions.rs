use super::*;

pub(crate) fn process_pending_ui_actions(state: &mut Nekoland) {
    let actions = state.ui.take_actions();
    for (output, action) in actions {
        perform_ui_action(state, output, action);
    }
}

pub(crate) fn perform_ui_action(state: &mut Nekoland, output: Entity, action: ui::UiAction) {
    let opened_by = state.ui.last_input(output);
    state.shell.send(nekoland_shell::policy::UiActionMsg {
        output,
        surface: None,
        opened_by,
        action,
    });
}
