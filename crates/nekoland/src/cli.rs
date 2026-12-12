use std::{env, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Auto,
    Headless,
    Tty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputSpec {
    pub size_px: (u32, u32),
    pub refresh_mhz: u32,
    pub scale: f64,
    pub touch: bool,
}

impl OutputSpec {
    pub fn parse(input: &str) -> Result<Self, String> {
        let (size, rest) = input
            .split_once('@')
            .ok_or_else(|| "output must be WIDTHxHEIGHT@HZ[:SCALE][:touch]".to_owned())?;
        let (width, height) = size
            .split_once('x')
            .ok_or_else(|| "output must be WIDTHxHEIGHT@HZ[:SCALE][:touch]".to_owned())?;
        let mut iter = rest.split(':');
        let hz: f64 = iter
            .next()
            .unwrap_or_default()
            .parse()
            .map_err(|_| "invalid refresh rate".to_owned())?;
        let mut scale = 1.0;
        let mut touch = false;
        for part in iter {
            if part == "touch" {
                touch = true;
            } else if part.is_empty() {
                return Err("empty output option".to_owned());
            } else {
                scale = part
                    .parse::<f64>()
                    .map_err(|_| "invalid scale".to_owned())?;
            }
        }
        let width = width.parse().map_err(|_| "invalid width".to_owned())?;
        let height = height.parse().map_err(|_| "invalid height".to_owned())?;
        if width == 0 || height == 0 || hz <= 0.0 || scale <= 0.0 {
            return Err("width, height, refresh and scale must be positive".to_owned());
        }
        Ok(Self {
            size_px: (width, height),
            refresh_mhz: (hz * 1_000.0).round() as u32,
            scale,
            touch,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockKind {
    Real,
    Manual,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub backend: BackendKind,
    pub config: Option<PathBuf>,
    pub outputs: Vec<OutputSpec>,
    pub clock: ClockKind,
    pub debug_ipc: bool,
    pub socket: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            backend: BackendKind::Auto,
            config: None,
            outputs: vec![OutputSpec {
                size_px: (1280, 800),
                refresh_mhz: 60_000,
                scale: 1.0,
                touch: false,
            }],
            clock: ClockKind::Real,
            debug_ipc: false,
            socket: None,
        }
    }
}

impl Options {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter().peekable();
        let mut saw_output = false;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--backend" => {
                    let value = args.next().ok_or("--backend needs a value")?;
                    options.backend = match value.as_str() {
                        "auto" => BackendKind::Auto,
                        "headless" => BackendKind::Headless,
                        "tty" => BackendKind::Tty,
                        _ => return Err(format!("unknown backend {value}")),
                    };
                }
                "--config" => {
                    options.config =
                        Some(PathBuf::from(args.next().ok_or("--config needs a path")?));
                }
                "--output" => {
                    let spec = OutputSpec::parse(&args.next().ok_or("--output needs a value")?)?;
                    if !saw_output {
                        options.outputs.clear();
                        saw_output = true;
                    }
                    options.outputs.push(spec);
                }
                "--clock" => {
                    let value = args.next().ok_or("--clock needs a value")?;
                    options.clock = match value.as_str() {
                        "real" => ClockKind::Real,
                        "manual" => ClockKind::Manual,
                        _ => return Err(format!("unknown clock {value}")),
                    };
                }
                "--debug-ipc" => options.debug_ipc = true,
                "--socket" => {
                    options.socket = Some(args.next().ok_or("--socket needs a name")?);
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        Ok(options)
    }
}

pub fn default_socket_name() -> Option<String> {
    env::var("WAYLAND_DISPLAY").ok()
}

pub fn resolve_backend(kind: BackendKind) -> Result<BackendKind, String> {
    match kind {
        BackendKind::Tty => Ok(BackendKind::Tty),
        BackendKind::Auto => Ok(BackendKind::Tty),
        BackendKind::Headless => Ok(BackendKind::Headless),
    }
}

pub fn validate_config(args: Vec<String>) -> anyhow::Result<()> {
    if args.len() > 1 {
        anyhow::bail!("usage: nekoland validate-config [PATH]");
    }
    let path = args.first().map(PathBuf::from);
    let config = nekoland_config::load(path.as_deref())?;
    crate::bridge::validate_runtime_bindings(&config).map_err(anyhow::Error::msg)?;
    println!("valid\n{config:#?}");
    Ok(())
}

pub fn msg(args: Vec<String>) -> anyhow::Result<()> {
    let (command, json) = parse_msg_args(&args)?;
    let socket = std::env::var_os("NEKOLAND_SOCKET")
        .map(PathBuf::from)
        .or_else(|| {
            let display = std::env::var_os("WAYLAND_DISPLAY")?;
            let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
            Some(
                PathBuf::from(runtime).join(format!("nekoland-{}.sock", display.to_string_lossy())),
            )
        })
        .ok_or_else(|| anyhow::anyhow!("NEKOLAND_SOCKET and WAYLAND_DISPLAY are unset"))?;

    let request = nekoland_ipc::Request {
        id: 1,
        cmd: command,
    };
    let mut stream = std::os::unix::net::UnixStream::connect(&socket)?;
    nekoland_ipc::write_line(&mut stream, &request)?;
    let response = nekoland_ipc::read_line(&mut std::io::BufReader::new(stream))?
        .ok_or_else(|| anyhow::anyhow!("compositor closed the connection"))?;
    let response: nekoland_ipc::Response = nekoland_ipc::decode_line(&response)?;
    if json {
        println!("{}", serde_json::to_string(&response)?);
        return Ok(());
    }
    match response.result {
        nekoland_ipc::ResponseResult::Ok(value) => {
            if !value.is_null() {
                println!("{}", serde_json::to_string_pretty(&value)?);
            }
        }
        nekoland_ipc::ResponseResult::Err(message) => anyhow::bail!("{message}"),
    }
    Ok(())
}

fn parse_inject(rest: &[String]) -> anyhow::Result<nekoland_ipc::Command> {
    use nekoland_ipc::{Command, InjectCommand};
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    match arg(1)? {
        "touch" => parse_touch(rest, arg(2)?),
        "key" => parse_key(rest, arg(2)?),
        "pointer" => parse_pointer(rest, arg(2)?),
        "tablet" => parse_tablet(rest, arg(2)?),
        "switch" => parse_switch(rest, arg(2)?),
        "sensor" => parse_sensor(rest, arg(2)?),
        "power-button" => Ok(Command::Inject(InjectCommand::PowerButton(
            parse_power_action(arg(2)?)?,
        ))),
        other => anyhow::bail!("unknown inject device {other}"),
    }
}

fn parse_touch(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand};
    let output = output_flag(rest);
    Ok(match action {
        "down" if output.is_some() => {
            Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::DownOn {
                output: output.clone(),
                slot: arg(3)?.parse()?,
                x: arg(4)?.parse()?,
                y: arg(5)?.parse()?,
            }))
        }
        "down" => Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::Down {
            slot: arg(3)?.parse()?,
            x: arg(4)?.parse()?,
            y: arg(5)?.parse()?,
        })),
        _ => return parse_touch_motion(rest, action),
    })
}

