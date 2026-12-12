//! ActiveOutput tracking: explicit action inputs choose the current output
//! (05 §1). Hover motion and keyboard input do not change it.

use bevy_ecs::prelude::*;

use crate::{
    components::{ActiveOutput, OnOutput, OutputInfo, OutputStage},
    gesture::TouchPhase,
};

use super::{OwnedPointer, OwnedTouch, SwipeMsg};

pub fn track_active_output(
    mut pointers: MessageReader<OwnedPointer>,
    mut touches: MessageReader<OwnedTouch>,
    mut swipes: MessageReader<SwipeMsg>,
    outputs: Query<(Entity, &OutputStage, Option<&OutputInfo>)>,
    focuses: Query<&OnOutput>,
    focus: Res<crate::focus::KeyboardFocus>,
    mut active: ResMut<ActiveOutput>,
) {
    let focused_output = match focus.0 {
        crate::focus::FocusTarget::Window(window) => focuses.get(window).ok().map(|on| on.0),
        _ => None,
    };

    let mut candidate = None;
    for touch in touches.read() {
        if matches!(touch.phase, TouchPhase::Down) {
            candidate = Some(touch.output);
        }
    }
    for pointer in pointers.read() {
        match pointer {
            OwnedPointer::Button {
                output, pressed, ..
            } if *pressed => candidate = Some(*output),
            OwnedPointer::Axis { output, .. } => candidate = Some(*output),
            _ => {}
        }
    }
    for swipe in swipes.read() {
        if let SwipeMsg::Begin { output, .. } = swipe {
            candidate = Some(*output);
        }
    }
    let exists = |entity: Entity| outputs.get(entity).is_ok();
    let fallback = || {
        outputs
            .iter()
            .find(|(_, _, info)| info.is_some_and(|info| info.internal))
            .or_else(|| outputs.iter().next())
            .map(|(entity, ..)| entity)
    };
    let next = match candidate.filter(|entity| exists(*entity)) {
        Some(output) => Some(output),
        None => match active.0.filter(|entity| exists(*entity)) {
            Some(output) => Some(output),
            None => focused_output
                .filter(|entity| exists(*entity))
                .or_else(fallback),
        },
    };
    active.set_if_neq(ActiveOutput(next));
}

pub fn active_output_inputs_changed(
    pointers: Res<Messages<OwnedPointer>>,
    touches: Res<Messages<OwnedTouch>>,
    swipes: Res<Messages<SwipeMsg>>,
    focus: Res<crate::focus::KeyboardFocus>,
    outputs: Query<
        Entity,
        Or<(
            Added<OutputStage>,
            Changed<OutputStage>,
            Added<OutputInfo>,
            Changed<OutputInfo>,
        )>,
    >,
    mut removed: RemovedComponents<OutputStage>,
) -> bool {
    !pointers.is_empty()
        || !touches.is_empty()
        || !swipes.is_empty()
        || focus.is_changed()
        || !outputs.is_empty()
        || removed.read().next().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{OutputMode, OutputPosition};
    use crate::geometry::{Point, Scale120, Size};
    use crate::policy::PointerAt;

    fn spawn_output(world: &mut World, name: &str, internal: bool) -> Entity {
        world
            .spawn((
                OutputInfo {
                    name: name.to_owned(),
                    make: String::new(),
                    model: String::new(),
                    size_mm: (0, 0),
                    internal,
                    enabled: true,
                },
                OutputMode {
                    size_px: Size::new(800.0, 600.0),
                    refresh_mhz: 60_000,
                    scale: Scale120::default(),
                    transform: nekoland_config::Transform::Normal,
                },
                OutputPosition(Point::ZERO),
                OutputStage(crate::stage::Stage::new()),
            ))
            .id()
    }

    #[test]
    fn down_button_and_swipe_begin_update_but_hover_and_keyboard_do_not() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let (first, second) = {
            let world = app.world_mut();
            let first = spawn_output(world, "first", false);
            let second = spawn_output(world, "second", true);
            world.insert_resource(ActiveOutput(Some(first)));
            world.write_message(PointerAt {
                output: second,
                pos: Point::new(10.0, 10.0),
            });
            world.write_message(OwnedPointer::Move {
                output: second,
                pos: Point::new(10.0, 10.0),
            });
            (first, second)
        };
        app.update();
        let world = app.world();
        assert_eq!(
            world.resource::<ActiveOutput>().0,
            Some(first),
            "hover must not steal the active output"
        );

        let world = app.world_mut();
        world.write_message(OwnedPointer::Button {
            output: second,
            pos: Point::new(10.0, 10.0),
            button: crate::ui::PointerButton::Primary,
            pressed: true,
        });
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ActiveOutput>().0, Some(second));

        let world = app.world_mut();
        world.write_message(OwnedTouch {
            slot: crate::gesture::TouchSlot(1),
            phase: TouchPhase::Down,
            pos: Point::new(20.0, 20.0),
            output: first,
            time: std::time::Duration::ZERO,
            owner: crate::TouchOwner::Stage,
        });
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ActiveOutput>().0, Some(first));

        let world = app.world_mut();
        world.write_message(SwipeMsg::Begin {
            output: second,
            fingers: 3,
        });
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ActiveOutput>().0, Some(second));
    }

    #[test]
    fn removed_output_falls_back_to_internal_then_first() {
        let mut app = crate::shell_app();
        app.finish();
        app.cleanup();
        let (external, internal) = {
            let world = app.world_mut();
            let external = spawn_output(world, "external", false);
            let internal = spawn_output(world, "internal", true);
            world.insert_resource(ActiveOutput(Some(external)));
            (external, internal)
        };

        app.world_mut().despawn(external);
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ActiveOutput>().0, Some(internal));

        app.world_mut().despawn(internal);
        app.update();
        let world = app.world();
        assert_eq!(world.resource::<ActiveOutput>().0, None);
    }
}
