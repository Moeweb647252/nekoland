//! OSK touch state machine (08 §3, 07 §2.3). The keyboard does not go through
//! egui on touch; this system owns per-slot key/drag state.

use bevy_ecs::prelude::*;

use crate::{
    components::OutputMode,
    geometry::{Point, Rect},
    gesture::{TouchPhase, TouchSlot},
    ops::{Op, OskOp, PendingOps, TimerKey},
    osk::{Osk, OskKeyId, OskTouch, geometry, keyboard_rect},
};

use super::OwnedTouch;

fn screen(modes: &Query<&OutputMode>, output: Entity) -> Rect {
    modes
        .get(output)
        .map(|mode| {
            let size = mode.logical_size();
            Rect::new(0.0, 0.0, size.width, size.height)
        })
        .unwrap_or_else(|_| Rect::new(0.0, 0.0, 800.0, 600.0))
}

fn key_at(osk: &Osk, screen: Rect, point: Point) -> Option<OskKeyId> {
    geometry(screen, osk)
        .keys
        .iter()
        .find(|key| key.rect.contains(point))
        .map(|key| key.id)
}

fn is_backspace(osk: &Osk, key: Option<OskKeyId>) -> bool {
    key.and_then(|key| osk.action(key))
        .is_some_and(|action| matches!(action, crate::osk::OskKeyAction::Backspace))
}

fn arm_key_timers(
    osk: &Osk,
    key: OskKeyId,
    slot: TouchSlot,
    config: &crate::ShellConfig,
    ops: &mut PendingOps,
) {
    if !osk.alternates_for(key).is_empty() {
        ops.push(Op::ArmTimer(
            TimerKey::LongPress(slot.0 as u64),
            std::time::Duration::from_millis(osk.long_press_ms as u64),
        ));
    }
    if is_backspace(osk, Some(key)) {
        ops.push(Op::ArmTimer(
            TimerKey::KeyRepeat,
            std::time::Duration::from_millis(config.0.input.keyboard.repeat_delay as u64),
        ));
    }
}

pub fn begin_osk_touches(
    mut touches: MessageReader<OwnedTouch>,
    mut osk: ResMut<Osk>,
    modes: Query<&OutputMode>,
    config: Res<crate::ShellConfig>,
    mut ops: ResMut<PendingOps>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Down
            || !osk.visible
            || touch.owner != crate::shell::TouchOwner::Osk
        {
            continue;
        }
        let screen = screen(&modes, touch.output);
        if !keyboard_rect(screen, &osk).contains(touch.pos) {
            continue;
        }
        let visual = geometry(screen, &osk);
        let mut state = OskTouch {
            output: touch.output,
            start: touch.pos,
            last: touch.pos,
            started: touch.time,
            key: None,
            drag: false,
            form_button: false,
            form_picker: false,
            form_choice: None,
            candidate: false,
            valid: true,
        };
        if osk.form_picker_open {
            state.form_picker = true;
            state.form_choice = visual
                .form_options
                .iter()
                .find(|option| option.rect.contains(touch.pos))
                .map(|option| option.form);
        } else if visual.form_button.contains(touch.pos) {
            state.form_button = true;
        } else if visual.drag.contains(touch.pos) {
            state.drag = true;
            ops.push(Op::ArmTimer(
                TimerKey::LongPress(touch.slot.0 as u64),
                std::time::Duration::from_millis(osk.long_press_ms as u64),
            ));
        } else if visual.candidate.contains(touch.pos) {
            state.candidate = true;
        } else if let Some(key) = visual
            .keys
            .iter()
            .find(|key| key.rect.contains(touch.pos))
            .map(|key| key.id)
        {
            state.key = Some(key);
            osk.set_pressed(Some(key));
            arm_key_timers(&osk, key, touch.slot, &config, &mut ops);
        }
        osk.touches.insert(touch.slot.0, state);
    }
}

