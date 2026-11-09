//! The client's `useCustomThemes`: themes somebody brought with them, kept as
//! the anchors rather than CSS, and which one is in use. Storage is two
//! strings, `theme.custom.themes` and `theme.custom.active`; the caller keeps them.

use super::document::{decode_gryt_theme, GrytTheme};
use super::presets::preset;
use super::share::theme_json;
use serde_json::{json, Value};

pub const THEMES_KEY: &str = "theme.custom.themes";
pub const ACTIVE_KEY: &str = "theme.custom.active";
/// So a library preset can't collide with a saved id.
const PRESET_PREFIX: &str = "preset:";

pub fn preset_theme_id(id: &str) -> String {
    format!("{PRESET_PREFIX}{id}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedTheme {
    pub id: String,
    pub name: String,
    pub theme: GrytTheme,
    /// Epoch millis, so the list keeps the order they arrived in.
    pub saved_at: f64,
}

/// `readThemes`: every entry back through the theme parser, since storage is
/// editable. An entry with no `theme` at all throws there, which empties the list.
pub fn read_themes(raw: Option<&str>) -> Vec<SavedTheme> {
    let Some(Ok(Value::Array(rows))) = raw.map(serde_json::from_str::<Value>) else { return Vec::new() };
    let mut out = Vec::new();
    for row in rows {
        let Value::Object(row) = row else { continue };
        let (Some(Value::String(id)), Some(Value::String(name))) = (row.get("id"), row.get("name")) else { continue };
        let Some(theme) = row.get("theme") else { return Vec::new() };
        let Some((theme, _)) = decode_gryt_theme(&theme.to_string()) else { continue };
        let saved_at = row.get("savedAt").and_then(Value::as_f64).unwrap_or(0.0);
        out.push(SavedTheme { id: id.clone(), name: name.clone(), theme, saved_at });
    }
    out
}

/// `writeThemes`.
pub fn write_themes(themes: &[SavedTheme]) -> String {
    let rows: Vec<Value> = themes
        .iter()
        .map(|t| {
            let theme: Value = serde_json::from_str(&theme_json(&t.theme)).expect("a theme");
            json!({ "id": t.id, "name": t.name, "theme": theme, "savedAt": t.saved_at })
        })
        .collect();
    Value::Array(rows).to_string()
}

/// `newId`: `theme-` and the time and five random characters, both base 36.
pub fn new_id(now_ms: u64, random: f64) -> String {
    let base36 = |mut n: u64| {
        let mut s = Vec::new();
        loop {
            s.push(char::from_digit((n % 36) as u32, 36).expect("a digit"));
            n /= 36;
            if n == 0 {
                break;
            }
        }
        s.iter().rev().collect::<String>()
    };
    let mut r = random;
    let tail: String = (0..5)
        .map(|_| {
            r *= 36.0;
            let d = r.floor();
            r -= d;
            char::from_digit(d as u32 % 36, 36).expect("a digit")
        })
        .collect();
    format!("theme-{}-{tail}", base36(now_ms))
}

/// The store: the saved list and which one is in use.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedThemes {
    pub themes: Vec<SavedTheme>,
    active_id: Option<String>,
}

impl SavedThemes {
    pub fn load(themes_raw: Option<&str>, active_raw: Option<&str>) -> Self {
        SavedThemes { themes: read_themes(themes_raw), active_id: active_raw.map(String::from) }
    }

    /// `persist(readThemes()…)`: every change starts from storage read back, so
    /// the entries are decoded again. Gryt does the same, quirks and all.
    fn reread(&mut self) {
        self.themes = read_themes(Some(&write_themes(&self.themes)));
    }

    /// What to write back: the themes, and the active id or nothing.
    pub fn storage(&self) -> (String, Option<String>) {
        (write_themes(&self.themes), self.active_id.clone())
    }

    /// `saveTheme`: added at the end under `id`, named in the document too, and put in use.
    pub fn save(&mut self, id: String, name: &str, theme: &GrytTheme, now_ms: f64) -> String {
        let trimmed = crate::js::trim(name);
        let label = if trimmed.is_empty() { "Imported theme".to_string() } else { trimmed.to_string() };
        self.reread();
        self.themes.push(SavedTheme { id: id.clone(), name: label.clone(), theme: GrytTheme { name: Some(label), ..theme.clone() }, saved_at: now_ms });
        self.active_id = Some(id.clone());
        id
    }

    /// `renameTheme`: a blank name changes nothing.
    pub fn rename(&mut self, id: &str, name: &str) {
        let trimmed = crate::js::trim(name);
        if trimmed.is_empty() {
            return;
        }
        self.reread();
        for entry in self.themes.iter_mut().filter(|e| e.id == id) {
            entry.name = trimmed.into();
            entry.theme.name = Some(trimmed.into());
        }
    }

    /// `deleteTheme`: deleting the one in use falls back to Gryt's own.
    pub fn delete(&mut self, id: &str) {
        self.reread();
        self.themes.retain(|e| e.id != id);
        if self.active_id.as_deref() == Some(id) {
            self.active_id = None;
        }
    }

    pub fn set_active(&mut self, id: Option<&str>) {
        self.active_id = id.map(String::from);
    }

    /// The theme in use: a library preset as `preset:<id>`, or a saved one.
    /// `None` is Gryt's own, which is also what an id that went missing reads as.
    pub fn active_theme(&self) -> Option<&GrytTheme> {
        let id = self.active_id.as_deref()?;
        match id.strip_prefix(PRESET_PREFIX) {
            Some(p) => preset(p).map(|p| &p.theme),
            None => self.themes.iter().find(|e| e.id == id).map(|e| &e.theme),
        }
    }

    /// `activeId`, or `None` when it points at nothing.
    pub fn active_id(&self) -> Option<&str> {
        self.active_theme().and(self.active_id.as_deref())
    }
}
