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
    if config.gestures.bottom_edge > 512 {
        return Err(invalid("gestures.bottom_edge", "must be at most 512"));
    }
    if config.gestures.top_edge > 512 {
        return Err(invalid("gestures.top_edge", "must be at most 512"));
    }
    if config.gestures.right_edge > 512 {
        return Err(invalid("gestures.right_edge", "must be at most 512"));
    }
    if config.animation.stiffness <= 0.0 {
        return Err(invalid("animation.stiffness", "must be positive"));
    }
    if config.animation.damping_ratio <= 0.0 {
        return Err(invalid("animation.damping_ratio", "must be positive"));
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
    if !(0.0..=1.0).contains(&config.power.brightness) {
        return Err(invalid("power.brightness", "must be between 0 and 1"));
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
