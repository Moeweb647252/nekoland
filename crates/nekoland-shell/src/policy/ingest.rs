//! IngestSet: split inbound messages by domain and write resources only when
//! the value actually changes (02 R-ECS-8).

use crate::policy::{WindowMode, WindowRuleMode};
use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::prelude::*;
use std::time::Duration;

use crate::{
    ControlCenter,
    apps::Launchpad,
    components::InputDevices,
    ops::{Op, PendingOps, TimerKey},
    system::{
        NotificationBanner, NotificationCenter, NotificationPanel, Power, PowerState,
        StatusBarReveal, SystemStatus,
    },
    ui::{InputKind, Osd, PowerMenu, TopBarMenu},
};

use super::{
    ClientMsg, FcitxMsg, InputDeviceMsg, StageCmd, SystemCmd, SystemMsg, TextInputMsg, UserActivity,
};
use crate::switcher::SwitcherMsg;

pub fn ingest_power_messages(
    mut messages: MessageReader<SystemMsg>,
    mut input: ResMut<super::SystemInput>,
    mut power: ResMut<Power>,
    mut last_activity: ResMut<crate::system::LastActivity>,
    mut session: ResMut<crate::system::SessionLock>,
    mut devices: ResMut<InputDevices>,
    menu: ResMut<PowerMenu>,
    mut launchpad: ResMut<Launchpad>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<NotificationPanel>,
    mut top_bar: ResMut<TopBarMenu>,
    config: Res<crate::ShellConfig>,
    clock: Res<crate::time::FrameClock>,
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
                if input.power_button_down && !input.power_hold_fired && !menu.open {
                    toggle_power(&mut power, &mut last_activity, &config, clock.now, &mut ops);
                }
                input.power_button_down = false;
                input.power_hold_fired = false;
                ops.push(Op::DisarmTimer(TimerKey::PowerButtonHold));
            }
            SystemMsg::Lid(closed) => {
                devices.lid_closed = *closed;
                if *closed {
                    last_activity.0 = clock.now;
                    power.state = PowerState::Off;
                    ops.push(Op::SetPower(PowerState::Off));
                } else if power.state == PowerState::Off {
                    last_activity.0 = clock.now;
                    power.state = PowerState::Active;
                    ops.push(Op::SetPower(PowerState::Active));
                }
            }
            SystemMsg::PrepareForSleep(sleeping) => {
                if *sleeping {
                    last_activity.0 = clock.now;
                    if config.0.power.lock_on_off
                        && !config.0.lock.command.is_empty()
                        && session.state == crate::system::LockState::Unlocked
                    {
                        ops.push(Op::StartLocker);
                    }
                    power.state = PowerState::Suspending;
                    ops.push(Op::SetPower(PowerState::Suspending));
                } else if matches!(power.state, PowerState::Off | PowerState::Suspending) {
                    last_activity.0 = clock.now;
                    power.state = PowerState::Active;
                    ops.push(Op::SetPower(PowerState::Active));
                }
            }
            SystemMsg::Lock(message) => {
                session.state = match message {
                    super::LockMsg::Locking => crate::system::LockState::Locking,
                    super::LockMsg::Locked => crate::system::LockState::Locked,
                    super::LockMsg::Unlocked => crate::system::LockState::Unlocked,
                    super::LockMsg::LockerDied => crate::system::LockState::LockerDied,
                };
                if matches!(message, super::LockMsg::Locking | super::LockMsg::Locked) {
                    control.set_if_neq(crate::ControlCenter {
                        open: false,
                        ..*control
                    });
                    launchpad.open = false;
                    notification.set_if_neq(crate::system::NotificationPanel {
                        open: false,
                        ..notification.clone()
                    });
                    top_bar.close();
                }
            }
            _ => {}
        }
    }
}

pub fn ingest_config_messages(
    mut messages: MessageReader<SystemMsg>,
    mut config: ResMut<crate::ShellConfig>,
    mut rotation: ResMut<crate::components::Rotation>,
    mut devices: ResMut<crate::components::InputDevices>,
    mut virtual_pad: ResMut<crate::virtual_pad::VirtualPad>,
    mut status: ResMut<crate::system::SystemStatus>,
    mut ops: ResMut<crate::ops::PendingOps>,
    mut transitions: Query<&mut crate::ui::UiTransition>,
    mut visual_animations: Query<&mut crate::animation::VisualAnimation>,
) {
    for message in messages.read() {
        if let SystemMsg::ConfigReloaded(next) = message {
            // 10 §2: only an explicit change of `[input.touchscreen].mode`
            // overrides the control-center toggle; other reloads keep it.
            let previous_mode = config.0.input.touchscreen.mode;
            let previous_pad_enabled = config.0.virtual_pad.enabled;
            // 10 §2: `ui.dnd` follows the same rule so a reload does not
            // clobber the control-center toggle.
            let previous_dnd = config.0.ui.dnd;
            config.set_if_neq(crate::ShellConfig(next.clone()));
            if next.ui.dnd != previous_dnd {
                let mut next_status = status.clone();
                next_status.do_not_disturb = next.ui.dnd;
                status.set_if_neq(next_status);
            }
            rotation.set_if_neq(crate::components::Rotation {
                auto: next.rotation.applies_sensor(),
                locked: next.rotation.locked,
                ..*rotation
            });
            let pad_events = virtual_pad.apply_config(&next.virtual_pad, previous_pad_enabled);
            if let Some(output) = virtual_pad.active_output {
                for event in pad_events {
                    ops.push(Op::VirtualPad(output, event));
                }
            }
            if next.input.touchscreen.mode != previous_mode {
                devices.touch_mode = match next.input.touchscreen.mode {
                    nekoland_config::TouchscreenMode::Mixed => crate::components::TouchMode::Mixed,
                    nekoland_config::TouchscreenMode::Touchpad => {
                        crate::components::TouchMode::Touchpad
                    }
                };
            }
            let spring = crate::animation::SpringConfig::from_config(&next.animation);
            for mut transition in &mut transitions {
                transition.set_config(spring);
            }
            for mut animation in &mut visual_animations {
                animation.spring.set_config(spring);
            }
        }
    }
}

