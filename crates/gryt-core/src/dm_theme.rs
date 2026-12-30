// A conversation's look; no theme is "Default". Mirrors @gryt/core's conversations/theme.ts, which makes the fixtures.
use crate::lang::{Msg, msg, tr};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::card_patterns_data::TILES;
use crate::theme::oklch::contrast;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Fill {
    Solid { color: String },
    Gradient { from: String, to: String },
    // One gradient as tall as the message area; each bubble shows the slice behind it. Presets only: a server stores fallback().
    Screen { colors: Vec<String> },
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
    // A picture that fills the message area and stays put while messages scroll.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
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
    // The one for dark mode; without it both modes show the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<String>,
}

// One mode's own colours in a theme made from pictures. veil is how many percent of the ground covers the picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeLook {
    pub sent: Vec<String>,
    pub received: String,
    pub background: [String; 2],
    #[serde(default)]
    pub veil: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modes {
    pub light: ModeLook,
    pub dark: ModeLook,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Modes>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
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
pub const KEYS: [&str; 7] = ["id", "sent", "received", "background", "pattern", "image", "modes"];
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

static WITH_ART: RwLock<Option<&'static [Preset]>> = RwLock::new(None);

// Themes only this app can draw in full. A client without them shows the stored fallback colours.
pub fn with_art() -> &'static [Preset] {
    WITH_ART.read().expect("themes with art").unwrap_or_else(|| &crate::packs::current().presets)
}

pub fn read_art(json: &str, dir: &str) -> Result<Vec<Preset>, serde_json::Error> {
    let mut found: Vec<Preset> = serde_json::from_str(json)?;
    for l in found.iter_mut().flat_map(|p| [&mut p.light, &mut p.dark]) {
        l.art = l.art.take().map(|a| format!("{dir}/{a}"));
    }
    found.iter_mut().for_each(keep_readable);
    Ok(found)
}

pub fn keep_readable(p: &mut Preset) {
    for l in [&mut p.light, &mut p.dark] {
        if let Fill::Screen { colors } = &mut l.sent {
            *colors = readable(colors);
        }
    }
}

pub fn set_with_art(found: Vec<Preset>) {
    *WITH_ART.write().expect("themes with art") = Some(Vec::leak(found));
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    presets().iter().chain(with_art()).find(|p| p.id == id)
}

fn fallback(fill: &Fill) -> Fill {
    match fill {
        Fill::Screen { colors } if colors.len() > 1 => Fill::Gradient { from: colors[0].clone(), to: colors[colors.len() - 1].clone() },
        Fill::Screen { colors } => Fill::Solid { color: colors.first().cloned().unwrap_or_else(|| "#000000".into()) },
        f => f.clone(),
    }
}

// The colour at t, 0 at the top of the message area and 1 at the bottom, with the stops evenly spaced.
pub fn screen_at(colors: &[String], t: f64) -> String {
    let Some(last) = colors.len().checked_sub(1) else { return "#000000".into() };
    let at = t.clamp(0.0, 1.0) * last as f64;
    let i = (at as usize).min(last.saturating_sub(1));
    mix(&colors[i], &colors[(i + 1).min(last)], at - i as f64)
}

pub(crate) fn reads_throughout(colors: &[String], ink: &str) -> bool {
    let n = (colors.len().max(2) - 1) * 16;
    (0..=n).all(|i| contrast(&screen_at(colors, i as f64 / n as f64), ink) >= MIN_CONTRAST)
}

// Any bubble can land anywhere, so the stops move just until one ink reads over the whole gradient, whichever moves less.
pub fn readable(colors: &[String]) -> Vec<String> {
    let shifted = |ink: &str, away: &str| {
        let least = |c: &String| (0..=100).find(|i| contrast(&mix(c, away, f64::from(*i) / 100.0), ink) >= MIN_CONTRAST).unwrap_or(100);
        let own: Vec<i32> = colors.iter().map(least).collect();
        (0..=100).find_map(|extra| {
            let moved: Vec<String> = colors.iter().zip(&own).map(|(c, i)| mix(c, away, f64::from((i + extra).min(100)) / 100.0)).collect();
            reads_throughout(&moved, ink).then(|| (own.iter().max().unwrap_or(&0) + extra, moved))
        })
    };
    let (white, black) = (shifted("#ffffff", "#000000"), shifted("#000000", "#ffffff"));
    match (white, black) {
        (Some(w), Some(b)) => if w.0 <= b.0 { w.1 } else { b.1 },
        (w, b) => w.or(b).map_or_else(|| colors.to_vec(), |x| x.1),
    }
}

