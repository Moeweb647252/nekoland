use super::*;

pub(crate) fn process_pending_ui_actions(state: &mut Nekoland) {
    let actions = state.ui.take_actions();
    for (output, action) in actions {
        perform_ui_action(state, output, action);
    }
}

pub(super) fn set_top_bar_menu(
    state: &mut Nekoland,
    output: Entity,
    open: Option<nekoland_shell::ui::TopBarMenuKind>,
) {
    let opened_by = state.ui.last_input(output);
    state.shell.set_menu(open, opened_by);
    state.queue_redraw(output);
}

fn toggle_top_bar_menu(
    state: &mut Nekoland,
    output: Entity,
    menu: nekoland_shell::ui::TopBarMenuKind,
) {
    let open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .and_then(|current| current.open);
    let next = (open != Some(menu)).then_some(menu);
    set_top_bar_menu(state, output, next);
}

pub(super) fn dismiss_top_bar_menu(state: &mut Nekoland, output: Entity) -> bool {
    let open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .is_some_and(|menu| menu.open.is_some());
    if open {
        set_top_bar_menu(state, output, None);
    }
    open
}

fn active_app_for_output(state: &mut Nekoland, output: Entity) -> Option<(String, String)> {
    let world = state.shell.world();
    world
        .try_query::<(&AppInfo, &TargetStates, &OnOutput)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .find(|(_, states, on)| on.0 == output && states.activated)
                .map(|(app, ..)| (app.app_id.clone(), app.title.clone()))
        })
}

fn quit_app(state: &mut Nekoland, output: Entity) {
    let Some((app_id, _)) = active_app_for_output(state, output) else {
        return;
    };
    if app_id.is_empty() {
        return;
    }
    let windows: Vec<Entity> = {
        let world = state.shell.world();
        world
            .try_query::<(Entity, &AppInfo)>()
            .map(|mut query| {
                query
                    .iter(world)
                    .filter(|(_, app)| app.app_id == app_id)
                    .map(|(entity, _)| entity)
                    .collect()
            })
            .unwrap_or_default()
    };
    for window in windows {
        close_window(state, window);
    }
}

