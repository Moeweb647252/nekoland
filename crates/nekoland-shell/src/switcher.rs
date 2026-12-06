//! Window switcher policy (05 §5, 07 §11).

use std::time::Duration;

use bevy_ecs::prelude::*;

use crate::ui::{InputKind, SurfaceKind, UiAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwitcherModifier {
    Alt,
    Super,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherMsg {
    Step {
        modifier: SwitcherModifier,
        backwards: bool,
    },
    Release {
        modifier: SwitcherModifier,
    },
    Cancel,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Switcher {
    pub active: bool,
    pub visible: bool,
    pub modifier: Option<SwitcherModifier>,
    pub selected: usize,
    pub opened_by: InputKind,
    pub output: Option<Entity>,
}

impl Switcher {
    pub fn step(
        &mut self,
        modifier: SwitcherModifier,
        backwards: bool,
        item_count: usize,
        opened_by: InputKind,
        output: Entity,
    ) -> bool {
        if item_count == 0 {
            self.reset();
            return false;
        }
        if !self.active {
            self.active = true;
            self.visible = false;
            self.modifier = Some(modifier);
            self.opened_by = opened_by;
            self.output = Some(output);
            self.selected = if backwards {
                item_count - 1
            } else {
                1.min(item_count - 1)
            };
            true
        } else {
            if self.modifier != Some(modifier) {
                self.modifier = Some(modifier);
            }
            if backwards {
                self.selected = (self.selected + item_count - 1) % item_count;
            } else {
                self.selected = (self.selected + 1) % item_count;
            }
            true
        }
    }

    pub fn show(&mut self) -> bool {
        if !self.active || self.visible {
            return false;
        }
        self.visible = true;
        true
    }

    pub fn release(&mut self, modifier: SwitcherModifier) -> Option<(Entity, usize)> {
        if !self.active || self.modifier != Some(modifier) {
            return None;
        }
        let selected = self.selected;
        let output = self.output?;
        self.reset();
        Some((output, selected))
    }

    pub fn cancel(&mut self) -> bool {
        let active = self.active;
        self.reset();
        active
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn quick_press_delay() -> Duration {
        Duration::from_millis(150)
    }
}

pub fn switcher_ui_action(action: &UiAction) -> Option<Entity> {
    match action {
        UiAction::SwitcherSelect(window) => Some(*window),
        _ => None,
    }
}

pub fn switcher_surface_kind() -> SurfaceKind {
    SurfaceKind::Switcher
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_tab_selects_previous_window_and_waits_to_show() {
        let mut switcher = Switcher::default();
        let output = Entity::from_bits(1);
        assert!(switcher.step(SwitcherModifier::Alt, false, 3, InputKind::Keyboard, output));
        assert!(switcher.active);
        assert!(!switcher.visible);
        assert_eq!(switcher.selected, 1);
        assert!(switcher.show());
        assert!(switcher.visible);
        assert_eq!(switcher.release(SwitcherModifier::Alt), Some((output, 1)));
        assert!(!switcher.active);
    }

    #[test]
    fn shift_tab_starts_at_the_oldest_recent_window() {
        let mut switcher = Switcher::default();
        let output = Entity::from_bits(1);
        switcher.step(
            SwitcherModifier::Super,
            true,
            3,
            InputKind::Keyboard,
            output,
        );
        assert_eq!(switcher.selected, 2);
        switcher.show();
        switcher.step(
            SwitcherModifier::Super,
            true,
            3,
            InputKind::Keyboard,
            output,
        );
        assert_eq!(switcher.selected, 1);
    }

    #[test]
    fn release_without_show_still_commits_quick_press() {
        let mut switcher = Switcher::default();
        let output = Entity::from_bits(1);
        switcher.step(SwitcherModifier::Alt, false, 2, InputKind::Keyboard, output);
        assert_eq!(switcher.release(SwitcherModifier::Alt), Some((output, 1)));
        assert_eq!(switcher.release(SwitcherModifier::Alt), None);
    }
}
