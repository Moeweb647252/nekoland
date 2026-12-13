#![allow(dead_code)]

use std::{
    io::{BufRead, BufReader, Read},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

use nekoland_ipc::{
    Command as IpcCommand, InjectCommand, OutputInfo, Request, Response, WindowInfo,
};
use tempfile::TempDir;

pub struct TestChild {
    pub child: Child,
}

impl TestChild {
    pub fn kill(&mut self) -> std::io::Result<()> {
        self.child.kill()
    }

    pub fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.child.wait()
    }

    pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.child.try_wait()
    }
}

impl Drop for TestChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Compositor {
    child: Child,
    runtime_dir: TempDir,
    socket_name: String,
    pub ipc_path: PathBuf,
    connection: Mutex<Option<(UnixStream, BufReader<UnixStream>)>>,
    next_request_id: Mutex<u64>,
}

impl Compositor {
    pub fn start(extra_args: &[&str]) -> anyhow::Result<Self> {
        Self::start_with_output(extra_args, "640x480@60")
    }

    pub fn start_with_output(extra_args: &[&str], output: &str) -> anyhow::Result<Self> {
        Self::start_with_env(extra_args, output, &[])
    }

    /// Start with a caller-supplied config file instead of the default
    /// `[output.internal]` stub.
    pub fn start_with_config(
        extra_args: &[&str],
        output: &str,
        config: &str,
    ) -> anyhow::Result<Self> {
        Self::start_with_env_and_config(extra_args, output, &[], Some(config))
    }

    pub fn start_with_env(
        extra_args: &[&str],
        output: &str,
        environment: &[(String, String)],
    ) -> anyhow::Result<Self> {
        Self::start_with_env_and_config(extra_args, output, environment, None)
    }

