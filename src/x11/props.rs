//! Чтение X11-свойств окон (`u32`, `String`, `WM_CLASS`, `ATOM`, `_NET_CLIENT_LIST`).

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Window,
};

use super::X11;

impl X11 {
    pub fn client_list(&self) -> Vec<Window> {
        self.conn
            .get_property(
                false,
                self.root,
                self.atoms.net_client_list,
                AtomEnum::WINDOW,
                0,
                1024,
            )
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|it| it.collect::<Vec<Window>>()))
            .unwrap_or_default()
    }

    pub fn subscribe_all_windows(&self) -> Result<(), Box<dyn std::error::Error>> {
        for win in self.client_list() {
            let _ = self.conn.change_window_attributes(
                win,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            );
        }
        let _ = self.conn.flush();
        Ok(())
    }

    pub fn prop_u32(&self, win: Window, atom: u32) -> Option<u32> {
        let r = self
            .conn
            .get_property(false, win, atom, AtomEnum::ANY, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        if r.value_len == 0 || r.value.len() < 4 {
            return None;
        }
        Some(u32::from_ne_bytes([
            r.value[0], r.value[1], r.value[2], r.value[3],
        ]))
    }

    pub fn prop_string(&self, win: Window, atom: u32) -> Option<String> {
        let r = self
            .conn
            .get_property(false, win, atom, AtomEnum::ANY, 0, 1024)
            .ok()?
            .reply()
            .ok()?;
        if r.value_len == 0 {
            return None;
        }
        let s = String::from_utf8_lossy(&r.value).to_string();
        let s = s.trim_matches('\0').trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    pub fn prop_wm_class(&self, win: Window) -> (String, String) {
        let r = self
            .conn
            .get_property(false, win, self.atoms.wm_class, AtomEnum::STRING, 0, 64)
            .ok()
            .and_then(|c| c.reply().ok());
        if let Some(r) = r {
            if r.value_len > 0 {
                let parts: Vec<String> = r
                    .value
                    .split(|&b| b == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).to_string())
                    .collect();
                let instance = parts.first().cloned().unwrap_or_default();
                let class = parts.get(1).cloned().unwrap_or_default();
                return (instance, class);
            }
        }
        (String::new(), String::new())
    }

    pub fn prop_atoms(&self, win: Window, atom: u32) -> Vec<u32> {
        let r = self
            .conn
            .get_property(false, win, atom, AtomEnum::ATOM, 0, 32)
            .ok()
            .and_then(|c| c.reply().ok());
        if let Some(r) = r {
            r.value32().map(|it| it.collect()).unwrap_or_default()
        } else {
            Vec::new()
        }
    }
}
