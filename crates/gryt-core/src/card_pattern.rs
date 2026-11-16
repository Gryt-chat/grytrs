//! `@gryt/ui`'s `memberCard/patternSvg.ts` and `scatter.ts`: a card pattern
//! as one SVG laid over the banner or the card. The tiles are
//! pattern.monster's (MIT, `data/LICENSE-pattern-monster.txt`), read from
//! `data/card_tiles.json`, which is Gryt's own `tiles.generated.ts`.

use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Tile {
    pub id: String,
    /// "fill", "stroke" or "round".
    pub mode: String,
    pub width: f64,
    pub height: f64,
    /// How wide one repeat is drawn on a card, in CSS pixels, before the member scales it.
    pub tile: f64,
    pub stroke: f64,
    /// Path elements, back to front.
    pub layers: Vec<String>,
}

pub fn tiles() -> &'static [Tile] {
    static TILES: OnceLock<Vec<Tile>> = OnceLock::new();
    TILES.get_or_init(|| serde_json::from_str(include_str!("../data/card_tiles.json")).expect("the tile data"))
}

pub fn tile(id: &str) -> Option<&'static Tile> {
    tiles().iter().find(|t| t.id == id)
}

/// A mark to strew: its SVG body, the box it's drawn in, and whether it's
/// one colour already.
#[derive(Debug, Clone)]
pub struct Mark {
    pub view_box: String,
    pub body: String,
    pub clip: Option<String>,
    pub mono: bool,
    /// False keeps an emoji or custom image in its own colours.
    pub tint: bool,
}

#[derive(Debug, Clone)]
pub struct Draw<'a> {
    /// `#rrggbb`.
    pub ink: String,
    pub alpha: f64,
    pub scale: f64,
    pub rotate: f64,
    pub fade: &'a str,
    pub seed: u32,
    /// Line weight, 1 is the pattern's own.
    pub stroke: Option<f64>,
    pub tile: Option<&'a Tile>,
    pub mark: Option<&'a Mark>,
}

/// CSS background layers: `base` replaces the plain fill, `image` goes over it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layers {
    pub base: Option<String>,
    pub image: Option<String>,
}

