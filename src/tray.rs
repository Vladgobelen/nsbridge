//! Состояние трея: обёртка над `dbus::watcher::Watcher` + кеш иконок.

use std::collections::HashMap;

use zbus::message::Message;

use crate::dbus::watcher::{self, IconPixmapData, TrayItem, Watcher};
use crate::dbus::DBus;
use crate::icons;

#[derive(Debug, Clone)]
pub struct TrayOut {
    pub dest: String,
    pub path: String,
    pub title: String,
    pub icon_path: Option<String>,
    pub needs_attention: bool,
    pub status: String,
}

pub struct TrayState {
    watcher: Watcher,
    icon_cache: HashMap<String, Option<String>>,
}

impl TrayState {
    pub fn new() -> Self {
        Self {
            watcher: Watcher::new(),
            icon_cache: HashMap::new(),
        }
    }

    pub fn clear_icon_cache(&mut self) {
        self.icon_cache.clear();
    }

    pub fn subscribe(&mut self, dbus: &DBus) -> Result<(), String> {
        eprintln!("[dbus][tray] subscribing...");
        self.watcher.subscribe(dbus)?;
        eprintln!(
            "[dbus][tray] subscribed, {} items",
            self.watcher.items().len()
        );
        Ok(())
    }

    #[allow(dead_code)]
    pub fn is_loaded(&self) -> bool {
        self.watcher.is_loaded()
    }

    pub fn handle_message(&mut self, dbus: &DBus, msg: &Message) -> bool {
        match self.watcher.classify(msg) {
            None => false,
            Some(watcher::ReloadKind::List) => {
                match self.watcher.reload_list(dbus) {
                    Ok(()) => {
                        eprintln!(
                            "[dbus][tray] reloaded, {} items",
                            self.watcher.items().len()
                        );
                        self.icon_cache.clear();
                        true
                    }
                    Err(e) => {
                        eprintln!("[dbus][tray] reload failed: {e}");
                        false
                    }
                }
            }
            Some(watcher::ReloadKind::Item(dest, path)) => {
                let keys_to_drop: Option<(String, String)> = self
                    .watcher
                    .items()
                    .iter()
                    .find(|i| i.dest == dest && i.path == path)
                    .map(|it| (it.icon_name.clone(), pixmap_key(it)));

                if self.watcher.refresh_item(dbus, &dest, &path) {
                    if let Some((icon_name, key)) = keys_to_drop {
                        self.icon_cache.remove(&icon_name);
                        self.icon_cache.remove(&key);
                    }
                    true
                } else {
                    false
                }
            }
            Some(watcher::ReloadKind::RemoveByDest(dest)) => {
                eprintln!("[dbus][tray] dest '{}' lost owner, removing item", dest);
                if self.watcher.remove_by_dest(&dest) {
                    self.icon_cache.clear();
                    true
                } else {
                    false
                }
            }
            Some(watcher::ReloadKind::RemoveItem(sender, path)) => {
                eprintln!(
                    "[dbus][tray] item removed sender='{}' path='{}'",
                    sender, path
                );
                if self.watcher.remove_item(&sender, &path) {
                    self.icon_cache.clear();
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn snapshot(&mut self) -> Vec<TrayOut> {
        let items: Vec<TrayItem> = self.watcher.items().to_vec();
        let mut out = Vec::with_capacity(items.len());
        for it in &items {
            let icon_path = self.resolve_icon(it);
            out.push(TrayOut {
                dest: it.dest.clone(),
                path: it.path.clone(),
                title: it.title.clone(),
                icon_path,
                needs_attention: it.needs_attention,
                status: it.status.clone(),
            });
        }
        out
    }

    fn resolve_icon(&mut self, it: &TrayItem) -> Option<String> {
        if !it.icon_name.is_empty() {
            if let Some(cached) = self.icon_cache.get(&it.icon_name) {
                return cached.clone();
            }
            let resolved =
                icons::resolve_icon_name(&it.icon_name).map(|p| p.to_string_lossy().to_string());
            self.icon_cache
                .insert(it.icon_name.clone(), resolved.clone());
            if resolved.is_some() {
                return resolved;
            }
        }

        if let Some(pix) = &it.icon_pixmap {
            let key = pixmap_key(it);
            if let Some(cached) = self.icon_cache.get(&key) {
                return cached.clone();
            }
            let resolved = save_pixmap_icon(&key, pix);
            self.icon_cache.insert(key, resolved.clone());
            return resolved;
        }

        None
    }

    pub fn activate(
        &self,
        dbus: &DBus,
        dest: &str,
        path: &str,
        button: u8,
        x: i32,
        y: i32,
    ) -> Result<(), String> {
        self.watcher.activate(dbus, dest, path, button, x, y)
    }

    #[allow(dead_code)]
    pub fn items(&self) -> &[TrayItem] {
        self.watcher.items()
    }
}

fn pixmap_key(it: &TrayItem) -> String {
    if !it.title.is_empty() {
        format!("pixmap:{}", it.title)
    } else {
        format!("pixmap:{}", it.path)
    }
}

fn argb_to_rgba(argb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(argb.len());
    for chunk in argb.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        let (a, r, g, b) = (chunk[0], chunk[1], chunk[2], chunk[3]);
        out.extend_from_slice(&[r, g, b, a]);
    }
    out
}

fn save_pixmap_icon(key: &str, pix: &IconPixmapData) -> Option<String> {
    if pix.width <= 0 || pix.height <= 0 {
        return None;
    }
    let rgba = argb_to_rgba(&pix.argb);
    let target = icons::ICON_CACHE_SIZE as usize;
    let normalized: Vec<u8> = if pix.width as usize == target && pix.height as usize == target {
        rgba
    } else {
        icons::resize_public(
            &rgba,
            pix.width as usize,
            pix.height as usize,
            target,
            target,
        )
    };
    let saved = icons::store::save_icon_rgba(
        key,
        icons::ICON_CACHE_SIZE,
        icons::ICON_CACHE_SIZE,
        &normalized,
    );
    saved.map(|p| p.to_string_lossy().to_string())
}