fn parse_touch_motion(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand};
    let output = output_flag(rest);
    Ok(match action {
        "motion" if output.is_some() => {
            Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::MotionOn {
                output: output.clone(),
                slot: arg(3)?.parse()?,
                x: arg(4)?.parse()?,
                y: arg(5)?.parse()?,
            }))
        }
        "motion" => Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::Motion {
            slot: arg(3)?.parse()?,
            x: arg(4)?.parse()?,
            y: arg(5)?.parse()?,
        })),
        "up" if output.is_some() => {
            Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::UpOn {
                output: output.clone(),
                slot: arg(3)?.parse()?,
            }))
        }
        "up" => Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::Up {
            slot: arg(3)?.parse()?,
        })),
        "frame" if output.is_some() => {
            Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::FrameOn {
                output: output.clone(),
            }))
        }
        "frame" => Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::Frame)),
        "cancel" if output.is_some() => {
            Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::CancelOn {
                output: output.clone(),
            }))
        }
        "cancel" => Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::CancelAll)),
        "cancel-all" => {
            Command::Inject(InjectCommand::Touch(nekoland_ipc::TouchCommand::CancelAll))
        }
        other => anyhow::bail!("unknown touch action {other}"),
    })
}

fn parse_key(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand, KeyCommand};
    let key = arg(3)?.to_owned();
    Ok(match action {
        "press" => Command::Inject(InjectCommand::Key(KeyCommand::Press { key })),
        "release" => Command::Inject(InjectCommand::Key(KeyCommand::Release { key })),
        "tap" => Command::Inject(InjectCommand::Key(KeyCommand::Tap { key })),
        other => anyhow::bail!("unknown key action {other}"),
    })
}

