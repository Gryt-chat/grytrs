#![allow(dead_code)]

use gryt_core::lang::tr;

pub const NEUTRAL_1: u32 = 0x111318;
pub const NEUTRAL_2: u32 = 0x1a1d24;
pub const NEUTRAL_3: u32 = 0x1e2028;
pub const NEUTRAL_4: u32 = 0x22262f;
pub const NEUTRAL_5: u32 = 0x262b36;
pub const NEUTRAL_6: u32 = 0x2b303d;

pub const NEUTRAL_A3: u32 = 0xcdcfff12;
pub const NEUTRAL_A4: u32 = 0xbcd2ff1a;
pub const NEUTRAL_A5: u32 = 0xb3ccff21;
pub const NEUTRAL_A7: u32 = 0xbcd0ff37;
pub const NEUTRAL_7: u32 = 0x363c4a;
pub const NEUTRAL_8: u32 = 0x484e5d;
pub const NEUTRAL_9: u32 = 0x646975;
pub const NEUTRAL_10: u32 = 0x74777f;
pub const NEUTRAL_11: u32 = 0x888888;
pub const NEUTRAL_12: u32 = 0xe0e0e6;

pub const ACCENT_1: u32 = 0x14141b;
pub const ACCENT_2: u32 = 0x1e1e2b;
pub const ACCENT_3: u32 = 0x242439;
pub const ACCENT_4: u32 = 0x2b2a47;
pub const ACCENT_5: u32 = 0x323054;
pub const ACCENT_6: u32 = 0x3c3a64;
pub const ACCENT_7: u32 = 0x4b487c;
pub const ACCENT_8: u32 = 0x6360a0;
pub const ACCENT_9: u32 = 0x968ff8;
pub const ACCENT_10: u32 = 0xb4afff;
pub const ACCENT_11: u32 = 0xc3c1ff;
pub const ACCENT_A3: u32 = 0x968aff24;
pub const ACCENT_12: u32 = 0xe3e4ff;

pub const SECONDARY_1: u32 = 0x0e161a;
pub const SECONDARY_2: u32 = 0x122229;
pub const SECONDARY_3: u32 = 0x0f2a36;
pub const SECONDARY_4: u32 = 0x0b3243;
pub const SECONDARY_5: u32 = 0x063b4f;
pub const SECONDARY_6: u32 = 0x04465e;
pub const SECONDARY_7: u32 = 0x055775;
pub const SECONDARY_8: u32 = 0x0f7397;
pub const SECONDARY_9: u32 = 0x7dd3fc;
pub const SECONDARY_10: u32 = 0xbae6fd;
pub const SECONDARY_11: u32 = 0x9afaff;
pub const SECONDARY_12: u32 = 0xd4ffff;

pub const SUCCESS_1: u32 = 0x101712;
pub const SUCCESS_2: u32 = 0x162319;
pub const SUCCESS_3: u32 = 0x172c1d;
pub const SUCCESS_4: u32 = 0x183520;
pub const SUCCESS_5: u32 = 0x193e25;
pub const SUCCESS_6: u32 = 0x1e4a2c;
pub const SUCCESS_7: u32 = 0x275d38;
pub const SUCCESS_8: u32 = 0x36794b;
pub const SUCCESS_9: u32 = 0x4ade80;
pub const SUCCESS_10: u32 = 0x4ade81;
pub const SUCCESS_11: u32 = 0x93e0a7;
pub const SUCCESS_12: u32 = 0xcef3d6;

pub const DANGER_1: u32 = 0x1b1212;
pub const DANGER_2: u32 = 0x2b1a1a;
pub const DANGER_3: u32 = 0x381e1d;
pub const DANGER_4: u32 = 0x442322;
pub const DANGER_5: u32 = 0x512727;
pub const DANGER_6: u32 = 0x602f2e;
pub const DANGER_7: u32 = 0x773b3a;
pub const DANGER_8: u32 = 0x9a504e;
pub const DANGER_9: u32 = 0xf87171;
pub const DANGER_10: u32 = 0xfca5a5;
pub const DANGER_11: u32 = 0xffb0ac;
pub const DANGER_12: u32 = 0xffdad7;

pub const WARNING_1: u32 = 0x18140e;
pub const WARNING_2: u32 = 0x251e11;
pub const WARNING_3: u32 = 0x30250e;
pub const WARNING_4: u32 = 0x3a2b0a;
pub const WARNING_5: u32 = 0x443207;
pub const WARNING_6: u32 = 0x513c06;
pub const WARNING_7: u32 = 0x654b09;
pub const WARNING_8: u32 = 0x846313;
pub const WARNING_9: u32 = 0xfbbf24;
pub const WARNING_10: u32 = 0xfbbf25;
pub const WARNING_11: u32 = 0xf8d17f;
pub const WARNING_12: u32 = 0xfce8c1;

