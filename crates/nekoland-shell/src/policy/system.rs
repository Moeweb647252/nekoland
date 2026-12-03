//! PolicySet::System: applies internal system commands and timer effects.

use bevy_ecs::prelude::*;
use std::time::Duration;

use crate::{
    ControlCenter,
    apps::Launchpad,
    components::Rotation,
    ops::{DbusRequest, FcitxOp, Op, PendingOps, TimerKey},
    system::{NotificationCenter, NotificationPanel, SystemStatus},
    ui::{InputKind, Osd, OsdKind, PowerAction, PowerMenu, TopBarMenu, UiTextField},
};

use super::{InputCmd, SystemCmd, SystemMsg};

pub fn begin_foreground_animations(
    mut messages: MessageReader<super::AnimateForeground>,
    stages: Query<&crate::components::OutputStage>,
    animations: Query<&crate::animation::VisualAnimation>,
    config: Res<crate::ShellConfig>,
    clock: Res<crate::time::FrameClock>,
    mut commands: Commands,
) {
    for super::AnimateForeground(output) in messages.read() {
        let Ok(stage) = stages.get(*output) else {
            continue;
        };
        let Some(window) = stage.0.mode.focused() else {
            continue;
        };
        if animations.get(window).is_ok() {
            continue;
        }
        let start = crate::components::Visual {
            offset: crate::geometry::Point::new(0.0, 24.0),
            scale: 1.0,
            alpha: 0.55,
            corner_radius: 0.0,
        };
        let spring = crate::animation::SpringConfig {
            stiffness: config.0.animation.stiffness,
            damping_ratio: config.0.animation.damping_ratio,
            slowdown: config.0.animation.slowdown,
        };
        commands.entity(window).insert((
            start,
            crate::animation::VisualAnimation {
                spring: crate::animation::VisualSpring::from_visual(
                    start,
                    crate::components::Visual::default(),
                    spring,
                ),
                last: clock.now,
            },
        ));
    }
}

pub fn apply_input_commands(
    mut commands: MessageReader<InputCmd>,
    mut ops: ResMut<PendingOps>,
    mut system: MessageWriter<SystemMsg>,
) {
    for command in commands.read() {
        match command.clone() {
            InputCmd::Op(op) => ops.push(op),
            InputCmd::ArmTimer(key, duration) => ops.push(Op::ArmTimer(key, duration)),
            InputCmd::DisarmTimer(key) => ops.push(Op::DisarmTimer(key)),
            InputCmd::ShowSystemMsg(message) => {
                system.write(message);
            }
        }
    }
}

