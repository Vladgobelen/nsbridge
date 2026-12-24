#![forbid(unsafe_code)]

mod clock;
mod dbus;
mod group;
mod icons;
mod ipc;
mod kbd;
mod proc;
mod protocol;
mod theme;
mod tray;
mod window;
mod x11;

use std::collections::{HashMap, HashSet};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Window};

use crate::clock::MinuteClock;
use crate::dbus::DBus;
use crate::group::group_windows;
use crate::ipc::{socket_path, IpcServer};
use crate::protocol::{
    encode_groups, encode_icon_resolved, encode_theme, encode_time, encode_tray, ClientMsg,
};
use crate::theme::DeTheme;
use crate::tray::TrayState;
use crate::window::{BinaryKind, WindowInfo};
use crate::x11::X11;

fn main() {
    if let Err(e) = run() {
        eprintln!("nsbridge: fatal error: {e}");
        std::process::exit(1);
    }
}

fn broadcast_all(
    server: &mut IpcServer,
    prev_windows: &[WindowInfo],
    tray: &mut TrayState,
    current_theme: &DeTheme,
) {
    let msg_theme = encode_theme(current_theme);
    let groups = group_windows(prev_windows.to_vec());
    let msg_groups = encode_groups(&groups);
    let tray_items = tray.snapshot();
    let msg_tray = encode_tray(&tray_items);
    let msg_time = encode_time(&MinuteClock::format_now());
    server.broadcast(&msg_theme);
    server.broadcast(&msg_groups);
    server.broadcast(&msg_tray);
    server.broadcast(&msg_time);
}

fn broadcast_groups_only(server: &mut IpcServer, prev_windows: &[WindowInfo]) {
    let groups = group_windows(prev_windows.to_vec());
    let msg_groups = encode_groups(&groups);
    server.broadcast(&msg_groups);
}

fn send_all(
    server: &mut IpcServer,
    idx: usize,
    prev_windows: &[WindowInfo],
    tray: &mut TrayState,
    current_theme: &DeTheme,
) {
    let msg_theme = encode_theme(current_theme);
    server.send_to(idx, &msg_theme);

    let groups = group_windows(prev_windows.to_vec());
    let msg_groups = encode_groups(&groups);
    server.send_to(idx, &msg_groups);

    let tray_items = tray.snapshot();
    let msg_tray = encode_tray(&tray_items);
    server.send_to(idx, &msg_tray);

    let msg_time = encode_time(&MinuteClock::format_now());
    server.send_to(idx, &msg_time);
}

