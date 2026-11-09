//! `@gryt/ui`'s `memberCard/cardStyle.ts` and `patterns.ts`: a member's card
//! style and the words on their card, checked again on the way in, and the
//! style codes people share. The tests are `scripts/check-member-card.ts`'s.

use crate::card_patterns_data::TILES;
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Owl,
    Solid,
    Gradient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fade {
    Bottom,
    Banner,
    None,
}

pub const PATTERN_FADES: [&str; 6] = ["none", "top", "bottom", "left", "right", "radial"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardStyle {
    pub fill: Fill,
    pub c1: Option<String>,
    pub c2: Option<String>,
    pub angle: i64,
    pub pattern: String,
    /// "card" when the colour covers the card rather than only the banner.
    pub cover_card: bool,
    pub fade: Fade,
    /// "banner" when the colour fills only the banner.
    pub colours_banner: bool,
    pub p_scale: i64,
    pub p_rotate: i64,
    pub p_opacity: Option<i64>,
    pub p_fade: &'static str,
    pub p_seed: Option<i64>,
    pub p_ink: Option<String>,
    pub p_icon: Option<String>,
    pub p_emoji: Option<String>,
    pub p_stroke: Option<i64>,
    pub p_layer_front: bool,
    pub edge: Option<i64>,
    pub banner_short: bool,
}

pub const DEFAULT_ANGLE: i64 = 135;
pub const BIO_MAX: usize = 190;
pub const PRONOUNS_MAX: usize = 40;
pub const STATUS_LINE_MAX: usize = 80;

/// `TUNING`: the ranges the server keeps, as (min, max, default).
const P_SCALE: (i64, i64, i64) = (50, 300, 100);
const P_ROTATE: (i64, i64, i64) = (0, 359, 0);
const P_OPACITY: (i64, i64) = (3, 40);
const P_SEED: (i64, i64) = (0, 65535);
const P_STROKE: (i64, i64, i64) = (40, 300, 100);
const EDGE: (i64, i64, i64) = (0, 6, 1);

impl Default for CardStyle {
    /// `DEFAULT_CARD_STYLE`.
    fn default() -> Self {
        CardStyle {
            fill: Fill::Owl,
            c1: None,
            c2: None,
            angle: DEFAULT_ANGLE,
            pattern: "none".into(),
            cover_card: false,
            fade: Fade::Bottom,
            colours_banner: false,
            p_scale: P_SCALE.2,
            p_rotate: P_ROTATE.2,
            p_opacity: None,
            p_fade: "none",
            p_seed: None,
            p_ink: None,
            p_icon: None,
            p_emoji: None,
            p_stroke: None,
            p_layer_front: false,
            edge: None,
            banner_short: false,
        }
    }
}

/// `CARD_PATTERNS`' built-in ids, before the tiles.
pub const BUILTIN_PATTERNS: [&str; 10] = ["none", "gradient", "dots", "contours", "weave", "dusk", "gryt-faces", "my-owl", "icon", "emoji"];

/// `patternId`: the id as stored, or "none" for one this build doesn't know.
pub fn pattern_id(value: &Value) -> String {
    match value.as_str() {
        Some(id) if BUILTIN_PATTERNS.contains(&id) || TILES.iter().any(|t| t.0 == id) => id.to_string(),
        _ => "none".into(),
    }
}

/// `Number(value)`, for the shapes a server or a pasted code can send.
fn js_number(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => 0.0,
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return 0.0;
            }
            let (sign, body) = match t.strip_prefix('-') {
                Some(rest) => (-1.0, rest),
                None => (1.0, t.strip_prefix('+').unwrap_or(t)),
            };
            if body == "Infinity" {
                return sign * f64::INFINITY;
            }
            for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
                if let Some(digits) = t.strip_prefix(prefix) {
                    return u64::from_str_radix(digits, radix).map(|n| n as f64).unwrap_or(f64::NAN);
                }
            }
            if body.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')) {
                body.parse::<f64>().map(|n| sign * n).unwrap_or(f64::NAN)
            } else {
                f64::NAN
            }
        }
        _ => f64::NAN,
    }
}

/// `Math.round`, which rounds halves up rather than away from zero.
fn js_round(n: f64) -> i64 {
    (n + 0.5).floor() as i64
}

