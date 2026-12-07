//! settings.json / cats.json model, validation, migration and the mtime watcher.
//!
//! The file schema matches the Tauri line field for field, so the two builds
//! share one settings.json and can be switched without migrating anything.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod cats;

pub fn app_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("7paws")
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("7paws")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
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

pub fn migrate_legacy_settings(path: &Path) -> std::io::Result<()> {
    let _lock = writer_lock(path)?;
    if path.exists() {
        return Ok(());
    }
    let Some(parent) = path.parent().and_then(Path::parent) else {
        return Ok(());
    };
    let old = parent.join("cat-pet").join("settings.json");
    let bytes = match fs::read(old) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let value: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&bytes)?;
    decode(serde_json::Value::Object(value.clone()))?;
    replace(path, &value)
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
    pub cat_handoff_enabled: bool,
    pub show_key_labels: bool,
    pub white_outline: bool,
    pub keyboard_layout: String,
    pub language: String,
    pub theme: String,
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
            cat_handoff_enabled: true,
            show_key_labels: true,
            white_outline: false,
            keyboard_layout: "65".to_string(),
            language: "auto".to_string(),
            theme: "auto".to_string(),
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

pub const CAPTURE_BACKGROUNDS: [(&str, u32); 3] = [
    ("green", 0x00ff00),
    ("blue", 0x0000ff),
    ("magenta", 0xff00ff),
];

pub fn capture_background_color(id: &str) -> u32 {
    CAPTURE_BACKGROUNDS
        .iter()
        .find(|(name, _)| *name == id)
        .map_or(CAPTURE_BACKGROUNDS[0].1, |&(_, color)| color)
}

impl AppSettings {
    /// Clamps everything into its documented range, mirroring `config.rs`.
    pub fn normalize(&mut self) {
        self.scale = if self.scale.is_finite() {
            self.scale.clamp(0.1, 1.5)
        } else {
            0.6
        };
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.1, 1.0)
        } else {
            1.0
        };
        if !matches!(self.keyboard_layout.as_str(), "65" | "98" | "104") {
            self.keyboard_layout = "65".to_string();
        }
        if !matches!(self.language.as_str(), "auto" | "en" | "zh-CN" | "zh-TW") {
            self.language = "auto".to_string();
        }
        if !matches!(self.theme.as_str(), "auto" | "light" | "dark") {
            self.theme = "auto".to_string();
        }
        if !CAPTURE_BACKGROUNDS
            .iter()
            .any(|(name, _)| *name == self.capture_background)
        {
            self.capture_background = CAPTURE_BACKGROUNDS[0].0.to_string();
        }
        if self.coat.is_empty()
            || self.coat.len() > 32
            || !self
                .coat
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
        {
            self.coat = "tuxedo".to_string();
        }
        self.sleep_minutes = self.sleep_minutes.clamp(0, 120);
        self.reminder_interval_minutes = self.reminder_interval_minutes.clamp(1, 24 * 60);
        self.reminder_text = self.reminder_text.chars().take(120).collect();
    }
}

pub fn ui_language(setting: &str) -> &'static str {
    match setting {
        "en" => "en",
        "zh-CN" => "zh-CN",
        "zh-TW" => "zh-TW",
        _ => locale_language(&sys_locale::get_locale().unwrap_or_default()),
    }
}

fn locale_language(locale: &str) -> &'static str {
    let mut parts = locale.split(['-', '_', '.']);
    if !parts
        .next()
        .is_some_and(|part| part.eq_ignore_ascii_case("zh"))
    {
        return "en";
    }
    if parts.any(|part| {
        ["Hant", "HK", "MO", "TW"]
            .iter()
            .any(|v| part.eq_ignore_ascii_case(v))
    }) {
        "zh-TW"
    } else {
        "zh-CN"
    }
}

fn decode(value: serde_json::Value) -> std::io::Result<AppSettings> {
    let mut settings: AppSettings = serde_json::from_value(value)?;
    settings.normalize();
    Ok(settings)
}

pub fn try_load(path: &Path) -> std::io::Result<AppSettings> {
    let fields = serde_json::from_slice(&fs::read(path)?)?;
    decode(serde_json::Value::Object(fields))
}

