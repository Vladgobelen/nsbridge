//! Хранилище иконок на диске (кеш nsbridge).
//!
//! Структура:
//! ~/.cache/nsbridge/icons/<key>/
//!   └── icon.png   (нормализованный, 64×64)

use std::path::PathBuf;

/// Базовая папка для хранения иконок (единый источник истины в `nstk`).
pub fn base_dir() -> PathBuf {
    nstk::de_theme::icons_cache_dir()
}

/// Папка для конкретного приложения (по ключу группы).
pub fn app_dir(key: &str) -> PathBuf {
    base_dir().join(sanitize_key(key))
}

/// Очистить ключ от символов, недопустимых в имени папки.
fn sanitize_key(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Сохранить RGBA-байты как PNG в папку приложения.
pub fn save_icon_rgba(key: &str, w: u32, h: u32, rgba: &[u8]) -> Option<PathBuf> {
    let dir = app_dir(key);
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("icon.png");

    let file = std::fs::File::create(&path).ok()?;
    let w_buf = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w_buf, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;

    Some(path)
}

/// Вернуть путь к готовой иконке (если есть).
pub fn icon_path(key: &str) -> Option<PathBuf> {
    let p = app_dir(key).join("icon.png");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}
