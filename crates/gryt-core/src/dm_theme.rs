// A conversation's look; no theme is "Default". Mirrors @gryt/core's conversations/theme.ts, which makes the fixtures.
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::card_patterns_data::TILES;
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

// A card pattern behind the messages: the card's fields without the p, the same in both modes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Pattern {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
}

// A picture behind the messages. Only the conversation's members may fetch it, and it is not end-to-end encrypted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub file: String,
}

// What the server stores, the same in both modes; a preset's colours are a fallback for a client without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmTheme {
    pub id: String,
    pub sent: Fill,
    pub received: String,
    pub background: Background,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Pattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Picture>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Pattern>,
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
pub const KEYS: [&str; 6] = ["id", "sent", "received", "background", "pattern", "image"];
pub const PATTERN_KEYS: [&str; 10] = ["id", "scale", "rotate", "opacity", "fade", "ink", "stroke", "seed", "icon", "emoji"];
pub const PATTERN_FADES: [&str; 6] = ["none", "top", "bottom", "left", "right", "radial"];
// The card's ranges; opacity is percent and the card's 40 is the most a pattern gets.
pub const SCALE: (i64, i64) = (50, 300);
pub const ROTATE: (i64, i64) = (0, 359);
pub const OPACITY: (i64, i64) = (3, 40);
pub const STROKE: (i64, i64) = (40, 300);
pub const SEED: (i64, i64) = (0, 65535);
// The whole stored theme as JSON, in UTF-16 units like JSON.stringify(..).length; servers refuse more.
pub const MAX_BYTES: usize = 1024;
// The card's drawn patterns that need no member; every cardPatterns.json tile is allowed too.
pub const DRAWN_PATTERNS: [&str; 6] = ["dots", "contours", "weave", "gryt-faces", "icon", "emoji"];
// The only app tokens a theme may override; main text, status colours, fonts and sizes stay the app's.
pub const TOKENS: [&str; 6] = ["accent", "onAccent", "bg", "surface", "surfaceRaised", "muted"];

pub const MIN_CONTRAST: f64 = 4.5;

// Generated from @gryt/core's themePresets.ts by scripts/dm-theme-fixtures.ts.
pub fn presets() -> &'static [Preset] {
    static PRESETS: OnceLock<Vec<Preset>> = OnceLock::new();
    PRESETS.get_or_init(|| serde_json::from_str(include_str!("../data/dm_theme_presets.json")).expect("the preset data"))
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    presets().iter().find(|p| p.id == id)
}

pub fn of_preset(p: &Preset) -> DmTheme {
    DmTheme { id: p.id.clone(), sent: p.dark.sent.clone(), received: p.dark.received.clone(), background: p.dark.background.clone(), pattern: p.pattern.clone(), image: None }
}

pub fn pattern_ids() -> impl Iterator<Item = &'static str> {
    DRAWN_PATTERNS.into_iter().chain(TILES.iter().map(|t| t.0))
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

// JSON's 100.0 is an integer to JS, so read it as a float that has no fraction.
fn int(v: &Value, (min, max): (i64, i64)) -> Option<i64> {
    let n = v.as_f64()?;
    (n.fract() == 0.0 && n >= min as f64 && n <= max as f64).then_some(n as i64)
}

fn icon(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && s.len() <= 48 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')).then(|| s.into())
}

// The card's emoji rule, plus one code point past ASCII so a server's custom emoji id is dropped.
fn emoji(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let n = s.chars().count();
    let printable = s.chars().all(|c| (c as u32) > 0x1f && ((c as u32) < 0x7f || (c as u32) > 0x9f));
    ((1..=96).contains(&n) && printable && s.chars().any(|c| (c as u32) > 0x7f)).then(|| s.into())
}

// An id this version can't draw means no pattern; a field out of the card's range is dropped.
fn pattern(v: &Value) -> Option<Pattern> {
    let id = v.as_object()?.get("id")?.as_str()?;
    if !pattern_ids().any(|p| p == id) {
        return None;
    }
    let fade = v["fade"].as_str().filter(|f| PATTERN_FADES.contains(f)).map(String::from);
    Some(Pattern {
        id: id.into(),
        scale: int(&v["scale"], SCALE),
        rotate: int(&v["rotate"], ROTATE),
        opacity: int(&v["opacity"], OPACITY),
        fade,
        ink: colour(&v["ink"]),
        stroke: int(&v["stroke"], STROKE),
        seed: int(&v["seed"], SEED),
        icon: icon(&v["icon"]),
        emoji: emoji(&v["emoji"]),
    })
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
    Some(DmTheme { id: id.into(), sent, received, background, pattern: pattern(&v["pattern"]), image: picture(&v["image"]) })
}

pub fn is_file_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn picture(v: &Value) -> Option<Picture> {
    let file = v.as_object()?.get("file")?.as_str().filter(|f| is_file_id(f))?;
    Some(Picture { file: file.into() })
}

