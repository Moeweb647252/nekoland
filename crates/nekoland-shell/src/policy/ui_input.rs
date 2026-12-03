//! Converts UiActionMsg into internal stage/system commands (02 §1 Input).

use bevy_ecs::prelude::*;

use crate::{
    ops::{DbusRequest, Op},
    ui::UiAction,
};

use super::{InputCmd, StageCmd, SystemCmd, UiActionMsg};

pub fn translate_ui_actions(
    mut actions: MessageReader<UiActionMsg>,
    mut stage_writer: MessageWriter<StageCmd>,
    mut system_writer: MessageWriter<SystemCmd>,
    mut input_writer: MessageWriter<InputCmd>,
) {
    let mut stage = |command: StageCmd| {
        stage_writer.write(command);
    };
    let mut system = |command: SystemCmd| {
        system_writer.write(command);
    };
    let mut input = |command: InputCmd| {
        input_writer.write(command);
    };
    for message in actions.read() {
        let output = message.output;
        match &message.action {
            UiAction::OpenWindow(window) => stage(StageCmd::OpenFromOverview {
                output,
                window: *window,
            }),
            UiAction::RestoreSplit {
                first,
                second,
                ratio,
                focused,
            } => stage(StageCmd::RestoreSplitFromOverview {
                output,
                first: *first,
                second: *second,
                ratio: *ratio,
                focused: *focused,
            }),
            UiAction::Overview => stage(StageCmd::ShowOverview { output }),
            UiAction::CloseWindowList => stage(StageCmd::ExitOverview { output }),
            UiAction::FocusWindow(window) => stage(StageCmd::FocusFloating {
                output,
                window: *window,
            }),
            UiAction::MaximizeWindow(window) => stage(StageCmd::ToggleMaximize {
                output,
                window: *window,
            }),
            UiAction::SnapWindow(window, left) => stage(StageCmd::Snap {
                output,
                window: *window,
                left: *left,
            }),
            UiAction::CenterWindow(window) => stage(StageCmd::CenterWindow {
                output,
                window: *window,
            }),
            UiAction::CloseWindow(window) => input(InputCmd::Op(Op::CloseWindow(*window))),
            UiAction::SwitcherSelect(window) => stage(StageCmd::SwitcherSelect {
                output,
                window: *window,
            }),
            UiAction::CloseSwitcher => system(SystemCmd::CloseSwitcher),
            UiAction::CloseControlCenter => system(SystemCmd::CloseControlCenter),
            UiAction::ToggleControlCenter => system(SystemCmd::ToggleControlCenter {
                opened_by: message.opened_by,
            }),
            UiAction::OpenNotificationCenter => system(SystemCmd::SetNotificationCenter {
                open: true,
                progress: 1.0,
                opened_by: message.opened_by,
            }),
            UiAction::CloseNotificationCenter => system(SystemCmd::CloseNotificationCenter),
            UiAction::CalendarPrevious => system(SystemCmd::CalendarDelta(-1)),
            UiAction::CalendarNext => system(SystemCmd::CalendarDelta(1)),
            UiAction::ToggleNotificationGroup(app) => {
                system(SystemCmd::ToggleNotificationGroup(app.clone()))
            }
            UiAction::CloseTopBarMenu => system(SystemCmd::CloseMenu),
            UiAction::OpenSystemMenu => system(SystemCmd::ToggleMenu {
                kind: crate::ui::TopBarMenuKind::System,
                opened_by: message.opened_by,
            }),
            UiAction::OpenAppMenu => system(SystemCmd::ToggleMenu {
                kind: crate::ui::TopBarMenuKind::App,
                opened_by: message.opened_by,
            }),
            UiAction::OpenWindowMenu => system(SystemCmd::ToggleMenu {
                kind: crate::ui::TopBarMenuKind::Window,
                opened_by: message.opened_by,
            }),
            UiAction::OpenImeMenu => system(SystemCmd::ToggleMenu {
                kind: crate::ui::TopBarMenuKind::Ime,
                opened_by: message.opened_by,
            }),
            UiAction::OpenBatteryMenu => system(SystemCmd::ToggleMenu {
                kind: crate::ui::TopBarMenuKind::Battery,
                opened_by: message.opened_by,
            }),
            UiAction::OpenWifiMenu => {
                system(SystemCmd::ToggleMenu {
                    kind: crate::ui::TopBarMenuKind::Wifi,
                    opened_by: message.opened_by,
                });
                input(InputCmd::Op(Op::Dbus(DbusRequest::ScanWifi)));
            }
            UiAction::NetworkPage => system(SystemCmd::NetworkPage),
            UiAction::BluetoothPage => system(SystemCmd::BluetoothPage),
            UiAction::NetworkBack => system(SystemCmd::NetworkBack),
            UiAction::NetworkScan => system(SystemCmd::NetworkScan { scanning: true }),
            UiAction::ConnectNetwork(ssid) => system(SystemCmd::ConnectNetwork(ssid.clone())),
            UiAction::SubmitNetworkPassword => system(SystemCmd::SubmitNetworkPassword),
            UiAction::FocusPassword => system(SystemCmd::FocusPassword),
            UiAction::SetNetworkPassword(value) => {
                system(SystemCmd::SetNetworkPassword(value.clone()))
            }
            UiAction::ToggleWifi => system(SystemCmd::ToggleWifi),
            UiAction::ToggleBluetooth => system(SystemCmd::ToggleBluetooth),
            UiAction::ToggleMute => system(SystemCmd::ToggleVolumeMuted),
            UiAction::ToggleDoNotDisturb => system(SystemCmd::ToggleDoNotDisturb),
            UiAction::ToggleRotationLock => system(SystemCmd::ToggleRotationLock),
            UiAction::CycleOsk => system(SystemCmd::CycleOsk),
            UiAction::SliderBrightness | UiAction::SliderVolume => {}
            UiAction::SetBrightness(value) => {
                system(SystemCmd::SetBacklightPercent(*value as f64 / 100.0))
            }
            UiAction::SetVolume(value) => {
                system(SystemCmd::SetVolumePercent(*value as f64 / 100.0))
            }
            UiAction::ClearNotifications => system(SystemCmd::ClearNotifications),
            UiAction::ClearNotification(id) => system(SystemCmd::ClearNotification(*id)),
            UiAction::NotificationDefault(id) => system(SystemCmd::NotificationDefault(*id)),
            UiAction::NotificationAction(index) => system(SystemCmd::NotificationAction(*index)),
            UiAction::DismissNotification | UiAction::DismissBanner => {
                system(SystemCmd::DismissBanner)
            }
            UiAction::OpenLaunchpad => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::Toggle(message.opened_by),
            )),
            UiAction::CloseLaunchpad => {
                system(SystemCmd::Launchpad(crate::apps::LaunchpadCmd::Close))
            }
            UiAction::SetLaunchpadQuery(query) => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::SetQuery(query.clone()),
            )),
            UiAction::SetLaunchpadPage(page) => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::SetPage(*page),
            )),
            UiAction::NextLaunchpadPage => {
                system(SystemCmd::Launchpad(crate::apps::LaunchpadCmd::NextPage))
            }
            UiAction::PreviousLaunchpadPage => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::PreviousPage,
            )),
            UiAction::OpenLaunchpadContext(id) => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::OpenContext(id.clone()),
            )),
            UiAction::CloseLaunchpadContext => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::CloseContext,
            )),
            UiAction::ReorderLaunchpadApp { id, before } => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::ReorderApp {
                    id: id.clone(),
                    before: before.clone(),
                },
            )),
            UiAction::HideLaunchpadApp(id) => system(SystemCmd::Launchpad(
                crate::apps::LaunchpadCmd::HideApp(id.clone()),
            )),
            UiAction::OpenDesktopFile(id) => system(SystemCmd::OpenDesktopFile(id.clone())),
            UiAction::LaunchApp(id) => system(SystemCmd::LaunchApp(id.clone())),
            UiAction::Lock
            | UiAction::Suspend
            | UiAction::Logout
            | UiAction::PowerOff
            | UiAction::Reboot => system(SystemCmd::PowerActivate(match message.action {
                UiAction::Lock => crate::ui::PowerAction::Lock,
                UiAction::Suspend => crate::ui::PowerAction::Suspend,
                UiAction::Logout => crate::ui::PowerAction::Logout,
                UiAction::PowerOff => crate::ui::PowerAction::PowerOff,
                _ => crate::ui::PowerAction::Reboot,
            })),
            UiAction::ActivatePower(action) => system(SystemCmd::PowerActivate(*action)),
            UiAction::ConfirmPower(action) => system(SystemCmd::PowerConfirm(*action)),
            UiAction::CancelPower => system(SystemCmd::CancelPower),
            UiAction::CloseOsd => system(SystemCmd::CloseOsd),
            UiAction::ClosePowerMenu => system(SystemCmd::ClosePowerMenu),
            UiAction::OskKey(key) => system(SystemCmd::OskKey(*key)),
            UiAction::OskAlternate(index) => system(SystemCmd::OskAlternate(*index)),
            UiAction::OskCandidate(index) => system(SystemCmd::OskCandidate(*index)),
            UiAction::OskPagePrevious => system(SystemCmd::OskPagePrevious),
            UiAction::OskPageNext => system(SystemCmd::OskPageNext),
            UiAction::OskForm(form) => system(SystemCmd::SetOskForm(*form)),
            UiAction::OskFormMenu => system(SystemCmd::ToggleOskFormPicker),
            UiAction::OskDrag => {}
            UiAction::SetInputMethod(name) => system(SystemCmd::SetInputMethod(name.clone())),
            UiAction::RevealStatusBar => system(SystemCmd::RevealStatusBar),
            UiAction::HideStatusBar => system(SystemCmd::HideStatusBar),
            UiAction::AboutSystem => system(SystemCmd::AboutSystem),
            UiAction::AboutApp => system(SystemCmd::AboutApp),
            UiAction::QuitApp => system(SystemCmd::QuitApp),
            UiAction::Consume => {}
        }
    }
}
