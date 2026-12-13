//! Configuration types, defaults and validation for nekoland.
//!
//! The canonical default document lives in `docs/spec/10-config-ipc.md`. Unknown
//! fields are rejected so typos cannot silently fall back to defaults.

use std::{collections::BTreeMap, error::Error as StdError, fmt, path::PathBuf};

use serde::{Deserialize, Serialize};

pub mod scale;

pub use scale::{closest_representable_scale, guess_monitor_scale};

pub const DEFAULT_CONFIG_TOML: &str = include_str!("../../../tests/config/default.toml");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub output: OutputConfig,
    pub input: InputConfig,
    pub gestures: GesturesConfig,
    pub animation: AnimationConfig,
    pub ui: UiConfig,
    pub osk: OskConfig,
    pub virtual_pad: VirtualPadConfig,
    pub power: PowerConfig,
    pub lock: LockConfig,
    pub rotation: RotationConfig,
    pub xwayland: XwaylandConfig,
    /// Keyboard shortcuts. Deserialization merges user entries into
    /// `default_bindings()` (R-CFG-3), so writing one shortcut does not wipe
    /// the defaults.
    #[serde(
        default = "default_bindings",
        deserialize_with = "deserialize_bindings"
    )]
    pub bindings: BTreeMap<String, BindingAction>,
    pub autostart: Vec<Autostart>,
    pub debug: DebugConfig,
    pub window: WindowConfig,
    pub window_rule: Vec<WindowRule>,
    pub env: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            output: OutputConfig::default(),
            input: InputConfig::default(),
            gestures: GesturesConfig::default(),
            animation: AnimationConfig::default(),
            ui: UiConfig::default(),
            osk: OskConfig::default(),
            virtual_pad: VirtualPadConfig::default(),
            power: PowerConfig::default(),
            lock: LockConfig::default(),
            rotation: RotationConfig::default(),
            xwayland: XwaylandConfig::default(),
            bindings: default_bindings(),
            autostart: default_autostart(),
            debug: DebugConfig::default(),
            window: WindowConfig::default(),
            window_rule: Vec::new(),
            env: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    // Output names are dynamic (`internal` or a connector name), so this level
    // cannot reject unknown keys. Validation happens in `validate` instead.
    #[serde(flatten)]
    pub outputs: BTreeMap<String, OutputSettings>,
}

impl Default for OutputConfig {
    fn default() -> Self {
        let mut outputs = BTreeMap::new();
        outputs.insert("internal".to_owned(), OutputSettings::default());
        Self { outputs }
    }
}

impl OutputConfig {
    /// 10 §1: a section named after the output (`internal`, `headless-N`,
    /// connector name) wins over the `internal` catch-all. Headless outputs
    /// call themselves internal but are also addressed by `headless-N`.
    pub fn settings_for(&self, name: &str, internal: bool) -> OutputSettings {
        self.outputs
            .get(name)
            .or_else(|| internal.then(|| self.outputs.get("internal")).flatten())
            .cloned()
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputSettings {
    /// `false` turns this output off (06 §10); disabling the last usable
    /// output is refused at runtime with a warning.
    pub enabled: bool,
    pub scale: Option<f64>,
    pub transform: Transform,
    pub mode: Option<OutputMode>,
    pub position: [i32; 2],
    /// Physical-pixel notch rectangle `[x, y, width, height]` (07 §4). Accepted
    /// and validated but not applied yet; notches are deferred until Asahi
    /// support (plan.md, "推迟到 Asahi 支持…").
    pub notch: Option<[i32; 4]>,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            scale: None,
            transform: Transform::Rotate90,
            mode: None,
            position: [0, 0],
            notch: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Transform {
    #[default]
    Normal,
    #[serde(rename = "90")]
    Rotate90,
    #[serde(rename = "180")]
    Rotate180,
    #[serde(rename = "270")]
    Rotate270,
    Flipped,
    #[serde(rename = "flipped-90")]
    Flipped90,
    #[serde(rename = "flipped-180")]
    Flipped180,
    #[serde(rename = "flipped-270")]
    Flipped270,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
}

impl OutputMode {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let (size, hz) = text
            .split_once('@')
            .ok_or_else(|| ConfigError::InvalidValue {
                field: "output.mode".to_owned(),
                reason: "expected WIDTHxHEIGHT@HZ".to_owned(),
            })?;
        let (width, height) = size
            .split_once('x')
            .ok_or_else(|| ConfigError::InvalidValue {
                field: "output.mode".to_owned(),
                reason: "expected WIDTHxHEIGHT@HZ".to_owned(),
            })?;
        let width = width.parse().map_err(|_| ConfigError::InvalidValue {
            field: "output.mode".to_owned(),
            reason: "invalid width".to_owned(),
        })?;
        let height = height.parse().map_err(|_| ConfigError::InvalidValue {
            field: "output.mode".to_owned(),
            reason: "invalid height".to_owned(),
        })?;
        let refresh = hz.parse::<f64>().map_err(|_| ConfigError::InvalidValue {
            field: "output.mode".to_owned(),
            reason: "invalid refresh rate".to_owned(),
        })?;
        if refresh <= 0.0 {
            return Err(ConfigError::InvalidValue {
                field: "output.mode".to_owned(),
                reason: "refresh rate must be positive".to_owned(),
            });
        }
        Ok(Self {
            width,
            height,
            refresh_mhz: (refresh * 1_000.0).round() as u32,
        })
    }
}

impl fmt::Display for OutputMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}x{}@{:.3}",
            self.width,
            self.height,
            self.refresh_mhz as f64 / 1_000.0
        )
    }
}

