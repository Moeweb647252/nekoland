use super::*;

pub(super) fn apply_notification(state: &mut Nekoland, data: crate::dbus::NotificationData) {
    let received = state.clock_now();
    let notification = nekoland_shell::system::Notification {
        id: data.id,
        app_name: data.app_name,
        summary: data.summary,
        body: data.body,
        urgency: data.urgency,
        actions: data.actions,
        received,
    };
    state
        .shell
        .send(nekoland_shell::policy::SystemMsg::NotificationReceived(
            notification,
        ));
    state.queue_all_outputs();
}
