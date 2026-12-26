//! Структуры данных окна. Сериализуются в JSON для отправки клиентам.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BinaryKind {
    Native,
    Wine,
    Flatpak,
    Unknown,
}

impl From<nstk::BinaryKind> for BinaryKind {
    fn from(k: nstk::BinaryKind) -> Self {
        match k {
            nstk::BinaryKind::Native => BinaryKind::Native,
            nstk::BinaryKind::Wine => BinaryKind::Wine,
            nstk::BinaryKind::Flatpak => BinaryKind::Flatpak,
            nstk::BinaryKind::Unknown => BinaryKind::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u32,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub app_key: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub instance: String,
    #[serde(default)]
    pub exe_path: String,
    #[serde(default = "default_kind")]
    pub kind: BinaryKind,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub is_hidden: bool,
    #[serde(default)]
    pub skip_taskbar: bool,
    #[serde(default)]
    pub icon_path: Option<String>,
}

fn default_kind() -> BinaryKind {
    BinaryKind::Unknown
}
