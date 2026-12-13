//! Input-stage handling for configured keyboard bindings (02 §4.1).

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use nekoland_config::{BindingAction, BuiltinBinding};

use crate::{
    components::{OnOutput, OutputMode, OutputStage},
    focus::{FocusTarget, KeyboardFocus},
    geometry::Point,
    ops::{Op, SpawnRequest},
    stage::Side,
    ui::InputKind,
};

use super::{InputCmd, KeyAction, OskCmd, StageCmd, SystemCmd, VirtualPadCmd};

#[derive(SystemParam)]
pub struct KeyWriters<'w> {
    stage: MessageWriter<'w, StageCmd>,
    input: MessageWriter<'w, InputCmd>,
    system: MessageWriter<'w, SystemCmd>,
    osk: MessageWriter<'w, OskCmd>,
    virtual_pad: MessageWriter<'w, VirtualPadCmd>,
}

#[derive(SystemParam)]
pub struct KeyUiState<'w> {
    focus: Res<'w, KeyboardFocus>,
    active: Res<'w, crate::components::ActiveOutput>,
    status: Res<'w, crate::system::SystemStatus>,
    config: Res<'w, crate::ShellConfig>,
    rotation: ResMut<'w, crate::components::Rotation>,
    devices: ResMut<'w, crate::components::InputDevices>,
    control: ResMut<'w, crate::ControlCenter>,
    notification_panel: ResMut<'w, crate::system::NotificationPanel>,
    menu: ResMut<'w, crate::ui::TopBarMenu>,
    launchpad: ResMut<'w, crate::apps::Launchpad>,
    window_list: ResMut<'w, crate::components::WindowListState>,
    internal_focus: ResMut<'w, crate::system::InternalFocus>,
    osk: ResMut<'w, crate::osk::Osk>,
    ops: ResMut<'w, crate::ops::PendingOps>,
}

