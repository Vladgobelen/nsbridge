//! Обработка событий X11, D-Bus и команд клиентов IPC для `nsbridge`.

use std::collections::{HashMap, HashSet};

use nstk::DeTheme;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::Window;

use crate::apps::{scan_applications, AppCategory};
use crate::clock::MinuteClock;
use crate::dbus::DBus;
use crate::icons;
use crate::ipc::IpcServer;
use crate::protocol::{
    encode_apps, encode_icon_resolved, encode_theme, encode_time, encode_tray, encode_windows,
    ClientMsg,
};
use crate::tray::TrayState;
use crate::window::{BinaryKind, WindowInfo};
use crate::x11::X11;

pub struct BridgeState {
    pub x11: X11,
    pub dbus_conn: Option<DBus>,
    pub tray: TrayState,
    pub current_theme: DeTheme,
    pub pid_cache: HashMap<u32, (String, BinaryKind)>,
    pub prev_windows: Vec<WindowInfo>,
    pub has_prev: bool,
    pub apps_cache: Vec<AppCategory>,
}

impl BridgeState {
    pub fn collect_windows(&mut self) -> Vec<WindowInfo> {
        let mut wins = self.x11.collect_windows_with_cache(&mut self.pid_cache);
        let active_pids: HashSet<u32> = wins.iter().filter_map(|w| w.pid).collect();
        self.pid_cache.retain(|pid, _| active_pids.contains(pid));
        wins.shrink_to_fit();
        wins
    }

    pub fn broadcast_all(&mut self, server: &mut IpcServer) {
        server.broadcast(&encode_theme(&self.current_theme));
        server.broadcast(&encode_windows(&self.prev_windows));
        server.broadcast(&encode_apps(&self.apps_cache));
        let tray_items = self.tray.snapshot();
        server.broadcast(&encode_tray(&tray_items));
        server.broadcast(&encode_time(&MinuteClock::format_now()));
    }

    pub fn send_all(&mut self, server: &mut IpcServer, idx: usize) {
        server.send_to(idx, &encode_theme(&self.current_theme));
        server.send_to(idx, &encode_windows(&self.prev_windows));
        server.send_to(idx, &encode_apps(&self.apps_cache));
        let tray_items = self.tray.snapshot();
        server.send_to(idx, &encode_tray(&tray_items));
        server.send_to(idx, &encode_time(&MinuteClock::format_now()));
    }

    pub fn handle_x11(&mut self, server: &mut IpcServer) -> Result<(), Box<dyn std::error::Error>> {
        let mut full_refresh = !self.has_prev;
        let mut active_changed = false;
        let mut dirty_windows: HashSet<Window> = HashSet::new();

        loop {
            let ev = match self.x11.conn.poll_for_event() {
                Ok(Some(ev)) => ev,
                Ok(None) => break,
                Err(e) => return Err(format!("x11 poll_for_event: {e}").into()),
            };

            match ev {
                x11rb::protocol::Event::PropertyNotify(e) => {
                    if e.window == self.x11.root {
                        if e.atom == self.x11.atoms.net_client_list {
                            full_refresh = true;
                        } else if e.atom == self.x11.atoms.net_active_window {
                            active_changed = true;
                        }
                    } else if e.atom == self.x11.atoms.net_wm_state
                        || e.atom == self.x11.atoms.wm_state
                        || e.atom == self.x11.atoms.net_wm_name
                        || e.atom == self.x11.atoms.wm_name
                        || e.atom == self.x11.atoms.wm_class
                    {
                        dirty_windows.insert(e.window);
                    }
                }
                x11rb::protocol::Event::MapNotify(e) => {
                    if !e.override_redirect {
                        full_refresh = true;
                    }
                }
                x11rb::protocol::Event::DestroyNotify(e) => {
                    if self.prev_windows.iter().any(|w| w.id == e.window) {
                        full_refresh = true;
                    }
                }
                x11rb::protocol::Event::UnmapNotify(e) => {
                    if self.prev_windows.iter().any(|w| w.id == e.window) {
                        full_refresh = true;
                    }
                }
                x11rb::protocol::Event::ReparentNotify(e) => {
                    if e.parent == self.x11.root
                        || self.prev_windows.iter().any(|w| w.id == e.window)
                    {
                        full_refresh = true;
                    }
                }
                _ => {}
            }
        }

        if full_refresh {
            let _ = self.x11.subscribe_all_windows();
            let wins = self.collect_windows();
            if !self.has_prev || self.prev_windows != wins {
                self.prev_windows = wins;
                self.has_prev = true;
                if server.clients_count() > 0 {
                    server.broadcast(&encode_windows(&self.prev_windows));
                }
            }
        } else if active_changed || !dirty_windows.is_empty() {
            let root_active = self.x11.prop_u32(self.x11.root, self.x11.atoms.net_active_window);
            let mut changed = false;

            if active_changed {
                for w in &mut self.prev_windows {
                    let next_active = root_active == Some(w.id);
                    if w.is_active != next_active {
                        w.is_active = next_active;
                        changed = true;
                    }
                }
            }

            for win_id in dirty_windows {
                if let Some(pos) = self.prev_windows.iter().position(|w| w.id == win_id) {
                    match self
                        .x11
                        .collect_single_window(win_id, root_active, &mut self.pid_cache)
                    {
                        Some(updated) => {
                            if self.prev_windows[pos] != updated {
                                self.prev_windows[pos] = updated;
                                changed = true;
                            }
                        }
                        None => {
                            self.prev_windows.remove(pos);
                            changed = true;
                        }
                    }
                } else if let Some(added) =
                    self.x11
                        .collect_single_window(win_id, root_active, &mut self.pid_cache)
                {
                    self.prev_windows.push(added);
                    changed = true;
                }
            }

            if changed && server.clients_count() > 0 {
                server.broadcast(&encode_windows(&self.prev_windows));
            }
        }

        Ok(())
    }

