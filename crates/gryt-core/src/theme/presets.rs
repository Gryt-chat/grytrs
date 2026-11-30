use super::document::{theme_from_json, GrytTheme};
use serde_json::Value;
use std::sync::OnceLock;

pub const COLLECTIONS: [(&str, &str); 10] = [
    ("Gryt", "What the library ships, and the ones that show its range."),
    ("Owl", "The six palettes the owl avatars are drawn from."),
    ("Midnight", "For dark rooms and OLED panels."),
    ("Winter", "Cold light, long nights."),
    ("Spring", "New growth and wet weather."),
    ("Summer", "Heat, water and late light."),
    ("Autumn", "The turn, from gold to grey."),
    ("Nature", "Places rather than seasons."),
    ("Pastel", "Low chroma throughout. Soft in both halves."),
    ("Brands", "Palettes people already use elsewhere, ported."),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub note: String,
    pub collection: String,
    pub source: Option<String>,
    pub theme: GrytTheme,
}

pub fn presets() -> &'static [Preset] {
    static PRESETS: OnceLock<Vec<Preset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        let raw: Vec<Value> = serde_json::from_str(include_str!("../../data/theme_presets.json")).expect("the theme presets");
        raw.iter()
            .map(|p| {
                let text = |k: &str| p[k].as_str().unwrap_or_default().to_string();
                Preset {
                    id: text("id"),
                    name: text("name"),
                    note: text("note"),
                    collection: text("collection"),
                    source: p["source"].as_str().map(String::from),
                    theme: theme_from_json(&p["theme"]).expect("a preset's theme"),
                }
            })
            .collect()
    })
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    presets().iter().find(|p| p.id == id)
}

pub fn by_collection() -> Vec<(&'static str, &'static str, Vec<&'static Preset>)> {
    COLLECTIONS.iter().map(|(c, note)| (*c, *note, presets().iter().filter(|p| p.collection == *c).collect())).collect()
}
