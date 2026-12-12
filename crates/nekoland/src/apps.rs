//! Desktop application discovery for Launchpad (07 §9.4).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

use nekoland_shell::apps::AppEntry;
use pinyin::ToPinyin;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct LaunchpadFile {
    order: Vec<String>,
    hidden: Vec<String>,
}

/// Scan `.desktop` files using prepared environment and a per-scan icon
/// directory index. This is the entry point used by the loader thread.
pub fn scan_prepared(icon_theme: &str) -> Vec<AppEntry> {
    let roots = application_roots();
    let state_path = state_path();
    let locale = current_locale();
    let desktops = current_desktops();
    let icons = IconIndex::build(icon_theme);
    let path_dirs = exec_path_dirs();
    scan_roots(
        &roots,
        state_path.as_deref(),
        &locale,
        &desktops,
        &icons,
        &path_dirs,
    )
}

pub fn application_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".local/share/applications"));
    }
    if let Some(dirs) = std::env::var_os("XDG_DATA_DIRS") {
        roots.extend(std::env::split_paths(&dirs).map(|path| path.join("applications")));
    } else {
        roots.push(PathBuf::from("/usr/local/share/applications"));
        roots.push(PathBuf::from("/usr/share/applications"));
    }
    let mut seen = BTreeSet::new();
    roots.retain(|root| seen.insert(root.clone()));
    roots
}

pub fn state_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
        })?;
    Some(base.join("nekoland/launchpad.toml"))
}

pub fn save_state(order: Vec<String>, hidden: Vec<String>) -> std::io::Result<()> {
    let Some(path) = state_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let state = LaunchpadFile { order, hidden };
    let text = toml::to_string_pretty(&state)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let temporary = path.with_extension("toml.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(temporary, path)
}

fn scan_roots(
    roots: &[PathBuf],
    state_path: Option<&Path>,
    locale: &str,
    desktops: &BTreeSet<String>,
    icons: &IconIndex,
    path_dirs: &[PathBuf],
) -> Vec<AppEntry> {
    let state = state_path
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| toml::from_str::<LaunchpadFile>(&text).ok())
        .unwrap_or_default();
    let hidden: BTreeSet<&str> = state.hidden.iter().map(String::as_str).collect();
    let mut candidates: BTreeMap<String, Option<AppEntry>> = BTreeMap::new();
    for root in roots {
        visit_desktop_files(
            root,
            root,
            &mut candidates,
            locale,
            desktops,
            icons,
            path_dirs,
        );
    }
    let mut entries: Vec<AppEntry> = candidates
        .into_values()
        .flatten()
        .map(|mut entry| {
            entry.hidden = hidden.contains(entry.id.as_str());
            entry.refresh_search_haystack();
            entry
        })
        .collect();
    let order: HashMap<&str, usize> = state
        .order
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect();
    entries.sort_by(|left, right| {
        let left_order = order.get(left.id.as_str()).copied();
        let right_order = order.get(right.id.as_str()).copied();
        left_order
            .is_none()
            .cmp(&right_order.is_none())
            .then_with(|| left_order.cmp(&right_order))
            .then_with(|| left.id.cmp(&right.id))
    });
    entries
}

fn visit_desktop_files(
    root: &Path,
    directory: &Path,
    candidates: &mut BTreeMap<String, Option<AppEntry>>,
    locale: &str,
    desktops: &BTreeSet<String>,
    icons: &IconIndex,
    path_dirs: &[PathBuf],
) {
    let Ok(read_dir) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<_> = read_dir.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for item in entries {
        let path = item.path();
        let Ok(file_type) = item.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            visit_desktop_files(root, &path, candidates, locale, desktops, icons, path_dirs);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("desktop") {
            continue;
        }
        let Some(relative) = path.strip_prefix(root).ok() else {
            continue;
        };
        let id = relative
            .with_extension("")
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("-");
        candidates
            .entry(id.clone())
            .or_insert_with(|| parse_desktop(&path, &id, locale, desktops, icons, path_dirs));
    }
}

