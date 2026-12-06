//! On-disk OSK state and layout overrides (02 §6, 08 §8).

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use nekoland_shell::osk::{OskLayout, OskState};

pub fn state_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
        })?;
    Some(base.join("nekoland/osk.toml"))
}

pub fn load_state(path: &Path) -> Result<OskState, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    OskState::parse(&text)
}

pub fn save_state(path: &Path, state: OskState) -> Result<(), String> {
    state.validate()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, state.to_toml()?).map_err(|error| error.to_string())
}

pub fn load_user_layouts() -> BTreeMap<String, OskLayout> {
    let Some(base) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    else {
        return BTreeMap::new();
    };
    load_layouts(&base.join("nekoland/osk"))
}

fn load_layouts(directory: &Path) -> BTreeMap<String, OskLayout> {
    let mut layouts = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(directory) else {
        return layouts;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("toml") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(layout) = OskLayout::parse(&text) {
            layouts.insert(layout.name.clone(), layout);
        }
    }
    layouts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_file_saves_and_loads() {
        let directory = std::env::temp_dir().join(format!(
            "nekoland-osk-state-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = directory.join("nekoland/osk.toml");
        let state = OskState {
            form: nekoland_shell::osk::OskForm::Docked,
            position: Some([12.0, 34.0]),
        };
        save_state(&path, state).unwrap();
        assert_eq!(load_state(&path).unwrap(), state);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn user_layout_overrides_replace_and_add_layouts() {
        let directory = std::env::temp_dir().join(format!(
            "nekoland-osk-layouts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let layout = OskLayout::parse(
            r#"
name = "custom"
[[layer]]
id = "base"
rows = [["a"]]
"#,
        )
        .unwrap();
        std::fs::write(
            directory.join("custom.toml"),
            toml::to_string(&layout).unwrap(),
        )
        .unwrap();
        std::fs::write(directory.join("broken.toml"), "not toml").unwrap();
        let layouts = load_layouts(&directory);
        assert_eq!(layouts.get("custom"), Some(&layout));
        let _ = std::fs::remove_dir_all(directory);
    }
}