pub fn load(path: &Path) -> AppSettings {
    try_load(path).unwrap_or_default()
}

fn directory(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn writer_lock(path: &Path) -> std::io::Result<fs::File> {
    fs::create_dir_all(directory(path))?;
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    // The lock inode must survive replacement of the settings file.
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(name)?;
    lock.lock()?;
    Ok(lock)
}

fn replace(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(directory(path))?;
    serde_json::to_writer_pretty(temp.as_file_mut(), value)?;
    temp.persist(path)?;
    Ok(())
}

pub fn save(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
    let _lock = writer_lock(path)?;
    replace(path, settings)
}

pub fn update(path: &Path, edit: impl FnOnce(&mut AppSettings)) -> std::io::Result<AppSettings> {
    let _lock = writer_lock(path)?;
    let (mut document, exists): (serde_json::Map<String, serde_json::Value>, _) =
        match fs::read(path) {
            Ok(bytes) => (serde_json::from_slice(&bytes)?, true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Default::default(), false),
            Err(err) => return Err(err),
        };
    let previous = decode(serde_json::Value::Object(document.clone()))?;
    let mut next = previous.clone();
    edit(&mut next);
    next.normalize();
    if !exists {
        replace(path, &next)?;
    } else if next != previous {
        let before = serde_json::to_value(previous)?;
        let after = serde_json::to_value(&next)?;
        for (key, value) in after.as_object().unwrap() {
            if before.get(key) != Some(value) {
                document.insert(key.clone(), value.clone());
            }
        }
        replace(path, &document)?;
    }
    Ok(next)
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
    let _lock = writer_lock(path)?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let mut document: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&bytes)?;
    if document.get("x").and_then(|x| x.as_i64()) == Some(i64::from(position.x))
        && document.get("y").and_then(|y| y.as_i64()) == Some(i64::from(position.y))
    {
        return Ok(());
    }
    document.insert("x".into(), position.x.into());
    document.insert("y".into(), position.y.into());
    replace(path, &document)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_migration_preserves_source_and_never_overwrites_a_destination() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("cat-pet");
        std::fs::create_dir(&old).unwrap();
        let source = old.join("settings.json");
        let destination = dir.path().join("7paws").join("settings.json");
        std::fs::write(&source, r#"{"scale":0.8,"future":{"v":9}}"#).unwrap();
        migrate_legacy_settings(&destination).unwrap();
        assert_eq!(try_load(&destination).unwrap().scale, 0.8);
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&destination).unwrap()).unwrap();
        assert_eq!(json["future"]["v"], 9);
        assert!(source.exists());
        update(&destination, |s| s.scale = 0.4).unwrap();
        migrate_legacy_settings(&destination).unwrap();
        assert_eq!(try_load(&destination).unwrap().scale, 0.4);
        let malformed = dir.path().join("bad").join("settings.json");
        std::fs::write(&source, "[]").unwrap();
        assert!(migrate_legacy_settings(&malformed).is_err());
        assert!(!malformed.exists());
    }

    #[test]
    fn edits_and_position_writes_preserve_other_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"x":-600,"y":240,"coat":"my-custom-cat","future":{"id":3}}"#,
        )
        .unwrap();
        update(&path, |s| s.opacity = 0.45).unwrap();
        save_window_position(&path, WindowPosition { x: -580, y: 220 }).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["x"], -580);
        assert_eq!(json["y"], 220);
        assert_eq!(json["future"]["id"], 3);
        assert_eq!(json["coat"], "my-custom-cat");
        assert_eq!(try_load(&path).unwrap().opacity, 0.45);
    }

    #[test]
    fn broken_file_survives_all_incremental_writers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for bytes in ["{", "null", "[]"] {
            fs::write(&path, bytes).unwrap();
            assert!(try_load(&path).is_err());
            assert!(update(&path, |s| s.scale = 1.0).is_err());
            assert!(save_window_position(&path, WindowPosition { x: 0, y: 0 }).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn outline_edits_persist_without_changing_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"coat":"my-cat","opacity":0.6,"future":{"v":7}}"#).unwrap();
        for enabled in [true, false, true] {
            update(&path, |settings| settings.white_outline = enabled).unwrap();
            update(&path, |settings| settings.language = "zh-CN".into()).unwrap();
            save_window_position(&path, WindowPosition { x: -400, y: 220 }).unwrap();
            let saved = try_load(&path).unwrap();
            assert_eq!(saved.white_outline, enabled);
            assert_eq!(saved.coat, "my-cat");
            assert_eq!(saved.opacity, 0.6);
            let json: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(json["whiteOutline"], enabled);
            assert_eq!(json["future"]["v"], 7);
        }
    }

    #[test]
    fn handoff_defaults_on_for_existing_settings_and_preserves_disabled_choice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"coat":"orange","opacity":0.6,"future":{"v":7}}"#).unwrap();
        assert!(try_load(&path).unwrap().cat_handoff_enabled);
        update(&path, |settings| settings.cat_handoff_enabled = false).unwrap();
        update(&path, |settings| settings.language = "zh-CN".into()).unwrap();
        save_window_position(&path, WindowPosition { x: -400, y: 220 }).unwrap();
        let saved = try_load(&path).unwrap();
        assert!(!saved.cat_handoff_enabled);
        assert_eq!(saved.coat, "orange");
        assert_eq!(saved.opacity, 0.6);
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["catHandoffEnabled"], false);
        assert_eq!(json["future"]["v"], 7);
    }

    #[test]
    fn concurrent_writers_apply_to_the_latest_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        update(&path, |s| s.sleep_minutes = 0).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| update(&path, |s| s.sleep_minutes += 1).unwrap());
            }
        });
        assert_eq!(try_load(&path).unwrap().sleep_minutes, 8);
    }

    #[test]
    fn language_follows_chinese_script_and_region() {
        for locale in ["zh-TW", "zh_HK", "zh-MO", "zh-Hant"] {
            assert_eq!(locale_language(locale), "zh-TW");
        }
        assert_eq!(locale_language("zh-Hans-CN"), "zh-CN");
        assert_eq!(locale_language("fr-FR"), "en");
        assert_eq!(ui_language("en"), "en");
    }

    #[test]
    fn theme_defaults_normalizes_and_survives_other_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"coat":"orange","language":"zh-CN","future":{"v":7}}"#,
        )
        .unwrap();
        assert_eq!(try_load(&path).unwrap().theme, "auto");
        for theme in ["light", "dark", "auto"] {
            update(&path, |s| s.theme = theme.into()).unwrap();
            update(&path, |s| s.opacity = 0.6).unwrap();
            let saved = try_load(&path).unwrap();
            assert_eq!(saved.theme, theme);
            assert_eq!(saved.coat, "orange");
            assert_eq!(saved.language, "zh-CN");
            let value: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(value["future"]["v"], 7);
        }
        let mut s = AppSettings {
            theme: "invalid".into(),
            ..Default::default()
        };
        s.normalize();
        assert_eq!(s.theme, "auto");
    }

    #[test]
    fn defaults_match_the_tauri_line() {
        let d = AppSettings::default();
        assert_eq!(d.scale, 0.6);
        assert_eq!(d.keyboard_layout, "65");
        assert_eq!(d.coat, "tuxedo");
        assert_eq!(d.sleep_minutes, 5);
        assert!(!d.click_through_locked);
        assert!(!d.white_outline);
    }

    #[test]
    fn normalize_clamps_and_falls_back() {
        let mut s = AppSettings {
            scale: 9.0,
            opacity: 0.0,
            keyboard_layout: "bad".into(),
            coat: "not a coat".into(),
            ..Default::default()
        };
        s.normalize();
        assert_eq!(s.scale, 1.5);
        assert_eq!(s.opacity, 0.1);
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
        assert!(json.contains("\"whiteOutline\""));
    }

    #[test]
    fn outline_defaults_off_for_existing_settings_and_round_trips_both_values() {
        let legacy: AppSettings = serde_json::from_str(r#"{"coat":"black","scale":0.8}"#).unwrap();
        assert!(!legacy.white_outline);
        for white_outline in [false, true] {
            let settings = AppSettings {
                white_outline,
                ..legacy.clone()
            };
            let json = serde_json::to_string(&settings).unwrap();
            assert_eq!(
                serde_json::from_str::<AppSettings>(&json).unwrap(),
                settings
            );
        }
    }
}