    fn start_with_env_and_config(
        extra_args: &[&str],
        output: &str,
        environment: &[(String, String)],
        config_override: Option<&str>,
    ) -> anyhow::Result<Self> {
        let runtime_dir = TempDir::new()?;
        let socket_name = format!("nekoland-test-{}", std::process::id());
        let exe = binary_path();
        let target_dir = exe
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("target/debug"));
        let path = std::env::var_os("PATH")
            .map(|existing| {
                let mut paths = vec![target_dir.clone()];
                paths.extend(std::env::split_paths(&existing));
                std::env::join_paths(paths).unwrap_or(existing)
            })
            .unwrap_or_else(|| target_dir.as_os_str().to_owned());
        let mut command = Command::new(exe);
        // The headless backend marks its output as internal. Keep virtual
        // outputs upright so tests can reason in the requested resolution;
        // real outputs default to landscape.
        let config_dir = runtime_dir.path().join(".config/nekoland");
        std::fs::create_dir_all(&config_dir)?;
        std::fs::write(
            config_dir.join("config.toml"),
            config_override.unwrap_or("[output.internal]\ntransform = \"normal\"\n"),
        )?;
        command
            .env("XDG_RUNTIME_DIR", runtime_dir.path())
            .env("HOME", runtime_dir.path())
            .env("PATH", path)
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/tmp/nekoland-test-no-session-bus",
            )
            .env(
                "DBUS_SYSTEM_BUS_ADDRESS",
                "unix:path=/tmp/nekoland-test-no-system-bus",
            )
            .env("NEKOLAND_TEST_FONT", "1")
            .env(
                "RUST_LOG",
                if std::env::var_os("NEKOLAND_TEST_LOG").is_some() {
                    "nekoland=debug"
                } else {
                    "warn"
                },
            )
            .arg("--backend")
            .arg("headless")
            .arg("--clock")
            .arg("manual")
            .arg("--socket")
            .arg(&socket_name)
            .arg("--output")
            .arg(output)
            .args(extra_args);
        for (key, value) in environment {
            command.env(key, value);
        }
        command
            .stdout(Stdio::null())
            .stderr(if std::env::var_os("NEKOLAND_TEST_LOG").is_some() {
                Stdio::inherit()
            } else {
                Stdio::piped()
            });
        let child = command.spawn()?;
        let ipc_path = runtime_dir
            .path()
            .join(format!("nekoland-{socket_name}.sock"));
        let compositor = Self {
            child,
            runtime_dir,
            socket_name,
            ipc_path,
            connection: Mutex::new(None),
            next_request_id: Mutex::new(1),
        };
        compositor.wait_ready()?;
        Ok(compositor)
    }

    fn wait_ready(&self) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self.ipc_path.exists()
                && UnixStream::connect(&self.ipc_path).is_ok()
                && self
                    .msg(IpcCommand::Dump)
                    .ok()
                    .and_then(|dump| dump.pointer("/ui_stats/fonts_loaded").cloned())
                    .and_then(|value| value.as_bool())
                    .is_some_and(|loaded| loaded)
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!(
            "compositor socket never appeared at {}",
            self.ipc_path.display()
        )
    }

    pub fn spawn_client(&self, client: &Path, args: &[&str]) -> anyhow::Result<TestChild> {
        self.spawn_client_with_stderr(client, args, Stdio::null())
    }

    pub fn spawn_client_with_stderr(
        &self,
        client: &Path,
        args: &[&str],
        stderr: Stdio,
    ) -> anyhow::Result<TestChild> {
        let child = Command::new(client)
            .env("XDG_RUNTIME_DIR", self.runtime_dir.path())
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .args(args)
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()?;
        Ok(TestChild { child })
    }

    pub fn msg(&self, command: IpcCommand) -> anyhow::Result<serde_json::Value> {
        let mut guard = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("IPC connection mutex poisoned"))?;
        if guard.is_none() {
            let stream = UnixStream::connect(&self.ipc_path)?;
            let reader = BufReader::new(stream.try_clone()?);
            *guard = Some((stream, reader));
        }
        let (stream, reader) = guard.as_mut().expect("IPC connection initialized");
        let mut id_guard = self
            .next_request_id
            .lock()
            .map_err(|_| anyhow::anyhow!("IPC request id mutex poisoned"))?;
        let id = *id_guard;
        *id_guard += 1;
        drop(id_guard);
        let request = Request { id, cmd: command };
        nekoland_ipc::write_line(stream, &request)?;
        let line = nekoland_ipc::read_line(reader)?
            .ok_or_else(|| anyhow::anyhow!("compositor closed IPC connection"))?;
        let response: Response = nekoland_ipc::decode_line(&line)?;
        if response.id != id {
            anyhow::bail!(
                "IPC response id {} did not match request {id}: {line}",
                response.id
            );
        }
        match response.result {
            nekoland_ipc::ResponseResult::Ok(value) => Ok(value),
            nekoland_ipc::ResponseResult::Err(message) => anyhow::bail!("{message}"),
        }
    }

    pub fn windows(&self) -> anyhow::Result<Vec<WindowInfo>> {
        let value = self.msg(IpcCommand::Windows)?;
        Ok(serde_json::from_value(value)?)
    }

    pub fn outputs(&self) -> anyhow::Result<Vec<OutputInfo>> {
        let value = self.msg(IpcCommand::Outputs)?;
        Ok(serde_json::from_value(value)?)
    }

    pub fn wait_for_outputs(
        &self,
        predicate: impl Fn(&[OutputInfo]) -> bool,
    ) -> anyhow::Result<Vec<OutputInfo>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let outputs = self.outputs()?;
            if predicate(&outputs) {
                return Ok(outputs);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("timed out waiting for output state")
    }

    pub fn inject_key(&self, key: &str) -> anyhow::Result<()> {
        self.msg(IpcCommand::Inject(InjectCommand::Key(
            nekoland_ipc::KeyCommand::Tap {
                key: key.to_owned(),
            },
        )))?;
        Ok(())
    }

    pub fn inject_touch(&self, command: nekoland_ipc::TouchCommand) -> anyhow::Result<()> {
        self.msg(IpcCommand::Inject(InjectCommand::Touch(command)))?;
        Ok(())
    }

    pub fn inject_pointer(&self, command: nekoland_ipc::PointerCommand) -> anyhow::Result<()> {
        self.msg(IpcCommand::Inject(InjectCommand::Pointer(command)))?;
        Ok(())
    }

    pub fn inject_tablet(&self, command: nekoland_ipc::TabletCommand) -> anyhow::Result<()> {
        self.msg(IpcCommand::Inject(InjectCommand::Tablet(command)))?;
        Ok(())
    }

    pub fn screenshot(&self, output: Option<&str>, path: &Path) -> anyhow::Result<()> {
        self.msg(IpcCommand::Screenshot(nekoland_ipc::ScreenshotCommand {
            output: output.map(ToOwned::to_owned),
            path: path.to_string_lossy().into_owned(),
        }))?;
        Ok(())
    }

    pub fn wait_for(
        &self,
        predicate: impl Fn(&[WindowInfo]) -> bool,
    ) -> anyhow::Result<Vec<WindowInfo>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let windows = self.windows()?;
            if predicate(&windows) {
                return Ok(windows);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("timed out waiting for window state")
    }

    pub fn clock_advance(&self, ms: u64) -> anyhow::Result<()> {
        self.msg(IpcCommand::ClockAdvance { ms })?;
        Ok(())
    }

    pub fn stats(&self) -> anyhow::Result<nekoland_ipc::Stats> {
        let value = self.msg(IpcCommand::Stats)?;
        Ok(serde_json::from_value(value)?)
    }

    pub fn dump(&self) -> anyhow::Result<serde_json::Value> {
        self.msg(IpcCommand::Dump)
    }

    pub fn wait_for_stage(&self, stage: &str) -> anyhow::Result<Vec<OutputInfo>> {
        self.wait_for_outputs(|outputs| outputs.iter().any(|output| output.stage == stage))
    }

    pub fn wait_until(
        &self,
        predicate: impl Fn(&serde_json::Value) -> bool,
        timeout: Duration,
    ) -> anyhow::Result<serde_json::Value> {
        let deadline = Instant::now() + timeout;
        let mut last = None;
        while Instant::now() < deadline {
            let dump = self.msg(IpcCommand::Dump)?;
            last = Some(dump.clone());
            if predicate(&dump) {
                return Ok(dump);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("timed out waiting for compositor state; last dump: {last:#?}")
    }

    pub fn wait_for_stage_with(
        &self,
        stage: &str,
        predicate: impl Fn(&serde_json::Value) -> bool,
    ) -> anyhow::Result<serde_json::Value> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let dump = self.msg(IpcCommand::Dump)?;
            let overview = dump
                .get("outputs")
                .and_then(|outputs| outputs.as_array())
                .is_some_and(|outputs| {
                    outputs.iter().any(|output| {
                        output.get("stage").and_then(|value| value.as_str()) == Some(stage)
                    })
                });
            if overview && predicate(&dump) {
                return Ok(dump);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("timed out waiting for stage {stage}")
    }

    pub fn config_path(&self) -> PathBuf {
        self.runtime_dir.path().join(".config/nekoland/config.toml")
    }

    pub fn runtime_dir(&self) -> &Path {
        self.runtime_dir.path()
    }

    pub fn socket_name(&self) -> &str {
        &self.socket_name
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.msg(IpcCommand::Quit);
        let _ = self.child.wait();
        if let Some(stderr) = self.child.stderr.as_mut() {
            let mut text = String::new();
            let _ = BufReader::new(stderr).read_to_string(&mut text);
            if std::env::var_os("NEKOLAND_TEST_LOG").is_some() {
                eprintln!("compositor stderr: {text}");
            }
        }
    }
}

pub struct DbusMock {
    bus: Child,
    mock: Child,
    pub address: String,
}

impl DbusMock {
    pub fn start() -> anyhow::Result<Self> {
        let mut bus = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = bus
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("dbus stdout"))?;
        let mut reader = BufReader::new(stdout);
        let mut address = String::new();
        reader.read_line(&mut address)?;
        let address = address.trim().to_owned();
        if address.is_empty() {
            anyhow::bail!("dbus-daemon did not print an address");
        }
        let mock_path = ensure_testclient_by_name("dbus-mock")?;
        let mut mock = Command::new(mock_path)
            .env("DBUS_SESSION_BUS_ADDRESS", &address)
            .env("DBUS_SYSTEM_BUS_ADDRESS", &address)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdout = mock
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("mock stdout"))?;
        let mut reader = BufReader::new(stdout);
        let mut ready = String::new();
        reader.read_line(&mut ready)?;
        if ready.trim() != "ready" {
            let mut stderr = String::new();
            if let Some(mut pipe) = mock.stderr.take() {
                let _ = pipe.read_to_string(&mut stderr);
            }
            anyhow::bail!("dbus mock failed to start: {ready:?} {stderr}");
        }
        Ok(Self { bus, mock, address })
    }

    pub fn compositor_env(&self) -> Vec<(String, String)> {
        vec![
            ("DBUS_SESSION_BUS_ADDRESS".to_owned(), self.address.clone()),
            ("DBUS_SYSTEM_BUS_ADDRESS".to_owned(), self.address.clone()),
        ]
    }
}