pub(super) fn perform_ui_action(state: &mut Nekoland, output: Entity, action: ui::UiAction) {
    if state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .is_some_and(|osk| osk.form_picker_open)
        && !matches!(
            action,
            ui::UiAction::OskForm(_) | ui::UiAction::OskFormMenu | ui::UiAction::Consume
        )
    {
        state.shell.close_osk_form_picker();
        state.queue_redraw(output);
    }
    let opened_by = state.ui.last_input(output);
    if let ui::UiAction::OpenWindow(window) = action {
        handle_window_list_open(state, output, window);
        return;
    }
    state.shell.send(nekoland_shell::policy::UiActionMsg {
        output,
        surface: None,
        opened_by,
        action: action.clone(),
    });
    if shell_handles_action(&action) {
        state.queue_redraw(output);
        return;
    }
    let outcome = state.shell.apply_ui_action(&action, opened_by);
    match outcome {
        ui::UiActionOutcome::Unhandled => {}
        ui::UiActionOutcome::StateOnly => {
            state.queue_redraw(output);
            return;
        }
        ui::UiActionOutcome::WifiScan => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ScanWifi),
            );
            state.queue_redraw(output);
            return;
        }
        ui::UiActionOutcome::HideNotification => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::HideNotification);
            state.queue_redraw(output);
            return;
        }
        ui::UiActionOutcome::RotationChanged => {
            crate::bridge::sync_accelerometer(state);
            let locked = state
                .shell
                .world()
                .get_resource::<nekoland_shell::Rotation>()
                .is_some_and(|rotation| rotation.locked);
            show_osd(
                state,
                if locked {
                    "旋转已锁定"
                } else {
                    "自动旋转已开启"
                },
                None,
                ui::OsdKind::Info,
            );
            state.queue_redraw(output);
            return;
        }
        ui::UiActionOutcome::OskModeChanged => {
            crate::bridge::sync_fcitx_osk_mode(state);
            refresh_osk_work_area(state, output);
            let text = state
                .shell
                .world()
                .get_resource::<nekoland_shell::osk::Osk>()
                .map(|osk| match osk.mode {
                    nekoland_shell::config::OskMode::Auto => "屏幕键盘：自动",
                    nekoland_shell::config::OskMode::Always => "屏幕键盘：总是",
                    nekoland_shell::config::OskMode::Never => "屏幕键盘：关闭",
                })
                .unwrap_or("屏幕键盘不可用");
            show_osd(state, text, None, ui::OsdKind::Info);
            state.queue_redraw(output);
            return;
        }
    }
    if perform_osk_action(state, output, &action) {
        return;
    }
    if perform_notification_action(state, &action) {
        return;
    }
    if perform_network_action(state, &action) {
        return;
    }
    if perform_control_center_action(state, output, &action) {
        return;
    }
    if perform_toggle_action(state, &action) {
        return;
    }
    if perform_audio_action(state, output, &action) {
        return;
    }
    if perform_window_action(state, output, &action) {
        return;
    }
    if perform_menu_action(state, output, &action) {
        return;
    }
    if perform_power_action(state, output, &action) {
        return;
    }
    match action {
        ui::UiAction::OpenWindow(_)
        | ui::UiAction::RestoreSplit { .. }
        | ui::UiAction::Overview
        | ui::UiAction::CloseWindowList => {}
        ui::UiAction::CloseControlCenter
        | ui::UiAction::ToggleControlCenter
        | ui::UiAction::ToggleRotationLock
        | ui::UiAction::CycleOsk
        | ui::UiAction::ToggleWifi
        | ui::UiAction::ToggleBluetooth
        | ui::UiAction::ToggleMute
        | ui::UiAction::ToggleDoNotDisturb => {}
        ui::UiAction::NetworkPage
        | ui::UiAction::BluetoothPage
        | ui::UiAction::NetworkBack
        | ui::UiAction::NetworkScan
        | ui::UiAction::ConnectNetwork(_)
        | ui::UiAction::FocusPassword
        | ui::UiAction::SubmitNetworkPassword => {}
        ui::UiAction::SliderBrightness
        | ui::UiAction::SliderVolume
        | ui::UiAction::SetBrightness(_)
        | ui::UiAction::SetVolume(_)
        | ui::UiAction::SetNetworkPassword(_) => {}
        ui::UiAction::ClearNotification(_)
        | ui::UiAction::ClearNotifications
        | ui::UiAction::NotificationDefault(_)
        | ui::UiAction::NotificationAction(_)
        | ui::UiAction::DismissNotification => {}
        ui::UiAction::CalendarPrevious | ui::UiAction::CalendarNext => {}
        ui::UiAction::ToggleNotificationGroup(_) => {}
        ui::UiAction::Lock
        | ui::UiAction::Suspend
        | ui::UiAction::Logout
        | ui::UiAction::PowerOff
        | ui::UiAction::Reboot
        | ui::UiAction::ActivatePower(_)
        | ui::UiAction::ConfirmPower(_)
        | ui::UiAction::CancelPower => {}
        ui::UiAction::OskKey(_)
        | ui::UiAction::OskAlternate(_)
        | ui::UiAction::OskCandidate(_)
        | ui::UiAction::OskPagePrevious
        | ui::UiAction::OskPageNext
        | ui::UiAction::OskDrag
        | ui::UiAction::OskForm(_)
        | ui::UiAction::OskFormMenu => {}
        ui::UiAction::FocusWindow(_)
        | ui::UiAction::MaximizeWindow(_)
        | ui::UiAction::SnapWindow(_, _)
        | ui::UiAction::CenterWindow(_)
        | ui::UiAction::CloseWindow(_) => {}
        ui::UiAction::Consume => {}
        ui::UiAction::CloseOsd
        | ui::UiAction::ClosePowerMenu
        | ui::UiAction::OpenSystemMenu
        | ui::UiAction::OpenAppMenu
        | ui::UiAction::OpenWindowMenu
        | ui::UiAction::OpenImeMenu
        | ui::UiAction::OpenBatteryMenu
        | ui::UiAction::OpenWifiMenu
        | ui::UiAction::OpenNotificationCenter
        | ui::UiAction::CloseNotificationCenter
        | ui::UiAction::OpenLaunchpad
        | ui::UiAction::CloseLaunchpad
        | ui::UiAction::SetLaunchpadQuery(_)
        | ui::UiAction::SetLaunchpadPage(_)
        | ui::UiAction::NextLaunchpadPage
        | ui::UiAction::PreviousLaunchpadPage
        | ui::UiAction::OpenLaunchpadContext(_)
        | ui::UiAction::CloseLaunchpadContext
        | ui::UiAction::ReorderLaunchpadApp { .. }
        | ui::UiAction::HideLaunchpadApp(_)
        | ui::UiAction::OpenDesktopFile(_)
        | ui::UiAction::LaunchApp(_)
        | ui::UiAction::SwitcherSelect(_)
        | ui::UiAction::CloseSwitcher
        | ui::UiAction::SetInputMethod(_)
        | ui::UiAction::CloseTopBarMenu
        | ui::UiAction::AboutSystem
        | ui::UiAction::AboutApp
        | ui::UiAction::QuitApp
        | ui::UiAction::RevealStatusBar
        | ui::UiAction::HideStatusBar
        | ui::UiAction::DismissBanner => {}
    }
}

