//! Поиск иконок по стандарту Freedesktop с ленивым индексом `.desktop`-файлов.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use freedesktop_icons::lookup;

static CURRENT_ICON_THEME: RwLock<Option<String>> = RwLock::new(None);
static DESKTOP_INDEX: RwLock<Option<DesktopIndex>> = RwLock::new(None);

#[derive(Default)]
struct DesktopIndex {
    by_exec_full: HashMap<String, String>,
    by_exec_base: HashMap<String, String>,
    by_icon_lower: HashMap<String, String>,
}

impl DesktopIndex {
    fn build() -> Self {
        let mut idx = Self::default();
        let search_dirs = [
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
            dirs_home().join(".local/share/applications"),
            dirs_home().join(".local/share/applications/wine/Programs"),
        ];

        for dir in search_dirs {
            idx.scan_dir(&dir, 0);
        }
        idx
    }

    fn scan_dir(&mut self, dir: &Path, depth: usize) {
        if depth > 3 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                self.scan_dir(&path, depth + 1);
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                continue;
            }
            let Some((icon, exec)) = parse_desktop(&path) else {
                continue;
            };
            if icon.is_empty() {
                continue;
            }
            self.by_icon_lower
                .entry(icon.to_lowercase())
                .or_insert_with(|| icon.clone());

            if !exec.is_empty() {
                self.by_exec_full
                    .entry(exec.clone())
                    .or_insert_with(|| icon.clone());
                if let Some(base) = Path::new(&exec).file_name().and_then(|s| s.to_str()) {
                    if !base.is_empty() {
                        self.by_exec_base
                            .entry(base.to_lowercase())
                            .or_insert_with(|| icon.clone());
                    }
                }
            }
        }
    }

    fn lookup(&self, exe_path: &str, class: &str) -> Option<String> {
        if !exe_path.is_empty() {
            if let Some(icon) = self.by_exec_full.get(exe_path) {
                return Some(icon.clone());
            }
            if let Some(base) = Path::new(exe_path).file_name().and_then(|s| s.to_str()) {
                if let Some(icon) = self.by_exec_base.get(&base.to_lowercase()) {
                    return Some(icon.clone());
                }
            }
        }
        if !class.is_empty() {
            if let Some(icon) = self.by_icon_lower.get(&class.to_lowercase()) {
                return Some(icon.clone());
            }
        }
        None
    }
}

pub fn set_icon_theme(theme: Option<String>) {
    if let Ok(mut guard) = CURRENT_ICON_THEME.write() {
        *guard = theme;
    }
    invalidate_index();
}

pub fn invalidate_index() {
    if let Ok(mut guard) = DESKTOP_INDEX.write() {
        *guard = None;
    }
}

fn current_icon_theme() -> Option<String> {
    CURRENT_ICON_THEME.read().ok().and_then(|g| g.clone())
}

fn find_icon_name(exe_path: &str, class: &str) -> Option<String> {
    if let Ok(guard) = DESKTOP_INDEX.read() {
        if let Some(idx) = guard.as_ref() {
            return idx.lookup(exe_path, class);
        }
    }

    let built = DesktopIndex::build();
    let res = built.lookup(exe_path, class);
    if let Ok(mut guard) = DESKTOP_INDEX.write() {
        *guard = Some(built);
    }
    res
}

fn parse_desktop(path: &Path) -> Option<(String, String)> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut icon = String::new();
    let mut exec = String::new();

    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Icon=") {
            icon = rest.to_string();
        } else if let Some(rest) = line.strip_prefix("Exec=") {
            exec = rest.split_whitespace().next().unwrap_or("").to_string();
        }
    }

    if icon.is_empty() && exec.is_empty() {
        None
    } else {
        Some((icon, exec))
    }
}

pub fn find_icon_path(icon_name: &str) -> Option<PathBuf> {
    if icon_name.is_empty() {
        return None;
    }
    let p = Path::new(icon_name);
    if p.is_absolute() && p.exists() {
        return Some(p.to_path_buf());
    }

    if let Some(theme) = current_icon_theme() {
        if !theme.is_empty() {
            if let Some(found) = lookup(icon_name).with_theme(&theme).with_size(64).find() {
                return Some(found);
            }
        }
    }

    lookup(icon_name).with_size(64).find()
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn resolve_icon_path(exe_path: &str, class: &str) -> Option<PathBuf> {
    if let Some(icon_name) = find_icon_name(exe_path, class) {
        if let Some(p) = find_icon_path(&icon_name) {
            return Some(p);
        }
    }

    if !class.is_empty() {
        if let Some(p) = find_icon_path(class) {
            return Some(p);
        }
    }

    if !exe_path.is_empty() {
        if let Some(base) = Path::new(exe_path).file_stem().and_then(|s| s.to_str()) {
            if base.to_lowercase() != class.to_lowercase() {
                if let Some(p) = find_icon_path(base) {
                    return Some(p);
                }
            }
        }
    }

    None
}
