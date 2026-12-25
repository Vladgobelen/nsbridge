//! StatusNotifierWatcher (KDE/StatusNotifierItem) — системный трей на базе `zbus` 6.

use zbus::message::{Message, Type as MessageType};
use zbus::OwnedObjectPath;

use super::DBus;

pub const WATCHER_DEST: &str = "org.kde.StatusNotifierWatcher";
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
pub const WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";
pub const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";

/// Одна иконка из `IconPixmap` (ARGB32, big-endian).
#[derive(Debug, Clone)]
pub struct IconPixmapData {
    pub width: i32,
    pub height: i32,
    /// ARGB32 (A, R, G, B), как пришло из D-Bus.
    pub argb: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct TrayItem {
    pub dest: String,
    pub owner: String,
    pub path: String,
    pub title: String,
    pub icon_name: String,
    pub icon_pixmap: Option<IconPixmapData>,
    pub needs_attention: bool,
    pub status: String,
}

#[derive(Debug, Clone)]
pub enum ReloadKind {
    List,
    Item(String, String),
    /// Приложение потеряло bus name или сняло интерфейс — удалить item.
    RemoveByDest(String),
    RemoveItem(String, String),
}

pub struct Watcher {
    items: Vec<TrayItem>,
    loaded: bool,
}

impl Watcher {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            loaded: false,
        }
    }

    pub fn items(&self) -> &[TrayItem] {
        &self.items
    }

    #[allow(dead_code)]
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn subscribe(&mut self, dbus: &DBus) -> Result<(), String> {
        dbus.add_match(
            "type='signal',interface='org.kde.StatusNotifierWatcher',path='/StatusNotifierWatcher'",
        )?;
        dbus.add_match("type='signal',interface='org.kde.StatusNotifierItem'")?;
        dbus.add_match(
            "type='signal',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesRemoved'",
        )?;
        dbus.add_match(
            "type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
        )?;
        self.reload_list(dbus)?;
        self.loaded = true;
        Ok(())
    }

    pub fn reload_list(&mut self, dbus: &DBus) -> Result<(), String> {
        let val = dbus.get_property(
            WATCHER_DEST,
            WATCHER_PATH,
            WATCHER_IFACE,
            "RegisteredStatusNotifierItems",
        )?;

        let list = Vec::<String>::try_from(val)
            .map_err(|e| format!("RegisteredStatusNotifierItems: not a string array: {e}"))?;

        let mut items = Vec::new();
        for raw in list {
            let (dest, path) = match split_item(&raw) {
                Some(x) => x,
                None => continue,
            };
            if let Ok(item) = read_item_props(dbus, &dest, &path) {
                items.push(item);
            }
        }
        self.items = items;
        Ok(())
    }

    pub fn classify(&self, msg: &Message) -> Option<ReloadKind> {
        if msg.message_type() != MessageType::Signal {
            return None;
        }
        let header = msg.header();
        let member = header.member().map(|m| m.as_str()).unwrap_or("");
        let iface = header.interface().map(|i| i.as_str()).unwrap_or("");
        let path = header.path().map(|p| p.as_str()).unwrap_or("");

        match (iface, member) {
            ("org.kde.StatusNotifierWatcher", "StatusNotifierItemRegistered")
            | ("org.kde.StatusNotifierWatcher", "StatusNotifierItemUnregistered") => {
                if path != WATCHER_PATH {
                    return None;
                }
                Some(ReloadKind::List)
            }
            ("org.kde.StatusNotifierItem", "NewTitle")
            | ("org.kde.StatusNotifierItem", "NewIcon")
            | ("org.kde.StatusNotifierItem", "NewAttentionIcon")
            | ("org.kde.StatusNotifierItem", "NewStatus") => {
                let sender = header.sender().map(|s| s.as_str()).unwrap_or("");
                let dest = self
                    .items
                    .iter()
                    .find(|it| {
                        it.path == path
                            && (sender.is_empty() || it.dest == sender || it.owner == sender)
                    })
                    .or_else(|| self.items.iter().find(|it| it.path == path))
                    .map(|it| it.dest.clone())?;
                Some(ReloadKind::Item(dest, path.to_string()))
            }
            ("org.freedesktop.DBus.ObjectManager", "InterfacesRemoved") => {
                let sender = header.sender().map(|s| s.as_str()).unwrap_or("");
                let (obj_path, ifaces): (OwnedObjectPath, Vec<String>) =
                    msg.body().deserialize().ok()?;
                if !ifaces.iter().any(|i| i == ITEM_IFACE) {
                    return None;
                }
                let p_str = obj_path.as_str();
                let exists = self.items.iter().any(|it| {
                    it.path == p_str
                        && (sender.is_empty() || it.dest == sender || it.owner == sender)
                });
                if !exists {
                    return None;
                }
                Some(ReloadKind::RemoveItem(
                    sender.to_string(),
                    p_str.to_string(),
                ))
            }
            ("org.freedesktop.DBus", "NameOwnerChanged") => {
                let (name, old_owner, new_owner): (String, String, String) =
                    msg.body().deserialize().ok()?;
                if !new_owner.is_empty() {
                    return None;
                }
                let matched_key = self.items.iter().find_map(|it| {
                    if it.dest == name || it.owner == name {
                        Some(name.clone())
                    } else if !old_owner.is_empty()
                        && (it.dest == old_owner || it.owner == old_owner)
                    {
                        Some(old_owner.clone())
                    } else {
                        None
                    }
                })?;
                Some(ReloadKind::RemoveByDest(matched_key))
            }
            _ => None,
        }
    }

    pub fn refresh_item(&mut self, dbus: &DBus, dest: &str, path: &str) -> bool {
        match read_item_props(dbus, dest, path) {
            Ok(new_item) => {
                for it in self.items.iter_mut() {
                    if it.dest == dest && it.path == path {
                        *it = new_item;
                        return true;
                    }
                }
                false
            }
            Err(_) => self.remove_item(dest, path),
        }
    }

    pub fn remove_by_dest(&mut self, dest: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|it| it.dest != dest && it.owner != dest);
        self.items.len() != before
    }

    pub fn remove_item(&mut self, sender_or_dest: &str, path: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|it| {
            !(it.path == path
                && (sender_or_dest.is_empty()
                    || it.dest == sender_or_dest
                    || it.owner == sender_or_dest))
        });
        self.items.len() != before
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
        let method = match button {
            1 => "Activate",
            3 => "SecondaryActivate",
            _ => "ContextMenu",
        };
        dbus.call_i32_pair(dest, path, ITEM_IFACE, method, x, y)
    }
}