fn parse_pointer(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand, PointerCommand};
    let output = output_flag(rest);
    Ok(match action {
        "motion" if output.is_some() => {
            Command::Inject(InjectCommand::Pointer(PointerCommand::MotionOn {
                output: output.clone(),
                x: arg(3)?.parse()?,
                y: arg(4)?.parse()?,
            }))
        }
        "motion" => Command::Inject(InjectCommand::Pointer(PointerCommand::Motion {
            x: arg(3)?.parse()?,
            y: arg(4)?.parse()?,
        })),
        "button" if output.is_some() => {
            Command::Inject(InjectCommand::Pointer(PointerCommand::ButtonOn {
                output: output.clone(),
                button: arg(3)?.to_owned(),
                action: match arg(4)? {
                    "press" => nekoland_ipc::ButtonAction::Press,
                    "release" => nekoland_ipc::ButtonAction::Release,
                    "tap" => nekoland_ipc::ButtonAction::Tap,
                    other => anyhow::bail!("unknown button action {other}"),
                },
            }))
        }
        "button" => Command::Inject(InjectCommand::Pointer(PointerCommand::Button {
            button: arg(3)?.to_owned(),
            action: match arg(4)? {
                "press" => nekoland_ipc::ButtonAction::Press,
                "release" => nekoland_ipc::ButtonAction::Release,
                "tap" => nekoland_ipc::ButtonAction::Tap,
                other => anyhow::bail!("unknown button action {other}"),
            },
        })),
        _ => return parse_pointer_axis(rest, action),
    })
}

fn parse_pointer_axis(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand, PointerCommand};
    let output = output_flag(rest);
    Ok(match action {
        "axis" if output.is_some() => {
            Command::Inject(InjectCommand::Pointer(PointerCommand::AxisOn {
                output: output.clone(),
                dx: arg(3)?.parse()?,
                dy: arg(4)?.parse()?,
            }))
        }
        "axis" => Command::Inject(InjectCommand::Pointer(PointerCommand::Axis {
            dx: arg(3)?.parse()?,
            dy: arg(4)?.parse()?,
        })),
        "swipe-begin" if output.is_some() => {
            Command::Inject(InjectCommand::Pointer(PointerCommand::SwipeBeginOn {
                output: output.clone(),
                fingers: arg(3)?.parse()?,
            }))
        }
        "swipe-begin" => Command::Inject(InjectCommand::Pointer(PointerCommand::SwipeBegin {
            fingers: arg(3)?.parse()?,
        })),
        "swipe-update" => Command::Inject(InjectCommand::Pointer(PointerCommand::SwipeUpdate {
            dx: arg(3)?.parse()?,
            dy: arg(4)?.parse()?,
        })),
        "swipe-end" => Command::Inject(InjectCommand::Pointer(PointerCommand::SwipeEnd)),
        "swipe-cancel" => Command::Inject(InjectCommand::Pointer(PointerCommand::SwipeCancel)),
        other => anyhow::bail!("unknown pointer action {other}"),
    })
}

