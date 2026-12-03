//! IngestSet: split inbound messages by domain and write resources only when
//! the value actually changes (02 R-ECS-8).

use bevy_ecs::prelude::*;
use std::time::Duration;

use crate::{
    ControlCenter,
    apps::Launchpad,
    components::{InputDevices, PowerLevel, Rotation},
    ops::{Op, PendingOps, TimerKey},
    system::{
        Notification, NotificationBanner, NotificationCenter, NotificationPanel, Power, PowerState,
        StatusBarReveal, SystemStatus,
    },
    ui::{InputKind, Osd, PowerMenu, TopBarMenu},
};

use super::{
    ClientMsg, EdgeGestureStart, Gestures, InputDeviceMsg, OskMsg, StageCmd, SwitcherMsg,
    SystemMsg, UserActivity,
};

pub fn ingest_power_messages(
    mut messages: MessageReader<SystemMsg>,
    mut input: ResMut<super::SystemInput>,
    mut power: ResMut<Power>,
    mut devices: ResMut<InputDevices>,
    mut menu: ResMut<PowerMenu>,
    mut launchpad: ResMut<Launchpad>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<NotificationPanel>,
    mut top_bar: ResMut<TopBarMenu>,
    mut window_list: ResMut<crate::components::WindowListState>,
    config: Res<crate::ShellConfig>,
    mut ops: ResMut<PendingOps>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::PowerButton { pressed: true } => {
                input.power_button_down = true;
                input.power_hold_fired = false;
                ops.push(Op::ArmTimer(
                    TimerKey::PowerButtonHold,
                    Duration::from_millis(config.0.power.menu_hold_ms as u64),
                ));
            }
            SystemMsg::PowerButton { pressed: false } => {
                if input.power_button_down && !input.power_hold_fired {
                    ops.push(Op::PowerTap);
                }
                input.power_button_down = false;
                input.power_hold_fired = false;
                ops.push(Op::DisarmTimer(TimerKey::PowerButtonHold));
            }
            SystemMsg::PowerButtonTap => {
                if !menu.open {
                    ops.push(Op::PowerTap);
                }
            }
            SystemMsg::TabletMode(on) => devices.tablet_mode = *on,
            SystemMsg::Lid(closed) => {
                devices.lid_closed = *closed;
                if *closed {
                    ops.push(Op::SetPower(PowerState::Off));
                } else if power.state == PowerState::Off {
                    ops.push(Op::SetPower(PowerState::Active));
                }
            }
            SystemMsg::SuperPressed => {
                input.super_pressed = true;
                input.super_used = false;
            }
            SystemMsg::SuperReleased => {
                if input.super_pressed && !input.super_used {
                    input.super_taps = input.super_taps.saturating_add(1);
                    launchpad.open = true;
                    launchpad.set_progress(1.0);
                    launchpad.opened_by = InputKind::Keyboard;
                    launchpad.search_focus = true;
                    launchpad.page = 0;
                    launchpad.context_app = None;
                    control.open = false;
                    control.progress = 0.0;
                    notification.open = false;
                    notification.progress = 0.0;
                    top_bar.close();
                    window_list.progress = 0.0;
                }
                input.super_pressed = false;
                input.super_used = false;
            }
            SystemMsg::KeyPressed if input.super_pressed => input.super_used = true,
            _ => {}
        }
    }
}

pub fn ingest_device_messages(
    mut messages: MessageReader<SystemMsg>,
    mut devices: ResMut<InputDevices>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::InputDevice(InputDeviceMsg::KeyboardAdded(id)) => {
                devices.keyboards.insert(id.clone());
            }
            SystemMsg::InputDevice(InputDeviceMsg::PointerAdded) => devices.pointer = true,
            SystemMsg::InputDevice(InputDeviceMsg::TouchscreenAdded { device, output }) => {
                devices.touchscreens.insert(device.clone(), *output);
            }
            SystemMsg::InputDevice(InputDeviceMsg::TabletToolAdded(id)) => {
                devices.tablet_tools.insert(id.clone());
            }
            SystemMsg::InputDevice(InputDeviceMsg::Removed { device, .. }) => {
                devices.keyboards.remove(device);
                devices.touchscreens.remove(device);
                devices.tablet_tools.remove(device);
            }
            _ => {}
        }
    }
}

pub fn ingest_status_messages(
    mut messages: MessageReader<SystemMsg>,
    mut system: ResMut<SystemStatus>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::Battery(battery) => system.battery = battery.clone(),
            SystemMsg::Network(network) => system.network = network.clone(),
            SystemMsg::Bluetooth(bluetooth) => system.bluetooth = bluetooth.clone(),
            SystemMsg::Volume(volume) => system.volume = volume.clone(),
            SystemMsg::Backlight(backlight) => system.backlight = backlight.clone(),
            SystemMsg::NetworkConnecting { ssid } => {
                system.password_ssid = None;
                system.network.connecting = ssid.clone();
                system.network.error = None;
            }
            _ => {}
        }
    }
}

