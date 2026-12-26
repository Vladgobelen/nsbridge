//! Управление окнами EWMH/ICCCM (`activate`, `close`, `minimize`, `toggle`, `set_skip_taskbar`).

use nstk::x11::atom::Atoms as TkAtoms;
use nstk::x11::ewmh as tk_ewmh;
use x11rb::protocol::xproto::Window;

use super::X11;

impl X11 {
    fn tk_atoms(&self) -> TkAtoms {
        TkAtoms {
            wm_name: self.atoms.wm_name,
            wm_class: self.atoms.wm_class,
            wm_protocols: 0,
            wm_delete_window: 0,
            wm_take_focus: 0,
            wm_state: self.atoms.wm_state,
            wm_change_state: self.atoms.wm_change_state,
            wm_normal_hints: 0,
            wm_size_hints: 0,
            net_wm_name: self.atoms.net_wm_name,
            net_wm_pid: self.atoms.net_wm_pid,
            net_wm_window_type: self.atoms.net_wm_window_type,
            net_wm_strut_partial: 0,
            net_wm_state: self.atoms.net_wm_state,
            net_wm_state_hidden: self.atoms.net_wm_state_hidden,
            net_wm_state_focused: self.atoms.net_wm_state_focused,
            net_wm_state_skip_taskbar: self.atoms.net_wm_state_skip_taskbar,
            net_active_window: self.atoms.net_active_window,
            net_close_window: self.atoms.net_close_window,
            net_utf8_string: self.atoms.utf8_string,
        }
    }

    pub fn activate_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        tk_ewmh::activate_window(&self.conn, self.root, &self.tk_atoms(), win);
        Ok(())
    }

    pub fn close_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        if !self.is_normal_window(win) {
            return Ok(());
        }
        tk_ewmh::close_window(&self.conn, self.root, &self.tk_atoms(), win);
        Ok(())
    }

    pub fn minimize_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        tk_ewmh::minimize_window(&self.conn, self.root, &self.tk_atoms(), win);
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
        tk_ewmh::set_net_wm_state_atom(
            &self.conn,
            self.root,
            &self.tk_atoms(),
            win,
            self.atoms.net_wm_state_skip_taskbar,
            skip,
        );
        Ok(())
    }
}
