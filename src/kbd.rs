//! Интеграция с NSkbd (раскладка клавиатуры) через `inotify` + `poll` (без `sleep`).

use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};

use crate::ipc::IpcServer;

pub fn start_kbd_listener(server: Arc<Mutex<IpcServer>>) {
    thread::spawn(move || {
        let socket_path = "/tmp/nskbd.sock";
        let inotify = Inotify::init(InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC).ok();
        if let Some(ref ino) = inotify {
            let _ = ino.add_watch(
                Path::new("/tmp"),
                AddWatchFlags::IN_CREATE | AddWatchFlags::IN_MOVED_TO | AddWatchFlags::IN_ATTRIB,
            );
        }

        loop {
            match UnixStream::connect(socket_path) {
                Ok(mut stream) => {
                    eprintln!("[nsbridge] connected to NSkbd socket");
                    let mut buf = [0u8; 4096];
                    let mut pending = Vec::new();

                    loop {
                        match stream.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                pending.extend_from_slice(&buf[..n]);
                                let mut offset = 0;
                                while pending.len() - offset >= 4 {
                                    let len = u32::from_be_bytes([
                                        pending[offset],
                                        pending[offset + 1],
                                        pending[offset + 2],
                                        pending[offset + 3],
                                    ]) as usize;

                                    if pending.len() - offset - 4 < len {
                                        break;
                                    }

                                    let payload = &pending[offset + 4..offset + 4 + len];
                                    if let Ok(msg) = String::from_utf8(payload.to_vec()) {
                                        if let Ok(mut srv) = server.lock() {
                                            srv.broadcast(&msg);
                                        }
                                    }
                                    offset += 4 + len;
                                }
                                if offset > 0 {
                                    pending.drain(..offset);
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
                Err(_) => {
                    let Some(ref ino) = inotify else {
                        return;
                    };
                    let mut pfds = [PollFd::new(ino.as_fd(), PollFlags::POLLIN)];
                    if poll(&mut pfds, PollTimeout::NONE).is_err() {
                        return;
                    }
                    let _ = ino.read_events();
                }
            }
        }
    });
}
