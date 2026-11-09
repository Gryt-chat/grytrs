//! `@gryt/theme`'s `createGrytTheme.ts`: the tokens Gryt ships, and the CSS
//! variables a theme turns into, scales and all.

use super::motion::{DURATIONS, SPRING_SAMPLES, SPRING_TIGHT_SAMPLES};
use super::oklch::{alpha_scale, hue_scale, hue_scale_light, neutral_scale, neutral_scale_light, Anchors};
use crate::card_colour::to_fixed;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

/// `grytTokens.color`, in Gryt's order.
pub const TOKENS: [(&str, &str); 20] = [
    ("bg", "#111318"),
    ("surface", "#1a1d24"),
    ("surfaceRaised", "#1e2028"),
    ("surfaceHover", "#334155"),
    ("border", "#2b303d"),
    ("text", "#e0e0e6"),
    ("muted", "#888888"),
    ("accent", "#968ff8"),
    ("accentLight", "#b4afff"),
    ("secondary", "#7dd3fc"),
    ("secondaryLight", "#bae6fd"),
    ("success", "#4ade80"),
    ("danger", "#f87171"),
    ("dangerLight", "#fca5a5"),
    ("warning", "#fbbf24"),
    ("onAccent", "#0c0a20"),
    ("onSecondary", "#02121a"),
    ("onDanger", "#1f0405"),
    ("unread", "#ed756e"),
    ("onUnread", "#2a0c0a"),
];

/// `grytTokens.radius`.
pub const RADIUS: [(&str, f64); 5] = [("sm", 8.0), ("md", 12.0), ("lg", 20.0), ("xl", 28.0), ("full", 999.0)];

/// `grytLightTokens`: the neutrals a light page names directly.
pub const LIGHT_TOKENS: [(&str, &str); 6] = [
    ("bg", "#f1f2f7"),
    ("surface", "#ffffff"),
    ("surfaceRaised", "#f7f8fb"),
    ("border", "#dadde6"),
    ("muted", "#5b5d65"),
    ("text", "#1f2129"),
];

/// Light's `accentLight`, which needs its own value to clear AA on a light page.
pub const LIGHT_ACCENT_LIGHT: &str = "#4e42ff";
pub const LIGHT_UNREAD: &str = "#d15c56";

pub fn token(key: &str) -> &'static str {
    TOKENS.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

pub fn light_token(key: &str) -> &'static str {
    LIGHT_TOKENS.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

/// `grytLightSurfaceHover`: step 4 of the light neutral scale.
pub fn light_surface_hover() -> String {
    neutral_scale_light(&anchors(&|k| light_token(k).to_string()))[3].clone()
}

fn anchors(get: &dyn Fn(&str) -> String) -> Anchors {
    Anchors { bg: get("bg"), surface: get("surface"), surface_raised: get("surfaceRaised"), border: get("border"), muted: get("muted"), text: get("text") }
}

/// `GrytMotion["curve"]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    Spring,
    Smooth,
    Linear,
    /// x1, y1, x2, y2.
    Bezier([f64; 4]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// Multiplier on every duration; 0 is no animation.
    pub scale: f64,
    pub curve: Curve,
}

/// `GrytThemeOptions`. `color` and `radius` override by Gryt's key names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeOptions {
    pub appearance: Appearance,
    pub color: Vec<(String, String)>,
    pub radius: Vec<(String, f64)>,
    /// Role and stack, `body`, `display` or `mono`.
    pub fonts: Vec<(String, String)>,
    pub motion: Option<Motion>,
}

/// A number as JavaScript's `String()` prints it.
pub fn js_number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() < 1e-6 || v.abs() >= 1e21 {
        let s = format!("{v:e}");
        return match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        };
    }
    format!("{v}")
}

fn linear_fn(samples: &[f64]) -> String {
    let parts: Vec<String> = samples.iter().map(|n| js_number(to_fixed(*n, 4).parse().unwrap_or(*n))).collect();
    format!("linear({})", parts.join(", "))
}

fn kebab(name: &str) -> String {
    name.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['-', c.to_ascii_lowercase()] } else { vec![c] }).collect()
}

