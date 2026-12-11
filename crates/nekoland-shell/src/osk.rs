//! On-screen keyboard policy: layouts, content purposes and key state (08).

use std::{collections::BTreeMap, time::Duration};

use bevy_ecs::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    ShellConfig,
    geometry::{Point, Rect},
};

const DEFAULT_US: &str = include_str!("../assets/osk/us.toml");
const DEFAULT_US_WIDE: &str = include_str!("../assets/osk/us-wide.toml");
const DEFAULT_NUMBERS: &str = include_str!("../assets/osk/numbers.toml");
const DEFAULT_PHONE: &str = include_str!("../assets/osk/phone.toml");
const DOUBLE_SHIFT_MS: u64 = 300;
const FLOATING_WIDTH: f64 = 480.0;
const FLOATING_MAX_ASPECT: f64 = 2.1;
const GESTURE_EDGE: f64 = 16.0;
const DRAG_BAR_HEIGHT: f64 = 32.0;
const KEY_PADDING: f64 = 8.0;
const CANDIDATE_HEIGHT: f64 = 40.0;
const SPLIT_GAP: f64 = 48.0;
const FORM_PICKER_WIDTH: f64 = 184.0;
const FORM_PICKER_ROW: f64 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OskPurpose {
    #[default]
    Normal,
    Digits,
    Number,
    Phone,
    Email,
    Url,
    Password,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OskForm {
    #[default]
    Floating,
    Docked,
    Split,
}

impl OskForm {
    pub const ALL: [Self; 3] = [Self::Floating, Self::Docked, Self::Split];
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OskState {
    pub form: OskForm,
    pub position: Option<[f64; 2]>,
}

impl OskState {
    pub fn parse(text: &str) -> Result<Self, String> {
        let state: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        state.validate()?;
        Ok(state)
    }

    pub fn to_toml(self) -> Result<String, String> {
        toml::to_string_pretty(&self).map_err(|error| error.to_string())
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Some([x, y]) = self.position
            && (!x.is_finite() || !y.is_finite())
        {
            return Err("position must be finite".to_owned());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OskContentType {
    pub purpose: OskPurpose,
    pub sensitive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OskKeyId {
    pub layer: u8,
    pub row: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OskKeyAction {
    Char(String),
    Shift,
    Control,
    Alt,
    Super,
    Backspace,
    Enter,
    Tab,
    Space,
    Left,
    Right,
    Up,
    Down,
    Escape,
    Layer(String),
    Ime,
    Hide,
    Keysym(String),
}

impl OskKeyAction {
    pub fn parse(text: &str) -> Self {
        match text {
            "shift" => Self::Shift,
            "control" => Self::Control,
            "alt" => Self::Alt,
            "super" => Self::Super,
            "backspace" => Self::Backspace,
            "enter" => Self::Enter,
            "tab" => Self::Tab,
            "space" => Self::Space,
            "left" => Self::Left,
            "right" => Self::Right,
            "up" => Self::Up,
            "down" => Self::Down,
            "escape" => Self::Escape,
            "ime" => Self::Ime,
            "hide" => Self::Hide,
            other if other.starts_with("layer:") => {
                Self::Layer(other.trim_start_matches("layer:").to_owned())
            }
            other if other.starts_with("keysym:") => {
                Self::Keysym(other.trim_start_matches("keysym:").to_owned())
            }
            other => Self::Char(other.to_owned()),
        }
    }

    pub fn keysym_name(&self) -> Option<&str> {
        match self {
            Self::Backspace => Some("BackSpace"),
            Self::Enter => Some("Return"),
            Self::Tab => Some("Tab"),
            Self::Space => Some("space"),
            Self::Left => Some("Left"),
            Self::Right => Some("Right"),
            Self::Up => Some("Up"),
            Self::Down => Some("Down"),
            Self::Escape => Some("Escape"),
            Self::Keysym(name) => Some(name),
            _ => None,
        }
    }

    pub fn is_modifier(&self) -> bool {
        matches!(self, Self::Shift | Self::Control | Self::Alt | Self::Super)
    }
}

fn shifted_char(text: &str) -> Option<String> {
    let ch = text.chars().next()?;
    if text.chars().count() != 1 {
        return None;
    }
    let shifted = match ch {
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        '-' => '_',
        '=' => '+',
        '[' => '{',
        ']' => '}',
        '\\' => '|',
        ';' => ':',
        '\'' => '"',
        ',' => '<',
        '.' => '>',
        '/' => '?',
        '`' => '~',
        letter if letter.is_alphabetic() => return Some(letter.to_uppercase().to_string()),
        _ => return None,
    };
    Some(shifted.to_string())
}

fn key_text(text: &str, shift: bool, caps_lock: bool) -> String {
    if shift && let Some(shifted) = shifted_char(text) {
        return shifted;
    }
    if caps_lock && text.chars().all(char::is_alphabetic) {
        return text.to_uppercase();
    }
    text.to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeySpec {
    Label(String),
    Detailed {
        key: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        width: Option<f64>,
    },
}

impl KeySpec {
    fn key(&self) -> &str {
        match self {
            Self::Label(key) => key,
            Self::Detailed { key, .. } => key,
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Label(key) => default_label(key),
            Self::Detailed { key, label, .. } => {
                label.clone().unwrap_or_else(|| default_label(key))
            }
        }
    }

    fn width(&self) -> f64 {
        match self {
            Self::Label(_) => 1.0,
            Self::Detailed { width, .. } => width.unwrap_or(1.0).max(0.2),
        }
    }

    fn action(&self) -> OskKeyAction {
        OskKeyAction::parse(self.key())
    }
}

fn default_label(key: &str) -> String {
    match key {
        "shift" => "Shift".to_owned(),
        "control" => "Ctrl".to_owned(),
        "alt" => "Alt".to_owned(),
        "super" => "Super".to_owned(),
        "backspace" => "退格".to_owned(),
        "enter" => "回车".to_owned(),
        "tab" => "Tab".to_owned(),
        "space" => "空格".to_owned(),
        "left" => "左".to_owned(),
        "right" => "右".to_owned(),
        "up" => "上".to_owned(),
        "down" => "下".to_owned(),
        "escape" => "Escape".to_owned(),
        "ime" => "中/英".to_owned(),
        "hide" => "收起".to_owned(),
        other if other.starts_with("layer:") => other.trim_start_matches("layer:").to_uppercase(),
        other if other.starts_with("keysym:") => other.trim_start_matches("keysym:").to_owned(),
        other => other.to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OskLayer {
    pub id: String,
    pub rows: Vec<Vec<KeySpec>>,
    #[serde(default)]
    pub split: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OskLayout {
    pub name: String,
    #[serde(rename = "layer", default)]
    pub layers: Vec<OskLayer>,
    #[serde(default)]
    pub alternates: BTreeMap<String, Vec<String>>,
}

impl OskLayout {
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn layer_index(&self, id: &str) -> Option<u8> {
        self.layers
            .iter()
            .position(|layer| layer.id == id)
            .and_then(|index| u8::try_from(index).ok())
    }
}

#[derive(Debug, Clone)]
pub struct OskLibrary {
    layouts: BTreeMap<String, OskLayout>,
}

impl Default for OskLibrary {
    fn default() -> Self {
        let mut layouts = BTreeMap::new();
        for text in [DEFAULT_US, DEFAULT_US_WIDE, DEFAULT_NUMBERS, DEFAULT_PHONE] {
            if let Ok(layout) = OskLayout::parse(text) {
                layouts.insert(layout.name.clone(), layout);
            }
        }
        Self { layouts }
    }
}

impl OskLibrary {
    pub fn insert(&mut self, layout: OskLayout) {
        self.layouts.insert(layout.name.clone(), layout);
    }

    pub fn get(&self, name: &str) -> Option<&OskLayout> {
        self.layouts
            .get(name)
            .or_else(|| self.layouts.get("us"))
            .or_else(|| self.layouts.values().next())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.layouts.keys().map(String::as_str)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OskReason {
    Auto,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct AlternatePopup {
    pub key: OskKeyId,
    pub options: Vec<String>,
    pub selected: usize,
    pub anchor: Rect,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct ImeEntry {
    pub unique_name: String,
    pub display_name: String,
    pub short_label: String,
    pub language: String,
}

#[derive(Resource, Debug, Clone)]
pub struct Osk {
    applied_config: Option<nekoland_config::OskConfig>,
    pub mode: nekoland_config::OskMode,
    pub form: OskForm,
    pub form_picker_open: bool,
    pub visible: bool,
    pub reason: Option<OskReason>,
    pub purpose: OskPurpose,
    pub sensitive: bool,
    pub text_input_active: bool,
    pub focused_has_text_input: bool,
    pub fcitx_available: bool,
    pub preedit: String,
    pub preedit_caret: i32,
    pub candidates: Vec<String>,
    pub candidates_have_previous: bool,
    pub candidates_have_next: bool,
    pub candidate_page: i32,
    pub candidate_selected: i32,
    pub candidate_offset: usize,
    pub ime_name: String,
    pub ime_language: String,
    pub ime_group: Vec<ImeEntry>,
    pub current_ime: String,
    pub resize_apps: bool,
    pub default_layout: String,
    pub height_landscape: f64,
    pub height_portrait: f64,
    pub long_press_ms: u32,
    pub position: Option<Point>,
    pub library: OskLibrary,
    pub layout: OskLayout,
    pub layer: u8,
    pub shift: bool,
    pub caps_lock: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
    last_shift: Option<Duration>,
    pub pressed: Option<OskKeyId>,
    pub alternate: Option<AlternatePopup>,
    pub touches: BTreeMap<u32, OskTouch>,
}

impl Default for Osk {
    fn default() -> Self {
        let library = OskLibrary::default();
        let layout = library.get("us").expect("builtin us layout").clone();
        Self {
            applied_config: None,
            mode: nekoland_config::OskMode::Auto,
            form: OskForm::Floating,
            form_picker_open: false,
            visible: false,
            reason: None,
            purpose: OskPurpose::Normal,
            sensitive: false,
            text_input_active: false,
            focused_has_text_input: false,
            fcitx_available: false,
            preedit: String::new(),
            preedit_caret: -1,
            candidates: Vec::new(),
            candidates_have_previous: false,
            candidates_have_next: false,
            candidate_page: -1,
            candidate_selected: -1,
            candidate_offset: 0,
            ime_name: String::new(),
            ime_language: String::new(),
            ime_group: Vec::new(),
            current_ime: String::new(),
            resize_apps: false,
            default_layout: "us".to_owned(),
            height_landscape: 0.38,
            height_portrait: 0.30,
            long_press_ms: 350,
            position: None,
            library,
            layout,
            layer: 0,
            shift: false,
            caps_lock: false,
            control: false,
            alt: false,
            super_key: false,
            last_shift: None,
            pressed: None,
            alternate: None,
            touches: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OskTouch {
    pub output: Entity,
    pub start: Point,
    pub last: Point,
    pub started: Duration,
    pub key: Option<OskKeyId>,
    pub drag: bool,
    pub form_button: bool,
    pub form_picker: bool,
    pub form_choice: Option<OskForm>,
    pub candidate: bool,
    pub valid: bool,
}

impl Osk {
    pub fn touch_active(&self, slot: u32) -> bool {
        self.touches.contains_key(&slot)
    }

    pub fn show_alternates(&mut self, key: OskKeyId, screen: Rect) {
        let options = self.alternates_for(key);
        if options.is_empty() {
            return;
        }
        let visual = geometry(screen, self);
        let anchor = visual
            .keys
            .iter()
            .find(|item| item.id == key)
            .map(|item| item.rect)
            .unwrap_or(visual.keyboard);
        self.alternate = Some(AlternatePopup {
            key,
            options,
            selected: 0,
            anchor,
        });
    }
}

impl Osk {
    pub fn apply_current_ime(&mut self, name: &str) {
        self.current_ime = name.to_owned();
        if name.is_empty() {
            return;
        }
        if let Some(entry) = self
            .ime_group
            .iter()
            .find(|entry| entry.unique_name == name)
        {
            self.ime_name = entry.display_name.clone();
            self.ime_language = entry.language.clone();
        } else {
            self.ime_name = name.to_owned();
        }
    }

    pub fn typed_modifiers(&self) -> OskModifiers {
        self.modifier_state()
    }

    pub fn apply_config(&mut self, config: &nekoland_config::Config) {
        self.applied_config = Some(config.osk.clone());
        self.mode = config.osk.mode;
        self.default_layout = config.osk.layout.clone();
        self.height_landscape = config.osk.height_landscape;
        self.height_portrait = config.osk.height_portrait;
        self.resize_apps = config.osk.resize_apps;
        self.long_press_ms = config.osk.long_press_ms;
        self.choose_layout();
    }

    pub fn state(&self) -> OskState {
        OskState {
            form: self.form,
            position: self.position.map(|position| [position.x, position.y]),
        }
    }

    pub fn apply_state(&mut self, state: OskState) {
        self.form = state.form;
        self.position = state
            .position
            .map(|[x, y]| Point::new(x, y))
            .filter(|position| position.x.is_finite() && position.y.is_finite());
        self.form_picker_open = false;
        self.choose_layout();
    }

    pub fn set_form(&mut self, form: OskForm) -> bool {
        self.form_picker_open = false;
        if self.form == form {
            return false;
        }
        self.form = form;
        self.pressed = None;
        self.alternate = None;
        self.shift = false;
        self.layer = 0;
        self.choose_layout();
        true
    }

    pub fn toggle_form_picker(&mut self) -> bool {
        self.form_picker_open = !self.form_picker_open;
        self.form_picker_open
    }

    pub fn close_form_picker(&mut self) -> bool {
        let was_open = self.form_picker_open;
        self.form_picker_open = false;
        was_open
    }

    pub fn shrinks_work_area(&self) -> bool {
        self.visible && self.resize_apps && self.form == OskForm::Docked
    }

    pub fn content_activated(
        &mut self,
        content: OskContentType,
        physical_keyboard: bool,
        tablet_mode: bool,
    ) {
        self.text_input_active = true;
        self.purpose = if content.sensitive {
            OskPurpose::Password
        } else {
            content.purpose
        };
        self.sensitive = content.sensitive || self.purpose == OskPurpose::Password;
        self.choose_layout();
        let should_show = match self.mode {
            nekoland_config::OskMode::Always => true,
            nekoland_config::OskMode::Auto => !physical_keyboard || tablet_mode,
            nekoland_config::OskMode::Never => false,
        };
        if should_show {
            self.visible = true;
            self.reason = Some(OskReason::Auto);
        }
    }

    pub fn content_deactivated(&mut self) {
        self.text_input_active = false;
        self.alternate = None;
        self.clear_candidates();
        if self.reason == Some(OskReason::Auto) {
            self.visible = false;
            self.reason = None;
        }
    }

    pub fn internal_activated(&mut self, secret: bool) {
        self.text_input_active = false;
        self.purpose = if secret {
            OskPurpose::Password
        } else {
            OskPurpose::Normal
        };
        self.sensitive = secret;
        self.choose_layout();
        self.visible = true;
        self.reason = Some(OskReason::Auto);
        self.clear_candidates();
    }

    pub fn internal_deactivated(&mut self) {
        self.text_input_active = false;
        self.sensitive = false;
        self.purpose = OskPurpose::Normal;
        self.alternate = None;
        if self.reason == Some(OskReason::Auto) {
            self.visible = false;
            self.reason = None;
        }
    }

    pub fn manual_toggle(&mut self) {
        if self.visible && self.reason == Some(OskReason::Manual) {
            self.visible = false;
            self.reason = None;
        } else {
            self.visible = true;
            self.reason = Some(OskReason::Manual);
        }
    }

    pub fn cycle_mode(&mut self) {
        self.mode = match self.mode {
            nekoland_config::OskMode::Auto => nekoland_config::OskMode::Always,
            nekoland_config::OskMode::Always => nekoland_config::OskMode::Never,
            nekoland_config::OskMode::Never => nekoland_config::OskMode::Auto,
        };
        if self.mode == nekoland_config::OskMode::Never && self.reason != Some(OskReason::Manual) {
            self.visible = false;
            self.reason = None;
        }
    }

    pub fn clear_candidates(&mut self) {
        self.preedit.clear();
        self.preedit_caret = -1;
        self.candidates.clear();
        self.candidates_have_previous = false;
        self.candidates_have_next = false;
        self.candidate_page = -1;
        self.candidate_selected = -1;
        self.candidate_offset = 0;
    }

    pub fn scroll_candidates(&mut self, delta: isize, visible: usize) -> bool {
        if self.candidates.is_empty() {
            return false;
        }
        let visible = visible.max(1);
        let max_offset = self.candidates.len().saturating_sub(visible);
        let next = if delta < 0 {
            self.candidate_offset.saturating_sub(visible)
        } else {
            self.candidate_offset
                .saturating_add(visible)
                .min(max_offset)
        };
        if next == self.candidate_offset {
            return false;
        }
        self.candidate_offset = next;
        true
    }

    pub fn choose_layout(&mut self) {
        let name = match self.purpose {
            OskPurpose::Digits | OskPurpose::Number => "numbers",
            OskPurpose::Phone => "phone",
            _ => match self.form {
                OskForm::Docked => "us-wide",
                OskForm::Floating | OskForm::Split => self.default_layout.as_str(),
            },
        };
        if let Some(layout) = self.library.get(name).cloned() {
            self.layout = layout;
            self.layer = 0;
            self.shift = false;
        }
    }

    pub fn current_layer(&self) -> Option<&OskLayer> {
        self.layout.layers.get(self.layer as usize)
    }

    pub fn key_spec(&self, id: OskKeyId) -> Option<&KeySpec> {
        self.layout
            .layers
            .get(id.layer as usize)?
            .rows
            .get(id.row)?
            .get(id.column)
    }

    pub fn action(&self, id: OskKeyId) -> Option<OskKeyAction> {
        self.key_spec(id).map(KeySpec::action)
    }

    pub fn label(&self, id: OskKeyId) -> Option<String> {
        let spec = self.key_spec(id)?;
        let label = spec.label();
        if let OskKeyAction::Char(text) = spec.action() {
            Some(key_text(&text, self.shift, self.caps_lock))
        } else {
            Some(label)
        }
    }

    pub fn alternates_for(&self, id: OskKeyId) -> Vec<String> {
        let Some(OskKeyAction::Char(text)) = self.action(id) else {
            return Vec::new();
        };
        let lower = text.to_lowercase();
        if self.sensitive {
            return Vec::new();
        }
        self.layout
            .alternates
            .get(&lower)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_pressed(&mut self, key: Option<OskKeyId>) {
        self.pressed = key;
        self.alternate = None;
    }

    pub fn release_key(&mut self, id: OskKeyId, now: Duration) -> OskOutcome {
        self.pressed = None;
        let Some(spec) = self.key_spec(id).cloned() else {
            return OskOutcome::Nothing;
        };
        let action = spec.action();
        if self.alternate.as_ref().is_some_and(|popup| popup.key == id) {
            let Some(popup) = self.alternate.take() else {
                return OskOutcome::Nothing;
            };
            if let Some(option) = popup.options.get(popup.selected) {
                self.shift = false;
                return OskOutcome::Commit(option.clone());
            }
        }
        match action {
            OskKeyAction::Char(text) => {
                let commit = key_text(&text, self.shift, self.caps_lock);
                let commit = apply_purpose(self.purpose, commit);
                self.shift = false;
                let modifiers = self.modifier_state();
                if modifiers.control || modifiers.alt || modifiers.super_key {
                    OskOutcome::KeyboardShortcut {
                        keysym: commit,
                        modifiers,
                    }
                } else {
                    OskOutcome::Commit(commit)
                }
            }
            OskKeyAction::Shift => {
                let double = self.last_shift.is_some_and(|last| {
                    now.saturating_sub(last) <= Duration::from_millis(DOUBLE_SHIFT_MS)
                });
                if double {
                    self.caps_lock = !self.caps_lock;
                    self.shift = false;
                } else {
                    self.shift = !self.shift;
                }
                self.last_shift = Some(now);
                OskOutcome::Nothing
            }
            OskKeyAction::Control => {
                self.control = !self.control;
                OskOutcome::ModifiersChanged(self.modifier_state())
            }
            OskKeyAction::Alt => {
                self.alt = !self.alt;
                OskOutcome::ModifiersChanged(self.modifier_state())
            }
            OskKeyAction::Super => {
                self.super_key = !self.super_key;
                OskOutcome::ModifiersChanged(self.modifier_state())
            }
            OskKeyAction::Layer(layer) => {
                if let Some(index) = self.layout.layer_index(&layer) {
                    self.layer = index;
                    self.shift = false;
                }
                OskOutcome::Nothing
            }
            OskKeyAction::Ime => OskOutcome::Ime,
            OskKeyAction::Hide => {
                self.visible = false;
                self.reason = None;
                OskOutcome::Hide
            }
            action => action
                .keysym_name()
                .map(|name| OskOutcome::KeyTap(name.to_owned()))
                .unwrap_or(OskOutcome::Nothing),
        }
    }

    pub fn modifier_state(&self) -> OskModifiers {
        OskModifiers {
            shift: self.shift,
            control: self.control,
            alt: self.alt,
            super_key: self.super_key,
            caps_lock: self.caps_lock,
        }
    }

    pub fn set_alternate_selected(&mut self, selected: usize) {
        if let Some(popup) = self.alternate.as_mut()
            && !popup.options.is_empty()
        {
            popup.selected = selected.min(popup.options.len() - 1);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OskOutcome {
    Commit(String),
    KeyboardShortcut {
        keysym: String,
        modifiers: OskModifiers,
    },
    KeyTap(String),
    Ime,
    Candidate(usize),
    CandidatePagePrevious,
    CandidatePageNext,
    Hide,
    ModifiersChanged(OskModifiers),
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OskModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
    pub caps_lock: bool,
}

fn apply_purpose(purpose: OskPurpose, text: String) -> String {
    match purpose {
        OskPurpose::Email if text == "," => "@".to_owned(),
        OskPurpose::Url if text == "," => "/".to_owned(),
        _ => text,
    }
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct OskKeyVisual {
    pub id: OskKeyId,
    pub rect: Rect,
    pub label: String,
    pub pressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Hash)]
pub struct OskFormOption {
    pub form: OskForm,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OskGeometry {
    pub keyboard: Rect,
    pub panels: Vec<Rect>,
    pub candidate: Rect,
    pub drag: Rect,
    pub form_button: Rect,
    pub form_options: Vec<OskFormOption>,
    pub keys: Vec<OskKeyVisual>,
}

pub fn keyboard_rect(screen: Rect, osk: &Osk) -> Rect {
    let landscape = screen.width >= screen.height;
    let bottom = screen.y + screen.height - GESTURE_EDGE;
    match osk.form {
        OskForm::Docked | OskForm::Split => {
            let height = (screen.height
                * if landscape {
                    osk.height_landscape
                } else {
                    osk.height_portrait
                })
            .clamp(160.0, (screen.height - GESTURE_EDGE).max(160.0));
            Rect::new(screen.x, bottom - height, screen.width, height)
        }
        OskForm::Floating => {
            let width = FLOATING_WIDTH.min(screen.width);
            let height = (width / FLOATING_MAX_ASPECT)
                .min((bottom - screen.y).max(160.0))
                .max(160.0);
            let default_x = screen.x + (screen.width - width) * 0.5;
            let default_y = bottom - height;
            let (x, y) = osk.position.map_or((default_x, default_y), |position| {
                (
                    position.x.clamp(screen.x, screen.x + screen.width - width),
                    position.y.clamp(screen.y, (bottom - height).max(screen.y)),
                )
            });
            Rect::new(x, y, width, height)
        }
    }
}

pub fn geometry(screen: Rect, osk: &Osk) -> OskGeometry {
    let keyboard = keyboard_rect(screen, osk);
    let drag = drag_rect(keyboard);
    let form_button = form_button_rect(keyboard);
    let candidate = candidate_rect(keyboard, osk);
    let panels = osk_panels(screen, keyboard, osk.form);
    let body_top =
        keyboard.y + DRAG_BAR_HEIGHT + candidate_rect(keyboard, osk).height + KEY_PADDING;
    let body_height = (keyboard.y + keyboard.height - body_top - KEY_PADDING).max(1.0);
    let form_options = form_options(keyboard, osk);
    let keys = osk_keys(osk, &panels, body_top, body_height);
    OskGeometry {
        keyboard,
        panels,
        candidate,
        drag,
        form_button,
        form_options,
        keys,
    }
}

fn drag_rect(keyboard: Rect) -> Rect {
    Rect::new(
        keyboard.x,
        keyboard.y,
        keyboard.width,
        DRAG_BAR_HEIGHT.min(keyboard.height),
    )
}

fn form_button_rect(keyboard: Rect) -> Rect {
    Rect::new(
        (keyboard.x + keyboard.width - DRAG_BAR_HEIGHT).max(keyboard.x),
        keyboard.y,
        DRAG_BAR_HEIGHT.min(keyboard.width),
        DRAG_BAR_HEIGHT.min(keyboard.height),
    )
}

fn candidate_rect(keyboard: Rect, osk: &Osk) -> Rect {
    let candidate_height = if osk.fcitx_available || osk.alternate.is_some() {
        CANDIDATE_HEIGHT
    } else {
        0.0
    };
    Rect::new(
        keyboard.x + KEY_PADDING,
        keyboard.y + DRAG_BAR_HEIGHT + 4.0,
        (keyboard.width - KEY_PADDING * 2.0).max(1.0),
        candidate_height,
    )
}

fn osk_panels(screen: Rect, keyboard: Rect, form: OskForm) -> Vec<Rect> {
    match form {
        OskForm::Floating | OskForm::Docked => vec![keyboard],
        OskForm::Split => {
            let panel_width = ((screen.width - SPLIT_GAP) * 0.5).max(1.0);
            vec![
                Rect::new(screen.x, keyboard.y, panel_width, keyboard.height),
                Rect::new(
                    screen.x + screen.width - panel_width,
                    keyboard.y,
                    panel_width,
                    keyboard.height,
                ),
            ]
        }
    }
}

fn form_options(keyboard: Rect, osk: &Osk) -> Vec<OskFormOption> {
    let mut form_options = Vec::new();
    if osk.form_picker_open {
        let width = FORM_PICKER_WIDTH.min((keyboard.width - KEY_PADDING * 2.0).max(1.0));
        let x = keyboard.x + keyboard.width - width - KEY_PADDING;
        let y = keyboard.y + DRAG_BAR_HEIGHT + 4.0;
        for (index, form) in OskForm::ALL.into_iter().enumerate() {
            form_options.push(OskFormOption {
                form,
                rect: Rect::new(
                    x + 4.0,
                    y + 4.0 + index as f64 * FORM_PICKER_ROW,
                    (width - 8.0).max(1.0),
                    FORM_PICKER_ROW - 4.0,
                ),
            });
        }
    }
    form_options
}

fn osk_keys(osk: &Osk, panels: &[Rect], body_top: f64, body_height: f64) -> Vec<OskKeyVisual> {
    let Some(layer) = osk.current_layer() else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    match osk.form {
        OskForm::Floating | OskForm::Docked => layout_rows(
            osk,
            layer,
            Rect::new(
                panels[0].x + KEY_PADDING,
                body_top,
                (panels[0].width - KEY_PADDING * 2.0).max(1.0),
                body_height,
            ),
            None,
            &mut keys,
        ),
        OskForm::Split => {
            layout_rows(
                osk,
                layer,
                Rect::new(
                    panels[0].x + KEY_PADDING,
                    body_top,
                    (panels[0].width - KEY_PADDING * 2.0).max(1.0),
                    body_height,
                ),
                Some(true),
                &mut keys,
            );
            layout_rows(
                osk,
                layer,
                Rect::new(
                    panels[1].x + KEY_PADDING,
                    body_top,
                    (panels[1].width - KEY_PADDING * 2.0).max(1.0),
                    body_height,
                ),
                Some(false),
                &mut keys,
            );
        }
    }
    keys
}

fn layout_rows(
    osk: &Osk,
    layer: &OskLayer,
    body: Rect,
    split: Option<bool>,
    keys: &mut Vec<OskKeyVisual>,
) {
    let rows = layer.rows.len().max(1);
    let row_gap = 5.0;
    let row_height =
        ((body.height - row_gap * (rows.saturating_sub(1)) as f64) / rows as f64).max(1.0);
    let row_height = row_height.min(72.0);
    for (row_index, row) in layer.rows.iter().enumerate() {
        let (start, end) = match split {
            None => (0, row.len()),
            Some(left) => {
                let split = layer
                    .split
                    .get(row_index)
                    .copied()
                    .unwrap_or(row.len() / 2)
                    .min(row.len());
                if left { (0, split) } else { (split, row.len()) }
            }
        };
        let ime_width: f64 = row
            .iter()
            .filter(|spec| spec.action() == OskKeyAction::Ime)
            .map(KeySpec::width)
            .sum();
        let visible: Vec<(usize, &KeySpec, f64)> = row[start..end]
            .iter()
            .enumerate()
            .filter_map(|(offset, spec)| {
                if spec.action() == OskKeyAction::Ime && !osk.fcitx_available {
                    None
                } else {
                    let mut width = spec.width();
                    if !osk.fcitx_available && spec.action() == OskKeyAction::Space {
                        width += ime_width;
                    }
                    Some((start + offset, spec, width))
                }
            })
            .collect();
        let gap = 4.0;
        let units: f64 = visible.iter().map(|(_, _, width)| width).sum();
        let total_gap = gap * visible.len().saturating_sub(1) as f64;
        let usable = (body.width - total_gap).max(1.0);
        let mut x = body.x;
        let y = body.y + row_index as f64 * (row_height + row_gap);
        for (column, _spec, width) in visible {
            let pixel_width = (usable * width / units.max(f64::EPSILON)).max(1.0);
            let id = OskKeyId {
                layer: osk.layer,
                row: row_index,
                column,
            };
            keys.push(OskKeyVisual {
                id,
                rect: Rect::new(x, y, pixel_width, row_height),
                label: osk.label(id).unwrap_or_default(),
                pressed: osk.pressed == Some(id),
            });
            x += pixel_width + gap;
        }
    }
}

pub fn candidate_window(bar_width: f64) -> usize {
    ((bar_width / 56.0).floor() as usize).clamp(1, 9)
}

pub fn apply_shell_config_system(config: Res<ShellConfig>, mut osk: ResMut<Osk>) {
    if osk.applied_config.as_ref() != Some(&config.0.osk) {
        osk.apply_config(&config.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        Rect::new(0.0, 0.0, 1280.0, 800.0)
    }

    #[test]
    fn builtin_layouts_parse() {
        let library = OskLibrary::default();
        for name in ["us", "us-wide", "numbers", "phone"] {
            let layout = library.get(name).unwrap();
            assert_eq!(layout.name, name);
            assert!(!layout.layers.is_empty());
        }
    }

    #[test]
    fn docked_form_uses_us_wide_layout() {
        let mut osk = Osk::default();
        assert_eq!(osk.layout.name, "us");
        assert!(osk.set_form(OskForm::Docked));
        assert_eq!(osk.layout.name, "us-wide");
        osk.purpose = OskPurpose::Digits;
        osk.choose_layout();
        assert_eq!(osk.layout.name, "numbers");
        osk.purpose = OskPurpose::Normal;
        osk.choose_layout();
        assert_eq!(osk.layout.name, "us-wide");
        assert!(osk.set_form(OskForm::Floating));
        assert_eq!(osk.layout.name, "us");
    }

    #[test]
    fn only_the_docked_form_resizes_apps() {
        for form in OskForm::ALL {
            let osk = Osk {
                form,
                visible: true,
                resize_apps: true,
                ..Osk::default()
            };
            assert_eq!(osk.shrinks_work_area(), form == OskForm::Docked);
        }
        let hidden = Osk {
            form: OskForm::Docked,
            visible: false,
            resize_apps: true,
            ..Osk::default()
        };
        assert!(!hidden.shrinks_work_area());
        let disabled = Osk {
            form: OskForm::Docked,
            visible: true,
            resize_apps: false,
            ..Osk::default()
        };
        assert!(!disabled.shrinks_work_area());
    }

    #[test]
    fn content_purpose_selects_numeric_and_phone_layouts() {
        let mut osk = Osk {
            purpose: OskPurpose::Digits,
            ..Osk::default()
        };
        osk.choose_layout();
        assert_eq!(osk.layout.name, "numbers");
        osk.purpose = OskPurpose::Phone;
        osk.choose_layout();
        assert_eq!(osk.layout.name, "phone");
        osk.purpose = OskPurpose::Password;
        osk.choose_layout();
        assert_eq!(osk.layout.name, "us");
    }

    #[test]
    fn shift_and_double_shift_work() {
        let mut osk = Osk::default();
        let shift = OskKeyId {
            layer: 0,
            row: 2,
            column: 0,
        };
        assert_eq!(osk.release_key(shift, Duration::ZERO), OskOutcome::Nothing);
        assert!(osk.shift);
        osk.shift = false;
        osk.release_key(shift, Duration::from_millis(100));
        assert!(osk.caps_lock);
    }

    #[test]
    fn shift_uppercases_letters_and_shifts_symbols() {
        let mut osk = Osk::default();
        let shift = OskKeyId {
            layer: 0,
            row: 2,
            column: 0,
        };
        let a = OskKeyId {
            layer: 0,
            row: 1,
            column: 0,
        };
        osk.release_key(shift, Duration::ZERO);
        assert_eq!(osk.label(a).as_deref(), Some("A"));
        assert_eq!(
            osk.release_key(a, Duration::ZERO),
            OskOutcome::Commit("A".to_owned())
        );
        assert!(!osk.shift);

        let mut symbols_osk = Osk::default();
        let symbols = symbols_osk
            .layout
            .layer_index("symbols")
            .expect("builtin symbol layer");
        symbols_osk.layer = symbols;
        let one = OskKeyId {
            layer: symbols,
            row: 0,
            column: 0,
        };
        symbols_osk.release_key(shift, Duration::ZERO);
        assert_eq!(symbols_osk.label(one).as_deref(), Some("!"));
        assert_eq!(
            symbols_osk.release_key(one, Duration::ZERO),
            OskOutcome::Commit("!".to_owned())
        );
        assert!(!symbols_osk.shift);
    }

    #[test]
    fn caps_lock_does_not_turn_digits_into_symbols() {
        let mut osk = Osk {
            caps_lock: true,
            ..Osk::default()
        };
        let symbols = osk
            .layout
            .layer_index("symbols")
            .expect("builtin symbol layer");
        osk.layer = symbols;
        let one = OskKeyId {
            layer: symbols,
            row: 0,
            column: 0,
        };
        assert_eq!(osk.label(one).as_deref(), Some("1"));
        assert_eq!(
            osk.release_key(one, Duration::ZERO),
            OskOutcome::Commit("1".to_owned())
        );
    }

    #[test]
    fn candidate_scrolling_stays_inside_the_bulk_list() {
        let mut osk = Osk {
            candidates: (0..10).map(|index| index.to_string()).collect(),
            candidate_page: -1,
            ..Default::default()
        };
        assert_eq!(candidate_window(624.0), 9);
        assert!(osk.scroll_candidates(1, 4));
        assert_eq!(osk.candidate_offset, 4);
        assert!(osk.scroll_candidates(1, 4));
        assert_eq!(osk.candidate_offset, 6);
        assert!(!osk.scroll_candidates(1, 4));
        assert!(osk.scroll_candidates(-1, 4));
        assert_eq!(osk.candidate_offset, 2);
        osk.candidate_page = 0;
        assert!(osk.scroll_candidates(-1, 4));
        assert_eq!(osk.candidate_offset, 0);
    }

    #[test]
    fn geometry_places_rows_inside_keyboard() {
        let osk = Osk::default();
        let geometry = geometry(screen(), &osk);
        assert!(!geometry.keys.is_empty());
        assert_eq!(geometry.keyboard.width, 480.0);
        assert_eq!(geometry.panels, vec![geometry.keyboard]);
        assert!(
            geometry.keyboard.y + geometry.keyboard.height
                <= screen().y + screen().height - GESTURE_EDGE
        );
        assert_eq!(geometry.drag.height, DRAG_BAR_HEIGHT);
        for key in &geometry.keys {
            assert!(key.rect.x >= geometry.keyboard.x);
            assert!(key.rect.y >= geometry.keyboard.y);
            assert!(
                key.rect.y + key.rect.height
                    <= geometry.keyboard.y + geometry.keyboard.height + 1.0
            );
        }
    }

    #[test]
    fn floating_keyboard_keeps_a_usable_aspect_and_key_shape() {
        let osk = Osk::default();
        let geometry = geometry(screen(), &osk);
        assert!(geometry.keyboard.width / geometry.keyboard.height >= 1.8);
        assert!(geometry.keys.iter().all(|key| key.rect.height <= 72.0));
        assert!(
            geometry
                .keys
                .iter()
                .filter(|key| key.label.chars().count() == 1)
                .all(|key| key.rect.width > key.rect.height * 0.55)
        );
    }

    #[test]
    fn base_layer_exposes_the_full_editing_key_set() {
        let mut osk = Osk::default();
        osk.set_form(OskForm::Docked);
        let geometry = geometry(screen(), &osk);
        for label in [
            "Escape", "Tab", "Ctrl", "Alt", "Super", "左", "右", "上", "下",
        ] {
            assert!(
                geometry.keys.iter().any(|key| key.label == label),
                "missing {label} in the wide base layer"
            );
        }
        assert!(matches!(
            osk.release_key(
                OskKeyId {
                    layer: 0,
                    row: 4,
                    column: geometry
                        .keys
                        .iter()
                        .find(|key| key.label == "Ctrl")
                        .expect("ctrl key")
                        .id
                        .column,
                },
                Duration::ZERO
            ),
            OskOutcome::ModifiersChanged(_)
        ));
    }

    #[test]
    fn docked_keyboard_spans_the_output_and_stops_above_the_gesture_edge() {
        let mut osk = Osk::default();
        osk.set_form(OskForm::Docked);
        let geometry = geometry(screen(), &osk);
        assert_eq!(geometry.keyboard.x, 0.0);
        assert_eq!(geometry.keyboard.width, screen().width);
        assert_eq!(
            geometry.keyboard.y + geometry.keyboard.height,
            screen().height - GESTURE_EDGE
        );
        assert_eq!(geometry.panels, vec![geometry.keyboard]);
        assert!(geometry.keys.iter().any(|key| key.label == "Tab"));
        assert!(geometry.keys.iter().any(|key| key.label == "左"));
    }

    #[test]
    fn split_form_splits_each_row_and_keeps_a_gap() {
        let mut osk = Osk::default();
        osk.set_form(OskForm::Split);
        let geometry = geometry(screen(), &osk);
        assert_eq!(geometry.panels.len(), 2);
        assert!(geometry.panels[0].x == 0.0);
        assert_eq!(
            geometry.panels[1].x + geometry.panels[1].width,
            screen().width
        );
        assert!(geometry.panels[0].x + geometry.panels[0].width < geometry.panels[1].x);
        let left = geometry
            .keys
            .iter()
            .filter(|key| key.id.row == 0 && key.rect.x < screen().width * 0.5)
            .count();
        let right = geometry
            .keys
            .iter()
            .filter(|key| key.id.row == 0 && key.rect.x >= screen().width * 0.5)
            .count();
        assert_eq!(left, 5);
        assert_eq!(right, 5);
        assert!(geometry.candidate.width > geometry.panels[0].width);
    }

    #[test]
    fn floating_position_is_remembered_and_clamped() {
        let mut osk = Osk {
            position: Some(Point::new(100.0, 120.0)),
            ..Osk::default()
        };
        let positioned = geometry(screen(), &osk);
        assert_eq!(positioned.keyboard.x, 100.0);
        assert_eq!(positioned.keyboard.y, 120.0);
        osk.position = Some(Point::new(5000.0, 5000.0));
        let clamped = geometry(screen(), &osk);
        assert_eq!(clamped.keyboard.x, screen().width - FLOATING_WIDTH);
        assert_eq!(
            clamped.keyboard.y + clamped.keyboard.height,
            screen().height - GESTURE_EDGE
        );
    }

    #[test]
    fn osk_state_round_trips_and_rejects_unknown_fields() {
        let state = OskState {
            form: OskForm::Split,
            position: Some([320.0, 240.0]),
        };
        let text = state.to_toml().unwrap();
        assert_eq!(OskState::parse(&text).unwrap(), state);
        assert_eq!(OskState::parse("").unwrap(), OskState::default());
        assert_eq!(
            OskState::parse("form = \"docked\"").unwrap().form,
            OskForm::Docked
        );
        assert!(OskState::parse("form = \"sideways\"").is_err());
        assert!(OskState::parse("unknown = 1").is_err());
        assert!(OskState::parse("position = [nan, 0]").is_err());
    }

    #[test]
    fn form_picker_closes_without_changing_the_form() {
        let mut osk = Osk::default();
        assert!(!osk.close_form_picker());
        assert!(osk.toggle_form_picker());
        assert_eq!(osk.form, OskForm::Floating);
        assert!(osk.close_form_picker());
        assert!(!osk.form_picker_open);
        assert_eq!(osk.form, OskForm::Floating);
    }

    #[test]
    fn applying_saved_state_restores_form_position_and_layout() {
        let mut osk = Osk::default();
        osk.apply_state(OskState {
            form: OskForm::Docked,
            position: Some([10.0, 20.0]),
        });
        assert_eq!(osk.form, OskForm::Docked);
        assert_eq!(osk.position, Some(Point::new(10.0, 20.0)));
        assert_eq!(osk.layout.name, "us-wide");
        osk.apply_state(OskState {
            form: OskForm::Split,
            position: None,
        });
        assert_eq!(osk.form, OskForm::Split);
        assert_eq!(osk.position, None);
        assert_eq!(osk.layout.name, "us");
    }

    #[test]
    fn sensitive_input_has_no_alternates() {
        let osk = Osk {
            sensitive: true,
            ..Osk::default()
        };
        let e = OskKeyId {
            layer: 0,
            row: 0,
            column: 2,
        };
        assert!(osk.alternates_for(e).is_empty());
    }

    #[test]
    fn shell_config_application_is_change_driven_and_keeps_user_state() {
        use bevy_ecs::schedule::Schedule;
        let mut world = World::new();
        world.init_resource::<crate::ShellConfig>();
        world.init_resource::<Osk>();
        let mut schedule = Schedule::default();
        schedule.add_systems(apply_shell_config_system);
        let mut config = crate::config::Config::default();
        config.osk.layout = "us-wide".to_owned();
        *world.resource_mut::<crate::ShellConfig>() = crate::ShellConfig(config);
        schedule.run(&mut world);
        assert_eq!(world.resource::<Osk>().layout.name, "us-wide");

        {
            let mut osk = world.resource_mut::<Osk>();
            osk.form = OskForm::Docked;
            osk.choose_layout();
            osk.shift = true;
            osk.layer = 1;
        }
        let config_before = world.resource::<crate::ShellConfig>().0.clone();
        schedule.run(&mut world);
        assert!(world.resource::<Osk>().shift);
        assert_eq!(world.resource::<Osk>().layer, 1);

        let mut config_after = config_before.clone();
        config_after.ui.accent = "#123456".to_owned();
        *world.resource_mut::<crate::ShellConfig>() = crate::ShellConfig(config_after);
        schedule.run(&mut world);
        assert!(world.resource::<Osk>().shift);
        assert_eq!(world.resource::<Osk>().layer, 1);

        let mut osk_config = config_before;
        osk_config.osk.layout = "us".to_owned();
        *world.resource_mut::<crate::ShellConfig>() = crate::ShellConfig(osk_config);
        schedule.run(&mut world);
        assert_eq!(world.resource::<Osk>().layout.name, "us-wide");
        assert_eq!(world.resource::<Osk>().default_layout, "us");
        assert!(!world.resource::<Osk>().shift);
        assert_eq!(world.resource::<Osk>().layer, 0);
    }
}
