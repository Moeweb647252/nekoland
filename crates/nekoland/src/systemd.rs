//! Readiness notification for the `Type=notify` user unit (09 §9).
//!
//! The protocol is a single `READY=1` datagram to `$NOTIFY_SOCKET`, so this
//! does not pull in libsystemd or the `sd-notify` crate.

use std::{
    ffi::{OsStr, OsString},
    os::unix::{ffi::OsStrExt, net::UnixDatagram},
    path::Path,
};

/// The socket systemd hands to `Type=notify` services, if we run under one.
pub fn notify_socket() -> Option<OsString> {
    std::env::var_os("NOTIFY_SOCKET").filter(|socket| !socket.is_empty())
}

/// Report that startup is complete. A leading `@` names an abstract socket.
pub fn notify_ready(socket: &OsStr) -> std::io::Result<()> {
    const READY: &[u8] = b"READY=1";
    let datagram = UnixDatagram::unbound()?;
    if let Some(name) = socket.as_bytes().strip_prefix(b"@") {
        use std::os::linux::net::SocketAddrExt;
        let address = std::os::unix::net::SocketAddr::from_abstract_name(name)?;
        datagram.send_to_addr(READY, &address)?;
    } else {
        datagram.send_to(READY, Path::new(socket))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_reaches_path_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notify");
        let receiver = UnixDatagram::bind(&path).unwrap();
        notify_ready(path.as_os_str()).unwrap();
        let mut buffer = [0u8; 16];
        let len = receiver.recv(&mut buffer).unwrap();
        assert_eq!(&buffer[..len], b"READY=1");
    }

    #[test]
    fn ready_reaches_abstract_socket() {
        use std::os::linux::net::SocketAddrExt;
        let name = format!("nekoland-notify-test-{}", std::process::id());
        let address = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
        let receiver = UnixDatagram::bind_addr(&address).unwrap();
        notify_ready(OsStr::new(&format!("@{name}"))).unwrap();
        let mut buffer = [0u8; 16];
        let len = receiver.recv(&mut buffer).unwrap();
        assert_eq!(&buffer[..len], b"READY=1");
    }
}