pub fn apply_overlay_commands(
    mut commands: MessageReader<SystemCmd>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<NotificationPanel>,
    mut menu: ResMut<TopBarMenu>,
    mut launchpad: ResMut<Launchpad>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut switcher: ResMut<crate::switcher::Switcher>,
    mut app_list: ResMut<crate::apps::AppList>,
    mut ops: ResMut<PendingOps>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::CloseControlCenter => {
                control.set_if_neq(ControlCenter {
                    open: false,
                    progress: 0.0,
                    ..*control
                });
            }
            SystemCmd::ToggleControlCenter { opened_by } => {
                let open = !control.open;
                control.set_if_neq(ControlCenter {
                    open,
                    progress: if open { 1.0 } else { 0.0 },
                    opened_by: if open { *opened_by } else { control.opened_by },
                    focus: if open { 0 } else { control.focus },
                    ..*control
                });
                if open {
                    menu.close();
                    notification.open = false;
                    notification.progress = 0.0;
                }
            }
            SystemCmd::SetControlCenter {
                open,
                progress,
                opened_by,
            } => {
                let progress = progress.clamp(0.0, 1.0);
                control.set_if_neq(ControlCenter {
                    open: *open,
                    progress,
                    opened_by: if *open { *opened_by } else { control.opened_by },
                    ..*control
                });
            }
            SystemCmd::SetNotificationCenter {
                open,
                progress,
                opened_by,
            } => {
                notification.set_if_neq(NotificationPanel {
                    open: *open,
                    progress: progress.clamp(0.0, 1.0),
                    opened_by: if *open {
                        *opened_by
                    } else {
                        notification.opened_by
                    },
                    ..notification.clone()
                });
                if *open {
                    control.open = false;
                    control.progress = 0.0;
                    menu.close();
                }
            }
            SystemCmd::CloseNotificationCenter => {
                notification.set_if_neq(NotificationPanel {
                    open: false,
                    progress: 0.0,
                    ..notification.clone()
                });
            }
            SystemCmd::ToggleNotificationGroup(app) => {
                notification.expanded_app =
                    if notification.expanded_app.as_deref() == Some(app.as_str()) {
                        None
                    } else {
                        Some(app.clone())
                    };
            }
            SystemCmd::CalendarDelta(delta) => {
                notification.calendar_month_offset =
                    (notification.calendar_month_offset + delta).clamp(-120, 120);
            }
            SystemCmd::ToggleMenu { kind, opened_by } => {
                menu.toggle(*kind, *opened_by);
                if menu.open.is_some() {
                    control.open = false;
                    control.progress = 0.0;
                }
            }
            SystemCmd::CloseMenu => menu.close(),
            SystemCmd::SetLaunchpadProgress(progress) => {
                launchpad.set_progress(*progress);
            }
            SystemCmd::SetWindowListProgress(progress) => {
                window_list.progress = progress.clamp(0.0, 1.0);
            }
            SystemCmd::CloseSwitcher => {
                switcher.reset();
                ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            }
            SystemCmd::Launchpad(command) => {
                apply_launchpad(command, &mut launchpad, &mut app_list, &mut ops);
            }
            SystemCmd::OpenControlCenter { page, opened_by } => {
                control.set_if_neq(ControlCenter {
                    open: true,
                    progress: 1.0,
                    page: *page,
                    focus: 0,
                    opened_by: *opened_by,
                });
            }
            SystemCmd::NetworkPage => {
                control.set_if_neq(ControlCenter {
                    open: true,
                    progress: 1.0,
                    page: crate::system::QuickPage::Network,
                    ..*control
                });
                ops.push(Op::Dbus(DbusRequest::ScanWifi));
            }
            SystemCmd::BluetoothPage => {
                control.set_if_neq(ControlCenter {
                    open: true,
                    progress: 1.0,
                    page: crate::system::QuickPage::Bluetooth,
                    ..*control
                });
            }
            SystemCmd::NetworkBack => {
                control.page = crate::system::QuickPage::Main;
            }
            SystemCmd::NetworkScan { scanning } => {
                ops.push(Op::Dbus(DbusRequest::ScanWifi));
                let _ = scanning;
            }
            _ => {}
        }
    }
}

fn apply_launchpad(
    command: &crate::apps::LaunchpadCmd,
    launchpad: &mut Launchpad,
    list: &mut crate::apps::AppList,
    ops: &mut PendingOps,
) {
    match command {
        crate::apps::LaunchpadCmd::Toggle(opened_by) => {
            launchpad.open = !launchpad.open;
            launchpad.set_progress(if launchpad.open { 1.0 } else { 0.0 });
            if launchpad.open {
                launchpad.opened_by = *opened_by;
                launchpad.search_focus = true;
                launchpad.page = 0;
                launchpad.context_app = None;
            } else {
                launchpad.search_focus = false;
                launchpad.context_app = None;
            }
        }
        crate::apps::LaunchpadCmd::Close => {
            launchpad.open = false;
            launchpad.set_progress(0.0);
            launchpad.search_focus = false;
            launchpad.context_app = None;
        }
        crate::apps::LaunchpadCmd::SetQuery(query) => {
            launchpad.query = query.clone();
            launchpad.page = 0;
        }
        crate::apps::LaunchpadCmd::SetPage(page) => launchpad.page = *page,
        crate::apps::LaunchpadCmd::NextPage => {
            launchpad.page = launchpad.page.saturating_add(1);
        }
        crate::apps::LaunchpadCmd::PreviousPage => {
            launchpad.page = launchpad.page.saturating_sub(1);
        }
        crate::apps::LaunchpadCmd::OpenContext(id) => {
            launchpad.context_app = Some(id.clone());
        }
        crate::apps::LaunchpadCmd::CloseContext => {
            launchpad.context_app = None;
        }
        crate::apps::LaunchpadCmd::ReorderApp { id, before } => {
            if launchpad.move_app(list, id, before.as_deref()) {
                save_launchpad(list, ops);
            }
        }
        crate::apps::LaunchpadCmd::HideApp(id) => {
            if launchpad.hide_app(list, id) {
                save_launchpad(list, ops);
            }
        }
    }
}

