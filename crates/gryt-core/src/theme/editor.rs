use crate::trn;
use crate::trf;
use crate::lang::{Msg, msg, tr};
use super::create::{create_gryt_theme, Appearance};
use super::document::{theme_hues, theme_to_options, GrytTheme, Palette};
use super::oklch::{contrast, hex_to_oklch, oklch_to_hex, Oklch};
use std::collections::{BTreeMap, BTreeSet};

pub const HUE_LABELS: [(&str, Msg); 11] = [
    ("accent", msg("Accent")),
    ("accentLight", msg("Accent, light")),
    ("secondary", msg("Secondary")),
    ("secondaryLight", msg("Secondary, light")),
    ("success", msg("Success")),
    ("danger", msg("Danger")),
    ("dangerLight", msg("Danger, light")),
    ("warning", msg("Warning")),
    ("onAccent", msg("Text on accent")),
    ("onSecondary", msg("Text on secondary")),
    ("onDanger", msg("Text on danger")),
];

pub const NEUTRAL_LABELS: [(&str, Msg); 7] = [
    ("bg", msg("Page")),
    ("surface", msg("Surface")),
    ("surfaceRaised", msg("Raised surface")),
    ("surfaceHover", msg("Surface, hovered")),
    ("border", msg("Border")),
    ("muted", msg("Muted text")),
    ("text", msg("Text")),
];

pub const RADIUS_LABELS: [(&str, Msg, Msg); 5] = [
    ("sm", msg("Small"), msg("Chips, swatches, small insets")),
    ("md", msg("Medium"), msg("Menu rows, list items")),
    ("lg", msg("Large"), msg("Cards and panels")),
    ("xl", msg("Extra large"), msg("Dialogs, composers, bubbles")),
    ("full", msg("Full"), msg("Buttons, fields, avatars")),
];

pub const SCALE_FAMILIES: [&str; 6] = ["neutral", "accent", "secondary", "success", "danger", "warning"];

pub const EYEDROPPER: Msg = msg("Pick a colour from the screen");
pub const RADIUS_MAX: [(&str, f64); 5] = [("sm", 24.0), ("md", 32.0), ("lg", 48.0), ("xl", 64.0), ("full", 40.0)];
pub const PILL: f64 = 999.0;
pub const SURFACE_KEYS: [&str; 5] = ["bg", "surface", "surfaceRaised", "surfaceHover", "border"];
pub const TEXT_KEYS: [&str; 2] = ["text", "muted"];
pub const HUE_GROUPS: [(Msg, &[&str], &[&str]); 3] = [
    (msg("Accent"), &["accent", "accentLight", "onAccent"], &["accent"]),
    (msg("Secondary"), &["secondary", "secondaryLight", "onSecondary"], &["secondary"]),
    (msg("Status"), &["success", "danger", "dangerLight", "onDanger", "warning"], &["success", "danger", "warning"]),
];
pub const AUTO_LABEL_KEYS: [&str; 3] = ["onAccent", "onSecondary", "onDanger"];

