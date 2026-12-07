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
    Option<&'a crate::components::Modal>,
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
        .filter(|(_, _, on, parent, states, _)| {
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
    let focused = focused
        .map(|parent| child_focus(&windows, active, &parent).unwrap_or(parent))
        .filter(|window| {
            windows
                .get(*window)
                .is_ok_and(|(_, _, _, _, states, _)| states.is_none_or(|states| !states.suspended))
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

fn child_focus(
    windows: &Query<FocusWindow, (With<Window>, Without<Unmapped>)>,
    active: Option<Entity>,
    root: &Entity,
) -> Option<Entity> {
    let modal = windows
        .iter()
        .filter(|(entity, _, on, _, states, modal)| {
            *entity != *root
                && on.is_some_and(|on| Some(on.0) == active)
                && states.is_none_or(|states| !states.suspended)
                && modal.is_some()
        })
        .filter(|(entity, ..)| descendant_of(windows, *entity, *root))
        .max_by_key(|(entity, stacking, ..)| (stacking.0, *entity))
        .map(|(entity, ..)| entity);
    modal.or_else(|| {
        windows
            .iter()
            .filter(|(entity, _, on, parent, states, _)| {
                *entity != *root
                    && on.is_some_and(|on| Some(on.0) == active)
                    && parent.is_some_and(|parent| parent.0 == *root)
                    && states.is_none_or(|states| !states.suspended)
            })
            .max_by_key(|(entity, stacking, ..)| (stacking.0, *entity))
            .map(|(entity, ..)| entity)
    })
}

fn descendant_of(
    windows: &Query<FocusWindow, (With<Window>, Without<Unmapped>)>,
    entity: Entity,
    root: Entity,
) -> bool {
    let mut current = entity;
    let limit = windows.iter().count();
    for _ in 0..limit {
        let Ok((_, _, _, parent, _, _)) = windows.get(current) else {
            return false;
        };
        let Some(parent) = parent else {
            return false;
        };
        if parent.0 == root {
            return true;
        }
        if parent.0 == current {
            return false;
        }
        current = parent.0;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{OnOutput, OutputStage, TargetStates, Window},
        stage::Stage,
    };
    use bevy_ecs::system::RunSystemOnce;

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

    #[test]
    fn child_focus_prefers_a_modal_dialog_and_its_own_stacking() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let (root, old_modal, new_non_modal, other_output_modal) = {
            let world = app.world_mut();
            let output = spawn_output(world);
            let other = spawn_output(world);
            world.insert_resource(crate::components::ActiveOutput(Some(output)));
            let root = world
                .spawn((
                    Window,
                    Stacking(1),
                    OnOutput(output),
                    TargetStates::default(),
                ))
                .id();
            let old_modal = world
                .spawn((
                    Window,
                    Stacking(5),
                    OnOutput(output),
                    ParentWindow(root),
                    crate::components::Modal,
                    TargetStates::default(),
                ))
                .id();
            let new_non_modal = world
                .spawn((
                    Window,
                    Stacking(6),
                    OnOutput(output),
                    ParentWindow(root),
                    TargetStates::default(),
                ))
                .id();
            let other_output_modal = world
                .spawn((
                    Window,
                    Stacking(8),
                    OnOutput(other),
                    ParentWindow(root),
                    crate::components::Modal,
                    TargetStates::default(),
                ))
                .id();
            world
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0
                .focus_floating(root);
            (root, old_modal, new_non_modal, other_output_modal)
        };
        app.update();
        let world = app.world();
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(old_modal),
            "the visible modal dialog must beat newer non-modal or hidden children"
        );

        let world = app.world_mut();
        world.get_mut::<Stacking>(old_modal).unwrap().0 = 9;
        world.get_mut::<Stacking>(new_non_modal).unwrap().0 = 10;
        app.update();
        assert_eq!(
            app.world().get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(old_modal),
            "modal focus must not switch to a non-modal child with higher stacking"
        );

        let world = app.world_mut();
        world
            .entity_mut(old_modal)
            .remove::<crate::components::Modal>();
        world
            .entity_mut(new_non_modal)
            .insert(crate::components::Modal);
        app.update();
        assert_eq!(
            app.world().get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(new_non_modal),
            "after the old modal closes, the new modal child takes focus"
        );
        let _ = (root, other_output_modal);
    }

    #[test]
    fn suspended_modal_children_do_not_take_focus() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let (output, root, suspended_modal, visible_child) = {
            let world = app.world_mut();
            let output = spawn_output(world);
            world.insert_resource(crate::components::ActiveOutput(Some(output)));
            let root = world
                .spawn((
                    Window,
                    Stacking(1),
                    OnOutput(output),
                    TargetStates::default(),
                ))
                .id();
            let suspended_modal = world
                .spawn((
                    Window,
                    Stacking(9),
                    OnOutput(output),
                    ParentWindow(root),
                    crate::components::Modal,
                    TargetStates {
                        suspended: true,
                        ..TargetStates::default()
                    },
                ))
                .id();
            let visible_child = world
                .spawn((
                    Window,
                    Stacking(2),
                    OnOutput(output),
                    ParentWindow(root),
                    TargetStates::default(),
                ))
                .id();
            world
                .get_mut::<OutputStage>(output)
                .unwrap()
                .0
                .activate_single(root);
            (output, root, suspended_modal, visible_child)
        };
        let world = app.world_mut();
        world.run_system_once(update_focus).unwrap();
        assert_eq!(
            app.world().get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(visible_child),
            "a suspended modal must not take or hold focus"
        );
        let _ = (output, root, suspended_modal);
    }
}