/// `createGrytTheme`: every CSS variable a theme root carries.
pub fn create_gryt_theme(o: &ThemeOptions) -> BTreeMap<String, String> {
    let light = o.appearance == Appearance::Light;
    let mut color: BTreeMap<&str, String> = TOKENS.iter().map(|(k, v)| (*k, v.to_string())).collect();
    if light {
        for (k, v) in LIGHT_TOKENS {
            color.insert(k, v.into());
        }
        color.insert("surfaceHover", light_surface_hover());
        color.insert("accentLight", LIGHT_ACCENT_LIGHT.into());
        color.insert("unread", LIGHT_UNREAD.into());
    }
    for (k, v) in &o.color {
        if let Some((t, _)) = TOKENS.iter().find(|(t, _)| t == k) {
            color.insert(t, v.clone());
        }
    }
    let c = |k: &str| color.get(k).cloned().unwrap_or_else(|| "undefined".into());
    let mut radius: BTreeMap<&str, f64> = RADIUS.iter().copied().collect();
    for (k, v) in &o.radius {
        if let Some((r, _)) = RADIUS.iter().find(|(r, _)| r == k) {
            radius.insert(r, *v);
        }
    }

    let a = anchors(&c);
    let scales: Vec<(&str, Vec<String>)> = if light {
        vec![
            ("neutral", neutral_scale_light(&a)),
            ("accent", hue_scale_light(&c("accent"))),
            ("secondary", hue_scale_light(&c("secondary"))),
            ("success", hue_scale_light(&c("success"))),
            ("danger", hue_scale_light(&c("danger"))),
            ("warning", hue_scale_light(&c("warning"))),
        ]
    } else {
        vec![
            ("neutral", neutral_scale(&a)),
            ("accent", hue_scale(&c("accent"), &c("accentLight"))),
            ("secondary", hue_scale(&c("secondary"), &c("secondaryLight"))),
            ("success", hue_scale(&c("success"), &c("success"))),
            ("danger", hue_scale(&c("danger"), &c("dangerLight"))),
            ("warning", hue_scale(&c("warning"), &c("warning"))),
        ]
    };

    let mut vars = BTreeMap::new();
    let mut both = |name: String, value: String| {
        vars.insert(format!("--gryt-{name}"), value.clone());
        vars.insert(format!("--color-gryt-{name}"), value);
    };
    for (name, steps) in &scales {
        for (i, v) in steps.iter().enumerate() {
            both(format!("{name}-{}", i + 1), v.clone());
        }
    }
    for name in ["neutral", "accent"] {
        let steps = &scales.iter().find(|(n, _)| *n == name).expect("a scale").1;
        for (i, v) in alpha_scale(steps, &c("bg")).into_iter().enumerate() {
            both(format!("{name}-a{}", i + 1), v);
        }
    }

    if let Some(m) = o.motion {
        if m.scale != 1.0 {
            for (name, ms) in DURATIONS {
                vars.insert(format!("--gryt-dur-{}", kebab(name)), format!("{}ms", js_number((ms * m.scale + 0.5).floor())));
            }
        }
        let (spring, tight) = match m.curve {
            Curve::Bezier(b) => {
                let f = format!("cubic-bezier({})", b.map(js_number).join(", "));
                (f.clone(), f)
            }
            Curve::Smooth => (linear_fn(&SPRING_TIGHT_SAMPLES), linear_fn(&SPRING_TIGHT_SAMPLES)),
            Curve::Linear => ("linear".into(), "linear".into()),
            Curve::Spring => (linear_fn(&SPRING_SAMPLES), linear_fn(&SPRING_TIGHT_SAMPLES)),
        };
        vars.insert("--ease-spring".into(), spring);
        vars.insert("--ease-spring-tight".into(), tight);
    }

    for (role, stack) in &o.fonts {
        if !stack.trim().is_empty() {
            vars.insert(format!("--gryt-font-{role}"), stack.clone());
        }
    }

    let mut both = |name: &str, value: String| {
        vars.insert(format!("--gryt-{name}"), value.clone());
        vars.insert(format!("--color-gryt-{name}"), value);
    };
    for key in [
        "bg", "surface", "surfaceRaised", "surfaceHover", "border", "text", "muted", "accent", "accentLight", "secondary",
        "secondaryLight", "success", "danger", "dangerLight", "warning", "onAccent", "onSecondary", "onDanger", "unread", "onUnread",
    ] {
        both(&kebab(key), c(key));
    }
    let px = |v: f64| format!("{}px", js_number(v));
    for key in ["sm", "md", "lg", "xl", "full"] {
        vars.insert(format!("--gryt-radius-{key}"), px(radius[key]));
    }
    vars.insert("--gryt-radius-field".into(), px(radius["md"]));
    vars.insert("--gryt-radius-control".into(), px(radius["full"]));
    vars.insert("--gryt-radius-surface".into(), px(radius["lg"]));
    vars.insert("--gryt-radius-popup".into(), px(radius["lg"]));
    vars
}