pub const EDITOR_TITLE: Msg = msg("Theme editor");
pub const REVERT: Msg = msg("Revert");
pub const REVERT_TITLE: Msg = msg("Back to the theme this opened on");
pub const LINK: Msg = msg("Link");
pub const COPIED: Msg = msg("Copied");
pub const NOT_SAVED: Msg = msg("Not saved");
pub const SAVED: Msg = msg("Saved");
pub const SAVE_NEW: Msg = msg("Save as new theme");
pub const CUSTOM_NAME: Msg = msg("Custom theme");
pub const GENERATE: Msg = msg("Generate");
pub const UNTITLED: Msg = msg("Untitled theme");
pub const OWN_HUES: Msg = msg("Light has its own hues");
pub const AUTO_LABELS: Msg = msg("Pick label colours automatically");
pub const OPEN_EDITOR: Msg = msg("Open editor");
pub const SPEED: Msg = msg("Speed");
pub const SPEED_OFF: Msg = msg("Nothing animates. A real choice, not a broken one \u{2014} some people find movement unpleasant.");
pub const SPEED_ON: Msg = msg("One multiplier over every tier, so a drawer stays slower than a button.");
pub const CURVE: Msg = msg("Curve");
pub const GLASS: Msg = msg("Glass");
pub const BACKDROP_BLUR: Msg = msg("Backdrop blur");
pub const BACKDROP_DIM: Msg = msg("Backdrop dim");
pub const BACKDROP_NOTE: Msg = msg("What's behind a dialog. Linux doesn't draw the blur yet.");
pub const DIALOG_BLUR: Msg = msg("Dialog blur");
pub const DIALOG_OPACITY: Msg = msg("Dialog opacity");
pub const DIALOG_BEND: Msg = msg("Edge bend");
pub const DIALOG_EDGE: Msg = msg("Bend width");
pub const DIALOG_RIM: Msg = msg("Rim light");
pub const DIALOG_SPLIT: Msg = msg("Colour split");
pub const DIALOG_NOTE: Msg = msg("The dialog itself. Linux draws a plain blur so far.");
pub const LIQUID_GLASS: Msg = msg("Liquid glass");
pub const CURVES: [(&str, Msg); 4] = [
    ("spring", msg("Spring \u{2014} overshoots and settles")),
    ("smooth", msg("Smooth \u{2014} settles without passing")),
    ("linear", msg("Linear \u{2014} no easing at all")),
    ("custom", msg("Draw one\u{2026}")),
];
pub const CURVE_NOTE: Msg = msg("The faint line is the shipped spring, to compare against. Anything drawn above the box overshoots \u{2014} fine on a button, and it throws a drawer outside its own edge, because one curve now does both jobs.");
pub const MOTION_PREVIEW: Msg = msg("Preview");
pub const CUSTOM_START: [f64; 4] = [0.22, 1.0, 0.36, 1.0];

pub fn speed_value(scale: f64) -> String {
    if scale == 0.0 { tr("off").into() } else { format!("{scale:.2}\u{d7} \u{b7} {}", trf!("{ms}ms", ms = (500.0 * scale).round())) }
}

pub fn bezier_text(b: [f64; 4]) -> String {
    format!("cubic-bezier({})", b.iter().map(|v| crate::js::number_to_string(*v)).collect::<Vec<_>>().join(", "))
}

pub fn drag_handle(b: [f64; 4], handle: usize, x: f64, y: f64) -> [f64; 4] {
    let x = ((x * 1000.0).round() / 1000.0).clamp(0.0, 1.0);
    let y = (y * 1000.0).round() / 1000.0;
    if handle == 0 { [x, y, b[2], b[3]] } else { [b[0], b[1], x, y] }
}
pub const CONTRAST: Msg = msg("Contrast");
pub const FIX_TEXT: Msg = msg("Fix the text colours");
pub const LOAD_TITLE: Msg = msg("Load one back");
pub const LOAD_TEXT: Msg = msg("Paste a theme\u{2019}s JSON, or a link somebody sent you.");
pub const LOAD: Msg = msg("Load");
pub const SOMETHING_ELSE: Msg = msg("Something else\u{2026}");
pub const FAMILY: Msg = msg("Family name");
pub const FAMILY_PLACEHOLDER: Msg = msg("Bodoni Moda");
pub const SAMPLE: Msg = msg("The quick brown fox \u{2014} 0123456789");
pub const FETCH_BLOCKED: Msg = msg("This one is fetched from Google, which is off on this machine. It will fall back until you turn it on.");

pub fn contrast_count(checks: &[ContrastCheck]) -> (String, bool) {
    let failing = checks.iter().filter(|c| !c.advisory && c.level == Level::Fail).count();
    if failing > 0 { (trf!("{failing} of {total}", failing, total = checks.len()), true) } else { (trn!(checks.len(), "{count} check passes", "{count} checks pass"), false) }
}

