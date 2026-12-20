// A conversation's look; no theme is "Default". Mirrors @gryt/core's conversations/theme.ts, which makes the fixtures.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::theme::oklch::contrast;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Fill {
    Solid { color: String },
    Gradient { from: String, to: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Background {
    None,
    Solid { color: String },
    Gradient { from: String, to: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmTheme {
    pub id: String,
    pub sent: Fill,
    pub received: String,
    pub background: Background,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub theme: DmTheme,
}

pub const MIN_CONTRAST: f64 = 4.5;

pub fn presets() -> Vec<Preset> {
    let solid = |color: &str| Fill::Solid { color: color.into() };
    let gradient = |from: &str, to: &str| Fill::Gradient { from: from.into(), to: to.into() };
    let bg_solid = |color: &str| Background::Solid { color: color.into() };
    let bg_gradient = |from: &str, to: &str| Background::Gradient { from: from.into(), to: to.into() };
    let p = |id: &str, name, sent, received: &str, background| Preset { name, theme: DmTheme { id: id.into(), sent, received: received.into(), background } };
    vec![
        p("ocean", "Ocean", gradient("#1d4ed8", "#0369a1"), "#dbeafe", bg_gradient("#0b1e3d", "#0c3b52")),
        p("sunset", "Sunset", gradient("#c2410c", "#be185d"), "#ffedd5", bg_gradient("#3b0d1f", "#4a1d0b")),
        p("forest", "Forest", gradient("#15803d", "#0f766e"), "#dcfce7", bg_solid("#0b2117")),
        p("lavender", "Lavender", gradient("#6d28d9", "#7e22ce"), "#ede9fe", bg_gradient("#1e1033", "#2a1240")),
        p("mono", "Mono", solid("#262626"), "#e5e5e5", Background::None),
        p("midnight", "Midnight", solid("#4338ca"), "#1e293b", bg_solid("#020617")),
        p("candy", "Candy", gradient("#be185d", "#9333ea"), "#fce7f3", bg_gradient("#3d0a2a", "#2a0b3d")),
    ]
}

pub fn preset(id: &str) -> Option<Preset> {
    presets().into_iter().find(|p| p.theme.id == id)
}

fn stops(fill: &Fill) -> Vec<&str> {
    match fill {
        Fill::Solid { color } => vec![color],
        Fill::Gradient { from, to } => vec![from, to],
    }
}

fn worst(fill: &Fill, text: &str) -> f64 {
    stops(fill).into_iter().map(|c| contrast(c, text)).fold(f64::INFINITY, f64::min)
}

// Bubble text is derived, never picked: white or black, whichever reads better over every stop.
pub fn text(fill: &Fill) -> &'static str {
    if worst(fill, "#ffffff") >= worst(fill, "#000000") { "#ffffff" } else { "#000000" }
}

fn colour(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

fn fill(v: &Value) -> Option<Fill> {
    match v.get("kind")?.as_str()? {
        "solid" => Some(Fill::Solid { color: colour(&v["color"])? }),
        "gradient" => Some(Fill::Gradient { from: colour(&v["from"])?, to: colour(&v["to"])? }),
        _ => None,
    }
}

// A theme from someone else's client, or None when it can't be drawn readably. An unknown background kind draws as none.
pub fn parse(v: &Value) -> Option<DmTheme> {
    let id = v.as_object()?.get("id")?.as_str()?;
    if id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return None;
    }
    let sent = fill(&v["sent"])?;
    let received = colour(&v["received"])?;
    if worst(&sent, text(&sent)) < MIN_CONTRAST {
        return None;
    }
    let background = match fill(&v["background"]) {
        Some(Fill::Solid { color }) => Background::Solid { color },
        Some(Fill::Gradient { from, to }) => Background::Gradient { from, to },
        None => Background::None,
    };
    Some(DmTheme { id: id.into(), sent, received, background })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_preset_is_readable_and_round_trips() {
        for p in presets() {
            assert_eq!(parse(&serde_json::to_value(&p.theme).unwrap()), Some(p.theme.clone()), "{}", p.name);
        }
        assert_eq!(preset("sunset").map(|p| p.name), Some("Sunset"));
        assert!(preset("default").is_none());
    }

    #[test]
    fn an_unreadable_gradient_is_refused() {
        let t = json!({ "id": "custom", "sent": { "kind": "gradient", "from": "#000000", "to": "#ffffff" }, "received": "#dbeafe", "background": { "kind": "none" } });
        assert_eq!(parse(&t), None);
        assert_eq!(text(&Fill::Solid { color: "#fef08a".into() }), "#000000");
    }
}
