//! `@gryt/owl`: Gryt's owl avatars. The same seed draws the same owl here as
//! in Gryt, byte for byte, which `tests/owl_matches_gryt.rs` checks against
//! fixtures written by the real generator. Artwork tables are `owl_data.rs`.

use std::collections::HashSet;

pub struct AccessoryPath {
    pub d: &'static str,
    pub fill: Option<&'static str>,
    pub stroke: Option<&'static str>,
    pub stroke_width: Option<&'static str>,
    pub linecap: Option<&'static str>,
    pub linejoin: Option<&'static str>,
    pub evenodd: bool,
}

pub struct Accessory {
    pub name: &'static str,
    /// Its two letters in a worn code.
    pub key: &'static str,
    pub slot: &'static str,
    pub layer: &'static str,
    pub excludes: &'static [&'static str],
    pub weight: f64,
    pub recolour: &'static [(&'static str, &'static str)],
    pub hides: &'static [&'static str],
    pub paths: &'static [AccessoryPath],
}

pub const SLOTS: [&str; 7] = ["expression", "eyewear", "head", "neck", "body", "held", "back"];
const EMPTY_WEIGHT: f64 = 1000.0;
pub const PALETTE_NAMES: [&str; 10] = ["violet", "amber", "teal", "pink", "blue", "green", "red", "gold", "indigo", "cyan"];
pub const SCHEMES: [&str; 3] = ["night", "day", "dusk"];
pub const EAR_STYLES: [&str; 2] = ["none", "tufts"];
const VIEWBOX: f64 = 1024.0;

/// `avatarSeed`: the nickname trimmed and lower-cased, or nothing.
pub fn avatar_seed(nickname: &str) -> Option<String> {
    let t = nickname.trim().to_lowercase();
    (!t.is_empty()).then_some(t)
}

/// JS `Math.round`: nearest, ties toward +infinity.
fn js_round(x: f64) -> f64 {
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}

/// `hash32`: FNV-1a over UTF-16 code units, with an avalanche tail.
pub fn hash32(input: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for unit in input.encode_utf16() {
        h ^= unit as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846ca68b);
    h ^= h >> 16;
    h
}

fn unit(seed: &str, channel: &str) -> f64 {
    let mut a = hash32(&format!("{seed}::{channel}")).wrapping_add(0x6d2b79f5);
    a = (a ^ (a >> 15)).wrapping_mul(a | 1);
    a ^= a.wrapping_add((a ^ (a >> 7)).wrapping_mul(a | 61));
    (a ^ (a >> 14)) as f64 / 4294967296.0
}

fn pick<'a>(seed: &str, channel: &str, list: &[&'a str]) -> &'a str {
    let i = (unit(seed, channel) * list.len() as f64).floor() as usize;
    list[i.min(list.len() - 1)]
}

fn pick_weighted<'a>(seed: &str, channel: &str, entries: &[(&'a str, f64)]) -> &'a str {
    let total: f64 = entries.iter().map(|(_, w)| w).sum();
    let mut roll = unit(seed, channel) * total;
    for (v, w) in entries {
        roll -= w;
        if roll < 0.0 {
            return v;
        }
    }
    entries[entries.len() - 1].0
}

/// `pickWeightedByName`: the exponential-clock draw, each candidate on its own
/// channel, keys quantised to twelve digits and ties broken by name.
fn pick_weighted_by_name<T: Copy>(seed: &str, channel: &str, entries: &[(Option<T>, &str, f64)]) -> Option<T> {
    const QUANTUM: f64 = 1e12;
    let mut best = None;
    let mut best_key = f64::NEG_INFINITY;
    let mut best_id = "";
    for (value, id, weight) in entries {
        if *weight <= 0.0 {
            continue;
        }
        let u = unit(seed, &format!("{channel}::{id}"));
        let key = js_round((u.ln() / weight) * QUANTUM) / QUANTUM;
        if key > best_key || (key == best_key && *id < best_id) {
            best = *value;
            best_key = key;
            best_id = id;
        }
    }
    best
}

fn hex(v: f64) -> String {
    let byte = js_round(v * 255.0).clamp(0.0, 255.0) as u8;
    format!("{byte:02x}")
}