pub fn shown_level(c: &ContrastCheck) -> Level {
    if c.advisory && c.level == Level::Fail { Level::Tight } else { c.level }
}

pub fn family_stack(role: &str, family: &str) -> Option<String> {
    let tail = if role == "mono" { "ui-monospace, Menlo, Consolas, monospace" } else { "ui-sans-serif, system-ui, sans-serif" };
    let next = format!("\"{}\", {tail}", crate::js::trim(family));
    (!crate::js::trim(family).is_empty() && super::document::is_font_stack(&next)).then_some(next)
}
pub const OPEN_EDITOR_TEXT: Msg = msg("The editor floats over Gryt and follows every change as you make it. Drag it out of the way to see what a colour does to the part underneath.");

pub fn editing_line(a: Appearance, split: bool) -> String {
    tr(match (a, split) {
        (Appearance::Light, true) => msg("Editing the light half. The neutrals below belong to it and so do the hues."),
        (Appearance::Dark, true) => msg("Editing the dark half. The neutrals below belong to it and so do the hues."),
        (Appearance::Light, false) => msg("Editing the light half. The neutrals below belong to it; the hues are shared, because step 9 is the same colour in both."),
        (Appearance::Dark, false) => msg("Editing the dark half. The neutrals below belong to it; the hues are shared, because step 9 is the same colour in both."),
    })
    .into()
}

pub fn radius_position(key: &str, value: f64) -> f64 {
    let max = RADIUS_MAX.iter().find(|(k, _)| *k == key).map_or(PILL, |(_, m)| *m);
    (if key == "full" && value >= PILL { max } else { value }).min(max)
}

pub fn radius_value(key: &str, position: f64) -> f64 {
    if key == "full" && position >= 40.0 { PILL } else { position }
}

pub fn warnings(checks: &[ContrastCheck]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for c in checks.iter().filter(|c| !c.advisory && c.level == Level::Fail) {
        for p in &c.paths {
            out.entry(p.clone()).or_insert_with(|| trf!("{check}: {ratio}, needs {min}", check = c.label, ratio = format!("{:.1}", c.ratio), min = crate::js::number_to_string(c.min)));
        }
    }
    out
}

fn half(a: Appearance) -> &'static str {
    if a == Appearance::Light { "light" } else { "dark" }
}

pub fn hue_slot(draft: &GrytTheme, a: Appearance) -> &'static str {
    if a == Appearance::Light && draft.light_hue.is_some() { "lightHue" } else { "hue" }
}

pub fn clone_draft(d: &GrytTheme) -> GrytTheme {
    GrytTheme { name: None, fonts: None, motion: None, ..d.clone() }
}

pub fn theme_style(draft: &GrytTheme, a: Appearance) -> BTreeMap<String, String> {
    create_gryt_theme(&theme_to_options(draft, a))
}