fn output_flag(rest: &[String]) -> Option<String> {
    rest.iter().enumerate().find_map(|(index, value)| {
        if value == "--output" {
            rest.get(index + 1).cloned()
        } else {
            value
                .strip_prefix("--output=")
                .map(|output| output.to_owned())
        }
    })
}

fn parse_tablet(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand, TabletCommand};
    Ok(match action {
        "proximity-in" => Command::Inject(InjectCommand::Tablet(TabletCommand::ProximityIn {
            x: arg(3)?.parse()?,
            y: arg(4)?.parse()?,
        })),
        "motion" => Command::Inject(InjectCommand::Tablet(TabletCommand::Motion {
            x: arg(3)?.parse()?,
            y: arg(4)?.parse()?,
            pressure: arg(5)?.parse()?,
            tilt_x: arg(6)?.parse()?,
            tilt_y: arg(7)?.parse()?,
        })),
        "tip-down" => Command::Inject(InjectCommand::Tablet(TabletCommand::TipDown)),
        "tip-up" => Command::Inject(InjectCommand::Tablet(TabletCommand::TipUp)),
        "button" => Command::Inject(InjectCommand::Tablet(TabletCommand::Button {
            button: arg(3)?.parse()?,
            pressed: match arg(4)? {
                "press" => true,
                "release" => false,
                other => anyhow::bail!("tablet button expects press/release, got {other}"),
            },
        })),
        "proximity-out" => Command::Inject(InjectCommand::Tablet(TabletCommand::ProximityOut)),
        other => anyhow::bail!("unknown tablet action {other}"),
    })
}

fn parse_switch(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand};
    Ok(match action {
        "tablet-mode" => Command::Inject(InjectCommand::Switch(
            nekoland_ipc::SwitchCommand::TabletMode {
                on: match arg(3)? {
                    "on" => true,
                    "off" => false,
                    other => anyhow::bail!("tablet-mode expects on/off, got {other}"),
                },
            },
        )),
        "lid" => Command::Inject(InjectCommand::Switch(nekoland_ipc::SwitchCommand::Lid {
            closed: match arg(3)? {
                "open" => false,
                "closed" => true,
                other => anyhow::bail!("lid expects open/closed, got {other}"),
            },
        })),
        other => anyhow::bail!("unknown switch action {other}"),
    })
}

fn parse_sensor(rest: &[String], action: &str) -> anyhow::Result<nekoland_ipc::Command> {
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("inject needs more arguments"))
    };
    use nekoland_ipc::{Command, InjectCommand};
    Ok(match action {
        "orientation" => Command::Inject(InjectCommand::Sensor(
            nekoland_ipc::SensorCommand::Orientation {
                value: match arg(3)? {
                    "normal" => nekoland_ipc::SensorOrientation::Normal,
                    "bottom-up" => nekoland_ipc::SensorOrientation::BottomUp,
                    "left-up" => nekoland_ipc::SensorOrientation::LeftUp,
                    "right-up" => nekoland_ipc::SensorOrientation::RightUp,
                    "undefined" => nekoland_ipc::SensorOrientation::Undefined,
                    other => anyhow::bail!("unknown orientation {other}"),
                },
            },
        )),
        other => anyhow::bail!("unknown sensor action {other}"),
    })
}

fn parse_power_action(action: &str) -> anyhow::Result<nekoland_ipc::PowerButtonCommand> {
    Ok(match action {
        "press" => nekoland_ipc::PowerButtonCommand::Press,
        "release" => nekoland_ipc::PowerButtonCommand::Release,
        "tap" => nekoland_ipc::PowerButtonCommand::Tap,
        other => anyhow::bail!("unknown power button action {other}"),
    })
}

