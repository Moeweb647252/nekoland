//! Decoration negotiation (03 §2.4, U0-28).

use bevy_ecs::prelude::*;

use crate::components::{Decoration, WantsDecoration};

pub fn decoration_for(wants: WantsDecoration) -> Decoration {
    match wants {
        WantsDecoration::NoObject | WantsDecoration::Client => Decoration::Client,
        WantsDecoration::NoPreference | WantsDecoration::Server => Decoration::Server,
    }
}

pub fn derive_decorations(
    mut commands: Commands,
    windows: Query<(Entity, &WantsDecoration, Option<&Decoration>), Changed<WantsDecoration>>,
) {
    for (entity, wants, current) in &windows {
        let decoration = decoration_for(*wants);
        if current.copied() != Some(decoration) {
            commands.entity(entity).insert(decoration);
        }
    }
}

pub fn decoration_inputs_changed(windows: Query<Entity, Changed<WantsDecoration>>) -> bool {
    !windows.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoration_table_matches_spec_03_2_4() {
        assert_eq!(
            decoration_for(WantsDecoration::NoObject),
            Decoration::Client
        );
        assert_eq!(
            decoration_for(WantsDecoration::NoPreference),
            Decoration::Server
        );
        assert_eq!(decoration_for(WantsDecoration::Client), Decoration::Client);
        assert_eq!(decoration_for(WantsDecoration::Server), Decoration::Server);
    }
}
