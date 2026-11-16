//! `@gryt/ui`'s `memberCard/builtinStyles.ts`: the ready-made card styles,
//! the swatch beside a style's name, and Surprise me.

use crate::card_patterns_data::TILES;
use crate::card_style::{CardStyle, Fade, Fill, BUILTIN_PATTERNS, DEFAULT_ANGLE, PATTERN_FADES};

pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    pub style: CardStyle,
}

fn colours(fill: Fill, c1: &str, c2: &str, angle: i64, pattern: &str) -> CardStyle {
    CardStyle { fill, c1: Some(c1.into()), c2: Some(c2.into()), angle, pattern: pattern.into(), ..Default::default() }
}

/// `BUILTIN_CARD_STYLES`, in the order the settings page lists them.
pub fn builtins() -> Vec<Builtin> {
    vec![
        Builtin { id: "owl", name: "Owl", style: CardStyle::default() },
        Builtin { id: "harbour", name: "Harbour", style: colours(Fill::Gradient, "#1d4e89", "#3fb6a8", 135, "contours") },
        Builtin { id: "signal", name: "Signal", style: CardStyle { cover_card: true, ..colours(Fill::Solid, "#ffd400", "#ffd400", DEFAULT_ANGLE, "dots") } },
        Builtin { id: "night-shift", name: "Night shift", style: CardStyle { fade: Fade::Banner, ..colours(Fill::Gradient, "#0b0b12", "#5b2a86", 160, "weave") } },
        Builtin { id: "ember", name: "Ember", style: colours(Fill::Gradient, "#ff7a1a", "#7a1020", 120, "gradient") },
    ]
}

/// What `styleSwatch` draws: one colour, a gradient, or the app's accent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Swatch {
    Solid(String),
    Gradient { angle: i64, c1: String, c2: String },
    Accent,
}

pub fn style_swatch(style: &CardStyle) -> Swatch {
    match (style.fill, &style.c1, &style.c2) {
        (Fill::Solid, Some(c1), _) => Swatch::Solid(c1.clone()),
        (Fill::Gradient, Some(c1), Some(c2)) => Swatch::Gradient { angle: style.angle, c1: c1.clone(), c2: c2.clone() },
        _ => Swatch::Accent,
    }
}

impl Swatch {
    /// As the CSS `styleSwatch` returns, for the tests.
    pub fn css(&self) -> String {
        match self {
            Swatch::Solid(c) => c.clone(),
            Swatch::Gradient { angle, c1, c2 } => format!("linear-gradient({angle}deg,{c1},{c2})"),
            Swatch::Accent => "var(--gryt-accent)".into(),
        }
    }
}

/// A colour from a hue, saturation and lightness, as `#rrggbb`.
fn hsl(h: f64, sat: f64, light: f64) -> String {
    let a = sat * light.min(1.0 - light);
    let f = |n: f64| {
        let k = (n + h / 30.0) % 12.0;
        let c = light - a * (k - 3.0).min(9.0 - k).min(1.0).max(-1.0);
        format!("{:02x}", (c * 255.0 + 0.5).floor() as i64)
    };
    format!("#{}{}{}", f(0.0), f(8.0), f(4.0))
}

/// Icons the `icon` pattern can land on; all are in Phosphor.
const RANDOM_ICONS: [&str; 15] = [
    "star", "heart", "moon", "lightning", "leaf", "fire", "music-note", "game-controller", "paw-print", "planet", "skull", "ghost", "flower", "crown", "sparkle",
];

/// `randomCardStyle`, for Surprise me: every field rolled, colours kept in a
/// range that reads. `random` is drawn in the order the original draws it,
/// so the same numbers give the same card.
pub fn random_card_style(random: &mut dyn FnMut() -> f64) -> CardStyle {
    let patterns: Vec<&str> = BUILTIN_PATTERNS[1..].iter().copied().chain(TILES.iter().map(|t| t.0)).collect();
    fn pick<T: Clone>(random: &mut dyn FnMut() -> f64, list: &[T]) -> T {
        list[(random() * list.len() as f64).floor() as usize].clone()
    }
    fn int(random: &mut dyn FnMut() -> f64, min: i64, max: i64) -> i64 {
        min + (random() * (max - min + 1) as f64).floor() as i64
    }
    let hue = (random() * 360.0).floor();
    let fill = pick(random, &[Fill::Owl, Fill::Solid, Fill::Solid, Fill::Gradient, Fill::Gradient, Fill::Gradient]);
    // The owl with no pattern is the default card, which is no surprise. Drawn
    // before the angle: it's a const there, ahead of the style object.
    let pattern = if fill == Fill::Owl || random() < 0.85 { pick(random, &patterns).to_string() } else { "none".into() };
    let angle = if fill == Fill::Gradient { (random() * 360.0).floor() as i64 } else { DEFAULT_ANGLE };
    let colours_banner = random() >= 0.7;
    let cover_card = random() < 0.5;
    let fade = pick(random, &[Fade::Bottom, Fade::Bottom, Fade::Banner, Fade::Banner, Fade::None]);
    let p_scale = int(random, 70, 200);
    // The array is built before `pick` runs, so its last entry draws first.
    let any = int(random, 0, 359);
    let p_rotate = pick(random, &[0, 0, 15, 30, 45, 90, any]);
    let p_fade = if random() < 0.5 { "none" } else { pick(random, &PATTERN_FADES) };
    let p_seed = Some(int(random, 0, 65535));
    let mut style = CardStyle { fill, angle, pattern, colours_banner, cover_card, fade, p_scale, p_rotate, p_fade, p_seed, ..Default::default() };
    if fill != Fill::Owl {
        let sat = 0.55 + random() * 0.35;
        style.c1 = Some(hsl(hue, sat, 0.35 + random() * 0.3));
    }
    if fill == Fill::Gradient {
        let h2 = (hue + 30.0 + random() * 120.0) % 360.0;
        let sat = 0.5 + random() * 0.4;
        style.c2 = Some(hsl(h2, sat, 0.25 + random() * 0.35));
    }
    if random() < 0.4 {
        style.p_opacity = Some(int(random, 8, 40));
    }
    if random() < 0.25 {
        let h = (random() * 360.0).floor();
        let sat = 0.5 + random() * 0.4;
        style.p_ink = Some(hsl(h, sat, 0.4 + random() * 0.4));
    }
    if style.pattern == "icon" {
        style.p_icon = Some(pick(random, &RANDOM_ICONS).to_string());
    }
    if random() < 0.3 {
        style.p_stroke = Some(pick(random, &[60, 150, 200, 250]));
    }
    if random() < 0.3 {
        style.edge = Some(pick(random, &[0, 2, 3, 4]));
    }
    if random() < 0.3 {
        style.p_layer_front = true;
    }
    style
}
