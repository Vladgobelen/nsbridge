//! Чтение X11-свойств окон поверх `nstk::x11::props`.

use nstk::x11::props as nstk_props;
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
        nstk_props::get_u32(&self.conn, win, atom)
    }

    pub fn prop_string(&self, win: Window, atom: u32) -> Option<String> {
        nstk_props::get_string(&self.conn, win, atom)
    }

    pub fn prop_wm_class(&self, win: Window) -> (String, String) {
        nstk_props::get_wm_class(&self.conn, win, self.atoms.wm_class)
    }

    pub fn prop_atoms(&self, win: Window, atom: u32) -> Vec<u32> {
        nstk_props::get_atoms(&self.conn, win, atom)
    }
}
