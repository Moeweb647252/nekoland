use bevy_ecs::prelude::*;

use crate::{
    components::{OnOutput, OutputStage, ParentWindow, Stacking, TargetStates, Unmapped, Window},
    stage::{Side, StageMode},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusTarget {
    Window(Entity),
    Internal,
    #[default]
    None,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyboardFocus(pub FocusTarget);

type FocusWindow<'a> = (
    Entity,
    &'a Stacking,
    Option<&'a OnOutput>,
    Option<&'a ParentWindow>,
    Option<&'a TargetStates>,
);

pub fn update_focus(
    stages: Query<(Entity, &OutputStage)>,
    windows: Query<FocusWindow, (With<Window>, Without<Unmapped>)>,
    active: Res<crate::components::ActiveOutput>,
    menu: Res<crate::ui::TopBarMenu>,
    panel: Res<crate::ControlCenter>,
    notification: Res<crate::system::NotificationPanel>,
    launchpad: Res<crate::apps::Launchpad>,
    power_menu: Res<crate::ui::PowerMenu>,
    window_list: Res<crate::components::WindowListState>,
    switcher: Res<crate::switcher::Switcher>,
    internal_focus: Res<crate::system::InternalFocus>,
    mut focus: ResMut<KeyboardFocus>,
) {
    let active = active.0;
    let stage = active.and_then(|output| stages.get(output).ok());
    let topmost = windows
        .iter()
        .filter(|(_, _, on, parent, states)| {
            on.is_some_and(|on| Some(on.0) == active)
                && parent.is_none()
                && states.is_none_or(|states| !states.suspended)
        })
        .max_by_key(|(entity, stacking, ..)| (stacking.0, *entity))
        .map(|(entity, ..)| entity);
    let focused = match stage.map(|(_, stage)| &stage.0.mode) {
        Some(StageMode::Canvas) => topmost,
        Some(StageMode::Single(window)) => Some(*window),
        Some(StageMode::Split {
            first,
            second,
            focused,
            ..
        }) => Some(match focused {
            Side::First => *first,
            Side::Second => *second,
        }),
        _ => None,
    };
    let focused = focused.map(|parent| {
        windows
            .iter()
            .filter(|(_, _, _, child_parent, _)| {
                child_parent.is_some_and(|value| value.0 == parent)
            })
            .map(|(entity, ..)| entity)
            .last()
            .unwrap_or(parent)
    });
    let window_list_open = window_list.progress > 0.0
        || stages
            .iter()
            .any(|(_, stage)| stage.0.mode.kind() == crate::stage::StageKind::Overview);
    let internal = internal_focus.0.filter(|entity| windows.contains(*entity));
    let next = if menu.open.is_some()
        || panel.open
        || panel.progress > 0.0
        || notification.open
        || notification.progress > 0.0
        || launchpad.open
        || launchpad.progress > 0.0
        || window_list_open
        || (switcher.visible && active == switcher.output)
        || power_menu.open
        || internal.is_some()
    {
        FocusTarget::Internal
    } else {
        match focused {
            Some(window) if windows.contains(window) => FocusTarget::Window(window),
            _ => FocusTarget::None,
        }
    };
    focus.set_if_neq(KeyboardFocus(next));
}

pub fn suspend_background(
    lock: Res<crate::system::SessionLock>,
    power: Res<crate::system::Power>,
    windows: Query<Entity, (With<Window>, Without<Unmapped>)>,
    mut states: Query<&mut TargetStates, With<Window>>,
) {
    let locked = lock.state != crate::system::LockState::Unlocked;
    let screen_off = matches!(
        power.state,
        crate::system::PowerState::Off | crate::system::PowerState::Suspending
    );
    if !locked && !screen_off {
        return;
    }
    for window in &windows {
        let Some(mut window_states) = states.get_mut(window).ok() else {
            continue;
        };
        window_states.set_if_neq(TargetStates {
            suspended: true,
            ..*window_states
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{OnOutput, OutputStage, TargetStates, Window},
        stage::Stage,
    };

    fn spawn_output(world: &mut World) -> Entity {
        world
            .spawn((
                crate::components::OutputInfo {
                    name: "test".to_owned(),
                    make: String::new(),
                    model: String::new(),
                    size_mm: (0, 0),
                    internal: true,
                },
                OutputStage(Stage::new()),
            ))
            .id()
    }

    #[test]
    fn single_window_gets_focus() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        let output = spawn_output(world);
        world.insert_resource(crate::components::ActiveOutput(Some(output)));
        let window = world
            .spawn((
                Window,
                Stacking::default(),
                OnOutput(output),
                TargetStates::default(),
            ))
            .id();
        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(window)
        );
    }

    #[test]
    fn window_list_and_visible_switcher_take_internal_focus() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        let output = spawn_output(world);
        world.insert_resource(crate::components::ActiveOutput(Some(output)));
        let window = world
            .spawn((
                Window,
                Stacking::default(),
                OnOutput(output),
                TargetStates::default(),
            ))
            .id();
        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);

        world.insert_resource(crate::components::WindowListState {
            progress: 0.0,
            opened_by: crate::ui::InputKind::Touch,
        });
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(window)
        );

        let world = app.world_mut();
        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .show_overview();
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Internal
        );

        let world = app.world_mut();
        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .return_from_overview();
        let mut switcher = crate::switcher::Switcher::default();
        switcher.step(
            crate::switcher::SwitcherModifier::Alt,
            false,
            2,
            crate::ui::InputKind::Keyboard,
            output,
        );
        assert!(switcher.show());
        world.insert_resource(switcher);
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Internal
        );
    }

    #[test]
    fn focus_uses_the_active_output_only() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let (first, first_window, _second, second_window) = {
            let world = app.world_mut();
            let first = spawn_output(world);
            let second = spawn_output(world);
            let first_window = world
                .spawn((
                    Window,
                    Stacking(10),
                    TargetStates::default(),
                    OnOutput(first),
                ))
                .id();
            let second_window = world
                .spawn((
                    Window,
                    Stacking(1),
                    TargetStates::default(),
                    OnOutput(second),
                ))
                .id();
            world
                .get_mut::<OutputStage>(first)
                .unwrap()
                .0
                .activate_single(first_window);
            world
                .get_mut::<OutputStage>(second)
                .unwrap()
                .0
                .activate_single(second_window);
            world.insert_resource(crate::components::ActiveOutput(Some(second)));
            (first, first_window, second, second_window)
        };
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(second_window)
        );

        app.world_mut()
            .insert_resource(crate::components::ActiveOutput(Some(first)));
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(first_window)
        );
    }
}
