//! PolicySet::System: applies outbound system commands and OSK commands.

use bevy_ecs::prelude::*;
use std::time::Duration;

use crate::{
    ControlCenter,
    components::{OutputPower, PowerLevel},
    ops::{DbusRequest, Op, PendingOps, TimerKey},
    system::{Power, PowerState, SystemStatus},
    ui::{InputKind, Osd, OsdKind, PowerAction},
};

use super::{InputCmd, LaunchpadRequest, OskCmd, SystemCmd, SystemMsg, UiMotionCmd};

pub fn begin_foreground_animations(
    mut messages: MessageReader<super::AnimateForeground>,
    stages: Query<&crate::components::OutputStage>,
    mut animations: Query<&mut crate::animation::VisualAnimation>,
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
        let target = crate::components::Visual::default();
        let spring = crate::animation::SpringConfig {
            stiffness: config.0.animation.stiffness,
            damping_ratio: config.0.animation.damping_ratio,
            slowdown: config.0.animation.slowdown,
        };
        if let Ok(mut animation) = animations.get_mut(window) {
            animation.spring.retarget(target, spring);
            continue;
        }
        let start = crate::components::Visual {
            offset: crate::geometry::Point::new(0.0, 24.0),
            alpha: 0.55,
            ..target
        };
        commands.entity(window).insert((
            start,
            crate::animation::VisualAnimation {
                spring: crate::animation::VisualSpring::from_visual(start, target, spring),
                last: clock.now,
            },
        ));
    }
}

pub fn apply_input_commands(
    mut commands: MessageReader<InputCmd>,
    mut ops: ResMut<PendingOps>,
    mut system: MessageWriter<SystemMsg>,
    mut stage: MessageWriter<super::StageCmd>,
    outputs: Query<Entity, With<crate::components::OutputStage>>,
    mut rotation: ResMut<crate::components::Rotation>,
    mut launchpad: ResMut<crate::apps::Launchpad>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<crate::system::NotificationPanel>,
    mut top_bar: ResMut<crate::ui::TopBarMenu>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut internal_focus: ResMut<crate::system::InternalFocus>,
    mut osk: ResMut<crate::osk::Osk>,
) {
    for command in commands.read() {
        match command.clone() {
            InputCmd::Op(op) => ops.push(op),
            InputCmd::ArmTimer(key, duration) => ops.push(Op::ArmTimer(key, duration)),
            InputCmd::DisarmTimer(key) => ops.push(Op::DisarmTimer(key)),
            InputCmd::ShowSystemMsg(message) => {
                system.write(message);
            }
            InputCmd::SetRotationLock(locked) => {
                rotation.set_if_neq(crate::components::Rotation {
                    locked,
                    ..*rotation
                });
            }
            InputCmd::Launchpad(request) => {
                let open = match request {
                    LaunchpadRequest::Show => true,
                    LaunchpadRequest::Hide => false,
                    LaunchpadRequest::Toggle => !launchpad.open,
                };
                super::ui_input::set_launchpad(
                    open,
                    InputKind::Pointer,
                    &mut control,
                    &mut notification,
                    &mut top_bar,
                    &mut launchpad,
                    &mut window_list,
                    &mut internal_focus,
                    &mut osk,
                );
                if open {
                    for output in &outputs {
                        stage.write(super::StageCmd::ExitOverview { output });
                    }
                }
            }
        }
    }
}

