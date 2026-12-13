//! Window policy from `[window]` and `[[window_rule]]` (06 §2).
//!
//! Rules are resolved against the current configuration whenever a window
//! first configures or the configuration reloads; config reloads never move or
//! resize an already mapped window (10 §2). The mode itself is applied on the
//! first `Mapped`, including windows that only learn their `app_id`/`title`
//! after the initial configure.

use bevy_ecs::prelude::*;

pub use nekoland_config::{DecorationPolicy, WindowMode, WindowRule, WindowRuleMode};

use crate::components::{AppInfo, Decoration, ParentWindow, WantsDecoration};

/// The effective policy for one application window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedWindowPolicy<'a> {
    pub mode: WindowRuleMode,
    pub size: Option<[f64; 2]>,
    pub output: Option<&'a str>,
    pub decoration: DecorationPolicy,
    pub corner_radius: u32,
}

impl ResolvedWindowPolicy<'_> {
    /// A maximized or fullscreen mode enters `Single` when the window maps.
    pub fn wants_single(self) -> bool {
        !matches!(self.mode, WindowRuleMode::Floating)
    }

    pub fn fullscreen(self) -> bool {
        matches!(self.mode, WindowRuleMode::Fullscreen)
    }
}

/// `[window]` alone; child dialogs never take `[[window_rule]]` actions.
pub fn base_policy(config: &nekoland_config::Config) -> ResolvedWindowPolicy<'_> {
    ResolvedWindowPolicy {
        mode: match config.window.default_mode {
            WindowMode::Floating => WindowRuleMode::Floating,
            WindowMode::Maximized => WindowRuleMode::Maximized,
        },
        size: None,
        output: None,
        decoration: config.window.decoration,
        corner_radius: config.window.corner_radius,
    }
}

/// Resolves `[window]` plus every matching rule, in declaration order
/// (06 §2). A rule matches when its `app_id` and `title` patterns (if both
/// are set) match; `*` and `?` are the only wildcards.
pub fn resolve_window_policy<'a>(
    config: &'a nekoland_config::Config,
    app_id: &str,
    title: &str,
) -> ResolvedWindowPolicy<'a> {
    let mut policy = base_policy(config);
    for rule in &config.window_rule {
        if !rule_matches(rule, app_id, title) {
            continue;
        }
        if let Some(mode) = rule.mode {
            policy.mode = mode;
        }
        if let Some(size) = rule.size {
            policy.size = Some(size);
        }
        if let Some(output) = &rule.output {
            policy.output = Some(output.as_str());
        }
        if let Some(decoration) = rule.decoration {
            policy.decoration = decoration;
        }
        if let Some(radius) = rule.corner_radius {
            policy.corner_radius = radius;
        }
    }
    policy
}

fn rule_matches(rule: &WindowRule, app_id: &str, title: &str) -> bool {
    let app_id_matches = rule
        .app_id
        .as_deref()
        .is_none_or(|pattern| nekoland_config::glob_match(pattern, app_id));
    let title_matches = rule
        .title
        .as_deref()
        .is_none_or(|pattern| nekoland_config::glob_match(pattern, title));
    app_id_matches && title_matches
}

/// Resolves the policy for an existing window entity, honoring the child
/// dialog exemption (06 §2).
pub fn resolve_window_policy_for<'a>(
    world: &World,
    entity: Entity,
    config: &'a nekoland_config::Config,
) -> ResolvedWindowPolicy<'a> {
    if world.get::<ParentWindow>(entity).is_some() {
        return base_policy(config);
    }
    let Some(info) = world.get::<AppInfo>(entity) else {
        return base_policy(config);
    };
    if info.app_id.is_empty() && info.title.is_empty() {
        return base_policy(config);
    }
    resolve_window_policy(config, &info.app_id, &info.title)
}

/// 03 §2.4: the configured policy combined with the client's request.
pub fn decoration_for_policy(wants: WantsDecoration, policy: DecorationPolicy) -> Decoration {
    match policy {
        DecorationPolicy::Auto => crate::policy::decoration_for(wants),
        // The protocol says a client without a decoration object draws its
        // own decoration, whatever we prefer.
        DecorationPolicy::Server => match wants {
            WantsDecoration::NoObject => Decoration::Client,
            _ => Decoration::Server,
        },
        DecorationPolicy::Client => Decoration::Client,
    }
}

/// The decoration the shell currently wants for this window (03 §2.4).
pub fn effective_decoration(world: &World, entity: Entity) -> Decoration {
    let wants = world
        .get::<WantsDecoration>(entity)
        .copied()
        .unwrap_or_default();
    match world.get_resource::<crate::ShellConfig>() {
        Some(config) => {
            let policy = resolve_window_policy_for(world, entity, &config.0).decoration;
            decoration_for_policy(wants, policy)
        }
        None => crate::policy::decoration_for(wants),
    }
}

