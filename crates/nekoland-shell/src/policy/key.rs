//! Input-stage handling for configured keyboard bindings (02 §4.1).

use bevy_ecs::prelude::*;
use nekoland_config::BindingAction;

use crate::{
    components::{OnOutput, OutputMode, OutputStage},
    focus::{FocusTarget, KeyboardFocus},
    geometry::Point,
    ops::Op,
    stage::Side,
    ui::InputKind,
};

use super::{InputCmd, KeyAction, StageCmd};

pub fn handle_key_actions(
    mut actions: MessageReader<KeyAction>,
    focus: Res<KeyboardFocus>,
    active: Res<crate::components::ActiveOutput>,
    windows: Query<&OnOutput>,
    modes: Query<&OutputMode>,
    stages: Query<&OutputStage>,
    mut stage_cmds: MessageWriter<StageCmd>,
    mut input_cmds: MessageWriter<InputCmd>,
    mut control: ResMut<crate::ControlCenter>,
    mut notification_panel: ResMut<crate::system::NotificationPanel>,
    mut menu: ResMut<crate::ui::TopBarMenu>,
    mut launchpad: ResMut<crate::apps::Launchpad>,
    mut window_list: ResMut<crate::components::WindowListState>,
    mut internal_focus: ResMut<crate::system::InternalFocus>,
    mut osk: ResMut<crate::osk::Osk>,
) {
    for KeyAction(action) in actions.read() {
        let focused = match focus.0 {
            FocusTarget::Window(window) => Some(window),
            _ => None,
        };
        let output = focused
            .and_then(|window| windows.get(window).ok().map(|on| on.0))
            .or(active.0)
            .unwrap_or(Entity::PLACEHOLDER);
        match action {
            BindingAction::Launchpad => {
                crate::policy::ui_input::toggle_launchpad(
                    InputKind::Keyboard,
                    &mut control,
                    &mut notification_panel,
                    &mut menu,
                    &mut launchpad,
                    &mut window_list,
                    &mut stage_cmds,
                    output,
                    &mut internal_focus,
                    &mut osk,
                );
            }
            BindingAction::WindowList => {
                let overview = stages
                    .get(output)
                    .is_ok_and(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview);
                if overview {
                    stage_cmds.write(StageCmd::ExitOverview { output });
                } else {
                    stage_cmds.write(StageCmd::ShowOverview { output });
                }
            }
            BindingAction::Close => {
                if let Some(window) = focused {
                    input_cmds.write(InputCmd::Op(Op::CloseWindow(window)));
                }
            }
            BindingAction::Maximize => {
                if let Some(window) = focused {
                    stage_cmds.write(StageCmd::Maximize { output, window });
                }
            }
            BindingAction::Restore => {
                if let Some(window) = focused {
                    stage_cmds.write(StageCmd::Restore { output, window });
                }
            }
            BindingAction::SnapLeft | BindingAction::SnapRight => {
                if let Some(window) = focused {
                    stage_cmds.write(StageCmd::Snap {
                        output,
                        window,
                        side: if matches!(action, BindingAction::SnapLeft) {
                            Side::First
                        } else {
                            Side::Second
                        },
                    });
                }
            }
            BindingAction::Center => {
                if let Some(window) = focused {
                    stage_cmds.write(StageCmd::CenterWindow { output, window });
                }
            }
            BindingAction::PanLeft
            | BindingAction::PanRight
            | BindingAction::PanUp
            | BindingAction::PanDown => {
                let Some(size) = modes.get(output).ok().map(|mode| mode.logical_size()) else {
                    continue;
                };
                let delta = match action {
                    BindingAction::PanLeft => Point::new(size.width, 0.0),
                    BindingAction::PanRight => Point::new(-size.width, 0.0),
                    BindingAction::PanUp => Point::new(0.0, size.height),
                    BindingAction::PanDown => Point::new(0.0, -size.height),
                    _ => Point::ZERO,
                };
                stage_cmds.write(StageCmd::PanCanvas { output, delta });
            }
            BindingAction::Switcher => {}
        }
    }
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
            .write_message(KeyAction(BindingAction::Maximize));
        app.update();
        let stage = app
            .world()
            .get::<crate::components::OutputStage>(output)
            .unwrap();
        assert_eq!(stage.0.mode, StageMode::Single(window));
    }
}