impl Drop for DbusMock {
    fn drop(&mut self) {
        let _ = self.mock.kill();
        let _ = self.mock.wait();
        let _ = self.bus.kill();
        let _ = self.bus.wait();
    }
}

pub fn binary_path() -> PathBuf {
    if let Some(path) = option_env!("CARGO_BIN_EXE_nekoland") {
        return PathBuf::from(path);
    }
    let current = std::env::current_exe().unwrap();
    let debug = current
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."));
    debug.join("nekoland")
}

pub fn ensure_testclient() -> anyhow::Result<PathBuf> {
    ensure_testclient_by_name("toplevel")
}

pub fn ensure_testclient_by_name(name: &str) -> anyhow::Result<PathBuf> {
    let target = binary_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| Path::new("target/debug").to_path_buf());
    let path = target.join(name);
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "-q", "-p", "nekoland-testclient", "--bin", name])
        .status()?;
    if !status.success() {
        anyhow::bail!("failed to build nekoland-testclient");
    }
    if !path.exists() {
        anyhow::bail!("test client missing after build: {}", path.display());
    }
    Ok(path)
}

pub fn assert_golden(png: &Path, name: &str) -> anyhow::Result<()> {
    let golden_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    std::fs::create_dir_all(&golden_dir)?;
    let golden = golden_dir.join(name);
    if std::env::var_os("NEKOLAND_UPDATE_GOLDEN").is_some() {
        std::fs::copy(png, &golden)?;
        return Ok(());
    }
    if !golden.exists() {
        anyhow::bail!(
            "golden {} is missing; run with NEKOLAND_UPDATE_GOLDEN=1",
            golden.display()
        );
    }
    let (expected_w, expected_h, expected) = read_png(&golden)?;
    let (actual_w, actual_h, actual) = read_png(png)?;
    if (expected_w, expected_h) != (actual_w, actual_h) {
        anyhow::bail!(
            "screenshot dimensions {}x{} differ from golden {}x{}",
            actual_w,
            actual_h,
            expected_w,
            expected_h
        );
    }
    let mut mismatched = 0u64;
    for (expected, actual) in expected
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.as_chunks::<4>().0)
    {
        let bad = expected.iter().zip(actual).any(|(a, b)| a.abs_diff(*b) > 2);
        if bad {
            mismatched += 1;
            if mismatched * 1000 > (expected_w as u64 * expected_h as u64) {
                break;
            }
        }
    }
    let total = expected_w as u64 * expected_h as u64;
    if mismatched * 1000 > total {
        let artifact_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
        std::fs::create_dir_all(&artifact_dir)?;
        let stem = Path::new(name)
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("screenshot");
        let actual_path = artifact_dir.join(format!("{stem}-actual.png"));
        std::fs::copy(png, &actual_path)?;
        let diff_path = artifact_dir.join(format!("{stem}-diff.png"));
        let mut diff = Vec::new();
        for (expected, actual) in expected
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actual.as_chunks::<4>().0)
        {
            let differs = expected.iter().zip(actual).any(|(a, b)| a.abs_diff(*b) > 2);
            diff.extend_from_slice(if differs {
                &[255, 0, 255, 255]
            } else {
                &[0, 0, 0, 255]
            });
        }
        let file = std::fs::File::create(&diff_path)?;
        let mut encoder = png::Encoder::new(file, expected_w, expected_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&diff)?;
        anyhow::bail!(
            "screenshot mismatch against {}: {mismatched}/{total} pixels differ by more than 2; \
             artifacts: {}, {}",
            golden.display(),
            actual_path.display(),
            diff_path.display(),
        );
    }
    Ok(())
}

#[allow(dead_code)]
pub fn read_png(path: &Path) -> anyhow::Result<(u32, u32, Vec<u8>)> {
    let decoder = png::Decoder::new(BufReader::new(std::fs::File::open(path)?));
    let mut reader = decoder.read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buffer)?;
    buffer.truncate(info.line_size * info.height as usize);
    Ok((info.width, info.height, buffer))
}