pub const BG: u32 = NEUTRAL_1;
pub const SURFACE: u32 = NEUTRAL_2;
pub const SURFACE_RAISED: u32 = NEUTRAL_3;
// One off neutral-7: the table is keyed by hex, and light mode gives surface-hover its own value.
pub const SURFACE_HOVER: u32 = 0x363c4b;
pub const BORDER: u32 = NEUTRAL_6;
pub const MUTED: u32 = NEUTRAL_11;
pub const TEXT: u32 = NEUTRAL_12;

pub const ACCENT: u32 = ACCENT_9;
pub const ACCENT_LIGHT: u32 = 0xb4affe;
pub const SECONDARY: u32 = SECONDARY_9;
pub const SUCCESS: u32 = SUCCESS_9;
pub const DANGER: u32 = DANGER_9;
pub const WARNING: u32 = WARNING_9;

pub const ON_ACCENT: u32 = 0x0c0a20;
pub const ON_SECONDARY: u32 = 0x02121a;
pub const ON_DANGER: u32 = 0x1f0405;

pub const UNREAD: u32 = 0xed756e;
pub const ON_UNREAD: u32 = 0x2a0c0a;

pub fn radius_sm() -> f32 {
    radius("sm", 8.0)
}
pub fn radius_md() -> f32 {
    radius("md", 12.0)
}
pub fn radius_lg() -> f32 {
    radius("lg", 20.0)
}
pub fn radius_xl() -> f32 {
    radius("xl", 28.0)
}
pub fn radius_control() -> f32 {
    radius("control", 999.0)
}
pub fn radius_field() -> f32 {
    radius("field", 12.0)
}
pub fn radius_surface() -> f32 {
    radius("surface", 20.0)
}
// GPUI clips to a square, so a strip or picture at a rounded edge needs this radius of its own.
pub fn inner(radius: f32) -> gpui::Pixels {
    gpui::px((radius - 1.0).max(0.0))
}
pub fn radius_popup() -> f32 {
    radius("popup", 20.0)
}
pub fn radius_full() -> f32 {
    radius("full", 999.0)
}

pub const fn space(steps: f32) -> f32 {
    steps * 4.0
}

pub const DUR_SPRING_MS: u64 = 500;
pub fn backdrop_blur() -> f32 {
    glass("backdrop-blur", gryt_core::theme::document::DEFAULT_BACKDROP.blur as f32)
}
pub fn backdrop_opacity() -> f32 {
    glass("backdrop-opacity", gryt_core::theme::document::DEFAULT_BACKDROP.opacity as f32)
}

const EASE_SPRING: [f32; 27] = [
    0.0, 0.1217, 0.3812, 0.6579, 0.883, 1.0304, 1.1034, 1.12, 1.1025, 1.0705, 1.0376, 1.0115, 0.9949, 0.987, 0.9857, 0.9881, 0.992,
    0.9959, 0.9989, 1.0008, 1.0016, 1.0017, 1.0014, 1.0009, 1.0004, 1.0001, 1.0,
];

pub fn once(d: std::time::Duration) -> std::time::Duration {
    if gryt_core::spring::reduced() { std::time::Duration::from_millis(1) } else { d }
}

pub fn ease_spring(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) * (EASE_SPRING.len() - 1) as f32;
    let i = (x as usize).min(EASE_SPRING.len() - 2);
    EASE_SPRING[i] + (EASE_SPRING[i + 1] - EASE_SPRING[i]) * (x - i as f32)
}

pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let at = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

pub fn motion_ease_in_out(t: f32) -> f32 {
    cubic_bezier(0.42, 0.0, 0.58, 1.0, t.clamp(0.0, 1.0))
}

pub const ROW_FADE_MS: u64 = 200;

pub const MESSAGE_FADE_MS: u64 = 160;

pub fn message_fade_ease(t: f32) -> f32 {
    cubic_bezier(0.2, 0.8, 0.2, 1.0, t.clamp(0.0, 1.0))
}

pub fn spring(stiffness: f32, damping: f32, secs: f32) -> (f32, bool) {
    if gryt_core::spring::reduced() {
        return (1.0, true);
    }
    let w0 = stiffness.sqrt();
    let zeta = damping / (2.0 * w0);
    let decay = zeta * w0;
    if zeta >= 1.0 {
        let x = 1.0 - (-w0 * secs).exp() * (1.0 + w0 * secs);
        return (x, (1.0 - x).abs() < 1e-3);
    }
    let wd = w0 * (1.0 - zeta * zeta).sqrt();
    let envelope = (-decay * secs).exp();
    let x = 1.0 - envelope * ((wd * secs).cos() + decay / wd * (wd * secs).sin());
    (x, envelope * (1.0 + decay / wd) < 1e-3)
}