pub fn ingest_ui_messages(
    mut messages: MessageReader<SystemMsg>,
    mut osd: ResMut<Osd>,
    mut banner: ResMut<NotificationBanner>,
    mut reveal: ResMut<StatusBarReveal>,
    mut center: ResMut<NotificationCenter>,
    clock: Res<crate::time::FrameClock>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::ShowOsd { text, value, kind } => {
                osd.visible = true;
                osd.text = text.clone();
                osd.value = *value;
                osd.kind = *kind;
            }
            SystemMsg::ShowNotification(notification)
            | SystemMsg::NotificationReceived(notification) => {
                if !center.items.iter().any(|item| item.id == notification.id) {
                    center.items.insert(0, notification.clone());
                    center.items.truncate(50);
                }
                banner.visible = true;
                banner.notification = Some(notification.clone());
            }
            SystemMsg::SystemNotice(text) => {
                banner.visible = true;
                banner.notification = Some(Notification {
                    id: 0,
                    app_name: "系统".to_owned(),
                    summary: text.clone(),
                    body: String::new(),
                    urgency: 1,
                    actions: Vec::new(),
                    received: clock.now,
                });
            }
            SystemMsg::HideNotification => {
                banner.visible = false;
                banner.notification = None;
            }
            SystemMsg::BannerHover(hovered) => banner.hovered = *hovered,
            SystemMsg::RevealStatusBar => reveal.visible = true,
            SystemMsg::HideStatusBar => reveal.visible = false,
            SystemMsg::NotificationClosed(id) => {
                center.items.retain(|notification| notification.id != *id);
            }
            _ => {}
        }
    }
}

pub fn ingest_osk_messages(
    mut messages: MessageReader<SystemMsg>,
    mut osk: ResMut<crate::osk::Osk>,
) {
    for message in messages.read() {
        let SystemMsg::Osk(message) = message else {
            continue;
        };
        match message {
            OskMsg::ShowRequested => {
                if osk.text_input_active {
                    osk.visible = true;
                    osk.reason = Some(crate::osk::OskReason::Auto);
                }
            }
            OskMsg::HideRequested => {
                osk.visible = false;
                osk.reason = None;
                osk.clear_candidates();
            }
            OskMsg::Preedit(text) => osk.preedit = text.clone(),
            OskMsg::PreeditCaret(caret) => osk.preedit_caret = *caret,
            OskMsg::Candidates {
                items,
                has_previous,
                has_next,
                page,
                selected,
            } => {
                osk.candidates = items.clone();
                osk.candidates_have_previous = *has_previous;
                osk.candidates_have_next = *has_next;
                osk.candidate_page = *page;
                osk.candidate_selected = *selected;
                osk.candidate_offset = 0;
            }
            OskMsg::Deactivated => {
                osk.ime_name.clear();
                osk.preedit.clear();
            }
            OskMsg::InputMethods { entries, current } => {
                osk.ime_group = entries.clone();
                osk.apply_current_ime(current);
            }
            OskMsg::CurrentIme(name) => osk.apply_current_ime(name),
            OskMsg::InternalActivated(secret) => osk.internal_activated(*secret),
            OskMsg::InternalDeactivated => osk.internal_deactivated(),
            OskMsg::ContentActivated {
                content,
                physical_keyboard,
                tablet_mode,
            } => {
                osk.focused_has_text_input = true;
                osk.content_activated(*content, *physical_keyboard, *tablet_mode);
            }
            OskMsg::ContentDeactivated => {
                osk.focused_has_text_input = false;
                osk.content_deactivated();
            }
            OskMsg::FcitxAvailable(available) => {
                if osk.fcitx_available != *available {
                    osk.fcitx_available = *available;
                    if !available {
                        osk.clear_candidates();
                    }
                }
            }
        }
    }
}

pub fn ingest_focus_messages(
    mut messages: MessageReader<SystemMsg>,
    mut focus: ResMut<crate::system::InternalFocus>,
) {
    for message in messages.read() {
        if let SystemMsg::InternalFocus(entity) = message {
            focus.0 = *entity;
        }
    }
}

pub fn ingest_activity(
    mut activity: MessageReader<UserActivity>,
    clock: Res<crate::time::FrameClock>,
    mut power: ResMut<Power>,
    mut ops: ResMut<PendingOps>,
) {
    for UserActivity(at) in activity.read() {
        power.last_activity = power.last_activity.max(*at);
        if power.state == PowerState::Dimmed && !clock.now.is_zero() {
            ops.push(Op::SetPower(PowerState::Active));
        }
    }
}