pub fn scale_from(vars: &BTreeMap<String, String>, family: &str) -> Vec<String> {
    (1..=12).map(|i| vars.get(&format!("--gryt-{family}-{i}")).cloned().unwrap_or_else(|| "undefined".into())).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Pass,
    Tight,
    Fail,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContrastCheck {
    pub id: String,
    pub label: String,
    pub foreground: String,
    pub background: String,
    pub ratio: f64,
    pub min: f64,
    pub level: Level,
    pub advisory: bool,
    pub paths: Vec<String>,
}

fn check(id: &str, label: &str, fg: &str, bg: &str, min: f64, paths: Vec<String>, advisory: bool) -> ContrastCheck {
    let ratio = contrast(fg, bg);
    let level = if ratio < min {
        Level::Fail
    } else if ratio < min * 1.1 {
        Level::Tight
    } else {
        Level::Pass
    };
    ContrastCheck { id: id.into(), label: label.into(), foreground: fg.into(), background: bg.into(), ratio, min, level, advisory, paths }
}

const HUES: [(&str, Msg); 5] = [("accent", msg("Accent")), ("secondary", msg("Secondary")), ("success", msg("Success")), ("danger", msg("Danger")), ("warning", msg("Warning"))];

pub fn contrast_checks(draft: &GrytTheme, theme: &BTreeMap<String, String>, a: Appearance) -> Vec<ContrastCheck> {
    let neutral = scale_from(theme, "neutral");
    let (page, surface, text, muted, border) = (&neutral[0], &neutral[1], &neutral[11], &neutral[10], &neutral[5]);
    let ap = half(a);
    let h = hue_slot(draft, a);
    let hues = theme_hues(draft, a);
    let p = |list: &[String]| list.to_vec();
    let mut checks = vec![
        check("text-page", tr("Text on the page"), text, page, 4.5, p(&[format!("{ap}.text"), format!("{ap}.bg")]), false),
        check("text-surface", tr("Text on a surface"), text, surface, 4.5, p(&[format!("{ap}.text"), format!("{ap}.surface")]), false),
        check("muted-page", tr("Muted text on the page"), muted, page, 4.5, p(&[format!("{ap}.muted"), format!("{ap}.bg")]), false),
        check("muted-surface", tr("Muted text on a surface"), muted, surface, 4.5, p(&[format!("{ap}.muted"), format!("{ap}.surface")]), false),
    ];
    for (family, label) in HUES {
        let steps = scale_from(theme, family);
        checks.push(check(
            &format!("{family}-text"),
            &trf!("{colour} text on the page", colour = tr(label)),
            &steps[10],
            page,
            4.5,
            vec![format!("{h}.{family}"), format!("{ap}.bg")],
            false,
        ));
    }
    for (family, on, label) in [
        ("accent", "onAccent", tr("Label on a filled button")),
        ("secondary", "onSecondary", tr("Label on a secondary button")),
        ("danger", "onDanger", tr("Label on a danger button")),
    ] {
        let fill = &scale_from(theme, family)[8];
        let fg = hues.get(on).map_or("undefined", String::as_str);
        checks.push(check(&format!("{on}-fill"), label, fg, fill, 4.5, vec![format!("{h}.{on}"), format!("{h}.{family}")], false));
    }
    checks.push(check("border-page", tr("Border against the page"), border, page, 1.15, vec![format!("{ap}.border"), format!("{ap}.bg")], true));
    checks
}

pub fn failing_paths(checks: &[ContrastCheck]) -> BTreeSet<String> {
    checks.iter().filter(|c| !c.advisory && c.level == Level::Fail).flat_map(|c| c.paths.iter().cloned()).collect()
}

pub fn count_failures(checks: &[ContrastCheck]) -> usize {
    checks.iter().filter(|c| !c.advisory && c.level == Level::Fail).count()
}

pub fn ensure_contrast(foreground: &str, background: &str, min: f64) -> String {
    if contrast(foreground, background) >= min {
        return foreground.into();
    }
    let k = hex_to_oklch(foreground);
    let up = k.l >= hex_to_oklch(background).l;
    let mut next = k.l;
    for _ in 0..120 {
        next = (next + if up { 0.008 } else { -0.008 }).max(0.0).min(1.0);
        let candidate = oklch_to_hex(Oklch { l: next, c: k.c, h: k.h });
        if contrast(&candidate, background) >= min {
            return candidate;
        }
        if next == 0.0 || next == 1.0 {
            break;
        }
    }
    if up { "#ffffff" } else { "#000000" }.into()
}

pub fn readable_on(fill: &str) -> String {
    let k = hex_to_oklch(fill);
    let ink = oklch_to_hex(Oklch { l: 0.17, c: (k.c * 0.3).min(0.05), h: k.h });
    let paper = oklch_to_hex(Oklch { l: 0.97, c: (k.c * 0.2).min(0.03), h: k.h });
    let better = if contrast(&ink, fill) >= contrast(&paper, fill) { ink } else { paper };
    ensure_contrast(&better, fill, 7.0)
}

fn get<'a>(p: &'a Palette, k: &str) -> &'a str {
    p.get(k).map_or("undefined", String::as_str)
}