/// `n`: rounded to thousandths and printed the way JavaScript prints a number.
fn n(v: f64) -> String {
    let r = (v * 1000.0 + 0.5).floor() / 1000.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

/// `svgUrl`: `encodeURIComponent`, then quotes and brackets too.
pub fn svg_url(svg: &str) -> String {
    let mut out = String::from("url(\"data:image/svg+xml,");
    for b in svg.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out.push_str("\")");
    out
}

/// The SVG back out of `svg_url`'s `url(...)`.
pub fn svg_from_url(url: &str) -> Option<String> {
    let encoded = url.strip_prefix("url(\"data:image/svg+xml,")?.strip_suffix("\")")?;
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The banner's pattern as one picture `w` by `h` CSS pixels, drawn at `scale` device pixels
/// each. A pattern's SVG has no size, so a CSS background stretches it over the whole box, and
/// it's nested at 100% here to do the same. `fade` is a card coloured whole's `data-fade`,
/// whose `--fade` mask goes in as an SVG mask.
pub fn banner_svg(svg: &str, w: f64, h: f64, scale: f64, fade: Option<&str>) -> String {
    let stops = fade_stops(fade);
    let open = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}' viewBox='0 0 {} {}'>", n(w * scale), n(h * scale), n(w), n(h));
    if stops.is_empty() {
        return format!("{open}{svg}</svg>");
    }
    let stops: String = stops.iter().map(|(at, a)| format!("<stop offset='{}' stop-color='white' stop-opacity='{}'/>", n(*at), n(*a))).collect();
    format!(
        "{open}<defs><linearGradient id='gryt-fade' x1='0' y1='0' x2='0' y2='1'>{stops}</linearGradient>\
         <mask id='gryt-fade-mask'><rect width='100%' height='100%' fill='url(#gryt-fade)'/></mask></defs>\
         <g mask='url(#gryt-fade-mask)'>{svg}</g></svg>"
    )
}

fn fade_defs(fade: &str) -> String {
    if fade == "none" {
        return String::new();
    }
    let stops = "<stop offset='0' stop-color='white'/><stop offset='1' stop-color='black'/>";
    let gradient = if fade == "radial" {
        format!("<radialGradient id='fg' cx='0.5' cy='0.5' r='0.6'>{stops}</radialGradient>")
    } else {
        // From where it's solid to the edge it disappears into.
        let [x1, y1, x2, y2] = match fade {
            "top" => [0, 1, 0, 0],
            "bottom" => [0, 0, 0, 1],
            "left" => [1, 0, 0, 0],
            _ => [0, 0, 1, 0],
        };
        format!("<linearGradient id='fg' x1='{x1}' y1='{y1}' x2='{x2}' y2='{y2}'>{stops}</linearGradient>")
    };
    format!("{gradient}<mask id='fm'><rect width='100%' height='100%' fill='url(#fg)'/></mask>")
}

fn wrap(defs: &str, content: &str, fade: &str) -> String {
    let mask = if fade == "none" { "" } else { " mask='url(#fm)'" };
    format!("<svg xmlns='http://www.w3.org/2000/svg'><defs>{defs}{}</defs><g{mask}>{content}</g></svg>", fade_defs(fade))
}

fn fill_all(id: &str) -> String {
    format!("<rect width='100%' height='100%' fill='url(#{id})'/>")
}

fn classic(id: &str, d: &Draw) -> Option<String> {
    let paint = format!("fill='{}' fill-opacity='{}'", d.ink, n(d.alpha));
    match id {
        "dots" => {
            let defs = format!(
                "<pattern id='p' patternUnits='userSpaceOnUse' width='11' height='11' patternTransform='rotate({}) scale({})'><circle cx='5.5' cy='5.5' r='1.7' {paint}/></pattern>",
                n(d.rotate),
                n(d.scale)
            );
            Some(wrap(&defs, &fill_all("p"), d.fade))
        }
        "weave" => {
            let band = |pid: &str, turn: f64| {
                format!(
                    "<pattern id='{pid}' patternUnits='userSpaceOnUse' width='12' height='12' patternTransform='rotate({}) scale({})'><rect width='2' height='12' {paint}/></pattern>",
                    n(turn + d.rotate),
                    n(d.scale)
                )
            };
            Some(wrap(&(band("a", 45.0) + &band("b", -45.0)), &(fill_all("a") + &fill_all("b")), d.fade))
        }
        "contours" => {
            let step = 10.5 * d.scale;
            let rings: String = (0..70).map(|i| format!("<circle cx='78%' cy='130%' r='{}'/>", n(9.75 * d.scale + i as f64 * step))).collect();
            let content = format!(
                "<g fill='none' stroke='{}' stroke-opacity='{}' stroke-width='{}'>{rings}</g>",
                d.ink,
                n(d.alpha),
                n(1.5 * d.scale * d.stroke.unwrap_or(1.0))
            );
            Some(wrap("", &content, d.fade))
        }
        _ => None,
    }
}

fn tile_svg(t: &Tile, d: &Draw) -> String {
    let scale = (t.tile / t.width) * d.scale;
    let body: String = t
        .layers
        .iter()
        .enumerate()
        .map(|(i, path)| {
            // A second layer is the figure's shadow upstream, so it's drawn quieter.
            let a = n(d.alpha * if i == 0 { 1.0 } else { 0.6 });
            let paint = if t.mode == "fill" {
                format!("fill='{}' fill-opacity='{a}' stroke='none'", d.ink)
            } else {
                let round = if t.mode == "round" { " stroke-linejoin='round' stroke-linecap='round'" } else { "" };
                format!("fill='none' stroke='{}' stroke-opacity='{a}' stroke-width='{}'{round}", d.ink, n(t.stroke * d.stroke.unwrap_or(1.0)))
            };
            // `path.replace(/\/>\s*$/, " paint/>")`.
            let trimmed = path.trim_end();
            match trimmed.strip_suffix("/>") {
                Some(head) => format!("{head} {paint}/>"),
                None => path.clone(),
            }
        })
        .collect();
    let defs = format!(
        "<pattern id='p' patternUnits='userSpaceOnUse' width='{}' height='{}' patternTransform='rotate({}) scale({})'>{body}</pattern>",
        n(t.width),
        n(t.height),
        n(d.rotate),
        n(scale)
    );
    wrap(&defs, &fill_all("p"), d.fade)
}

/// The area strewn, in CSS pixels. A card is 320 wide and rarely this tall.
pub const SCATTER_AREA: (f64, f64) = (360.0, 760.0);
/// How big a scattered mark is drawn at 100%, in CSS pixels.
pub const MARK_SIZE: f64 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScatterMark {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub turn: f64,
}

/// mulberry32, the same on every engine.
pub fn random(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}

/// `seedFromId`: FNV-1a over the UTF-16 units, cut to 16 bits.
pub fn seed_from_id(id: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for unit in id.encode_utf16() {
        h ^= unit as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h & 0xffff
}

/// `scatter`: dart throwing, so marks are spread with none overlapping, the
/// same every time for the same seed.
pub fn scatter(seed: u32, size: f64, rotate: f64) -> Vec<ScatterMark> {
    let mut next = random(seed);
    let mut marks: Vec<ScatterMark> = Vec::new();
    for _ in 0..900 {
        let s = size * (0.75 + next() * 0.5);
        let x = next() * SCATTER_AREA.0;
        let y = next() * SCATTER_AREA.1;
        let turn = rotate + (next() - 0.5) * 50.0;
        let clear = marks.iter().all(|m| ((m.x - x).powi(2) + (m.y - y).powi(2)).sqrt() > (m.size + s) * 0.62 + size * 0.35);
        if clear {
            marks.push(ScatterMark { x, y, size: s, turn });
        }
    }
    marks
}

fn channels(hex: &str) -> [f64; 3] {
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    [at(1), at(3), at(5)]
}

fn strew(mark: &Mark, d: &Draw) -> String {
    let [r, g, b] = channels(&d.ink);
    // Every pixel takes the ink; light parts come through strongest, so eyes and beak still read.
    let tone = if mark.mono || !mark.tint {
        String::new()
    } else {
        format!(
            "<filter id='t' color-interpolation-filters='sRGB'><feColorMatrix type='matrix' values='0 0 0 0 {} 0 0 0 0 {} 0 0 0 0 {} 0.45 0.9 0.15 0.3 -0.2'/></filter>",
            n(r),
            n(g),
            n(b)
        )
    };
    let clip = mark.clip.as_ref().map(|c| format!("<clipPath id='c'>{c}</clipPath>")).unwrap_or_default();
    let symbol = format!(
        "<symbol id='m' viewBox='{}'><g{}>{}</g></symbol>",
        mark.view_box,
        if mark.clip.is_some() { " clip-path='url(#c)'" } else { "" },
        mark.body
    );
    let uses: String = scatter(d.seed, MARK_SIZE * d.scale, d.rotate)
        .iter()
        .map(|m| {
            format!(
                "<use href='#m' width='{s}' height='{s}' transform='translate({} {}) rotate({} {h} {h})'/>",
                n(m.x - m.size / 2.0),
                n(m.y - m.size / 2.0),
                n(m.turn),
                s = n(m.size),
                h = n(m.size / 2.0)
            )
        })
        .collect();
    let paint = if mark.mono { format!(" fill='{}'", d.ink) } else if !mark.tint { String::new() } else { " filter='url(#t)'".into() };
    wrap(&format!("{tone}{clip}{symbol}"), &format!("<g opacity='{}'{paint}>{uses}</g>", n(d.alpha)), d.fade)
}

/// `--fade` on a card coloured whole: where each stop sits and how much shows there.
fn fade_stops(fade: Option<&str>) -> &'static [(f64, f64)] {
    match fade {
        None | Some("none") => &[],
        Some("full") => &[(0.0, 0.9), (0.55, 0.45), (1.0, 0.0)],
        Some(_) => &[(0.45, 1.0), (1.0, 0.0)],
    }
}

/// How much of the banner shows `y` of the way down, for a picture that takes the mask in its pixels.
pub fn fade_alpha(fade: Option<&str>, y: f64) -> f64 {
    let stops = fade_stops(fade);
    let Some(first) = stops.first() else { return 1.0 };
    if y <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        if y <= w[1].0 {
            return w[0].1 + (w[1].1 - w[0].1) * (y - w[0].0) / (w[1].0 - w[0].0);
        }
    }
    stops.last().map_or(1.0, |s| s.1)
}

