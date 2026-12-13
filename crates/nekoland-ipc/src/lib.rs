//! IPC wire types shared by the compositor and `nekoland msg`.
//!
//! The protocol is one JSON object per line over a Unix socket. Requests carry
//! an `id`; responses echo it. A response has either `ok` or `err`.

use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub cmd: Command,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Command {
    Version,
    Outputs,
    Windows,
    Focus {
        #[serde(rename = "window")]
        id: u64,
    },
    Close {
        #[serde(rename = "window")]
        id: u64,
    },
    Spawn {
        argv: Vec<String>,
    },
    Stage(StageCommand),
    Launchpad {
        action: LaunchpadCommand,
    },
    MoveWindow {
        #[serde(rename = "window")]
        id: u64,
        output: String,
    },
    Rotate {
        output: String,
        transform: TransformArg,
    },
    RotationLock {
        on: bool,
    },
    Osk(OskCommand),
    VirtualPad(VirtualPadCommand),
    Screenshot(ScreenshotCommand),
    Stats,
    ReloadConfig,
    Quit,
    Inject(InjectCommand),
    ClockAdvance {
        ms: u64,
    },
    Dump,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum StageCommand {
    Canvas,
    Overview,
    Single {
        #[serde(rename = "window")]
        id: u64,
    },
    Split {
        first: u64,
        second: u64,
        ratio: Option<SplitRatio>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaunchpadCommand {
    Show,
    Hide,
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SplitRatio {
    #[serde(rename = "1/3")]
    Third,
    #[serde(rename = "1/2")]
    Half,
    #[serde(rename = "2/3")]
    TwoThirds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransformArg {
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "90")]
    Rotate90,
    #[serde(rename = "180")]
    Rotate180,
    #[serde(rename = "270")]
    Rotate270,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OskCommand {
    Show,
    Hide,
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VirtualPadCommand {
    Show,
    Hide,
    Toggle,
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenshotCommand {
    pub output: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "device", rename_all = "kebab-case")]
pub enum InjectCommand {
    Touch(TouchCommand),
    Key(KeyCommand),
    Pointer(PointerCommand),
    Tablet(TabletCommand),
    Switch(SwitchCommand),
    Sensor(SensorCommand),
    PowerButton(PowerButtonCommand),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum TouchCommand {
    Down {
        slot: u32,
        x: f64,
        y: f64,
    },
    Motion {
        slot: u32,
        x: f64,
        y: f64,
    },
    Up {
        slot: u32,
    },
    Frame,
    Cancel,
    DownOn {
        output: Option<String>,
        slot: u32,
        x: f64,
        y: f64,
    },
    MotionOn {
        output: Option<String>,
        slot: u32,
        x: f64,
        y: f64,
    },
    UpOn {
        output: Option<String>,
        slot: u32,
    },
    FrameOn {
        output: Option<String>,
    },
    CancelOn {
        output: Option<String>,
    },
    CancelAll,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum KeyCommand {
    Press { key: String },
    Release { key: String },
    Tap { key: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "kebab-case")]
pub enum PointerCommand {
    Motion {
        x: f64,
        y: f64,
    },
    Button {
        button: String,
        action: ButtonAction,
    },
    Axis {
        dx: f64,
        dy: f64,
    },
    SwipeBegin {
        fingers: u32,
    },
    SwipeUpdate {
        dx: f64,
        dy: f64,
    },
    SwipeEnd,
    SwipeCancel,
    SwipeBeginOn {
        output: Option<String>,
        fingers: u32,
    },
    MotionOn {
        output: Option<String>,
        x: f64,
        y: f64,
    },
    ButtonOn {
        output: Option<String>,
        button: String,
        action: ButtonAction,
    },
    AxisOn {
        output: Option<String>,
        dx: f64,
        dy: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum TabletCommand {
    ProximityIn {
        x: f64,
        y: f64,
    },
    Motion {
        x: f64,
        y: f64,
        pressure: f64,
        tilt_x: f64,
        tilt_y: f64,
    },
    TipDown,
    TipUp,
    Button {
        button: u32,
        pressed: bool,
    },
    ProximityOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ButtonAction {
    Press,
    Release,
    Tap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum SwitchCommand {
    TabletMode { on: bool },
    Lid { closed: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum SensorCommand {
    Orientation { value: SensorOrientation },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SensorOrientation {
    Normal,
    BottomUp,
    LeftUp,
    RightUp,
    Undefined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum PowerButtonCommand {
    Press,
    Release,
    Tap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    #[serde(flatten)]
    pub result: ResponseResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResponseResult {
    Ok(serde_json::Value),
    Err(String),
}

impl Response {
    pub fn ok(id: u64, value: impl Serialize) -> Self {
        Self {
            id,
            result: ResponseResult::Ok(
                serde_json::to_value(value).unwrap_or(serde_json::Value::Null),
            ),
        }
    }

    pub fn empty(id: u64) -> Self {
        Self::ok(id, serde_json::Value::Null)
    }

    pub fn err(id: u64, message: impl Into<String>) -> Self {
        Self {
            id,
            result: ResponseResult::Err(message.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    pub name: String,
    pub make: String,
    pub model: String,
    pub size_mm: (u32, u32),
    pub internal: bool,
    /// Whether `[output.*].enabled` keeps this output active (06 §10).
    pub enabled: bool,
    pub mode: String,
    pub scale: f64,
    pub transform: String,
    pub work_area: Rect,
    pub stage: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub output: String,
    pub rect: Rect,
    pub states: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_array(values: [i32; 4]) -> Self {
        Self::new(values[0], values[1], values[2], values[3])
    }

    pub fn to_array(self) -> [i32; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameStats {
    pub rendered: u64,
    pub skipped: u64,
    pub cpu_us_avg: u64,
    pub cpu_us_max: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThreadStats {
    #[serde(default)]
    pub tid: u32,
    pub name: String,
    pub voluntary_ctxt_switches: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub loop_iterations: u64,
    #[serde(default)]
    pub layout_updates: u64,
    pub armed_timers: Vec<String>,
    pub registered_timers: usize,
    pub timer_registration_total: u64,
    pub frames: std::collections::BTreeMap<String, FrameStats>,
    pub rss_kb: u64,
    pub threads: Vec<ThreadStats>,
}

pub fn encode_line<T: Serialize>(value: &T) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    line.push(b'\n');
    Ok(line)
}

pub fn decode_line<T: for<'de> Deserialize<'de>>(line: &str) -> Result<T, serde_json::Error> {
    serde_json::from_str(line)
}

pub fn write_line<W: Write, T: Serialize>(writer: &mut W, value: &T) -> io::Result<()> {
    writer.write_all(&encode_line(value)?)
}

pub fn read_line<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut line = String::new();
    let read = reader.read_line(&mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    Ok(Some(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip() {
        let request = Request {
            id: 7,
            cmd: Command::Screenshot(ScreenshotCommand {
                output: Some("headless-1".to_owned()),
                path: "/tmp/shot.png".to_owned(),
            }),
        };
        let line = encode_line(&request).unwrap();
        let decoded: Request = decode_line(std::str::from_utf8(&line).unwrap().trim()).unwrap();
        assert_eq!(decoded, request);
    }

    #[test]
    fn error_response_shape() {
        let response = Response::err(2, "no such window");
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(json, r#"{"id":2,"err":"no such window"}"#);
    }

    #[test]
    fn ok_response_uses_ok_key() {
        let response = Response::ok(3, 42);
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(json, r#"{"id":3,"ok":42}"#);
    }

    #[test]
    fn inject_touch_shape() {
        let command = Command::Inject(InjectCommand::Touch(TouchCommand::Down {
            slot: 0,
            x: 640.0,
            y: 799.0,
        }));
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(
            json,
            r#"{"cmd":"inject","device":"touch","action":"down","slot":0,"x":640.0,"y":799.0}"#
        );
    }
}
