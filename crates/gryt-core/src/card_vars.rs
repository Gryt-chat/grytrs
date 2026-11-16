//! `@gryt/ui`'s `memberCard/cardVars.ts`: the attributes and CSS variables a
//! card root carries, from its style and the owl's colour, with the
//! pattern's own layers from `card_pattern`.

use crate::card_pattern::{pattern_layers, Draw, Mark, Tile};
use crate::card_colour::{band_colours, blend, contrast, full_colours, hex_of, lum_of, ok_to_rgb, oklch, owl_gradient, to_fixed, Pick};
use crate::card_style::{CardStyle, Fade, Fill};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// `CardVarsOptions`.
#[derive(Debug, Clone, Copy)]
pub struct VarsOptions<'a> {
    pub appearance: Appearance,
    /// Seeds a scatter pattern when the style has no shuffle of its own.
    pub seed: u32,
    pub tile: Option<&'a Tile>,
    pub mark: Option<&'a Mark>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardVars {
    pub attrs: BTreeMap<String, String>,
    pub vars: BTreeMap<String, String>,
    /// Muted text on the card at its lowest. Only when the card is coloured whole.
    pub contrast: Option<f64>,
    /// The pattern's ink and strength as drawn, after the readability limit.
    pub pattern_ink: String,
    pub pattern_alpha: f64,
}

/// Small text needs this much on whatever a pattern leaves under it.
pub const PATTERN_TEXT_CONTRAST: f64 = 4.5;

fn hex_at(l: f64, c: f64, h: f64) -> String {
    hex_of(&ok_to_rgb(l, c, h))
}

/// `readablePatternAlpha`: the strongest a pattern can be before muted text
/// drops under 4.5:1 on any of `surfaces`.
pub fn readable_pattern_alpha(surfaces: &[&str], ink: &str, muted_hex: &str, wanted: f64) -> f64 {
    let muted_y = lum_of(muted_hex);
    let fits = |a: f64| surfaces.iter().all(|s| contrast(lum_of(&blend(s, ink, a)), muted_y) >= PATTERN_TEXT_CONTRAST);
    let mut a = wanted;
    while a > 0.0 && !fits(a) {
        a = (a - 0.005).max(0.0);
    }
    a
}

fn fade_attr(fade: Fade) -> &'static str {
    match fade {
        Fade::Banner => "full",
        Fade::None => "none",
        Fade::Bottom => "bottom",
    }
}

