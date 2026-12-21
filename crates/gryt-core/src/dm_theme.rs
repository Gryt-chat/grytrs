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
pub struct Look {
    pub sent: Fill,
    pub received: String,
    pub background: Background,
}

// What the server stores, the same in both modes; a preset's colours are a fallback for a client without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmTheme {
    pub id: String,
    pub sent: Fill,
    pub received: String,
    pub background: Background,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub light: Look,
    pub dark: Look,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Light,
    Dark,
}

// The only keys a stored theme has: the server refuses others and the parser keeps no others.
pub const KEYS: [&str; 4] = ["id", "sent", "received", "background"];
// The only app tokens a theme may override; text, status colours, fonts and sizes stay the app's.
pub const TOKENS: [&str; 5] = ["accent", "onAccent", "bg", "surface", "surfaceRaised"];

pub const MIN_CONTRAST: f64 = 4.5;

pub fn presets() -> Vec<Preset> {
    let solid = |color: &str| Fill::Solid { color: color.into() };
    let gradient = |from: &str, to: &str| Fill::Gradient { from: from.into(), to: to.into() };
    let bg_solid = |color: &str| Background::Solid { color: color.into() };
    let bg_gradient = |from: &str, to: &str| Background::Gradient { from: from.into(), to: to.into() };
    let look = |sent, received: &str, background| Look { sent, received: received.into(), background };
    let p = |id, name, light, dark| Preset { id, name, light, dark };
    vec![
        p("ocean", "Ocean", look(gradient("#1d4ed8", "#0369a1"), "#dbeafe", bg_gradient("#eff6ff", "#e0f2fe")), look(gradient("#1d4ed8", "#0369a1"), "#1e3a5f", bg_gradient("#0b1e3d", "#0c3b52"))),
        p("sunset", "Sunset", look(gradient("#c2410c", "#be185d"), "#ffedd5", bg_gradient("#fff7ed", "#fdf2f8")), look(gradient("#c2410c", "#be185d"), "#4a2418", bg_gradient("#3b0d1f", "#4a1d0b"))),
        p("forest", "Forest", look(gradient("#15803d", "#0f766e"), "#dcfce7", bg_solid("#f0fdf4")), look(gradient("#15803d", "#0f766e"), "#163a26", bg_solid("#0b2117"))),
        p("lavender", "Lavender", look(gradient("#6d28d9", "#7e22ce"), "#ede9fe", bg_gradient("#f5f3ff", "#faf5ff")), look(gradient("#6d28d9", "#7e22ce"), "#2e1f4d", bg_gradient("#1e1033", "#2a1240"))),
        p("mono", "Mono", look(solid("#262626"), "#e5e5e5", Background::None), look(solid("#525252"), "#262626", Background::None)),
        p("midnight", "Midnight", look(solid("#4338ca"), "#e0e7ff", bg_solid("#eef2ff")), look(solid("#4338ca"), "#1e293b", bg_solid("#020617"))),
        p("candy", "Candy", look(gradient("#be185d", "#9333ea"), "#fce7f3", bg_gradient("#fdf2f8", "#faf5ff")), look(gradient("#be185d", "#9333ea"), "#4a1a38", bg_gradient("#3d0a2a", "#2a0b3d"))),
    ]
}

pub fn preset(id: &str) -> Option<Preset> {
    presets().into_iter().find(|p| p.id == id)
}

pub fn of_preset(p: &Preset) -> DmTheme {
    DmTheme { id: p.id.into(), sent: p.dark.sent.clone(), received: p.dark.received.clone(), background: p.dark.background.clone() }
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

fn ink(mode: Mode) -> &'static str {
    if mode == Mode::Dark { "#ffffff" } else { "#000000" }
}

fn flip_lightness(hex: &str) -> String {
    let c: Vec<f64> = [1, 3, 5].iter().map(|&i| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)) / 255.0).collect();
    let shift = 1.0 - c.iter().cloned().fold(f64::MIN, f64::max) - c.iter().cloned().fold(f64::MAX, f64::min);
    c.iter().fold("#".to_string(), |s, v| format!("{s}{:02x}", ((v + shift).clamp(0.0, 1.0) * 255.0).round() as u8))
}

// A custom colour picked in the other mode: lightness mirrored until the mode's text reads on it, or None.
fn fit(color: &str, mode: Mode) -> Option<String> {
    if contrast(color, ink(mode)) >= MIN_CONTRAST {
        return Some(color.into());
    }
    let flipped = flip_lightness(color);
    (contrast(&flipped, ink(mode)) >= MIN_CONTRAST).then_some(flipped)
}