/// Live corner radius for rendering a window (07 §3.4). Config reloads
/// re-resolve it; fullscreen always rounds to 0.
pub fn window_corner_radius(world: &World, entity: Entity) -> u32 {
    let fullscreen = world
        .get::<crate::components::TargetStates>(entity)
        .is_some_and(|states| states.fullscreen);
    if fullscreen {
        return 0;
    }
    match world.get_resource::<crate::ShellConfig>() {
        Some(config) => resolve_window_policy_for(world, entity, &config.0)
            .corner_radius
            .min(32),
        None => 10,
    }
}

/// The rule's target output, when it names an output that exists and is
/// enabled; otherwise the window keeps its current output (06 §2).
///
/// `internal` is a config alias, not a connector name: the tty output is
/// usually called `DSI-1`/`eDP-1`, so match by `OutputInfo.internal` when the
/// rule asks for `internal` (10 §1).
pub fn rule_output(
    world: &World,
    entity: Entity,
    config: &nekoland_config::Config,
) -> Option<Entity> {
    let name = resolve_window_policy_for(world, entity, config).output?;
    world
        .try_query::<(Entity, &crate::components::OutputInfo)>()
        .and_then(|mut query| {
            query
                .iter(world)
                .find(|(_, info)| {
                    info.enabled && (info.name == name || (name == "internal" && info.internal))
                })
                .map(|(entity, _)| entity)
        })
}