fn shell_handles_action(action: &ui::UiAction) -> bool {
    matches!(
        action,
        ui::UiAction::CloseControlCenter
            | ui::UiAction::ToggleControlCenter
            | ui::UiAction::NetworkPage
            | ui::UiAction::BluetoothPage
            | ui::UiAction::NetworkBack
            | ui::UiAction::ToggleDoNotDisturb
            | ui::UiAction::ToggleRotationLock
            | ui::UiAction::CycleOsk
            | ui::UiAction::OpenNotificationCenter
            | ui::UiAction::CloseNotificationCenter
            | ui::UiAction::OpenLaunchpad
            | ui::UiAction::CloseLaunchpad
            | ui::UiAction::SetLaunchpadQuery(_)
            | ui::UiAction::SetLaunchpadPage(_)
            | ui::UiAction::NextLaunchpadPage
            | ui::UiAction::PreviousLaunchpadPage
            | ui::UiAction::OpenLaunchpadContext(_)
            | ui::UiAction::CloseLaunchpadContext
            | ui::UiAction::ReorderLaunchpadApp { .. }
            | ui::UiAction::HideLaunchpadApp(_)
            | ui::UiAction::OpenDesktopFile(_)
            | ui::UiAction::LaunchApp(_)
            | ui::UiAction::Overview
            | ui::UiAction::CloseWindowList
            | ui::UiAction::SwitcherSelect(_)
            | ui::UiAction::CloseSwitcher
            | ui::UiAction::ClearNotifications
            | ui::UiAction::ClearNotification(_)
            | ui::UiAction::DismissBanner
    )
}

pub(super) fn handle_window_list_open(state: &mut Nekoland, output: Entity, window: Entity) {
    let Some(window_output) = state.shell.world().get::<OnOutput>(window).map(|on| on.0) else {
        return;
    };
    crate::transaction::finish(state, "superseded by window list");
    state.shell.send(nekoland_shell::policy::UiActionMsg {
        output,
        surface: None,
        opened_by: ui::InputKind::Touch,
        action: ui::UiAction::CloseWindowList,
    });
    state.shell.dispatch();
    state.shell.focus_floating(window_output, window);
    crate::bridge::raise_window(state, window);
    set_keyboard_focus(state, FocusTarget::Window(window));
    state.shell.center_in_viewport(window_output, window);
    state.shell.relayout();
    crate::transaction::begin(state, window_output, "window list", None);
    state.queue_redraw(window_output);
}

fn perform_osk_action(state: &mut Nekoland, output: Entity, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::OskKey(key) => {
            let now = state.clock_now();
            let outcome = state.shell.osk_release_key(*key, now);
            apply_osk_outcome(state, output, outcome);
        }
        ui::UiAction::OskAlternate(index) => {
            let outcome = state
                .shell
                .osk_set_alternate_selected(*index)
                .unwrap_or(nekoland_shell::osk::OskOutcome::Nothing);
            apply_osk_outcome(state, output, outcome);
        }
        ui::UiAction::OskCandidate(index) => {
            let fcitx = state
                .shell
                .world()
                .get_resource::<nekoland_shell::osk::Osk>()
                .is_some_and(|osk| osk.fcitx_available);
            if fcitx {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::SelectCandidate(
                        *index as i32,
                    )),
                );
            }
        }
        ui::UiAction::OskPagePrevious => {
            if !scroll_bulk_candidates(state, output, -1) {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::PreviousPage),
                );
            }
        }
        ui::UiAction::OskPageNext => {
            if !scroll_bulk_candidates(state, output, 1) {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::NextPage),
                );
            }
        }
        ui::UiAction::OskForm(form) => {
            if state.shell.osk_set_form(*form) {
                if let Err(error) = state.shell.save_osk_state() {
                    tracing::debug!(%error, "failed to save on-screen keyboard state");
                }
                refresh_osk_work_area(state, output);
                state.queue_all_outputs();
            }
        }
        ui::UiAction::OskFormMenu => {
            state.shell.osk_toggle_form_picker();
            state.queue_redraw(output);
        }
        ui::UiAction::OskDrag => {}
        _ => return false,
    }
    true
}