fn parse_desktop(
    path: &Path,
    id: &str,
    locale: &str,
    desktops: &BTreeSet<String>,
    icons: &IconIndex,
    path_dirs: &[PathBuf],
) -> Option<AppEntry> {
    let text = std::fs::read_to_string(path).ok()?;
    let fields = desktop_fields(&text)?;
    if fields.get("Type").is_some_and(|kind| kind != "Application")
        || bool_field(&fields, "NoDisplay")
        || bool_field(&fields, "Hidden")
    {
        return None;
    }
    if fields.get("OnlyShowIn").is_some_and(|value| {
        !value
            .split(';')
            .filter(|entry| !entry.is_empty())
            .any(|entry| desktops.contains(entry))
    }) || fields.get("NotShowIn").is_some_and(|value| {
        value
            .split(';')
            .filter(|entry| !entry.is_empty())
            .any(|entry| desktops.contains(entry))
    }) {
        return None;
    }
    if let Some(try_exec) = fields.get("TryExec")
        && !try_exec.is_empty()
        && !command_exists_in(try_exec, path_dirs)
    {
        return None;
    }
    let exec = parse_exec(fields.get("Exec")?);
    if exec.is_empty() {
        return None;
    }
    let name = localized(&fields, "Name", locale).unwrap_or_else(|| id.to_owned());
    let icon = fields.get("Icon").cloned();
    let icon_path = icon.as_deref().and_then(|name| icons.find(name));
    let mut keywords: Vec<String> = fields
        .get("Keywords")
        .map(|value| {
            value
                .split(';')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    keywords.extend(pinyin_keywords(&name));
    keywords.sort();
    keywords.dedup();
    let mut entry = AppEntry {
        id: id.to_owned(),
        name,
        exec,
        icon,
        icon_path,
        desktop_path: Some(path.to_owned()),
        keywords,
        hidden: false,
        ..AppEntry::default()
    };
    entry.refresh_search_haystack();
    Some(entry)
}

fn desktop_fields(text: &str) -> Option<BTreeMap<String, String>> {
    let mut in_entry = false;
    let mut fields = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            if !in_entry && !fields.is_empty() {
                break;
            }
            continue;
        }
        if !in_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        fields
            .entry(key.trim().to_owned())
            .or_insert_with(|| value.trim().to_owned());
    }
    (!fields.is_empty()).then_some(fields)
}

fn bool_field(fields: &BTreeMap<String, String>, key: &str) -> bool {
    fields
        .get(key)
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn current_desktops() -> BTreeSet<String> {
    let mut desktops = BTreeSet::from(["nekoland".to_owned()]);
    if let Ok(value) = std::env::var("XDG_CURRENT_DESKTOP") {
        desktops.extend(
            value
                .split(':')
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned),
        );
    }
    desktops
}

fn current_locale() -> String {
    std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_else(|_| "en_US.UTF-8".to_owned())
}

fn localized(fields: &BTreeMap<String, String>, key: &str, locale: &str) -> Option<String> {
    let short = locale.split(['.', '@']).next().unwrap_or_default();
    let language = short.split('_').next().unwrap_or(short);
    for candidate in [format!("{key}[{short}]"), format!("{key}[{language}]")] {
        if let Some(value) = fields.get(&candidate) {
            return Some(value.clone());
        }
    }
    fields.get(key).cloned()
}

fn pinyin_keywords(name: &str) -> Vec<String> {
    let mut full = String::new();
    let mut initials = String::new();
    for character in name.chars() {
        if let Some(pinyin) = character.to_pinyin() {
            let plain = pinyin.plain();
            full.push_str(plain);
            if let Some(initial) = plain.chars().next() {
                initials.push(initial);
            }
        } else if character.is_alphanumeric() {
            full.push(character.to_ascii_lowercase());
            initials.push(character.to_ascii_lowercase());
        }
    }
    let mut result = Vec::new();
    if !full.is_empty() {
        result.push(full);
    }
    if !initials.is_empty() {
        result.push(initials);
    }
    result
}

fn exec_path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default()
}

fn command_exists_in(command: &str, path_dirs: &[PathBuf]) -> bool {
    if command.contains('/') {
        return Path::new(command).is_file();
    }
    path_dirs.iter().any(|root| {
        let candidate = root.join(command);
        candidate.is_file()
            && std::fs::metadata(&candidate).is_ok_and(|metadata| {
                use std::os::unix::fs::PermissionsExt;
                metadata.permissions().mode() & 0o111 != 0
            })
    })
}