fn chroma(hex: &str) -> f64 {
    let ch = |i: usize| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0));
    let c = [ch(1), ch(3), ch(5)];
    c.iter().cloned().fold(f64::MIN, f64::max) - c.iter().cloned().fold(f64::MAX, f64::min)
}

// Mixed towards black until white text reads on it.
fn under_white(hex: &str) -> String {
    (0..=100).map(|i| mix(hex, "#000000", f64::from(i) / 100.0)).find(|c| contrast(c, "#ffffff") >= MIN_CONTRAST).unwrap_or_else(|| "#000000".into())
}

// A theme built around a picture: bubbles from the two colours that stay most vivid once white reads on them.
pub fn from_picture(file: &str, colours: &[u32]) -> DmTheme {
    let mut hex: Vec<String> = colours.iter().map(|c| under_white(&format!("#{:06x}", c & 0xff_ffff))).collect();
    hex.sort_by(|a, b| chroma(b).total_cmp(&chroma(a)));
    let first = hex.first().cloned().unwrap_or_else(|| under_white("#4338ca"));
    let second = hex.iter().skip(1).find(|c| chroma(c) > 24.0 && contrast(c, &first) > 1.15).cloned();
    let sent = match second {
        Some(to) => Fill::Gradient { from: first.clone(), to },
        None => Fill::Solid { color: first.clone() },
    };
    let received = (0..=100).map(|i| mix(&mix(&first, "#000000", 0.7), "#000000", f64::from(i) / 100.0)).find(|c| contrast(c, "#ffffff") >= MIN_CONTRAST).unwrap_or_else(|| "#1c1c1c".into());
    DmTheme { id: "picture".into(), sent, received, background: Background::None, pattern: None, image: Some(Picture { file: file.into() }) }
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

// No ink is white in dark and black in light; a picked one is mirrored until it reads on the mode's background, or falls back.
pub fn pattern_ink(pattern: Option<&Pattern>, mode: Mode) -> String {
    let paper = if mode == Mode::Dark { "#000000" } else { "#ffffff" };
    let Some(picked) = pattern.and_then(|p| p.ink.as_deref()) else { return ink(mode).into() };
    if contrast(picked, paper) >= MIN_CONTRAST {
        return picked.into();
    }
    let flipped = flip_lightness(picked);
    if contrast(&flipped, paper) >= MIN_CONTRAST { flipped } else { ink(mode).into() }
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
        return if mode == Mode::Dark { p.dark.clone() } else { p.light.clone() };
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
    let raised = if mode == Mode::Dark { mix(&surface, "#ffffff", 0.06) } else { mix(&surface, "#000000", 0.04) };
    let muted = muted(&[&bg, &surface, &raised], mode);
    out.extend([("bg", bg), ("surface", surface), ("surfaceRaised", raised), ("muted", muted)]);
    out
}

// Grey text tinted by the theme: the surface moved towards the mode's ink just until it reads 4.5:1 on all three.
fn muted(under: &[&str; 3], mode: Mode) -> String {
    (0..=100).map(|i| mix(under[1], ink(mode), f64::from(i) / 100.0)).find(|c| under.iter().all(|u| contrast(c, u) >= MIN_CONTRAST)).unwrap_or_else(|| ink(mode).into())
}

// The app variables to lay over the app theme: only what create_gryt_theme moves for TOKENS.
pub fn app_vars(theme: &DmTheme, mode: Mode) -> std::collections::BTreeMap<String, String> {
    use crate::theme::create::{create_gryt_theme, Appearance, ThemeOptions};
    let appearance = if mode == Mode::Dark { Appearance::Dark } else { Appearance::Light };
    let base = create_gryt_theme(&ThemeOptions { appearance, ..Default::default() });
    let color = tokens(theme, mode).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    create_gryt_theme(&ThemeOptions { appearance, color, ..Default::default() }).into_iter().filter(|(k, v)| base.get(k) != Some(v)).collect()
}

// b over a at t in gamma-encoded sRGB, the way a browser composites, rounded to #rrggbb.
pub fn mix(a: &str, b: &str, t: f64) -> String {
    let ch = |hex: &str, i: usize| f64::from(u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0)) / 255.0;
    [1, 3, 5].iter().fold("#".to_string(), |s, &i| format!("{s}{:02x}", ((ch(a, i) + (ch(b, i) - ch(a, i)) * t) * 255.0).round() as u8))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Backdrop {
    pub color: String,
    pub alpha: f64,
}

// The pill behind bare text on the chat background (names, times, dividers, system lines) while a pattern is on.
pub fn backdrop(surface: &str, mode: Mode) -> Backdrop {
    Backdrop { color: mix(surface, if mode == Mode::Dark { "#000000" } else { "#ffffff" }, 0.4), alpha: 0.85 }
}

// Strongest pattern alpha (0 to 1) up to wanted and 40% where muted text on the pill over a full stroke reads 4.5:1.
pub fn pattern_alpha(surface: &str, ink: &str, muted: &str, mode: Mode, wanted: f64) -> f64 {
    let pill = backdrop(surface, mode);
    let fits = |a: f64| contrast(&mix(&mix(surface, ink, a), &pill.color, pill.alpha), muted) >= MIN_CONTRAST;
    let mut a = wanted.min(OPACITY.1 as f64 / 100.0).max(0.0);
    while a > 0.0 && !fits(a) {
        a = (a - 0.005).max(0.0);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_preset_is_readable_in_both_modes_and_round_trips() {
        for p in presets() {
            let stored = of_preset(p);
            assert_eq!(parse(&serde_json::to_value(&stored).unwrap()), Some(stored.clone()), "{}", p.name);
            for (mode, l) in [(Mode::Light, &p.light), (Mode::Dark, &p.dark)] {
                assert_eq!(&look(&stored, mode), l);
                assert!(worst(&l.sent, text(&l.sent)) >= MIN_CONTRAST, "{} sent", p.name);
                if let Background::Solid { color: c } | Background::Gradient { from: c, .. } = &l.background {
                    assert!(contrast(c, ink(mode)) >= MIN_CONTRAST, "{} background", p.name);
                }
            }
        }
        assert_eq!(preset("sunset").map(|p| p.name.as_str()), Some("Sunset"));
        assert_eq!(presets().len(), 67);
        assert!(preset("default").is_none());
    }

    #[test]
    fn app_vars_move_only_the_allowlisted_tokens_per_mode() {
        let ocean = of_preset(preset("ocean").unwrap());
        let (dark, light) = (app_vars(&ocean, Mode::Dark), app_vars(&ocean, Mode::Light));
        assert_eq!(dark.get("--gryt-bg").map(String::as_str), Some("#0b1e3d"));
        assert_eq!(light.get("--gryt-bg").map(String::as_str), Some("#eff6ff"));
        assert!(dark.contains_key("--gryt-accent-9"));
        let allowed = |k: &str| {
            let k = k.strip_prefix("--color-").map_or(k.to_string(), |r| format!("--{r}"));
            k.starts_with("--gryt-accent") || k.starts_with("--gryt-neutral-a") || k.starts_with("--gryt-surface") || k.starts_with("--gryt-on-accent") || ["--gryt-bg", "--gryt-muted", "--gryt-neutral-11", "--gryt-neutral-1", "--gryt-neutral-2", "--gryt-neutral-3"].contains(&k.as_str())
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

    #[test]
    fn own_muted_text_reads_on_every_preset_and_patterns_get_their_strength() {
        for p in presets() {
            for (mode, app) in [(Mode::Light, "#5b5d65"), (Mode::Dark, "#888888")] {
                let t = tokens(&of_preset(p), mode);
                let get = |k: &str| t.iter().find(|(n, _)| *n == k).map(|(_, c)| c.as_str());
                let muted = get("muted").unwrap_or(app);
                for k in ["bg", "surface", "surfaceRaised"] {
                    if let Some(c) = get(k) {
                        assert!(contrast(c, muted) >= MIN_CONTRAST, "{} {c}", p.id);
                    }
                }
                if let (Some(pat), Some(surface)) = (&p.pattern, get("surface")) {
                    let wanted = pat.opacity.unwrap_or(0) as f64 / 100.0;
                    assert_eq!(pattern_alpha(surface, ink(mode), muted, mode, wanted), wanted, "{}", p.id);
                }
            }
        }
    }

    #[test]
    fn a_picture_theme_reads_in_both_modes_and_round_trips() {
        let file = "0f8fad5b-d9cb-469f-a165-70867728950e";
        for colours in [vec![0xff_d6_e0, 0xf4_a2_c0, 0x36_2a_6b], vec![0xff_ff_ff; 6], vec![0x00_00_00], vec![]] {
            let d = from_picture(file, &colours);
            assert_eq!(parse(&serde_json::to_value(&d).unwrap()), Some(d.clone()), "{colours:?}");
            for mode in [Mode::Light, Mode::Dark] {
                let l = look(&d, mode);
                assert!(contrast(&l.received, ink(mode)) >= MIN_CONTRAST, "{colours:?} {mode:?}");
            }
        }
        assert_eq!(parse(&json!({ "id": "picture", "sent": { "kind": "solid", "color": "#262626" }, "received": "#333333", "background": { "kind": "none" }, "image": { "file": "../etc" } })).unwrap().image, None);
    }

    #[test]
    fn a_whole_number_float_is_an_integer_like_in_js() {
        let t = json!({ "id": "custom", "sent": { "kind": "solid", "color": "#1d4ed8" }, "received": "#dbeafe", "background": { "kind": "none" }, "pattern": { "id": "waves-1", "scale": 120.0, "rotate": 1.5 } });
        assert_eq!(parse(&t).and_then(|t| t.pattern), Some(Pattern { id: "waves-1".into(), scale: Some(120), ..Default::default() }));
    }
}