pub const TEXT_LIFT_EM: f32 = if cfg!(target_os = "macos") { 0.045 } else { 0.075 };

pub const EMOJI_LIFT_EM: f32 = 0.143;

pub const TEXT_XS: f32 = 12.0;
pub const TEXT_SM: f32 = 14.0;
pub const TEXT_BASE: f32 = 16.0;
pub const TEXT_LG: f32 = 18.0;
pub const TEXT_XL: f32 = 20.0;
pub const TEXT_2XS: f32 = 10.0;

pub const AVATAR_SM: f32 = 32.0;
pub const AVATAR_MD: f32 = 40.0;
pub const AVATAR_LG: f32 = 48.0;

pub const ICON_XS: f32 = 32.0;
pub const ICON_SM: f32 = 36.0;
pub const ICON_MD: f32 = 40.0;
pub const ICON_LG: f32 = 48.0;

static FACES: std::sync::RwLock<(Option<&'static str>, Option<&'static str>)> = std::sync::RwLock::new((None, None));
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_faces(body: Option<String>, mono: Option<String>) {
    let leak = |f: Option<String>| f.map(|f| &*Box::leak(f.into_boxed_str()));
    *FACES.write().expect("theme faces") = (leak(body), leak(mono));
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn body_themed() -> bool {
    FACES.read().expect("theme faces").0.is_some()
}

fn body_or(bundled: &'static str) -> &'static str {
    FACES.read().expect("theme faces").0.unwrap_or(bundled)
}

fn mono_or(bundled: &'static str) -> &'static str {
    FACES.read().expect("theme faces").1.unwrap_or(bundled)
}

pub fn font_body() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-Regular")
}
pub fn font_body_medium() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-Medium")
}
pub fn font_body_semibold() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-SemiBold")
}
pub fn font_body_bold() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-Bold")
}
pub fn font_body_extrabold() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-ExtraBold")
}
pub fn font_body_italic() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-Italic")
}
pub fn font_body_bold_italic() -> &'static str {
    body_or("AtkinsonHyperlegibleNext-BoldItalic")
}
pub fn font_mono() -> &'static str {
    mono_or("AtkinsonHyperlegibleMono-Regular")
}
pub fn font_ui_mono() -> &'static str {
    if cfg!(target_os = "macos") {
        ".SF NS Mono"
    } else if cfg!(windows) {
        tr("Consolas")
    } else {
        font_mono()
    }
}
pub fn font_mono_semibold() -> &'static str {
    mono_or("AtkinsonHyperlegibleMono-SemiBold")
}

pub fn face(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (true, true) => font_body_bold_italic(),
        (true, false) => font_body_bold(),
        (false, true) => font_body_italic(),
        (false, false) => font_body(),
    }
}

pub fn font() -> gpui::Font {
    gpui::Font {
        family: font_body().into(),
        features: gpui::FontFeatures::default(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            tr("Segoe UI Emoji").into(),
            tr("Apple Color Emoji").into(),
            tr("Noto Color Emoji").into(),
            tr("Segoe UI Symbol").into(),
        ])),
        weight: gpui::FontWeight::NORMAL,
        style: gpui::FontStyle::Normal,
    }
}

pub fn mix(a: u32, b: u32, share: f32) -> u32 {
    let (a, b) = (mapped(a), mapped(b));
    let at = |c: u32, shift: u32| ((c >> shift) & 0xff) as f32;
    let one = |shift: u32| {
        (at(a, shift) * share + at(b, shift) * (1.0 - share)).round().clamp(0.0, 255.0) as u32
    };
    (one(16) << 16) | (one(8) << 8) | one(0)
}

pub fn tile_colour(seed: &str) -> u32 {
    const HUES: [u32; 6] = [ACCENT, SECONDARY, SUCCESS, WARNING, DANGER, UNREAD];
    let sum = seed.bytes().fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    HUES[(sum as usize) % HUES.len()]
}

pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

pub fn presence_colour(status: &str) -> u32 {
    match status {
        "in_voice" => ACCENT_9,
        "online" => SUCCESS_9,
        "afk" => WARNING_9,
        _ => NEUTRAL_9,
    }
}

