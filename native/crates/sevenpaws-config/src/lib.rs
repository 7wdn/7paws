//! settings.json / cats.json model, validation, migration and the mtime watcher.
//!
//! Phase 3; ported from the Tauri line with identical file schemas. The Phase 0
//! spike only reads and writes the window position, preserving every other key.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

pub fn app_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("7paws")
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        home.join(".config").join("7paws")
    }
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

fn as_i32(value: &serde_json::Value) -> Option<i32> {
    value.as_i64().and_then(|v| i32::try_from(v).ok())
}

/// Reads `x`/`y` from a settings.json; a missing or unparsable file yields
/// `None` (the caller falls back to the default placement).
pub fn load_window_position(path: &Path) -> Option<WindowPosition> {
    let content = fs::read_to_string(path).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&content).ok()?;
    Some(WindowPosition {
        x: as_i32(parsed.get("x")?)?,
        y: as_i32(parsed.get("y")?)?,
    })
}

/// Writes `x`/`y` back without touching any other key. A missing file is left
/// alone: the full settings model arrives in Phase 3.
pub fn save_window_position(path: &Path, position: WindowPosition) -> std::io::Result<()> {
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let mut parsed: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&content).unwrap_or_default();
    parsed.insert("x".into(), position.x.into());
    parsed.insert("y".into(), position.y.into());
    let pretty = serde_json::to_string_pretty(&serde_json::Value::Object(parsed))
        .map_err(std::io::Error::other)?;
    fs::write(path, pretty)
}