/// Marker: the window still owes its `[window]`/`[[window_rule]]` mode the
/// first time it maps. Inserted by `initial_configure`, consumed once by
/// `StageCmd::AdoptWindowMode`, so hiding and re-showing a window never
/// re-maximizes it (06 §2).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowModePending;

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_config::Config;

    fn config_with_rules(rules: Vec<WindowRule>) -> Config {
        Config {
            window_rule: rules,
            ..Config::default()
        }
    }

    #[test]
    fn default_policy_matches_the_config_defaults() {
        let config = Config::default();
        let policy = resolve_window_policy(&config, "any", "title");
        assert_eq!(policy.mode, WindowRuleMode::Floating);
        assert_eq!(policy.decoration, DecorationPolicy::Auto);
        assert_eq!(policy.corner_radius, 10);
        assert!(policy.size.is_none() && policy.output.is_none());
    }

    #[test]
    fn default_mode_from_config_is_respected() {
        let config = Config {
            window: nekoland_config::WindowConfig {
                default_mode: WindowMode::Maximized,
                ..nekoland_config::WindowConfig::default()
            },
            ..Config::default()
        };
        let policy = resolve_window_policy(&config, "any", "title");
        assert_eq!(policy.mode, WindowRuleMode::Maximized);
        assert!(policy.wants_single());
        assert!(!resolve_window_policy(&Config::default(), "a", "b").wants_single());
    }

    #[test]
    fn rules_overlay_in_declaration_order() {
        let config = config_with_rules(vec![
            WindowRule {
                app_id: Some("org.*".to_owned()),
                size: Some([800.0, 600.0]),
                corner_radius: Some(20),
                ..WindowRule::default()
            },
            WindowRule {
                app_id: Some("org.file*".to_owned()),
                mode: Some(WindowRuleMode::Fullscreen),
                decoration: Some(DecorationPolicy::Client),
                ..WindowRule::default()
            },
        ]);
        let policy = resolve_window_policy(&config, "org.filemanager", "Files");
        assert_eq!(policy.mode, WindowRuleMode::Fullscreen);
        assert!(policy.fullscreen());
        assert_eq!(policy.size, Some([800.0, 600.0]));
        assert_eq!(policy.corner_radius, 20);
        assert_eq!(policy.decoration, DecorationPolicy::Client);
    }

    #[test]
    fn app_id_and_title_must_both_match_when_both_are_set() {
        let config = config_with_rules(vec![WindowRule {
            app_id: Some("org.files".to_owned()),
            title: Some("*Untitled*".to_owned()),
            corner_radius: Some(0),
            ..WindowRule::default()
        }]);
        assert_eq!(
            resolve_window_policy(&config, "org.files", "Untitled 1").corner_radius,
            0
        );
        assert_eq!(
            resolve_window_policy(&config, "org.files", "Home").corner_radius,
            10
        );
        assert_eq!(
            resolve_window_policy(&config, "org.other", "Untitled 1").corner_radius,
            10
        );
    }

    #[test]
    fn rule_output_targets_a_named_output() {
        let config = config_with_rules(vec![WindowRule {
            app_id: Some("game*".to_owned()),
            output: Some("HDMI-A-1".to_owned()),
            ..WindowRule::default()
        }]);
        assert_eq!(
            resolve_window_policy(&config, "game-demo", "").output,
            Some("HDMI-A-1")
        );
        assert_eq!(resolve_window_policy(&config, "editor", "").output, None);
    }

    #[test]
    fn decoration_truth_table_matches_spec_03_2_4() {
        use DecorationPolicy::*;
        for policy in [Auto, Server, Client] {
            assert_eq!(
                decoration_for_policy(WantsDecoration::NoObject, policy),
                Decoration::Client,
                "NoObject is always client-drawn ({policy:?})"
            );
        }
        assert_eq!(
            decoration_for_policy(WantsDecoration::NoPreference, Auto),
            Decoration::Server
        );
        assert_eq!(
            decoration_for_policy(WantsDecoration::NoPreference, Server),
            Decoration::Server
        );
        assert_eq!(
            decoration_for_policy(WantsDecoration::NoPreference, Client),
            Decoration::Client
        );
        for wants in [
            WantsDecoration::NoPreference,
            WantsDecoration::Client,
            WantsDecoration::Server,
        ] {
            assert_eq!(
                decoration_for_policy(wants, Auto),
                crate::policy::decoration_for(wants)
            );
            assert_eq!(
                decoration_for_policy(wants, Server),
                Decoration::Server,
                "{wants:?}"
            );
            assert_eq!(
                decoration_for_policy(wants, Client),
                Decoration::Client,
                "{wants:?}"
            );
        }
    }

    #[test]
    fn fullscreen_forces_a_zero_radius() {
        let mut world = World::new();
        world.insert_resource(crate::ShellConfig(Config::default()));
        let entity = world
            .spawn((
                crate::components::Window,
                AppInfo {
                    app_id: "org.example".to_owned(),
                    title: "Example".to_owned(),
                    icon: None,
                },
                WantsDecoration::default(),
                crate::components::TargetStates::default(),
            ))
            .id();
        let mut config = Config::default();
        config.window_rule.push(WindowRule {
            app_id: Some("org.example".to_owned()),
            corner_radius: Some(20),
            ..WindowRule::default()
        });
        world.insert_resource(crate::ShellConfig(config));
        assert_eq!(window_corner_radius(&world, entity), 20);
        world
            .entity_mut(entity)
            .insert(crate::components::TargetStates {
                fullscreen: true,
                ..crate::components::TargetStates::default()
            });
        assert_eq!(window_corner_radius(&world, entity), 0);
    }

    #[test]
    fn child_dialogs_only_see_the_global_policy() {
        let mut world = World::new();
        let mut config = Config::default();
        config.window_rule.push(WindowRule {
            app_id: Some("org.example".to_owned()),
            corner_radius: Some(0),
            mode: Some(WindowRuleMode::Maximized),
            ..WindowRule::default()
        });
        let parent = world
            .spawn((
                crate::components::Window,
                AppInfo {
                    app_id: "org.example".to_owned(),
                    title: String::new(),
                    icon: None,
                },
            ))
            .id();
        let child = world
            .spawn((
                crate::components::Window,
                AppInfo {
                    app_id: "org.example".to_owned(),
                    title: "Dialog".to_owned(),
                    icon: None,
                },
                ParentWindow(parent),
            ))
            .id();
        assert_eq!(
            resolve_window_policy_for(&world, parent, &config).corner_radius,
            0
        );
        assert_eq!(
            resolve_window_policy_for(&world, child, &config).corner_radius,
            10
        );
        assert_eq!(
            resolve_window_policy_for(&world, child, &config).mode,
            WindowRuleMode::Floating
        );
    }

    #[test]
    fn internal_output_rules_follow_the_physical_panel_name() {
        // On the tablet the internal panel is `DSI-1`, so `output = "internal"`
        // must match by the `internal` flag, not by literal name (10 §1).
        use crate::geometry::{Scale120, Size};
        let mut world = World::new();
        let mut config = Config::default();
        config.window_rule.push(WindowRule {
            app_id: Some("org.example".to_owned()),
            output: Some("internal".to_owned()),
            ..WindowRule::default()
        });
        let spawn_output = |world: &mut World, name: &str, internal: bool| {
            world
                .spawn((
                    crate::components::OutputInfo {
                        name: name.to_owned(),
                        make: String::new(),
                        model: String::new(),
                        size_mm: (0, 0),
                        internal,
                        enabled: true,
                    },
                    crate::components::OutputMode {
                        size_px: Size::new(1280.0, 800.0),
                        refresh_mhz: 60_000,
                        scale: Scale120::ONE,
                        transform: nekoland_config::Transform::Normal,
                    },
                ))
                .id()
        };
        let external = spawn_output(&mut world, "HDMI-A-1", false);
        let panel = spawn_output(&mut world, "DSI-1", true);
        world.insert_resource(crate::ShellConfig(config.clone()));
        let window = world
            .spawn((
                crate::components::Window,
                AppInfo {
                    app_id: "org.example".to_owned(),
                    title: String::new(),
                    icon: None,
                },
            ))
            .id();
        assert_eq!(rule_output(&world, window, &config), Some(panel));
        assert_ne!(rule_output(&world, window, &config), Some(external));
    }
}
