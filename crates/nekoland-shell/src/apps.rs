//! Desktop application list and Launchpad state (07 §9).

use std::path::PathBuf;

use bevy_ecs::prelude::*;

use crate::ui::InputKind;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub exec: Vec<String>,
    pub icon: Option<String>,
    pub icon_path: Option<PathBuf>,
    pub desktop_path: Option<PathBuf>,
    pub keywords: Vec<String>,
    /// Lower-cased `name`, `id` and keywords, joined with `\n`. Produced by
    /// the loader scan so Launchpad search does no per-frame allocations
    /// (spec 13 R-PERF-11).
    pub search_haystack: String,
    pub hidden: bool,
}

impl AppEntry {
    /// Match against an already-trimmed, lower-cased query. Callers normalize
    /// once per frame instead of once per application and keyword.
    pub fn matches_query(&self, normalized_query: &str) -> bool {
        normalized_query.is_empty() || self.search_haystack.contains(normalized_query)
    }

    /// Rebuild `search_haystack` after a caller mutates name/id/keywords.
    pub fn refresh_search_haystack(&mut self) {
        self.search_haystack = self.id.to_lowercase();
        self.search_haystack.push('\n');
        self.search_haystack.push_str(&self.name.to_lowercase());
        for keyword in &self.keywords {
            self.search_haystack.push('\n');
            self.search_haystack.push_str(&keyword.to_lowercase());
        }
    }
}

#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub struct AppList {
    pub entries: Vec<AppEntry>,
    pub revision: u64,
    pub by_id: std::collections::HashMap<String, usize>,
    by_icon: std::collections::HashMap<String, usize>,
}

impl AppList {
    pub fn icon_path(&self, app_id: &str) -> Option<PathBuf> {
        self.by_id
            .get(app_id)
            .and_then(|index| self.entries.get(*index))
            .and_then(|entry| entry.icon_path.clone())
    }

    pub fn entry(&self, app_id: &str) -> Option<&AppEntry> {
        self.by_id
            .get(app_id)
            .and_then(|index| self.entries.get(*index))
    }

    pub fn replace(&mut self, entries: Vec<AppEntry>) {
        self.entries = entries;
        self.rebuild_indexes();
    }

    fn rebuild_indexes(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.by_id = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.id.clone(), index))
            .collect();
        self.by_icon = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| entry.icon.as_ref().map(|icon| (icon.clone(), index)))
            .collect();
    }

    /// Resolve an xdg-toplevel-icon icon name against entries already scanned
    /// on the loader thread. This avoids a synchronous icon-theme lookup from
    /// the render path.
    pub fn icon_path_for_name(&self, icon: &str) -> Option<PathBuf> {
        self.by_icon
            .get(icon)
            .and_then(|index| self.entries.get(*index))
            .and_then(|entry| entry.icon_path.clone())
    }
}

#[derive(Message, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppListMsg(pub Vec<AppEntry>);

#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub struct Launchpad {
    pub open: bool,
    pub progress: f64,
    pub motion: crate::animation::ProgressSpring,
    pub page: u32,
    pub query: String,
    pub opened_by: InputKind,
    pub context_app: Option<String>,
    pub search_focus: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchpadCmd {
    Toggle(InputKind),
    Close,
    SetQuery(String),
    SetPage(u32),
    NextPage,
    PreviousPage,
    OpenContext(String),
    CloseContext,
    ReorderApp { id: String, before: Option<String> },
    HideApp(String),
}

impl Launchpad {
    pub fn progress(&self) -> f64 {
        self.progress
    }

    pub fn set_progress(&mut self, progress: f64) {
        self.progress = progress.clamp(0.0, 1.0);
        self.motion.track(self.progress);
    }

    pub fn release_progress(&mut self, progress: f64) {
        self.progress = progress.clamp(0.0, 1.0);
        self.motion
            .release(self.progress, crate::animation::SpringConfig::default());
    }

    pub fn release_progress_with_velocity(&mut self, progress: f64, velocity: f64) {
        self.progress = progress.clamp(0.0, 1.0);
        self.motion.release_with_velocity(
            self.progress,
            crate::animation::SpringConfig::default(),
            velocity,
        );
    }