pub fn split_item(s: &str) -> Option<(String, String)> {
    let slash = s.find('/')?;
    let dest = &s[..slash];
    let path = &s[slash..];
    if dest.is_empty() || path.is_empty() {
        return None;
    }
    Some((dest.to_string(), path.to_string()))
}

pub fn read_item_props(dbus: &DBus, dest: &str, path: &str) -> Result<TrayItem, String> {
    let owner = dbus
        .get_name_owner(dest)
        .ok_or_else(|| format!("no D-Bus owner for '{dest}'"))?;
    let title = get_property_string(dbus, &owner, path, ITEM_IFACE, "Title").unwrap_or_default();
    let icon_name =
        get_property_string(dbus, &owner, path, ITEM_IFACE, "IconName").unwrap_or_default();
    let status = get_property_string(dbus, &owner, path, ITEM_IFACE, "Status").unwrap_or_default();
    let needs_attention =
        get_property_bool(dbus, &owner, path, ITEM_IFACE, "NeedsAttention").unwrap_or(false);
    let icon_pixmap = get_property_pixmap(dbus, &owner, path, ITEM_IFACE, "IconPixmap");

    Ok(TrayItem {
        dest: dest.to_string(),
        owner,
        path: path.to_string(),
        title,
        icon_name,
        icon_pixmap,
        needs_attention,
        status,
    })
}

fn get_property_string(
    dbus: &DBus,
    dest: &str,
    path: &str,
    iface: &str,
    prop: &str,
) -> Option<String> {
    let val = dbus.get_property(dest, path, iface, prop).ok()?;
    String::try_from(val).ok()
}

fn get_property_bool(
    dbus: &DBus,
    dest: &str,
    path: &str,
    iface: &str,
    prop: &str,
) -> Option<bool> {
    let val = dbus.get_property(dest, path, iface, prop).ok()?;
    bool::try_from(val).ok()
}

fn get_property_pixmap(
    dbus: &DBus,
    dest: &str,
    path: &str,
    iface: &str,
    prop: &str,
) -> Option<IconPixmapData> {
    let val = dbus.get_property(dest, path, iface, prop).ok()?;
    let entries = Vec::<(i32, i32, Vec<u8>)>::try_from(val).ok()?;

    let mut best: Option<IconPixmapData> = None;
    for (w, h, argb) in entries {
        if w <= 0 || h <= 0 || argb.len() < (w * h * 4) as usize {
            continue;
        }
        let candidate = IconPixmapData {
            width: w,
            height: h,
            argb,
        };
        let replace = match &best {
            None => true,
            Some(b) => (candidate.width * candidate.height) > (b.width * b.height),
        };
        if replace {
            best = Some(candidate);
        }
    }
    best
}
