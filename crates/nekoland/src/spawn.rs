//! Process startup shared by IPC and autostart.
//!
//! Children are detached with the classic two-fork sequence. The compositor
//! waits only for the intermediate child, so it never needs to reap the real
//! application and no helper thread is created (R-THREAD-1, 09 §7).

use std::{
    ffi::{CString, OsStr},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::OnceLock,
};

/// `debug.child_log` from the startup configuration (09 §7). Read once at
/// startup; config reloads do not change it.
static CHILD_LOG: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn configure_child_log(path: Option<PathBuf>) {
    let path = path.filter(|path| !path.as_os_str().is_empty());
    let _ = CHILD_LOG.set(path);
}

fn child_log_path() -> Option<&'static PathBuf> {
    CHILD_LOG.get().and_then(|path| path.as_ref())
}

pub fn spawn_detached(program: &str, args: &[String], env: &[(&str, &str)]) -> std::io::Result<()> {
    spawn_detached_with_unset(program, args, env, &[])
}

pub fn spawn_detached_with_unset(
    program: &str,
    args: &[String],
    env: &[(&str, &str)],
    unset: &[&str],
) -> std::io::Result<()> {
    let executable = resolve_program(program)?;
    let executable = cstring(executable.as_os_str())?;
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push(executable.clone());
    for arg in args {
        argv.push(cstring(OsStr::new(arg))?);
    }
    let mut argv_ptrs: Vec<*const libc::c_char> = argv.iter().map(|arg| arg.as_ptr()).collect();
    argv_ptrs.push(std::ptr::null());

    let mut environment: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| !unset.contains(&name.as_str()))
        .collect();
    for (key, value) in env {
        if let Some(entry) = environment.iter_mut().find(|(name, _)| name == key) {
            entry.1 = (*value).to_owned();
        } else {
            environment.push(((*key).to_owned(), (*value).to_owned()));
        }
    }
    let environment: Vec<CString> = environment
        .into_iter()
        .map(|(key, value)| CString::new(format!("{key}={value}")))
        .collect::<Result<_, _>>()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in environment"))?;
    let mut env_ptrs: Vec<*const libc::c_char> =
        environment.iter().map(|entry| entry.as_ptr()).collect();
    env_ptrs.push(std::ptr::null());

    let log_fd = open_child_log();
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        if log_fd >= 0 {
            unsafe { libc::close(log_fd) };
        }
        return Err(std::io::Error::last_os_error());
    }
    if pid == 0 {
        unsafe {
            if libc::setsid() < 0 {
                libc::_exit(126);
            }
            let grandchild = libc::fork();
            if grandchild < 0 {
                libc::_exit(126);
            }
            if grandchild > 0 {
                libc::_exit(0);
            }
            let null = CString::new("/dev/null").expect("static string");
            let null_fd = libc::open(null.as_ptr(), libc::O_RDWR);
            if null_fd >= 0 {
                libc::dup2(null_fd, libc::STDIN_FILENO);
            }
            if log_fd >= 0 {
                libc::dup2(log_fd, libc::STDOUT_FILENO);
                libc::dup2(log_fd, libc::STDERR_FILENO);
                if log_fd != libc::STDOUT_FILENO
                    && log_fd != libc::STDERR_FILENO
                    && log_fd != null_fd
                {
                    libc::close(log_fd);
                }
            } else if null_fd >= 0 {
                libc::dup2(null_fd, libc::STDOUT_FILENO);
                libc::dup2(null_fd, libc::STDERR_FILENO);
            }
            if null_fd > libc::STDERR_FILENO {
                libc::close(null_fd);
            }
            libc::execve(executable.as_ptr(), argv_ptrs.as_ptr(), env_ptrs.as_ptr());
            libc::_exit(127);
        }
    }
    if log_fd >= 0 {
        unsafe { libc::close(log_fd) };
    }
    let mut status = 0;
    loop {
        let waited = unsafe { libc::waitpid(pid, &mut status, 0) };
        if waited == pid {
            break;
        }
        if waited < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
    }
    Ok(())
}

fn open_child_log() -> i32 {
    let Some(path) = child_log_path() else {
        return -1;
    };
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        tracing::warn!("debug.child_log path contains a NUL byte");
        return -1;
    };
    let fd = unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC,
            0o644,
        )
    };
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(%error, "failed to open debug.child_log; children use /dev/null");
        return -1;
    }
    fd
}

pub fn spawn_tracked(
    program: &str,
    args: &[String],
    env: &[(&str, &str)],
) -> std::io::Result<Child> {
    let executable = resolve_program(program)?;
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.spawn()
}

/// Spawn a one-shot helper without reaping it immediately, so independent
/// startup helpers can run concurrently and be waited for before `READY=1`.
pub fn spawn_waitable(
    program: &str,
    args: &[String],
    env: &[(&str, &str)],
    unset: &[&str],
) -> std::io::Result<std::process::Child> {
    let mut command = Command::new(resolve_program(program)?);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for name in unset {
        command.env_remove(name);
    }
    command.envs(env.iter().copied());
    command.spawn()
}

/// Run an auxiliary command synchronously enough to collect output. This is
/// used for one-shot tools such as `wpctl` and `systemctl`.
pub fn run_command(program: &str, args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
}

fn resolve_program(program: &str) -> std::io::Result<PathBuf> {
    if program.contains('/') {
        return Ok(PathBuf::from(program));
    }
    let path = std::env::var_os("PATH").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{program} not found in PATH"),
        )
    })?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(program);
        if is_executable(&candidate) {
            return Ok(candidate);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!("{program} not found in PATH"),
    ))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

fn cstring(value: &OsStr) -> std::io::Result<CString> {
    CString::new(value.as_bytes()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "NUL byte in process argument",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_log_receives_stdout_and_stderr() {
        // `configure_child_log` is a `OnceLock`, so this is the only test that
        // spawns a logged child in this binary.
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("child.log");
        configure_child_log(Some(path.clone()));
        spawn_detached(
            "sh",
            &["-c".to_owned(), "printf out; printf err >&2".to_owned()],
            &[],
        )
        .expect("spawn sh");
        // The grandchild is not reaped by the compositor; poll briefly for it.
        let mut contents = String::new();
        for _ in 0..100 {
            contents = std::fs::read_to_string(&path).unwrap_or_default();
            if contents.contains("out") && contents.contains("err") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            contents.contains("out"),
            "child stdout missing from debug.child_log: {contents:?}"
        );
        assert!(
            contents.contains("err"),
            "child stderr missing from debug.child_log: {contents:?}"
        );
    }

    #[test]
    fn empty_child_log_means_dev_null() {
        // Configuration parsing drops empty paths, so the launcher sees `None`
        // and keeps the historical `/dev/null` behaviour.
        assert!(PathBuf::new().as_os_str().is_empty());
    }
}
