//! Read-only `ParentWindow` index shared by layout, focus and rendering.
//! The tree is rebuilt from components on demand; it is not a state cache.

use std::collections::{HashMap, HashSet};

use bevy_ecs::prelude::*;

use crate::components::{LayoutRect, OnOutput, ParentWindow, Stacking, Unmapped, Window};

#[derive(Debug, Default, Clone)]
pub(crate) struct WindowTree {
    children: HashMap<Entity, Vec<Entity>>,
    root_of: HashMap<Entity, Entity>,
}

impl WindowTree {
    pub(crate) fn build_from_params(
        windows: &Query<(
            Entity,
            &OnOutput,
            Option<&ParentWindow>,
            Option<&Stacking>,
            Option<&Unmapped>,
            Option<&LayoutRect>,
        )>,
        output: Entity,
    ) -> Self {
        let candidates: Vec<(Entity, Option<Entity>)> = windows
            .iter()
            .filter(|(_, on, _, _, unmapped, _)| on.0 == output && unmapped.is_none())
            .map(|(entity, _, parent, _, _, _)| (entity, parent.map(|parent| parent.0)))
            .collect();
        Self::from_candidates(candidates)
    }

    pub(crate) fn build(world: &World, output: Entity) -> Self {
        let Some(mut windows) =
            world.try_query::<(Entity, &OnOutput, Option<&ParentWindow>, Option<&Stacking>)>()
        else {
            return Self::default();
        };
        let candidates: Vec<(Entity, Option<Entity>)> = windows
            .iter(world)
            .filter(|(entity, on, _, _)| {
                on.0 == output
                    && world.get::<Window>(*entity).is_some()
                    && world.get::<Unmapped>(*entity).is_none()
                    && world.get::<LayoutRect>(*entity).is_some()
            })
            .map(|(entity, _, parent, _)| (entity, parent.map(|parent| parent.0)))
            .collect();
        Self::from_candidates(candidates)
    }

    fn from_candidates(candidates: Vec<(Entity, Option<Entity>)>) -> Self {
        let valid: HashSet<Entity> = candidates.iter().map(|(entity, _)| *entity).collect();
        let mut children: HashMap<Entity, Vec<Entity>> = HashMap::new();
        let mut parent_of = HashMap::new();
        for (entity, parent) in candidates {
            if let Some(parent) =
                parent.filter(|parent| valid.contains(parent) && *parent != entity)
            {
                children.entry(parent).or_default().push(entity);
                parent_of.insert(entity, parent);
            }
        }
        for entry in children.values_mut() {
            entry.sort_unstable();
        }
        let mut root_of = HashMap::new();
        for entity in valid {
            let mut root = entity;
            for _ in 0..parent_of.len() {
                let Some(parent) = parent_of.get(&root).copied() else {
                    break;
                };
                if parent == root {
                    break;
                }
                root = parent;
            }
            root_of.insert(entity, root);
        }
        Self { children, root_of }
    }

    pub(crate) fn children(&self, entity: Entity) -> &[Entity] {
        self.children.get(&entity).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn root_of(&self, entity: Entity) -> Entity {
        self.root_of.get(&entity).copied().unwrap_or(entity)
    }

    pub(crate) fn ordered(&self, roots: &[Entity]) -> Vec<Entity> {
        let mut ordered = Vec::new();
        let mut visited = HashSet::new();
        for root in roots {
            self.push_ordered(*root, &mut visited, &mut ordered);
        }
        ordered
    }

    pub(crate) fn descendants(&self, roots: &[Entity]) -> Vec<Entity> {
        let mut descendants = Vec::new();
        let mut visited = HashSet::new();
        for root in roots {
            self.push_descendants(*root, &mut visited, &mut descendants);
        }
        descendants
    }

    fn push_ordered(
        &self,
        entity: Entity,
        visited: &mut HashSet<Entity>,
        ordered: &mut Vec<Entity>,
    ) {
        if !visited.insert(entity) {
            return;
        }
        ordered.push(entity);
        for child in self.children(entity) {
            self.push_ordered(*child, visited, ordered);
        }
    }

    fn push_descendants(
        &self,
        entity: Entity,
        visited: &mut HashSet<Entity>,
        descendants: &mut Vec<Entity>,
    ) {
        for child in self.children(entity) {
            if visited.insert(*child) {
                descendants.push(*child);
                self.push_descendants(*child, visited, descendants);
            }
        }
    }
}
