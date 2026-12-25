use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub fn socket_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(dir).join("nsbridge.sock")
    } else {
        PathBuf::from("/tmp/nsbridge.sock")
    }
}

struct ClientConn {
    stream: UnixStream,
    read_buf: Vec<u8>,
}

fn encode_frame(payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut frame = Vec::with_capacity(4 + bytes.len());
    frame.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    frame.extend_from_slice(bytes);
    frame
}

fn write_all_reliable(stream: &mut UnixStream, mut data: &[u8]) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_millis(250);
    while !data.is_empty() {
        match stream.write(data) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "socket closed"));
            }
            Ok(n) => {
                data = &data[n..];
            }
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "socket write timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub struct IpcServer {
    path: PathBuf,
    listener: UnixListener,
    clients: Vec<ClientConn>,
}

impl IpcServer {
    pub fn bind<P: AsRef<Path>>(path: P) -> Result<Self, Box<dyn std::error::Error>> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Биндим временный сокет и атомарно переименовываем:
        // когда inotify в nspanel увидит IN_MOVED_TO, listen() уже активен.
        let tmp_path = path.with_extension(format!("sock.tmp.{}", std::process::id()));
        let _ = std::fs::remove_file(&tmp_path);
        let listener = UnixListener::bind(&tmp_path)?;
        listener.set_nonblocking(true)?;
        if let Err(e) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e.into());
        }

        Ok(Self {
            path: path.to_path_buf(),
            listener,
            clients: Vec::new(),
        })
    }

    pub fn listener_fd(&self) -> BorrowedFd<'_> {
        self.listener.as_fd()
    }

    #[allow(dead_code)]
    pub fn as_raw_fd(&self) -> i32 {
        self.listener.as_raw_fd()
    }

    pub fn client_borrowed_fds(&self) -> Vec<BorrowedFd<'_>> {
        self.clients.iter().map(|c| c.stream.as_fd()).collect()
    }

    #[allow(dead_code)]
    pub fn client_fds(&self) -> Vec<i32> {
        self.clients.iter().map(|c| c.stream.as_raw_fd()).collect()
    }

    pub fn clients_count(&self) -> usize {
        self.clients.len()
    }

    pub fn accept_pending(&mut self) -> Vec<usize> {
        let mut new_indices = Vec::new();
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(true);
                    let idx = self.clients.len();
                    self.clients.push(ClientConn {
                        stream,
                        read_buf: Vec::with_capacity(1024),
                    });
                    new_indices.push(idx);
                }
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    eprintln!("[nsbridge] accept error: {e}");
                    break;
                }
            }
        }
        new_indices
    }

    pub fn send_to(&mut self, idx: usize, payload: &str) {
        if idx >= self.clients.len() {
            return;
        }
        let frame = encode_frame(payload);
        if let Err(e) = write_all_reliable(&mut self.clients[idx].stream, &frame) {
            eprintln!("[nsbridge] write error to client {}: {e}", idx);
            self.clients.remove(idx);
        }
    }

    pub fn broadcast(&mut self, payload: &str) {
        if self.clients.is_empty() {
            return;
        }
        let frame = encode_frame(payload);
        let mut i = 0;
        while i < self.clients.len() {
            match write_all_reliable(&mut self.clients[i].stream, &frame) {
                Ok(()) => i += 1,
                Err(e) => {
                    eprintln!("[nsbridge] write error to client {}: {e}", i);
                    self.clients.remove(i);
                }
            }
        }
    }

    pub fn read_client_messages(&mut self) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut i = 0;

        while i < self.clients.len() {
            let mut disconnected = false;
            loop {
                match self.clients[i].stream.read(&mut tmp) {
                    Ok(0) => {
                        disconnected = true;
                        break;
                    }
                    Ok(n) => {
                        self.clients[i].read_buf.extend_from_slice(&tmp[..n]);
                    }
                    Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) => {
                        eprintln!("[nsbridge] read error from client {}: {e}", i);
                        disconnected = true;
                        break;
                    }
                }
            }

            let buf = &mut self.clients[i].read_buf;
            while buf.len() >= 4 {
                let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                if len > 1024 * 1024 {
                    disconnected = true;
                    break;
                }
                if buf.len() < 4 + len {
                    break;
                }
                let payload = buf[4..4 + len].to_vec();
                buf.drain(..4 + len);

                if let Ok(text) = String::from_utf8(payload) {
                    out.push((i, text));
                }
            }

            if disconnected {
                self.clients.remove(i);
            } else {
                i += 1;
            }
        }

        out
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