/// `hsl`, to `#rrggbb`.
pub fn hsl(h: f64, s: f64, l: f64) -> String {
    let hue = ((h % 360.0) + 360.0) % 360.0;
    let (sat, light) = (s / 100.0, l / 100.0);
    let c = (1.0 - (2.0 * light - 1.0).abs()) * sat;
    let x = c * (1.0 - (((hue / 60.0) % 2.0) - 1.0).abs());
    let m = light - c / 2.0;
    let sectors = [[c, x, 0.0], [x, c, 0.0], [0.0, c, x], [0.0, x, c], [x, 0.0, c], [c, 0.0, x]];
    let i = if hue < 60.0 { 0 } else { ((hue / 60.0).floor() as usize).min(5) };
    let [r, g, b] = sectors[i];
    format!("#{}{}{}", hex(r + m), hex(g + m), hex(b + m))
}

fn hue_of(name: &str) -> f64 {
    match name {
        "violet" => 280.0,
        "amber" => 24.0,
        "teal" => 170.0,
        "pink" => 330.0,
        "blue" => 210.0,
        "green" => 140.0,
        "red" => 350.0,
        "gold" => 45.0,
        "indigo" => 260.0,
        _ => 195.0,
    }
}

fn apart(a: f64, b: f64) -> f64 {
    (((a - b + 540.0) % 360.0) - 180.0).abs()
}

const MATERIALS: [(&str, &str); 21] = [
    ("steelLight", "#dfe4e8"), ("steel", "#aab3bc"), ("steelDeep", "#77818b"),
    ("woodLight", "#dba46c"), ("wood", "#a8703f"), ("woodDeep", "#71472a"),
    ("redLight", "#f2756c"), ("red", "#d63a31"), ("redDeep", "#97241f"),
    ("blueLight", "#6a98d8"), ("blue", "#2f5ea8"), ("blueDeep", "#1c3a6c"),
    ("yellowLight", "#ffd966"), ("yellow", "#f2b632"), ("yellowDeep", "#c3870f"),
    ("blackLight", "#4d5058"), ("black", "#2b2d32"), ("blackDeep", "#17181b"),
    ("whiteLight", "#ffffff"), ("white", "#eceff2"), ("whiteDeep", "#c6ccd3"),
];

/// An owl's colours by slot name, the way accessories refer to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(Vec<(&'static str, String)>);

impl Palette {
    pub fn get(&self, slot: &str) -> &str {
        self.0.iter().find(|(k, _)| *k == slot).map_or("undefined", |(_, v)| v.as_str())
    }

    fn set(&mut self, slot: &str, value: String) {
        if let Some(e) = self.0.iter_mut().find(|(k, _)| *k == slot) {
            e.1 = value;
        }
    }
}

