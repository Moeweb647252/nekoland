//! Decoration negotiation (03 §2.4, U0-28).

use bevy_ecs::prelude::*;

use crate::components::{Decoration, WantsDecoration};

/// The client request alone (`DecorationPolicy::Auto`), used before any
/// `[window]` policy is frozen on the entity.
pub fn decoration_for(wants: WantsDecoration) -> Decoration {
    match wants {
        WantsDecoration::NoObject | WantsDecoration::Client => Decoration::Client,
        WantsDecoration::NoPreference | WantsDecoration::Server => Decoration::Server,
    }
}

pub fn derive_decorations(
    mut commands: Commands,
    config: Res<crate::ShellConfig>,
    windows: Query<
        (
            Entity,
            &WantsDecoration,
            Option<&Decoration>,
            Option<&crate::components::AppInfo>,
            Option<&crate::components::ParentWindow>,
        ),
        Or<(
            Changed<WantsDecoration>,
            Changed<crate::components::AppInfo>,
        )>,
    >,
) {
    for (entity, wants, current, info, parent) in &windows {
        let decoration = if parent.is_some() {
            decoration_for(*wants)
        } else {
            let policy = info.map_or_else(
                || crate::policy::base_policy(&config.0).decoration,
                |info| {
                    crate::policy::resolve_window_policy(&config.0, &info.app_id, &info.title)
                        .decoration
                },
            );
            crate::policy::decoration_for_policy(*wants, policy)
        };
        if current.copied() != Some(decoration) {
            commands.entity(entity).insert(decoration);
        }
    }
}

/// 10 §2: `[window]`/`[[window_rule]]` decoration changes apply to existing
/// windows too, so a config reload must rerun `derive_decorations`.
pub fn decoration_inputs_changed(
    windows: Query<
        Entity,
        Or<(
            Changed<WantsDecoration>,
            Changed<crate::components::AppInfo>,
        )>,
    >,
    config: Res<crate::ShellConfig>,
) -> bool {
    !windows.is_empty() || config.is_changed()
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
