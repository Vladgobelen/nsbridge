//! Управление окнами EWMH/ICCCM (`activate`, `close`, `minimize`, `toggle`, `set_skip_taskbar`).

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageData, ClientMessageEvent, ConnectionExt as _, EventMask, PropMode,
    Window,
};
use x11rb::wrapper::ConnectionExt as _;

use super::X11;

impl X11 {
    pub fn activate_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        let ev = ClientMessageEvent::new(
            32,
            win,
            self.atoms.net_active_window,
            ClientMessageData::from([1u32, x11rb::CURRENT_TIME, 0, 0, 0]),
        );
        self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        )?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn close_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        if !self.is_normal_window(win) {
            return Ok(());
        }
        let ev = ClientMessageEvent::new(
            32,
            win,
            self.atoms.net_close_window,
            ClientMessageData::from([1u32, x11rb::CURRENT_TIME, 0, 0, 0]),
        );
        self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        )?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn minimize_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        let ev = ClientMessageEvent::new(
            32,
            win,
            self.atoms.wm_change_state,
            ClientMessageData::from([3u32, 0, 0, 0, 0]),
        );
        self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        )?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn toggle_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        if !self.is_normal_window(win) {
            return Ok(());
        }

        let states = self.prop_atoms(win, self.atoms.net_wm_state);
        let root_active = self.prop_u32(self.root, self.atoms.net_active_window);
        let is_active =
            states.contains(&self.atoms.net_wm_state_focused) || root_active == Some(win);
        let is_hidden = states.contains(&self.atoms.net_wm_state_hidden);

        if is_active && !is_hidden {
            self.minimize_window(win)?;
        } else {
            self.activate_window(win)?;
        }
        Ok(())
    }

    pub fn set_skip_taskbar(
        &self,
        win: Window,
        skip: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut states = self.prop_atoms(win, self.atoms.net_wm_state);
        let atom = self.atoms.net_wm_state_skip_taskbar;
        if skip {
            if !states.contains(&atom) {
                states.push(atom);
            }
        } else {
            states.retain(|&a| a != atom);
        }
        self.conn.change_property32(
            PropMode::REPLACE,
            win,
            self.atoms.net_wm_state,
            AtomEnum::ATOM,
            &states,
        )?;

        let action = if skip { 1u32 } else { 0u32 };
        let ev = ClientMessageEvent::new(
            32,
            win,
            self.atoms.net_wm_state,
            ClientMessageData::from([action, atom, 0, 1, 0]),
        );
        self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        )?;
        self.conn.flush()?;
        Ok(())
    }
}