fn map(pairs: &[(&str, String)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// `draw`: the pattern's layers, under whatever the colouring sets after them.
fn drawn(style: &CardStyle, opts: &VarsOptions, ink: &str, alpha: f64, own: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let d = Draw {
        ink: ink.into(),
        alpha,
        scale: style.p_scale as f64 / 100.0,
        rotate: style.p_rotate as f64,
        fade: style.p_fade,
        seed: style.p_seed.map_or(opts.seed, |s| s as u32),
        stroke: Some(style.p_stroke.unwrap_or(100) as f64 / 100.0),
        tile: opts.tile,
        mark: opts.mark,
    };
    let layers = pattern_layers(&style.pattern, &d, "var(--owl)", "var(--m-accent)", "var(--gryt-surface)");
    let mut vars = BTreeMap::new();
    if let Some(image) = layers.image {
        vars.insert("--pat-img".to_string(), image);
    }
    if let Some(base) = layers.base {
        vars.insert("--base".to_string(), base);
    }
    vars.extend(own);
    vars
}

/// `cardVars`.
pub fn card_vars(style: &CardStyle, owl_hex: &str, opts: &VarsOptions) -> CardVars {
    let mut out = colour_vars(style, owl_hex, opts);
    if style.p_layer_front {
        out.attrs.insert("data-player".into(), "front".into());
    }
    if let Some(edge) = style.edge {
        out.vars.insert("--gmc-edge".into(), format!("{edge}px"));
    }
    out
}

fn colour_vars(style: &CardStyle, owl_hex: &str, opts: &VarsOptions) -> CardVars {
    let col = match (style.fill, &style.c1) {
        (Fill::Owl, _) | (_, None) => None,
        (fill, Some(c1)) => Some(Pick {
            gradient: fill == Fill::Gradient,
            c1: c1.clone(),
            c2: style.c2.clone().unwrap_or_else(|| c1.clone()),
            angle: style.angle,
        }),
    };
    let wanted = |own: f64| style.p_opacity.map_or(own, |o| o as f64 / 100.0);

    if !style.colours_banner {
        let used = col.unwrap_or_else(|| owl_gradient(owl_hex));
        let f = full_colours(&used);
        let own_ink = if f.dark { hex_at(0.2, 0.02, f.hue as f64) } else { hex_at(0.99, 0.005, f.hue as f64) };
        let ink = style.p_ink.clone().unwrap_or(own_ink);
        // `PATTERN_ALPHA`, by ink and by whether the colour covers the card.
        let own_alpha = match (f.dark, style.cover_card) {
            (true, true) => 0.09,
            (true, false) => 0.2,
            (false, true) => 0.1,
            (false, false) => 0.22,
        };
        let alpha = readable_pattern_alpha(&[&f.ends[0], &f.ends[1], &f.mid], &ink, &f.muted_hex, wanted(own_alpha));
        let tint = |pct: u8| format!("color-mix(in oklch, {} {pct}%, transparent)", f.ink);
        return CardVars {
            attrs: map(&[
                ("data-fc", "1".into()),
                ("data-cover", if style.cover_card { "card" } else { "banner" }.into()),
                ("data-fade", fade_attr(style.fade).into()),
                ("data-contrast", to_fixed(f.worst, 1)),
            ]),
            vars: drawn(style, opts, &ink, alpha, map(&[
                ("colorScheme", if f.dark { "light" } else { "dark" }.into()),
                ("--fc-bg", f.bg.clone()),
                ("--fc-mid", f.mid.clone()),
                ("--gryt-text", f.ink.clone()),
                ("--gryt-muted", f.muted.clone()),
                ("--gryt-surface", f.mid.clone()),
                ("--gryt-bg", f.mid.clone()),
                ("--gryt-surface-raised", tint(9)),
                ("--gryt-surface-hover", tint(17)),
                ("--gryt-border", tint(22)),
                ("--gryt-accent", f.ink.clone()),
                ("--gryt-on-accent", f.mid.clone()),
                ("--gryt-danger", f.ink.clone()),
                ("--m-accent", f.ink.clone()),
                ("--m-ink", f.mid.clone()),
                ("--m-hue", f.hue.to_string()),
                ("--owl", used.c1.clone()),
                ("--base", f.raw.clone()),
                ("--band", "transparent".into()),
            ])),
            contrast: Some(f.worst),
            pattern_ink: ink,
            pattern_alpha: alpha,
        };
    }

    if let Some(col) = col {
        let k = band_colours(&col);
        let (k1, k2) = (oklch(&col.c1), oklch(&col.c2));
        let raw_dark = (k1.l + k2.l) / 2.0 >= 0.6;
        let ink = style.p_ink.clone().unwrap_or_else(|| if raw_dark { hex_at(0.2, 0.02, k1.h) } else { hex_at(0.98, 0.01, k1.h) });
        let alpha = wanted(if raw_dark { 0.28 } else { 0.3 });
        return CardVars {
            attrs: map(&[("data-cc", "1".into()), ("data-fade", fade_attr(style.fade).into())]),
            vars: drawn(style, opts, &ink, alpha, map(&[
                ("--m-hue", k.hue.to_string()),
                ("--owl", col.c1.clone()),
                ("--base", k.base),
                ("--band", k.band),
                ("--band-bg", k.band_bg),
                ("--band-ink", k.ink),
                ("--band-btn-ink", k.btn_ink),
            ])),
            contrast: None,
            pattern_ink: ink,
            pattern_alpha: alpha,
        };
    }

    // The owl's own colour at the theme's lightness, which is what --m-accent is.
    let hue = oklch(owl_hex).h;
    let dark = opts.appearance == Appearance::Dark;
    let ink = style.p_ink.clone().unwrap_or_else(|| hex_at(if dark { 0.76 } else { 0.52 }, if dark { 0.13 } else { 0.14 }, hue));
    let alpha = wanted(0.7);
    CardVars {
        attrs: BTreeMap::new(),
        vars: drawn(style, opts, &ink, alpha, map(&[("--m-hue", ((hue + 0.5).floor() as i64).to_string()), ("--owl", owl_hex.to_string())])),
        contrast: None,
        pattern_ink: ink,
        pattern_alpha: alpha,
    }
}