pub fn with_auto_labels(hues: &Palette) -> Palette {
    let mut out = hues.clone();
    for (on, fill) in [("onAccent", "accent"), ("onSecondary", "secondary"), ("onDanger", "danger")] {
        out.insert(on.into(), readable_on(get(hues, fill)));
    }
    out
}

pub fn labels_are_auto(hues: &Palette) -> bool {
    let auto = with_auto_labels(hues);
    ["onAccent", "onSecondary", "onDanger"].iter().all(|k| auto.get(*k) == hues.get(*k))
}

pub fn repair_draft(draft: &GrytTheme) -> GrytTheme {
    let mut next = clone_draft(draft);
    for neutrals in [&mut next.dark, &mut next.light] {
        for (key, min) in [("text", 7.0), ("muted", 4.5)] {
            for ground in ["bg", "surface"] {
                let fixed = ensure_contrast(get(neutrals, key), get(neutrals, ground), min);
                neutrals.insert(key.into(), fixed);
            }
        }
    }
    for hues in [Some(&mut next.hue), next.light_hue.as_mut()].into_iter().flatten() {
        for (on, family) in [("onAccent", "accent"), ("onSecondary", "secondary"), ("onDanger", "danger")] {
            let fill = get(hues, family).to_string();
            if contrast(get(hues, on), &fill) < 7.0 {
                hues.insert(on.into(), readable_on(&fill));
            }
        }
    }
    next
}

pub fn needs_repair(draft: &GrytTheme) -> bool {
    [Appearance::Dark, Appearance::Light]
        .into_iter()
        .any(|a| contrast_checks(draft, &theme_style(draft, a), a).iter().any(|c| !c.advisory && c.level == Level::Fail))
}

const RADIUS_FAMILIES: [[f64; 5]; 5] = [
    [8.0, 12.0, 20.0, 28.0, 999.0],
    [6.0, 8.0, 14.0, 18.0, 999.0],
    [4.0, 6.0, 10.0, 14.0, 8.0],
    [2.0, 4.0, 6.0, 8.0, 4.0],
    [10.0, 16.0, 24.0, 32.0, 999.0],
];

fn lighten(hex: &str, by: f64) -> String {
    let k = hex_to_oklch(hex);
    oklch_to_hex(Oklch { l: (k.l + by).min(0.97), c: k.c * 0.85, h: k.h })
}

