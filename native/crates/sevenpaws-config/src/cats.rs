use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{AppSettings, COAT_IDS, directory, replace, update, writer_lock};

pub const MAX_SPOTS: usize = 24;
pub const PATTERNS: [&str; 4] = ["solid", "bicolor", "tabby", "calico"];

pub fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatSpot {
    pub part: String,
    pub x: f64,
    pub y: f64,
    pub rx: f64,
    pub ry: f64,
    pub rotation: f64,
    pub color: String,
    pub opacity: f64,
}

impl Default for CatSpot {
    fn default() -> Self {
        Self {
            part: "body".into(),
            x: 0.5,
            y: 0.5,
            rx: 0.08,
            ry: 0.08,
            rotation: 0.0,
            color: "#ffffff".into(),
            opacity: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomCat {
    pub id: String,
    pub name: String,
    pub fur: String,
    pub patch: String,
    pub accent: String,
    pub eye: String,
    pub eye2: String,
    pub pattern: String,
    pub spots: Vec<CatSpot>,
}

impl Default for CustomCat {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "我的猫".into(),
            fur: "#151515".into(),
            patch: "#f8f6ef".into(),
            accent: "#e9973f".into(),
            eye: "#e2b93b".into(),
            eye2: String::new(),
            pattern: "bicolor".into(),
            spots: Vec::new(),
        }
    }
}

pub fn sanitize_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let id: String = cleaned.trim_matches('-').chars().take(32).collect();
    if id.is_empty() { "my-cat".into() } else { id }
}

impl CustomCat {
    pub fn normalize(&mut self) {
        self.id = sanitize_id(&self.id);
        self.name = self.name.trim().chars().take(16).collect();
        if self.name.is_empty() {
            self.name = Self::default().name;
        }
        let fallback = Self::default();
        for (field, default) in [
            (&mut self.fur, fallback.fur),
            (&mut self.patch, fallback.patch),
            (&mut self.accent, fallback.accent),
            (&mut self.eye, fallback.eye),
        ] {
            if !is_hex_color(field) {
                *field = default;
            }
        }
        if !is_hex_color(&self.eye2) {
            self.eye2 = self.eye.clone();
        }
        if !PATTERNS.contains(&self.pattern.as_str()) {
            self.pattern = fallback.pattern;
        }
        self.spots.truncate(MAX_SPOTS);
        for spot in &mut self.spots {
            if spot.part != "head" {
                spot.part = "body".into();
            }
            spot.x = spot.x.clamp(0.0, 1.0);
            spot.y = spot.y.clamp(0.0, 1.0);
            spot.rx = spot.rx.clamp(0.005, 0.6);
            spot.ry = spot.ry.clamp(0.005, 0.6);
            spot.rotation = spot.rotation.rem_euclid(360.0);
            spot.opacity = spot.opacity.clamp(0.0, 1.0);
            if !is_hex_color(&spot.color) {
                spot.color = "#ffffff".into();
            }
        }
    }
}

pub fn path(settings_path: &Path) -> PathBuf {
    directory(settings_path).join("cats.json")
}