pub fn update_osk_touches(
    mut touches: MessageReader<OwnedTouch>,
    mut osk: ResMut<Osk>,
    modes: Query<&OutputMode>,
    config: Res<crate::ShellConfig>,
    mut ops: ResMut<PendingOps>,
) {
    for touch in touches.read() {
        if touch.phase != TouchPhase::Motion {
            continue;
        }
        let Some(mut state) = osk.touches.remove(&touch.slot.0) else {
            continue;
        };
        if !state.valid {
            osk.touches.insert(touch.slot.0, state);
            continue;
        }
        let screen = screen(&modes, touch.output);
        let visual = geometry(screen, &osk);
        if state.drag {
            let position = visual.keyboard.loc();
            osk.position = Some(Point::new(
                position.x + (touch.pos.x - state.last.x),
                position.y + (touch.pos.y - state.last.y),
            ));
        } else if state.key.is_some() {
            if let Some(popup) = osk.alternate.clone() {
                let candidate = visual.candidate;
                if touch.pos.y >= candidate.y
                    && touch.pos.y <= candidate.y + candidate.height
                    && !popup.options.is_empty()
                {
                    let index = (((touch.pos.x - candidate.x) / candidate.width.max(1.0))
                        * popup.options.len() as f64)
                        .floor()
                        .clamp(0.0, (popup.options.len() - 1) as f64)
                        as usize;
                    osk.set_alternate_selected(index);
                }
            } else if touch.pos.y - state.start.y > visual.keyboard.height * 0.3 {
                osk.visible = false;
                osk.reason = None;
                osk.set_pressed(None);
                state.valid = false;
                ops.push(Op::DisarmTimer(TimerKey::LongPress(touch.slot.0 as u64)));
                ops.push(Op::DisarmTimer(TimerKey::KeyRepeat));
            } else {
                let next = key_at(&osk, screen, touch.pos);
                if next != state.key {
                    ops.push(Op::DisarmTimer(TimerKey::KeyRepeat));
                    state.key = next;
                    osk.set_pressed(next);
                    if let Some(key) = next {
                        arm_key_timers(&osk, key, touch.slot, &config, &mut ops);
                    }
                }
            }
        }
        state.last = touch.pos;
        osk.touches.insert(touch.slot.0, state);
    }
}