fn save_launchpad(list: &crate::apps::AppList, ops: &mut PendingOps) {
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

pub fn apply_system_status_commands(
    mut commands: MessageReader<SystemCmd>,
    mut system: ResMut<SystemStatus>,
    mut rotation: ResMut<Rotation>,
    mut osk: ResMut<crate::osk::Osk>,
    mut ops: ResMut<PendingOps>,
    mut messages: MessageWriter<SystemMsg>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::SetVolumePercent(value) => {
                let value = value.clamp(0.0, 1.0);
                if (system.volume.percent - value).abs() > f64::EPSILON {
                    system.volume.percent = value;
                    ops.push(Op::SetVolume(value));
                    ops.push(Op::Dbus(DbusRequest::SetVolume(value as f32)));
                    messages.write(SystemMsg::ShowOsd {
                        text: "音量".to_owned(),
                        value: Some(value as f32),
                        kind: OsdKind::Volume,
                    });
                }
            }
            SystemCmd::ToggleVolumeMuted | SystemCmd::SetVolumeMuted(_) => {
                let muted = match command {
                    SystemCmd::SetVolumeMuted(muted) => *muted,
                    _ => !system.volume.muted,
                };
                if system.volume.muted != muted {
                    system.volume.muted = muted;
                    ops.push(Op::Dbus(DbusRequest::ToggleMute));
                }
            }
            SystemCmd::SetBacklightPercent(value) => {
                let value = value.clamp(0.0, 1.0);
                if (system.backlight.percent - value).abs() > f64::EPSILON {
                    system.backlight.percent = value;
                    ops.push(Op::SetBacklight(value as f32));
                    ops.push(Op::Dbus(DbusRequest::SetBrightness(value as f32)));
                    messages.write(SystemMsg::ShowOsd {
                        text: "亮度".to_owned(),
                        value: Some(value as f32),
                        kind: OsdKind::Brightness,
                    });
                }
            }
            SystemCmd::ToggleWifi => {
                let available = system.network.available;
                if available {
                    system.network.enabled = !system.network.enabled;
                    system.network.connected = None;
                    ops.push(Op::Dbus(DbusRequest::SetWifi(system.network.enabled)));
                }
                messages.write(SystemMsg::ShowOsd {
                    text: if system.network.enabled {
                        "Wi-Fi 已开启".to_owned()
                    } else {
                        "Wi-Fi 已关闭".to_owned()
                    },
                    value: None,
                    kind: if available {
                        OsdKind::Info
                    } else {
                        OsdKind::Error
                    },
                });
            }
            SystemCmd::ToggleBluetooth => {
                let available = system.bluetooth.available;
                if available {
                    system.bluetooth.enabled = !system.bluetooth.enabled;
                    ops.push(Op::Dbus(DbusRequest::SetBluetooth(
                        system.bluetooth.enabled,
                    )));
                }
            }
            SystemCmd::ToggleRotationLock => {
                rotation.locked = !rotation.locked;
                messages.write(SystemMsg::ShowOsd {
                    text: if rotation.locked {
                        "旋转已锁定".to_owned()
                    } else {
                        "自动旋转已开启".to_owned()
                    },
                    value: None,
                    kind: OsdKind::Info,
                });
            }
            SystemCmd::CycleOsk => {
                osk.cycle_mode();
                let text = match osk.mode {
                    nekoland_config::OskMode::Auto => "屏幕键盘：自动",
                    nekoland_config::OskMode::Always => "屏幕键盘：总是",
                    nekoland_config::OskMode::Never => "屏幕键盘：关闭",
                };
                messages.write(SystemMsg::ShowOsd {
                    text: text.to_owned(),
                    value: None,
                    kind: OsdKind::Info,
                });
            }
            SystemCmd::ToggleDoNotDisturb => {
                system.do_not_disturb = !system.do_not_disturb;
                messages.write(SystemMsg::HideNotification);
            }
            SystemCmd::SetNetworkPasswordSsid(ssid) => {
                system.password_ssid = ssid.clone();
            }
            SystemCmd::SetNetworkError(error) => {
                system.network.error = error.clone();
            }
            SystemCmd::ConnectNetwork(ssid) => {
                let network = system
                    .network
                    .networks
                    .iter()
                    .find(|network| network.ssid == *ssid)
                    .cloned();
                let Some(network) = network else {
                    return;
                };
                if network.secured && !network.saved {
                    system.password_ssid = Some(ssid.clone());
                } else {
                    ops.push(Op::Dbus(DbusRequest::ConnectWifi {
                        ssid: ssid.clone(),
                        password: None,
                    }));
                }
            }
            _ => {}
        }
    }
}