pub fn generate_draft(random: &mut dyn FnMut() -> f64) -> GrytTheme {
    let rand = |min: f64, max: f64, r: &mut dyn FnMut() -> f64| min + r() * (max - min);
    fn pick<T: Copy>(r: &mut dyn FnMut() -> f64, list: &[T]) -> T {
        list[(r() * list.len() as f64).floor() as usize]
    }
    let hue = rand(0.0, 360.0, random);
    let tint = pick(random, &[0.4, 0.8, 1.4, 2.2]);
    let side = pick(random, &[-1.0, 1.0]);
    let secondary_hue = hue + side * rand(110.0, 200.0, random);
    let grey = |l: f64, c: f64| oklch_to_hex(Oklch { l, c: c * tint, h: hue });

    let bg_l = rand(0.15, 0.21, random);
    let mut dark = Palette::new();
    dark.insert("bg".into(), grey(bg_l, 0.011));
    dark.insert("surface".into(), grey(bg_l + 0.045, 0.014));
    dark.insert("surfaceRaised".into(), grey(bg_l + 0.062, 0.016));
    dark.insert("surfaceHover".into(), grey(bg_l + 0.125, 0.022));
    dark.insert("border".into(), grey(bg_l + 0.125, 0.024));
    dark.insert("muted".into(), grey(rand(0.62, 0.665, random), 0.008));
    dark.insert("text".into(), grey(rand(0.9, 0.925, random), 0.008));

    let light_bg_l = rand(0.95, 0.968, random);
    let mut light = Palette::new();
    light.insert("bg".into(), grey(light_bg_l, 0.006));
    light.insert("surface".into(), grey(rand(0.995, 1.0, random), 0.001));
    light.insert("surfaceRaised".into(), grey(light_bg_l + 0.016, 0.004));
    light.insert("surfaceHover".into(), grey(light_bg_l - 0.035, 0.01));
    light.insert("border".into(), grey(rand(0.878, 0.9, random), 0.014));
    light.insert("muted".into(), grey(rand(0.46, 0.5, random), 0.014));
    light.insert("text".into(), grey(rand(0.23, 0.27, random), 0.014));

    let colour = |l: (f64, f64), c: (f64, f64), h: Option<(f64, f64)>, r: &mut dyn FnMut() -> f64| {
        let l = rand(l.0, l.1, r);
        let c = rand(c.0, c.1, r);
        let h = h.map_or(hue, |(a, b)| rand(a, b, r));
        oklch_to_hex(Oklch { l, c, h })
    };
    let accent = colour((0.67, 0.74), (0.13, 0.17), None, random);
    let secondary = {
        let l = rand(0.79, 0.85, random);
        let c = rand(0.09, 0.13, random);
        oklch_to_hex(Oklch { l, c, h: secondary_hue })
    };
    let danger = colour((0.67, 0.72), (0.15, 0.19), Some((18.0, 30.0)), random);
    let success = colour((0.8, 0.85), (0.15, 0.19), Some((140.0, 156.0)), random);
    let warning = colour((0.82, 0.86), (0.14, 0.17), Some((72.0, 90.0)), random);

    let mut hue_set = Palette::new();
    hue_set.insert("accentLight".into(), lighten(&accent, 0.085));
    hue_set.insert("secondaryLight".into(), lighten(&secondary, 0.07));
    hue_set.insert("dangerLight".into(), lighten(&danger, 0.08));
    hue_set.insert("success".into(), success);
    hue_set.insert("warning".into(), warning);
    hue_set.insert("onAccent".into(), readable_on(&accent));
    hue_set.insert("onSecondary".into(), readable_on(&secondary));
    hue_set.insert("onDanger".into(), readable_on(&danger));
    hue_set.insert("accent".into(), accent);
    hue_set.insert("secondary".into(), secondary);
    hue_set.insert("danger".into(), danger);

    let radius = pick(random, &RADIUS_FAMILIES);
    GrytTheme {
        name: None,
        hue: hue_set,
        light_hue: None,
        dark,
        light,
        radius: ["sm", "md", "lg", "xl", "full"].iter().zip(radius).map(|(k, v)| (k.to_string(), v)).collect(),
        fonts: None,
        motion: None,
        glass: BTreeMap::new(),
        look: None,
        sizes: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_and_the_pill() {
        assert_eq!(editing_line(Appearance::Dark, false), "Editing the dark half. The neutrals below belong to it; the hues are shared, because step 9 is the same colour in both.");
        assert_eq!(editing_line(Appearance::Light, true), "Editing the light half. The neutrals below belong to it and so do the hues.");
        assert_eq!(radius_position("full", 999.0), 40.0);
        assert_eq!(radius_position("lg", 80.0), 48.0);
        assert_eq!(radius_value("full", 40.0), 999.0);
        assert_eq!(radius_value("sm", 24.0), 24.0);
        assert_eq!(family_stack("mono", "Fira Code").as_deref(), Some("\"Fira Code\", ui-monospace, Menlo, Consolas, monospace"));
        assert_eq!(family_stack("body", "  "), None);
        assert_eq!(family_stack("body", "x; color: red"), None);
        assert_eq!(speed_value(0.0), "off");
        assert_eq!(speed_value(1.25), "1.25\u{d7} \u{b7} 625ms");
        assert_eq!(bezier_text([0.22, 1.0, 0.36, 1.0]), "cubic-bezier(0.22, 1, 0.36, 1)");
        assert_eq!(drag_handle([0.1, 0.2, 0.3, 0.4], 1, 1.4, -0.12345), [0.1, 0.2, 1.0, -0.123]);
    }
}