fn perform_notification_action(state: &mut Nekoland, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::ClearNotification(id) => {
            state.shell.remove_notification(*id);
            hide_banner_if_matches(state, *id);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::NotificationClose { id: *id, reason: 2 },
            );
        }
        ui::UiAction::ClearNotifications => {
            let ids: Vec<u32> = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::NotificationCenter>()
                .map(|center| {
                    center
                        .items
                        .iter()
                        .map(|notification| notification.id)
                        .collect()
                })
                .unwrap_or_default();
            for id in ids {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::NotificationClose { id, reason: 2 },
                );
            }
            state.shell.clear_notifications();
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::HideNotification);
        }
        ui::UiAction::NotificationDefault(id) => {
            let action = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::NotificationCenter>()
                .and_then(|center| center.items.iter().find(|item| item.id == *id))
                .and_then(|notification| notification.actions.first())
                .cloned();
            if let Some(action) = action {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::NotificationAction { id: *id, action },
                );
            }
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::NotificationClose { id: *id, reason: 2 },
            );
            state.shell.remove_notification(*id);
            hide_banner_if_matches(state, *id);
        }
        ui::UiAction::NotificationAction(index) => {
            let id = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::NotificationBanner>()
                .and_then(|banner| banner.notification.as_ref())
                .map(|notification| notification.id);
            if let Some(id) = id {
                let action = state
                    .shell
                    .world()
                    .get_resource::<nekoland_shell::system::NotificationCenter>()
                    .and_then(|center| center.items.iter().find(|item| item.id == id))
                    .and_then(|notification| notification.actions.get(*index + 1))
                    .cloned();
                if let Some(action) = action {
                    crate::dbus::send(
                        state,
                        crate::dbus::DbusRequest::NotificationAction { id, action },
                    );
                }
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::NotificationClose { id, reason: 2 },
                );
                state.shell.remove_notification(id);
                hide_banner_if_matches(state, id);
            }
        }
        ui::UiAction::DismissNotification => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::HideNotification);
        }
        _ => return false,
    }
    true
}

fn perform_network_action(state: &mut Nekoland, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::NetworkPage => {
            state
                .shell
                .set_control_page(nekoland_shell::system::QuickPage::Network);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ScanWifi),
            );
        }
        ui::UiAction::BluetoothPage => {
            state
                .shell
                .set_control_page(nekoland_shell::system::QuickPage::Bluetooth);
        }
        ui::UiAction::NetworkBack => {
            state
                .shell
                .set_control_page(nekoland_shell::system::QuickPage::Main);
            state.shell.set_password_ssid(None);
            state.shell.set_network_error(None);
        }
        ui::UiAction::NetworkScan => {
            state.shell.set_network_scanning(true);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ScanWifi),
            );
        }
        ui::UiAction::ConnectNetwork(ssid) => {
            let network = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::SystemStatus>()
                .and_then(|system| {
                    system
                        .network
                        .networks
                        .iter()
                        .find(|network| network.ssid == *ssid)
                        .cloned()
                });
            let Some(network) = network else {
                return true;
            };
            if network.secured && !network.saved {
                state.shell.set_password_ssid(Some(ssid.clone()));
                ensure_network_password_field(state, ssid);
                focus_network_password(state);
            } else {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ConnectWifi {
                        ssid: ssid.clone(),
                        password: None,
                    }),
                );
            }
        }
        ui::UiAction::FocusPassword => focus_network_password(state),
        ui::UiAction::SetNetworkPassword(value) => {
            let ssid = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::SystemStatus>()
                .and_then(|system| system.password_ssid.clone());
            if let Some(ssid) = ssid {
                let entity = ensure_network_password_field(state, &ssid);
                state.shell.set_text_field_value(entity, value.clone());
                state
                    .shell
                    .set_password_draft(format!("network-password:{ssid}"), value.clone());
            }
        }
        ui::UiAction::SubmitNetworkPassword => {
            let (ssid, password) = submit_network_password(state);
            if let (Some(ssid), Some(password)) = (ssid, password) {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ConnectWifi {
                        ssid,
                        password: Some(password),
                    }),
                );
            }
        }
        _ => return false,
    }
    true
}