fn parse_exec(exec: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    for character in exec.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            started = true;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            } else {
                current.push(character);
            }
            started = true;
            continue;
        }
        match character {
            '"' | '\'' => {
                quote = Some(character);
                started = true;
            }
            character if character.is_whitespace() => {
                if started {
                    push_exec_argument(&mut arguments, &mut current);
                    started = false;
                }
            }
            character => {
                current.push(character);
                started = true;
            }
        }
    }
    if started {
        push_exec_argument(&mut arguments, &mut current);
    }
    arguments
}

fn push_exec_argument(arguments: &mut Vec<String>, current: &mut String) {
    if current.is_empty() {
        return;
    }
    let argument = std::mem::take(current);
    let mut cleaned = String::new();
    let mut chars = argument.chars();
    let mut only_field_codes = true;
    while let Some(character) = chars.next() {
        if character != '%' {
            cleaned.push(character);
            only_field_codes = false;
            continue;
        }
        match chars.next() {
            Some('%') => {
                cleaned.push('%');
                only_field_codes = false;
            }
            Some('f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm') => {}
            Some(other) => {
                cleaned.push('%');
                cleaned.push(other);
                only_field_codes = false;
            }
            None => {
                cleaned.push('%');
                only_field_codes = false;
            }
        }
    }
    if !only_field_codes && !cleaned.is_empty() {
        arguments.push(cleaned);
    }
}

pub fn find_icon(name: &str, theme: &str) -> Option<PathBuf> {
    let icons = IconIndex::build(theme);
    icons.find(name)
}

/// One-shot directory index for icon-theme lookups. Every theme/size/category
/// directory is read once; pixmaps is scanned separately instead of being
/// re-probed inside every theme/size/category iteration.
#[derive(Debug, Default)]
pub struct IconIndex {
    files: HashMap<String, PathBuf>,
}

const ICON_EXTENSIONS: &[&str] = &["svg", "png"];

impl IconIndex {
    pub fn build(theme: &str) -> Self {
        let roots = icon_roots();
        build_index_roots(&roots, theme)
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        if Path::new(name).is_absolute() {
            let direct = PathBuf::from(name);
            let extension = direct.extension()?.to_str()?;
            return (ICON_EXTENSIONS
                .iter()
                .any(|ext| extension.eq_ignore_ascii_case(ext))
                && direct.is_file())
            .then_some(direct);
        }
        ICON_EXTENSIONS.iter().find_map(|extension| {
            let file_name = if name.ends_with(&format!(".{extension}")) {
                name.to_owned()
            } else {
                format!("{name}.{extension}")
            };
            self.files.get(&file_name).cloned()
        })
    }
}

fn insert_extensions(index: &mut IconIndex, dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !(kind.is_file() || kind.is_symlink() && entry.path().is_file()) {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if ICON_EXTENSIONS
            .iter()
            .any(|extension| file_name.ends_with(&format!(".{extension}")))
        {
            index.files.entry(file_name).or_insert_with(|| entry.path());
        }
    }
}

fn icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(data_home).join("icons"));
    } else if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home.clone()).join(".local/share/icons"));
        roots.push(PathBuf::from(home).join(".icons"));
    }
    if let Some(dirs) = std::env::var_os("XDG_DATA_DIRS") {
        roots.extend(std::env::split_paths(&dirs).map(|path| path.join("icons")));
    } else {
        roots.push(PathBuf::from("/usr/local/share/icons"));
        roots.push(PathBuf::from("/usr/share/icons"));
    }
    roots.push(PathBuf::from("/usr/share/pixmaps"));
    roots
}

#[cfg(test)]
fn find_icon_in_roots(roots: &[PathBuf], name: &str, theme: &str) -> Option<PathBuf> {
    let index = build_index_roots(roots, theme);
    index.find(name)
}