pub fn presence_label(status: &str) -> &str {
    match status {
        "in_voice" => tr("In Voice"),
        "online" => tr("Online"),
        "afk" => "AFK",
        "offline" => tr("Offline"),
        other => other,
    }
}

pub fn presence_priority(status: &str) -> u8 {
    match status {
        "in_voice" => 0,
        "online" => 1,
        "afk" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn selected_text_keeps_wcag_aa_contrast() {
        let bg = super::selection();
        let hex = format!("#{:02x}{:02x}{:02x}", (bg.r * 255.0).round() as u8, (bg.g * 255.0).round() as u8, (bg.b * 255.0).round() as u8);
        assert!(gryt_core::theme::oklch::contrast(&hex, &super::hex(super::TEXT)) >= 4.5);
    }

    use super::*;
    use gryt_core::theme::create::{create_gryt_theme, Appearance};
    use gryt_core::theme::document::{gryt_theme, theme_to_options};

    fn table_for(a: Appearance) -> Table {
        build(&create_gryt_theme(&theme_to_options(gryt_theme(), a)))
    }

    #[test]
    fn every_file_paints_tokens_through_the_theme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut bad = Vec::new();
        for entry in std::fs::read_dir(dir).expect("src") {
            let path = entry.expect("entry").path();
            if path.ends_with("theme.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            let gpui_imports = src.split("use gpui::{").skip(1).filter_map(|rest| rest.split_once("};").map(|(names, _)| names));
            if gpui_imports.flat_map(|names| names.split(',')).any(|n| matches!(n.trim(), "rgb" | "rgba")) || src.contains("gpui::rgb(t::") || src.contains("gpui::rgba(t::") {
                bad.push(path.file_name().expect("name").to_string_lossy().into_owned());
            }
        }
        assert!(bad.is_empty(), "gpui's rgb skips the theme; use crate::theme::rgb in {bad:?}");
    }

    #[test]
    fn gryt_dark_maps_every_token_to_itself() {
        let t = table_for(Appearance::Dark);
        for (key, name) in TOKENS {
            let want = match *key { SUCCESS_10 => 0x4ade80, WARNING_10 => 0xfbbf24, ACCENT_LIGHT => 0xb4afff, SURFACE_HOVER => 0x363c4a, k => k };
            assert_eq!(t.rgb[key], want, "{name}");
        }
        for (key, name) in ALPHA_TOKENS {
            assert_eq!(t.alpha[key], *key, "{name}");
        }
    }

    #[test]
    fn gryt_s_own_radii_are_the_shipped_ones() {
        let t = table_for(Appearance::Dark);
        let shipped = [("sm", 8.0), ("md", 12.0), ("lg", 20.0), ("xl", 28.0), ("control", 999.0), ("field", 12.0), ("surface", 20.0), ("popup", 20.0), ("full", 999.0)];
        for (key, px) in shipped {
            assert_eq!(t.radius.get(key), Some(&px), "{key}");
        }
    }

    #[test]
    fn tokens_that_share_a_key_agree_in_light_too() {
        let vars = create_gryt_theme(&theme_to_options(gryt_theme(), Appearance::Light));
        for (i, (a, an)) in TOKENS.iter().enumerate() {
            for (b, bn) in &TOKENS[i + 1..] {
                if a == b {
                    assert_eq!(vars[&format!("--gryt-{an}")], vars[&format!("--gryt-{bn}")], "{an} and {bn}");
                }
            }
        }
        assert_eq!(table_for(Appearance::Light).rgb[&TEXT], 0x1f2129);
    }

    #[test]
    fn a_mix_at_either_end_is_the_colour_itself() {
        assert_eq!(mix(0xff0000, 0x0000ff, 1.0), 0xff0000);
        assert_eq!(mix(0xff0000, 0x0000ff, 0.0), 0x0000ff);
    }

    #[test]
    fn a_mix_moves_every_channel_by_the_share() {
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(mix(0x102030, 0x302010, 0.5), 0x202020);
    }
}

const TOKENS: &[(u32, &str)] = &[
    (NEUTRAL_1, "neutral-1"),
    (NEUTRAL_2, "neutral-2"),
    (NEUTRAL_3, "neutral-3"),
    (NEUTRAL_4, "neutral-4"),
    (NEUTRAL_5, "neutral-5"),
    (NEUTRAL_6, "neutral-6"),
    (NEUTRAL_7, "neutral-7"),
    (NEUTRAL_8, "neutral-8"),
    (NEUTRAL_9, "neutral-9"),
    (NEUTRAL_10, "neutral-10"),
    (NEUTRAL_11, "neutral-11"),
    (NEUTRAL_12, "neutral-12"),
    (ACCENT_1, "accent-1"),
    (ACCENT_2, "accent-2"),
    (ACCENT_3, "accent-3"),
    (ACCENT_4, "accent-4"),
    (ACCENT_5, "accent-5"),
    (ACCENT_6, "accent-6"),
    (ACCENT_7, "accent-7"),
    (ACCENT_8, "accent-8"),
    (ACCENT_9, "accent-9"),
    (ACCENT_10, "accent-10"),
    (ACCENT_11, "accent-11"),
    (ACCENT_12, "accent-12"),
    (SECONDARY_1, "secondary-1"),
    (SECONDARY_2, "secondary-2"),
    (SECONDARY_3, "secondary-3"),
    (SECONDARY_4, "secondary-4"),
    (SECONDARY_5, "secondary-5"),
    (SECONDARY_6, "secondary-6"),
    (SECONDARY_7, "secondary-7"),
    (SECONDARY_8, "secondary-8"),
    (SECONDARY_9, "secondary-9"),
    (SECONDARY_10, "secondary-10"),
    (SECONDARY_11, "secondary-11"),
    (SECONDARY_12, "secondary-12"),
    (SUCCESS_1, "success-1"),
    (SUCCESS_2, "success-2"),
    (SUCCESS_3, "success-3"),
    (SUCCESS_4, "success-4"),
    (SUCCESS_5, "success-5"),
    (SUCCESS_6, "success-6"),
    (SUCCESS_7, "success-7"),
    (SUCCESS_8, "success-8"),
    (SUCCESS_9, "success-9"),
    (SUCCESS_10, "success-10"),
    (SUCCESS_11, "success-11"),
    (SUCCESS_12, "success-12"),
    (DANGER_1, "danger-1"),
    (DANGER_2, "danger-2"),
    (DANGER_3, "danger-3"),
    (DANGER_4, "danger-4"),
    (DANGER_5, "danger-5"),
    (DANGER_6, "danger-6"),
    (DANGER_7, "danger-7"),
    (DANGER_8, "danger-8"),
    (DANGER_9, "danger-9"),
    (DANGER_10, "danger-10"),
    (DANGER_11, "danger-11"),
    (DANGER_12, "danger-12"),
    (WARNING_1, "warning-1"),
    (WARNING_2, "warning-2"),
    (WARNING_3, "warning-3"),
    (WARNING_4, "warning-4"),
    (WARNING_5, "warning-5"),
    (WARNING_6, "warning-6"),
    (WARNING_7, "warning-7"),
    (WARNING_8, "warning-8"),
    (WARNING_9, "warning-9"),
    (WARNING_10, "warning-10"),
    (WARNING_11, "warning-11"),
    (WARNING_12, "warning-12"),
    (BG, "bg"),
    (SURFACE, "surface"),
    (SURFACE_RAISED, "surface-raised"),
    (SURFACE_HOVER, "surface-hover"),
    (BORDER, "border"),
    (MUTED, "muted"),
    (TEXT, "text"),
    (ACCENT, "accent"),
    (ACCENT_LIGHT, "accent-light"),
    (SECONDARY, "secondary"),
    (SUCCESS, "success"),
    (DANGER, "danger"),
    (WARNING, "warning"),
    (ON_ACCENT, "on-accent"),
    (ON_SECONDARY, "on-secondary"),
    (ON_DANGER, "on-danger"),
    (UNREAD, "unread"),
    (ON_UNREAD, "on-unread"),
];
const ALPHA_TOKENS: &[(u32, &str)] = &[
    (0xf860ff03, "accent-a1"),
    (0xb4afffff, "accent-a10"),
    (0xc3c1ffff, "accent-a11"),
    (0xe3e4ffff, "accent-a12"),
    (0xaf99ff15, "accent-a2"),
    (0x968aff24, "accent-a3"),
    (0x9184ff34, "accent-a4"),
    (0x9083ff42, "accent-a5"),
    (0x948aff54, "accent-a6"),
    (0x978dff6e, "accent-a7"),
    (0x9c96ff96, "accent-a8"),
    (0x9a93fff7, "accent-a9"),
    (0xeff3ff72, "neutral-a10"),
    (0xfffdf87f, "neutral-a11"),
    (0xf9f9ffe3, "neutral-a12"),
    (0xbed4ff0d, "neutral-a2"),
    (0xcdcfff12, "neutral-a3"),
    (0xbcd2ff1a, "neutral-a4"),
    (0xb3ccff21, "neutral-a5"),
    (0xb3c8ff29, "neutral-a6"),
    (0xbcd0ff37, "neutral-a7"),
    (0xc9d9ff4c, "neutral-a8"),
    (0xdfe9ff67, "neutral-a9"),
];

#[derive(Default)]
struct Table {
    rgb: std::collections::HashMap<u32, u32>,
    alpha: std::collections::HashMap<u32, u32>,
    radius: std::collections::HashMap<&'static str, f32>,
    glass: std::collections::HashMap<&'static str, f32>,
    size: std::collections::HashMap<&'static str, f32>,
    cupertino: bool,
}

// The theme's `look`: Cupertino swaps type, controls and chat for Apple's, not only colours.
pub fn cupertino() -> bool {
    if let Some(v) = SCOPED.with_borrow(|s| s.as_ref().map(|t| t.cupertino)) {
        return v;
    }
    TABLE.read().expect("theme table").as_ref().is_some_and(|t| t.cupertino)
}

const RADIUS_KEYS: [&str; 9] = ["sm", "md", "lg", "xl", "control", "field", "surface", "popup", "full"];

fn radius(key: &str, shipped: f32) -> f32 {
    if let Some(v) = SCOPED.with_borrow(|s| s.as_ref().map(|t| t.radius.get(key).copied())) {
        return v.unwrap_or(shipped);
    }
    TABLE.read().expect("theme table").as_ref().and_then(|t| t.radius.get(key).copied()).unwrap_or(shipped)
}

const GLASS_VARS: [&str; 8] = [
    "backdrop-blur",
    "backdrop-opacity",
    "dialog-blur",
    "dialog-opacity",
    "dialog-refraction",
    "dialog-edge",
    "dialog-rim",
    "dialog-dispersion",
];

pub fn dialog_glass() -> gpui::BackdropGlass {
    let d = gryt_core::theme::document::DEFAULT_DIALOG;
    let get = |k, shipped: f64| glass_set(k).unwrap_or(shipped as f32);
    let tint = if is_light() { gpui::BackdropGlass::LIGHT_TINT } else { gpui::BackdropGlass::DARK_TINT };
    let g = gpui::BackdropGlass {
        // The shader blurs by mip level blur/10, so a theme's 0..32 px maps to twice that.
        blur: get("dialog-blur", d.blur) * 2.0,
        thickness: get("dialog-refraction", d.refraction),
        bezel_width: get("dialog-edge", d.edge),
        specular_opacity: get("dialog-rim", d.rim),
        chromatic_strength: get("dialog-dispersion", d.dispersion),
        ..Default::default()
    }
    .tinted(tint, get("dialog-opacity", d.opacity));
    if cupertino() { apple_glass(g) } else { g }
}

// Measured from NSGlassEffectView on macOS 26: a faint 1pt rim lit from above, and a lighter, thinner dark tint.
fn apple_glass(mut g: gpui::BackdropGlass) -> gpui::BackdropGlass {
    g.specular_angle = std::f32::consts::FRAC_PI_2;
    g.specular_width = 1.0;
    g.specular_blur = 1.0;
    g.specular_opacity *= 0.35;
    if is_light() { g } else { g.tinted(gpui::hsla(0., 0., 0.3, 1.), g.tint.a * 0.6) }
}

// Liquid glass is opt-in: only a theme with its own dialog glass gets it.
pub fn glass_on() -> bool {
    glass_set("dialog-blur").is_some()
}

// The theme's `sizes`: a look's row, selection and switch metrics, falling back to what it ships.
pub fn size(key: &str, shipped: f32) -> f32 {
    if let Some(v) = SCOPED.with_borrow(|s| s.as_ref().map(|t| t.size.get(key).copied())) {
        return v.unwrap_or(shipped);
    }
    TABLE.read().expect("theme table").as_ref().and_then(|t| t.size.get(key).copied()).unwrap_or(shipped)
}

fn glass_set(key: &str) -> Option<f32> {
    if let Some(v) = SCOPED.with_borrow(|s| s.as_ref().map(|t| t.glass.get(key).copied())) {
        return v;
    }
    TABLE.read().expect("theme table").as_ref().and_then(|t| t.glass.get(key).copied())
}

fn glass(key: &str, shipped: f32) -> f32 {
    glass_set(key).unwrap_or(shipped)
}

static TABLE: std::sync::RwLock<Option<Table>> = std::sync::RwLock::new(None);

thread_local! {
    static SCOPED: std::cell::RefCell<Option<std::rc::Rc<Table>>> = const { std::cell::RefCell::new(None) };
    static SCOPED_LIGHT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub fn is_light() -> bool {
    SCOPED_LIGHT.get().unwrap_or_else(|| !crate::appearance::is_dark())
}

// Steps 9 and 10 are too pale for text and icons on a light surface, so they read as step 11 there.
pub fn ink(hex: u32) -> u32 {
    if !is_light() {
        return hex;
    }
    match hex {
        ACCENT_9 | ACCENT_10 | ACCENT_LIGHT => ACCENT_11,
        SECONDARY_9 | SECONDARY_10 => SECONDARY_11,
        SUCCESS_9 | SUCCESS_10 => SUCCESS_11,
        DANGER_9 | DANGER_10 => DANGER_11,
        WARNING_9 | WARNING_10 => WARNING_11,
        _ => hex,
    }
}

fn mapped(hex: u32) -> u32 {
    let hex = if matches!(hex, NEUTRAL_9 | NEUTRAL_10) && is_light() { NEUTRAL_11 } else { hex };
    if let Some(v) = SCOPED.with_borrow(|s| s.as_ref().map(|t| t.rgb.get(&(hex & 0xff_ffff)).copied())) {
        return v.unwrap_or(hex);
    }
    let table = TABLE.read().expect("theme table");
    table.as_ref().and_then(|t| t.rgb.get(&(hex & 0xff_ffff)).copied()).unwrap_or(hex)
}

fn mapped_alpha(hex: u32) -> Option<u32> {
    if let Some(v) = SCOPED.with_borrow(|s| s.as_ref().map(|t| t.alpha.get(&hex).copied())) {
        return v;
    }
    TABLE.read().expect("theme table").as_ref().and_then(|t| t.alpha.get(&hex).copied())
}

// A table formats a few hundred var names, and previews ask for one per colour on every frame.
fn table_for(vars: &std::collections::BTreeMap<String, String>) -> std::rc::Rc<Table> {
    type Recent = Vec<(std::collections::BTreeMap<String, String>, std::rc::Rc<Table>)>;
    thread_local!(static RECENT: std::cell::RefCell<Recent> = const { std::cell::RefCell::new(Vec::new()) });
    RECENT.with_borrow_mut(|recent| {
        let hit = match recent.iter().position(|(v, _)| v == vars) {
            Some(i) => recent.remove(i),
            None => (vars.clone(), std::rc::Rc::new(build(vars))),
        };
        let table = hit.1.clone();
        recent.insert(0, hit);
        recent.truncate(4);
        table
    })
}

pub fn scoped<R>(vars: &std::collections::BTreeMap<String, String>, light: bool, build: impl FnOnce() -> R) -> R {
    let before = SCOPED.replace(Some(table_for(vars)));
    let was = SCOPED_LIGHT.replace(Some(light));
    let out = build();
    SCOPED.set(before);
    SCOPED_LIGHT.set(was);
    out
}

pub fn rgb(hex: u32) -> gpui::Rgba {
    gpui::rgb(mapped(hex))
}

pub fn rgba(hex: u32) -> gpui::Rgba {
    if let Some(v) = mapped_alpha(hex) {
        return gpui::rgba(v);
    }
    gpui::rgba((mapped(hex >> 8) << 8) | (hex & 0xff))
}

pub fn selection() -> gpui::Rgba {
    let text = hex(TEXT);
    let step = [ACCENT_7, ACCENT_6, ACCENT_5, ACCENT_4, ACCENT_3].into_iter().find(|&s| gryt_core::theme::oklch::contrast(&hex(s), &text) >= 4.5);
    rgb(step.unwrap_or(ACCENT_3))
}

pub fn hex(token: u32) -> String {
    format!("#{:06x}", mapped(token))
}

fn parse(value: &str) -> Option<u32> {
    let v = value.trim();
    if let Some(h) = v.strip_prefix('#') {
        let n = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            6 => Some((n << 8) | 0xff),
            8 => Some(n),
            _ => None,
        };
    }
    let inner = v.strip_prefix("rgb(")?.strip_suffix(')')?;
    let (channels, alpha) = inner.split_once('/').unwrap_or((inner, "100%"));
    let c: Vec<u32> = channels.split_whitespace().map(|p| p.parse::<f64>().ok().map(|x| x.round().clamp(0.0, 255.0) as u32)).collect::<Option<_>>()?;
    let a = alpha.trim().strip_suffix('%')?.parse::<f64>().ok()?;
    let [r, g, b] = c[..] else { return None };
    Some((r << 24) | (g << 16) | (b << 8) | (a * 2.55).round().clamp(0.0, 255.0) as u32)
}

static MOTION_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub fn timed(p: gryt_core::spring::Preset) -> gryt_core::spring::Preset {
    let s = f32::from_bits(MOTION_SCALE.load(std::sync::atomic::Ordering::Relaxed)) as f64;
    gryt_core::spring::Preset { stiffness: p.stiffness / (s * s), damping: p.damping / s, mass: p.mass }
}

fn motion_scale(vars: &std::collections::BTreeMap<String, String>) -> f32 {
    let shipped = gryt_core::theme::motion::DURATIONS.iter().find(|(n, _)| *n == "fast").map_or(150.0, |(_, ms)| *ms) as f32;
    let ms = vars.get("--gryt-dur-fast").and_then(|v| v.trim().strip_suffix("ms")?.parse::<f32>().ok());
    ms.map_or(1.0, |ms| (ms / shipped).clamp(0.05, 20.0))
}

pub fn apply(vars: &std::collections::BTreeMap<String, String>) {
    MOTION_SCALE.store(motion_scale(vars).to_bits(), std::sync::atomic::Ordering::Relaxed);
    *TABLE.write().expect("theme table") = Some(build(vars));
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn build(vars: &std::collections::BTreeMap<String, String>) -> Table {
    let vars = &gryt_core::theme::create::with_readable_text(vars);
    let mut t = Table::default();
    t.cupertino = vars.get("--gryt-look").is_some_and(|v| v == "cupertino");
    let var = |name: &str| vars.get(&format!("--gryt-{name}")).and_then(|v| parse(v));
    for key in RADIUS_KEYS {
        if let Some(px) = vars.get(&format!("--gryt-radius-{key}")).and_then(|v| v.trim().strip_suffix("px")?.parse::<f32>().ok()) {
            t.radius.insert(key, px);
        }
    }
    for (key, _) in gryt_core::theme::document::SIZE_KEYS {
        let name = format!("--gryt-size-{}", gryt_core::theme::create::kebab(key));
        if let Some(v) = vars.get(&name).and_then(|v| v.trim().parse::<f32>().ok()) {
            t.size.insert(key, v);
        }
    }
    for key in GLASS_VARS {
        if let Some(v) = vars.get(&format!("--gryt-{key}")).and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok()) {
            t.glass.insert(key, v);
        }
    }
    for (key, name) in TOKENS {
        if let Some(v) = var(name) {
            t.rgb.entry(*key).or_insert(v >> 8);
        }
    }
    for (key, name) in ALPHA_TOKENS {
        if let Some(v) = var(name) {
            t.alpha.insert(*key, v);
        }
    }
    t
}

#[cfg(test)]
mod ink_tests {
    use super::*;

    #[test]
    fn text_and_icon_colours_read_on_light_surfaces() {
        let options = gryt_core::theme::document::theme_to_options(&gryt_core::theme::presets::presets()[0].theme, gryt_core::theme::create::Appearance::Light);
        let vars = gryt_core::theme::create::create_gryt_theme(&options);
        scoped(&vars, true, || {
            for token in [NEUTRAL_9, NEUTRAL_10, ACCENT_9, SECONDARY_9, SUCCESS_9, DANGER_9, WARNING_9] {
                for back in [BG, SURFACE, SURFACE_RAISED] {
                    let r = gryt_core::theme::oklch::contrast(&hex(ink(token)), &hex(back));
                    assert!(r >= 4.45, "{token:06x} on {back:06x}: {r:.2}");
                }
            }
        });
    }
}

#[cfg(test)]
mod motion_tests {
    #[test]
    fn spring_starts_overshoots_and_lands() {
        assert_eq!(super::ease_spring(0.0), 0.0);
        assert!((super::ease_spring(7.0 / 26.0) - 1.12).abs() < 1e-6);
        assert_eq!(super::ease_spring(1.0), 1.0);
        assert!((super::ease_spring(0.5 / 26.0) - 0.06085).abs() < 1e-4);
    }

    #[test]
    fn layout_spring_overshoots_a_little_and_settles() {
        assert_eq!(super::spring(350.0, 30.0, 0.0), (0.0, false));
        let peak = (0..100).map(|i| super::spring(350.0, 30.0, i as f32 / 100.0).0).fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.02, "{peak}");
        assert!(super::spring(350.0, 30.0, 0.6).1);
    }

    #[test]
    fn ease_in_out_is_symmetric() {
        assert!(super::motion_ease_in_out(0.0).abs() < 1e-4);
        assert!((super::motion_ease_in_out(0.5) - 0.5).abs() < 1e-4);
        assert!((super::motion_ease_in_out(1.0) - 1.0).abs() < 1e-4);
        assert!((super::motion_ease_in_out(0.25) + super::motion_ease_in_out(0.75) - 1.0).abs() < 1e-4);
    }
}