fn perform_control_center_action(
    state: &mut Nekoland,
    output: Entity,
    action: &ui::UiAction,
) -> bool {
    match action {
        ui::UiAction::CloseControlCenter => {
            state.shell.set_control_center(false, 0.0);
            state.queue_redraw(output);
        }
        ui::UiAction::ToggleControlCenter => {
            let opened_by = state.ui.last_input(output);
            set_top_bar_menu(state, output, None);
            state.shell.toggle_control_center(opened_by);
            state.queue_redraw(output);
        }
        ui::UiAction::ToggleRotationLock => {
            let mut rotation = *state
                .shell
                .world()
                .get_resource::<nekoland_shell::Rotation>()
                .unwrap_or(&nekoland_shell::Rotation::default());
            rotation.locked = !rotation.locked;
            state.shell.set_rotation(rotation);
            show_osd(
                state,
                if rotation.locked {
                    "旋转已锁定"
                } else {
                    "自动旋转已开启"
                },
                None,
                ui::OsdKind::Info,
            );
        }
        ui::UiAction::CycleOsk => {
            let text = if let Some(mode) = state.shell.osk_cycle_mode() {
                match mode {
                    nekoland_shell::config::OskMode::Auto => "屏幕键盘：自动",
                    nekoland_shell::config::OskMode::Always => "屏幕键盘：总是",
                    nekoland_shell::config::OskMode::Never => "屏幕键盘：关闭",
                }
            } else {
                "屏幕键盘不可用"
            };
            refresh_osk_work_area(state, output);
            show_osd(state, text, None, ui::OsdKind::Info);
        }
        _ => return false,
    }
    true
}

fn perform_toggle_action(state: &mut Nekoland, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::ToggleWifi => {
            let (available, enabled) = state.shell.toggle_wifi();
            if available {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetWifi(enabled)),
                );
                show_osd(
                    state,
                    if enabled {
                        "Wi-Fi 已开启"
                    } else {
                        "Wi-Fi 已关闭"
                    },
                    None,
                    ui::OsdKind::Info,
                );
            } else {
                show_osd(state, "Wi-Fi 不可用", None, ui::OsdKind::Error);
            }
        }
        ui::UiAction::ToggleBluetooth => {
            let (available, enabled) = state.shell.toggle_bluetooth();
            if available {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::SetBluetooth(
                        enabled,
                    )),
                );
            } else {
                show_osd(state, "蓝牙不可用", None, ui::OsdKind::Error);
            }
        }
        ui::UiAction::ToggleMute | ui::UiAction::SliderBrightness | ui::UiAction::SliderVolume => {}
        _ => return false,
    }
    true
}

fn perform_audio_action(state: &mut Nekoland, output: Entity, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::ToggleMute => {
            let (available, muted) = state
                .shell
                .world()
                .get_resource::<nekoland_shell::system::SystemStatus>()
                .map(|system| (system.volume.available, !system.volume.muted))
                .unwrap_or((false, false));
            state.shell.set_volume_muted(muted);
            if available {
                crate::dbus::send(
                    state,
                    crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ToggleMute),
                );
            }
        }
        ui::UiAction::ToggleDoNotDisturb => {
            let enabled = state.shell.toggle_do_not_disturb();
            if enabled {
                state
                    .shell
                    .send(nekoland_shell::policy::SystemMsg::HideNotification);
            }
        }
        ui::UiAction::SliderBrightness => apply_slider(state, output, true, 1.0),
        ui::UiAction::SliderVolume => apply_slider(state, output, false, 1.0),
        ui::UiAction::SetBrightness(value) => {
            apply_slider(state, output, true, *value as f64 / 100.0)
        }
        ui::UiAction::SetVolume(value) => apply_slider(state, output, false, *value as f64 / 100.0),
        _ => return false,
    }
    true
}