impl Serialize for OutputMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for OutputMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct InputConfig {
    pub keyboard: KeyboardConfig,
    pub pointer: PointerConfig,
    pub touchpad: TouchpadConfig,
    pub touchscreen: TouchscreenConfig,
    pub tablet: TabletConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AccelProfile {
    #[default]
    Adaptive,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ClickMethod {
    ButtonAreas,
    #[default]
    Clickfinger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ScrollMethod {
    #[default]
    TwoFinger,
    Edge,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PointerConfig {
    pub accel_speed: f64,
    pub accel_profile: AccelProfile,
    pub natural_scroll: bool,
    pub left_handed: bool,
    pub scroll_factor: f64,
}

impl Default for PointerConfig {
    fn default() -> Self {
        Self {
            accel_speed: 0.0,
            accel_profile: AccelProfile::Adaptive,
            natural_scroll: false,
            left_handed: false,
            scroll_factor: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TouchpadConfig {
    pub tap: bool,
    pub tap_and_drag: bool,
    pub natural_scroll: bool,
    pub dwt: bool,
    pub accel_speed: f64,
    pub accel_profile: AccelProfile,
    pub scroll_factor: f64,
    pub click_method: ClickMethod,
    pub scroll_method: ScrollMethod,
    pub left_handed: bool,
    pub middle_emulation: bool,
}

impl Default for TouchpadConfig {
    fn default() -> Self {
        // Modern laptop defaults: tap to click, tap-and-drag, natural scroll
        // and disable-while-typing on.
        Self {
            tap: true,
            tap_and_drag: true,
            natural_scroll: true,
            dwt: true,
            accel_speed: 0.0,
            accel_profile: AccelProfile::Adaptive,
            scroll_factor: 1.0,
            click_method: ClickMethod::Clickfinger,
            scroll_method: ScrollMethod::TwoFinger,
            left_handed: false,
            middle_emulation: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TouchscreenMode {
    #[default]
    Mixed,
    Touchpad,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeyboardConfig {
    pub rules: String,
    pub model: String,
    pub layout: String,
    pub variant: String,
    pub options: String,
    pub repeat_delay: u32,
    pub repeat_rate: u32,
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        Self {
            rules: String::new(),
            model: String::new(),
            layout: "us".to_owned(),
            variant: String::new(),
            options: String::new(),
            repeat_delay: 400,
            repeat_rate: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TouchscreenConfig {
    pub output: String,
    /// Initial whole-screen touchpad mode (05 §3).
    pub mode: TouchscreenMode,
    pub touchpad_speed: f64,
    pub touchpad_scroll_speed: f64,
    pub touchpad_accel_profile: AccelProfile,
    pub touchpad_natural_scroll: bool,
}

impl Default for TouchscreenConfig {
    fn default() -> Self {
        // The software touchpad keeps the current scroll direction unless
        // natural scrolling is explicitly requested.
        Self {
            output: "internal".to_owned(),
            mode: TouchscreenMode::Mixed,
            touchpad_speed: 1.0,
            touchpad_scroll_speed: 1.0,
            touchpad_accel_profile: AccelProfile::Adaptive,
            touchpad_natural_scroll: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TabletConfig {
    /// Stylus maps to this output (05 §8); falls back to the internal output.
    pub output: String,
}

impl Default for TabletConfig {
    fn default() -> Self {
        Self {
            output: "internal".to_owned(),
        }
    }
}

/// A parsed `[bindings]` key name (R-CFG-4). Syntax only: the keysym itself
/// is checked in the binary, which has xkbcommon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsedKeySpec<'a> {
    /// A bare `Super` or `Logo` binding, dispatched when Super is tapped.
    StandaloneSuper,
    /// Modifiers plus a non-empty key name.
    Combo {
        logo: bool,
        alt: bool,
        ctrl: bool,
        shift: bool,
        key: &'a str,
    },
}

pub fn parse_binding_key(text: &str) -> Result<ParsedKeySpec<'_>, ConfigError> {
    let mut logo = false;
    let mut alt = false;
    let mut ctrl = false;
    let mut shift = false;
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        match part {
            "Super" | "Logo" => {
                if logo {
                    return Err(invalid(
                        "bindings",
                        format!("duplicate modifier in \"{text}\""),
                    ));
                }
                logo = true;
            }
            "Alt" => {
                if alt {
                    return Err(invalid(
                        "bindings",
                        format!("duplicate modifier in \"{text}\""),
                    ));
                }
                alt = true;
            }
            "Ctrl" | "Control" => {
                if ctrl {
                    return Err(invalid(
                        "bindings",
                        format!("duplicate modifier in \"{text}\""),
                    ));
                }
                ctrl = true;
            }
            "Shift" => {
                if shift {
                    return Err(invalid(
                        "bindings",
                        format!("duplicate modifier in \"{text}\""),
                    ));
                }
                shift = true;
            }
            "" => {
                return Err(invalid("bindings", format!("empty key name in \"{text}\"")));
            }
            name => {
                if key.is_some() {
                    return Err(invalid(
                        "bindings",
                        format!("more than one non-modifier key in \"{text}\""),
                    ));
                }
                key = Some(name);
            }
        }
    }
    let Some(key) = key else {
        if logo && !alt && !ctrl && !shift && !text.contains('+') {
            return Ok(ParsedKeySpec::StandaloneSuper);
        }
        return Err(invalid(
            "bindings",
            format!("\"{text}\" has modifiers but no key"),
        ));
    };
    Ok(ParsedKeySpec::Combo {
        logo,
        alt,
        ctrl,
        shift,
        key,
    })
}

/// Minimal zero-dependency wildcard matcher for `[[window_rule]]` (06 §2):
/// `*` matches any run (including empty), `?` matches exactly one character.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut star: Option<usize> = None;
    let mut star_text = 0;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            star_text = t;
        } else if let Some(star) = star {
            p = star + 1;
            star_text += 1;
            t = star_text;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GesturesConfig {
    pub bottom_edge: u32,
    pub top_edge: u32,
    pub right_edge: u32,
    pub pause_min_distance: f64,
    pub pause_speed: f64,
    pub pause_time_ms: u32,
    pub switch_distance: f64,
    pub switch_velocity: f64,
    pub launchpad_open: f64,
    pub launchpad_velocity: f64,
    pub panel_open: f64,
    pub panel_velocity: f64,
    pub four_finger_lock: f64,
    pub four_finger_open: f64,
    pub four_finger_velocity: f64,
    pub long_press_ms: u32,
}

impl Default for GesturesConfig {
    fn default() -> Self {
        Self {
            bottom_edge: 16,
            top_edge: 12,
            right_edge: 12,
            pause_min_distance: 0.08,
            pause_speed: 120.0,
            pause_time_ms: 150,
            switch_distance: 48.0,
            switch_velocity: 600.0,
            launchpad_open: 0.3,
            launchpad_velocity: 800.0,
            panel_open: 0.4,
            panel_velocity: 800.0,
            four_finger_lock: 16.0,
            four_finger_open: 0.3,
            four_finger_velocity: 800.0,
            long_press_ms: 450,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnimationConfig {
    pub stiffness: f64,
    pub damping_ratio: f64,
    pub slowdown: f64,
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self {
            stiffness: 800.0,
            damping_ratio: 1.0,
            slowdown: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    pub font: String,
    pub font_cjk: String,
    pub theme: Theme,
    pub accent: String,
    pub icon_theme: String,
    pub wallpaper: PathBuf,
    pub wallpaper_mode: WallpaperMode,
    pub wallpaper_color: String,
    pub cursor_theme: String,
    pub cursor_size: Option<u32>,
    pub clock_format: String,
    pub size: UiSize,
    pub notification_timeout_ms: u64,
    pub dnd: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            font: "Inter".to_owned(),
            font_cjk: "Noto Sans CJK SC".to_owned(),
            theme: Theme::Dark,
            accent: "#2f6fe0".to_owned(),
            icon_theme: String::new(),
            wallpaper: PathBuf::new(),
            wallpaper_mode: WallpaperMode::Fill,
            wallpaper_color: "#202124".to_owned(),
            cursor_theme: String::new(),
            cursor_size: None,
            clock_format: "%-m月%-d日 %A %H:%M".to_owned(),
            size: UiSize::Auto,
            notification_timeout_ms: 5000,
            dnd: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperMode {
    #[default]
    Fill,
    Fit,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UiSize {
    #[default]
    Auto,
    Compact,
    Comfortable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OskConfig {
    pub mode: OskMode,
    pub layout: String,
    pub height_landscape: f64,
    pub height_portrait: f64,
    pub resize_apps: bool,
    pub long_press_ms: u32,
}

impl Default for OskConfig {
    fn default() -> Self {
        Self {
            mode: OskMode::Auto,
            layout: "us".to_owned(),
            height_landscape: 0.38,
            height_portrait: 0.30,
            resize_apps: false,
            long_press_ms: 350,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OskMode {
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VirtualPadConfig {
    pub enabled: bool,
    pub pad_size: f32,
    pub chord_size: Option<f32>,
    pub touchpad_size: Option<[f32; 2]>,
    pub edge_margin: f32,
    pub bottom_margin: f32,
    pub vertical_gap: f32,
    pub vertical_offset: f32,
    pub pointer_speed: f64,
    pub scroll_speed: f64,
    pub accel_profile: AccelProfile,
    pub natural_scroll: bool,
    pub idle_alpha: f32,
    pub active_alpha: f32,
}

impl VirtualPadConfig {
    /// Effective chord-pad side length (12 §2).
    pub fn chord_size(&self) -> f32 {
        self.chord_size.unwrap_or(self.pad_size)
    }

    /// Effective touchpad `[width, height]` (12 §2).
    pub fn touchpad_size(&self) -> [f32; 2] {
        self.touchpad_size.unwrap_or([self.pad_size, self.pad_size])
    }
}

impl Default for VirtualPadConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            pad_size: 128.0,
            chord_size: None,
            touchpad_size: None,
            edge_margin: 12.0,
            bottom_margin: 28.0,
            vertical_gap: 14.0,
            vertical_offset: 0.0,
            pointer_speed: 1.0,
            scroll_speed: 1.0,
            accel_profile: AccelProfile::Adaptive,
            natural_scroll: false,
            idle_alpha: 0.24,
            active_alpha: 0.58,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PowerConfig {
    pub dim_after: u32,
    pub off_after: u32,
    pub lock_on_off: bool,
    pub suspend_after: u32,
    pub dim_level: f64,
    pub brightness: f64,
    pub menu_hold_ms: u32,
    pub volume_step: f64,
    pub brightness_step: f64,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            dim_after: 0,
            off_after: 0,
            lock_on_off: true,
            suspend_after: 0,
            dim_level: 0.3,
            brightness: 0.8,
            menu_hold_ms: 800,
            volume_step: 0.05,
            brightness_step: 0.05,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct LockConfig {
    pub command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RotationConfig {
    pub auto: bool,
    pub locked: bool,
    pub orientation: Orientation,
}

impl Default for RotationConfig {
    fn default() -> Self {
        Self {
            auto: true,
            locked: false,
            orientation: Orientation::Auto,
        }
    }
}

impl RotationConfig {
    pub fn applies_sensor(&self) -> bool {
        self.auto && self.orientation == Orientation::Auto
    }

    pub fn fixed_transform(&self) -> Option<Transform> {
        match self.orientation {
            Orientation::Auto => None,
            Orientation::Normal => Some(Transform::Normal),
            Orientation::Rotate90 => Some(Transform::Rotate90),
            Orientation::Rotate180 => Some(Transform::Rotate180),
            Orientation::Rotate270 => Some(Transform::Rotate270),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    #[default]
    Auto,
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct XwaylandConfig {
    pub enable: bool,
    pub satellite: String,
}

impl Default for XwaylandConfig {
    fn default() -> Self {
        Self {
            enable: true,
            satellite: "xwayland-satellite".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindowConfig {
    pub default_mode: WindowMode,
    pub decoration: DecorationPolicy,
    pub corner_radius: u32,
}

impl Default for WindowConfig {
    fn default() -> Self {
        // Matches the pre-config hard-coded 10 logical pixels (07 §3.4).
        Self {
            default_mode: WindowMode::Floating,
            decoration: DecorationPolicy::Auto,
            corner_radius: 10,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    #[default]
    Floating,
    Maximized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WindowRuleMode {
    #[default]
    Floating,
    Maximized,
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DecorationPolicy {
    #[default]
    Auto,
    Server,
    Client,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct WindowRule {
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub mode: Option<WindowRuleMode>,
    pub size: Option<[f64; 2]>,
    pub output: Option<String>,
    pub decoration: Option<DecorationPolicy>,
    pub corner_radius: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BuiltinBinding {
    Launchpad,
    WindowList,
    Switcher,
    Close,
    Maximize,
    Restore,
    Fullscreen,
    SnapLeft,
    SnapRight,
    Center,
    PanLeft,
    PanRight,
    PanUp,
    PanDown,
    Lock,
    ToggleOsk,
    ToggleVirtualPad,
    ToggleTouchMode,
    ToggleRotationLock,
    ControlCenter,
    NotificationCenter,
    MoveToNextOutput,
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingAction {
    None,
    Builtin(BuiltinBinding),
    Spawn(Vec<String>),
}

impl Serialize for BindingAction {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            BindingAction::None => serializer.serialize_str("none"),
            BindingAction::Builtin(builtin) => serializer.serialize_str(builtin.name()),
            BindingAction::Spawn(argv) => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("spawn", argv)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for BindingAction {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Table(BTreeMap<String, toml::Value>),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Text(text) => resolve_action_name(&text).map_err(serde::de::Error::custom),
            Raw::Table(table) => {
                let mut keys = table.keys();
                match (keys.next(), keys.next()) {
                    (Some(key), None) if key == "spawn" => {
                        let value = table.into_iter().next().map(|(_, value)| value);
                        let Some(toml::Value::Array(items)) = value else {
                            return Err(serde::de::Error::custom(
                                "spawn must be an array of strings",
                            ));
                        };
                        let argv = items
                            .into_iter()
                            .map(|item| match item {
                                toml::Value::String(text) => Ok(text),
                                _ => Err(serde::de::Error::custom(
                                    "spawn must be an array of strings",
                                )),
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        if argv.is_empty() || argv[0].is_empty() {
                            return Err(serde::de::Error::custom("spawn needs a program name"));
                        }
                        Ok(BindingAction::Spawn(argv))
                    }
                    (Some(_), None) => Err(serde::de::Error::custom(
                        "unknown binding action table; expected { spawn = [...] }",
                    )),
                    (None, _) => Err(serde::de::Error::custom("empty binding action")),
                    _ => Err(serde::de::Error::custom(
                        "a binding action needs exactly one key",
                    )),
                }
            }
        }
    }
}

fn resolve_action_name(text: &str) -> Result<BindingAction, ConfigError> {
    if text == "none" {
        return Ok(BindingAction::None);
    }
    let builtin = BuiltinBinding::deserialize(toml::Value::String(text.to_owned()))
        .map_err(|_| invalid("bindings", format!("unknown binding action \"{text}\"")))?;
    Ok(BindingAction::Builtin(builtin))
}

impl BuiltinBinding {
    pub fn name(&self) -> &'static str {
        match self {
            BuiltinBinding::Launchpad => "launchpad",
            BuiltinBinding::WindowList => "window-list",
            BuiltinBinding::Switcher => "switcher",
            BuiltinBinding::Close => "close",
            BuiltinBinding::Maximize => "maximize",
            BuiltinBinding::Restore => "restore",
            BuiltinBinding::Fullscreen => "fullscreen",
            BuiltinBinding::SnapLeft => "snap-left",
            BuiltinBinding::SnapRight => "snap-right",
            BuiltinBinding::Center => "center",
            BuiltinBinding::PanLeft => "pan-left",
            BuiltinBinding::PanRight => "pan-right",
            BuiltinBinding::PanUp => "pan-up",
            BuiltinBinding::PanDown => "pan-down",
            BuiltinBinding::Lock => "lock",
            BuiltinBinding::ToggleOsk => "toggle-osk",
            BuiltinBinding::ToggleVirtualPad => "toggle-virtual-pad",
            BuiltinBinding::ToggleTouchMode => "toggle-touch-mode",
            BuiltinBinding::ToggleRotationLock => "toggle-rotation-lock",
            BuiltinBinding::ControlCenter => "control-center",
            BuiltinBinding::NotificationCenter => "notification-center",
            BuiltinBinding::MoveToNextOutput => "move-to-next-output",
            BuiltinBinding::VolumeUp => "volume-up",
            BuiltinBinding::VolumeDown => "volume-down",
            BuiltinBinding::Mute => "mute",
            BuiltinBinding::BrightnessUp => "brightness-up",
            BuiltinBinding::BrightnessDown => "brightness-down",
        }
    }
}

impl From<BuiltinBinding> for BindingAction {
    fn from(builtin: BuiltinBinding) -> Self {
        BindingAction::Builtin(builtin)
    }
}

fn deserialize_bindings<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, BindingAction>, D::Error> {
    // R-CFG-3: start from the built-in defaults unless the user clears them
    // with `"*" = "none"`, then overlay the remaining entries. `"none"` values
    // only remove an existing binding and never survive into the result.
    let user: BTreeMap<String, BindingAction> = BTreeMap::deserialize(deserializer)?;
    // R-CFG-4: the syntax check runs here, before `"none"` entries are
    // removed, otherwise `"Super+Retrun" = "none"` would bypass validation.
    for key in user.keys() {
        if key != "*" {
            parse_binding_key(key).map_err(serde::de::Error::custom)?;
        }
    }
    let mut merged = if user
        .get("*")
        .is_some_and(|action| *action == BindingAction::None)
    {
        BTreeMap::new()
    } else {
        if let Some(action) = user.get("*") {
            return Err(serde::de::Error::custom(format!(
                "\"*\" clears all bindings and must be set to \"none\", not {action:?}"
            )));
        }
        default_bindings()
    };
    for (key, action) in user {
        if key == "*" {
            continue;
        }
        match action {
            BindingAction::None => {
                merged.remove(&key);
            }
            action => {
                merged.insert(key, action);
            }
        }
    }
    Ok(merged)
}

fn default_bindings() -> BTreeMap<String, BindingAction> {
    let mut bindings = BTreeMap::new();
    let mut insert = |key: &str, action: BuiltinBinding| {
        bindings.insert(key.to_owned(), BindingAction::Builtin(action));
    };
    insert("Super", BuiltinBinding::Launchpad);
    insert("Super+Space", BuiltinBinding::Launchpad);
    insert("Super+W", BuiltinBinding::WindowList);
    insert("Super+Tab", BuiltinBinding::Switcher);
    insert("Alt+Tab", BuiltinBinding::Switcher);
    insert("Super+Q", BuiltinBinding::Close);
    insert("Super+Up", BuiltinBinding::Maximize);
    insert("Super+Down", BuiltinBinding::Restore);
    insert("Super+Shift+Left", BuiltinBinding::SnapLeft);
    insert("Super+Shift+Right", BuiltinBinding::SnapRight);
    insert("Super+Left", BuiltinBinding::PanLeft);
    insert("Super+Right", BuiltinBinding::PanRight);
    insert("Super+Shift+Up", BuiltinBinding::PanUp);
    insert("Super+Shift+Down", BuiltinBinding::PanDown);
    insert("XF86LaunchA", BuiltinBinding::WindowList);
    insert("XF86LaunchB", BuiltinBinding::Launchpad);
    bindings
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Autostart {
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl Default for Autostart {
    fn default() -> Self {
        Self {
            command: vec!["fcitx5".to_owned(), "-d".to_owned()],
            env: BTreeMap::new(),
        }
    }
}

fn default_autostart() -> Vec<Autostart> {
    vec![Autostart::default()]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DebugConfig {
    pub render_node: String,
    pub linear_buffers: bool,
    pub text_cache_mb: u32,
    pub icon_cache_mb: u32,
    pub child_log: PathBuf,
}

impl Default for DebugConfig {
    fn default() -> Self {
        Self {
            render_node: String::new(),
            linear_buffers: false,
            text_cache_mb: 8,
            icon_cache_mb: 16,
            child_log: PathBuf::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to parse config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid {field}: {reason}")]
    InvalidValue { field: String, reason: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let config: Config = toml::from_str(text)?;
    validate(&config)?;
    Ok(config)
}

pub fn load(path: Option<&std::path::Path>) -> Result<Config, ConfigError> {
    match path {
        Some(path) => parse(&std::fs::read_to_string(path)?),
        None => {
            let Some(path) = default_path() else {
                return Ok(Config::default());
            };
            match std::fs::read_to_string(path) {
                Ok(text) => parse(&text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
                Err(error) => Err(error.into()),
            }
        }
    }
}

pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("nekoland/config.toml"))
}

pub fn validate(config: &Config) -> Result<(), ConfigError> {
    for name in config.output.outputs.keys() {
        validate_output_name(name)?;
    }
    validate_bindings(config)?;
    validate_ui(&config.ui)?;
    validate_input(&config.input)?;
    validate_gestures(&config.gestures)?;
    validate_window(&config.window, &config.window_rule)?;
    validate_env(&config.env, "env")?;
    for (index, entry) in config.autostart.iter().enumerate() {
        if entry.command.is_empty() || entry.command[0].is_empty() {
            return Err(invalid(
                format!("autostart[{index}].command"),
                "must name a program",
            ));
        }
        validate_env(&entry.env, &format!("autostart[{index}].env"))?;
    }
    if config.gestures.bottom_edge > 512 {
        return Err(invalid("gestures.bottom_edge", "must be at most 512"));
    }
    if config.gestures.top_edge > 512 {
        return Err(invalid("gestures.top_edge", "must be at most 512"));
    }
    if config.gestures.right_edge > 512 {
        return Err(invalid("gestures.right_edge", "must be at most 512"));
    }
    for (name, value) in [
        ("animation.stiffness", config.animation.stiffness),
        ("animation.damping_ratio", config.animation.damping_ratio),
        ("animation.slowdown", config.animation.slowdown),
    ] {
        if !value.is_finite() || value <= 0.0 {
            return Err(invalid(name, "must be finite and positive"));
        }
    }
    if !config.osk.height_landscape.is_finite()
        || config.osk.height_landscape <= 0.0
        || config.osk.height_landscape >= 1.0
    {
        return Err(invalid("osk.height_landscape", "must be between 0 and 1"));
    }
    if !config.osk.height_portrait.is_finite()
        || config.osk.height_portrait <= 0.0
        || config.osk.height_portrait >= 1.0
    {
        return Err(invalid("osk.height_portrait", "must be between 0 and 1"));
    }
    validate_virtual_pad(&config.virtual_pad)?;
    if config.power.dim_after > config.power.off_after && config.power.off_after != 0 {
        return Err(invalid(
            "power.dim_after",
            "must not exceed power.off_after",
        ));
    }
    for (name, value) in [
        ("power.brightness", config.power.brightness),
        ("power.dim_level", config.power.dim_level),
    ] {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(invalid(name, "must be between 0 and 1"));
        }
    }
    for (name, value) in [
        ("power.volume_step", config.power.volume_step),
        ("power.brightness_step", config.power.brightness_step),
    ] {
        if !value.is_finite() || value <= 0.0 || value > 0.5 {
            return Err(invalid(name, "must be in (0, 0.5]"));
        }
    }
    for (name, output) in &config.output.outputs {
        if let Some(scale) = output.scale
            && (!(0.5..=4.0).contains(&scale) || (scale * 120.0).fract().abs() > 1e-6)
        {
            return Err(invalid(
                format!("output.{name}.scale"),
                "must be between 0.5 and 4, in 1/120 steps",
            ));
        }
        if let Some([x, y, width, height]) = output.notch
            && (x < 0 || y < 0 || width <= 0 || height <= 0)
        {
            return Err(invalid(
                format!("output.{name}.notch"),
                "must satisfy x >= 0, y >= 0, width > 0, height > 0",
            ));
        }
    }
    Ok(())
}

fn validate_bindings(config: &Config) -> Result<(), ConfigError> {
    for (key, action) in &config.bindings {
        // `"*"` is consumed during deserialization and never survives.
        if key == "*" {
            return Err(invalid("bindings", "\"*\" only accepts \"none\""));
        }
        parse_binding_key(key)?;
        if let BindingAction::Spawn(argv) = action
            && (argv.is_empty() || argv[0].is_empty())
        {
            return Err(invalid(
                format!("bindings.{key}.spawn"),
                "must name a program",
            ));
        }
    }
    Ok(())
}

fn validate_hex_color(field: &str, value: &str) -> Result<(), ConfigError> {
    let Some(hex) = value.strip_prefix('#') else {
        return Err(invalid(field, "expected a #RRGGBB or #RRGGBBAA color"));
    };
    let valid_len = matches!(hex.len(), 6 | 8);
    let valid_digits = hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !valid_len || !valid_digits {
        return Err(invalid(field, "expected a #RRGGBB or #RRGGBBAA color"));
    }
    Ok(())
}

fn validate_ui(ui: &UiConfig) -> Result<(), ConfigError> {
    validate_hex_color("ui.accent", &ui.accent)?;
    validate_hex_color("ui.wallpaper_color", &ui.wallpaper_color)?;
    if let Some(size) = ui.cursor_size
        && !(8..=128).contains(&size)
    {
        return Err(invalid("ui.cursor_size", "must be between 8 and 128"));
    }
    Ok(())
}

fn validate_input(input: &InputConfig) -> Result<(), ConfigError> {
    if input.keyboard.repeat_delay == 0 {
        return Err(invalid("input.keyboard.repeat_delay", "must be positive"));
    }
    if input.keyboard.repeat_rate == 0 {
        return Err(invalid("input.keyboard.repeat_rate", "must be positive"));
    }
    for (section, accel_speed, scroll_factor) in [
        (
            "input.pointer",
            input.pointer.accel_speed,
            input.pointer.scroll_factor,
        ),
        (
            "input.touchpad",
            input.touchpad.accel_speed,
            input.touchpad.scroll_factor,
        ),
    ] {
        if !accel_speed.is_finite() || !(-1.0..=1.0).contains(&accel_speed) {
            return Err(invalid(
                format!("{section}.accel_speed"),
                "must be between -1 and 1",
            ));
        }
        if !scroll_factor.is_finite() || !(0.1..=10.0).contains(&scroll_factor) {
            return Err(invalid(
                format!("{section}.scroll_factor"),
                "must be between 0.1 and 10",
            ));
        }
    }
    for (name, value) in [
        (
            "input.touchscreen.touchpad_speed",
            input.touchscreen.touchpad_speed,
        ),
        (
            "input.touchscreen.touchpad_scroll_speed",
            input.touchscreen.touchpad_scroll_speed,
        ),
    ] {
        if !value.is_finite() || !(0.2..=4.0).contains(&value) {
            return Err(invalid(name, "must be between 0.2 and 4"));
        }
    }
    Ok(())
}

fn validate_gestures(gestures: &GesturesConfig) -> Result<(), ConfigError> {
    for (name, value) in [
        ("bottom_edge", f64::from(gestures.bottom_edge)),
        ("top_edge", f64::from(gestures.top_edge)),
        ("right_edge", f64::from(gestures.right_edge)),
        ("pause_min_distance", gestures.pause_min_distance),
        ("pause_speed", gestures.pause_speed),
        ("pause_time_ms", f64::from(gestures.pause_time_ms)),
        ("switch_distance", gestures.switch_distance),
        ("switch_velocity", gestures.switch_velocity),
        ("launchpad_open", gestures.launchpad_open),
        ("launchpad_velocity", gestures.launchpad_velocity),
        ("panel_open", gestures.panel_open),
        ("panel_velocity", gestures.panel_velocity),
        ("four_finger_lock", gestures.four_finger_lock),
        ("four_finger_open", gestures.four_finger_open),
        ("four_finger_velocity", gestures.four_finger_velocity),
        ("long_press_ms", f64::from(gestures.long_press_ms)),
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(invalid(
                format!("gestures.{name}"),
                "must be finite and non-negative",
            ));
        }
    }
    for (name, value) in [
        ("pause_min_distance", gestures.pause_min_distance),
        ("launchpad_open", gestures.launchpad_open),
        ("panel_open", gestures.panel_open),
        ("four_finger_open", gestures.four_finger_open),
    ] {
        if value <= 0.0 || value > 1.0 {
            return Err(invalid(format!("gestures.{name}"), "must be in (0, 1]"));
        }
    }
    Ok(())
}

fn validate_window(window: &WindowConfig, rules: &[WindowRule]) -> Result<(), ConfigError> {
    if window.corner_radius > 32 {
        return Err(invalid("window.corner_radius", "must be at most 32"));
    }
    for (index, rule) in rules.iter().enumerate() {
        if rule.app_id.is_none() && rule.title.is_none() {
            return Err(invalid(
                format!("window_rule[{index}]"),
                "needs app_id or title",
            ));
        }
        let has_action = rule.mode.is_some()
            || rule.size.is_some()
            || rule.output.is_some()
            || rule.decoration.is_some()
            || rule.corner_radius.is_some();
        if !has_action {
            return Err(invalid(
                format!("window_rule[{index}]"),
                "needs at least one of mode, size, output, decoration, corner_radius",
            ));
        }
        if let Some([width, height]) = rule.size
            && (!width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0)
        {
            return Err(invalid(
                format!("window_rule[{index}].size"),
                "width and height must be positive",
            ));
        }
        if rule.corner_radius.is_some_and(|radius| radius > 32) {
            return Err(invalid(
                format!("window_rule[{index}].corner_radius"),
                "must be at most 32",
            ));
        }
        if let Some(output) = &rule.output {
            validate_output_name(output)?;
        }
    }
    Ok(())
}

fn validate_env(env: &BTreeMap<String, String>, section: &str) -> Result<(), ConfigError> {
    for name in env.keys() {
        if name.is_empty() {
            return Err(invalid(section, "variable names must not be empty"));
        }
        if name.contains('=') || name.contains('\0') {
            return Err(invalid(
                format!("{section}.{name}"),
                "variable names must not contain '=' or NUL",
            ));
        }
        if matches!(
            name.as_str(),
            "WAYLAND_DISPLAY" | "NEKOLAND_SOCKET" | "DISPLAY"
        ) {
            return Err(invalid(
                format!("{section}.{name}"),
                "is managed by the compositor and cannot be overridden",
            ));
        }
    }
    Ok(())
}

fn validate_output_name(name: &str) -> Result<(), ConfigError> {
    // R-CFG-2: `[output.*]` only accepts `internal`, the `headless-N` names
    // `--output` produces, or a DRM connector name such as `DSI-1`,
    // `HDMI-A-1` or `eDP-1`. Anything else is a typo and must be reported
    // instead of being silently treated as an absent output.
    if name == "internal" {
        return Ok(());
    }
    if let Some(index) = name.strip_prefix("headless-") {
        return if index.parse::<u32>().is_ok_and(|value| value >= 1) {
            Ok(())
        } else {
            Err(invalid(
                format!("output.{name}"),
                "headless output indexes start at 1",
            ))
        };
    }
    if is_connector_name(name) {
        return Ok(());
    }
    Err(invalid(
        format!("output.{name}"),
        "unknown output name; expected \"internal\", \"headless-N\" or a connector name",
    ))
}

fn is_connector_name(name: &str) -> bool {
    let Some((interface, rest)) = name.split_once('-') else {
        return false;
    };
    let valid_interface = !interface.is_empty()
        && interface
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_lowercase());
    let mut parts = rest.split('-');
    let Some(port) = parts.next() else {
        return false;
    };
    let valid_port = !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_alphanumeric());
    valid_interface
        && valid_port
        && parts.all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn validate_virtual_pad(vp: &VirtualPadConfig) -> Result<(), ConfigError> {
    if !vp.pad_size.is_finite() || !(88.0..=256.0).contains(&vp.pad_size) {
        return Err(invalid(
            "virtual_pad.pad_size",
            "must be between 88 and 256",
        ));
    }
    if let Some(chord) = vp.chord_size
        && (!chord.is_finite() || !(88.0..=256.0).contains(&chord))
    {
        return Err(invalid(
            "virtual_pad.chord_size",
            "must be between 88 and 256",
        ));
    }
    if let Some([width, height]) = vp.touchpad_size
        && (!width.is_finite()
            || !height.is_finite()
            || !(64.0..=360.0).contains(&width)
            || !(64.0..=360.0).contains(&height))
    {
        return Err(invalid(
            "virtual_pad.touchpad_size",
            "width and height must be between 64 and 360",
        ));
    }
    for (name, value, max) in [
        ("edge_margin", vp.edge_margin, 128.0),
        ("bottom_margin", vp.bottom_margin, 256.0),
        ("vertical_gap", vp.vertical_gap, 128.0),
    ] {
        if !value.is_finite() || !(0.0..=max).contains(&value) {
            return Err(invalid(
                format!("virtual_pad.{name}"),
                format!("must be between 0 and {max}"),
            ));
        }
    }
    for (name, value) in [
        ("pointer_speed", vp.pointer_speed),
        ("scroll_speed", vp.scroll_speed),
    ] {
        if !value.is_finite() || !(0.2..=4.0).contains(&value) {
            return Err(invalid(
                format!("virtual_pad.{name}"),
                "must be between 0.2 and 4",
            ));
        }
    }
    if !vp.idle_alpha.is_finite() || !(0.0..=1.0).contains(&vp.idle_alpha) {
        return Err(invalid("virtual_pad.idle_alpha", "must be between 0 and 1"));
    }
    if !vp.active_alpha.is_finite() || !(0.0..=1.0).contains(&vp.active_alpha) {
        return Err(invalid(
            "virtual_pad.active_alpha",
            "must be between 0 and 1",
        ));
    }
    if vp.idle_alpha > vp.active_alpha {
        return Err(invalid(
            "virtual_pad.idle_alpha",
            "must not exceed virtual_pad.active_alpha",
        ));
    }
    if !vp.vertical_offset.is_finite() {
        return Err(invalid("virtual_pad.vertical_offset", "must be finite"));
    }
    Ok(())
}

fn invalid(field: impl Into<String>, reason: impl Into<String>) -> ConfigError {
    ConfigError::InvalidValue {
        field: field.into(),
        reason: reason.into(),
    }
}

impl From<Box<dyn StdError + Send + Sync>> for ConfigError {
    fn from(error: Box<dyn StdError + Send + Sync>) -> Self {
        ConfigError::InvalidValue {
            field: "config".to_owned(),
            reason: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_default_toml_matches_defaults() {
        let parsed = parse(DEFAULT_CONFIG_TOML).expect("default config must parse");
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn output_settings_prefer_the_output_name_over_the_internal_catch_all() {
        // 06 §10: headless outputs call themselves internal but are also
        // addressed by `headless-N`, so a named section must win.
        let parsed = parse(
            "[output.internal]\nenabled = true\n\n[output.\"headless-2\"]\nenabled = false\n",
        )
        .unwrap();
        assert!(!parsed.output.settings_for("headless-2", true).enabled);
        assert!(parsed.output.settings_for("headless-1", true).enabled);
        assert!(parsed.output.settings_for("DSI-1", false).enabled);
        let parsed = parse("[output.internal]\nenabled = false\n").unwrap();
        assert!(!parsed.output.settings_for("DSI-1", true).enabled);
        assert!(parsed.output.settings_for("DSI-1", false).enabled);
    }

    #[test]
    fn output_section_names_are_validated() {
        for valid in [
            "[output.internal]\n",
            "[output.\"headless-1\"]\n",
            "[output.\"DSI-1\"]\n",
            "[output.\"HDMI-A-1\"]\n",
            "[output.\"eDP-1\"]\n",
        ] {
            parse(valid).unwrap_or_else(|error| panic!("{valid} should parse: {error}"));
        }
        for invalid in [
            "[output.intrnal]\n",
            "[output.dsi1]\n",
            "[output.\"DSI\"]\n",
            "[output.\"headless\"]\n",
            "[output.\"headless-0\"]\n",
        ] {
            let error = parse(invalid).expect_err("unknown output name must fail");
            assert!(matches!(
                error,
                ConfigError::InvalidValue { ref field, .. } if field.starts_with("output.")
            ));
        }
    }

    #[test]
    fn output_notch_is_accepted_and_ignored() {
        let parsed =
            parse("[output.internal]\nnotch = [0, 0, 200, 30]\n").expect("notch must be accepted");
        assert_eq!(
            parsed.output.outputs["internal"].notch,
            Some([0, 0, 200, 30])
        );
    }

    #[test]
    fn custom_bindings_keep_the_defaults() {
        let parsed = parse(
            r#"
[bindings]
"Super+Return" = { spawn = ["foot"] }
"#
            .trim(),
        )
        .expect("custom binding must parse");
        assert_eq!(parsed.bindings.len(), default_bindings().len() + 1);
        assert_eq!(
            parsed.bindings["Super+Q"],
            BindingAction::Builtin(BuiltinBinding::Close)
        );
        assert_eq!(
            parsed.bindings["Super+Return"],
            BindingAction::Spawn(vec!["foot".to_owned()])
        );
    }

    #[test]
    fn none_unbinds_a_single_default() {
        let parsed = parse(
            r#"
[bindings]
"Super+Q" = "none"
"#
            .trim(),
        )
        .expect("none must parse");
        assert_eq!(parsed.bindings.len(), default_bindings().len() - 1);
        assert!(!parsed.bindings.contains_key("Super+Q"));
        assert!(parsed.bindings.contains_key("Super+W"));
        assert!(
            parsed
                .bindings
                .values()
                .all(|action| *action != BindingAction::None),
            "none sentinels must not survive the merge"
        );
    }

    #[test]
    fn star_none_clears_all_defaults() {
        let parsed = parse(
            r#"
[bindings]
"*" = "none"
"Super+Return" = { spawn = ["foot"] }
"#
            .trim(),
        )
        .expect("star none must parse");
        assert_eq!(parsed.bindings.len(), 1);
        assert_eq!(
            parsed.bindings["Super+Return"],
            BindingAction::Spawn(vec!["foot".to_owned()])
        );
        assert!(!parsed.bindings.contains_key("Super+Q"));
    }

    #[test]
    fn star_with_an_action_is_rejected() {
        let error = parse(
            r#"
[bindings]
"*" = "close"
"#
            .trim(),
        )
        .expect_err("star must only clear");
        assert!(
            error.to_string().contains("\"*\""),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn malformed_unbind_keys_still_fail_validation() {
        // R-CFG-4: an unbind entry still has to be a syntactically valid key
        // name; the check runs before `"none"` entries are dropped.
        for text in [
            "[bindings]\n\"Super+\" = \"none\"",
            "[bindings]\n\"Super+Super+Q\" = \"none\"",
            "[bindings]\n\"Super+Q+R\" = \"none\"",
        ] {
            let error = parse(text).expect_err("malformed unbind key must fail");
            assert!(
                error.to_string().contains("bindings"),
                "unexpected error for {text:?}: {error}"
            );
        }
    }

    #[test]
    fn malformed_binding_actions_are_rejected() {
        for text in [
            "[bindings]\n\"Super+Return\" = { spawn = [] }",
            "[bindings]\n\"Super+Return\" = { spawn = [\"\"] }",
            "[bindings]\n\"Super+Return\" = { spawn = \"foot\" }",
            "[bindings]\n\"Super+Return\" = { foo = 1 }",
            "[bindings]\n\"Super+Return\" = { spawn = [\"foot\"], foo = 1 }",
            "[bindings]\n\"Super+Return\" = \"explode\"",
            "[bindings]\n\"Super+Return\" = {}",
        ] {
            parse(text).expect_err("malformed binding action must fail");
        }
    }

    #[test]
    fn new_builtin_actions_parse_and_serialize() {
        for (name, builtin) in [
            ("fullscreen", BuiltinBinding::Fullscreen),
            ("lock", BuiltinBinding::Lock),
            ("toggle-osk", BuiltinBinding::ToggleOsk),
            ("toggle-virtual-pad", BuiltinBinding::ToggleVirtualPad),
            ("toggle-touch-mode", BuiltinBinding::ToggleTouchMode),
            ("toggle-rotation-lock", BuiltinBinding::ToggleRotationLock),
            ("control-center", BuiltinBinding::ControlCenter),
            ("notification-center", BuiltinBinding::NotificationCenter),
            ("move-to-next-output", BuiltinBinding::MoveToNextOutput),
            ("volume-up", BuiltinBinding::VolumeUp),
            ("volume-down", BuiltinBinding::VolumeDown),
            ("mute", BuiltinBinding::Mute),
            ("brightness-up", BuiltinBinding::BrightnessUp),
            ("brightness-down", BuiltinBinding::BrightnessDown),
        ] {
            let parsed = parse(&format!("[bindings]\n\"Super+K\" = \"{name}\"")).unwrap();
            assert_eq!(parsed.bindings["Super+K"], BindingAction::Builtin(builtin));
        }
    }

    #[test]
    fn autostart_env_defaults_to_empty() {
        let parsed = parse(
            r#"
[[autostart]]
command = ["foot"]
"#
            .trim(),
        )
        .expect("autostart without env must parse");
        assert!(parsed.autostart[0].env.is_empty());
        assert_eq!(parsed.autostart[0].command, vec!["foot".to_owned()]);
    }

    #[test]
    fn new_sections_default_matches_the_documented_values() {
        let input = InputConfig::default();
        assert!(input.touchpad.tap);
        assert!(input.touchpad.tap_and_drag);
        assert!(input.touchpad.natural_scroll);
        assert!(input.touchpad.dwt);
        assert_eq!(input.touchpad.click_method, ClickMethod::Clickfinger);
        assert_eq!(input.touchpad.scroll_method, ScrollMethod::TwoFinger);
        assert!(!input.pointer.natural_scroll);
        assert_eq!(input.touchscreen.mode, TouchscreenMode::Mixed);
        assert!(!input.touchscreen.touchpad_natural_scroll);
        assert_eq!(input.tablet.output, "internal");

        let vp = VirtualPadConfig::default();
        assert_eq!(vp.chord_size(), 128.0);
        assert_eq!(vp.touchpad_size(), [128.0, 128.0]);
        assert_eq!(vp.edge_margin, 12.0);
        assert_eq!(vp.bottom_margin, 28.0);
        assert_eq!(vp.vertical_gap, 14.0);
        assert!(!vp.natural_scroll);

        let ui = UiConfig::default();
        assert_eq!(ui.wallpaper_mode, WallpaperMode::Fill);
        assert_eq!(ui.notification_timeout_ms, 5000);
        assert!(!ui.dnd);
        assert_eq!(ui.cursor_size, None);

        let window = WindowConfig::default();
        assert_eq!(window.default_mode, WindowMode::Floating);
        assert_eq!(window.decoration, DecorationPolicy::Auto);
        assert_eq!(window.corner_radius, 10);

        let power = PowerConfig::default();
        assert_eq!(power.volume_step, 0.05);
        assert_eq!(power.brightness_step, 0.05);
        assert!(Config::default().window_rule.is_empty());
        assert!(Config::default().env.is_empty());
    }

    #[test]
    fn partial_sections_keep_their_defaults() {
        let parsed = parse(
            r#"
[input.touchpad]
tap = false
scroll_factor = 2.0

[virtual_pad]
pad_size = 200.0
chord_size = 96.0
touchpad_size = [220.0, 160.0]

[ui]
wallpaper_mode = "fit"
cursor_size = 32
"#
            .trim(),
        )
        .expect("partial sections must parse");
        assert!(!parsed.input.touchpad.tap);
        assert_eq!(parsed.input.touchpad.scroll_factor, 2.0);
        assert!(parsed.input.touchpad.tap_and_drag, "default not kept");
        assert_eq!(parsed.virtual_pad.pad_size, 200.0);
        assert_eq!(parsed.virtual_pad.chord_size(), 96.0);
        assert_eq!(parsed.virtual_pad.touchpad_size(), [220.0, 160.0]);
        assert_eq!(parsed.ui.wallpaper_mode, WallpaperMode::Fit);
        assert_eq!(parsed.ui.cursor_size, Some(32));
        assert_eq!(parsed.ui.notification_timeout_ms, 5000);
    }

    #[test]
    fn window_rules_and_env_parse() {
        let parsed = parse(
            r#"
[env]
MOZ_ENABLE_WAYLAND = "1"

[[window_rule]]
app_id = "org.mozilla.*"
mode = "maximized"

[[window_rule]]
title = "*视频*"
size = [1200.0, 800.0]
output = "internal"
corner_radius = 20
"#
            .trim(),
        )
        .expect("window rules must parse");
        assert_eq!(parsed.env["MOZ_ENABLE_WAYLAND"], "1");
        assert_eq!(parsed.window_rule.len(), 2);
        assert_eq!(parsed.window_rule[0].mode, Some(WindowRuleMode::Maximized));
        assert_eq!(parsed.window_rule[1].size, Some([1200.0, 800.0]));
        assert_eq!(parsed.window_rule[1].corner_radius, Some(20));
    }

    #[test]
    fn binding_key_syntax_is_validated() {
        for valid in ["Super", "Logo", "Super+Q", "Ctrl+Alt+Delete", "Shift+a"] {
            parse_binding_key(valid).unwrap_or_else(|error| panic!("{valid}: {error}"));
        }
        assert_eq!(
            parse_binding_key("Super").unwrap(),
            ParsedKeySpec::StandaloneSuper
        );
        for invalid in [
            "",
            "Super+",
            "+Q",
            "Super+Super+Q",
            "Super+Alt",
            "Super+Shift",
            "Ctrl+Alt",
        ] {
            parse_binding_key(invalid).expect_err("invalid key must fail");
        }
    }

    #[test]
    fn invalid_binding_keys_are_reported_by_validate() {
        for text in [
            "[bindings]\n\"Super+\" = \"close\"",
            "[bindings]\n\"Super+Super+Q\" = \"close\"",
            "[bindings]\n\"\" = \"close\"",
        ] {
            parse(text).expect_err("invalid binding key must fail");
        }
        let parsed = parse("[bindings]\n\"Super\" = \"none\"").unwrap();
        assert!(!parsed.bindings.contains_key("Super"));
    }

    #[test]
    fn colors_and_cursor_size_are_validated() {
        for color in ["#2f6fe0", "#2f6fe0ff"] {
            parse(&format!("[ui]\naccent = \"{color}\"")).unwrap();
        }
        for color in ["2f6fe0", "#fff", "#2f6fe", "#gggggg"] {
            parse(&format!("[ui]\naccent = \"{color}\"")).expect_err("invalid color");
        }
        parse("[ui]\ncorner = 1").expect_err("unknown field");
        parse("[ui]\ncursor_size = 8").unwrap();
        parse("[ui]\ncursor_size = 128").unwrap();
        for size in [7, 129] {
            parse(&format!("[ui]\ncursor_size = {size}")).expect_err("invalid cursor size");
        }
    }

    #[test]
    fn numeric_ranges_are_validated() {
        for text in [
            "[animation]\nslowdown = 0.0",
            "[animation]\nslowdown = -1.0",
            "[animation]\nslowdown = NaN",
            "[power]\ndim_level = 1.5",
            "[power]\nvolume_step = 0.6",
            "[power]\nvolume_step = 0.0",
            "[power]\nbrightness_step = -0.1",
            "[input.keyboard]\nrepeat_delay = 0",
            "[input.keyboard]\nrepeat_rate = 0",
            "[input.pointer]\naccel_speed = 1.5",
            "[input.pointer]\nscroll_factor = 0.05",
            "[input.touchpad]\naccel_speed = -1.5",
            "[input.touchpad]\nscroll_factor = 11.0",
            "[input.touchscreen]\ntouchpad_speed = 0.1",
            "[input.touchscreen]\ntouchpad_scroll_speed = 5.0",
            "[gestures]\npause_speed = -1.0",
            "[gestures]\nlaunchpad_open = 0.0",
            "[gestures]\npanel_open = 1.5",
            "[output.internal]\nnotch = [-1, 0, 10, 10]",
            "[output.internal]\nnotch = [0, 0, 0, 10]",
            "[[autostart]]\ncommand = []",
            "[[autostart]]\ncommand = [\"\"]",
            "[window]\ncorner_radius = 33",
            "[[window_rule]]\nmode = \"maximized\"",
            "[[window_rule]]\napp_id = \"x\"",
            "[[window_rule]]\napp_id = \"x\"\nsize = [0.0, 100.0]",
            "[[window_rule]]\napp_id = \"x\"\ncorner_radius = 33",
            "[env]\n\"A=B\" = \"1\"",
        ] {
            parse(text).expect_err("invalid value must fail");
        }
    }

    #[test]
    fn env_cannot_override_compositor_variables() {
        for name in ["WAYLAND_DISPLAY", "NEKOLAND_SOCKET", "DISPLAY"] {
            let error = parse(&format!("[env]\n{name} = \"x\""))
                .expect_err("compositor variable must be protected");
            assert!(
                error.to_string().contains(name),
                "unexpected error: {error}"
            );
        }
    }

    #[test]
    fn glob_match_supports_star_and_question() {
        for (pattern, text, expected) in [
            ("", "", true),
            ("", "a", false),
            ("*", "", true),
            ("*", "anything", true),
            ("org.mozilla.*", "org.mozilla.firefox", true),
            ("org.mozilla.*", "org.chromium", false),
            ("*视频*", "在线视频播放器", true),
            ("*视频*", "", false),
            ("**a**", "a", true),
            ("a*b", "axxb", true),
            ("a*b", "axx", false),
            ("a?c", "abc", true),
            ("a?c", "ac", false),
            ("??", "中A", true),
            ("exact", "exact", true),
            ("exact", "exactly", false),
        ] {
            assert_eq!(glob_match(pattern, text), expected, "{pattern} vs {text}");
        }
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let error = parse("not_a_real_option = true").expect_err("unknown field must fail");
        assert!(matches!(error, ConfigError::Parse(_)));
    }

    #[test]
    fn output_mode_round_trip() {
        let mode = OutputMode::parse("1920x1200@60").unwrap();
        assert_eq!(mode.width, 1920);
        assert_eq!(mode.height, 1200);
        assert_eq!(mode.refresh_mhz, 60_000);
    }

    #[test]
    fn all_outputs_default_to_landscape() {
        let config = Config::default();
        assert_eq!(
            config.output.outputs["internal"].transform,
            Transform::Rotate90
        );
        assert_eq!(OutputSettings::default().transform, Transform::Rotate90);
    }

    #[test]
    fn invalid_output_scale_is_reported() {
        let error = parse(
            r#"
[output.internal]
scale = 1.01
"#
            .trim(),
        )
        .expect_err("invalid scale must fail");
        assert!(matches!(
            error,
            ConfigError::InvalidValue { ref field, .. } if field == "output.internal.scale"
        ));
    }

    #[test]
    fn osk_defaults_follow_the_spec() {
        let osk = OskConfig::default();
        assert_eq!(osk.mode, OskMode::Auto);
        assert_eq!(osk.layout, "us");
        assert_eq!(osk.height_landscape, 0.38);
        assert_eq!(osk.height_portrait, 0.30);
        assert!(!osk.resize_apps);
        assert_eq!(osk.long_press_ms, 350);
    }

    #[test]
    fn osk_section_parses_and_keeps_defaults_for_missing_fields() {
        let parsed = parse(
            r#"
[osk]
resize_apps = true
long_press_ms = 500
"#
            .trim(),
        )
        .expect("osk section must parse");
        assert!(parsed.osk.resize_apps);
        assert_eq!(parsed.osk.long_press_ms, 500);
        assert_eq!(parsed.osk.height_landscape, 0.38);
        assert_eq!(parsed.osk.height_portrait, 0.30);
        assert_eq!(parsed.osk.layout, "us");
    }

    #[test]
    fn invalid_osk_heights_are_reported() {
        for value in ["0.0", "1.0", "-0.2", "1.2"] {
            let text = format!("[osk]\nheight_landscape = {value}");
            let error = parse(&text).expect_err("invalid OSK height must fail");
            assert!(matches!(
                error,
                ConfigError::InvalidValue { ref field, .. } if field == "osk.height_landscape"
            ));
            let text = format!("[osk]\nheight_portrait = {value}");
            let error = parse(&text).expect_err("invalid OSK height must fail");
            assert!(matches!(
                error,
                ConfigError::InvalidValue { ref field, .. } if field == "osk.height_portrait"
            ));
        }
        for value in ["NaN", "inf", "-inf"] {
            let text = format!("[osk]\nheight_landscape = {value}");
            parse(&text).expect_err("non-finite OSK height must fail");
            let text = format!("[osk]\nheight_portrait = {value}");
            parse(&text).expect_err("non-finite OSK height must fail");
        }
    }

    #[test]
    fn virtual_pad_defaults_and_validation() {
        let vp = VirtualPadConfig::default();
        assert!(!vp.enabled);
        assert_eq!(vp.pad_size, 128.0);
        assert_eq!(vp.idle_alpha, 0.24);
        assert_eq!(vp.active_alpha, 0.58);
        assert_eq!(vp.vertical_offset, 0.0);

        let parsed = parse("[virtual_pad]\nenabled = true\npad_size = 140.0\n").unwrap();
        assert!(parsed.virtual_pad.enabled);
        assert_eq!(parsed.virtual_pad.pad_size, 140.0);
        assert_eq!(parsed.virtual_pad.idle_alpha, 0.24);

        for bad in [
            "[virtual_pad]\npad_size = 64.0",
            "[virtual_pad]\npad_size = 300.0",
            "[virtual_pad]\nchord_size = 64.0",
            "[virtual_pad]\ntouchpad_size = [32.0, 200.0]",
            "[virtual_pad]\nedge_margin = -1.0",
            "[virtual_pad]\nbottom_margin = 300.0",
            "[virtual_pad]\nvertical_gap = 200.0",
            "[virtual_pad]\npointer_speed = 0.1",
            "[virtual_pad]\nscroll_speed = 5.0",
            "[virtual_pad]\nidle_alpha = -0.1",
            "[virtual_pad]\nactive_alpha = 1.2",
            "[virtual_pad]\nidle_alpha = 0.7\nactive_alpha = 0.5",
            "[virtual_pad]\nvertical_offset = inf",
        ] {
            parse(bad).expect_err("invalid virtual_pad config must fail");
        }
    }
}