fn parse_stage(rest: &[String]) -> anyhow::Result<nekoland_ipc::Command> {
    use nekoland_ipc::{Command, StageCommand};
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("stage needs an action"))
    };
    let value_u64 = |index: usize| -> anyhow::Result<u64> {
        arg(index)?
            .parse()
            .map_err(|_| anyhow::anyhow!("expected an id"))
    };
    Ok(match arg(1)? {
        "canvas" => Command::Stage(StageCommand::Canvas),
        "overview" => Command::Stage(StageCommand::Overview),
        "single" => Command::Stage(StageCommand::Single { id: value_u64(2)? }),
        "split" => {
            let ratio = rest.get(4).and_then(|value| match value.as_str() {
                "1/3" => Some(nekoland_ipc::SplitRatio::Third),
                "1/2" => Some(nekoland_ipc::SplitRatio::Half),
                "2/3" => Some(nekoland_ipc::SplitRatio::TwoThirds),
                _ => None,
            });
            Command::Stage(StageCommand::Split {
                first: value_u64(2)?,
                second: value_u64(3)?,
                ratio,
            })
        }
        other => anyhow::bail!("unknown stage action {other}"),
    })
}

fn parse_launchpad(rest: &[String]) -> anyhow::Result<nekoland_ipc::Command> {
    use nekoland_ipc::{Command, LaunchpadCommand};
    let action = match rest.get(1).map(String::as_str) {
        Some("show") => LaunchpadCommand::Show,
        Some("hide") => LaunchpadCommand::Hide,
        Some("toggle") => LaunchpadCommand::Toggle,
        Some(other) => anyhow::bail!("unknown launchpad action {other}"),
        None => anyhow::bail!("launchpad needs an action"),
    };
    Ok(Command::Launchpad { action })
}

fn parse_screenshot(rest: &[String]) -> anyhow::Result<nekoland_ipc::Command> {
    use nekoland_ipc::{Command, ScreenshotCommand};
    let output = rest
        .get(1)
        .filter(|value| !value.ends_with(".png"))
        .cloned();
    let path = rest
        .iter()
        .skip(1)
        .find(|value| value.ends_with(".png"))
        .cloned()
        .or_else(|| rest.get(2).cloned())
        .ok_or_else(|| anyhow::anyhow!("screenshot needs a PNG path"))?;
    Ok(Command::Screenshot(ScreenshotCommand { output, path }))
}