fn fit_background(bg: &Background, mode: Mode) -> Background {
    match bg {
        Background::None => Background::None,
        Background::Solid { color } => fit(color, mode).map_or(Background::None, |color| Background::Solid { color }),
        Background::Gradient { from, to } => match (fit(from, mode), fit(to, mode)) {
            (Some(from), Some(to)) => Background::Gradient { from, to },
            _ => Background::None,
        },
    }
}

// The look for the app's current mode: a preset's own variant, or a custom theme fitted to the mode.
pub fn look(theme: &DmTheme, mode: Mode) -> Look {
    if let Some(p) = preset(&theme.id) {
        return if mode == Mode::Dark { p.dark } else { p.light };
    }
    let received = fit(&theme.received, mode).unwrap_or_else(|| theme.received.clone());
    Look { sent: theme.sent.clone(), received, background: fit_background(&theme.background, mode) }
}

// The app tokens to lay over the app theme while the conversation is open, in TOKENS order and nothing else.
pub fn tokens(theme: &DmTheme, mode: Mode) -> Vec<(&'static str, String)> {
    let l = look(theme, mode);
    let accent = stops(&l.sent)[0].to_string();
    let on_accent = text(&Fill::Solid { color: accent.clone() }).to_string();
    let mut out = vec![("accent", accent), ("onAccent", on_accent)];
    let (bg, surface) = match l.background {
        Background::None => return out,
        Background::Solid { color } => (color.clone(), color),
        Background::Gradient { from, to } => (from, to),
    };
    out.extend([("bg", bg), ("surface", surface.clone()), ("surfaceRaised", surface)]);
    out
}

// The app variables to lay over the app theme: only what create_gryt_theme moves for TOKENS.
pub fn app_vars(theme: &DmTheme, mode: Mode) -> std::collections::BTreeMap<String, String> {
    use crate::theme::create::{create_gryt_theme, Appearance, ThemeOptions};
    let appearance = if mode == Mode::Dark { Appearance::Dark } else { Appearance::Light };
    let base = create_gryt_theme(&ThemeOptions { appearance, ..Default::default() });
    let color = tokens(theme, mode).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    create_gryt_theme(&ThemeOptions { appearance, color, ..Default::default() }).into_iter().filter(|(k, v)| base.get(k) != Some(v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_preset_is_readable_in_both_modes_and_round_trips() {
        for p in presets() {
            let stored = of_preset(&p);
            assert_eq!(parse(&serde_json::to_value(&stored).unwrap()), Some(stored.clone()), "{}", p.name);
            for (mode, l) in [(Mode::Light, &p.light), (Mode::Dark, &p.dark)] {
                assert_eq!(&look(&stored, mode), l);
                assert!(worst(&l.sent, text(&l.sent)) >= MIN_CONTRAST, "{} sent", p.name);
                if let Background::Solid { color: c } | Background::Gradient { from: c, .. } = &l.background {
                    assert!(contrast(c, ink(mode)) >= MIN_CONTRAST, "{} background", p.name);
                }
            }
        }
        assert_eq!(preset("sunset").map(|p| p.name), Some("Sunset"));
        assert!(preset("default").is_none());
    }

    #[test]
    fn app_vars_move_only_the_allowlisted_tokens_per_mode() {
        let ocean = of_preset(&preset("ocean").unwrap());
        let (dark, light) = (app_vars(&ocean, Mode::Dark), app_vars(&ocean, Mode::Light));
        assert_eq!(dark.get("--gryt-bg").map(String::as_str), Some("#0b1e3d"));
        assert_eq!(light.get("--gryt-bg").map(String::as_str), Some("#eff6ff"));
        assert!(dark.contains_key("--gryt-accent-9"));
        let allowed = |k: &str| {
            let k = k.strip_prefix("--color-").map_or(k.to_string(), |r| format!("--{r}"));
            k.starts_with("--gryt-accent") || k.starts_with("--gryt-neutral-a") || k.starts_with("--gryt-surface") || k.starts_with("--gryt-on-accent") || ["--gryt-bg", "--gryt-neutral-1", "--gryt-neutral-2", "--gryt-neutral-3"].contains(&k.as_str())
        };
        for k in dark.keys().chain(light.keys()) {
            assert!(allowed(k), "{k}");
        }
    }

    #[test]
    fn an_unreadable_gradient_is_refused() {
        let t = json!({ "id": "custom", "sent": { "kind": "gradient", "from": "#000000", "to": "#ffffff" }, "received": "#dbeafe", "background": { "kind": "none" } });
        assert_eq!(parse(&t), None);
        assert_eq!(text(&Fill::Solid { color: "#fef08a".into() }), "#000000");
    }
}
