//! Низкоуровневый D-Bus-клиент для nsbridge на базе `zbus` 6 (100% safe Rust).

pub mod job_server;
pub mod watcher;

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use zbus::message::Message;
use zbus::{block_on, Connection, MessageStream, ObjectPath, OwnedVariant};

pub struct DBus {
    conn: Connection,
    notify_rx: UnixStream,
    queue: Arc<Mutex<VecDeque<Message>>>,
}

impl DBus {
    pub fn session() -> Result<Self, String> {
        let conn = block_on(Connection::session())
            .map_err(|e| format!("session bus connect failed: {e}"))?;

        if let Err(e) = block_on(job_server::register(&conn)) {
            eprintln!("[dbus][job_server] register skipped: {e}");
        } else {
            eprintln!("[dbus][job_server] registered org.kde.JobViewServer");
        }

        let (mut notify_tx, notify_rx) = UnixStream::pair()
            .map_err(|e| format!("UnixStream::pair failed: {e}"))?;
        notify_rx
            .set_nonblocking(true)
            .map_err(|e| format!("set_nonblocking failed: {e}"))?;

        let queue: Arc<Mutex<VecDeque<Message>>> = Arc::new(Mutex::new(VecDeque::new()));
        let queue_bg = Arc::clone(&queue);
        let conn_bg = conn.clone();

        std::thread::spawn(move || {
            block_on(async move {
                let mut stream = MessageStream::from(&conn_bg);
                while let Some(res) = futures_next(&mut stream).await {
                    if let Ok(msg) = res {
                        if let Ok(mut q) = queue_bg.lock() {
                            q.push_back(msg);
                        }
                        let _ = notify_tx.write(&[1u8]);
                    }
                }
            });
        });

        Ok(Self {
            conn,
            notify_rx,
            queue,
        })
    }

    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.notify_rx.as_fd()
    }

    pub fn get_name_owner(&self, name: &str) -> Option<String> {
        let reply = block_on(self.conn.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(name,),
        ))
        .ok()?;
        reply.body().deserialize::<String>().ok()
    }

    pub fn get_property(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        prop: &str,
    ) -> Result<OwnedVariant, String> {
        if !is_valid_bus_name(dest) {
            return Err(format!("invalid bus name: '{dest}'"));
        }
        let obj_path = ObjectPath::try_from(path)
            .map_err(|e| format!("invalid object path '{path}': {e}"))?;

        let reply = block_on(self.conn.call_method(
            Some(dest),
            obj_path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(iface, prop),
        ))
        .map_err(|e| format!("Properties.Get({iface}.{prop}) failed: {e}"))?;

        reply
            .body()
            .deserialize::<OwnedVariant>()
            .map_err(|e| format!("deserialize property {prop} failed: {e}"))
    }

    /// Вызов с двумя i32-аргументами (`Activate(x, y)`, `SecondaryActivate(x, y)`, `ContextMenu(x, y)`).
    pub fn call_i32_pair(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        a: i32,
        b: i32,
    ) -> Result<(), String> {
        if !is_valid_bus_name(dest) {
            return Err(format!("invalid bus name: '{dest}'"));
        }
        let obj_path = ObjectPath::try_from(path)
            .map_err(|e| format!("invalid object path '{path}': {e}"))?;

        block_on(
            self.conn
                .call_method(Some(dest), obj_path, Some(iface), method, &(a, b)),
        )
        .map_err(|e| format!("call {iface}.{method} failed: {e}"))?;
        Ok(())
    }

    pub fn add_match(&self, rule: &str) -> Result<(), String> {
        block_on(self.conn.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "AddMatch",
            &(rule,),
        ))
        .map_err(|e| format!("AddMatch failed: {e}"))?;
        Ok(())
    }

    pub fn poll_messages(&mut self) -> Vec<Message> {
        let mut drain_buf = [0u8; 64];
        while let Ok(n) = self.notify_rx.read(&mut drain_buf) {
            if n == 0 {
                break;
            }
        }

        let mut out = Vec::new();
        if let Ok(mut q) = self.queue.lock() {
            while let Some(msg) = q.pop_front() {
                out.push(msg);
            }
        }
        out
    }
}

async fn futures_next(stream: &mut MessageStream) -> Option<zbus::Result<Message>> {
    std::future::poll_fn(|cx| {
        use std::pin::Pin;
        use zbus::export::futures_core::Stream;
        Pin::new(&mut *stream).poll_next(cx)
    })
    .await
}

pub fn is_valid_bus_name(dest: &str) -> bool {
    if dest.is_empty() {
        return false;
    }
    if dest.starts_with(':') {
        return dest.len() > 1
            && dest[1..]
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '-');
    }
    if !dest.contains('.') {
        return false;
    }
    let mut first = true;
    for seg in dest.split('.') {
        if seg.is_empty() {
            return false;
        }
        let b = seg.as_bytes()[0];
        if first {
            if !(b.is_ascii_alphabetic() || b == b'_') {
                return false;
            }
            first = false;
        } else if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return false;
        }
        if !seg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return false;
        }
    }
    true
}