    pub fn visible_entries<'a>(&self, list: &'a AppList) -> impl Iterator<Item = &'a AppEntry> {
        list.entries.iter().filter(|entry| !entry.hidden)
    }

    pub fn filtered_entries<'a>(&self, list: &'a AppList) -> Vec<&'a AppEntry> {
        let query = self.query.trim().to_lowercase();
        self.visible_entries(list)
            .filter(|entry| entry.matches_query(&query))
            .collect()
    }

    pub fn move_app(&mut self, list: &mut AppList, id: &str, before: Option<&str>) -> bool {
        let Some(from) = list.entries.iter().position(|entry| entry.id == id) else {
            return false;
        };
        let entry = list.entries.remove(from);
        let to = before
            .and_then(|before| {
                list.entries
                    .iter()
                    .position(|entry| entry.id == before && entry.id != id)
            })
            .unwrap_or(list.entries.len());
        list.entries.insert(to, entry);
        list.rebuild_indexes();
        true
    }

    pub fn hide_app(&mut self, list: &mut AppList, id: &str) -> bool {
        let Some(entry) = list.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        if entry.hidden {
            return false;
        }
        entry.hidden = true;
        list.rebuild_indexes();
        self.context_app = None;
        true
    }

    pub fn close_context(&mut self) -> bool {
        self.context_app.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, keywords: &[&str]) -> AppEntry {
        let mut entry = AppEntry {
            id: id.to_owned(),
            name: name.to_owned(),
            exec: vec![id.to_owned()],
            keywords: keywords
                .iter()
                .map(|keyword| (*keyword).to_owned())
                .collect(),
            ..AppEntry::default()
        };
        entry.refresh_search_haystack();
        entry
    }

    #[test]
    fn search_matches_name_keywords_and_pinyin_initials() {
        let entry = entry("wechat", "微信", &["weixin", "wx"]);
        assert!(entry.matches_query("微信"));
        assert!(entry.matches_query("wx"));
        assert!(entry.matches_query("weixin"));
        assert!(entry.matches_query("wechat"));
        assert!(!entry.matches_query("mail"));
    }

    #[test]
    fn filtered_entries_lowercase_the_query_once() {
        let list = AppList {
            entries: vec![entry("wechat", "微信", &["weixin", "wx"])],
            ..AppList::default()
        };
        let launchpad = Launchpad {
            query: "  WECHAT ".to_owned(),
            ..Launchpad::default()
        };
        assert_eq!(launchpad.filtered_entries(&list).len(), 1);
    }

    #[test]
    fn reorder_moves_app_before_target_and_keeps_other_entries() {
        let mut list = AppList {
            entries: vec![
                entry("a", "A", &[]),
                entry("b", "B", &[]),
                entry("c", "C", &[]),
            ],
            ..AppList::default()
        };
        let mut launchpad = Launchpad::default();
        assert!(launchpad.move_app(&mut list, "c", Some("a")));
        assert_eq!(
            list.entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            vec!["c", "a", "b"]
        );
        assert_eq!(list.revision, 1);
    }

    #[test]
    fn hide_marks_entry_without_removing_it_from_the_order() {
        let mut list = AppList {
            entries: vec![entry("a", "A", &[]), entry("b", "B", &[])],
            ..AppList::default()
        };
        let mut launchpad = Launchpad::default();
        assert!(launchpad.hide_app(&mut list, "a"));
        assert_eq!(list.entries.len(), 2);
        assert!(list.entries[0].hidden);
        assert_eq!(list.revision, 1);
        assert!(!launchpad.hide_app(&mut list, "a"));
    }

    #[test]
    fn icon_name_lookup_reuses_the_scanned_icon_path() {
        let mut first = entry("a", "A", &[]);
        first.icon = Some("shared-icon".to_owned());
        first.icon_path = Some(PathBuf::from("/icons/shared.png"));
        let mut list = AppList::default();
        list.replace(vec![first, entry("b", "B", &[])]);
        assert_eq!(
            list.icon_path_for_name("shared-icon"),
            Some(PathBuf::from("/icons/shared.png"))
        );
        assert_eq!(list.icon_path_for_name("missing"), None);
    }

    #[test]
    fn replacing_entries_updates_revision_and_id_index() {
        let mut list = AppList::default();
        let mut first = entry("a", "A", &[]);
        first.icon_path = Some(PathBuf::from("/icons/a.png"));
        list.replace(vec![first, entry("b", "B", &[])]);
        assert_eq!(list.revision, 1);
        assert_eq!(list.icon_path("a"), Some(PathBuf::from("/icons/a.png")));
        assert!(list.entry("b").is_some());
        list.replace(vec![entry("c", "C", &[])]);
        assert_eq!(list.revision, 2);
        assert!(list.entry("a").is_none());
        assert!(list.entry("c").is_some());
    }
}
