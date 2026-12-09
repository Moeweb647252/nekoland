//! On-demand XWayland via xwayland-satellite (09 §8).

use std::{
    ffi::OsString,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
};

use smithay::reexports::calloop::{
    Interest, Mode, PostAction, RegistrationToken, generic::Generic,
};

use crate::state::Nekoland;

const X11_DIR: &str = "/tmp/.X11-unix";

pub struct Xwayland {
    pub display: u32,
    pub satellite: String,
    pub running: bool,
    lock_path: PathBuf,
    socket_path: PathBuf,
    wayland_socket: OsString,
    child: Option<Child>,
    child_pidfd: Option<RegistrationToken>,
    listeners: Vec<RegistrationToken>,
    listen_fds: Vec<OwnedFd>,
}

impl Drop for Xwayland {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let owns_lock = std::fs::read_to_string(&self.lock_path)
            .ok()
            .is_some_and(|pid| pid.trim() == std::process::id().to_string());
        if owns_lock {
            let _ = std::fs::remove_file(&self.lock_path);
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }
}

pub fn start(state: &mut Nekoland) {
    let config = match state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.xwayland.clone())
    {
        Some(config) if config.enable => config,
        _ => return,
    };
    if !probe_satellite(&config.satellite) {
        tracing::warn!(
            satellite = %config.satellite,
            "xwayland-satellite lacks --test-listenfd-support; XWayland disabled"
        );
        return;
    }
    let Some((display_number, lock_path, socket_path)) = reserve_display() else {
        tracing::warn!("no free X11 display number");
        return;
    };
    let mut xwayland = Xwayland {
        display: display_number,
        satellite: config.satellite,
        running: false,
        lock_path,
        socket_path,
        wayland_socket: state.ipc.wayland_socket.clone(),
        child: None,
        child_pidfd: None,
        listeners: Vec::new(),
        listen_fds: Vec::new(),
    };
    if let Err(error) = bind_listeners(&mut xwayland) {
        tracing::warn!(%error, "failed to bind X11 listener sockets");
        return;
    }
    state.session.xwayland = Some(xwayland);
    install_listeners(state);
    tracing::info!(display = display_number, "XWayland listeners ready");
}

pub fn display_name(state: &Nekoland) -> Option<String> {
    state
        .session
        .xwayland
        .as_ref()
        .map(|xwayland| format!(":{}", xwayland.display))
}

fn probe_satellite(program: &str) -> bool {
    Command::new(program)
        .arg("--test-listenfd-support")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn reserve_display() -> Option<(u32, PathBuf, PathBuf)> {
    std::fs::create_dir_all(X11_DIR).ok()?;
    for display in 0..64 {
        let lock_path = PathBuf::from(format!("/tmp/.X{display}-lock"));
        let socket_path = PathBuf::from(format!("{X11_DIR}/X{display}"));
        let occupied = std::fs::read_to_string(&lock_path)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .is_some_and(|pid| PathBuf::from(format!("/proc/{pid}")).exists());
        if occupied {
            continue;
        }
        if std::fs::write(&lock_path, format!("{}\n", std::process::id())).is_err() {
            continue;
        }
        let _ = std::fs::remove_file(&socket_path);
        return Some((display, lock_path, socket_path));
    }
    None
}

fn bind_listeners(xwayland: &mut Xwayland) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(&xwayland.socket_path);
    let unix = UnixListener::bind(&xwayland.socket_path)?;
    unix.set_nonblocking(true)?;
    let abstract_name = format!("{X11_DIR}/X{}", xwayland.display);
    let address = SocketAddr::from_abstract_name(abstract_name.as_bytes())?;
    let abstract_socket = UnixListener::bind_addr(&address)?;
    abstract_socket.set_nonblocking(true)?;
    xwayland.listen_fds = vec![OwnedFd::from(unix), OwnedFd::from(abstract_socket)];
    Ok(())
}

fn install_listeners(state: &mut Nekoland) {
    let lh = state.lh.clone();
    let Some(xwayland) = state.session.xwayland.as_mut() else {
        return;
    };
    let mut tokens = Vec::new();
    for fd in &xwayland.listen_fds {
        let Ok(fd) = fd.try_clone() else {
            continue;
        };
        if let Ok(token) = lh.insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            |readiness, _, state: &mut Nekoland| {
                tracing::debug!(
                    readable = readiness.readable,
                    writable = readiness.writable,
                    error = readiness.error,
                    "X11 listener readiness"
                );
                if readiness.readable {
                    launch_satellite(state);
                }
                Ok(PostAction::Continue)
            },
        ) {
            tokens.push(token);
        }
    }
    if let Some(xwayland) = state.session.xwayland.as_mut() {
        xwayland.listeners = tokens;
    }
}