pub fn load(settings_path: &Path) -> io::Result<Vec<CustomCat>> {
    let bytes = match fs::read(path(settings_path)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut cats: Vec<CustomCat> = serde_json::from_slice(&bytes)?;
    let mut seen = HashSet::new();
    for cat in &mut cats {
        cat.normalize();
    }
    cats.retain(|cat| !COAT_IDS.contains(&cat.id.as_str()) && seen.insert(cat.id.clone()));
    Ok(cats)
}

pub fn save(settings_path: &Path, cats: &[CustomCat]) -> io::Result<()> {
    let target = path(settings_path);
    let _lock = writer_lock(&target)?;
    replace(&target, &cats)
}

fn unique_id(base: &str, cats: &[CustomCat]) -> String {
    let base = sanitize_id(base);
    let available = |id: &str| !COAT_IDS.contains(&id) && !cats.iter().any(|cat| cat.id == id);
    if available(&base) {
        return base;
    }
    for n in 2_u64.. {
        let suffix = format!("-{n}");
        let root = &base[..base.len().min(32 - suffix.len())];
        let candidate = format!("{root}{suffix}");
        if available(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

pub fn upsert(settings_path: &Path, mut cat: CustomCat, activate: bool) -> io::Result<CustomCat> {
    let target = path(settings_path);
    let _lock = writer_lock(&target)?;
    let mut cats = load(settings_path)?;
    if cat.id.trim().is_empty() {
        cat.id = unique_id(&cat.name, &cats);
    }
    cat.normalize();
    if COAT_IDS.contains(&cat.id.as_str()) {
        cat.id = unique_id(&format!("{}-custom", cat.id), &cats);
    }
    if activate {
        readable_settings(settings_path)?;
    }
    if let Some(existing) = cats.iter_mut().find(|c| c.id == cat.id) {
        *existing = cat.clone();
    } else {
        cats.push(cat.clone());
    }
    replace(&target, &cats)?;
    if activate {
        update(settings_path, |s| s.coat = cat.id.clone())?;
    }
    Ok(cat)
}

pub fn edit(
    settings_path: &Path,
    id: &str,
    edit: impl FnOnce(&mut CustomCat),
) -> io::Result<CustomCat> {
    let target = path(settings_path);
    let _lock = writer_lock(&target)?;
    let mut cats = load(settings_path)?;
    let cat = cats
        .iter_mut()
        .find(|cat| cat.id == id)
        .ok_or_else(|| not_found(id))?;
    edit(cat);
    cat.id = id.into();
    cat.normalize();
    let saved = cat.clone();
    replace(&target, &cats)?;
    Ok(saved)
}

fn readable_settings(path: &Path) -> io::Result<AppSettings> {
    match crate::try_load(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(AppSettings::default()),
        other => other,
    }
}

pub fn resolve(settings: &mut AppSettings, cats: &[CustomCat]) {
    if !COAT_IDS.contains(&settings.coat.as_str()) && !cats.iter().any(|c| c.id == settings.coat) {
        settings.coat = "tuxedo".into();
    }
}

pub fn select(settings_path: &Path, id: &str) -> io::Result<AppSettings> {
    let _lock = writer_lock(&path(settings_path))?;
    let cats = load(settings_path)?;
    if !COAT_IDS.contains(&id) && !cats.iter().any(|c| c.id == id) {
        return Err(not_found(id));
    }
    update(settings_path, |s| s.coat = id.into())
}

pub fn delete(settings_path: &Path, id: &str) -> io::Result<AppSettings> {
    if COAT_IDS.contains(&id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Built-in cats cannot be deleted.",
        ));
    }
    let target = path(settings_path);
    let _lock = writer_lock(&target)?;
    let mut cats = load(settings_path)?;
    if !cats.iter().any(|c| c.id == id) {
        return Err(not_found(id));
    }
    readable_settings(settings_path)?;
    cats.retain(|c| c.id != id);
    replace(&target, &cats)?;
    update(settings_path, |s| {
        if s.coat == id {
            s.coat = "tuxedo".into();
        }
    })
}

fn not_found(id: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("Cat '{id}' not found."))
}

pub fn from_code(raw: &str, default_name: &str) -> serde_json::Result<CustomCat> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let object =
        serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(value.clone())?;
    let mut cat: CustomCat = serde_json::from_value(serde_json::Value::Object(object))?;
    cat.id.clear();
    if value
        .get("name")
        .and_then(|v| v.as_str())
        .is_none_or(|name| name.trim().is_empty())
    {
        cat.name = default_name.into();
    }
    Ok(cat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_slugs_and_heterochromia_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        fs::write(
            path(&settings),
            r##"[{"id":"my-orange-tabby","eye":"#123456"}]"##,
        )
        .unwrap();
        let cats = load(&settings).unwrap();
        assert_eq!(cats[0].id, "my-orange-tabby");
        assert_eq!(cats[0].eye2, "#123456");
        select(&settings, &cats[0].id).unwrap();
        assert_eq!(crate::try_load(&settings).unwrap().coat, cats[0].id);
    }

    #[test]
    fn edit_import_and_delete_preserve_siblings_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        fs::write(
            &settings,
            r#"{"x":40,"autostart":true,"reminderEnabled":true,"future":{"v":7}}"#,
        )
        .unwrap();
        let a = upsert(
            &settings,
            CustomCat {
                name: "Kitty".into(),
                ..Default::default()
            },
            true,
        )
        .unwrap();
        let b = upsert(
            &settings,
            CustomCat {
                name: "Kitty".into(),
                ..Default::default()
            },
            false,
        )
        .unwrap();
        assert_ne!(a.id, b.id);
        edit(&settings, &a.id, |c| {
            c.eye2 = "#aabbcc".into();
            c.fur = "#abcdef".into();
        })
        .unwrap();
        assert_eq!(load(&settings).unwrap()[1], b);
        let json: serde_json::Value =
            serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
        assert_eq!(json["future"]["v"], 7);
        assert_eq!(json["x"], 40);
        assert_eq!(json["autostart"], true);
        assert_eq!(json["reminderEnabled"], true);
        assert!(delete(&settings, "orange").is_err());
        let s = delete(&settings, &a.id).unwrap();
        assert_eq!(s.coat, "tuxedo");
        assert_eq!(load(&settings).unwrap(), vec![b]);
    }

    #[test]
    fn bad_files_are_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let target = path(&settings);
        fs::write(&target, "{").unwrap();
        assert!(upsert(&settings, CustomCat::default(), true).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "{");
        fs::write(&target, "[]").unwrap();
        fs::write(&settings, "{").unwrap();
        assert!(upsert(&settings, CustomCat::default(), true).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "[]");
        assert_eq!(fs::read_to_string(&settings).unwrap(), "{");
    }

    #[test]
    fn ids_stay_bounded_and_builtin_collisions_are_renamed() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let a = upsert(
            &settings,
            CustomCat {
                id: "orange".into(),
                ..Default::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(a.id, "orange-custom");
        let long = "a".repeat(32);
        for _ in 0..2 {
            upsert(
                &settings,
                CustomCat {
                    name: long.clone(),
                    ..Default::default()
                },
                false,
            )
            .unwrap();
        }
        assert!(load(&settings).unwrap().iter().all(|c| c.id.len() <= 32));
        let mut cat = from_code(r##"{"id":"orange","eye":"#123456"}"##, "Imported cat").unwrap();
        assert!(cat.id.is_empty());
        cat.normalize();
        assert_eq!(cat.eye2, "#123456");
        for raw in ["null", "[]", "7", "{"] {
            assert!(from_code(raw, "Cat").is_err());
        }
    }
}
