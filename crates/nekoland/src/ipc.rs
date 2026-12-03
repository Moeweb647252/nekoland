use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};

use nekoland_ipc::{Request, Response};

pub struct IpcServer {
    pub listener: UnixListener,
    pub path: PathBuf,
    pub clients: HashMap<u64, Client>,
    next_client: u64,
}

pub struct Client {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    pending_line: String,
}

impl IpcServer {
    pub fn bind(runtime_dir: &Path, wayland_socket: &str) -> io::Result<Self> {
        let path = runtime_dir.join(format!("nekoland-{wayland_socket}.sock"));
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            path,
            clients: HashMap::new(),
            next_client: 0,
        })
    }

    pub fn listener_clone(&self) -> io::Result<UnixListener> {
        self.listener.try_clone()
    }

    pub fn accept(&mut self) -> io::Result<Option<u64>> {
        match self.listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(true)?;
                let id = self.next_client;
                self.next_client += 1;
                let reader = BufReader::new(stream.try_clone()?);
                self.clients.insert(
                    id,
                    Client {
                        stream,
                        reader,
                        pending_line: String::new(),
                    },
                );
                Ok(Some(id))
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn connection_stream(&self, id: u64) -> io::Result<Option<UnixStream>> {
        self.clients
            .get(&id)
            .map(|client| client.stream.try_clone())
            .transpose()
    }

    pub fn read_requests(&mut self, id: u64) -> io::Result<(Vec<Request>, bool)> {
        let Some(client) = self.clients.get_mut(&id) else {
            return Ok((Vec::new(), true));
        };
        let mut requests = Vec::new();
        let mut line = std::mem::take(&mut client.pending_line);
        loop {
            match client.reader.read_line(&mut line) {
                Ok(0) => return Ok((requests, true)),
                Ok(_) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Request>(trimmed) {
                        Ok(request) => requests.push(request),
                        Err(error) => {
                            tracing::warn!(%error, line = %trimmed, "invalid IPC request");
                            let response = Response::err(0, format!("bad request: {error}"));
                            send_response(&mut client.stream, &response);
                        }
                    }
                    line.clear();
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    client.pending_line = line;
                    return Ok((requests, false));
                }
                Err(error) => return Err(error),
            }
        }
    }

    pub fn respond(&mut self, id: u64, response: Response) {
        if let Some(client) = self.clients.get_mut(&id) {
            send_response(&mut client.stream, &response);
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.clients.remove(&id);
    }

    pub fn shutdown(&mut self) {
        self.clients.clear();
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn send_response(stream: &mut UnixStream, response: &Response) {
    if let Ok(line) = nekoland_ipc::encode_line(response) {
        let _ = stream.write_all(&line);
        let _ = stream.flush();
    }
}
