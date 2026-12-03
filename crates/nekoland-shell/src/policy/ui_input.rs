//! Handles `UiActionMsg` in the Input stage (02 §1, §4.1).
//!
//! Built-in interface state is changed here directly. Only operations that
//! need the backend leave through `StageCmd`, `SystemCmd`, `OskCmd`,
//! `InputCmd`, or `PendingOps`.

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    ControlCenter,
    apps::{AppList, Launchpad},
    components::{OutputStage, Rotation, TargetStates, WindowListState},
    ops::{DbusRequest, FcitxOp, Op, PendingOps, TimerKey},
    system::{
        InternalFocus, NotificationBanner, NotificationCenter, NotificationPanel, StatusBarReveal,
        SystemStatus,
    },
    ui::{
        InputKind, Osd, OsdKind, PowerAction, PowerMenu, TopBarMenu, TopBarMenuKind, UiAction,
        UiPasswordDraft, UiTextField,
    },
};

use super::{InputCmd, OskCmd, StageCmd, SystemCmd, UiActionMsg};

#[derive(SystemParam)]
pub struct UiActionParams<'w, 's> {
    actions: MessageReader<'w, 's, UiActionMsg>,
    stage: MessageWriter<'w, StageCmd>,
    system: MessageWriter<'w, SystemCmd>,
    osk_cmd: MessageWriter<'w, OskCmd>,
    input: MessageWriter<'w, InputCmd>,
    control: ResMut<'w, ControlCenter>,
    notification_panel: ResMut<'w, NotificationPanel>,
    menu: ResMut<'w, TopBarMenu>,
    launchpad: ResMut<'w, Launchpad>,
    app_list: ResMut<'w, AppList>,
    window_list: ResMut<'w, WindowListState>,
    switcher: ResMut<'w, crate::switcher::Switcher>,
    osd: ResMut<'w, Osd>,
    power_menu: ResMut<'w, PowerMenu>,
    reveal: ResMut<'w, StatusBarReveal>,
    notifications: ResMut<'w, NotificationCenter>,
    banner: ResMut<'w, NotificationBanner>,
    internal_focus: ResMut<'w, InternalFocus>,
    password_draft: ResMut<'w, UiPasswordDraft>,
    status: ResMut<'w, SystemStatus>,
    rotation: ResMut<'w, Rotation>,
    osk: ResMut<'w, crate::osk::Osk>,
    ops: ResMut<'w, PendingOps>,
    fields: Query<'w, 's, (Entity, &'static mut UiTextField)>,
    stages: Query<'w, 's, &'static OutputStage>,
    window_states: Query<'w, 's, &'static TargetStates>,
    commands: Commands<'w, 's>,
}

#[allow(clippy::too_many_lines)]
pub fn translate_ui_actions(params: UiActionParams) {
    let UiActionParams {
        mut actions,
        mut stage,
        mut system,
        mut osk_cmd,
        mut input,
        mut control,
        mut notification_panel,
        mut menu,
        mut launchpad,
        mut app_list,
        mut window_list,
        mut switcher,
        mut osd,
        mut power_menu,
        mut reveal,
        mut notifications,
        mut banner,
        mut internal_focus,
        mut password_draft,
        mut status,
        mut rotation,
        mut osk,
        mut ops,
        fields,
        stages,
        window_states,
        mut commands,
    } = params;
    for message in actions.read() {
        let output = message.output;
        let opened_by = message.opened_by;
        match message.action.clone() {
            UiAction::OpenWindow(window) => {
                stage.write(StageCmd::OpenFromOverview { output, window });
            }
            UiAction::RestoreSplit {
                first,
                second,
                ratio,
                focused,
            } => {
                stage.write(StageCmd::RestoreSplitFromOverview {
                    output,
                    first,
                    second,
                    ratio,
                    focused,
                });
            }
            UiAction::Overview => {
                stage.write(StageCmd::ShowOverview { output });
            }
            UiAction::CloseWindowList => {
                stage.write(StageCmd::ExitOverview { output });
            }
            UiAction::FocusWindow(window) => {
                stage.write(StageCmd::FocusFloating { output, window });
            }
            UiAction::MaximizeWindow(window) => {
                stage.write(StageCmd::ToggleMaximize { output, window });
            }
            UiAction::SnapWindow(window, left) => {
                stage.write(StageCmd::Snap {
                    output,
                    window,
                    side: if left {
                        crate::stage::Side::First
                    } else {
                        crate::stage::Side::Second
                    },
                });
            }
            UiAction::CenterWindow(window) => {
                stage.write(StageCmd::CenterWindow { output, window });
            }
            UiAction::CloseWindow(window) => {
                input.write(InputCmd::Op(Op::CloseWindow(window)));
            }
            UiAction::SwitcherSelect(window) => {
                stage.write(StageCmd::SwitcherSelect { output, window });
            }
            UiAction::CloseSwitcher => {
                switcher.reset();
                ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            }

            UiAction::CloseControlCenter => {
                control.set_if_neq(ControlCenter {
                    open: false,
                    progress: 0.0,
                    ..*control
                });
            }
            UiAction::ToggleControlCenter => {
                let open = !control.open;
                control.set_if_neq(ControlCenter {
                    open,
                    progress: if open { 1.0 } else { 0.0 },
                    opened_by: if open { opened_by } else { control.opened_by },
                    focus: if open { 0 } else { control.focus },
                    ..*control
                });
                if open {
                    menu.close();
                    notification_panel.open = false;
                    notification_panel.progress = 0.0;
                }
            }
            UiAction::OpenNotificationCenter => {
                notification_panel.set_if_neq(NotificationPanel {
                    open: true,
                    progress: 1.0,
                    opened_by,
                    ..notification_panel.clone()
                });
                control.open = false;
                control.progress = 0.0;
                menu.close();
            }
            UiAction::CloseNotificationCenter => {
                notification_panel.set_if_neq(NotificationPanel {
                    open: false,
                    progress: 0.0,
                    ..notification_panel.clone()
                });
            }
            UiAction::CalendarPrevious | UiAction::CalendarNext => {
                let delta = if matches!(message.action, UiAction::CalendarPrevious) {
                    -1
                } else {
                    1
                };
                notification_panel.calendar_month_offset =
                    (notification_panel.calendar_month_offset + delta).clamp(-120, 120);
            }
            UiAction::ToggleNotificationGroup(app) => {
                notification_panel.expanded_app =
                    if notification_panel.expanded_app.as_deref() == Some(app.as_str()) {
                        None
                    } else {
                        Some(app)
                    };
            }
            UiAction::CloseTopBarMenu => {
                menu.close();
            }
            UiAction::OpenSystemMenu => {
                open_menu(&mut menu, &mut control, TopBarMenuKind::System, opened_by);
            }
            UiAction::OpenAppMenu => {
                open_menu(&mut menu, &mut control, TopBarMenuKind::App, opened_by);
            }
            UiAction::OpenWindowMenu => {
                open_menu(&mut menu, &mut control, TopBarMenuKind::Window, opened_by);
            }
            UiAction::OpenImeMenu => {
                open_menu(&mut menu, &mut control, TopBarMenuKind::Ime, opened_by);
            }
            UiAction::OpenBatteryMenu => {
                open_menu(&mut menu, &mut control, TopBarMenuKind::Battery, opened_by);
            }
            UiAction::OpenWifiMenu => {
                open_menu(&mut menu, &mut control, TopBarMenuKind::Wifi, opened_by);
                ops.push(Op::Dbus(DbusRequest::ScanWifi));
            }
            UiAction::SwitchTopBarMenu(delta) => {
                let Some(open) = menu.open else {
                    continue;
                };
                let has_app = stages.get(output).is_ok_and(|stage| {
                    stage.0.mode.windows().iter().any(|window| {
                        window_states
                            .get(*window)
                            .is_ok_and(|states| states.activated)
                    })
                });
                let ordering = crate::ui::menu_order(
                    has_app,
                    osk.fcitx_available || !osk.ime_group.is_empty(),
                    status.battery.present,
                );
                if ordering.is_empty() {
                    continue;
                }
                let index = ordering.iter().position(|kind| *kind == open).unwrap_or(0) as isize;
                let next = (index + delta).rem_euclid(ordering.len() as isize) as usize;
                menu.open = Some(ordering[next]);
            }
            UiAction::NetworkPage => {
                control.set_if_neq(ControlCenter {
                    open: true,
                    progress: 1.0,
                    page: crate::system::QuickPage::Network,
                    focus: 0,
                    opened_by,
                });
                ops.push(Op::Dbus(DbusRequest::ScanWifi));
            }
            UiAction::BluetoothPage => {
                control.set_if_neq(ControlCenter {
                    open: true,
                    progress: 1.0,
                    page: crate::system::QuickPage::Bluetooth,
                    focus: 0,
                    opened_by,
                });
            }
            UiAction::NetworkBack => {
                control.page = crate::system::QuickPage::Main;
                status.password_ssid = None;
                status.network.error = None;
            }
            UiAction::NetworkScan => ops.push(Op::Dbus(DbusRequest::ScanWifi)),
            UiAction::ConnectNetwork(ssid) => {
                let network = status
                    .network
                    .networks
                    .iter()
                    .find(|network| network.ssid == ssid)
                    .cloned();
                if let Some(network) = network {
                    if network.secured && !network.saved {
                        let key = format!("network-password:{ssid}");
                        status.password_ssid = Some(ssid.clone());
                        if !fields.iter().any(|(_, field)| field.key == key) {
                            let entity = commands
                                .spawn(UiTextField {
                                    key,
                                    value: String::new(),
                                    secret: true,
                                    placeholder: format!("{ssid} 的密码"),
                                })
                                .id();
                            internal_focus.0 = Some(entity);
                            osk.internal_activated(true);
                        }
                    } else {
                        ops.push(Op::Dbus(DbusRequest::ConnectWifi {
                            ssid,
                            password: None,
                        }));
                    }
                }
            }
            UiAction::SubmitNetworkPassword => {
                let Some(ssid) = status.password_ssid.clone() else {
                    continue;
                };
                let key = format!("network-password:{ssid}");
                let password = fields
                    .iter()
                    .find(|(_, field)| field.key == key)
                    .map(|(_, field)| field.value.clone())
                    .unwrap_or_default();
                status.network.connecting = Some(ssid.clone());
                status.password_ssid = None;
                internal_focus.0 = None;
                osk.internal_deactivated();
                ops.push(Op::Dbus(DbusRequest::ConnectWifi {
                    ssid,
                    password: Some(password),
                }));
            }
            UiAction::FocusPassword => {
                let entity = fields
                    .iter()
                    .find(|(_, field)| field.key.starts_with("network-password:"))
                    .map(|(entity, _)| entity);
                internal_focus.0 = entity;
                if let Some((_, field)) = fields
                    .iter()
                    .find(|(_, field)| field.key.starts_with("network-password:"))
                {
                    osk.internal_activated(field.secret);
                }
            }
            UiAction::SetNetworkPassword(value) => {
                password_draft.value = value;
            }
            UiAction::ToggleWifi => {
                system.write(SystemCmd::SetWifi(!status.network.enabled));
            }
            UiAction::ToggleBluetooth => {
                system.write(SystemCmd::SetBluetooth(!status.bluetooth.enabled));
            }
            UiAction::ToggleMute => {
                system.write(SystemCmd::ToggleMute);
            }
            UiAction::ToggleDoNotDisturb => {
                status.do_not_disturb = !status.do_not_disturb;
                banner.visible = false;
                banner.notification = None;
                ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            }
            UiAction::ToggleRotationLock => {
                rotation.set_if_neq(Rotation {
                    locked: !rotation.locked,
                    ..*rotation
                });
            }
            UiAction::SetRotationLock(locked) => {
                rotation.set_if_neq(Rotation {
                    locked,
                    ..*rotation
                });
            }
            UiAction::CycleOsk => {
                osk.cycle_mode();
                osd.visible = true;
                osd.text = match osk.mode {
                    nekoland_config::OskMode::Auto => "屏幕键盘：自动",
                    nekoland_config::OskMode::Always => "屏幕键盘：总是",
                    nekoland_config::OskMode::Never => "屏幕键盘：关闭",
                }
                .to_owned();
                osd.value = None;
                osd.kind = OsdKind::Info;
                ops.push(Op::ArmTimer(
                    TimerKey::OsdHide,
                    std::time::Duration::from_millis(1500),
                ));
            }
            UiAction::SliderBrightness | UiAction::SliderVolume => {}
            UiAction::SetBrightness(value) => {
                system.write(SystemCmd::SetBacklight(value as f32 / 100.0));
            }
            UiAction::SetVolume(value) => {
                system.write(SystemCmd::SetVolume(value as f32 / 100.0));
            }
            UiAction::ClearNotifications => {
                for notification in &notifications.items {
                    ops.push(Op::Dbus(DbusRequest::NotificationClose {
                        id: notification.id,
                        reason: 2,
                    }));
                }
                notifications.items.clear();
            }
            UiAction::ClearNotification(id) => {
                notifications
                    .items
                    .retain(|notification| notification.id != id);
                if banner
                    .notification
                    .as_ref()
                    .is_some_and(|notification| notification.id == id)
                {
                    banner.visible = false;
                    banner.notification = None;
                }
                ops.push(Op::Dbus(DbusRequest::NotificationClose { id, reason: 2 }));
            }
            UiAction::NotificationDefault(id) => {
                let action = notifications
                    .items
                    .iter()
                    .find(|notification| notification.id == id)
                    .and_then(|notification| notification.actions.first())
                    .cloned();
                if let Some(action) = action {
                    ops.push(Op::Dbus(DbusRequest::NotificationAction { id, action }));
                }
                ops.push(Op::Dbus(DbusRequest::NotificationClose { id, reason: 2 }));
                notifications
                    .items
                    .retain(|notification| notification.id != id);
            }
            UiAction::NotificationAction(index) => {
                if let Some(notification) = banner.notification.as_ref() {
                    if let Some(action) = notification.actions.get(index + 1).cloned() {
                        ops.push(Op::Dbus(DbusRequest::NotificationAction {
                            id: notification.id,
                            action,
                        }));
                    }
                    ops.push(Op::Dbus(DbusRequest::NotificationClose {
                        id: notification.id,
                        reason: 2,
                    }));
                    notifications
                        .items
                        .retain(|item| item.id != notification.id);
                }
                banner.visible = false;
                banner.notification = None;
            }
            UiAction::DismissNotification | UiAction::DismissBanner => {
                banner.visible = false;
                banner.notification = None;
                ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            }
            UiAction::OpenLaunchpad => {
                launchpad.open = !launchpad.open;
                let open = launchpad.open;
                launchpad.set_progress(if open { 1.0 } else { 0.0 });
                if launchpad.open {
                    launchpad.opened_by = opened_by;
                    launchpad.search_focus = true;
                    launchpad.page = 0;
                    launchpad.context_app = None;
                    control.open = false;
                    control.progress = 0.0;
                    notification_panel.open = false;
                    notification_panel.progress = 0.0;
                    menu.close();
                    window_list.progress = 0.0;
                } else {
                    launchpad.search_focus = false;
                    launchpad.context_app = None;
                }
            }
            UiAction::CloseLaunchpad => {
                launchpad.open = false;
                launchpad.set_progress(0.0);
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
            UiAction::SetLaunchpadQuery(query) => {
                launchpad.query = query;
                launchpad.page = 0;
            }
            UiAction::SetLaunchpadPage(page) => launchpad.page = page,
            UiAction::NextLaunchpadPage => {
                launchpad.page = launchpad.page.saturating_add(1);
            }
            UiAction::PreviousLaunchpadPage => {
                launchpad.page = launchpad.page.saturating_sub(1);
            }
            UiAction::OpenLaunchpadContext(id) => launchpad.context_app = Some(id),
            UiAction::CloseLaunchpadContext => launchpad.context_app = None,
            UiAction::ReorderLaunchpadApp { id, before } => {
                if launchpad.move_app(&mut app_list, &id, before.as_deref()) {
                    save_launchpad(&app_list, &mut ops);
                }
            }
            UiAction::HideLaunchpadApp(id) => {
                if launchpad.hide_app(&mut app_list, &id) {
                    save_launchpad(&app_list, &mut ops);
                }
            }
            UiAction::OpenDesktopFile(id) => {
                if let Some(path) = app_list
                    .entries
                    .iter()
                    .find(|entry| entry.id == id)
                    .and_then(|entry| entry.desktop_path.clone())
                {
                    ops.push(Op::OpenPath(path));
                }
                launchpad.context_app = None;
            }
            UiAction::LaunchApp(id) => {
                if let Some(app) = app_list.entries.iter().find(|app| app.id == id)
                    && !app.exec.is_empty()
                {
                    ops.push(Op::Spawn(crate::ops::SpawnRequest::Command {
                        argv: app.exec.clone(),
                        activation_token: None,
                    }));
                }
                launchpad.open = false;
                launchpad.set_progress(0.0);
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
            UiAction::Lock
            | UiAction::Suspend
            | UiAction::Logout
            | UiAction::PowerOff
            | UiAction::Reboot => {
                let action = match message.action {
                    UiAction::Lock => PowerAction::Lock,
                    UiAction::Suspend => PowerAction::Suspend,
                    UiAction::Logout => PowerAction::Logout,
                    UiAction::PowerOff => PowerAction::PowerOff,
                    _ => PowerAction::Reboot,
                };
                system.write(SystemCmd::Power(action));
            }
            UiAction::ActivatePower(action) => match action {
                PowerAction::Lock | PowerAction::Suspend => {
                    system.write(SystemCmd::Power(action));
                }
                PowerAction::Logout | PowerAction::PowerOff | PowerAction::Reboot => {
                    power_menu.open = true;
                    power_menu.confirm = Some(action);
                    power_menu.focus = 1;
                }
            },
            UiAction::ConfirmPower(action) => {
                power_menu.open = false;
                power_menu.confirm = None;
                system.write(SystemCmd::Power(action));
            }
            UiAction::CancelPower => {
                power_menu.confirm = None;
                power_menu.focus = 0;
                power_menu.open = false;
            }
            UiAction::PowerMenuFocus(delta) => {
                let count = if power_menu.confirm.is_some() { 2 } else { 4 };
                power_menu.focus = (power_menu.focus as isize + delta).rem_euclid(count) as usize;
            }
            UiAction::ClosePowerMenu => {
                power_menu.open = false;
                power_menu.confirm = None;
                power_menu.focus = 0;
            }
            UiAction::CloseOsd => osd.visible = false,
            UiAction::OskKey(key) => {
                let outcome = osk.release_key(key, std::time::Duration::ZERO);
                ops.push(Op::Osk(crate::ops::OskOp::Outcome(outcome)));
            }
            UiAction::OskAlternate(index) => {
                osk.set_alternate_selected(index);
                if let Some(popup) = osk.alternate.take()
                    && let Some(option) = popup.options.get(index)
                {
                    ops.push(Op::Osk(crate::ops::OskOp::Outcome(
                        crate::osk::OskOutcome::Commit(option.clone()),
                    )));
                }
            }
            UiAction::OskCandidate(index) => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::SelectCandidate(
                    index as i32,
                ))));
            }
            UiAction::OskPagePrevious => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::PreviousPage)));
            }
            UiAction::OskPageNext => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::NextPage)));
            }
            UiAction::OskForm(form) => {
                osk_cmd.write(OskCmd::SetForm(form));
            }
            UiAction::OskFormMenu => {
                osk_cmd.write(OskCmd::ToggleFormPicker);
            }
            UiAction::OskDrag => {}
            UiAction::SetInputMethod(name) => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::SetInputMethod(name))));
            }
            UiAction::RevealStatusBar => {
                reveal.visible = true;
                ops.push(Op::ArmTimer(
                    TimerKey::StatusBarReveal,
                    std::time::Duration::from_secs(3),
                ));
            }
            UiAction::HideStatusBar => {
                reveal.visible = false;
                ops.push(Op::DisarmTimer(TimerKey::StatusBarReveal));
            }
            UiAction::AboutSystem => {
                osd.visible = true;
                osd.text = "nekoland 0.1.0".to_owned();
                osd.value = None;
                osd.kind = OsdKind::Info;
                ops.push(Op::ArmTimer(
                    TimerKey::OsdHide,
                    std::time::Duration::from_millis(1500),
                ));
            }
            UiAction::AboutApp => {
                osd.visible = true;
                osd.text = "nekoland".to_owned();
                osd.value = None;
                osd.kind = OsdKind::Info;
                ops.push(Op::ArmTimer(
                    TimerKey::OsdHide,
                    std::time::Duration::from_millis(1500),
                ));
            }
            UiAction::QuitApp | UiAction::Consume => {}
        }
    }
}

fn open_menu(
    menu: &mut TopBarMenu,
    control: &mut ControlCenter,
    kind: TopBarMenuKind,
    opened_by: InputKind,
) {
    menu.toggle(kind, opened_by);
    if menu.open.is_some() {
        control.open = false;
        control.progress = 0.0;
    }
}

fn save_launchpad(list: &AppList, ops: &mut PendingOps) {
    ops.push(Op::SaveLaunchpadState {
        order: list.entries.iter().map(|entry| entry.id.clone()).collect(),
        hidden: list
            .entries
            .iter()
            .filter(|entry| entry.hidden)
            .map(|entry| entry.id.clone())
            .collect(),
    });
}