/// `owlPalette`.
pub fn palette(name: &str, scheme: &str) -> Palette {
    let h = hue_of(name);
    let far = if apart(h, 34.0) >= apart(h, 202.0) { 34.0 } else { 202.0 };
    let s = |dh: f64, s: f64, l: f64| hsl(h + dh, s, l);
    let own: [(&str, String); 9] = match scheme {
        "night" => [
            ("background", s(0.0, 36.0, 26.0)), ("body", s(10.0, 48.0, 67.0)), ("face", s(20.0, 52.0, 88.0)),
            ("accent", s(0.0, 38.0, 24.0)), ("wing", s(4.0, 38.0, 53.0)), ("trimLight", s(6.0, 40.0, 60.0)),
            ("trim", s(2.0, 38.0, 42.0)), ("trimDeep", s(4.0, 40.0, 31.0)), ("trimSoft", s(18.0, 44.0, 91.0)),
        ],
        "day" => [
            ("background", s(0.0, 60.0, 64.0)), ("body", s(-4.0, 33.0, 30.0)), ("face", s(18.0, 52.0, 87.0)),
            ("accent", s(-8.0, 34.0, 22.0)), ("wing", s(-4.0, 36.0, 22.0)), ("trimLight", s(6.0, 38.0, 70.0)),
            ("trim", s(2.0, 34.0, 55.0)), ("trimDeep", s(4.0, 36.0, 41.0)), ("trimSoft", s(18.0, 40.0, 88.0)),
        ],
        _ => [
            ("background", s(0.0, 54.0, 60.0)), ("body", s(6.0, 56.0, 78.0)), ("face", s(22.0, 66.0, 93.0)),
            ("accent", s(-10.0, 40.0, 29.0)), ("wing", s(-8.0, 34.0, 45.0)), ("trimLight", s(6.0, 38.0, 62.0)),
            ("trim", s(2.0, 36.0, 45.0)), ("trimDeep", s(4.0, 38.0, 33.0)), ("trimSoft", s(20.0, 48.0, 93.0)),
        ],
    };
    let mut out: Vec<(&'static str, String)> = own.into_iter().collect();
    out.push(("gold", hsl(far, 58.0, 50.0)));
    out.push(("goldDeep", hsl(far - 2.0, 56.0, 41.0)));
    out.extend(MATERIALS.iter().map(|(k, v)| (*k, v.to_string())));
    Palette(out)
}

/// `fmt`: two decimals, JS's shortest form, and no negative zero.
fn fmt(v: f64) -> String {
    let r = js_round(v * 100.0) / 100.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

type Point = (f64, f64);

/// `symmetric`: a half outline mirrored about `ax`.
fn symmetric(points: &[Point], cap: f64, ax: f64, top: f64, hw: f64, h: f64) -> String {
    let px = |p: Point| fmt(ax + p.0 * hw);
    let py = |p: Point| fmt(top + p.1 * h);
    let flip = |p: Point| (-p.0, p.1);
    let mut out = format!("M{} {}", px(points[0]), py(points[0]));
    let mut i = 1;
    while i + 2 < points.len() {
        let (c1, c2, e) = (points[i], points[i + 1], points[i + 2]);
        out += &format!("C{} {} {} {} {} {}", px(c1), py(c1), px(c2), py(c2), px(e), py(e));
        i += 3;
    }
    let last = points[points.len() - 1];
    let bulge = (last.0, last.1 + cap);
    out += &format!(
        "C{} {} {} {} {} {}",
        px(bulge), py(bulge), px(flip(bulge)), py(flip(bulge)), px(flip(last)), py(flip(last))
    );
    let mut i = points.len() as isize - 2;
    while i >= 2 {
        let u = i as usize;
        let (c2, c1, e) = (flip(points[u]), flip(points[u - 1]), flip(points[u - 2]));
        out += &format!("C{} {} {} {} {} {}", px(c2), py(c2), px(c1), py(c1), px(e), py(e));
        i -= 3;
    }
    out + "Z"
}

fn closed(points: &[Point]) -> String {
    let mut out = format!("M{} {}", fmt(points[0].0), fmt(points[0].1));
    let mut i = 1;
    while i + 2 < points.len() {
        let (c1, c2, e) = (points[i], points[i + 1], points[i + 2]);
        out += &format!("C{} {} {} {} {} {}", fmt(c1.0), fmt(c1.1), fmt(c2.0), fmt(c2.1), fmt(e.0), fmt(e.1));
        i += 3;
    }
    out + "Z"
}

fn path(d: &str, fill: &str) -> String {
    format!(r#"<path d="{d}" fill="{fill}"/>"#)
}

// `OWL`, the metrics.
const CX: f64 = 512.0;
const CROWN: f64 = 191.0;
const HALF: f64 = 395.0;
const SHOULDER: f64 = 677.0;
const HEAD_HEIGHT: f64 = 486.0;
const FACE_TOP: f64 = 353.0;
const FACE_HALF: f64 = 289.5;
const FACE_HEIGHT: f64 = 419.0;
const EYE_Y: f64 = 495.7;
const EYE_GAP: f64 = 286.3;
const EYE_R: f64 = 50.5;
const BEAK_TOP: f64 = 573.19;
const BEAK_HALF: f64 = 60.0;
const BEAK_HEIGHT: f64 = 104.0;

const SILHOUETTE: [Point; 10] = [
    (0.0, 0.0),
    (0.2942, 0.0074), (0.5235, 0.0494), (0.7352, 0.2231),
    (1.0096, 0.4482), (1.004, 0.7035), (0.9999, 1.0),
    (1.1858, 1.3539), (1.2238, 1.6749), (1.0547, 2.0473),
];

const PLATE: [Point; 22] = [
    (0.0, 0.0743),
    (0.0114, 0.0743), (0.2652, 0.0), (0.4573, 0.0),
    (0.7469, 0.0), (0.9835, 0.1137), (0.9991, 0.3106),
    (0.9991, 0.3517), (0.9968, 0.3714), (0.9948, 0.3908),
    (0.9841, 0.4538), (0.9608, 0.5157), (0.9254, 0.5745),
    (0.8752, 0.6582), (0.8015, 0.7341), (0.7086, 0.7981),
    (0.6158, 0.8621), (0.5056, 0.9129), (0.3843, 0.9475),
    (0.263, 0.9822), (0.1319, 1.0), (0.0, 1.0),
];

const BEAK: [Point; 4] = [(0.0, 0.0), (1.004, 0.0034), (0.4035, 0.6483), (0.0621, 0.9965)];
const BEAK_CAP: f64 = 0.0269;

const BLOB: [Point; 13] = [
    (-0.36, -1.0),
    (0.194, -1.2), (0.804, -0.911), (1.0, -0.354),
    (1.2, 0.194), (0.911, 0.804), (0.354, 1.0),
    (-0.194, 1.2), (-0.804, 0.911), (-1.0, 0.354),
    (-1.2, -0.194), (-0.911, -0.804), (-0.36, -1.0),
];

fn ears(style: &str, fill: &str) -> String {
    if style == "none" {
        return String::new();
    }
    let at = |side: f64, fx: f64, fy: f64| (CX + side * HALF * fx, CROWN + HEAD_HEIGHT * fy);
    let one = |side: f64| {
        path(
            &closed(&[at(side, 0.7245, 0.2231), at(side, 0.691, 0.2023), at(side, 0.929, 0.1089), at(side, 0.5413, 0.1089)]),
            fill,
        )
    };
    one(-1.0) + &one(1.0)
}

fn wing(fill: &str, side: f64) -> String {
    let at = |fx: f64, fy: f64| (CX + side * HALF * fx, SHOULDER + HEAD_HEIGHT * fy);
    let pts = [
        at(0.9999, 0.0), at(1.1858, 0.3539), at(1.2238, 0.6749), at(1.0547, 1.0473),
        at(0.6458, 1.0473), at(0.6458, 1.0473), at(0.6458, 1.0473),
        at(0.5918, 0.7894), at(0.6347, 0.4908), at(0.7649, 0.3144),
        at(0.845, 0.2059), at(0.9324, 0.1124), at(0.9999, 0.0),
    ];
    path(&closed(&pts), fill)
}

fn eye(fill: &str, side: f64) -> String {
    let pts: Vec<Point> = BLOB
        .iter()
        .map(|&(x, y)| (CX + side * (EYE_GAP / 2.0) + side * x * EYE_R, EYE_Y + y * EYE_R))
        .collect();
    path(&closed(&pts), fill)
}

fn accessory(name: &str) -> Option<&'static Accessory> {
    crate::owl_data::ACCESSORIES.iter().find(|a| a.name == name)
}

/// `OwlOptions`: what a caller pins instead of letting the seed choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// A palette name. One this build doesn't know falls back to the seed's.
    pub palette: Option<String>,
    pub scheme: Option<String>,
    pub ears: Option<String>,
    /// Per slot, `None` is nothing worn. A slot left out is the seed's choice.
    pub wearing: Vec<(&'static str, Option<String>)>,
    pub tint: Vec<(&'static str, String)>,
    pub background: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { palette: None, scheme: None, ears: None, wearing: Vec::new(), tint: Vec::new(), background: true }
    }
}

/// What a seed wears, slot by slot, with the caller's picks taking over. A
/// slot conflicting with one already worn comes up empty.
fn choose_accessories(seed: &str, asked: &[(&'static str, Option<String>)]) -> Vec<(&'static str, &'static Accessory)> {
    let mut worn: Vec<(&'static str, &'static Accessory)> = Vec::new();
    for slot in SLOTS {
        if let Some((_, pinned)) = asked.iter().find(|(s, _)| *s == slot) {
            if let Some(a) = pinned.as_deref().and_then(accessory) {
                worn.push((slot, a));
            }
            continue;
        }
        let available: Vec<&'static Accessory> = crate::owl_data::ACCESSORIES
            .iter()
            .filter(|a| a.slot == slot)
            .filter(|a| {
                !worn.iter().any(|(t, _)| a.excludes.contains(t)) && !worn.iter().any(|(_, w)| w.excludes.contains(&slot))
            })
            .collect();
        if available.is_empty() {
            continue;
        }
        let mut entries: Vec<(Option<&'static Accessory>, &str, f64)> = vec![(None, "", EMPTY_WEIGHT)];
        entries.extend(available.iter().map(|a| (Some(*a), a.name, a.weight)));
        if let Some(a) = pick_weighted_by_name(seed, &format!("wear:{slot}"), &entries) {
            worn.push((slot, a));
        }
    }
    worn
}

/// `resolveOwl`'s choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub palette_name: &'static str,
    pub scheme: &'static str,
    pub ears: &'static str,
    /// Slot and accessory name, in slot order.
    pub wearing: Vec<(&'static str, &'static str)>,
    pub tint: Vec<(&'static str, &'static str)>,
}

fn known(list: &[&'static str], asked: Option<&str>) -> Option<&'static str> {
    asked.and_then(|a| list.iter().find(|x| **x == a).copied())
}

pub fn resolve(seed: &str) -> Resolved {
    resolve_with(seed, &Options::default())
}

pub fn resolve_with(seed: &str, o: &Options) -> Resolved {
    Resolved {
        palette_name: known(&PALETTE_NAMES, o.palette.as_deref()).unwrap_or_else(|| pick(seed, "palette", &PALETTE_NAMES)),
        scheme: known(&SCHEMES, o.scheme.as_deref()).unwrap_or_else(|| pick(seed, "scheme", &SCHEMES)),
        ears: known(&["tufts", "none"], o.ears.as_deref())
            .unwrap_or_else(|| pick_weighted(seed, "ears", &[("tufts", 68.0), ("none", 32.0)])),
        wearing: choose_accessories(seed, &o.wearing).into_iter().map(|(s, a)| (s, a.name)).collect(),
        tint: SLOTS
            .iter()
            .filter_map(|slot| {
                let name = o.tint.iter().find(|(s, _)| s == slot).map(|(_, n)| n.as_str());
                known(&PALETTE_NAMES, name).map(|n| (*slot, n))
            })
            .collect(),
    }
}

fn render_accessories(worn: &[(&'static Accessory, Palette)], layer: &str) -> String {
    let mut out = String::new();
    for (a, p) in worn.iter().filter(|(a, _)| a.layer == layer) {
        for ap in a.paths {
            out += &format!(r#"<path d="{}""#, ap.d);
            if ap.evenodd {
                out += r#" fill-rule="evenodd" clip-rule="evenodd""#;
            }
            out += &format!(r#" fill="{}""#, ap.fill.map_or("none", |f| p.get(f)));
            if let Some(stroke) = ap.stroke {
                out += &format!(r#" stroke="{}" stroke-width="{}""#, p.get(stroke), ap.stroke_width.unwrap_or("1"));
                if let Some(c) = ap.linecap {
                    out += &format!(r#" stroke-linecap="{c}""#);
                }
                if let Some(j) = ap.linejoin {
                    out += &format!(r#" stroke-linejoin="{j}""#);
                }
            }
            out += "/>";
        }
    }
    out
}

/// `owlAvatarSvg(seed, { size })`, back to front.
pub fn svg(seed: &str, size: u32) -> String {
    svg_with(seed, size, &Options::default())
}

pub fn svg_with(seed: &str, size: u32, o: &Options) -> String {
    let r = resolve_with(seed, o);
    let worn: Vec<(&'static str, &'static Accessory)> = r.wearing.iter().filter_map(|(s, n)| accessory(n).map(|a| (*s, a))).collect();
    let base = palette(r.palette_name, r.scheme);
    let background = base.get("background").to_string();
    let mut p = base;
    for (_, a) in &worn {
        if a.recolour.is_empty() {
            continue;
        }
        let before = p.clone();
        for (part, source) in a.recolour {
            p.set(part, before.get(source).to_string());
        }
    }
    // A tinted slot is painted from the repainted palette with that palette's colours over it.
    let painted: Vec<(&'static Accessory, Palette)> = worn
        .iter()
        .map(|(slot, a)| {
            let mut own = p.clone();
            if let Some((_, name)) = r.tint.iter().find(|(s, _)| s == slot) {
                for (k, v) in palette(name, r.scheme).0 {
                    own.set(k, v);
                }
            }
            (*a, own)
        })
        .collect();
    let hidden: HashSet<&str> = worn.iter().flat_map(|(_, a)| a.hides.iter().copied()).collect();
    let gone = |part: &str, pair: Option<&str>| hidden.contains(part) || pair.is_some_and(|q| hidden.contains(q));
    let draw = |part: &str, pair: Option<&str>, markup: String| if gone(part, pair) { String::new() } else { markup };

    let parts = render_accessories(&painted, "behind")
        + &draw("earTufts", None, ears(r.ears, p.get("body")))
        + &draw("body", None, path(&symmetric(&SILHOUETTE, 0.0, CX, CROWN, HALF, HEAD_HEIGHT), p.get("body")))
        + &draw("wingLeft", Some("wings"), wing(p.get("wing"), -1.0))
        + &draw("wingRight", Some("wings"), wing(p.get("wing"), 1.0))
        + &render_accessories(&painted, "underFace")
        + &draw("face", None, path(&symmetric(&PLATE, 0.0, CX, FACE_TOP, FACE_HALF, FACE_HEIGHT), p.get("face")))
        + &render_accessories(&painted, "overFace")
        + &draw("eyeLeft", Some("eyes"), eye(p.get("accent"), -1.0))
        + &draw("eyeRight", Some("eyes"), eye(p.get("accent"), 1.0))
        + &draw("beak", None, path(&symmetric(&BEAK, BEAK_CAP, CX, BEAK_TOP, BEAK_HALF, BEAK_HEIGHT), p.get("accent")))
        + &render_accessories(&painted, "overEyes")
        + &render_accessories(&painted, "overAll");

    let v = VIEWBOX as u32;
    let field = if o.background { format!(r#"<rect width="{v}" height="{v}" fill="{background}"/>"#) } else { String::new() };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {v} {v}" fill="none" role="img" aria-hidden="true">{field}{parts}</svg>"#
    )
}

/// The slots a worn code lists first; the later ones come after the colours.
const FIRST_SLOTS: usize = 5;
const PALETTE_KEYS: [(&str, &str); 10] = [
    ("violet", "aa"), ("amber", "ab"), ("teal", "ac"), ("pink", "ad"), ("blue", "ae"),
    ("green", "af"), ("red", "ag"), ("gold", "ah"), ("indigo", "ai"), ("cyan", "aj"),
];
const SCHEME_KEYS: [(&str, &str); 3] = [("night", "aa"), ("day", "ab"), ("dusk", "ac")];
const EAR_KEYS: [(&str, &str); 2] = [("none", "aa"), ("tufts", "ab")];

fn by_key(keys: &[(&'static str, &str)], key: &str) -> Option<&'static str> {
    keys.iter().find(|(_, k)| *k == key).map(|(n, _)| *n)
}

fn key_of(keys: &[(&str, &'static str)], name: Option<&str>) -> &'static str {
    name.and_then(|n| keys.iter().find(|(k, _)| *k == n)).map_or("--", |(_, v)| v)
}

/// `encodeWorn`: the first five slots, the three settings, their tints, then the later
/// slots and theirs, appended so an older decoder still reads the first eight fields.
pub fn encode_worn(o: &Options) -> String {
    let slot = |s: &str| {
        o.wearing.iter().find(|(w, _)| *w == s).and_then(|(_, n)| n.as_deref()).and_then(accessory).map_or("--", |a| a.key)
    };
    let tint = |s: &str| key_of(&PALETTE_KEYS, o.tint.iter().find(|(t, _)| *t == s).map(|(_, n)| n.as_str()));
    let (first, later) = SLOTS.split_at(FIRST_SLOTS);
    let mut out: Vec<&str> = first.iter().map(|s| slot(s)).collect();
    out.push(key_of(&PALETTE_KEYS, o.palette.as_deref()));
    out.push(key_of(&SCHEME_KEYS, o.scheme.as_deref()));
    out.push(key_of(&EAR_KEYS, o.ears.as_deref()));
    out.extend(first.iter().map(|s| tint(s)));
    out.extend(later.iter().map(|s| slot(s)));
    out.extend(later.iter().map(|s| tint(s)));
    out.concat()
}

/// `decodeWorn` and `wornToOptions`: a member's designed look, two letters a
/// field, read by position so a code from a newer build still reads.
pub fn decode_worn(value: Option<&str>) -> Option<Options> {
    let value = value.filter(|v| !v.is_empty())?;
    // JavaScript's trim: no U+0085, but U+FEFF.
    let trimmed = value.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}').to_lowercase();
    if trimmed.is_empty() || !trimmed.is_ascii() || trimmed.len() % 2 != 0 {
        return None;
    }
    let fields: Vec<&str> = (0..trimmed.len()).step_by(2).map(|i| &trimmed[i..i + 2]).collect();
    if !fields.iter().all(|f| *f == "--" || f.bytes().all(|b| b.is_ascii_lowercase())) || fields.len() < FIRST_SLOTS {
        return None;
    }
    let read = |slot: &'static str, key: &str| -> (&'static str, Option<String>) {
        let name = (key != "--")
            .then(|| crate::owl_data::ACCESSORIES.iter().find(|a| a.slot == slot && a.key == key))
            .flatten()
            .map(|a| a.name.to_string());
        (slot, name)
    };
    let later_at = FIRST_SLOTS * 2 + 3;
    let later = &SLOTS[FIRST_SLOTS..];
    let mut wearing: Vec<(&'static str, Option<String>)> = SLOTS[..FIRST_SLOTS].iter().zip(&fields).map(|(s, k)| read(s, k)).collect();
    for (i, slot) in later.iter().enumerate() {
        if let Some(key) = fields.get(later_at + i).filter(|k| **k != "--") {
            wearing.push(read(slot, key));
        }
    }
    let at = |i: usize| fields.get(i).copied().unwrap_or("--");
    let tint_at = |slot: &'static str, i: usize| by_key(&PALETTE_KEYS, at(i)).map(|n| (slot, n.to_string()));
    let tint = SLOTS[..FIRST_SLOTS]
        .iter()
        .enumerate()
        .filter_map(|(i, s)| tint_at(s, FIRST_SLOTS + 3 + i))
        .chain(later.iter().enumerate().filter_map(|(i, s)| tint_at(s, later_at + later.len() + i)))
        .collect();
    Some(Options {
        palette: by_key(&PALETTE_KEYS, at(FIRST_SLOTS)).map(String::from),
        scheme: by_key(&SCHEME_KEYS, at(FIRST_SLOTS + 1)).map(String::from),
        ears: by_key(&EAR_KEYS, at(FIRST_SLOTS + 2)).map(String::from),
        wearing,
        tint,
        background: true,
    })
}

/// `owlAvatarColour`: the field's colour, which voice tiles are tinted from.
pub fn colour(seed: &str) -> String {
    colour_with(seed, &Options::default())
}

/// The same, in a designed look, whose palette and scheme win over the seed's.
pub fn colour_with(seed: &str, o: &Options) -> String {
    let r = resolve_with(seed, o);
    palette(r.palette_name, r.scheme).get("background").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_is_the_trimmed_lowercase_name() {
        assert_eq!(avatar_seed("  Sivert "), Some("sivert".into()));
        assert_eq!(avatar_seed("   "), None);
    }

    #[test]
    fn js_rounding_goes_up_on_a_tie() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(fmt(-0.001), "0");
        assert_eq!(fmt(12.345), "12.35");
        assert_eq!(fmt(3.0), "3");
    }

    #[test]
    fn hsl_matches_the_browser() {
        assert_eq!(hsl(0.0, 100.0, 50.0), "#ff0000");
        assert_eq!(hsl(120.0, 100.0, 25.0), "#008000");
    }
}