/// `intIn`: a number, or a numeric string that isn't blank.
fn int_in(value: Option<&Value>, (min, max): (i64, i64)) -> Option<i64> {
    let n = match value? {
        Value::Number(n) => n.as_f64()?,
        v @ Value::String(s) if !s.trim().is_empty() => js_number(v),
        _ => return None,
    };
    let r = js_round(n);
    (n.is_finite() && r >= min && r <= max).then_some(r)
}

/// `String(value ?? "")`, as far as a colour can come out of it.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e21 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        Some(Value::Bool(b)) => b.to_string(),
        Some(_) => "[object Object]".into(),
    }
}

/// `hexColour`: `#rrggbb` in lower case, with or without the hash.
pub fn hex_colour(value: Option<&Value>) -> Option<String> {
    let s = js_string(value);
    let h = s.trim();
    let h = h.strip_prefix('#').unwrap_or(h).to_lowercase();
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{h}"))
}

fn valid_icon(s: &str) -> bool {
    (1..=48).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_emoji_id(s: &str) -> bool {
    let n = s.chars().count();
    (1..=96).contains(&n) && s.chars().all(|c| {
        let code = c as u32;
        code > 0x1f && !(0x7f..=0x9f).contains(&code)
    })
}

/// `readTuning`: each key on its own, so one bad value drops only itself.
fn read_tuning(r: &Map<String, Value>, out: &mut CardStyle) {
    out.p_scale = int_in(r.get("pScale"), (P_SCALE.0, P_SCALE.1)).unwrap_or(P_SCALE.2);
    out.p_rotate = int_in(r.get("pRotate"), (P_ROTATE.0, P_ROTATE.1)).unwrap_or(P_ROTATE.2);
    if let Some(o) = int_in(r.get("pOpacity"), P_OPACITY) {
        out.p_opacity = Some(o);
    }
    out.p_fade = r.get("pFade").and_then(Value::as_str).and_then(|f| PATTERN_FADES.iter().find(|x| **x == f)).copied().unwrap_or("none");
    if let Some(s) = int_in(r.get("pSeed"), P_SEED) {
        out.p_seed = Some(s);
    }
    if let Some(ink) = hex_colour(r.get("pInk")) {
        out.p_ink = Some(ink);
    }
    if let Some(icon) = r.get("pIcon").and_then(Value::as_str).filter(|s| valid_icon(s)) {
        out.p_icon = Some(icon.to_string());
    }
    if let Some(emoji) = r.get("pEmoji").and_then(Value::as_str).filter(|s| valid_emoji_id(s)) {
        out.p_emoji = Some(emoji.to_string());
    }
    if let Some(stroke) = int_in(r.get("pStroke"), (P_STROKE.0, P_STROKE.1)).filter(|s| *s != P_STROKE.2) {
        out.p_stroke = Some(stroke);
    }
    if r.get("pLayer").and_then(Value::as_str) == Some("front") {
        out.p_layer_front = true;
    }
    if let Some(edge) = int_in(r.get("edge"), (EDGE.0, EDGE.1)).filter(|e| *e != EDGE.2) {
        out.edge = Some(edge);
    }
    if r.get("bannerSize").and_then(Value::as_str) == Some("short") {
        out.banner_short = true;
    }
}

/// `normalizeCardStyle`: whatever the server sent, each bad field back at
/// its default.
pub fn normalize(raw: &Value) -> CardStyle {
    let mut out = CardStyle::default();
    let Some(r) = raw.as_object() else { return out };
    let (c1, c2) = (hex_colour(r.get("c1")), hex_colour(r.get("c2")));
    let fill = r.get("fill").and_then(Value::as_str);
    // A gradient missing its second colour is still a colour somebody picked.
    match (fill, c1, c2) {
        (Some("gradient"), Some(a), Some(b)) => (out.fill, out.c1, out.c2) = (Fill::Gradient, Some(a), Some(b)),
        (Some("solid" | "gradient"), Some(a), _) => (out.fill, out.c1, out.c2) = (Fill::Solid, Some(a.clone()), Some(a)),
        _ => {}
    }
    if let Some(a) = r.get("angle").filter(|a| !a.is_null()) {
        let n = js_number(a);
        if n.is_finite() && (0.0..=360.0).contains(&n) {
            out.angle = js_round(n);
        }
    }
    out.pattern = pattern_id(r.get("pattern").unwrap_or(&Value::Null));
    out.cover_card = r.get("cover").and_then(Value::as_str) == Some("card");
    match r.get("fade").and_then(Value::as_str) {
        Some("banner") => out.fade = Fade::Banner,
        Some("none") => out.fade = Fade::None,
        _ => {}
    }
    out.colours_banner = r.get("colours").and_then(Value::as_str) == Some("banner");
    read_tuning(r, &mut out);
    out
}

impl CardStyle {
    /// Every field under its wire name, for reading back through `normalize`.
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("fill".into(), json!(match self.fill { Fill::Owl => "owl", Fill::Solid => "solid", Fill::Gradient => "gradient" }));
        if let Some(c) = &self.c1 {
            m.insert("c1".into(), json!(c));
        }
        if let Some(c) = &self.c2 {
            m.insert("c2".into(), json!(c));
        }
        m.insert("angle".into(), json!(self.angle));
        m.insert("pattern".into(), json!(self.pattern));
        m.insert("cover".into(), json!(if self.cover_card { "card" } else { "banner" }));
        m.insert("fade".into(), json!(match self.fade { Fade::Bottom => "bottom", Fade::Banner => "banner", Fade::None => "none" }));
        m.insert("colours".into(), json!(if self.colours_banner { "banner" } else { "card" }));
        m.insert("pScale".into(), json!(self.p_scale));
        m.insert("pRotate".into(), json!(self.p_rotate));
        m.insert("pFade".into(), json!(self.p_fade));
        let opt = |m: &mut Map<String, Value>, k: &str, v: Option<Value>| {
            if let Some(v) = v {
                m.insert(k.into(), v);
            }
        };
        opt(&mut m, "pOpacity", self.p_opacity.map(|v| json!(v)));
        opt(&mut m, "pSeed", self.p_seed.map(|v| json!(v)));
        opt(&mut m, "pInk", self.p_ink.as_ref().map(|v| json!(v)));
        opt(&mut m, "pIcon", self.p_icon.as_ref().map(|v| json!(v)));
        opt(&mut m, "pEmoji", self.p_emoji.as_ref().map(|v| json!(v)));
        opt(&mut m, "pStroke", self.p_stroke.map(|v| json!(v)));
        opt(&mut m, "pLayer", self.p_layer_front.then(|| json!("front")));
        opt(&mut m, "edge", self.edge.map(|v| json!(v)));
        opt(&mut m, "bannerSize", self.banner_short.then(|| json!("short")));
        Value::Object(m)
    }
}