fn launch_satellite(state: &mut Nekoland) {
    let lh = state.lh.clone();
    let Some(xwayland) = state.session.xwayland.as_mut() else {
        return;
    };
    if xwayland.running {
        return;
    }
    let tokens = std::mem::take(&mut xwayland.listeners);
    for token in tokens {
        lh.remove(token);
    }
    let (Some(first), Some(second)) = (xwayland.listen_fds.first(), xwayland.listen_fds.get(1))
    else {
        return;
    };
    let (Ok(fd1), Ok(fd2)) = (duplicate_inheritable(first), duplicate_inheritable(second)) else {
        tracing::warn!("failed to duplicate X11 listener fds");
        return;
    };
    let display = format!(":{}", xwayland.display);
    let args = vec![
        display.clone(),
        "-listenfd".to_owned(),
        fd1.as_raw_fd().to_string(),
        "-listenfd".to_owned(),
        fd2.as_raw_fd().to_string(),
    ];
    let wayland_display = xwayland.wayland_socket.to_string_lossy().into_owned();
    let environment = [
        ("DISPLAY", display.as_str()),
        ("WAYLAND_DISPLAY", wayland_display.as_str()),
    ];
    let satellite = xwayland.satellite.clone();
    match crate::spawn::spawn_tracked(&satellite, &args, &environment) {
        Ok(child) => {
            xwayland.running = true;
            watch_satellite(state, child);
            publish_display(&display);
        }
        Err(error) => {
            tracing::warn!(%error, "failed to start xwayland-satellite");
            discard_pending(&xwayland.listen_fds);
            install_listeners(state);
        }
    }
}

fn publish_display(display: &str) {
    let value = format!("DISPLAY={display}");
    let environment = [("DISPLAY", display)];
    if let Err(error) = crate::spawn::spawn_detached(
        "systemctl",
        &[
            "--user".to_owned(),
            "set-environment".to_owned(),
            value.clone(),
        ],
        &environment,
    ) {
        tracing::debug!(%error, "failed to publish DISPLAY to systemd --user");
    }
    if let Err(error) = crate::spawn::spawn_detached(
        "dbus-update-activation-environment",
        &["--systemd".to_owned(), value],
        &environment,
    ) {
        tracing::debug!(%error, "failed to publish DISPLAY to D-Bus");
    }
}

fn watch_satellite(state: &mut Nekoland, child: Child) {
    let pid = child.id();
    let Some(xwayland) = state.session.xwayland.as_mut() else {
        return;
    };
    xwayland.child = Some(child);
    let Some(pid) = rustix::process::Pid::from_raw(pid as i32) else {
        return;
    };
    let Ok(pidfd) = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()) else {
        tracing::warn!("failed to open xwayland-satellite pidfd");
        return;
    };
    let token = state.lh.insert_source(
        Generic::new(pidfd, Interest::READ, Mode::Level),
        |_, _, state: &mut Nekoland| {
            if let Some(xwayland) = state.session.xwayland.as_mut() {
                xwayland.running = false;
                xwayland.child_pidfd = None;
                if let Some(mut child) = xwayland.child.take() {
                    let _ = child.wait();
                }
                discard_pending(&xwayland.listen_fds);
            }
            install_listeners(state);
            Ok(PostAction::Remove)
        },
    );
    if let Ok(token) = token
        && let Some(xwayland) = state.session.xwayland.as_mut()
    {
        xwayland.child_pidfd = Some(token);
    }
}

fn discard_pending(listeners: &[OwnedFd]) {
    use std::os::unix::net::UnixListener;
    for fd in listeners {
        let Ok(cloned) = fd.try_clone() else {
            continue;
        };
        let listener = UnixListener::from(cloned);
        let _ = listener.set_nonblocking(true);
        while listener.accept().is_ok() {}
    }
}

fn duplicate_inheritable(fd: &OwnedFd) -> std::io::Result<OwnedFd> {
    let duplicate = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD, 10) };
    if duplicate < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let duplicate = unsafe { OwnedFd::from_raw_fd(duplicate) };
    let flags = unsafe { libc::fcntl(duplicate.as_raw_fd(), libc::F_GETFL) };
    if flags >= 0 {
        unsafe {
            libc::fcntl(
                duplicate.as_raw_fd(),
                libc::F_SETFL,
                flags & !libc::O_NONBLOCK,
            );
        }
    }
    Ok(duplicate)
}