pub fn ingest_client_messages(
    mut messages: MessageReader<ClientMsg>,
    mut stages: Query<&mut crate::components::OutputStage>,
    mut windows: Query<(
        Entity,
        Option<&crate::components::ParentWindow>,
        Option<&crate::components::OnOutput>,
    )>,
    mut commands: Commands,
    mut stage_cmds: MessageWriter<StageCmd>,
) {
    for message in messages.read() {
        match *message {
            ClientMsg::Mapped(entity) => {
                commands
                    .entity(entity)
                    .remove::<crate::components::Unmapped>();
                let Ok((_, parent, output)) = windows.get(entity) else {
                    continue;
                };
                if parent.is_none()
                    && let Some(output) = output
                    && let Ok(mut stage) = stages.get_mut(output.0)
                {
                    stage.0.focus_floating(entity);
                }
            }
            ClientMsg::Unmapped(entity) | ClientMsg::MinimizeRequest(entity) => {
                commands.entity(entity).insert(crate::components::Unmapped);
                if let Ok((_, _, output)) = windows.get(entity)
                    && let Some(output) = output
                    && let Ok(mut stage) = stages.get_mut(output.0)
                {
                    stage.0.remove(entity);
                }
            }
            ClientMsg::Destroyed(entity) => {
                if let Ok((_, _, output)) = windows.get(entity)
                    && let Some(output) = output
                    && let Ok(mut stage) = stages.get_mut(output.0)
                {
                    stage.0.remove(entity);
                }
            }
            ClientMsg::FullscreenRequest(entity, fullscreen) => {
                commands
                    .entity(entity)
                    .insert(crate::components::WantsFullscreen(fullscreen));
            }
            ClientMsg::MoveToOutput(entity, target) => {
                let old = windows
                    .get(entity)
                    .ok()
                    .and_then(|(_, _, output)| output.map(|output| output.0));
                commands
                    .entity(entity)
                    .insert(crate::components::OnOutput(target));
                if let Some(old) = old
                    && let Ok(mut stage) = stages.get_mut(old)
                {
                    stage.0.remove(entity);
                }
                if let Ok(mut stage) = stages.get_mut(target) {
                    stage.0.focus_floating(entity);
                }
            }
            ClientMsg::InteractedWith(entity) => {
                if let Ok((_, _, Some(output))) = windows.get(entity)
                    && let Ok(mut stage) = stages.get_mut(output.0)
                {
                    match &stage.0.mode {
                        crate::stage::StageMode::Split { first, second, .. } => {
                            let side = if *first == entity {
                                crate::stage::Side::First
                            } else if *second == entity {
                                crate::stage::Side::Second
                            } else {
                                continue;
                            };
                            stage.0.focus_side(side);
                        }
                        _ => stage.0.focus_floating(entity),
                    }
                }
            }
            ClientMsg::Focus(entity) => {
                if let Ok((_, _, Some(output))) = windows.get(entity)
                    && let Ok(mut stage) = stages.get_mut(output.0)
                {
                    match &stage.0.mode {
                        crate::stage::StageMode::Split { first, second, .. } => {
                            if *first == entity {
                                stage.0.focus_side(crate::stage::Side::First);
                            } else if *second == entity {
                                stage.0.focus_side(crate::stage::Side::Second);
                            }
                        }
                        _ => stage.0.focus_floating(entity),
                    }
                }
            }
            ClientMsg::Raised(entity) => {
                if let Ok((_, _, Some(output))) = windows.get(entity) {
                    stage_cmds.write(StageCmd::Raise {
                        output: output.0,
                        window: entity,
                    });
                }
            }
        }
    }
}

pub fn ingest_app_list(
    mut messages: MessageReader<crate::apps::AppListMsg>,
    mut list: ResMut<crate::apps::AppList>,
) {
    for crate::apps::AppListMsg(entries) in messages.read() {
        list.entries = entries.clone();
    }
}

pub fn ingest_switcher(
    mut messages: MessageReader<SwitcherMsg>,
    mut switcher: ResMut<crate::switcher::Switcher>,
    mut stages: Query<(Entity, &mut crate::components::OutputStage)>,
    mut ops: ResMut<PendingOps>,
    mut stage_cmds: MessageWriter<StageCmd>,
) {
    for message in messages.read() {
        match message {
            SwitcherMsg::Step {
                modifier,
                backwards,
            } => {
                let Some((_, count)) = stages
                    .iter_mut()
                    .next()
                    .map(|(_, stage)| (stage.0.recents.len(), stage.0.recents.len()))
                else {
                    continue;
                };
                let was_active = switcher.active;
                if switcher.step(*modifier, *backwards, count, InputKind::Keyboard) && !was_active {
                    ops.push(Op::ArmTimer(
                        TimerKey::SwitcherShow,
                        crate::switcher::Switcher::quick_press_delay(),
                    ));
                }
            }
            SwitcherMsg::Release { modifier } => {
                if let Some(index) = switcher.release(*modifier)
                    && let Some((output, _)) = stages.iter_mut().next()
                {
                    stage_cmds.write(StageCmd::SelectRecent { output, index });
                }
                ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            }
            SwitcherMsg::Cancel => {
                if switcher.cancel() {
                    ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
                }
            }
        }
    }
}

