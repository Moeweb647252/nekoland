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

pub(super) fn hide_banner_if_matches(state: &mut Nekoland, id: u32) {
    if state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationBanner>()
        .and_then(|banner| banner.notification.as_ref())
        .is_some_and(|notification| notification.id == id)
    {
        state
            .shell
            .send(nekoland_shell::policy::SystemMsg::HideNotification);
    }
}