pub fn handle_key_actions(
    mut actions: MessageReader<KeyAction>,
    ui: KeyUiState,
    writers: KeyWriters,
    windows: Query<&OnOutput>,
    modes: Query<&OutputMode>,
    stages: Query<&OutputStage>,
    outputs: Query<(Entity, &crate::components::OutputInfo)>,
) {
    let KeyUiState {
        focus,
        active,
        status,
        config,
        mut rotation,
        mut devices,
        mut control,
        mut notification_panel,
        mut menu,
        mut launchpad,
        mut window_list,
        mut internal_focus,
        mut osk,
        mut ops,
    } = ui;
    let KeyWriters {
        stage: mut stage_cmds,
        input: mut input_cmds,
        system: mut system_cmds,
        osk: mut osk_cmds,
        virtual_pad: mut virtual_pad_cmds,
    } = writers;
    for KeyAction(action) in actions.read() {
        let focused = focused_window(&focus);
        let output = focused
            .and_then(|window| windows.get(window).ok().map(|on| on.0))
            .or(active.0)
            .unwrap_or(Entity::PLACEHOLDER);
        let BindingAction::Builtin(action) = action else {
            if let BindingAction::Spawn(argv) = action {
                // 05 §5: `spawn` goes through the same activation path as
                // Launchpad app launches, with an xdg-activation token.
                ops.push(Op::Spawn(SpawnRequest::Command {
                    argv: argv.clone(),
                    activation_token: None,
                    request_activation: true,
                }));
            }
            continue;
        };
        dispatch_binding(
            action,
            focused,
            output,
            &windows,
            &modes,
            &stages,
            &outputs,
            &mut BindingTargets {
                status: &status,
                config: &config,
                rotation: &mut rotation,
                devices: &mut devices,
                control: &mut control,
                notification_panel: &mut notification_panel,
                menu: &mut menu,
                launchpad: &mut launchpad,
                window_list: &mut window_list,
                internal_focus: &mut internal_focus,
                osk: &mut osk,
                ops: &mut ops,
                stage_cmds: &mut stage_cmds,
                input_cmds: &mut input_cmds,
                system_cmds: &mut system_cmds,
                osk_cmds: &mut osk_cmds,
                virtual_pad_cmds: &mut virtual_pad_cmds,
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
struct BindingTargets<'a, 'w> {
    status: &'a crate::system::SystemStatus,
    config: &'a crate::ShellConfig,
    rotation: &'a mut crate::components::Rotation,
    devices: &'a mut crate::components::InputDevices,
    control: &'a mut ResMut<'w, crate::ControlCenter>,
    notification_panel: &'a mut ResMut<'w, crate::system::NotificationPanel>,
    menu: &'a mut crate::ui::TopBarMenu,
    launchpad: &'a mut crate::apps::Launchpad,
    window_list: &'a mut crate::components::WindowListState,
    internal_focus: &'a mut crate::system::InternalFocus,
    osk: &'a mut crate::osk::Osk,
    ops: &'a mut crate::ops::PendingOps,
    stage_cmds: &'a mut MessageWriter<'w, StageCmd>,
    input_cmds: &'a mut MessageWriter<'w, InputCmd>,
    system_cmds: &'a mut MessageWriter<'w, SystemCmd>,
    osk_cmds: &'a mut MessageWriter<'w, OskCmd>,
    virtual_pad_cmds: &'a mut MessageWriter<'w, VirtualPadCmd>,
}

#[allow(clippy::too_many_arguments)]
fn dispatch_binding(
    action: &BuiltinBinding,
    focused: Option<Entity>,
    output: Entity,
    _windows: &Query<&OnOutput>,
    modes: &Query<&OutputMode>,
    stages: &Query<&OutputStage>,
    outputs: &Query<(Entity, &crate::components::OutputInfo)>,
    t: &mut BindingTargets<'_, '_>,
) {
    match action {
        BuiltinBinding::Launchpad => toggle_launchpad(
            InputKind::Keyboard,
            t.control,
            t.notification_panel,
            t.menu,
            t.launchpad,
            t.window_list,
            t.stage_cmds,
            output,
            t.internal_focus,
            t.osk,
        ),
        BuiltinBinding::WindowList => {
            let overview = stages
                .get(output)
                .is_ok_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview);
            if overview {
                t.stage_cmds.write(StageCmd::ExitOverview { output });
            } else {
                t.stage_cmds.write(StageCmd::ShowOverview { output });
            }
        }
        BuiltinBinding::Close => {
            if let Some(window) = focused {
                t.input_cmds.write(InputCmd::Op(Op::CloseWindow(window)));
            }
        }
        BuiltinBinding::Maximize
        | BuiltinBinding::Restore
        | BuiltinBinding::Fullscreen
        | BuiltinBinding::SnapLeft
        | BuiltinBinding::SnapRight
        | BuiltinBinding::Center => dispatch_window_binding(action, focused, output, t),
        BuiltinBinding::PanLeft
        | BuiltinBinding::PanRight
        | BuiltinBinding::PanUp
        | BuiltinBinding::PanDown => {
            let Some(size) = modes.get(output).ok().map(|mode| mode.logical_size()) else {
                return;
            };
            let delta = match action {
                BuiltinBinding::PanLeft => Point::new(size.width, 0.0),
                BuiltinBinding::PanRight => Point::new(-size.width, 0.0),
                BuiltinBinding::PanUp => Point::new(0.0, size.height),
                BuiltinBinding::PanDown => Point::new(0.0, -size.height),
                _ => Point::ZERO,
            };
            t.stage_cmds.write(StageCmd::PanCanvas { output, delta });
        }
        BuiltinBinding::Switcher => {}
        BuiltinBinding::Lock
        | BuiltinBinding::ToggleOsk
        | BuiltinBinding::ToggleVirtualPad
        | BuiltinBinding::ToggleTouchMode
        | BuiltinBinding::ToggleRotationLock
        | BuiltinBinding::ControlCenter
        | BuiltinBinding::NotificationCenter => dispatch_toggle_binding(action, t),
        BuiltinBinding::MoveToNextOutput => {
            if let Some(window) = focused
                && let Some(next) = next_enabled_output(outputs, output)
            {
                t.stage_cmds.write(StageCmd::MoveToOutput {
                    window,
                    output: next,
                });
            }
        }
        BuiltinBinding::VolumeUp
        | BuiltinBinding::VolumeDown
        | BuiltinBinding::Mute
        | BuiltinBinding::BrightnessUp
        | BuiltinBinding::BrightnessDown => dispatch_media_binding(action, t),
    }
}

fn dispatch_media_binding(action: &BuiltinBinding, t: &mut BindingTargets<'_, '_>) {
    // Hardware media keys already write `SystemCmd` in `ingest_volume_keys`;
    // the bindings take the same path so the OSD and debounce behave
    // identically (09 §3).
    match action {
        BuiltinBinding::VolumeUp => {
            t.system_cmds.write(SystemCmd::SetVolume(
                (t.status.volume.percent + t.config.0.power.volume_step).clamp(0.0, 1.0) as f32,
            ));
        }
        BuiltinBinding::VolumeDown => {
            t.system_cmds.write(SystemCmd::SetVolume(
                (t.status.volume.percent - t.config.0.power.volume_step).clamp(0.0, 1.0) as f32,
            ));
        }
        BuiltinBinding::Mute => {
            t.system_cmds.write(SystemCmd::ToggleMute);
        }
        BuiltinBinding::BrightnessUp | BuiltinBinding::BrightnessDown => {
            let up = matches!(action, BuiltinBinding::BrightnessUp);
            let delta = if up {
                t.config.0.power.brightness_step
            } else {
                -t.config.0.power.brightness_step
            };
            t.system_cmds.write(SystemCmd::SetBacklight(
                (t.status.backlight.percent + delta).clamp(0.0, 1.0) as f32,
            ));
        }
        _ => {}
    }
}

fn dispatch_window_binding(
    action: &BuiltinBinding,
    focused: Option<Entity>,
    output: Entity,
    t: &mut BindingTargets<'_, '_>,
) {
    let Some(window) = focused else {
        return;
    };
    match action {
        BuiltinBinding::Maximize => {
            t.stage_cmds.write(StageCmd::Maximize { output, window });
        }
        BuiltinBinding::Restore => {
            t.stage_cmds.write(StageCmd::Restore { output, window });
        }
        BuiltinBinding::Fullscreen => {
            t.stage_cmds
                .write(StageCmd::ToggleFullscreen { output, window });
        }
        BuiltinBinding::SnapLeft | BuiltinBinding::SnapRight => {
            t.stage_cmds.write(StageCmd::Snap {
                output,
                window,
                side: if matches!(action, BuiltinBinding::SnapLeft) {
                    Side::First
                } else {
                    Side::Second
                },
            });
        }
        BuiltinBinding::Center => {
            t.stage_cmds
                .write(StageCmd::CenterWindow { output, window });
        }
        _ => {}
    }
}

fn dispatch_toggle_binding(action: &BuiltinBinding, t: &mut BindingTargets<'_, '_>) {
    match action {
        BuiltinBinding::Lock => {
            t.system_cmds.write(SystemCmd::Lock);
        }
        BuiltinBinding::ToggleOsk => {
            t.osk_cmds.write(OskCmd::Toggle);
        }
        BuiltinBinding::ToggleVirtualPad => {
            t.virtual_pad_cmds.write(VirtualPadCmd::Toggle);
        }
        BuiltinBinding::ToggleTouchMode => {
            t.devices.touch_mode = match t.devices.touch_mode {
                crate::components::TouchMode::Mixed => crate::components::TouchMode::Touchpad,
                crate::components::TouchMode::Touchpad => crate::components::TouchMode::Mixed,
            };
        }
        BuiltinBinding::ToggleRotationLock => {
            let locked = !t.rotation.locked;
            t.rotation.locked = locked;
            let prompt = if locked {
                "已锁定旋转"
            } else {
                "已解锁旋转"
            };
            t.ops.push(Op::SystemPrompt(prompt.to_owned()));
        }
        BuiltinBinding::ControlCenter => {
            crate::policy::ui_input::toggle_control_center(
                InputKind::Keyboard,
                t.control,
                t.notification_panel,
                t.menu,
                t.internal_focus,
                t.osk,
                t.ops,
            );
        }
        BuiltinBinding::NotificationCenter => {
            crate::policy::ui_input::toggle_notification_center(
                InputKind::Keyboard,
                t.control,
                t.notification_panel,
                t.menu,
            );
        }
        _ => {}
    }
}

/// Next enabled output in name order, wrapping around (05 §5).
fn next_enabled_output(
    outputs: &Query<'_, '_, (Entity, &crate::components::OutputInfo)>,
    current: Entity,
) -> Option<Entity> {
    let mut enabled: Vec<(String, Entity)> = outputs
        .iter()
        .filter(|(_, info)| info.enabled)
        .map(|(entity, info)| (info.name.clone(), entity))
        .collect();
    enabled.sort_by(|a, b| a.0.cmp(&b.0));
    if enabled.len() < 2 {
        return None;
    }
    let index = enabled.iter().position(|(_, entity)| *entity == current);
    let next = match index {
        Some(index) => (index + 1) % enabled.len(),
        None => 0,
    };
    enabled.get(next).map(|(_, entity)| *entity)
}

fn focused_window(focus: &KeyboardFocus) -> Option<Entity> {
    match focus.0 {
        FocusTarget::Window(window) => Some(window),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn toggle_launchpad(
    kind: InputKind,
    control: &mut crate::ControlCenter,
    notification_panel: &mut crate::system::NotificationPanel,
    menu: &mut crate::ui::TopBarMenu,
    launchpad: &mut crate::apps::Launchpad,
    window_list: &mut crate::components::WindowListState,
    stage_cmds: &mut MessageWriter<StageCmd>,
    output: Entity,
    internal_focus: &mut crate::system::InternalFocus,
    osk: &mut crate::osk::Osk,
) {
    crate::policy::ui_input::toggle_launchpad(
        kind,
        control,
        notification_panel,
        menu,
        launchpad,
        window_list,
        stage_cmds,
        output,
        internal_focus,
        osk,
    );
}

pub fn handle_key_presses(
    mut presses: MessageReader<super::KeyPress>,
    mut switcher: ResMut<crate::switcher::Switcher>,
    active: Res<crate::components::ActiveOutput>,
    mut ops: ResMut<crate::ops::PendingOps>,
    stages: Query<(Entity, &OutputStage)>,
    windows: Query<&OnOutput>,
    focus: Res<KeyboardFocus>,
    mut input: ResMut<super::SystemInput>,
    mut stage_cmds: MessageWriter<StageCmd>,
) {
    const KEY_TAB: u32 = 0xff09;
    const KEY_ESCAPE: u32 = 0xff1b;
    const KEY_ALT_L: u32 = 0xffe9;
    const KEY_ALT_R: u32 = 0xffea;
    const KEY_SUPER_L: u32 = 0xffeb;
    const KEY_SUPER_R: u32 = 0xffec;
    for press in presses.read() {
        let modifier = if press.alt {
            Some(crate::switcher::SwitcherModifier::Alt)
        } else if press.logo {
            Some(crate::switcher::SwitcherModifier::Super)
        } else {
            None
        };
        if press.keysym == KEY_TAB {
            if press.pressed
                && let Some(modifier) = modifier.or(switcher.modifier)
            {
                let output = match focus.0 {
                    FocusTarget::Window(window) => windows.get(window).ok().map(|on| on.0),
                    _ => None,
                }
                .or(active.0)
                .unwrap_or(Entity::PLACEHOLDER);
                let count = stages
                    .get(output)
                    .ok()
                    .map(|(_, stage)| stage.0.switcher_candidate_count())
                    .unwrap_or(0);
                switcher.step(
                    modifier,
                    press.shift,
                    count,
                    crate::ui::InputKind::Keyboard,
                    output,
                );
                if modifier == crate::switcher::SwitcherModifier::Super {
                    input.super_used = true;
                }
                ops.push(crate::ops::Op::ArmTimer(
                    crate::ops::TimerKey::SwitcherShow,
                    crate::switcher::Switcher::quick_press_delay(),
                ));
            }
            continue;
        }
        if press.keysym == KEY_ESCAPE && press.pressed {
            if switcher.cancel() {
                ops.push(crate::ops::Op::DisarmTimer(
                    crate::ops::TimerKey::SwitcherShow,
                ));
            }
            continue;
        }
        if (press.keysym == KEY_ALT_L || press.keysym == KEY_ALT_R)
            && !press.pressed
            && let Some((output, index)) = switcher.release(crate::switcher::SwitcherModifier::Alt)
        {
            ops.push(crate::ops::Op::DisarmTimer(
                crate::ops::TimerKey::SwitcherShow,
            ));
            if stages.get(output).is_ok() {
                stage_cmds.write(StageCmd::SelectRecent { output, index });
            }
        }
        if (press.keysym == KEY_SUPER_L || press.keysym == KEY_SUPER_R)
            && !press.pressed
            && let Some((output, index)) =
                switcher.release(crate::switcher::SwitcherModifier::Super)
        {
            ops.push(crate::ops::Op::DisarmTimer(
                crate::ops::TimerKey::SwitcherShow,
            ));
            if stages.get(output).is_ok() {
                stage_cmds.write(StageCmd::SelectRecent { output, index });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::Stacking,
        focus::KeyboardFocus,
        stage::{RecentItem, Stage, StageMode},
    };

    #[test]
    fn maximize_binding_changes_the_stage() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let output = app
            .world_mut()
            .spawn(crate::components::OutputStage(Stage::new()))
            .id();
        let window = app.world_mut().spawn((OnOutput(output), Stacking(0))).id();
        app.world_mut()
            .get_mut::<crate::components::OutputStage>(output)
            .unwrap()
            .0
            .recents
            .push(RecentItem::Single(window));
        app.world_mut().resource_mut::<KeyboardFocus>().0 = FocusTarget::Window(window);
        app.world_mut()
            .write_message(KeyAction(BuiltinBinding::Maximize.into()));
        app.update();
        let stage = app
            .world()
            .get::<crate::components::OutputStage>(output)
            .unwrap();
        assert_eq!(stage.0.mode, StageMode::Single(window));
    }
}