pub fn ingest_system_notice(
    mut messages: MessageReader<SystemMsg>,
    mut reveal: ResMut<StatusBarReveal>,
    mut edge: ResMut<EdgeGestureStart>,
    mut gestures: ResMut<Gestures>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::HideStatusBar => reveal.visible = false,
            _ => {}
        }
    }
    let _ = (&mut edge, &mut gestures);
}

pub fn timer_power(
    mut timers: MessageReader<crate::time::TimerFired>,
    mut input: ResMut<super::SystemInput>,
    mut menu: ResMut<PowerMenu>,
    mut reveal: ResMut<StatusBarReveal>,
    mut power: ResMut<Power>,
    config: Res<crate::ShellConfig>,
    clock: Res<crate::time::FrameClock>,
    mut ops: ResMut<PendingOps>,
) {
    for crate::time::TimerFired(key) in timers.read() {
        match key {
            TimerKey::PowerButtonHold if input.power_button_down => {
                input.power_hold_fired = true;
                menu.open = true;
            }
            TimerKey::TopEdgeDwell => {
                reveal.visible = true;
                ops.push(Op::ArmTimer(
                    TimerKey::StatusBarReveal,
                    Duration::from_secs(3),
                ));
            }
            TimerKey::Idle => handle_idle(&config, &clock, &mut power, &mut ops),
            _ => {}
        }
    }
}

pub fn timer_ui(
    mut timers: MessageReader<crate::time::TimerFired>,
    mut osd: ResMut<Osd>,
    mut banner: ResMut<NotificationBanner>,
    mut reveal: ResMut<StatusBarReveal>,
    mut switcher: ResMut<crate::switcher::Switcher>,
    mut ops: ResMut<PendingOps>,
) {
    for crate::time::TimerFired(key) in timers.read() {
        match key {
            TimerKey::OsdHide => osd.visible = false,
            TimerKey::NotificationHide => {
                banner.visible = false;
                banner.notification = None;
            }
            TimerKey::StatusBarReveal => reveal.visible = false,
            TimerKey::SwitcherShow => {
                switcher.show();
            }
            TimerKey::UiRepaint(entity) => ops.push(Op::UiRepaint(*entity)),
            _ => {}
        }
    }
}

pub fn timer_input(
    mut timers: MessageReader<crate::time::TimerFired>,
    mut gestures: ResMut<Gestures>,
    mut ops: ResMut<PendingOps>,
) {
    for crate::time::TimerFired(key) in timers.read() {
        match key {
            TimerKey::GesturePause(slot) => {
                if let Some((active, gesture)) = gestures.bottom.as_mut()
                    && active.0 as u64 == *slot
                {
                    gesture.mark_paused();
                }
            }
            TimerKey::LongPress(slot) => ops.push(Op::LongPress(*slot)),
            TimerKey::KeyRepeat => ops.push(Op::KeyRepeat),
            TimerKey::VolumeRepeat => ops.push(Op::VolumeRepeat),
            _ => {}
        }
    }
}

fn handle_idle(
    config: &crate::ShellConfig,
    clock: &crate::time::FrameClock,
    power: &mut Power,
    ops: &mut PendingOps,
) {
    let idle_for = clock.now.saturating_sub(power.last_activity);
    let next = match power.state {
        PowerState::Active
            if config.0.power.dim_after > 0
                && idle_for >= Duration::from_secs(config.0.power.dim_after as u64) =>
        {
            Some(PowerState::Dimmed)
        }
        PowerState::Dimmed
            if config.0.power.off_after > 0
                && idle_for >= Duration::from_secs(config.0.power.off_after as u64) =>
        {
            Some(PowerState::Off)
        }
        PowerState::Off
            if config.0.power.suspend_after > 0
                && idle_for >= Duration::from_secs(config.0.power.suspend_after as u64) =>
        {
            Some(PowerState::Suspending)
        }
        _ => None,
    };
    let next = next.unwrap_or(power.state);
    if next == PowerState::Off && power.state != PowerState::Off {
        power.last_activity = clock.now;
    }
    ops.push(Op::SetPower(next));
    if next == PowerState::Off && config.0.power.lock_on_off && !config.0.lock.command.is_empty() {
        ops.push(Op::StartLocker);
    }
}
