//! Протокол обмена сообщениями между `nsbridge` и клиентами (панелью).

use nstk::DeTheme;
use serde::{Deserialize, Serialize};

use crate::apps::AppCategory;
use crate::tray::TrayOut;
use crate::window::WindowInfo;

/// Сообщение от клиента (панели).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    Request,
    RefreshApps,
    ReloadTheme,
    ResolveIcon { key: String },
    Toggle { id: u32 },
    Activate { id: u32 },
    Close { id: u32 },
    SetSkipTaskbar { id: u32, skip: bool },
    TrayClick {
        dest: String,
        path: String,
        button: u8,
        x: i32,
        y: i32,
    },
}

/// Сформировать JSON `theme`.
pub fn encode_theme(theme: &DeTheme) -> String {
    #[derive(Serialize)]
    struct ThemeData<'a> {
        use_kde: bool,
        icon_theme: &'a Option<String>,
        panel_bg: u32,
        panel_fg: u32,
        button_bg: u32,
        button_hover: u32,
        button_pressed: u32,
        accent: u32,
        border: u32,
        popup_bg: u32,
        titlebar_active: u32,
        titlebar_inactive: u32,
    }
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        data: ThemeData<'a>,
    }
    let env = Envelope {
        kind: "theme",
        data: ThemeData {
            use_kde: theme.use_kde,
            icon_theme: &theme.icon_theme,
            panel_bg: theme.panel_bg,
            panel_fg: theme.panel_fg,
            button_bg: theme.button_bg,
            button_hover: theme.button_hover,
            button_pressed: theme.button_pressed,
            accent: theme.accent,
            border: theme.border,
            popup_bg: theme.popup_bg,
            titlebar_active: theme.titlebar_active,
            titlebar_inactive: theme.titlebar_inactive,
        },
    };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"theme","data":{}}"#.to_string())
}

/// Сформировать JSON `windows` (плоский список окон; группировкой управляет виджет).
pub fn encode_windows(windows: &[WindowInfo]) -> String {
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        data: &'a [WindowInfo],
    }
    let env = Envelope {
        kind: "windows",
        data: windows,
    };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"windows","data":[]}"#.to_string())
}

/// Сформировать JSON `apps` (категоризированный список `.desktop`-приложений).
pub fn encode_apps(categories: &[AppCategory]) -> String {
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        data: &'a [AppCategory],
    }
    let env = Envelope {
        kind: "apps",
        data: categories,
    };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"apps","data":[]}"#.to_string())
}

/// Сформировать JSON `tray`.
pub fn encode_tray(items: &[TrayOut]) -> String {
    #[derive(Serialize)]
    struct Out<'a> {
        dest: &'a str,
        path: &'a str,
        title: &'a str,
        icon_path: &'a Option<String>,
        needs_attention: bool,
        status: &'a str,
    }
    let data: Vec<Out> = items
        .iter()
        .map(|it| Out {
            dest: &it.dest,
            path: &it.path,
            title: &it.title,
            icon_path: &it.icon_path,
            needs_attention: it.needs_attention,
            status: &it.status,
        })
        .collect();
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        data: &'a [Out<'a>],
    }
    let env = Envelope {
        kind: "tray",
        data: &data,
    };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"tray","data":[]}"#.to_string())
}

/// Сформировать JSON `icon_resolved` по триггерному запросу клиента.
pub fn encode_icon_resolved(key: &str, icon_path: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        key: &'a str,
        icon_path: Option<&'a str>,
    }
    let env = Envelope {
        kind: "icon_resolved",
        key,
        icon_path,
    };
    serde_json::to_string(&env)
        .unwrap_or_else(|_| r#"{"type":"icon_resolved","key":"","icon_path":null}"#.to_string())
}

/// Сформировать JSON `time` при смене минуты или переводе часов.
pub fn encode_time(text: &str) -> String {
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        text: &'a str,
    }
    let env = Envelope { kind: "time", text };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"time","text":""}"#.to_string())
}
