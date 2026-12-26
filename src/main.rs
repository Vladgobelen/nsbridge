#![forbid(unsafe_code)]

mod apps;
mod clock;
mod dbus;
mod events;
mod icons;
mod ipc;
mod kbd;
mod proc;
mod protocol;
mod tray;
mod window;
mod x11;

use std::collections::HashMap;
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nstk::DeTheme;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask};

use crate::apps::scan_applications;
use crate::clock::MinuteClock;
use crate::dbus::DBus;
use crate::events::BridgeState;
use crate::ipc::{socket_path, IpcServer};
use crate::protocol::encode_time;
use crate::tray::TrayState;
use crate::x11::X11;

fn main() {
    if let Err(e) = run() {
        eprintln!("nsbridge: fatal error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("[nsbridge] starting");

    if let Some(dir) = nstk::de_theme::settings_path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }

    let current_theme = DeTheme::load_current();
    icons::set_icon_theme(current_theme.icon_theme.clone());

    let x11 = X11::connect()?;
    eprintln!("[nsbridge] connected to X11, root=0x{:x}", x11.root);
    let _ = x11.conn.change_window_attributes(
        x11.root,
        &ChangeWindowAttributesAux::new()
            .event_mask(EventMask::PROPERTY_CHANGE | EventMask::SUBSTRUCTURE_NOTIFY),
    );
    let _ = x11.conn.flush();
    let _ = x11.subscribe_all_windows();

    let server = Arc::new(Mutex::new(IpcServer::bind(socket_path())?));
    eprintln!("[nsbridge] listening on {}", socket_path().display());

    kbd::start_kbd_listener(Arc::clone(&server));

    let mut minute_clock = MinuteClock::new()?;

    let dbus_conn: Option<DBus> = match DBus::session() {
        Ok(d) => Some(d),
        Err(e) => {
            eprintln!("[dbus] session bus connect failed: {e} (tray disabled)");
            None
        }
    };
    let mut tray = TrayState::new();
    if let Some(dbus) = dbus_conn.as_ref() {
        match tray.subscribe(dbus) {
            Ok(()) => eprintln!("[dbus][tray] ready, {} items", tray.items().len()),
            Err(e) => eprintln!("[dbus][tray] subscribe failed: {e} (tray may be empty)"),
        }
    }

    let apps_cache = scan_applications();

    let mut state = BridgeState {
        x11,
        dbus_conn,
        tray,
        current_theme,
        pid_cache: HashMap::new(),
        prev_windows: Vec::new(),
        has_prev: false,
        apps_cache,
    };

    loop {
        let (x11_ready, accept_ready, clock_ready, dbus_ready, client_has_data) = {
            let srv_guard = server.lock().unwrap();
            let mut fds: Vec<PollFd> = Vec::new();
            fds.push(PollFd::new(
                state.x11.conn.stream().as_fd(),
                PollFlags::POLLIN,
            ));
            fds.push(PollFd::new(srv_guard.listener_fd(), PollFlags::POLLIN));
            fds.push(PollFd::new(minute_clock.as_fd(), PollFlags::POLLIN));

            let dbus_idx = if let Some(ref dbus) = state.dbus_conn {
                let idx = fds.len();
                fds.push(PollFd::new(dbus.as_fd(), PollFlags::POLLIN));
                Some(idx)
            } else {
                None
            };

            let client_start = fds.len();
            for cfd in srv_guard.client_borrowed_fds() {
                fds.push(PollFd::new(cfd, PollFlags::POLLIN));
            }

            match poll(&mut fds, PollTimeout::NONE) {
                Ok(0) => continue,
                Ok(_) => {}
                Err(nix::errno::Errno::EINTR) => continue,
                Err(e) => return Err(format!("poll failed: {e}").into()),
            }

            let x_r = fds[0]
                .revents()
                .map(|r| r.contains(PollFlags::POLLIN))
                .unwrap_or(false);
            let a_r = fds[1]
                .revents()
                .map(|r| r.contains(PollFlags::POLLIN))
                .unwrap_or(false);
            let t_r = fds[2]
                .revents()
                .map(|r| r.intersects(PollFlags::POLLIN | PollFlags::POLLERR))
                .unwrap_or(false);
            let d_r = dbus_idx
                .and_then(|idx| fds.get(idx))
                .and_then(|fd| fd.revents())
                .map(|r| r.contains(PollFlags::POLLIN))
                .unwrap_or(false);
            let c_r = fds
                .iter()
                .skip(client_start)
                .any(|fd| fd.revents().map(|r| r.contains(PollFlags::POLLIN)).unwrap_or(false));

            (x_r, a_r, t_r, d_r, c_r)
        };

        if accept_ready {
            let mut srv = server.lock().unwrap();
            let new_clients = srv.accept_pending();
            if !new_clients.is_empty() {
                let _ = state.x11.subscribe_all_windows();
                state.prev_windows = state.collect_windows();
                state.has_prev = true;
                for idx in new_clients.into_iter().rev() {
                    state.send_all(&mut srv, idx);
                }
            }
        }

        if clock_ready {
            if let Some(time_str) = minute_clock.on_triggered() {
                let mut srv = server.lock().unwrap();
                if srv.clients_count() > 0 {
                    srv.broadcast(&encode_time(&time_str));
                }
            }
        }

        if x11_ready {
            let mut srv = server.lock().unwrap();
            state.handle_x11(&mut srv)?;
        }

        if dbus_ready {
            let mut srv = server.lock().unwrap();
            state.handle_dbus(&mut srv);
        }

        if client_has_data {
            let messages = server.lock().unwrap().read_client_messages();
            let mut srv = server.lock().unwrap();
            state.handle_client_messages(&mut srv, messages);
        }
    }
}