pub fn ingest_rotation_messages(
    mut messages: MessageReader<SystemMsg>,
    mut rotation: ResMut<crate::components::Rotation>,
) {
    for message in messages.read() {
        if let SystemMsg::Orientation(orientation) = message {
            let sensor = match orientation {
                super::SensorOrientation::Normal => Some(nekoland_config::Transform::Normal),
                super::SensorOrientation::BottomUp => Some(nekoland_config::Transform::Rotate180),
                super::SensorOrientation::LeftUp => Some(nekoland_config::Transform::Rotate90),
                super::SensorOrientation::RightUp => Some(nekoland_config::Transform::Rotate270),
                super::SensorOrientation::Undefined => rotation.sensor,
            };
            let mut next = *rotation;
            next.sensor = sensor;
            if next.auto && !next.locked {
                next.target = sensor;
            }
            rotation.set_if_neq(next);
        }
    }
}

pub fn ingest_input_messages(
    mut messages: MessageReader<SystemMsg>,
    mut input: ResMut<super::SystemInput>,
    mut launchpad: ResMut<Launchpad>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<NotificationPanel>,
    mut top_bar: ResMut<TopBarMenu>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut internal_focus: ResMut<crate::system::InternalFocus>,
    mut osk: ResMut<crate::osk::Osk>,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut key_actions: MessageWriter<super::KeyAction>,
    config: Res<crate::ShellConfig>,
    outputs: Query<Entity, With<crate::components::OutputStage>>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::SessionActive(active) => input.session_active = *active,
            SystemMsg::SuperPressed => {
                input.super_pressed = true;
                input.super_used = false;
            }
            SystemMsg::SuperReleased => {
                if input.super_pressed && !input.super_used {
                    input.super_taps = input.super_taps.saturating_add(1);
                    // 05 §5: a bare Super (or Logo) tap dispatches whatever
                    // `[bindings]` maps it to; "none" leaves it unbound.
                    let action = config
                        .0
                        .bindings
                        .get("Super")
                        .or_else(|| config.0.bindings.get("Logo"))
                        .cloned();
                    match action {
                        Some(nekoland_config::BindingAction::Builtin(
                            nekoland_config::BuiltinBinding::Launchpad,
                        )) => {
                            super::ui_input::set_launchpad(
                                true,
                                InputKind::Keyboard,
                                &mut control,
                                &mut notification,
                                &mut top_bar,
                                &mut launchpad,
                                &mut window_list,
                                &mut internal_focus,
                                &mut osk,
                            );
                            for output in &outputs {
                                stage_cmds.write(StageCmd::ExitOverview { output });
                            }
                        }
                        Some(action) => {
                            key_actions.write(super::KeyAction(action));
                        }
                        None => {}
                    }
                }
                input.super_pressed = false;
                input.super_used = false;
            }
            SystemMsg::KeyPressed if input.super_pressed => input.super_used = true,
            _ => {}
        }
    }
}

