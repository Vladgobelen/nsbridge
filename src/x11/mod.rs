//! Подключение к X11 и сборка информации об окнах (`WindowInfo`).

pub mod actions;
pub mod atoms;
pub mod props;

use std::collections::HashMap;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConnectionExt as _, EventMask, PropMode, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::icons;
use crate::window::{BinaryKind, WindowInfo};

pub use atoms::Atoms;

pub struct X11 {
    pub conn: RustConnection,
    pub root: Window,
    pub atoms: Atoms,
}

impl X11 {
    pub fn connect() -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, screen_num) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen_num].root;

        conn.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        conn.flush()?;

        let atoms = Atoms::intern(&conn)?;
        Ok(Self { conn, root, atoms })
    }

    fn service_types(&self) -> [u32; 14] {
        [
            self.atoms.net_wm_window_type_dock,
            self.atoms.net_wm_window_type_desktop,
            self.atoms.net_wm_window_type_toolbar,
            self.atoms.net_wm_window_type_menu,
            self.atoms.net_wm_window_type_splash,
            self.atoms.net_wm_window_type_utility,
            self.atoms.net_wm_window_type_dialog,
            self.atoms.net_wm_window_type_popup_menu,
            self.atoms.net_wm_window_type_tooltip,
            self.atoms.net_wm_window_type_notification,
            self.atoms.net_wm_window_type_combo,
            self.atoms.net_wm_window_type_dropdown_menu,
            self.atoms.kde_net_wm_window_type_override,
            self.atoms.net_wm_window_type_normal,
        ]
    }

    pub(crate) fn is_normal_window(&self, win: Window) -> bool {
        if let Some(wm_state) = self.prop_u32(win, self.atoms.wm_state) {
            if wm_state == 0 {
                return false;
            }
        }

        let states = self.prop_atoms(win, self.atoms.net_wm_state);
        if states.contains(&self.atoms.net_wm_state_skip_pager) {
            return false;
        }

        let types = self.prop_atoms(win, self.atoms.net_wm_window_type);
        if types.is_empty() {
            return true;
        }

        let service = self.service_types();
        if service[..13].iter().any(|t| types.contains(t)) {
            return false;
        }

        types.contains(&self.atoms.net_wm_window_type_normal)
    }

    fn publish_app_key(&self, win: Window, app_key: &str) {
        let current = self.prop_string(win, self.atoms.nsde_app_key);
        if current.as_deref() == Some(app_key) {
            return;
        }
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            win,
            self.atoms.nsde_app_key,
            self.atoms.utf8_string,
            app_key.as_bytes(),
        );
    }

    pub fn collect_single_window(
        &self,
        win: Window,
        root_active: Option<Window>,
        pid_cache: &mut HashMap<u32, (String, BinaryKind)>,
    ) -> Option<WindowInfo> {
        if !self.is_normal_window(win) {
            return None;
        }

        let states = self.prop_atoms(win, self.atoms.net_wm_state);
        let pid = self.prop_u32(win, self.atoms.net_wm_pid);
        let title = self
            .prop_string(win, self.atoms.net_wm_name)
            .or_else(|| self.prop_string(win, self.atoms.wm_name))
            .unwrap_or_default();
        let (instance, class) = self.prop_wm_class(win);

        if title.is_empty() && class.is_empty() {
            return None;
        }

        let (exe_path, kind) = match pid {
            Some(p) => pid_cache
                .entry(p)
                .or_insert_with(|| {
                    let (exe, k) = nstk::resolve_exe(p);
                    (exe, BinaryKind::from(k))
                })
                .clone(),
            None => (String::new(), BinaryKind::Unknown),
        };

        let app_key = if !exe_path.is_empty() {
            exe_path.clone()
        } else if !class.is_empty() {
            format!("class:{class}")
        } else {
            format!("id:{win}")
        };

        self.publish_app_key(win, &app_key);

        let is_hidden = states.contains(&self.atoms.net_wm_state_hidden);
        let skip_taskbar = states.contains(&self.atoms.net_wm_state_skip_taskbar);
        let is_active =
            states.contains(&self.atoms.net_wm_state_focused) || root_active == Some(win);

        let icon_path =
            icons::resolve_icon_path(&exe_path, &class).map(|p| p.to_string_lossy().to_string());

        Some(WindowInfo {
            id: win,
            pid,
            app_key,
            title,
            class,
            instance,
            exe_path,
            kind,
            is_active,
            is_hidden,
            skip_taskbar,
            icon_path,
        })
    }

    pub fn collect_windows_with_cache(
        &self,
        pid_cache: &mut HashMap<u32, (String, BinaryKind)>,
    ) -> Vec<WindowInfo> {
        let client_list = self.client_list();
        let root_active = self.prop_u32(self.root, self.atoms.net_active_window);

        let mut windows = Vec::with_capacity(client_list.len());
        for win in client_list {
            if let Some(info) = self.collect_single_window(win, root_active, pid_cache) {
                windows.push(info);
            }
        }
        let _ = self.conn.flush();
        windows
    }
}
