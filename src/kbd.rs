//! Интеграция с NSkbd (раскладка клавиатуры).
//! Подключается к /tmp/nskbd.sock, читает JSON-фреймы и рассылает их панели.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::ipc::IpcServer;

pub fn start_kbd_listener(server: Arc<Mutex<IpcServer>>) {
    thread::spawn(move || {
        let socket_path = "/tmp/nskbd.sock";
        loop {
            match UnixStream::connect(socket_path) {
                Ok(mut stream) => {
                    eprintln!("[nsbridge] connected to NSkbd socket");
                    let mut buf = [0u8; 4096];
                    let mut pending = Vec::new();
                    
                    loop {
                        match stream.read(&mut buf) {
                            Ok(0) => break, // EOF
                            Ok(n) => {
                                pending.extend_from_slice(&buf[..n]);
                                // Разбор фреймов (4 байта длины + payload)
                                let mut offset = 0;
                                while pending.len() - offset >= 4 {
                                    let len = u32::from_be_bytes([
                                        pending[offset], pending[offset+1], 
                                        pending[offset+2], pending[offset+3]
                                    ]) as usize;
                                    
                                    if pending.len() - offset - 4 < len {
                                        break; // Ждём ещё данные
                                    }
                                    
                                    let payload = &pending[offset+4 .. offset+4+len];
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
                    // Сокет не найден (NSkbd не запущен), ждём
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
    });
}