pub fn apply_osk_commands(
    mut commands: MessageReader<SystemCmd>,
    clock: Res<crate::time::FrameClock>,
    mut osk: ResMut<crate::osk::Osk>,
    mut ops: ResMut<PendingOps>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::MoveOsk { position } => {
                osk.position = Some(*position);
            }
            SystemCmd::SetOskForm(form) => {
                if osk.set_form(*form) {
                    ops.push(Op::SaveOskState);
                }
            }
            SystemCmd::ToggleOskFormPicker => {
                osk.toggle_form_picker();
            }
            SystemCmd::CloseOskFormPicker => {
                osk.close_form_picker();
            }
            SystemCmd::OskHide => {
                osk.visible = false;
                osk.reason = None;
                osk.set_pressed(None);
            }
            SystemCmd::OskManualShow => {
                osk.visible = true;
                osk.reason = Some(crate::osk::OskReason::Manual);
            }
            SystemCmd::OskManualHide => {
                osk.visible = false;
                osk.reason = None;
            }
            SystemCmd::OskManualToggle => osk.manual_toggle(),
            SystemCmd::OskPress { key, .. } => {
                osk.set_pressed(Some(*key));
            }
            SystemCmd::OskClearPressed => osk.set_pressed(None),
            SystemCmd::OskRelease { key, time } => {
                let outcome = osk.release_key(*key, *time);
                ops.push(Op::Osk(outcome));
            }
            SystemCmd::OskKey(key) => {
                let outcome = osk.release_key(*key, clock.now);
                ops.push(Op::Osk(outcome));
            }
            SystemCmd::OskAlternate(index) => {
                osk.set_alternate_selected(*index);
                if let Some(popup) = osk.alternate.take()
                    && let Some(option) = popup.options.get(*index)
                {
                    ops.push(Op::Osk(crate::osk::OskOutcome::Commit(option.clone())));
                }
            }
            SystemCmd::OskHighlightAlternate(index) => {
                osk.set_alternate_selected(*index);
            }
            SystemCmd::OskScrollCandidates { delta, window } => {
                osk.scroll_candidates(*delta, *window);
            }
            SystemCmd::SetOskTextInputPresence(present) => {
                osk.focused_has_text_input = *present;
            }
            _ => {}
        }
    }
}