const COLLECTIONS: [Msg; 10] = [msg("Gryt"), msg("Owl"), msg("Midnight"), msg("Winter"), msg("Spring"), msg("Summer"), msg("Autumn"), msg("Nature"), msg("Pastel"), msg("Brands")];

pub const ART_NOTE: Msg = msg("These backgrounds are made with AI for now. We\u{2019}re working with an artist to replace them.");

pub struct Section {
    pub over: Option<&'static str>,
    pub title: &'static str,
    pub note: Option<&'static str>,
    pub presets: Vec<&'static Preset>,
}

// The theme list in the order both apps show it. Pattern themes aren't offered, but a chat can still wear one.
pub fn sections() -> Vec<Section> {
    let of = |group: &str, collection: Option<&str>| presets().iter().chain(with_art()).filter(|p| p.group == group && (collection.is_none() || p.collection.as_deref() == collection)).collect();
    let one = |over, title, group: &str, collection| Section { over, title, note: (group == "art").then_some(tr(ART_NOTE)), presets: of(group, collection) };
    let mut out = vec![one(None, tr("Artwork"), "art", None)];
    out.extend(["Artwork", "Gradients"].into_iter().enumerate().map(|(i, c)| one((i == 0).then_some(tr("On this computer only")), c, "local", Some(c))));
    out.push(one(None, tr("Colours"), "colours", None));
    out.extend(COLLECTIONS.into_iter().enumerate().map(|(i, c)| one((i == 0).then_some(tr("App themes")), tr(c), "app", Some(c.english()))));
    out.retain(|s| !s.presets.is_empty());
    out
}

pub fn of_preset(p: &Preset) -> DmTheme {
    DmTheme { id: p.id.clone(), sent: fallback(&p.dark.sent), received: p.dark.received.clone(), background: p.dark.background.clone(), pattern: p.pattern.clone(), image: None, modes: None }
}

pub fn pattern_ids() -> impl Iterator<Item = &'static str> {
    DRAWN_PATTERNS.into_iter().chain(TILES.iter().map(|t| t.0))
}

fn stops(fill: &Fill) -> Vec<&str> {
    match fill {
        Fill::Solid { color } => vec![color],
        Fill::Gradient { from, to } => vec![from, to],
        Fill::Screen { colors } => colors.iter().map(String::as_str).collect(),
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
        Some(Fill::Screen { .. }) | None => Background::None,
    };
    Some(DmTheme { id: id.into(), sent, received, background, pattern: pattern(&v["pattern"]), image: picture(&v["image"]), modes: modes(&v["modes"]) })
}

pub fn is_file_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn picture(v: &Value) -> Option<Picture> {
    let file = v.as_object()?.get("file")?.as_str().filter(|f| is_file_id(f))?;
    Some(Picture { file: file.into(), dark: v["dark"].as_str().filter(|f| is_file_id(f)).map(String::from) })
}

fn mode_look(v: &Value, mode: Mode) -> Option<ModeLook> {
    let sent = v["sent"].as_array().filter(|s| (1..=2).contains(&s.len()))?.iter().map(colour).collect::<Option<_>>()?;
    let look = ModeLook { sent, received: colour(&v["received"])?, background: [colour(&v["background"][0])?, colour(&v["background"][1])?], veil: int(&v["veil"], (0, 100))? as u8 };
    crate::theme_picture::reads(&look, mode).then_some(look)
}

// Both modes or neither, and only when every text in them reads. The server keeps exactly what this returns.
pub fn modes(v: &Value) -> Option<Modes> {
    Some(Modes { light: mode_look(&v["light"], Mode::Light)?, dark: mode_look(&v["dark"], Mode::Dark)? })
}