fn perform_window_action(state: &mut Nekoland, _output: Entity, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::OpenWindow(window) => {
            let Some(window_output) = state.shell.world().get::<OnOutput>(*window).map(|on| on.0)
            else {
                return true;
            };
            crate::transaction::finish(state, "superseded by overview card");
            state.shell.focus_floating(window_output, *window);
            raise_window(state, *window);
            set_keyboard_focus(state, FocusTarget::Window(*window));
            state.queue_redraw(window_output);
        }
        ui::UiAction::RestoreSplit {
            first,
            second,
            ratio,
            focused,
        } => {
            let Some(window_output) = state.shell.world().get::<OnOutput>(*first).map(|on| on.0)
            else {
                return true;
            };
            crate::transaction::finish(state, "superseded by overview split");
            if !state.shell.split(window_output, *first, *second, *ratio) {
                return true;
            }
            state.shell.focus_side(window_output, *focused);
            state.shell.relayout();
            crate::transaction::begin(state, window_output, "overview split", None);
            state.queue_redraw(window_output);
        }
        ui::UiAction::FocusWindow(window) => focus_window(state, *window),
        ui::UiAction::MaximizeWindow(window) => {
            let Some(window_output) = state.shell.world().get::<OnOutput>(*window).map(|on| on.0)
            else {
                return true;
            };
            let mode = state
                .shell
                .world()
                .get::<nekoland_shell::components::OutputStage>(window_output)
                .map(|stage| stage.0.mode.clone());
            let is_maximized = matches!(
                mode,
                Some(nekoland_shell::stage::StageMode::Single(current)) if current == *window
            );
            let changed = if is_maximized {
                state.shell.restore_window(window_output, *window)
            } else {
                state.shell.maximize_window(window_output, *window)
            };
            if changed {
                state.shell.relayout();
                state.queue_redraw(window_output);
            }
        }
        ui::UiAction::SnapWindow(window, left) => {
            let Some(window_output) = state.shell.world().get::<OnOutput>(*window).map(|on| on.0)
            else {
                return true;
            };
            if state.shell.snap_window(window_output, *window, *left) {
                state.shell.relayout();
                state.queue_redraw(window_output);
            }
        }
        ui::UiAction::CenterWindow(window) => {
            let Some(window_output) = state.shell.world().get::<OnOutput>(*window).map(|on| on.0)
            else {
                return true;
            };
            if state.shell.center_in_viewport(window_output, *window) {
                state.shell.relayout();
                state.queue_redraw(window_output);
            }
        }
        ui::UiAction::CloseWindow(window) => close_window(state, *window),
        _ => return false,
    }
    true
}

fn perform_menu_action(state: &mut Nekoland, output: Entity, action: &ui::UiAction) -> bool {
    use nekoland_shell::ui::TopBarMenuKind;
    match action {
        ui::UiAction::OpenSystemMenu => toggle_top_bar_menu(state, output, TopBarMenuKind::System),
        ui::UiAction::OpenAppMenu => toggle_top_bar_menu(state, output, TopBarMenuKind::App),
        ui::UiAction::OpenWindowMenu => toggle_top_bar_menu(state, output, TopBarMenuKind::Window),
        ui::UiAction::OpenImeMenu => toggle_top_bar_menu(state, output, TopBarMenuKind::Ime),
        ui::UiAction::OpenBatteryMenu => {
            toggle_top_bar_menu(state, output, TopBarMenuKind::Battery)
        }
        ui::UiAction::OpenWifiMenu => {
            let opened_by = state.ui.last_input(output);
            state
                .shell
                .set_menu(Some(nekoland_shell::ui::TopBarMenuKind::Wifi), opened_by);
            state.queue_redraw(output);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::ScanWifi),
            );
        }
        ui::UiAction::OpenNotificationCenter => {
            let opened_by = state.ui.last_input(output);
            set_top_bar_menu(state, output, None);
            state.shell.send(nekoland_shell::policy::UiActionMsg {
                output,
                surface: None,
                opened_by,
                action: ui::UiAction::OpenNotificationCenter,
            });
            state.queue_redraw(output);
        }
        ui::UiAction::CloseTopBarMenu => set_top_bar_menu(state, output, None),
        ui::UiAction::AboutSystem => {
            set_top_bar_menu(state, output, None);
            show_osd(state, "nekoland 0.1.0", None, ui::OsdKind::Info);
        }
        ui::UiAction::AboutApp => {
            set_top_bar_menu(state, output, None);
            let text = active_app_for_output(state, output)
                .map(|(app_id, title)| {
                    if title.is_empty() {
                        app_id
                    } else {
                        format!("{title} · {app_id}")
                    }
                })
                .unwrap_or_else(|| "没有前台应用".to_owned());
            show_osd(state, &text, None, ui::OsdKind::Info);
        }
        ui::UiAction::QuitApp => {
            set_top_bar_menu(state, output, None);
            quit_app(state, output);
        }
        ui::UiAction::SetInputMethod(name) => {
            set_top_bar_menu(state, output, None);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::Fcitx(crate::dbus::FcitxRequest::SetInputMethod(
                    name.clone(),
                )),
            );
        }
        _ => return false,
    }
    true
}