pub fn apply_power_commands(
    mut commands: MessageReader<SystemCmd>,
    mut menu: ResMut<PowerMenu>,
    mut ops: ResMut<PendingOps>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::ClosePowerMenu => {
                menu.open = false;
                menu.confirm = None;
                menu.focus = 0;
            }
            SystemCmd::PowerActivate(action) => match action {
                PowerAction::Lock => {
                    menu.open = false;
                    ops.push(Op::StartLocker);
                }
                PowerAction::Suspend => {
                    menu.open = false;
                    ops.push(Op::Dbus(DbusRequest::Suspend));
                }
                PowerAction::Logout | PowerAction::PowerOff | PowerAction::Reboot => {
                    menu.open = true;
                    menu.confirm = Some(*action);
                    menu.focus = 1;
                }
            },
            SystemCmd::PowerConfirm(action) | SystemCmd::ConfirmPower(action) => {
                menu.open = false;
                menu.confirm = None;
                match action {
                    PowerAction::Logout => ops.push(Op::Dbus(DbusRequest::Logout)),
                    PowerAction::PowerOff => ops.push(Op::Dbus(DbusRequest::PowerOff)),
                    PowerAction::Reboot => ops.push(Op::Dbus(DbusRequest::Reboot)),
                    _ => {}
                }
            }
            SystemCmd::CancelPower => {
                menu.confirm = None;
                menu.focus = 0;
                menu.open = false;
            }
            _ => {}
        }
    }
}

pub fn apply_notification_commands(
    mut commands: MessageReader<SystemCmd>,
    mut center: ResMut<NotificationCenter>,
    mut banner: ResMut<crate::system::NotificationBanner>,
    mut ops: ResMut<PendingOps>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::ClearNotifications => {
                for notification in &center.items {
                    ops.push(Op::Dbus(DbusRequest::NotificationClose {
                        id: notification.id,
                        reason: 2,
                    }));
                }
                center.items.clear();
            }
            SystemCmd::ClearNotification(id) => {
                center.items.retain(|item| item.id != *id);
                if banner
                    .notification
                    .as_ref()
                    .is_some_and(|notification| notification.id == *id)
                {
                    banner.visible = false;
                    banner.notification = None;
                }
                ops.push(Op::Dbus(DbusRequest::NotificationClose {
                    id: *id,
                    reason: 2,
                }));
            }
            SystemCmd::NotificationDefault(id) => {
                let action = center
                    .items
                    .iter()
                    .find(|item| item.id == *id)
                    .and_then(|notification| notification.actions.first())
                    .cloned();
                if let Some(action) = action {
                    ops.push(Op::Dbus(DbusRequest::NotificationAction {
                        id: *id,
                        action,
                    }));
                }
                ops.push(Op::Dbus(DbusRequest::NotificationClose {
                    id: *id,
                    reason: 2,
                }));
                center.items.retain(|item| item.id != *id);
            }
            SystemCmd::NotificationAction(index) => {
                if let Some(notification) = banner.notification.as_ref() {
                    if let Some(action) = notification.actions.get(*index + 1).cloned() {
                        ops.push(Op::Dbus(DbusRequest::NotificationAction {
                            id: notification.id,
                            action,
                        }));
                    }
                    ops.push(Op::Dbus(DbusRequest::NotificationClose {
                        id: notification.id,
                        reason: 2,
                    }));
                    center.items.retain(|item| item.id != notification.id);
                }
                banner.visible = false;
                banner.notification = None;
            }
            SystemCmd::DismissBanner => {
                banner.visible = false;
                banner.notification = None;
            }
            _ => {}
        }
    }
}