pub fn apply_system_commands(
    mut commands: MessageReader<SystemCmd>,
    mut status: ResMut<SystemStatus>,
    mut osd: ResMut<Osd>,
    mut ops: ResMut<PendingOps>,
) {
    for command in commands.read() {
        match command {
            SystemCmd::SetVolume(percent) => {
                let percent = f64::from(*percent).clamp(0.0, 1.0);
                if (status.volume.percent - percent).abs() > f64::EPSILON {
                    status.volume.percent = percent;
                    ops.push(Op::SetVolume(percent));
                    ops.push(Op::Dbus(DbusRequest::SetVolume(percent as f32)));
                    show_osd(
                        &mut osd,
                        &mut ops,
                        "音量",
                        Some(percent as f32),
                        OsdKind::Volume,
                    );
                }
            }
            SystemCmd::ToggleMute => {
                status.volume.muted = !status.volume.muted;
                ops.push(Op::SetVolume(status.volume.percent));
                ops.push(Op::Dbus(DbusRequest::ToggleMute));
                show_osd(
                    &mut osd,
                    &mut ops,
                    if status.volume.muted {
                        "静音"
                    } else {
                        "取消静音"
                    },
                    None,
                    OsdKind::Volume,
                );
            }
            SystemCmd::SetBacklight(percent) => {
                let percent = f64::from(*percent).clamp(0.0, 1.0);
                if (status.backlight.percent - percent).abs() > f64::EPSILON {
                    status.backlight.percent = percent;
                    ops.push(Op::SetBacklight(percent as f32));
                    ops.push(Op::Dbus(DbusRequest::SetBrightness(percent as f32)));
                    show_osd(
                        &mut osd,
                        &mut ops,
                        "亮度",
                        Some(percent as f32),
                        OsdKind::Brightness,
                    );
                }
            }
            SystemCmd::SetWifi(enabled) => {
                if status.network.enabled != *enabled {
                    ops.push(Op::Dbus(DbusRequest::SetWifi(*enabled)));
                }
            }
            SystemCmd::ConnectWifi { ssid, password } => {
                ops.push(Op::Dbus(DbusRequest::ConnectWifi {
                    ssid: ssid.clone(),
                    password: password.clone(),
                }));
            }
            SystemCmd::SetBluetooth(enabled) => {
                if status.bluetooth.enabled != *enabled {
                    ops.push(Op::Dbus(DbusRequest::SetBluetooth(*enabled)));
                }
            }
            SystemCmd::Power(action) => match action {
                PowerAction::Lock => ops.push(Op::StartLocker),
                PowerAction::Suspend => ops.push(Op::Dbus(DbusRequest::Suspend)),
                PowerAction::Logout => ops.push(Op::Dbus(DbusRequest::Logout)),
                PowerAction::PowerOff => ops.push(Op::Dbus(DbusRequest::PowerOff)),
                PowerAction::Reboot => ops.push(Op::Dbus(DbusRequest::Reboot)),
            },
            SystemCmd::Lock => ops.push(Op::StartLocker),
        }
    }
}

/// Sample the normalized open/close springs of compositor-drawn blocks on
/// the frame clock. Gesture input tracks the finger directly; discrete
/// open/close releases the spring, which settles here and then no longer
/// queues redraws.
pub fn apply_ui_motion_cmds(
    mut commands: MessageReader<UiMotionCmd>,
    config: Res<crate::ShellConfig>,
    outputs: Query<&crate::components::OutputStage>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<crate::system::NotificationPanel>,
    mut launchpad: ResMut<crate::apps::Launchpad>,
    mut window_list: ResMut<crate::components::WindowListState>,
) {
    use crate::ui::SurfaceKind;
    let spring = crate::animation::SpringConfig {
        stiffness: config.0.animation.stiffness,
        damping_ratio: config.0.animation.damping_ratio,
        slowdown: config.0.animation.slowdown,
    };
    for &command in commands.read() {
        let (output, kind) = command.surface();
        if !outputs.contains(output) && !matches!(command, UiMotionCmd::Cancel { .. }) {
            continue;
        }
        let (motion, progress, open) = match kind {
            SurfaceKind::ControlCenter => {
                let panel = &mut *control;
                if matches!(command, UiMotionCmd::Track { .. }) {
                    panel.opened_by = InputKind::Touch;
                    panel.focus_visible = false;
                }
                (&mut panel.motion, &mut panel.progress, panel.open)
            }
            SurfaceKind::NotificationCenter => {
                let panel = &mut *notification;
                if matches!(command, UiMotionCmd::Track { .. }) {
                    panel.opened_by = InputKind::Touch;
                }
                (&mut panel.motion, &mut panel.progress, panel.open)
            }
            SurfaceKind::Launchpad => {
                let panel = &mut *launchpad;
                (&mut panel.motion, &mut panel.progress, panel.open)
            }
            SurfaceKind::WindowList => {
                let panel = &mut *window_list;
                (&mut panel.motion, &mut panel.progress, panel.open)
            }
            _ => continue,
        };
        motion.apply_command(command, open, spring);
        *progress = motion.position();
    }
}