/// `cardStyleForWire`: the style as the server stores it, defaults left
/// out, so the default card is None.
pub fn for_wire(style: &CardStyle) -> Option<Value> {
    let s = normalize(&style.to_json());
    let mut out = Map::new();
    if s.fill != Fill::Owl {
        if let Some(c1) = &s.c1 {
            out.insert("fill".into(), json!(if s.fill == Fill::Gradient { "gradient" } else { "solid" }));
            out.insert("c1".into(), json!(c1));
            if s.fill == Fill::Gradient {
                out.insert("c2".into(), json!(s.c2));
                if s.angle != DEFAULT_ANGLE {
                    out.insert("angle".into(), json!(s.angle));
                }
            }
        }
    }
    let full = s.to_json();
    let f = full.as_object().expect("an object");
    if s.pattern != "none" {
        out.insert("pattern".into(), json!(s.pattern));
    }
    if s.cover_card {
        out.insert("cover".into(), json!("card"));
    }
    if s.fade != Fade::Bottom {
        out.insert("fade".into(), f["fade"].clone());
    }
    if s.colours_banner {
        out.insert("colours".into(), json!("banner"));
    }
    if s.p_scale != P_SCALE.2 {
        out.insert("pScale".into(), json!(s.p_scale));
    }
    if s.p_rotate != P_ROTATE.2 {
        out.insert("pRotate".into(), json!(s.p_rotate));
    }
    if s.p_fade != "none" {
        out.insert("pFade".into(), json!(s.p_fade));
    }
    for key in ["pOpacity", "pSeed", "pInk", "pIcon", "pEmoji", "pStroke", "pLayer", "edge", "bannerSize"] {
        if let Some(v) = f.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub fn same(a: &CardStyle, b: &CardStyle) -> bool {
    for_wire(a) == for_wire(b)
}

/// `URLSearchParams`' serializer: `*-._` and alphanumerics as they are,
/// space as `+`, the rest as percent-encoded UTF-8.
fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn form_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `encodeCardStyle`: only what differs, bare hex, never a banner, bio or
/// pronouns.
pub fn encode(style: &CardStyle) -> String {
    let st = normalize(&style.to_json());
    let mut q: Vec<(&str, String)> = vec![("card", "b4b".into())];
    if st.fill != Fill::Owl {
        if let Some(c1) = &st.c1 {
            q.push(("colour", if st.fill == Fill::Gradient { "gradient" } else { "solid" }.into()));
            q.push(("c1", c1.trim_start_matches('#').into()));
            if st.fill == Fill::Gradient {
                if let Some(c2) = &st.c2 {
                    q.push(("c2", c2.trim_start_matches('#').into()));
                    if st.angle != DEFAULT_ANGLE {
                        q.push(("angle", st.angle.to_string()));
                    }
                }
            }
        }
    }
    if st.pattern != "none" {
        q.push(("pattern", st.pattern.clone()));
    }
    if st.colours_banner {
        q.push(("fill", "banner".into()));
    }
    if !st.colours_banner && st.cover_card {
        q.push(("cover", "card".into()));
    }
    match st.fade {
        Fade::Banner => q.push(("fade", "full".into())),
        Fade::None => q.push(("fade", "none".into())),
        Fade::Bottom => {}
    }
    if st.p_scale != P_SCALE.2 {
        q.push(("pScale", st.p_scale.to_string()));
    }
    if st.p_rotate != P_ROTATE.2 {
        q.push(("pRotate", st.p_rotate.to_string()));
    }
    if let Some(o) = st.p_opacity {
        q.push(("pOpacity", o.to_string()));
    }
    if st.p_fade != "none" {
        q.push(("pFade", st.p_fade.into()));
    }
    if let Some(s) = st.p_seed {
        q.push(("pSeed", s.to_string()));
    }
    if let Some(ink) = &st.p_ink {
        q.push(("pInk", ink.trim_start_matches('#').into()));
    }
    if let Some(icon) = &st.p_icon {
        q.push(("pIcon", icon.clone()));
    }
    if let Some(emoji) = &st.p_emoji {
        q.push(("pEmoji", emoji.clone()));
    }
    if let Some(s) = st.p_stroke {
        q.push(("pStroke", s.to_string()));
    }
    if st.p_layer_front {
        q.push(("pLayer", "front".into()));
    }
    if let Some(e) = st.edge {
        q.push(("edge", e.to_string()));
    }
    if st.banner_short {
        q.push(("bannerSize", "short".into()));
    }
    q.iter().map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v))).collect::<Vec<_>>().join("&")
}