    pub fn handle_dbus(&mut self, server: &mut IpcServer) {
        let Some(dbus) = self.dbus_conn.as_mut() else {
            return;
        };
        let msgs = dbus.poll_messages();
        let mut tray_changed = false;
        for msg in &msgs {
            if self.tray.handle_message(dbus, msg) {
                tray_changed = true;
            }
        }
        if tray_changed && server.clients_count() > 0 {
            let tray_items = self.tray.snapshot();
            server.broadcast(&encode_tray(&tray_items));
        }
    }

    pub fn handle_client_messages(
        &mut self,
        server: &mut IpcServer,
        messages: Vec<(usize, String)>,
    ) {
        for (idx, payload) in messages {
            match serde_json::from_str::<ClientMsg>(&payload) {
                Ok(ClientMsg::Activate { id }) => {
                    let _ = self.x11.activate_window(id);
                }
                Ok(ClientMsg::Toggle { id }) => {
                    let _ = self.x11.toggle_window(id);
                }
                Ok(ClientMsg::Close { id }) => {
                    let _ = self.x11.close_window(id);
                }
                Ok(ClientMsg::SetSkipTaskbar { id, skip }) => {
                    let _ = self.x11.set_skip_taskbar(id, skip);
                }
                Ok(ClientMsg::ResolveIcon { key }) => {
                    let path =
                        icons::resolve_icon_by_key(&key).map(|p| p.to_string_lossy().to_string());
                    let reply = encode_icon_resolved(&key, path.as_deref());
                    server.send_to(idx, &reply);
                }
                Ok(ClientMsg::RefreshApps) => {
                    icons::resolver::invalidate_index();
                    self.apps_cache = scan_applications();
                    server.send_to(idx, &encode_apps(&self.apps_cache));
                }
                Ok(ClientMsg::Request) => {
                    let _ = self.x11.subscribe_all_windows();
                    self.prev_windows = self.collect_windows();
                    self.has_prev = true;
                    if self.apps_cache.is_empty() {
                        self.apps_cache = scan_applications();
                    }
                    self.send_all(server, idx);
                }
                Ok(ClientMsg::ReloadTheme) => {
                    self.current_theme = DeTheme::load_current();
                    icons::set_icon_theme(self.current_theme.icon_theme.clone());
                    icons::clear_disk_cache();
                    self.tray.clear_icon_cache();
                    self.pid_cache.clear();
                    self.prev_windows = self.collect_windows();
                    self.has_prev = true;
                    self.broadcast_all(server);
                }
                Ok(ClientMsg::TrayClick {
                    dest,
                    path,
                    button,
                    x,
                    y,
                }) => {
                    if let Some(dbus) = self.dbus_conn.as_ref() {
                        if let Err(e) = self.tray.activate(dbus, &dest, &path, button, x, y) {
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