pub fn ingest_volume_keys(
    mut messages: MessageReader<SystemMsg>,
    mut input: ResMut<super::SystemInput>,
    status: Res<SystemStatus>,
    config: Res<crate::ShellConfig>,
    mut system: MessageWriter<SystemCmd>,
    mut ops: ResMut<PendingOps>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::VolumeKey { up, pressed } => {
                if *pressed {
                    input.volume_key = Some(*up);
                    let step = config.0.power.volume_step;
                    let delta = if *up { step } else { -step };
                    system.write(SystemCmd::SetVolume(
                        (status.volume.percent + delta).clamp(0.0, 1.0) as f32,
                    ));
                    ops.push(Op::ArmTimer(
                        TimerKey::VolumeRepeat,
                        Duration::from_millis(config.0.input.keyboard.repeat_delay as u64),
                    ));
                } else if input.volume_key == Some(*up) {
                    input.volume_key = None;
                    ops.push(Op::DisarmTimer(TimerKey::VolumeRepeat));
                }
            }
            SystemMsg::MuteKey { pressed: true } => {
                system.write(SystemCmd::ToggleMute);
            }
            SystemMsg::BrightnessKey { up, pressed: true } => {
                let step = config.0.power.brightness_step;
                let delta = if *up { step } else { -step };
                system.write(SystemCmd::SetBacklight(
                    (status.backlight.percent + delta).clamp(0.0, 1.0) as f32,
                ));
            }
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
            SystemMsg::TabletMode(on) => {
                if devices.tablet_mode != *on {
                    devices.tablet_mode = *on;
                }
            }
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

fn toggle_power(
    power: &mut Power,
    last_activity: &mut crate::system::LastActivity,
    config: &crate::ShellConfig,
    now: std::time::Duration,
    ops: &mut PendingOps,
) {
    let next = if matches!(power.state, PowerState::Off | PowerState::Suspending) {
        PowerState::Active
    } else {
        PowerState::Off
    };
    last_activity.0 = now;
    power.state = next;
    ops.push(Op::SetPower(next));
    if next == PowerState::Off && config.0.power.lock_on_off && !config.0.lock.command.is_empty() {
        ops.push(Op::StartLocker);
    }
}

pub fn ingest_status_messages(
    mut messages: MessageReader<SystemMsg>,
    mut system: ResMut<SystemStatus>,
) {
    for message in messages.read() {
        match message {
            SystemMsg::Battery(battery) if system.battery != *battery => {
                system.battery = battery.clone();
            }
            SystemMsg::Network(network) if system.network != *network => {
                system.network = network.clone();
            }
            SystemMsg::Bluetooth(bluetooth) if system.bluetooth != *bluetooth => {
                system.bluetooth = bluetooth.clone();
            }
            SystemMsg::Volume(volume) if system.volume != *volume => {
                system.volume = volume.clone();
            }
            SystemMsg::Backlight(backlight) if system.backlight != *backlight => {
                system.backlight = backlight.clone();
            }
            SystemMsg::Battery(_)
            | SystemMsg::Network(_)
            | SystemMsg::Bluetooth(_)
            | SystemMsg::Volume(_)
            | SystemMsg::Backlight(_) => {}
            _ => {}
        }
    }
}

pub fn ingest_ui_messages(
    mut messages: MessageReader<SystemMsg>,
    mut banner: ResMut<NotificationBanner>,
    mut center: ResMut<NotificationCenter>,
    active: Res<crate::components::ActiveOutput>,
    status: Res<crate::system::SystemStatus>,
    config: Res<crate::ShellConfig>,
    mut ops: ResMut<PendingOps>,
) {
    // 10 §1: `notification_timeout_ms = 0` keeps the banner up until the
    // user dismisses it or the notification closes.
    let timeout = (config.0.ui.notification_timeout_ms > 0)
        .then(|| Duration::from_millis(config.0.ui.notification_timeout_ms));
    for message in messages.read() {
        match message {
            SystemMsg::NotificationReceived(notification) => {
                if notification.is_system_prompt() {
                    // System prompts (07 §8) only reuse the banner; they never
                    // enter the notification center.
                    if !status.do_not_disturb {
                        banner.visible = true;
                        banner.notification = Some(notification.clone());
                        banner.output = active.0;
                        match timeout {
                            Some(timeout) => {
                                ops.push(Op::ArmTimer(TimerKey::NotificationHide, timeout))
                            }
                            None => ops.push(Op::DisarmTimer(TimerKey::NotificationHide)),
                        }
                    }
                    continue;
                }
                if let Some(existing) = center
                    .items
                    .iter_mut()
                    .find(|existing| existing.id == notification.id)
                {
                    *existing = notification.clone();
                } else {
                    center.items.insert(0, notification.clone());
                    center.items.truncate(50);
                }
                if !status.do_not_disturb {
                    banner.visible = true;
                    banner.notification = Some(notification.clone());
                    banner.output = active.0;
                    if notification.urgency < 2 {
                        match timeout {
                            Some(timeout) => {
                                ops.push(Op::ArmTimer(TimerKey::NotificationHide, timeout))
                            }
                            None => ops.push(Op::DisarmTimer(TimerKey::NotificationHide)),
                        }
                    } else {
                        ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
                    }
                }
            }
            SystemMsg::NotificationClosed(id) => {
                center.items.retain(|notification| notification.id != *id);
                if banner
                    .notification
                    .as_ref()
                    .is_some_and(|notification| notification.id == *id)
                {
                    banner.visible = false;
                    banner.notification = None;
                    banner.output = None;
                    ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
                }
            }
            _ => {}
        }
    }
}

pub fn ingest_fcitx_messages(
    mut messages: MessageReader<SystemMsg>,
    mut osk: ResMut<crate::osk::Osk>,
    virtual_pad: Res<crate::virtual_pad::VirtualPad>,
    lock: Res<crate::system::SessionLock>,
) {
    let suppress_osk = virtual_pad.enabled && lock.state == crate::system::LockState::Unlocked;
    for message in messages.read() {
        let SystemMsg::Fcitx(message) = message else {
            continue;
        };
        let ime_changed =
            |name: &str| osk.current_ime != name || (!name.is_empty() && osk.ime_name.is_empty());
        match message {
            FcitxMsg::ShowRequested => {
                if osk.text_input_active && !suppress_osk {
                    osk.visible = true;
                    osk.reason = Some(crate::osk::OskReason::Auto);
                }
            }
            FcitxMsg::HideRequested => {
                osk.visible = false;
                osk.reason = None;
                osk.clear_candidates();
            }
            FcitxMsg::Preedit(text) => osk.preedit = text.clone(),
            FcitxMsg::PreeditCaret(caret) => osk.preedit_caret = *caret,
            FcitxMsg::Candidates {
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
            FcitxMsg::Deactivated => {
                osk.ime_name.clear();
                osk.preedit.clear();
            }
            FcitxMsg::InputMethods { entries, current } => {
                if osk.ime_group != *entries || ime_changed(current) {
                    osk.ime_group.clone_from(entries);
                    osk.apply_current_ime(current);
                }
            }
            FcitxMsg::CurrentIme(name) => {
                if ime_changed(name) {
                    osk.apply_current_ime(name);
                }
            }
            FcitxMsg::Available(available) => {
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

pub fn ingest_text_input_messages(
    mut messages: MessageReader<SystemMsg>,
    mut osk: ResMut<crate::osk::Osk>,
    virtual_pad: Res<crate::virtual_pad::VirtualPad>,
    lock: Res<crate::system::SessionLock>,
    mut fields: Query<(Entity, &mut crate::ui::UiTextField)>,
    mut draft: ResMut<crate::ui::UiPasswordDraft>,
) {
    let suppress_osk = virtual_pad.enabled && lock.state == crate::system::LockState::Unlocked;
    for message in messages.read() {
        let SystemMsg::TextInput(message) = message else {
            continue;
        };
        match message {
            TextInputMsg::Activated {
                content,
                physical_keyboard,
                tablet_mode,
            } => {
                let was_visible = osk.visible;
                let prev_reason = osk.reason;
                osk.focused_has_text_input = true;
                osk.content_activated(*content, *physical_keyboard, *tablet_mode);
                if suppress_osk && !was_visible {
                    osk.visible = false;
                    osk.reason = prev_reason;
                }
            }
            TextInputMsg::Deactivated => {
                osk.focused_has_text_input = false;
                osk.content_deactivated();
            }
            TextInputMsg::InternalActivated(secret) => {
                let was_visible = osk.visible;
                let prev_reason = osk.reason;
                osk.internal_activated(*secret);
                if suppress_osk && !was_visible {
                    osk.visible = false;
                    osk.reason = prev_reason;
                }
            }
            TextInputMsg::InternalDeactivated => osk.internal_deactivated(),
            TextInputMsg::EditField { entity, edit } => {
                if let Ok((_, mut field)) = fields.get_mut(*entity) {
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
                    if field.key.starts_with("network-password:") {
                        draft.key = field.key.clone();
                        draft.value = field.value.clone();
                    }
                }
            }
        }
    }
}

pub fn ingest_activity(
    mut activity: MessageReader<UserActivity>,
    clock: Res<crate::time::FrameClock>,
    mut power: ResMut<Power>,
    mut last_activity: ResMut<crate::system::LastActivity>,
    mut ops: ResMut<PendingOps>,
) {
    for UserActivity(at) in activity.read() {
        last_activity.0 = last_activity.0.max(*at);
        if power.state == PowerState::Dimmed && !clock.now.is_zero() {
            power.state = PowerState::Active;
            ops.push(Op::SetPower(PowerState::Active));
        }
    }
}

type WindowQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static crate::components::ParentWindow>,
        Option<&'static crate::components::OnOutput>,
    ),
    (
        With<crate::components::Window>,
        Without<bevy_ecs::resource::IsResource>,
    ),
>;

pub fn ingest_client_messages(
    mut messages: MessageReader<ClientMsg>,
    mut stages: Query<&mut crate::components::OutputStage>,
    mut gestures: Query<&mut super::OutputGesture>,
    mut pointer: ResMut<super::PointerGestures>,
    windows: WindowQuery,
    rects: Query<&crate::components::LayoutRect>,
    mut stacking: Query<(Entity, &mut crate::components::Stacking)>,
    mut commands: Commands,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut transaction: ResMut<crate::ops::PendingTransaction>,
    mut menu: ResMut<crate::ui::TopBarMenu>,
    config: Res<crate::ShellConfig>,
    info: Query<&crate::components::AppInfo>,
    mode_pending: Query<(), With<crate::policy::WindowModePending>>,
    parents: Query<(), With<crate::components::ParentWindow>>,
) {
    for message in messages.read() {
        ingest_client_message(
            message.clone(),
            &mut stages,
            &mut gestures,
            &mut pointer,
            &windows,
            &mut stacking,
            &mut commands,
            &mut stage_cmds,
            &mut transaction,
            &mut menu,
            &rects,
            &config,
            &info,
            &mode_pending,
            &parents,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn ingest_client_message(
    message: ClientMsg,
    stages: &mut Query<&mut crate::components::OutputStage>,
    gestures: &mut Query<&mut super::OutputGesture>,
    pointer: &mut super::PointerGestures,
    windows: &WindowQuery,
    stacking: &mut Query<(Entity, &mut crate::components::Stacking)>,
    commands: &mut Commands,
    stage_cmds: &mut MessageWriter<StageCmd>,
    transaction: &mut ResMut<crate::ops::PendingTransaction>,
    menu: &mut ResMut<crate::ui::TopBarMenu>,
    rects: &Query<&crate::components::LayoutRect>,
    config: &crate::ShellConfig,
    info: &Query<&crate::components::AppInfo>,
    mode_pending: &Query<(), With<crate::policy::WindowModePending>>,
    parents: &Query<(), With<crate::components::ParentWindow>>,
) {
    match message {
        ClientMsg::Mapped(entity) => {
            if let Some(mode) = mapped_rule_mode(entity, config, info, mode_pending, parents) {
                stage_cmds.write(StageCmd::AdoptWindowMode {
                    window: entity,
                    mode,
                });
            }
            mapped(entity, stages, windows, stacking, commands)
        }
        ClientMsg::Unmapped(entity) | ClientMsg::MinimizeRequest(entity) => {
            unmap(entity, stages, windows, commands)
        }
        ClientMsg::Destroyed(entity) => {
            destroyed(entity, stages, gestures, pointer, windows, commands);
            if menu.target == Some(entity) {
                menu.close();
            }
        }
        ClientMsg::FullscreenRequest(entity, fullscreen) => {
            fullscreen_request(entity, fullscreen, stages, windows, commands);
        }
        ClientMsg::ActivateRequest(entity) => {
            let Some(root) = root_window(entity, windows) else {
                return;
            };
            let output = windows
                .get(root)
                .ok()
                .and_then(|(_, _, output)| output.map(|output| output.0));
            raise(entity, stacking);
            if let Some(output) = output {
                stage_cmds.write(StageCmd::FocusFloating {
                    output,
                    window: root,
                });
            }
        }
        ClientMsg::Modal(entity, modal) => set_modal(entity, modal, commands),
        ClientMsg::TransactionFinished => {
            transaction.set_if_neq(crate::ops::PendingTransaction::default());
        }
        ClientMsg::InteractedWith(entity) => interacted_with(entity, stages, windows, stacking),
        ClientMsg::MaximizeRequest(entity, maximize) => {
            if let Ok((_, _, Some(output))) = windows.get(entity) {
                stage_cmds.write(if maximize {
                    StageCmd::Maximize {
                        output: output.0,
                        window: entity,
                    }
                } else {
                    StageCmd::Restore {
                        output: output.0,
                        window: entity,
                    }
                });
            }
        }
        ClientMsg::MoveRequest { window, source } => {
            queue_client_gesture(
                window,
                source,
                super::ClientGestureKind::Move,
                windows,
                gestures,
                pointer,
            );
        }
        ClientMsg::ResizeRequest {
            window,
            source,
            edges,
        } => {
            queue_client_gesture(
                window,
                source,
                super::ClientGestureKind::Resize(edges),
                windows,
                gestures,
                pointer,
            );
        }
        ClientMsg::WindowMenuRequest { window, pos } => {
            let Some(_root) = root_window(window, windows) else {
                return;
            };
            let anchor = rects
                .get(window)
                .ok()
                .map(|rect| crate::geometry::Point::new(rect.0.x + pos.x, rect.0.y + pos.y))
                .unwrap_or(pos);
            raise(window, stacking);
            menu.open_window(crate::ui::InputKind::Pointer, window, anchor);
        }
        ClientMsg::LayerMapped(_) | ClientMsg::LayerDestroyed(_) => {}
    }
}

fn fullscreen_request(
    entity: Entity,
    fullscreen: bool,
    stages: &mut Query<&mut crate::components::OutputStage>,
    windows: &WindowQuery,
    commands: &mut Commands,
) {
    if fullscreen
        && let Ok((_, _, Some(output))) = windows.get(entity)
        && stages
            .get(output.0)
            .is_ok_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Split)
    {
        commands
            .entity(entity)
            .remove::<crate::components::WantsFullscreen>();
        return;
    }
    commands
        .entity(entity)
        .insert(crate::components::WantsFullscreen(fullscreen));
}

fn queue_client_gesture(
    window: Entity,
    source: super::GestureSource,
    kind: super::ClientGestureKind,
    windows: &WindowQuery,
    gestures: &mut Query<&mut super::OutputGesture>,
    pointer: &mut super::PointerGestures,
) {
    let pending = super::PendingClientGesture {
        window,
        source,
        kind,
    };
    match source {
        super::GestureSource::Pointer => pointer.pending_client_gesture = Some(pending),
        super::GestureSource::Touch(_) => {
            if let Ok((_, _, Some(output))) = windows.get(window)
                && let Ok(mut gesture) = gestures.get_mut(output.0)
            {
                gesture.pending = Some(pending);
            }
        }
    }
}

/// 06 §2: the first `Mapped` applies the mode its rules select, including
/// an `app_id`/`title` that only arrived before mapping. Dialog children
/// never take rule actions.
fn mapped_rule_mode(
    entity: Entity,
    config: &crate::ShellConfig,
    info: &Query<&crate::components::AppInfo>,
    mode_pending: &Query<(), With<crate::policy::WindowModePending>>,
    parents: &Query<(), With<crate::components::ParentWindow>>,
) -> Option<WindowRuleMode> {
    if !mode_pending.contains(entity) || parents.contains(entity) {
        return None;
    }
    if config.0.window_rule.is_empty()
        && matches!(config.0.window.default_mode, WindowMode::Floating)
    {
        return None;
    }
    let info = info.get(entity).ok()?;
    if info.app_id.is_empty() && info.title.is_empty() {
        return None;
    }
    match crate::policy::resolve_window_policy(&config.0, &info.app_id, &info.title).mode {
        WindowRuleMode::Floating => None,
        mode => Some(mode),
    }
}

fn mapped(
    entity: Entity,
    stages: &mut Query<&mut crate::components::OutputStage>,
    windows: &WindowQuery,
    stacking: &mut Query<(Entity, &mut crate::components::Stacking)>,
    commands: &mut Commands,
) {
    commands
        .entity(entity)
        .remove::<crate::components::Unmapped>();
    let Ok((_, parent, output)) = windows.get(entity) else {
        return;
    };
    let root = parent.and_then(|parent| root_window(parent.0, windows));
    raise(root.unwrap_or(entity), stacking);
    if parent.is_none()
        && let Some(output) = output
        && let Ok(mut stage) = stages.get_mut(output.0)
    {
        // 06 §2/§3: a new window goes to the front of the MRU on every stage;
        // `Canvas` additionally focuses it floating. A rule-selected
        // `maximized`/`fullscreen` window then takes the screen in
        // `adopt_window_mode`.
        if stage.0.mode.kind() == crate::stage::StageKind::Canvas {
            stage.0.focus_floating(entity);
        } else if !stage.0.recents.iter().any(|item| item.contains(entity)) {
            stage
                .0
                .recents
                .insert(0, crate::stage::RecentItem::Single(entity));
        }
    }
}

fn unmap(
    entity: Entity,
    stages: &mut Query<&mut crate::components::OutputStage>,
    windows: &WindowQuery,
    commands: &mut Commands,
) {
    commands.entity(entity).insert(crate::components::Unmapped);
    commands
        .entity(entity)
        .remove::<crate::animation::VisualAnimation>();
    if let Ok((_, _, output)) = windows.get(entity)
        && let Some(output) = output
        && let Ok(mut stage) = stages.get_mut(output.0)
    {
        stage.0.remove(entity);
    }
}

fn destroyed(
    entity: Entity,
    stages: &mut Query<&mut crate::components::OutputStage>,
    gestures: &mut Query<&mut super::OutputGesture>,
    pointer: &mut super::PointerGestures,
    windows: &WindowQuery,
    commands: &mut Commands,
) {
    for mut gesture in gestures {
        if gesture
            .pending
            .is_some_and(|pending| pending.window == entity)
        {
            gesture.pending = None;
        }
        match &gesture.kind {
            super::OutputGestureKind::WindowDrag(drag) if drag.window == entity => {
                gesture.kind = super::OutputGestureKind::Idle;
            }
            super::OutputGestureKind::Thumbnail(drag) if drag.window == entity => {
                gesture.kind = super::OutputGestureKind::Idle;
            }
            _ => {}
        }
    }
    if pointer
        .window_drag
        .is_some_and(|drag| drag.window == entity)
    {
        pointer.window_drag = None;
        pointer.pointer_button = None;
    }
    if pointer.divider.is_some_and(|drag| drag.output == entity) {
        pointer.divider = None;
        pointer.pointer_button = None;
    }
    if pointer
        .last_title_click
        .is_some_and(|(window, _, _)| window == entity)
    {
        pointer.last_title_click = None;
    }
    if pointer
        .pending_client_gesture
        .is_some_and(|pending| pending.window == entity)
    {
        pointer.pending_client_gesture = None;
    }
    for (child, parent, _) in windows {
        if parent.is_some_and(|parent| parent.0 == entity) {
            commands
                .entity(child)
                .remove::<crate::components::ParentWindow>();
        }
    }
    for mut stage in stages {
        let before = stage.bypass_change_detection().0.clone();
        stage.bypass_change_detection().0.remove(entity);
        if stage.0 != before {
            stage.set_changed();
        }
    }
}

fn set_modal(entity: Entity, modal: bool, commands: &mut Commands) {
    if modal {
        commands.entity(entity).insert(crate::components::Modal);
    } else {
        commands.entity(entity).remove::<crate::components::Modal>();
    }
}

fn interacted_with(
    entity: Entity,
    stages: &mut Query<&mut crate::components::OutputStage>,
    windows: &WindowQuery,
    stacking: &mut Query<(Entity, &mut crate::components::Stacking)>,
) {
    let Some(root) = root_window(entity, windows) else {
        return;
    };
    raise(root, stacking);
    if let Ok((_, _, Some(output))) = windows.get(root)
        && let Ok(mut stage) = stages.get_mut(output.0)
    {
        let before = stage.bypass_change_detection().0.clone();
        match &before.mode {
            crate::stage::StageMode::Split { first, second, .. } => {
                let side = if *first == root {
                    crate::stage::Side::First
                } else if *second == root {
                    crate::stage::Side::Second
                } else {
                    return;
                };
                stage.bypass_change_detection().0.focus_side(side);
            }
            crate::stage::StageMode::Single(_) | crate::stage::StageMode::Overview { .. } => {}
            crate::stage::StageMode::Canvas => {
                stage.bypass_change_detection().0.focus_floating(root);
            }
        }
        if stage.0 != before {
            stage.set_changed();
        }
    }
}

fn root_window(entity: Entity, windows: &WindowQuery) -> Option<Entity> {
    windows.get(entity).ok()?;
    let mut root = entity;
    let limit = windows.iter().count();
    for _ in 0..=limit {
        let Ok((_, Some(parent), _)) = windows.get(root) else {
            return Some(root);
        };
        if parent.0 == root {
            return None;
        }
        root = parent.0;
    }
    None
}

fn raise(entity: Entity, stacking: &mut Query<(Entity, &mut crate::components::Stacking)>) {
    let max = stacking
        .iter()
        .map(|(_, stacking)| stacking.0)
        .max()
        .unwrap_or(0);
    if let Ok((_, mut window_stacking)) = stacking.get_mut(entity) {
        window_stacking.set_if_neq(crate::components::Stacking(max.saturating_add(1)));
    }
}

pub fn ingest_app_list(
    mut messages: MessageReader<crate::apps::AppListMsg>,
    mut list: ResMut<crate::apps::AppList>,
) {
    for crate::apps::AppListMsg(entries) in messages.read() {
        if list.entries != *entries {
            list.replace(entries.clone());
        }
    }
}

pub fn ingest_switcher(
    mut messages: MessageReader<SwitcherMsg>,
    mut switcher: ResMut<crate::switcher::Switcher>,
    stages: Query<&mut crate::components::OutputStage>,
    active: Res<crate::components::ActiveOutput>,
    mut ops: ResMut<PendingOps>,
    mut stage_cmds: MessageWriter<StageCmd>,
) {
    for message in messages.read() {
        match message {
            SwitcherMsg::Step {
                modifier,
                backwards,
            } => {
                let Some(output) = active.0 else {
                    continue;
                };
                let Some(count) = stages
                    .get(output)
                    .ok()
                    .map(|stage| stage.0.switcher_candidate_count())
                else {
                    continue;
                };
                if switcher.active && switcher.output != Some(output) {
                    continue;
                }
                let was_active = switcher.active;
                if switcher.step(*modifier, *backwards, count, InputKind::Keyboard, output)
                    && !was_active
                {
                    ops.push(Op::ArmTimer(
                        TimerKey::SwitcherShow,
                        crate::switcher::Switcher::quick_press_delay(),
                    ));
                }
            }
            SwitcherMsg::Release { modifier } => {
                if let Some((output, index)) = switcher.release(*modifier)
                    && stages.get(output).is_ok()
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

pub fn timer_power(
    mut timers: MessageReader<crate::time::TimerFired>,
    mut input: ResMut<super::SystemInput>,
    mut menu: ResMut<PowerMenu>,
    mut reveal: ResMut<StatusBarReveal>,
    mut power: ResMut<Power>,
    mut last_activity: ResMut<crate::system::LastActivity>,
    config: Res<crate::ShellConfig>,
    clock: Res<crate::time::FrameClock>,
    mut ops: ResMut<PendingOps>,
    active: Res<crate::components::ActiveOutput>,
    outputs: Query<Entity, With<crate::components::OutputStage>>,
    mut redraw: ResMut<crate::ops::RedrawRequest>,
) {
    for crate::time::TimerFired(key) in timers.read() {
        match key {
            TimerKey::PowerButtonHold if input.power_button_down => {
                input.power_hold_fired = true;
                menu.open = true;
                menu.output = active.0;
                queue_all_redraws(&outputs, &mut redraw);
            }
            TimerKey::TopEdgeDwell => {
                reveal.visible = true;
                queue_all_redraws(&outputs, &mut redraw);
                ops.push(Op::ArmTimer(
                    TimerKey::StatusBarReveal,
                    Duration::from_secs(3),
                ));
            }
            TimerKey::Idle => {
                handle_idle(&config, &clock, &mut power, &mut last_activity, &mut ops);
                queue_all_redraws(&outputs, &mut redraw);
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn timer_ui(
    mut timers: MessageReader<crate::time::TimerFired>,
    mut osd: ResMut<Osd>,
    mut banner: ResMut<NotificationBanner>,
    mut reveal: ResMut<StatusBarReveal>,
    mut switcher: ResMut<crate::switcher::Switcher>,
    mut ops: ResMut<PendingOps>,
    power: Res<Power>,
    lock: Res<crate::system::SessionLock>,
    outputs: Query<(Entity, &crate::components::OutputStage)>,
    window_states: Query<&crate::components::TargetStates>,
    mut redraw: ResMut<crate::ops::RedrawRequest>,
) {
    for crate::time::TimerFired(key) in timers.read() {
        match key {
            TimerKey::Clock => {
                let locked = lock.state != crate::system::LockState::Unlocked;
                let power_off = matches!(power.state, PowerState::Off | PowerState::Suspending);
                for (output, stage) in &outputs {
                    let fullscreen = match &stage.0.mode {
                        crate::stage::StageMode::Single(window) => window_states
                            .get(*window)
                            .is_ok_and(|states| states.fullscreen),
                        _ => false,
                    };
                    if crate::ui::top_bar_visible(locked, power_off, fullscreen, reveal.visible) {
                        redraw.queue(output);
                    }
                }
            }
            TimerKey::OsdHide => osd.visible = false,
            TimerKey::NotificationHide => {
                banner.visible = false;
                banner.notification = None;
                banner.output = None;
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

fn queue_all_redraws(
    outputs: &Query<Entity, With<crate::components::OutputStage>>,
    redraw: &mut crate::ops::RedrawRequest,
) {
    for output in outputs {
        redraw.queue(output);
    }
}

pub fn timer_input(
    mut timers: MessageReader<crate::time::TimerFired>,
    mut gestures: Query<&mut super::OutputGesture>,
    mut osk: ResMut<crate::osk::Osk>,
    modes: Query<&crate::components::OutputMode>,
    input: Res<super::SystemInput>,
    status: Res<SystemStatus>,
    config: Res<crate::ShellConfig>,
    mut system: MessageWriter<SystemCmd>,
    mut ops: ResMut<PendingOps>,
) {
    for crate::time::TimerFired(key) in timers.read() {
        match key {
            TimerKey::GesturePause(slot) => {
                for mut output in &mut gestures {
                    if let super::OutputGestureKind::Edge(super::EdgeGesture::Bottom {
                        slot: active,
                        gesture,
                    }) = &mut output.kind
                        && active.0 as u64 == *slot
                    {
                        gesture.mark_paused();
                    }
                }
            }
            TimerKey::LongPress(slot) => {
                let slot_u32 = (*slot).min(u32::MAX as u64) as u32;
                if let Some(touch) = osk.touches.get(&slot_u32).cloned() {
                    if touch.drag || touch.form_button {
                        osk.toggle_form_picker();
                    } else if let Some(key) = touch.key
                        && let Ok(mode) = modes.get(touch.output)
                    {
                        let size = mode.logical_size();
                        osk.show_alternates(
                            key,
                            crate::geometry::Rect::new(0.0, 0.0, size.width, size.height),
                        );
                    }
                } else {
                    ops.push(Op::LongPress(*slot));
                }
            }
            TimerKey::KeyRepeat => {
                let backspace = osk.touches.values().find(|touch| {
                    touch.key.is_some_and(|key| {
                        matches!(osk.action(key), Some(crate::osk::OskKeyAction::Backspace))
                    })
                });
                if let Some(touch) = backspace {
                    ops.push(Op::Osk(
                        touch.output,
                        crate::ops::OskOp::Outcome(crate::osk::OskOutcome::KeyTap(
                            "BackSpace".to_owned(),
                        )),
                    ));
                    let rate = config.0.input.keyboard.repeat_rate.max(1) as u64;
                    ops.push(Op::ArmTimer(
                        TimerKey::KeyRepeat,
                        Duration::from_millis((1000 / rate).max(16)),
                    ));
                } else {
                    ops.push(Op::KeyRepeat);
                }
            }
            TimerKey::VolumeRepeat => {
                if let Some(up) = input.volume_key {
                    let step = config.0.power.volume_step;
                    let delta = if up { step } else { -step };
                    system.write(SystemCmd::SetVolume(
                        (status.volume.percent + delta).clamp(0.0, 1.0) as f32,
                    ));
                    let rate = config.0.input.keyboard.repeat_rate.max(1) as u64;
                    ops.push(Op::ArmTimer(
                        TimerKey::VolumeRepeat,
                        Duration::from_millis((1000 / rate).max(16)),
                    ));
                }
            }
            _ => {}
        }
    }
}

fn handle_idle(
    config: &crate::ShellConfig,
    clock: &crate::time::FrameClock,
    power: &mut Power,
    last_activity: &mut crate::system::LastActivity,
    ops: &mut PendingOps,
) {
    let idle_for = clock.now.saturating_sub(last_activity.0);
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
    if next == power.state {
        return;
    }
    if next == PowerState::Off && power.state != PowerState::Off {
        last_activity.0 = clock.now;
    }
    power.state = next;
    ops.push(Op::SetPower(next));
    if next == PowerState::Off && config.0.power.lock_on_off && !config.0.lock.command.is_empty() {
        ops.push(Op::StartLocker);
    }
}