fn build_index_roots(roots: &[PathBuf], theme: &str) -> IconIndex {
    let mut index = IconIndex::default();
    let themes = if theme.is_empty() {
        vec!["hicolor"]
    } else {
        vec![theme, "hicolor"]
    };
    const SIZE_PRIORITY: &[&str] = &[
        "scalable", "512x512", "256x256", "192x192", "128x128", "96x96", "64x64", "48x48", "32x32",
    ];
    const CATEGORIES: &[&str] = &["apps", "applications"];
    for root in roots {
        if root.ends_with("pixmaps") {
            insert_extensions(&mut index, root);
            continue;
        }
        for theme_name in &themes {
            for size in SIZE_PRIORITY {
                for category in CATEGORIES {
                    let dir = root.join(theme_name).join(size).join(category);
                    insert_extensions(&mut index, &dir);
                }
            }
        }
        insert_extensions(&mut index, root);
    }
    index
}
#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn scans_recursively_and_filters_desktop_entries() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("applications");
        write(
            &root.join("visible.desktop"),
            "[Desktop Entry]\nType=Application\nName=Visible\nName[zh_CN]=可见\nExec=visible %U\nKeywords=utility;editor;\n",
        );
        write(
            &root.join("hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden\nExec=hidden\nNoDisplay=true\n",
        );
        write(
            &root.join("games").join("only.desktop"),
            "[Desktop Entry]\nType=Application\nName=Only\nExec=only\nOnlyShowIn=GNOME;\n",
        );
        write(
            &root.join("missing.desktop"),
            "[Desktop Entry]\nType=Application\nName=Missing\nExec=missing\nTryExec=definitely-not-a-real-program\n",
        );
        let entries = scan_roots(
            &[root],
            None,
            "zh_CN.UTF-8",
            &BTreeSet::new(),
            &IconIndex::default(),
            &[],
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "可见");
        assert_eq!(entries[0].exec, vec!["visible"]);
        assert!(entries[0].keywords.contains(&"editor".to_owned()));
    }

    #[test]
    fn hidden_masks_lower_priority_desktop_file() {
        let temp = tempfile::tempdir().unwrap();
        let high = temp.path().join("high/applications");
        let low = temp.path().join("low/applications");
        write(
            &high.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=Masked\nExec=masked\nHidden=true\n",
        );
        write(
            &low.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=Fallback\nExec=fallback\n",
        );
        let entries = scan_roots(
            &[high, low],
            None,
            "en_US.UTF-8",
            &BTreeSet::new(),
            &IconIndex::default(),
            &[],
        );
        assert!(entries.is_empty());
    }

    #[test]
    fn exec_parser_handles_quotes_and_field_codes() {
        assert_eq!(
            parse_exec(r#""/opt/My App/app" --name "hello world" %U --literal %% %c"#),
            vec!["/opt/My App/app", "--name", "hello world", "--literal", "%"]
        );
    }

    #[test]
    fn pinyin_search_keywords_include_full_and_initials() {
        let keywords = pinyin_keywords("微信");
        assert!(keywords.iter().any(|keyword| keyword == "weixin"));
        assert!(keywords.iter().any(|keyword| keyword == "wx"));
    }

    #[test]
    fn icon_theme_lookup_prefers_configured_theme() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("icons");
        let icon = root.join("Paper/64x64/apps/demo.svg");
        write(&icon, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
        assert_eq!(find_icon_in_roots(&[root], "demo", "Paper"), Some(icon));
    }

    #[test]
    fn icon_theme_lookup_follows_file_aliases_only() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("hicolor/scalable/apps");
        write(&directory.join("original.svg"), "<svg/>");
        let unsupported = directory.join("legacy.xpm");
        write(&unsupported, "<xpm>");
        std::os::unix::fs::symlink("original.svg", directory.join("alias.svg")).unwrap();
        std::os::unix::fs::symlink("missing.svg", directory.join("broken.svg")).unwrap();
        let index = build_index_roots(&[temp.path().to_owned()], "");
        assert_eq!(index.find("alias"), Some(directory.join("alias.svg")));
        assert_eq!(index.find("broken"), None);
        assert_eq!(index.find("legacy"), None);
        assert_eq!(index.find(unsupported.to_str().unwrap()), None);
    }

    #[test]
    fn icon_index_respects_theme_size_pixmaps_and_extension_priority() {
        let temp = tempfile::tempdir().unwrap();
        let icons = temp.path().join("icons");
        let pixmaps = temp.path().join("pixmaps");
        write(&icons.join("Paper/64x64/apps/demo.png"), "<png>");
        let svg = icons.join("Paper/64x64/apps/demo.svg");
        write(&svg, "<svg/>");
        write(&icons.join("hicolor/512x512/apps/demo.xpm"), "<xpm>");
        let fallback = pixmaps.join("legacy.png");
        write(&fallback, "<png>");
        let roots = vec![icons, pixmaps];
        let index = build_index_roots(&roots, "Paper");
        assert_eq!(index.find("demo"), Some(svg));
        assert_eq!(index.find("legacy"), Some(fallback));
    }
}