pub fn drive_ui_motion(
    clock: Res<crate::time::FrameClock>,
    config: Res<crate::ShellConfig>,
    mut launchpad: ResMut<crate::apps::Launchpad>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut control: ResMut<ControlCenter>,
    mut notification: ResMut<crate::system::NotificationPanel>,
    mut menu: ResMut<crate::ui::TopBarMenu>,
    outputs: Query<Entity, With<crate::components::OutputMode>>,
    surfaces: Query<&crate::ui::UiSurface>,
    mut redraw: ResMut<crate::ops::RedrawRequest>,
) {
    use bevy_ecs::change_detection::DetectChangesMut;

    let spring = crate::animation::SpringConfig {
        stiffness: config.0.animation.stiffness,
        damping_ratio: config.0.animation.damping_ratio,
        slowdown: config.0.animation.slowdown,
    };
    let frame_now = outputs
        .iter()
        .map(|output| clock.next_present(output).max(clock.now))
        .min()
        .unwrap_or(clock.now);
    let launchpad_progress = {
        let data = launchpad.bypass_change_detection();
        let open = data.open;
        advance_block(&mut data.motion, open, frame_now, clock.now, spring)
    };
    let window_list_progress = {
        let data = window_list.bypass_change_detection();
        let open = data.open;
        advance_block(&mut data.motion, open, frame_now, clock.now, spring)
    };
    let control_progress = {
        let data = control.bypass_change_detection();
        let open = data.open;
        advance_block(&mut data.motion, open, frame_now, clock.now, spring)
    };
    let notification_progress = {
        let data = notification.bypass_change_detection();
        let open = data.open;
        advance_block(&mut data.motion, open, frame_now, clock.now, spring)
    };
    let launched = launchpad_progress.is_some_and(|step| step.active);
    let window_listed = window_list_progress.is_some_and(|step| step.active);
    let panel = control_progress.is_some_and(|step| step.active);
    let notifications = notification_progress.is_some_and(|step| step.active);
    if let Some(step) = launchpad_progress
        && step.changed
    {
        launchpad.bypass_change_detection().progress = step.position;
        launchpad.set_changed();
    }
    if let Some(step) = window_list_progress
        && step.changed
    {
        let data = window_list.bypass_change_detection();
        data.progress = step.position;
        window_list.set_changed();
    }
    if let Some(step) = control_progress
        && step.changed
    {
        control.bypass_change_detection().progress = step.position;
        control.set_changed();
    }
    if let Some(step) = notification_progress
        && step.changed
    {
        notification.bypass_change_detection().progress = step.position;
        notification.set_changed();
    }

    let menu_fading = advance_menu_fade(&clock, &surfaces, &mut menu);
    queue_motion_redraws(
        &surfaces,
        &mut redraw,
        [
            (launched, crate::ui::SurfaceKind::Launchpad),
            (window_listed, crate::ui::SurfaceKind::WindowList),
            (panel, crate::ui::SurfaceKind::ControlCenter),
            (notifications, crate::ui::SurfaceKind::NotificationCenter),
        ],
        menu_fading,
    );
}

fn advance_menu_fade(
    clock: &crate::time::FrameClock,
    surfaces: &Query<&crate::ui::UiSurface>,
    menu: &mut ResMut<crate::ui::TopBarMenu>,
) -> bool {
    let data = menu.bypass_change_detection();
    let Some(kind) = data.closing.filter(|_| data.open.is_none()) else {
        return false;
    };
    let now = surfaces
        .iter()
        .find(|surface| surface.kind == crate::ui::SurfaceKind::Menu(kind))
        .map_or(clock.now, |surface| {
            clock.next_present(surface.output).max(clock.now)
        });
    let last = data.fade_sample.unwrap_or(clock.now);
    let before = data.fade.position();
    let work = data.fade.step(now.saturating_sub(last).as_secs_f64());
    data.fade_sample = work.then_some(now.max(last));
    let changed = data.fade.position() != before;
    if !work {
        data.closing = None;
        data.closing_for = None;
    }
    if changed || !work {
        menu.set_changed();
    }
    work
}