// A theme from a light and a dark picture. An app that doesn't know modes shows the light picture and these plain colours.
pub fn from_pictures(light: &str, dark: &str, [day, night]: [ModeLook; 2]) -> DmTheme {
    let sent = fallback(&Fill::Screen { colors: day.sent.clone() });
    let image = Some(Picture { file: light.into(), dark: Some(dark.into()) });
    DmTheme { id: "picture".into(), sent, received: night.received.clone(), background: Background::None, pattern: None, image, modes: Some(Modes { light: day, dark: night }) }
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

pub const PATTERN_OPACITY: i64 = 28;

// The ink and strength a pattern gets on this surface, held down so muted text on the pill stays readable.
pub fn pattern_ink_and_alpha(p: &Pattern, surface: &str, muted: &str, mode: Mode) -> (String, f64) {
    let ink = pattern_ink(Some(p), mode);
    let alpha = pattern_alpha(surface, &ink, muted, mode, p.opacity.unwrap_or(PATTERN_OPACITY) as f64 / 100.0);
    (ink, alpha)
}

pub fn pattern_svg(p: &Pattern, ink: &str, alpha: f64, seed: u32, (w, h, density): (f64, f64, f64)) -> Option<String> {
    use crate::card_pattern as cp;
    let style = crate::card_style::CardStyle { pattern: p.id.clone(), p_icon: p.icon.clone(), p_emoji: p.emoji.clone(), ..Default::default() };
    let (tile, mark) = crate::card_marks::pattern_assets_with(&style, "", None, &|_| None);
    let d = cp::Draw {
        ink: ink.into(),
        alpha,
        scale: p.scale.unwrap_or(100) as f64 / 100.0,
        rotate: p.rotate.unwrap_or(0) as f64,
        fade: PATTERN_FADES.into_iter().find(|f| Some(*f) == p.fade.as_deref()).unwrap_or("none"),
        seed: p.seed.map_or(seed, |s| s as u32),
        stroke: Some(p.stroke.unwrap_or(100) as f64 / 100.0),
        tile,
        mark: mark.as_ref(),
    };
    let svg = cp::svg_from_url(&cp::pattern_layers(&p.id, &d, ink, ink, ink).image?)?;
    Some(cp::banner_svg(&svg, w, h, density, None))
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
    if let Some(m) = &theme.modes {
        return if mode == Mode::Dark { &m.dark } else { &m.light }.look();
    }
    let received = fit(&theme.received, mode).unwrap_or_else(|| theme.received.clone());
    Look { sent: theme.sent.clone(), received, background: fit_background(&theme.background, mode), art: None }
}

// The app tokens to lay over the app theme while the conversation is open, in TOKENS order and nothing else.
pub fn tokens(theme: &DmTheme, mode: Mode) -> Vec<(&'static str, String)> {
    let l = look(theme, mode);
    let accent = match (&l.sent, stops(&l.sent)) {
        (Fill::Screen { .. }, s) => s.last().copied().unwrap_or("#000000").to_string(),
        (_, s) => s[0].to_string(),
    };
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
    reading(under[1], under, mode)
}

// A colour moved towards the mode's ink just until it reads 4.5:1 on everything under it.
pub fn reading(color: &str, under: &[&str], mode: Mode) -> String {
    (0..=100).map(|i| mix(color, ink(mode), f64::from(i) / 100.0)).find(|c| under.iter().all(|u| contrast(c, u) >= MIN_CONTRAST)).unwrap_or_else(|| ink(mode).into())
}

// The app variables to lay over the app theme: only what create_gryt_theme moves for TOKENS.
pub fn app_vars(theme: &DmTheme, mode: Mode) -> std::collections::BTreeMap<String, String> {
    use crate::theme::create::{create_gryt_theme, Appearance, ThemeOptions};
    let appearance = if mode == Mode::Dark { Appearance::Dark } else { Appearance::Light };
    let base = create_gryt_theme(&ThemeOptions { appearance, ..Default::default() });
    let color: Vec<(String, String)> = tokens(theme, mode).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    // A colour that happens to be Gryt's own still counts, since the app may be wearing another theme.
    let picked: Vec<String> = color.iter().map(|(_, v)| v.clone()).collect();
    create_gryt_theme(&ThemeOptions { appearance, color, ..Default::default() }).into_iter().filter(|(k, v)| base.get(k) != Some(v) || picked.contains(v)).collect()
}

// The steps between a painted theme's few colours, mixed from its own surface. The usual scales keep a fixed lightness, which turns brown or pale on a coloured ground.
pub fn fit_to_ground(vars: &mut std::collections::BTreeMap<String, String>, mode: Mode) {
    use crate::theme::oklch::{alpha_scale, readable};
    let get = |k: &str| vars.get(&format!("--gryt-{k}")).filter(|v| v.len() == 7).cloned();
    let (Some(bg), Some(surface), Some(raised), Some(accent), Some(on_accent)) = (get("bg"), get("surface"), get("surface-raised"), get("accent"), get("on-accent")) else { return };
    let ink = ink(mode);
    let up = |t: f64| mix(&surface, ink, t);
    let hover = up(0.12);
    let grey = reading(&get("muted").unwrap_or_else(|| surface.clone()), &[&bg, &surface, &raised, &hover], mode);
    // Away from the label's own colour, so it reads better on a hovered button and never worse.
    let lit = mix(&accent, if contrast(&on_accent, "#000000") < contrast(&on_accent, "#ffffff") { "#ffffff" } else { "#000000" }, 0.15);
    let mut set: Vec<(String, String)> = vec![("surface-hover".into(), hover.clone()), ("border".into(), up(0.16)), ("muted".into(), grey.clone()), ("accent-light".into(), lit.clone()), ("accent-10".into(), lit)];
    set.extend([(4, hover), (5, up(0.16)), (6, up(0.16)), (7, up(0.24)), (8, up(0.34)), (9, grey.clone()), (10, grey.clone()), (11, grey)].map(|(i, c)| (format!("neutral-{i}"), c)));
    set.extend([0.05, 0.08, 0.12, 0.16, 0.2].iter().enumerate().map(|(i, t)| (format!("accent-{}", i + 1), mix(&up(*t), &accent, 0.1))));
    set.extend([(6, 0.35), (7, 0.5), (8, 0.7)].map(|(i, t)| (format!("accent-{i}"), mix(&surface, &accent, t))));
    for hue in ["secondary", "success", "warning", "danger"] {
        let Some(solid) = get(hue) else { continue };
        set.extend([0.05, 0.09, 0.15, 0.21, 0.28, 0.38, 0.5, 0.65].iter().enumerate().map(|(i, t)| (format!("{hue}-{}", i + 1), mix(&surface, &solid, *t))));
    }
    let put = |vars: &mut std::collections::BTreeMap<String, String>, k: String, v: String| {
        vars.insert(format!("--color-gryt-{k}"), v.clone());
        vars.insert(format!("--gryt-{k}"), v);
    };
    set.into_iter().for_each(|(k, v)| put(vars, k, v));
    for hue in ["accent", "secondary", "success", "warning", "danger"] {
        if let (Some(words), Some(chip)) = (vars.get(&format!("--gryt-{hue}-11")).cloned(), vars.get(&format!("--gryt-{hue}-4")).cloned()) {
            put(vars, format!("{hue}-11"), readable(&words, &[&bg, &surface, &raised, &chip]));
        }
    }
    // See-through steps mostly sit on panels, which here differ from the window behind them.
    for name in ["neutral", "accent"] {
        let steps: Vec<String> = (1..=12).filter_map(|i| vars.get(&format!("--gryt-{name}-{i}")).cloned()).collect();
        for (i, v) in alpha_scale(&steps, &surface).into_iter().enumerate() {
            put(vars, format!("{name}-a{}", i + 1), v);
        }
    }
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

    // Over a strongly coloured app theme, whose own steps would otherwise show through.
    #[test]
    fn a_painted_theme_mixes_its_steps_from_its_own_surface() {
        use crate::theme::create::{create_gryt_theme, Appearance};
        use crate::theme::oklch::hex_to_oklch;
        let app = &crate::theme::presets::preset("ember").unwrap().theme;
        for p in crate::dm_theme_art::presets() {
            for (mode, a) in [(Mode::Dark, Appearance::Dark), (Mode::Light, Appearance::Light)] {
                let mut vars = create_gryt_theme(&crate::theme::document::theme_to_options(app, a));
                vars.extend(app_vars(&of_preset(&p), mode));
                fit_to_ground(&mut vars, mode);
                let v = |k: &str| vars[&format!("--gryt-{k}")].as_str();
                let at = format!("{} {mode:?}", p.id);
                for (ink, on) in [("text", "surface-hover"), ("muted", "surface-hover"), ("muted", "bg"), ("neutral-9", "surface-raised"), ("on-accent", "accent-light"), ("accent-11", "accent-4"), ("danger-11", "danger-4"), ("success-11", "success-4")] {
                    let worst = contrast(v(ink), v(on));
                    assert!(worst >= MIN_CONTRAST - 0.05 || (ink == "on-accent" && worst >= contrast(v("on-accent"), v("accent"))), "{at}: {ink} on {on} {worst:.2}");
                }
                assert!(contrast(v("border"), v("surface")) >= 1.12, "{at} border");
                // Same hue as the ground, unless one of them is grey.
                let (ground, chip) = (hex_to_oklch(v("surface")), hex_to_oklch(v("neutral-5")));
                let off = (ground.h - chip.h).abs().min(360.0 - (ground.h - chip.h).abs());
                assert!(off < 25.0 || ground.c < 0.02 || chip.c < 0.02, "{at} hue {off:.0}");
            }
        }
    }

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
    fn a_picture_that_is_no_file_id_is_dropped() {
        assert_eq!(parse(&json!({ "id": "picture", "sent": { "kind": "solid", "color": "#262626" }, "received": "#333333", "background": { "kind": "none" }, "image": { "file": "../etc" } })).unwrap().image, None);
    }

    #[test]
    fn a_screen_gradient_blends_evenly_and_one_ink_reads_all_the_way_down() {
        let hex = |c: &[&str]| c.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let three = hex(&["#fb45de", "#841dd5", "#3a1d8a"]);
        assert_eq!([0.0, 0.25, 0.5, 1.0].map(|t| screen_at(&three, t)), ["#fb45de", "#c031da", "#841dd5", "#3a1d8a"]);
        assert_eq!(screen_at(&hex(&["#123456"]), 0.7), "#123456");
        for colors in [three, hex(&["#ff0018", "#ffff41", "#008018", "#0000f9"]), hex(&["#ffaa00", "#0000ff"]), hex(&["#777777"]), hex(&["#ffffff", "#000000"])] {
            let fixed = readable(&colors);
            assert!(reads_throughout(&fixed, text(&Fill::Screen { colors: fixed.clone() })), "{fixed:?}");
        }
        assert_eq!(readable(&hex(&["#2000b3"])), hex(&["#2000b3"]));
    }

    #[test]
    fn the_app_takes_its_colours_from_the_picture_and_still_reads() {
        for p in crate::dm_theme_art::presets() {
            for (mode, app) in [(Mode::Light, "#1f2129"), (Mode::Dark, "#e0e0e6")] {
                let t = tokens(&of_preset(&p), mode);
                for k in ["bg", "surface", "surfaceRaised"] {
                    let c = &t.iter().find(|(n, _)| *n == k).unwrap_or_else(|| panic!("{} has no {k}, run scripts/art-ground.mjs", p.id)).1;
                    let muted = &t.iter().find(|(n, _)| *n == "muted").unwrap().1;
                    assert!(contrast(c, app) >= MIN_CONTRAST && contrast(c, muted) >= MIN_CONTRAST, "{} {mode:?} {k} {c}", p.id);
                }
            }
        }
    }

    #[test]
    fn themes_with_art_store_colours_anyone_can_draw() {
        let look = |c: &str| json!({ "sent": { "kind": "screen", "colors": [c, "#ff7b01", "#3a1d8a"] }, "received": "#efefef", "background": { "kind": "none" }, "art": "art/x.jpg" });
        let set = json!([{ "id": "local-x", "name": "X", "group": "local", "light": look("#fb45de"), "dark": look("#841dd5") }]);
        assert_eq!(read_art(&set.to_string(), "/d").unwrap()[0].dark.art.as_deref(), Some("/d/art/x.jpg"));
        for p in with_art() {
            let stored = of_preset(p);
            assert_eq!(parse(&serde_json::to_value(&stored).unwrap()), Some(stored.clone()));
            assert!(matches!(stored.sent, Fill::Gradient { .. }));
            assert_eq!(Some(&tokens(&stored, Mode::Dark)[0].1.as_str()), stops(&p.dark.sent).last());
        }
    }

    #[test]
    fn the_list_has_every_theme_once() {
        let mut listed: Vec<&str> = sections().iter().flat_map(|s| s.presets.iter().map(|p| p.id.as_str())).collect();
        listed.sort_unstable();
        let mut all: Vec<&str> = presets().iter().filter(|p| p.pattern.is_none()).chain(with_art()).map(|p| p.id.as_str()).collect();
        all.sort_unstable();
        assert_eq!(listed, all);
        assert_eq!(sections()[0].title, "Artwork");
    }

    #[test]
    fn a_whole_number_float_is_an_integer_like_in_js() {
        let t = json!({ "id": "custom", "sent": { "kind": "solid", "color": "#1d4ed8" }, "received": "#dbeafe", "background": { "kind": "none" }, "pattern": { "id": "waves-1", "scale": 120.0, "rotate": 1.5 } });
        assert_eq!(parse(&t).and_then(|t| t.pattern), Some(Pattern { id: "waves-1".into(), scale: Some(120), ..Default::default() }));
    }
}