pub fn parse_msg_args(args: &[String]) -> anyhow::Result<(nekoland_ipc::Command, bool)> {
    use nekoland_ipc::{Command, OskCommand};
    let mut json = false;
    let mut rest = Vec::new();
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            rest.push(arg.clone());
        }
    }
    let Some(head) = rest.first() else {
        anyhow::bail!("usage: nekoland msg <command> [args] [--json]");
    };
    let arg = |index: usize| -> anyhow::Result<&str> {
        rest.get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing argument for {head}"))
    };
    let value_u64 = |index: usize| -> anyhow::Result<u64> {
        arg(index)?
            .parse()
            .map_err(|_| anyhow::anyhow!("expected an id"))
    };
    let command = match head.as_str() {
        "version" => Command::Version,
        "outputs" => Command::Outputs,
        "windows" => Command::Windows,
        "stats" => Command::Stats,
        "quit" => Command::Quit,
        "reload-config" => Command::ReloadConfig,
        "dump" => Command::Dump,
        "focus" => Command::Focus { id: value_u64(1)? },
        "close" => Command::Close { id: value_u64(1)? },
        "spawn" => {
            let argv = rest[1..].to_vec();
            if argv.is_empty() {
                anyhow::bail!("spawn needs an argv");
            }
            Command::Spawn { argv }
        }
        "stage" => parse_stage(&rest)?,
        "launchpad" => parse_launchpad(&rest)?,
        "screenshot" => parse_screenshot(&rest)?,
        "inject" => parse_inject(&rest)?,
        "clock" => Command::ClockAdvance {
            ms: arg(2)?
                .parse()
                .map_err(|_| anyhow::anyhow!("expected milliseconds"))?,
        },
        "osk" => Command::Osk(match arg(1)? {
            "show" => OskCommand::Show,
            "hide" => OskCommand::Hide,
            "toggle" => OskCommand::Toggle,
            other => anyhow::bail!("unknown OSK action {other}"),
        }),
        "virtual-pad" => Command::VirtualPad(match arg(1)? {
            "show" | "on" | "enable" => nekoland_ipc::VirtualPadCommand::Show,
            "hide" | "off" | "disable" => nekoland_ipc::VirtualPadCommand::Hide,
            "toggle" => nekoland_ipc::VirtualPadCommand::Toggle,
            "status" => nekoland_ipc::VirtualPadCommand::Status,
            other => anyhow::bail!("unknown virtual-pad action {other}"),
        }),
        "rotate" => {
            let transform = match arg(2)? {
                "normal" => nekoland_ipc::TransformArg::Normal,
                "90" => nekoland_ipc::TransformArg::Rotate90,
                "180" => nekoland_ipc::TransformArg::Rotate180,
                "270" => nekoland_ipc::TransformArg::Rotate270,
                other => anyhow::bail!("unknown transform {other}"),
            };
            Command::Rotate {
                output: arg(1)?.to_owned(),
                transform,
            }
        }
        "rotation-lock" => Command::RotationLock {
            on: match arg(1)? {
                "on" => true,
                "off" => false,
                other => anyhow::bail!("rotation-lock expects on/off, got {other}"),
            },
        },
        other => anyhow::bail!("unknown command {other}"),
    };
    Ok((command, json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_output_with_scale() {
        let spec = OutputSpec::parse("1920x1200@60:1.5").unwrap();
        assert_eq!(spec.size_px, (1920, 1200));
        assert_eq!(spec.refresh_mhz, 60_000);
        assert_eq!(spec.scale, 1.5);
        assert!(!spec.touch);
    }

    #[test]
    fn parses_output_with_touch() {
        let spec = OutputSpec::parse("1200x2000@90:1.5:touch").unwrap();
        assert_eq!(spec.size_px, (1200, 2000));
        assert_eq!(spec.refresh_mhz, 90_000);
        assert_eq!(spec.scale, 1.5);
        assert!(spec.touch);
        let spec = OutputSpec::parse("800x600@60:touch").unwrap();
        assert_eq!(spec.scale, 1.0);
        assert!(spec.touch);
    }

    #[test]
    fn repeated_output_replaces_default() {
        let options = Options::from_args([
            "--output".to_owned(),
            "800x600@60".to_owned(),
            "--clock".to_owned(),
            "manual".to_owned(),
        ])
        .unwrap();
        assert_eq!(options.outputs.len(), 1);
        assert_eq!(options.outputs[0].size_px, (800, 600));
        assert_eq!(options.clock, ClockKind::Manual);
    }

    #[test]
    fn parses_debug_inject_commands() {
        let (button, _) = parse_msg_args(&[
            "inject".to_owned(),
            "pointer".to_owned(),
            "button".to_owned(),
            "left".to_owned(),
            "tap".to_owned(),
        ])
        .unwrap();
        assert!(matches!(
            button,
            nekoland_ipc::Command::Inject(nekoland_ipc::InjectCommand::Pointer(
                nekoland_ipc::PointerCommand::Button {
                    ref button,
                    action: nekoland_ipc::ButtonAction::Tap,
                }
            )) if button == "left"
        ));

        let (switch, _) = parse_msg_args(&[
            "inject".to_owned(),
            "switch".to_owned(),
            "lid".to_owned(),
            "closed".to_owned(),
        ])
        .unwrap();
        assert!(matches!(
            switch,
            nekoland_ipc::Command::Inject(nekoland_ipc::InjectCommand::Switch(
                nekoland_ipc::SwitchCommand::Lid { closed: true }
            ))
        ));

        let (sensor, _) = parse_msg_args(&[
            "inject".to_owned(),
            "sensor".to_owned(),
            "orientation".to_owned(),
            "left-up".to_owned(),
        ])
        .unwrap();
        assert!(matches!(
            sensor,
            nekoland_ipc::Command::Inject(nekoland_ipc::InjectCommand::Sensor(
                nekoland_ipc::SensorCommand::Orientation {
                    value: nekoland_ipc::SensorOrientation::LeftUp
                }
            ))
        ));
    }
}