pub fn apply_misc_commands(
    mut commands: MessageReader<SystemCmd>,
    mut osd: ResMut<Osd>,
    mut reveal: ResMut<crate::system::StatusBarReveal>,
    mut internal_focus: ResMut<crate::system::InternalFocus>,
    mut password_draft: ResMut<crate::ui::UiPasswordDraft>,
    mut list: ResMut<crate::apps::AppList>,
    mut ops: ResMut<PendingOps>,
    mut texts: Query<(Entity, &mut UiTextField)>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::CloseOsd => osd.visible = false,
            SystemCmd::RevealStatusBar => {
                reveal.visible = true;
                ops.push(Op::ArmTimer(
                    TimerKey::StatusBarReveal,
                    Duration::from_secs(3),
                ));
            }
            SystemCmd::HideStatusBar => {
                reveal.visible = false;
                ops.push(Op::DisarmTimer(TimerKey::StatusBarReveal));
            }
            SystemCmd::SetInputMethod(name) => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::SetInputMethod(
                    name.clone(),
                ))));
            }
            SystemCmd::LaunchApp(id) => {
                if let Some(app) = list.entries.iter().find(|app| app.id == *id)
                    && !app.exec.is_empty()
                {
                    ops.push(Op::Spawn(crate::ops::SpawnRequest::Command {
                        argv: app.exec.clone(),
                        activation_token: None,
                    }));
                }
            }
            SystemCmd::OpenDesktopFile(id) => {
                if let Some(path) = list
                    .entries
                    .iter()
                    .find(|entry| &entry.id == id)
                    .and_then(|entry| entry.desktop_path.clone())
                {
                    ops.push(Op::OpenPath(path));
                }
            }
            SystemCmd::SetPasswordDraft { key, value } => {
                password_draft.key = key.clone();
                password_draft.value = value.clone();
            }
            SystemCmd::SetTextField { entity, value } => {
                if let Ok((_, mut field)) = texts.get_mut(*entity) {
                    field.value = value.clone();
                }
            }
            SystemCmd::ClearTextField { entity } => {
                if let Ok((_, mut field)) = texts.get_mut(*entity) {
                    field.value.clear();
                }
            }
            SystemCmd::EditTextField { entity, edit } => {
                if let Ok((_, mut field)) = texts.get_mut(*entity) {
                    match edit {
                        crate::ui::TextFieldEdit::Insert(text) => field.value.push_str(text),
                        crate::ui::TextFieldEdit::Backspace => {
                            let mut graphemes =
                                unicode_segmentation::UnicodeSegmentation::graphemes(
                                    field.value.as_str(),
                                    true,
                                )
                                .collect::<Vec<_>>();
                            graphemes.pop();
                            field.value = graphemes.concat();
                        }
                    }
                }
            }
            SystemCmd::SpawnTextField { field } => {
                // The field is spawned by the dedicated text-field system; this
                // command carries no entity and is intentionally ignored here.
                let _ = field;
            }
            SystemCmd::FocusPassword => {
                let entity = texts
                    .iter()
                    .find(|(_, field)| field.key.starts_with("network-password:"))
                    .map(|(entity, _)| entity);
                internal_focus.0 = entity;
            }
            SystemCmd::OskPagePrevious => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::PreviousPage)));
            }
            SystemCmd::OskPageNext => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::NextPage)));
            }
            SystemCmd::OskCandidate(index) => {
                ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::SelectCandidate(
                    *index as i32,
                ))));
            }
            SystemCmd::AboutSystem => {
                osd.visible = true;
                osd.text = "nekoland 0.1.0".to_owned();
                osd.value = None;
                osd.kind = OsdKind::Info;
                ops.push(Op::ArmTimer(TimerKey::OsdHide, Duration::from_millis(1500)));
            }
            SystemCmd::QuitApp => {
                // The shell closes every window with the active app id.
                for (_, field) in texts.iter_mut() {
                    let _ = field;
                }
            }
            SystemCmd::ArmTimer(key, delay) => ops.push(Op::ArmTimer(key.clone(), *delay)),
            SystemCmd::DisarmTimer(key) => ops.push(Op::DisarmTimer(key.clone())),
            SystemCmd::SaveOskState => ops.push(Op::SaveOskState),
            _ => {}
        }
    }
}

pub fn arm_osd_timer(mut messages: MessageReader<SystemMsg>, mut ops: ResMut<PendingOps>) {
    for message in messages.read() {
        if matches!(message, SystemMsg::ShowOsd { .. }) {
            ops.push(Op::ArmTimer(TimerKey::OsdHide, Duration::from_millis(1500)));
        }
    }
}