pub fn end_osk_touches(
    mut touches: MessageReader<OwnedTouch>,
    mut osk: ResMut<Osk>,
    modes: Query<&OutputMode>,
    mut ops: ResMut<PendingOps>,
) {
    for touch in touches.read() {
        if !matches!(touch.phase, TouchPhase::Up | TouchPhase::Cancel) {
            continue;
        }
        let Some(state) = osk.touches.remove(&touch.slot.0) else {
            continue;
        };
        ops.push(Op::DisarmTimer(TimerKey::LongPress(touch.slot.0 as u64)));
        if touch.phase == TouchPhase::Cancel {
            if state.key.is_some() && osk.pressed == state.key {
                osk.set_pressed(None);
            }
            osk.alternate = None;
            continue;
        }
        if !state.valid {
            continue;
        }
        let output = touch.output;
        if state.drag {
            ops.push(Op::Osk(output, OskOp::SaveState(osk.state())));
        } else if state.form_picker {
            if let Some(form) = state.form_choice {
                osk.set_form(form);
                ops.push(Op::Osk(output, OskOp::SaveState(osk.state())));
            }
            osk.close_form_picker();
        } else if state.form_button {
            osk.toggle_form_picker();
        } else if let Some(key) = state.key {
            let outcome = osk.release_key(key, touch.time);
            ops.push(Op::Osk(output, OskOp::Outcome(outcome)));
            ops.push(Op::DisarmTimer(TimerKey::KeyRepeat));
        } else if state.candidate {
            let screen = screen(&modes, touch.output);
            let candidate = geometry(screen, &osk).candidate;
            if candidate.width > 0.0 && !osk.candidates.is_empty() {
                let visible = osk.candidates.len().min(8);
                let index = (((touch.pos.x - candidate.x) / candidate.width.max(1.0))
                    * visible as f64)
                    .floor()
                    .clamp(0.0, (visible - 1) as f64) as usize;
                if osk.fcitx_available {
                    ops.push(Op::Dbus(crate::ops::DbusRequest::Fcitx(
                        crate::ops::FcitxOp::SelectCandidate(index as i32),
                    )));
                }
            }
        }
        if osk.pressed == state.key {
            osk.set_pressed(None);
        }
        osk.alternate = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ShellConfig, components::OutputMode, geometry::Size, shell_app};

    fn visible_osk_app() -> (bevy_app::App, Entity, Rect) {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        let output = app
            .world_mut()
            .spawn(OutputMode {
                size_px: Size::new(800.0, 480.0),
                refresh_mhz: 60_000,
                scale: crate::geometry::Scale120::default(),
                transform: nekoland_config::Transform::Normal,
            })
            .id();
        {
            let mut osk = app.world_mut().resource_mut::<Osk>();
            osk.visible = true;
            osk.apply_config(&ShellConfig::default().0);
        }
        let screen = Rect::new(0.0, 0.0, 800.0, 480.0);
        (app, output, screen)
    }

    fn key_center(visual: &crate::osk::OskGeometry, key: usize) -> Point {
        let rect = visual.keys[key].rect;
        Point::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
    }

    #[test]
    fn form_button_touch_toggles_the_picker() {
        let (mut app, output, screen) = visible_osk_app();
        let visual = {
            let osk = app.world().resource::<Osk>();
            geometry(screen, osk)
        };
        let point = Point::new(
            visual.form_button.x + visual.form_button.width * 0.5,
            visual.form_button.y + visual.form_button.height * 0.5,
        );
        for phase in [TouchPhase::Down, TouchPhase::Up] {
            app.world_mut().write_message(OwnedTouch {
                slot: TouchSlot(0),
                phase,
                pos: point,
                output,
                time: std::time::Duration::from_millis(10),
                owner: crate::TouchOwner::Osk,
            });
            app.update();
        }
        assert!(app.world().resource::<Osk>().form_picker_open);
    }

    #[test]
    fn three_osk_touches_are_independent() {
        let (mut app, output, screen) = visible_osk_app();
        let points = {
            let osk = app.world().resource::<Osk>();
            let visual = geometry(screen, osk);
            [
                key_center(&visual, 0),
                key_center(&visual, 1),
                key_center(&visual, 2),
            ]
        };
        for (slot, point) in points.into_iter().enumerate() {
            app.world_mut().write_message(OwnedTouch {
                slot: TouchSlot(slot as u32),
                phase: TouchPhase::Down,
                pos: point,
                output,
                time: std::time::Duration::from_millis(10),
                owner: crate::TouchOwner::Osk,
            });
            app.update();
        }
        assert_eq!(app.world().resource::<Osk>().touches.len(), 3);
    }

    #[test]
    fn a_touch_owned_by_something_else_does_not_press_an_osk_key() {
        let (mut app, output, screen) = visible_osk_app();
        let point = {
            let osk = app.world().resource::<Osk>();
            let visual = geometry(screen, osk);
            key_center(&visual, 0)
        };
        app.world_mut().write_message(OwnedTouch {
            slot: TouchSlot(0),
            phase: TouchPhase::Down,
            pos: point,
            output,
            time: std::time::Duration::from_millis(10),
            owner: crate::TouchOwner::Gesture,
        });
        app.update();
        assert!(app.world().resource::<Osk>().touches.is_empty());
    }

    #[test]
    fn key_outcome_carries_the_touch_output() {
        let (mut app, output, screen) = visible_osk_app();
        let point = {
            let osk = app.world().resource::<Osk>();
            let visual = geometry(screen, osk);
            key_center(&visual, 0)
        };
        for phase in [TouchPhase::Down, TouchPhase::Up] {
            app.world_mut().write_message(OwnedTouch {
                slot: TouchSlot(3),
                phase,
                pos: point,
                output,
                time: std::time::Duration::from_millis(10),
                owner: crate::TouchOwner::Osk,
            });
            app.update();
        }
        let ops = app.world_mut().resource_mut::<PendingOps>().take();
        assert!(
            ops.iter()
                .any(|op| matches!(op, Op::Osk(entity, _) if *entity == output))
        );
    }
}