fn perform_power_action(state: &mut Nekoland, output: Entity, action: &ui::UiAction) -> bool {
    match action {
        ui::UiAction::ActivatePower(power) => {
            match power {
                ui::PowerAction::Lock => {
                    state.shell.set_power_menu(false);
                    start_locker(state);
                }
                ui::PowerAction::Suspend => {
                    state.shell.set_power_menu(false);
                    crate::dbus::send(
                        state,
                        crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::Suspend),
                    );
                }
                ui::PowerAction::Reboot | ui::PowerAction::PowerOff | ui::PowerAction::Logout => {
                    state.shell.show_power_confirm(*power);
                }
            }
            state.queue_all_outputs();
        }
        ui::UiAction::ConfirmPower(power) => {
            state.shell.set_power_menu(false);
            let request = match power {
                ui::PowerAction::Reboot => crate::dbus::SystemRequest::Reboot,
                ui::PowerAction::PowerOff => crate::dbus::SystemRequest::PowerOff,
                ui::PowerAction::Logout => crate::dbus::SystemRequest::Logout,
                _ => {
                    state.queue_all_outputs();
                    return true;
                }
            };
            crate::dbus::send(state, crate::dbus::DbusRequest::System(request));
            state.queue_all_outputs();
        }
        ui::UiAction::CancelPower => {
            state.shell.cancel_power_confirm();
            state.queue_all_outputs();
        }
        ui::UiAction::Lock => {
            set_top_bar_menu(state, output, None);
            start_locker(state);
        }
        ui::UiAction::Suspend => {
            set_top_bar_menu(state, output, None);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::Suspend),
            );
        }
        ui::UiAction::Logout => {
            set_top_bar_menu(state, output, None);
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::Logout),
            );
        }
        ui::UiAction::PowerOff => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::PowerOff),
            );
        }
        ui::UiAction::Reboot => {
            crate::dbus::send(
                state,
                crate::dbus::DbusRequest::System(crate::dbus::SystemRequest::Reboot),
            );
        }
        ui::UiAction::CloseOsd => {
            state.shell.close_osd();
            state.queue_all_outputs();
        }
        ui::UiAction::ClosePowerMenu => {
            state.shell.set_power_menu(false);
            state.queue_all_outputs();
        }
        ui::UiAction::RevealStatusBar => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::RevealStatusBar);
            state.queue_all_outputs();
        }
        ui::UiAction::HideStatusBar => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::HideStatusBar);
            state.queue_all_outputs();
        }
        ui::UiAction::DismissBanner => {
            state
                .shell
                .send(nekoland_shell::policy::SystemMsg::HideNotification);
            state.queue_all_outputs();
        }
        _ => return false,
    }
    true
}

fn scroll_bulk_candidates(state: &mut Nekoland, output: Entity, delta: isize) -> bool {
    let window = {
        let Some(osk) = state
            .shell
            .world()
            .get_resource::<nekoland_shell::osk::Osk>()
        else {
            return false;
        };
        if osk.candidate_page >= 0 {
            return false;
        }
        let Some(mode) = state.shell.world().get::<OutputMode>(output) else {
            return false;
        };
        let size = mode.logical_size();
        let screen = ShellRect::new(0.0, 0.0, size.width, size.height);
        nekoland_shell::osk::candidate_window(
            nekoland_shell::osk::geometry(screen, osk).candidate.width,
        )
    };
    if state.shell.osk_scroll_candidates(delta, window) {
        state.queue_all_outputs();
    }
    true
}
