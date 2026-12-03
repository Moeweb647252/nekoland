use bevy_ecs::prelude::*;

use crate::{
    components::{OutputStage, ParentWindow, Stacking, TargetStates, Unmapped, Window},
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

pub fn update_focus(
    stages: Query<&OutputStage>,
    windows: Query<
        (
            Entity,
            &Stacking,
            Option<&ParentWindow>,
            Option<&TargetStates>,
        ),
        (With<Window>, Without<Unmapped>),
    >,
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
    let topmost = windows
        .iter()
        .filter(|(_, _, parent, states)| {
            parent.is_none() && states.is_none_or(|states| !states.suspended)
        })
        .max_by_key(|(entity, stacking, ..)| (stacking.0, *entity))
        .map(|(entity, ..)| entity);
    let focused = stages.iter().find_map(|stage| match &stage.0.mode {
        StageMode::Canvas => topmost,
        StageMode::Single(window) => Some(*window),
        StageMode::Split {
            first,
            second,
            focused,
            ..
        } => Some(match focused {
            Side::First => *first,
            Side::Second => *second,
        }),
        _ => None,
    });
    let focused = focused.map(|parent| {
        windows
            .iter()
            .filter(|(_, _, child_parent, _)| child_parent.is_some_and(|value| value.0 == parent))
            .map(|(entity, ..)| entity)
            .last()
            .unwrap_or(parent)
    });
    let window_list_open = window_list.progress > 0.0
        || stages
            .iter()
            .any(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview);
    let internal = internal_focus.0.filter(|entity| windows.contains(*entity));
    let next = if menu.open.is_some()
        || panel.open
        || panel.progress > 0.0
        || notification.open
        || notification.progress > 0.0
        || launchpad.open
        || launchpad.progress > 0.0
        || window_list_open
        || switcher.visible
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

    #[test]
    fn single_window_gets_focus() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        let output = world.spawn(OutputStage(Stage::new())).id();
        let window = world
            .spawn((
                Window,
                Stacking::default(),
                TargetStates::default(),
                OnOutput(output),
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
        let output = world.spawn(OutputStage(Stage::new())).id();
        let window = world
            .spawn((
                Window,
                Stacking::default(),
                TargetStates::default(),
                OnOutput(output),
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
}