/// `patternLayers`, with CSS variables standing in for the card's colours.
pub fn pattern_layers(id: &str, d: &Draw, owl: &str, accent: &str, surface: &str) -> Layers {
    let id = crate::card_style::pattern_id(&serde_json::json!(id));
    match id.as_str() {
        "gradient" => Layers { base: Some(format!("linear-gradient(135deg, {owl} 10%, color-mix(in oklch, {accent} 60%, {surface}))")), image: None },
        "dusk" => Layers {
            base: Some(format!("linear-gradient(180deg, {owl} 0%, color-mix(in oklch, {owl} 45%, {surface}) 72%, {surface} 100%)")),
            image: None,
        },
        "dots" | "weave" | "contours" => Layers { base: None, image: classic(&id, d).map(|s| svg_url(&s)) },
        "gryt-faces" | "my-owl" | "icon" | "emoji" => Layers { base: None, image: d.mark.map(|m| svg_url(&strew(m, d))) },
        "none" => Layers::default(),
        tile_id => Layers { base: None, image: d.tile.filter(|t| t.id == tile_id).map(|t| svg_url(&tile_svg(t, d))) },
    }
}

#[cfg(test)]
mod sized_tests {
    use super::*;

    #[test]
    fn the_fade_reads_as_numbers_too() {
        assert_eq!(fade_alpha(None, 0.9), 1.0);
        assert_eq!(fade_alpha(Some("none"), 0.9), 1.0);
        assert_eq!(fade_alpha(Some("bottom"), 0.3), 1.0);
        assert!((fade_alpha(Some("bottom"), 0.725) - 0.5).abs() < 1e-9);
        assert_eq!(fade_alpha(Some("bottom"), 1.0), 0.0);
        assert_eq!(fade_alpha(Some("full"), 0.0), 0.9);
        assert!((fade_alpha(Some("full"), 0.275) - 0.675).abs() < 1e-9);
    }

    #[test]
    fn a_pattern_comes_back_out_of_its_url_and_takes_a_size() {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg'><rect width='100%' fill='#ff00aa' opacity='0.5'/></svg>";
        assert_eq!(svg_from_url(&svg_url(svg)).as_deref(), Some(svg));
        assert_eq!(svg_from_url("linear-gradient(red, blue)"), None);
        let plain = banner_svg(svg, 318.0, 164.0, 2.0, None);
        assert!(plain.starts_with("<svg xmlns='http://www.w3.org/2000/svg' width='636' height='328' viewBox='0 0 318 164'><svg xmlns"));
        assert_eq!(plain, banner_svg(svg, 318.0, 164.0, 2.0, Some("none")));
        let bottom = banner_svg(svg, 318.0, 164.0, 2.0, Some("bottom"));
        assert!(bottom.contains("<stop offset='0.45' stop-color='white' stop-opacity='1'/><stop offset='1' stop-color='white' stop-opacity='0'/>"));
        assert!(bottom.contains(&format!("<g mask='url(#gryt-fade-mask)'>{svg}</g>")));
        assert!(banner_svg(svg, 318.0, 164.0, 1.0, Some("full")).contains("offset='0.55' stop-color='white' stop-opacity='0.45'"));
    }
}