fn collect_windows_cached(
    x11: &X11,
    pid_cache: &mut HashMap<u32, (String, BinaryKind)>,
) -> Vec<WindowInfo> {
    let mut wins = x11.collect_windows_with_cache(pid_cache);
    let active_pids: HashSet<u32> = wins.iter().filter_map(|w| w.pid).collect();
    pid_cache.retain(|pid, _| active_pids.contains(pid));
    wins.shrink_to_fit();
    wins
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("[nsbridge] starting");

    if let Some(dir) = theme::settings_path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }

    let mut current_theme = DeTheme::load_current();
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

    let mut dbus_conn: Option<DBus> = match DBus::session() {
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

    let mut pid_cache: HashMap<u32, (String, BinaryKind)> = HashMap::new();
    let mut prev_windows: Vec<WindowInfo> = Vec::new();
    let mut has_prev = false;

    loop {
        let (x11_ready, accept_ready, clock_ready, dbus_ready, client_has_data) = {
            let srv_guard = server.lock().unwrap();
            let mut fds: Vec<PollFd> = Vec::new();
            fds.push(PollFd::new(x11.conn.stream().as_fd(), PollFlags::POLLIN));
            fds.push(PollFd::new(srv_guard.listener_fd(), PollFlags::POLLIN));
            fds.push(PollFd::new(minute_clock.as_fd(), PollFlags::POLLIN));

            let dbus_idx = if let Some(ref dbus) = dbus_conn {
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

            let mut c_r = false;
            for fd in fds.iter().skip(client_start) {
                if fd
                    .revents()
                    .map(|r| r.contains(PollFlags::POLLIN))
                    .unwrap_or(false)
                {
                    c_r = true;
                    break;
                }
            }

            (x_r, a_r, t_r, d_r, c_r)
        };

        // --- accept ---
        if accept_ready {
            let mut srv = server.lock().unwrap();
            srv.accept_pending();

            let _ = x11.subscribe_all_windows();
            prev_windows = collect_windows_cached(&x11, &mut pid_cache);
            has_prev = true;
            broadcast_all(&mut srv, &prev_windows, &mut tray, &current_theme);
        }

        // --- timerfd (смена минуты / перевод системного времени) ---
        if clock_ready {
            if let Some(time_str) = minute_clock.on_triggered() {
                let mut srv = server.lock().unwrap();
                if srv.clients_count() > 0 {
                    let msg = encode_time(&time_str);
                    srv.broadcast(&msg);
                }
            }
        }

        // --- X11 ---
        if x11_ready {
            let mut full_refresh = !has_prev;
            let mut active_changed = false;
            let mut dirty_windows: HashSet<Window> = HashSet::new();

            loop {
                let ev = match x11.conn.poll_for_event() {
                    Ok(Some(ev)) => ev,
                    Ok(None) => break,
                    Err(e) => return Err(format!("x11 poll_for_event: {e}").into()),
                };

                match ev {
                    x11rb::protocol::Event::PropertyNotify(e) => {
                        if e.window == x11.root {
                            if e.atom == x11.atoms.net_client_list {
                                full_refresh = true;
                            } else if e.atom == x11.atoms.net_active_window {
                                active_changed = true;
                            }
                        } else if e.atom == x11.atoms.net_wm_state
                            || e.atom == x11.atoms.wm_state
                            || e.atom == x11.atoms.net_wm_name
                            || e.atom == x11.atoms.wm_name
                            || e.atom == x11.atoms.wm_class
                        {
                            dirty_windows.insert(e.window);
                        }
                    }
                    x11rb::protocol::Event::DestroyNotify(_)
                    | x11rb::protocol::Event::UnmapNotify(_)
                    | x11rb::protocol::Event::MapNotify(_)
                    | x11rb::protocol::Event::ReparentNotify(_) => {
                        full_refresh = true;
                    }
                    _ => {}
                }
            }

            if full_refresh {
                let _ = x11.subscribe_all_windows();
                let wins = collect_windows_cached(&x11, &mut pid_cache);
                if !has_prev || windows_changed(&prev_windows, &wins) {
                    prev_windows = wins;
                    has_prev = true;
                    let mut srv = server.lock().unwrap();
                    if srv.clients_count() > 0 {
                        broadcast_groups_only(&mut srv, &prev_windows);
                    }
                }
            } else if active_changed || !dirty_windows.is_empty() {
                let root_active = x11.prop_u32(x11.root, x11.atoms.net_active_window);
                let mut changed = false;

                if active_changed {
                    for w in &mut prev_windows {
                        let next_active = root_active == Some(w.id);
                        if w.is_active != next_active {
                            w.is_active = next_active;
                            changed = true;
                        }
                    }
                }

                for win_id in dirty_windows {
                    if let Some(pos) = prev_windows.iter().position(|w| w.id == win_id) {
                        match x11.collect_single_window(win_id, root_active, &mut pid_cache) {
                            Some(updated) => {
                                if !window_eq(&prev_windows[pos], &updated) {
                                    prev_windows[pos] = updated;
                                    changed = true;
                                }
                            }
                            None => {
                                prev_windows.remove(pos);
                                changed = true;
                            }
                        }
                    } else if let Some(added) =
                        x11.collect_single_window(win_id, root_active, &mut pid_cache)
                    {
                        prev_windows.push(added);
                        changed = true;
                    }
                }

                if changed {
                    let mut srv = server.lock().unwrap();
                    if srv.clients_count() > 0 {
                        broadcast_groups_only(&mut srv, &prev_windows);
                    }
                }
            }
        }

        // --- D-Bus ---
        if let Some(dbus) = dbus_conn.as_mut() {
            if dbus_ready {
                let msgs = dbus.poll_messages();
                let mut tray_changed = false;
                for msg in &msgs {
                    if tray.handle_message(dbus, msg) {
                        tray_changed = true;
                    }
                }
                if tray_changed {
                    let mut srv = server.lock().unwrap();
                    if srv.clients_count() > 0 {
                        let tray_items = tray.snapshot();
                        let msg = encode_tray(&tray_items);
                        srv.broadcast(&msg);
                    }
                }
            }
        }

        // --- clients ---
        if client_has_data {
            let messages = server.lock().unwrap().read_client_messages();
            for (idx, payload) in messages {
                match serde_json::from_str::<ClientMsg>(&payload) {
                    Ok(ClientMsg::Activate { id }) => {
                        let _ = x11.activate_window(id);
                    }
                    Ok(ClientMsg::Toggle { id }) => {
                        let _ = x11.toggle_window(id);
                    }
                    Ok(ClientMsg::Close { id }) => {
                        let _ = x11.close_window(id);
                    }
                    Ok(ClientMsg::ResolveIcon { key }) => {
                        let path = icons::resolve_icon_by_key(&key)
                            .map(|p| p.to_string_lossy().to_string());
                        let reply = encode_icon_resolved(&key, path.as_deref());
                        let mut srv = server.lock().unwrap();
                        srv.send_to(idx, &reply);
                    }
                    Ok(ClientMsg::Request) => {
                        let _ = x11.subscribe_all_windows();
                        prev_windows = collect_windows_cached(&x11, &mut pid_cache);
                        has_prev = true;
                        let mut srv = server.lock().unwrap();
                        send_all(&mut srv, idx, &prev_windows, &mut tray, &current_theme);
                    }
                    Ok(ClientMsg::ReloadTheme) => {
                        current_theme = DeTheme::load_current();
                        icons::set_icon_theme(current_theme.icon_theme.clone());
                        icons::clear_disk_cache();
                        tray.clear_icon_cache();
                        pid_cache.clear();
                        prev_windows = collect_windows_cached(&x11, &mut pid_cache);
                        has_prev = true;
                        let mut srv = server.lock().unwrap();
                        broadcast_all(&mut srv, &prev_windows, &mut tray, &current_theme);
                    }
                    Ok(ClientMsg::TrayClick { dest, path, button, x, y }) => {
                        if let Some(dbus) = dbus_conn.as_ref() {
                            if let Err(e) = tray.activate(dbus, &dest, &path, button, x, y) {
                                eprintln!("[dbus][tray] activate failed: {e}");
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("[nsbridge] bad client message: {e} ({payload})");
                    }
                }
            }
        }
    }
}

fn window_eq(x: &WindowInfo, y: &WindowInfo) -> bool {
    x.id == y.id
        && x.is_active == y.is_active
        && x.is_hidden == y.is_hidden
        && x.title == y.title
        && x.class == y.class
        && x.exe_path == y.exe_path
        && x.icon_path == y.icon_path
}

fn windows_changed(a: &[WindowInfo], b: &[WindowInfo]) -> bool {
    if a.len() != b.len() {
        return true;
    }
    for (x, y) in a.iter().zip(b.iter()) {
        if !window_eq(x, y) {
            return true;
        }
    }
    false
}
