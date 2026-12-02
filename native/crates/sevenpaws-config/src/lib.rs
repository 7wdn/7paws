//! settings.json / cats.json model, validation, migration and the mtime watcher.
//!
//! The file schema matches the Tauri line field for field, so the two builds
//! share one settings.json and can be switched without migrating anything.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub scale: f32,
    pub opacity: f32,
    pub always_on_top: bool,
    pub click_through_locked: bool,
    pub purr_pet: bool,
    pub purr_sleep: bool,
    pub autostart: bool,
    pub run_as_admin: bool,
    pub privacy_mode: bool,
    pub left_mouse: bool,
    pub coat: String,
    pub sleep_minutes: u32,
    pub idle_actions: bool,
    pub show_key_labels: bool,
    pub keyboard_layout: String,
    pub language: String,
    pub capture_background: String,
    pub stream_green_screen: bool,
    pub show_tray_icon: bool,
    pub mcp_enabled: bool,
    pub reminder_enabled: bool,
    pub reminder_text_enabled: bool,
    pub reminder_text: String,
    pub reminder_interval_minutes: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            scale: 0.6,
            opacity: 1.0,
            always_on_top: true,
            click_through_locked: false,
            purr_pet: true,
            purr_sleep: false,
            autostart: false,
            run_as_admin: false,
            privacy_mode: false,
            left_mouse: false,
            coat: "tuxedo".to_string(),
            sleep_minutes: 5,
            idle_actions: true,
            show_key_labels: true,
            keyboard_layout: "65".to_string(),
            language: "auto".to_string(),
            capture_background: "green".to_string(),
            stream_green_screen: false,
            show_tray_icon: true,
            mcp_enabled: true,
            reminder_enabled: false,
            reminder_text_enabled: true,
            reminder_text: String::new(),
            reminder_interval_minutes: 30,
        }
    }
}

/// The built-in coat ids; a `coat` outside this list and outside cats.json
/// falls back to tuxedo, exactly like the Tauri line.
pub const COAT_IDS: [&str; 13] = [
    "tuxedo",
    "orange",
    "tabby",
    "calico",
    "siamese",
    "black",
    "white",
    "blue",
    "gray-white",
    "orange-white",
    "tortie",
    "cream",
    "silver",
];

impl AppSettings {
    /// Clamps everything into its documented range, mirroring `config.rs`.
    pub fn normalize(&mut self) {
        self.scale = if self.scale.is_finite() {
            self.scale.clamp(0.1, 1.5)
        } else {
            0.6
        };
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.2, 1.0)
        } else {
            1.0
        };
        if !matches!(self.keyboard_layout.as_str(), "65" | "98" | "104") {
            self.keyboard_layout = "65".to_string();
        }
        if !matches!(self.language.as_str(), "auto" | "en" | "zh-CN" | "zh-TW") {
            self.language = "auto".to_string();
        }
        if !matches!(
            self.capture_background.as_str(),
            "green" | "blue" | "magenta"
        ) {
            self.capture_background = "green".to_string();
        }
        if !COAT_IDS.contains(&self.coat.as_str())
            && !self.coat.chars().all(|c| c.is_ascii_hexdigit())
        {
            // Custom ids are hex-like; anything else falls back.
            self.coat = "tuxedo".to_string();
        }
        self.sleep_minutes = self.sleep_minutes.clamp(0, 120);
        self.reminder_interval_minutes = self.reminder_interval_minutes.clamp(1, 24 * 60);
    }
}

/// Reads settings.json; a missing or broken file yields defaults.
pub fn load(path: &Path) -> AppSettings {
    let Ok(content) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&content) else {
        return AppSettings::default();
    };
    parsed.normalize();
    parsed
}

/// Writes settings.json atomically (temp file then rename) so a half-written
/// file can never leave the next launch without settings.
pub fn save(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pretty = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, pretty)?;
    fs::rename(&temp, path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

/// Reads `x`/`y` from a settings.json for placement.
pub fn load_window_position(path: &Path) -> Option<WindowPosition> {
    let settings = load(path);
    Some(WindowPosition {
        x: settings.x?,
        y: settings.y?,
    })
}

/// Writes `x`/`y` back without touching any other key.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_tauri_line() {
        let d = AppSettings::default();
        assert_eq!(d.scale, 0.6);
        assert_eq!(d.keyboard_layout, "65");
        assert_eq!(d.coat, "tuxedo");
        assert_eq!(d.sleep_minutes, 5);
        assert!(!d.click_through_locked);
    }

    #[test]
    fn normalize_clamps_and_falls_back() {
        let mut s = AppSettings {
            scale: 9.0,
            opacity: 0.0,
            keyboard_layout: "bad".into(),
            coat: "not-a-coat".into(),
            ..Default::default()
        };
        s.normalize();
        assert_eq!(s.scale, 1.5);
        assert_eq!(s.opacity, 0.2);
        assert_eq!(s.keyboard_layout, "65");
        assert_eq!(s.coat, "tuxedo");
    }

    #[test]
    fn settings_round_trip_through_json() {
        let s = AppSettings {
            coat: "orange".into(),
            keyboard_layout: "104".into(),
            scale: 0.8,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn camel_case_keys_match_the_tauri_file() {
        let json = serde_json::to_string(&AppSettings::default()).unwrap();
        assert!(json.contains("\"keyboardLayout\""));
        assert!(json.contains("\"clickThroughLocked\""));
        assert!(json.contains("\"sleepMinutes\""));
    }
}
