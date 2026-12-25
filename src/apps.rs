//! Сканирование и кэширование `.desktop`-приложений для меню приложений панели.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

const CATEGORY_ORDER: &[&str] = &[
    "Интернет",
    "Разработка",
    "Игры",
    "Мультимедиа",
    "Графика",
    "Офис",
    "Система",
    "Утилиты",
    "Прочее",
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AppEntry {
    pub label: String,
    pub cmd: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AppCategory {
    pub label: String,
    pub apps: Vec<AppEntry>,
}

fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    let mut add = |p: PathBuf| {
        if !p.as_os_str().is_empty() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    };

    if let Some(home) = std::env::var_os("HOME") {
        add(PathBuf::from(home).join(".local/share/applications"));
    }

    if let Ok(xdg) = std::env::var("XDG_DATA_DIRS") {
        for base in xdg.split(':') {
            let trimmed = base.trim_end_matches('/');
            if !trimmed.is_empty() {
                add(PathBuf::from(trimmed).join("applications"));
            }
        }
    }

    add(PathBuf::from("/usr/share/applications"));
    add(PathBuf::from("/usr/local/share/applications"));
    dirs
}

fn clean_exec(cmd: &str) -> String {
    let mut parts = Vec::new();
    for tok in cmd.split_whitespace() {
        if tok.len() == 2 && tok.starts_with('%') {
            if let Some(ch) = tok.chars().nth(1) {
                if "fFuUdDnNickvm".contains(ch) {
                    continue;
                }
            }
        }
        parts.push(tok);
    }
    parts.join(" ")
}

fn map_category(cats_str: &str) -> &'static str {
    if cats_str.is_empty() {
        return "Прочее";
    }
    let c = format!(";{cats_str};");
    if c.contains(";Game;") {
        "Игры"
    } else if c.contains(";Network;")
        || c.contains(";WebBrowser;")
        || c.contains(";Email;")
        || c.contains(";InstantMessaging;")
    {
        "Интернет"
    } else if c.contains(";Development;") || c.contains(";IDE;") {
        "Разработка"
    } else if c.contains(";AudioVideo;")
        || c.contains(";Audio;")
        || c.contains(";Video;")
        || c.contains(";Player;")
    {
        "Мультимедиа"
    } else if c.contains(";Graphics;") || c.contains(";Photography;") {
        "Графика"
    } else if c.contains(";Office;") {
        "Офис"
    } else if c.contains(";System;") || c.contains(";Settings;") {
        "Система"
    } else if c.contains(";Utility;")
        || c.contains(";FileManager;")
        || c.contains(";TerminalEmulator;")
        || c.contains(";TextEditor;")
    {
        "Утилиты"
    } else {
        "Прочее"
    }
}

fn parse_desktop_file(path: &Path) -> Option<(&'static str, AppEntry)> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let mut entry_type = String::new();
    let mut name = String::new();
    let mut name_ru = String::new();
    let mut exec = String::new();
    let mut cats = String::new();
    let mut no_display = false;
    let mut hidden = false;

    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "Type" => entry_type = v.to_string(),
            "Name" => name = v.to_string(),
            "Name[ru]" => name_ru = v.to_string(),
            "Exec" => exec = clean_exec(v),
            "Categories" => cats = v.to_string(),
            "NoDisplay" if v.eq_ignore_ascii_case("true") => no_display = true,
            "Hidden" if v.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }

    if entry_type != "Application" || no_display || hidden {
        return None;
    }
    let label = if !name_ru.is_empty() { name_ru } else { name };
    if label.is_empty() || exec.is_empty() {
        return None;
    }

    Some((map_category(&cats), AppEntry { label, cmd: exec }))
}

fn collect_desktop_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_desktop_files(&path, depth + 1, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("desktop") {
            out.push(path);
        }
    }
}

pub fn scan_applications() -> Vec<AppCategory> {
    let mut grouped: Vec<(&str, Vec<AppEntry>)> =
        CATEGORY_ORDER.iter().map(|&c| (c, Vec::new())).collect();
    let mut seen_files = HashSet::new();

    for dir in desktop_dirs() {
        let mut files = Vec::new();
        collect_desktop_files(&dir, 0, &mut files);
        for filepath in files {
            let fname = filepath
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if fname.is_empty() || !seen_files.insert(fname) {
                continue;
            }
            if let Some((cat, app)) = parse_desktop_file(&filepath) {
                if let Some((_, list)) = grouped.iter_mut().find(|(c, _)| *c == cat) {
                    list.push(app);
                }
            }
        }
    }

    let mut result = Vec::new();
    for (cat, mut apps) in grouped {
        if !apps.is_empty() {
            apps.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
            result.push(AppCategory {
                label: cat.to_string(),
                apps,
            });
        }
    }
    result
}
