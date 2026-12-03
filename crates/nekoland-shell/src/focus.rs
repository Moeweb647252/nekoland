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

pub fn update_focus(world: &mut World) {
    let modes: Vec<(Entity, StageMode)> = world
        .query::<(Entity, &OutputStage)>()
        .iter(world)
        .map(|(entity, stage)| (entity, stage.0.mode.clone()))
        .collect();
    let topmost = world
        .query_filtered::<(Entity, &Stacking), (
            With<Window>,
            Without<ParentWindow>,
            Without<Unmapped>,
        )>()
        .iter(world)
        .filter(|(entity, _)| {
            world
                .get::<TargetStates>(*entity)
                .is_some_and(|states| !states.suspended)
        })
        .max_by_key(|(entity, stacking)| (stacking.0, *entity))
        .map(|(entity, _)| entity);
    let focused = modes.into_iter().find_map(|(_, mode)| match mode {
        StageMode::Canvas => topmost,
        StageMode::Single(window) => Some(window),
        StageMode::Split {
            first,
            second,
            focused,
            ..
        } => Some(match focused {
            Side::First => first,
            Side::Second => second,
        }),
        _ => None,
    });
    let focused = focused.and_then(|parent| {
        let children: Vec<Entity> = world
            .query_filtered::<Entity, (With<Window>, With<ParentWindow>, Without<Unmapped>)>()
            .iter(world)
            .filter(|child| {
                world
                    .get::<ParentWindow>(*child)
                    .is_some_and(|value| value.0 == parent)
            })
            .collect();
        children.last().copied().or(Some(parent))
    });
    let menu_open = world
        .get_resource::<crate::ui::TopBarMenu>()
        .is_some_and(|menu| menu.open.is_some());
    let panel_open = world
        .get_resource::<crate::ControlCenter>()
        .is_some_and(|panel| panel.open || panel.progress > 0.0);
    let notification_open = world
        .get_resource::<crate::system::NotificationPanel>()
        .is_some_and(|panel| panel.open || panel.progress > 0.0);
    let launchpad_open = world
        .get_resource::<crate::apps::Launchpad>()
        .is_some_and(|launchpad| launchpad.open || launchpad.progress > 0.0);
    let power_menu_open = world
        .get_resource::<crate::ui::PowerMenu>()
        .is_some_and(|menu| menu.open);
    let window_list_open = world
        .get_resource::<crate::components::WindowListState>()
        .is_some_and(|list| {
            list.progress > 0.0
                || world.try_query::<&OutputStage>().is_some_and(|mut stages| {
                    stages
                        .iter(world)
                        .any(|stage| stage.0.mode.kind() == crate::stage::StageKind::Overview)
                })
        });
    let switcher_open = world
        .get_resource::<crate::switcher::Switcher>()
        .is_some_and(|switcher| switcher.visible);
    let internal = world
        .get_resource::<crate::system::InternalFocus>()
        .and_then(|focus| focus.0)
        .filter(|entity| world.get_entity(*entity).is_ok());
    let next = if menu_open
        || panel_open
        || notification_open
        || launchpad_open
        || window_list_open
        || switcher_open
        || power_menu_open
        || internal.is_some()
    {
        FocusTarget::Internal
    } else {
        match focused {
            Some(window) if world.get::<TargetStates>(window).is_some() => {
                FocusTarget::Window(window)
            }
            _ => FocusTarget::None,
        }
    };
    let resource = world
        .get_resource_mut::<KeyboardFocus>()
        .map(|mut value| std::mem::replace(&mut value.0, next))
        .unwrap_or(FocusTarget::None);
    if resource != next {
        world.insert_resource(KeyboardFocus(next));
    }
}

pub fn focused_window(world: &mut World) -> Option<Entity> {
    match world
        .get_resource::<KeyboardFocus>()
        .copied()
        .unwrap_or_default()
        .0
    {
        FocusTarget::Window(entity) => Some(entity),
        _ => None,
    }
}

pub fn suspend_background(world: &mut World) {
    let locked = world
        .get_resource::<crate::system::SessionLock>()
        .is_some_and(|lock| lock.state != crate::system::LockState::Unlocked);
    let screen_off = world
        .get_resource::<crate::system::Power>()
        .is_some_and(|power| {
            matches!(
                power.state,
                crate::system::PowerState::Off | crate::system::PowerState::Suspending
            )
        });
    let mut foreground: Vec<Entity> = world
        .query_filtered::<Entity, (With<Window>, Without<ParentWindow>, Without<Unmapped>)>()
        .iter(world)
        .collect();
    if locked || screen_off {
        foreground.clear();
    }
    let children: Vec<(Entity, Entity)> = world
        .query_filtered::<(Entity, &ParentWindow), (With<Window>, Without<Unmapped>)>()
        .iter(world)
        .map(|(entity, parent)| (entity, parent.0))
        .collect();
    for (child, parent) in children {
        if foreground.contains(&parent) && !foreground.contains(&child) {
            foreground.push(child);
        }
    }
    let windows: Vec<(Entity, bool)> = world
        .query_filtered::<Entity, With<OutputStage>>()
        .iter(world)
        .map(|entity| (entity, true))
        .collect();
    let _ = windows;
    let mut all_windows: Vec<Entity> = world
        .query_filtered::<Entity, (
            With<crate::components::Window>,
            Without<crate::components::Unmapped>,
        )>()
        .iter(world)
        .collect();
    for window in all_windows.drain(..) {
        let Some(mut states) = world.get_mut::<TargetStates>(window) else {
            continue;
        };
        let foreground = foreground.contains(&window);
        let wanted = !foreground;
        if states.suspended != wanted {
            states.suspended = wanted;
        }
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
        let mut world = World::new();
        let output = world.spawn(OutputStage(Stage::new())).id();
        let window = world
            .spawn((Window, TargetStates::default(), OnOutput(output)))
            .id();
        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .activate_single(window);
        update_focus(&mut world);
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(window)
        );
    }

    #[test]
    fn window_list_and_visible_switcher_take_internal_focus() {
        let mut world = World::new();
        let output = world.spawn(OutputStage(Stage::new())).id();
        let window = world
            .spawn((Window, TargetStates::default(), OnOutput(output)))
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
        update_focus(&mut world);
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Window(window)
        );

        world
            .get_mut::<OutputStage>(output)
            .unwrap()
            .0
            .show_overview();
        update_focus(&mut world);
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Internal
        );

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
        update_focus(&mut world);
        assert_eq!(
            world.get_resource::<KeyboardFocus>().unwrap().0,
            FocusTarget::Internal
        );
    }
}
