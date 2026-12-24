//! Протокол обмена сообщениями между `nsbridge` и клиентами (панелью).

use serde::{Deserialize, Serialize};

use crate::group::AppGroup;
use crate::theme::DeTheme;
use crate::tray::TrayOut;

/// Сообщение от клиента (панели).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    Request,
    ReloadTheme,
    ResolveIcon { key: String },
    Toggle { id: u32 },
    Activate { id: u32 },
    Close { id: u32 },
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
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        data: &'a DeTheme,
    }
    let env = Envelope { kind: "theme", data: theme };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"theme","data":{}}"#.to_string())
}

/// Сформировать JSON `groups`.
pub fn encode_groups(groups: &[AppGroup]) -> String {
    #[derive(Serialize)]
    struct Envelope<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        data: &'a [AppGroup],
    }
    let env = Envelope { kind: "groups", data: groups };
    serde_json::to_string(&env).unwrap_or_else(|_| r#"{"type":"groups","data":[]}"#.to_string())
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
    let env = Envelope { kind: "tray", data: &data };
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
