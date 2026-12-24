//! Чтение настройки темы (~/.config/nsde/theme.json) и парсинг ~/.config/kdeglobals.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeSettings {
    #[serde(default)]
    pub use_kde_theme: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeTheme {
    pub use_kde: bool,
    pub icon_theme: Option<String>,
    pub panel_bg: u32,
    pub panel_fg: u32,
    pub button_bg: u32,
    pub button_hover: u32,
    pub button_pressed: u32,
    pub accent: u32,
    pub border: u32,
    pub popup_bg: u32,
    pub titlebar_active: u32,
    pub titlebar_inactive: u32,
}

impl DeTheme {
    pub fn default_nsde() -> Self {
        Self {
            use_kde: false,
            icon_theme: None,
            panel_bg: 0xFF202020,
            panel_fg: 0xFFFFFFFF,
            button_bg: 0xFF303030,
            button_hover: 0xFF505050,
            button_pressed: 0xFF404040,
            accent: 0xFF2A6AD0,
            border: 0xFF505050,
            popup_bg: 0xFF282A34,
            titlebar_active: 0xFF2C3242,
            titlebar_inactive: 0xFF22242C,
        }
    }

    pub fn load_current() -> Self {
        let cfg_path = settings_path();
        let use_kde = read_use_kde_flag();
        eprintln!(
            "[THEME-TRACE:BRIDGE] settings_path='{}' use_kde_theme={}",
            cfg_path.display(),
            use_kde
        );
        if !use_kde {
            let def = Self::default_nsde();
            eprintln!(
                "[THEME-TRACE:BRIDGE] using NSDE default theme: panel_bg=0x{:08x} button_bg=0x{:08x} accent=0x{:08x}",
                def.panel_bg, def.button_bg, def.accent
            );
            return def;
        }
        match Self::from_kdeglobals() {
            Some(th) => {
                eprintln!(
                    "[THEME-TRACE:BRIDGE] loaded KDE theme: icon_theme={:?} panel_bg=0x{:08x} panel_fg=0x{:08x} button_bg=0x{:08x} accent=0x{:08x}",
                    th.icon_theme, th.panel_bg, th.panel_fg, th.button_bg, th.accent
                );
                th
            }
            None => {
                eprintln!("[THEME-TRACE:BRIDGE] ~/.config/kdeglobals not found or unreadable, falling back to default");
                let mut d = Self::default_nsde();
                d.use_kde = true;
                d
            }
        }
    }

    pub fn from_kdeglobals() -> Option<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let path = home.join(".config/kdeglobals");
        let content = std::fs::read_to_string(&path).ok()?;

        let mut section = String::new();
        let mut icon_theme: Option<String> = None;
        let mut win_bg: Option<u32> = None;
        let mut win_fg: Option<u32> = None;
        let mut btn_bg: Option<u32> = None;
        let mut sel_bg: Option<u32> = None;
        let mut view_bg: Option<u32> = None;
        let mut wm_active: Option<u32> = None;
        let mut wm_inactive: Option<u32> = None;

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].to_string();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();

            match (section.as_str(), k) {
                ("Icons", "Theme") if !v.is_empty() => {
                    icon_theme = Some(v.to_string());
                }
                ("Colors:Window", "BackgroundNormal") => win_bg = parse_rgb_triplet(v),
                ("Colors:Window", "ForegroundNormal") => win_fg = parse_rgb_triplet(v),
                ("Colors:Button", "BackgroundNormal") => btn_bg = parse_rgb_triplet(v),
                ("Colors:Selection", "BackgroundNormal") => sel_bg = parse_rgb_triplet(v),
                ("Colors:View", "BackgroundNormal") => view_bg = parse_rgb_triplet(v),
                ("WM", "activeBackground") => wm_active = parse_rgb_triplet(v),
                ("WM", "inactiveBackground") => wm_inactive = parse_rgb_triplet(v),
                _ => {}
            }
        }

        let base = Self::default_nsde();
        let panel_bg = win_bg.unwrap_or(base.panel_bg);
        let panel_fg = win_fg.unwrap_or(base.panel_fg);
        let button_bg = btn_bg.unwrap_or_else(|| shift_brightness(panel_bg, 14));
        let accent = sel_bg.unwrap_or(base.accent);
        let popup_bg = view_bg.unwrap_or_else(|| shift_brightness(panel_bg, 8));
        let button_hover = blend_colors(button_bg, accent, 0.35);
        let button_pressed = blend_colors(button_bg, accent, 0.55);
        let border = blend_colors(panel_bg, panel_fg, 0.25);
        let titlebar_active = wm_active.unwrap_or_else(|| blend_colors(panel_bg, accent, 0.28));
        let titlebar_inactive = wm_inactive.unwrap_or(panel_bg);

        Some(Self {
            use_kde: true,
            icon_theme,
            panel_bg,
            panel_fg,
            button_bg,
            button_hover,
            button_pressed,
            accent,
            border,
            popup_bg,
            titlebar_active,
            titlebar_inactive,
        })
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("nsde/theme.json");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join(".config/nsde/theme.json")
}

pub fn read_use_kde_flag() -> bool {
    let Ok(content) = std::fs::read_to_string(settings_path()) else {
        return false;
    };
    serde_json::from_str::<ThemeSettings>(&content)
        .map(|s| s.use_kde_theme)
        .unwrap_or(false)
}

fn parse_rgb_triplet(s: &str) -> Option<u32> {
    let mut parts = s.split(',');
    let r: u8 = parts.next()?.trim().parse().ok()?;
    let g: u8 = parts.next()?.trim().parse().ok()?;
    let b: u8 = parts.next()?.trim().parse().ok()?;
    Some(0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
}

fn shift_brightness(argb: u32, delta: i32) -> u32 {
    let r = (((argb >> 16) & 0xFF) as i32 + delta).clamp(0, 255) as u32;
    let g = (((argb >> 8) & 0xFF) as i32 + delta).clamp(0, 255) as u32;
    let b = ((argb & 0xFF) as i32 + delta).clamp(0, 255) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

fn blend_colors(c1: u32, c2: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let r1 = ((c1 >> 16) & 0xFF) as f32;
    let g1 = ((c1 >> 8) & 0xFF) as f32;
    let b1 = (c1 & 0xFF) as f32;
    let r2 = ((c2 >> 16) & 0xFF) as f32;
    let g2 = ((c2 >> 8) & 0xFF) as f32;
    let b2 = (c2 & 0xFF) as f32;
    let r = (r1 * (1.0 - t) + r2 * t).round().clamp(0.0, 255.0) as u32;
    let g = (g1 * (1.0 - t) + g2 * t).round().clamp(0.0, 255.0) as u32;
    let b = (b1 * (1.0 - t) + b2 * t).round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}
