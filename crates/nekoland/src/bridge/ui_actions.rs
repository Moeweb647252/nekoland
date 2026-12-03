use super::*;

pub(crate) fn process_pending_ui_actions(state: &mut Nekoland) {
    let actions = state.ui.take_actions();
    for (output, action) in actions {
        perform_ui_action(state, output, action);
    }
}

pub(super) fn dismiss_top_bar_menu(state: &mut Nekoland, output: Entity) -> bool {
    let open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .is_some_and(|menu| menu.open.is_some());
    if open {
        perform_ui_action(state, output, ui::UiAction::CloseTopBarMenu);
    }
    open
}

pub(crate) fn perform_ui_action(state: &mut Nekoland, output: Entity, action: ui::UiAction) {
    let opened_by = state.ui.last_input(output);
    state.shell.send(nekoland_shell::policy::UiActionMsg {
        output,
        surface: None,
        opened_by,
        action,
    });
    state.queue_redraw(output);
}

pub(super) fn handle_window_list_open(state: &mut Nekoland, output: Entity, window: Entity) {
    perform_ui_action(state, output, ui::UiAction::OpenWindow(window));
}