/// The mockup's card ids. Every code names one; the client draws B4b
/// whatever it says.
const TEMPLATES: [&str; 11] = ["b4a", "b4b", "b4c", "b4d", "b1", "b1cut", "b2", "b3", "a", "c", "d"];

/// `decodeCardStyle`: a code, a link ending in one, or the JSON form.
pub fn decode(input: &str) -> Option<CardStyle> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    let raw: Map<String, Value> = if text.starts_with('{') {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(m)) => m,
            _ => return None,
        }
    } else {
        let query = text.split_once('?').map_or(text, |(_, q)| q);
        let mut m = Map::new();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            // `Object.fromEntries` keeps the last of a repeated key.
            m.insert(form_decode(k), Value::String(form_decode(v)));
        }
        m
    };
    let mut out = CardStyle::default();
    let mut present = TEMPLATES.contains(&js_string(raw.get("card")).to_lowercase().as_str());
    let colour = raw.get("colour").and_then(Value::as_str);
    if matches!(colour, Some("solid" | "gradient")) {
        let (c1, c2) = (hex_colour(raw.get("c1")), hex_colour(raw.get("c2")));
        if let Some(c1) = c1 {
            if colour == Some("solid") || c2.is_some() {
                out.fill = if colour == Some("gradient") { Fill::Gradient } else { Fill::Solid };
                out.c2 = Some(c2.unwrap_or_else(|| c1.clone()));
                out.c1 = Some(c1);
                present = true;
            }
        }
    }
    if let Some(a) = raw.get("angle") {
        let n = js_number(a);
        if n.is_finite() && (0.0..=360.0).contains(&n) {
            out.angle = js_round(n);
        }
    }
    if let Some(p) = raw.get("pattern").and_then(Value::as_str) {
        if pattern_id(&json!(p)) == p {
            out.pattern = p.to_string();
            present = true;
        }
    }
    let field = |k: &str| raw.get(k).and_then(Value::as_str);
    if field("fill") == Some("banner") {
        out.colours_banner = true;
    }
    if field("cover") == Some("card") {
        out.cover_card = true;
    }
    match field("fade") {
        Some("full") => out.fade = Fade::Banner,
        Some("none") => out.fade = Fade::None,
        _ => {}
    }
    read_tuning(&raw, &mut out);
    present.then_some(out)
}

