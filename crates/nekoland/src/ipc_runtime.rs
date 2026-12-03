//! IPC clients and their calloop registrations (U0-5).

use std::{collections::HashMap, ffi::OsString};

use smithay::reexports::calloop::RegistrationToken;

use crate::ipc::IpcServer;

pub struct IpcRuntime {
    pub server: IpcServer,
    pub sources: HashMap<u64, RegistrationToken>,
    pub wayland_socket: OsString,
}

impl IpcRuntime {
    pub fn new(server: IpcServer, wayland_socket: OsString) -> Self {
        Self {
            server,
            sources: HashMap::new(),
            wayland_socket,
        }
    }

    pub fn listener_clone(&self) -> std::io::Result<std::os::unix::net::UnixListener> {
        self.server.listener_clone()
    }

    pub fn accept(&mut self) -> std::io::Result<Option<u64>> {
        self.server.accept()
    }

    pub fn connection_stream(
        &self,
        id: u64,
    ) -> std::io::Result<Option<std::os::unix::net::UnixStream>> {
        self.server.connection_stream(id)
    }

    pub fn read_requests(
        &mut self,
        id: u64,
    ) -> std::io::Result<(Vec<nekoland_ipc::Request>, bool)> {
        self.server.read_requests(id)
    }

    pub fn respond(&mut self, id: u64, response: nekoland_ipc::Response) {
        self.server.respond(id, response);
    }

    pub fn remove(&mut self, id: u64) {
        self.server.remove(id);
    }
}
