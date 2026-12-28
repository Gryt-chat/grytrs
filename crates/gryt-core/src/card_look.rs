use crate::card_colour::{blend, hex_of, ok_to_rgb, oklch};
use crate::card_pattern::svg_from_url;
use crate::card_style::{pattern_id, CardStyle};
use crate::card_vars::{card_vars, Appearance, VarsOptions};
use serde::Serialize;

// The member card as a phone draws it, from the CSS card_vars writes. A port of mobile src/card/cardLook.ts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FillPaint {
    pub from: String,
    pub to: String,
    pub angle: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Band {
    pub colour: String,
    pub ink: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Button {
    pub bg: String,
    pub fg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardLook {
    pub full: bool,
    pub card: Option<FillPaint>,
    pub text: Option<String>,
    pub muted: Option<String>,
    pub banner: FillPaint,
    #[serde(skip)]
    pub pattern: Option<String>,
    pub pattern_on_card: bool,
    pub pattern_in_front: bool,
    pub fade: String,
    pub band: Option<Band>,
    pub accent: String,
    pub pip: Option<String>,
    pub button: Button,
}

fn top_level(args: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0usize, Vec::new());
    for (i, c) in args.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(args[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(args[start..].trim());
    out
}

fn strip_stop(s: &str) -> &str {
    match s.rsplit_once(char::is_whitespace) {
        Some((head, pct)) if pct.ends_with('%') && pct[..pct.len() - 1].parse::<f64>().is_ok() => head.trim_end(),
        _ => s,
    }
}

fn hex7(s: &str) -> &str {
    s.get(..7).unwrap_or(s)
}

pub fn rn_colour(css: &str) -> String {
    let css = css.trim();
    if let Some(inner) = css.strip_prefix("color-mix(in oklab,").or_else(|| css.strip_prefix("color-mix(in oklch,")).and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<String> = top_level(inner).into_iter().map(|p| rn_colour(strip_stop(p))).collect();
        if let [a, b, ..] = parts.as_slice() {
            return blend(hex7(a), hex7(b), 0.5);
        }
    }
    let Some(inner) = css.strip_prefix("oklch(").and_then(|r| r.strip_suffix(')')) else { return css.to_string() };
    let (lch, alpha) = match inner.split_once('/') {
        Some((lch, a)) => (lch, Some(a.trim())),
        None => (inner, None),
    };
    let v: Vec<&str> = lch.split_whitespace().collect();
    let parsed = match v.as_slice() {
        [l, c, h] => l.strip_suffix('%').and_then(|l| Some((l.parse::<f64>().ok()?, c.parse::<f64>().ok()?, h.parse::<f64>().ok()?))),
        _ => None,
    };
    let Some((l, c, h)) = parsed else { return css.to_string() };
    let hex = hex_of(&ok_to_rgb(l / 100.0, c, h));
    match alpha.and_then(|a| a.parse::<f64>().ok()) {
        Some(a) => format!("{hex}{:02x}", (a * 255.0).round() as u8),
        None if alpha.is_some() => css.to_string(),
        None => hex,
    }
}

pub fn parse_gradient(css: Option<&str>) -> Option<FillPaint> {
    let css = css?.trim();
    let Some(inner) = css.strip_prefix("linear-gradient(").and_then(|r| r.strip_suffix(')')) else {
        let c = rn_colour(css);
        return Some(FillPaint { from: c.clone(), to: c, angle: 180.0 });
    };
    let mut parts = top_level(inner);
    let mut angle = 180.0;
    if let Some(deg) = parts.first().and_then(|p| p.strip_suffix("deg")).and_then(|d| d.parse::<f64>().ok()) {
        angle = deg;
        parts.remove(0);
    }
    Some(FillPaint { from: rn_colour(strip_stop(parts.first()?)), to: rn_colour(strip_stop(parts.last()?)), angle })
}

fn solid(hex: &str) -> FillPaint {
    FillPaint { from: hex.into(), to: hex.into(), angle: 180.0 }
}

fn accent_at(h: f64, dark: bool) -> String {
    hex_of(&ok_to_rgb(if dark { 0.76 } else { 0.52 }, if dark { 0.13 } else { 0.14 }, h))
}

pub fn card_look(style: &CardStyle, owl_hex: &str, opts: &VarsOptions, surface: &str) -> CardLook {
    let v = card_vars(style, owl_hex, opts);
    let attr = |k: &str| v.attrs.get(k).map(String::as_str);
    let var = |k: &str| v.vars.get(k).map(String::as_str);
    let colour = |k: &str| rn_colour(var(k).unwrap_or_default());
    let fade = match attr("data-fade") {
        Some(f @ ("full" | "none")) => f,
        _ => "bottom",
    }
    .to_string();
    let pattern = var("--pat-img").and_then(svg_from_url);
    let pattern_in_front = attr("data-player") == Some("front");
    let banner = || parse_gradient(var("--base")).unwrap_or_else(|| solid(owl_hex));
    let dark = opts.appearance == Appearance::Dark;

    if attr("data-fc").is_some() {
        let text = colour("--gryt-text");
        return CardLook {
            full: true,
            card: parse_gradient(var("--fc-bg")),
            text: Some(text.clone()),
            muted: Some(colour("--gryt-muted")),
            banner: banner(),
            pattern,
            pattern_on_card: attr("data-cover") == Some("card"),
            pattern_in_front,
            fade,
            band: None,
            accent: text.clone(),
            pip: Some(text.clone()),
            button: Button { bg: text, fg: colour("--gryt-on-accent") },
        };
    }

    if attr("data-cc").is_some() {
        return CardLook {
            full: false,
            card: None,
            text: None,
            muted: None,
            banner: banner(),
            pattern,
            pattern_on_card: false,
            pattern_in_front,
            fade,
            band: Some(Band { colour: colour("--band"), ink: Some(colour("--band-ink")) }),
            accent: accent_at(var("--m-hue").and_then(|h| h.parse().ok()).unwrap_or(0.0), dark),
            pip: None,
            button: Button { bg: colour("--band-ink"), fg: colour("--band-btn-ink") },
        };
    }

    let hue = oklch(owl_hex).h;
    let accent = accent_at(hue, dark);
    let banner = match pattern_id(&serde_json::json!(style.pattern)).as_str() {
        "gradient" => FillPaint { from: owl_hex.into(), to: blend(surface, &accent, 0.6), angle: 135.0 },
        "dusk" => FillPaint { from: owl_hex.into(), to: surface.into(), angle: 180.0 },
        _ => solid(owl_hex),
    };
    CardLook {
        full: false,
        card: None,
        text: None,
        muted: None,
        banner,
        pattern,
        pattern_on_card: false,
        pattern_in_front,
        fade,
        band: Some(Band { colour: blend(surface, &accent, 0.16), ink: None }),
        accent: accent.clone(),
        pip: Some(accent.clone()),
        button: Button { bg: accent, fg: hex_of(&ok_to_rgb(if dark { 0.18 } else { 0.99 }, 0.03, hue)) },
    }
}

fn n(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}

fn base_gradient(fill: &FillPaint) -> String {
    let rad = fill.angle.to_radians();
    let (dx, dy) = (rad.sin() / 2.0, -rad.cos() / 2.0);
    format!(
        "<linearGradient id='gmcBase' x1='{}' y1='{}' x2='{}' y2='{}'><stop offset='0' stop-color='{}'/><stop offset='1' stop-color='{}'/></linearGradient>",
        n(0.5 - dx), n(0.5 - dy), n(0.5 + dx), n(0.5 + dy), fill.from, fill.to
    )
}

// A fill with a pattern over it and nothing else.
pub fn fill_xml(fill: &FillPaint, pattern: Option<&str>, width: f64, height: f64) -> String {
    let (w, h) = (n(width), n(height));
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'><defs>{}</defs><rect width='{w}' height='{h}' fill='url(#gmcBase)'/>{}</svg>",
        base_gradient(fill), pattern.unwrap_or_default()
    )
}

// The banner as one SVG: fill, pattern, and on a card coloured whole a masked fade into the card.
pub fn banner_xml(look: &CardLook, width: f64, height: f64, with_pattern: bool) -> String {
    let base = base_gradient(&look.banner);
    let stops = if look.fade == "full" {
        "<stop offset='0' stop-color='#fff' stop-opacity='0.9'/><stop offset='0.55' stop-color='#fff' stop-opacity='0.45'/><stop offset='1' stop-color='#fff' stop-opacity='0'/>"
    } else {
        "<stop offset='0.45' stop-color='#fff' stop-opacity='1'/><stop offset='1' stop-color='#fff' stop-opacity='0'/>"
    };
    let (w, h) = (n(width), n(height));
    let masked = look.full && look.fade != "none";
    let mask = if masked {
        format!("<linearGradient id='gmcFadeG' x1='0' y1='0' x2='0' y2='1'>{stops}</linearGradient><mask id='gmcFadeM'><rect width='{w}' height='{h}' fill='url(#gmcFadeG)'/></mask>")
    } else {
        String::new()
    };
    let pattern = match (&look.pattern, with_pattern) {
        (Some(p), true) => match p.find('>') {
            Some(end) if p.starts_with("<svg") => format!("<svg x='0' y='0' width='{w}' height='{h}'>{}", &p[end + 1..]),
            _ => p.clone(),
        },
        _ => String::new(),
    };
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'><defs>{base}{mask}</defs><g{}><rect width='{w}' height='{h}' fill='url(#gmcBase)'/>{pattern}</g></svg>",
        if masked { " mask='url(#gmcFadeM)'" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_style::normalize;
    use serde_json::json;

    fn opts() -> VarsOptions<'static> {
        VarsOptions { appearance: Appearance::Dark, seed: 7, tile: None, mark: None }
    }

    fn style(v: serde_json::Value) -> CardStyle {
        normalize(&v)
    }

    #[test]
    fn oklch_becomes_hex_with_alpha_when_there_is_one() {
        assert_eq!(rn_colour("oklch(100% 0 0)"), "#ffffff");
        assert_eq!(rn_colour("oklch(0% 0 0 / 0.5)"), "#00000080");
        assert_eq!(rn_colour("#abcdef"), "#abcdef");
    }

    #[test]
    fn reads_both_gradient_shapes() {
        let f = |a: &str, b: &str, angle: f64| Some(FillPaint { from: a.into(), to: b.into(), angle });
        assert_eq!(parse_gradient(Some("linear-gradient(160deg, #111111, #222222)")), f("#111111", "#222222", 160.0));
        assert_eq!(parse_gradient(Some("linear-gradient(#333333, #333333)")), f("#333333", "#333333", 180.0));
        assert_eq!(parse_gradient(Some("linear-gradient(90deg, oklch(100% 0 0), oklch(0% 0 0))")), f("#ffffff", "#000000", 90.0));
        assert_eq!(parse_gradient(Some("linear-gradient(180deg, #111111 0%, #222222 100%)")), f("#111111", "#222222", 180.0));
    }

    #[test]
    fn a_card_nobody_styled_is_coloured_whole_in_the_owls_colours() {
        let look = card_look(&style(json!({})), "#7c5cff", &opts(), "#1c1b22");
        assert!(look.full);
        assert_eq!(look.banner.from, "#7c5cff");
        assert_eq!(look.card.map(|c| c.angle), Some(160.0));
    }

    #[test]
    fn banner_colours_put_the_owls_hue_on_the_band() {
        let look = card_look(&style(json!({ "colours": "banner" })), "#7c5cff", &opts(), "#1c1b22");
        assert!(!look.full);
        assert_eq!(look.banner, solid("#7c5cff"));
        let band = look.band.expect("a band").colour;
        assert!(band.len() == 7 && band.starts_with('#'), "{band}");
    }

    #[test]
    fn a_card_coloured_whole_has_its_own_ink_and_the_dots_as_svg() {
        let look = card_look(&style(json!({ "colours": "card", "fill": "solid", "c1": "#2a6f4f", "pattern": "dots" })), "#7c5cff", &opts(), "#1c1b22");
        assert!(look.full);
        assert!(look.card.expect("a fill").from.starts_with('#'));
        assert_eq!(look.text.as_deref().map(str::len), Some(7));
        assert!(look.pattern.expect("a pattern").contains("<pattern"));
    }

    #[test]
    fn the_banner_svg_fades_only_a_card_coloured_whole() {
        let whole = card_look(&style(json!({})), "#7c5cff", &opts(), "#1c1b22");
        let svg = banner_xml(&whole, 320.0, 96.0, true);
        assert!(svg.starts_with("<svg xmlns='http://www.w3.org/2000/svg' width='320' height='96' viewBox='0 0 320 96'>"));
        assert!(svg.contains("mask='url(#gmcFadeM)'"));
        let banner = card_look(&style(json!({ "colours": "banner" })), "#7c5cff", &opts(), "#1c1b22");
        assert!(!banner_xml(&banner, 320.0, 96.0, true).contains("gmcFadeM"));
    }
}