/// Bidi overrides and every control character, so a bio can't reorder the
/// name beside it.
fn unsafe_char(c: char) -> bool {
    matches!(c as u32, 0x00..=0x1f | 0x7f..=0x9f | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
}

fn js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `cardText`: one line, trimmed, cut to `max` characters. Empty is None.
pub fn card_text(value: &Value, max: usize) -> Option<String> {
    let s = value.as_str()?;
    let swapped: String = s.chars().map(|c| if unsafe_char(c) { ' ' } else { c }).collect();
    let flat = swapped.split(js_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return None;
    }
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() > max {
        Some(chars[..max].iter().collect::<String>().trim_end_matches(js_space).to_string())
    } else {
        Some(flat)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardProfile {
    pub card_style: CardStyle,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_line: Option<String>,
}

/// `cardProfileOf`: a member-list entry that may predate cards.
pub fn card_profile_of(member: &Value) -> CardProfile {
    let get = |k: &str| member.get(k).unwrap_or(&Value::Null);
    CardProfile {
        card_style: normalize(get("cardStyle")),
        bio: card_text(get("bio"), BIO_MAX),
        pronouns: card_text(get("pronouns"), PRONOUNS_MAX),
        status_line: card_text(get("statusLine"), STATUS_LINE_MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(code: &str) -> CardStyle {
        decode(code).expect("a style")
    }

    #[test]
    fn line_weight_outline_and_layer() {
        let style = normalize(&json!({ "pattern": "waves-1", "pStroke": 220, "edge": 3, "pLayer": "front" }));
        assert_eq!((style.p_stroke, style.edge, style.p_layer_front), (Some(220), Some(3), true));
        assert_eq!(for_wire(&style), Some(json!({ "pattern": "waves-1", "pStroke": 220, "pLayer": "front", "edge": 3 })));
        assert_eq!(decode(&encode(&style)), Some(style));
        let plain = normalize(&json!({ "pStroke": 100, "edge": 1, "pLayer": "behind" }));
        assert_eq!((plain.p_stroke, plain.edge, plain.p_layer_front), (None, None, false));
        for bad in [json!({ "pStroke": 39 }), json!({ "pStroke": 301 }), json!({ "edge": -1 }), json!({ "edge": 7 }), json!({ "pLayer": "top" })] {
            assert_eq!(for_wire(&normalize(&bad)), None, "{bad}");
        }
    }

    #[test]
    fn short_banner() {
        let style = normalize(&json!({ "pattern": "dots", "bannerSize": "short" }));
        assert!(style.banner_short);
        assert_eq!(for_wire(&style), Some(json!({ "pattern": "dots", "bannerSize": "short" })));
        assert_eq!(decode(&encode(&style)), Some(style));
        for other in [json!("tall"), json!(true), json!("SHORT")] {
            assert!(!normalize(&json!({ "bannerSize": other })).banner_short);
        }
    }

    #[test]
    fn codes_carry_only_what_differs() {
        assert_eq!(encode(&CardStyle::default()), "card=b4b");
        let g = CardStyle { fill: Fill::Gradient, c1: Some("#1D4E89".into()), c2: Some("#3fb6a8".into()), pattern: "contours".into(), ..Default::default() };
        assert_eq!(encode(&g), "card=b4b&colour=gradient&c1=1d4e89&c2=3fb6a8&pattern=contours");
        let s = CardStyle { fill: Fill::Solid, c1: Some("#ffd400".into()), pattern: "dots".into(), cover_card: true, fade: Fade::Banner, ..Default::default() };
        assert_eq!(encode(&s), "card=b4b&colour=solid&c1=ffd400&pattern=dots&cover=card&fade=full");
        assert_eq!(encode(&CardStyle { colours_banner: true, cover_card: true, ..Default::default() }), "card=b4b&fill=banner");
        assert_eq!(encode(&CardStyle { colours_banner: true, fade: Fade::None, ..Default::default() }), "card=b4b&fill=banner&fade=none");
    }

    #[test]
    fn mockup_codes_read() {
        assert_eq!(d("card=b4c&colour=solid&c1=ffd400"), CardStyle { fill: Fill::Solid, c1: Some("#ffd400".into()), c2: Some("#ffd400".into()), ..Default::default() });
        let night = d("card=b4b&colour=gradient&c1=0b0b12&c2=5b2a86&angle=160&pattern=weave&fade=full");
        assert_eq!((night.angle, night.fade), (160, Fade::Banner));
        assert!(d("card=b4b&fill=banner").colours_banner);
    }

    #[test]
    fn link_query_and_json_read_alike() {
        let want = decode("colour=solid&c1=ffd400");
        assert_eq!(decode("https://gryt.chat/card?colour=solid&c1=ffd400"), want);
        assert_eq!(decode(r##"{"colour":"solid","c1":"#FFD400"}"##), want);
        for bad in ["", "   ", "hello", "{not json", "[1,2]", "colour=solid", "colour=gradient&c1=ffd400", "c1=zzzzzz"] {
            assert_eq!(decode(bad), None, "{bad:?}");
        }
        assert_eq!(d("card=b4b&pattern=stars").pattern, "none");
        assert_eq!(decode("pattern=stars"), None);
    }

    #[test]
    fn bad_fields_fall_back_one_at_a_time() {
        assert_eq!(normalize(&Value::Null), CardStyle::default());
        assert_eq!(normalize(&json!("nope")), CardStyle::default());
        let s = normalize(&json!({ "fill": "solid", "c1": "red", "pattern": "dots", "cover": "sideways", "fade": "banner", "angle": 999 }));
        assert_eq!((s.fill, s.pattern.as_str(), s.cover_card, s.fade, s.angle), (Fill::Owl, "dots", false, Fade::Banner, 135));
        assert_eq!(normalize(&json!({ "pEmoji": "line\nbreak" })).p_emoji, None);
        assert_eq!(normalize(&json!({ "pEmoji": "a".repeat(97) })).p_emoji, None);
        let half = normalize(&json!({ "fill": "gradient", "c1": "#ABCDEF" }));
        assert_eq!((half.fill, half.c1.as_deref()), (Fill::Solid, Some("#abcdef")));
    }

    #[test]
    fn the_servers_sparse_shape_round_trips() {
        assert_eq!(normalize(&json!({})), CardStyle::default());
        let server = json!({ "fill": "gradient", "c1": "#1d4e89", "c2": "#3fb6a8", "pattern": "contours", "colours": "banner" });
        assert_eq!(for_wire(&normalize(&server)), Some(server));
        assert_eq!(for_wire(&CardStyle::default()), None);
        let g = CardStyle { fill: Fill::Gradient, c1: Some("#000000".into()), c2: Some("#ffffff".into()), angle: 90, ..Default::default() };
        assert_eq!(for_wire(&g), Some(json!({ "fill": "gradient", "c1": "#000000", "c2": "#ffffff", "angle": 90 })));
    }

    #[test]
    fn text_is_one_safe_line() {
        assert_eq!(card_text(&json!("  Mostly on\nafter   nine. "), BIO_MAX).as_deref(), Some("Mostly on after nine."));
        assert_eq!(card_text(&json!("\u{202e}evil"), PRONOUNS_MAX).as_deref(), Some("evil"));
        assert_eq!(card_text(&json!("   "), STATUS_LINE_MAX), None);
        assert_eq!(card_text(&json!(42), STATUS_LINE_MAX), None);
        assert_eq!(card_text(&json!("x".repeat(500)), BIO_MAX).map(|s| s.chars().count()), Some(BIO_MAX));
        assert_eq!(card_text(&json!("\u{1f989}".repeat(50)), PRONOUNS_MAX).map(|s| s.chars().count()), Some(PRONOUNS_MAX));
        assert_eq!(card_profile_of(&json!({})), CardProfile::default());
    }

    #[test]
    fn pattern_ids() {
        let ids: Vec<&str> = BUILTIN_PATTERNS.iter().copied().chain(TILES.iter().map(|t| t.0)).collect();
        let mut seen = std::collections::HashSet::new();
        assert!(ids.iter().all(|id| seen.insert(*id)), "ids are unique");
        assert!(ids.iter().all(|id| (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')));
        assert_eq!(pattern_id(&json!("sparkles")), "none");
        assert_eq!(pattern_id(&json!(7)), "none");
        assert_eq!(pattern_id(&json!("waves-1")), "waves-1");
    }
}