pub fn ui_motion_needs_tick(
    launchpad: Res<crate::apps::Launchpad>,
    window_list: Res<crate::components::WindowListState>,
    control: Res<ControlCenter>,
    notification: Res<crate::system::NotificationPanel>,
    menu: Res<crate::ui::TopBarMenu>,
) -> bool {
    launchpad.motion.has_work()
        || window_list.motion.has_work()
        || control.motion.has_work()
        || notification.motion.has_work()
        || menu.fade.has_work()
        || launchpad.is_changed()
        || window_list.is_changed()
        || control.is_changed()
        || notification.is_changed()
        || menu.is_changed()
}

fn queue_motion_redraws(
    surfaces: &Query<&crate::ui::UiSurface>,
    redraw: &mut crate::ops::RedrawRequest,
    kinds: [(bool, crate::ui::SurfaceKind); 4],
    menu_fading: bool,
) {
    for (animating, kind) in kinds {
        if animating {
            queue_kind(surfaces, redraw, |surface_kind| surface_kind == kind);
        }
    }
    if menu_fading {
        queue_kind(surfaces, redraw, |surface_kind| {
            matches!(surface_kind, crate::ui::SurfaceKind::Menu(_))
        });
    }
}

fn queue_kind(
    surfaces: &Query<&crate::ui::UiSurface>,
    redraw: &mut crate::ops::RedrawRequest,
    matches: impl Fn(crate::ui::SurfaceKind) -> bool,
) {
    for surface in surfaces {
        if matches(surface.kind) {
            redraw.queue(surface.output);
        }
    }
}

fn advance_block(
    motion: &mut crate::animation::ProgressSpring,
    open: bool,
    now: Duration,
    frame_start: Duration,
    config: crate::animation::SpringConfig,
) -> Option<MotionStep> {
    let target = if open { 1.0 } else { 0.0 };
    if motion.target() != target {
        motion.ensure_target(target, config);
    }
    if !motion.has_work() {
        return None;
    }
    let before = motion.position();
    let active = motion.advance(now, frame_start);
    let position = motion.position();
    let changed = position != before;
    if !active && !changed {
        return None;
    }
    Some(MotionStep {
        position,
        changed,
        active,
    })
}

#[derive(Debug, Clone, Copy)]
struct MotionStep {
    position: f64,
    changed: bool,
    active: bool,
}

pub fn drive_output_power(
    power: Res<Power>,
    mut outputs: Query<(Entity, &mut OutputPower)>,
    mut ops: ResMut<PendingOps>,
) {
    if !power.is_changed() {
        return;
    }
    let level = match power.state {
        PowerState::Off | PowerState::Suspending => PowerLevel::Off,
        PowerState::Active | PowerState::Dimmed => PowerLevel::On,
    };
    for (entity, mut output_power) in &mut outputs {
        if output_power.0 == level {
            continue;
        }
        let was_on = output_power.0 != PowerLevel::Off;
        output_power.0 = level;
        ops.push(Op::SetOutputPower {
            output: entity,
            on: level == PowerLevel::On,
            was_on,
        });
    }
}

fn show_osd(osd: &mut Osd, ops: &mut PendingOps, text: &str, value: Option<f32>, kind: OsdKind) {
    osd.visible = true;
    osd.text = text.to_owned();
    osd.value = value;
    osd.kind = kind;
    ops.push(Op::ArmTimer(TimerKey::OsdHide, Duration::from_millis(1500)));
}

pub fn apply_osk_commands(
    mut commands: MessageReader<OskCmd>,
    mut osk: ResMut<crate::osk::Osk>,
    mut ops: ResMut<PendingOps>,
    active: Res<crate::components::ActiveOutput>,
) {
    for command in commands.read() {
        match command {
            OskCmd::Show => {
                osk.visible = true;
                osk.reason = Some(crate::osk::OskReason::Manual);
            }
            OskCmd::Hide => {
                osk.visible = false;
                osk.reason = None;
                osk.set_pressed(None);
            }
            OskCmd::Toggle => osk.manual_toggle(),
            OskCmd::SetForm(form) => {
                if osk.set_form(*form) {
                    ops.push(Op::Osk(
                        active.0.unwrap_or(Entity::PLACEHOLDER),
                        crate::ops::OskOp::SaveState(osk.state()),
                    ));
                }
            }
            OskCmd::ToggleFormPicker => {
                osk.toggle_form_picker();
            }
            OskCmd::ScrollCandidates(delta) => {
                osk.scroll_candidates(*delta as isize, 9);
            }
        }
    }
}
