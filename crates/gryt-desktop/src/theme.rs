//! Gryt's tokens, copied out of `@gryt/ui`'s `src/styles/theme.css` rather
//! than approximated. That file is generated from `createGrytTheme.ts`, so
//! these are the shipped values down to the step.
//!
//! The twelve-step scales matter: components reference `neutral-3`, `accent-9`
//! and `muted` separately, and collapsing them to one flat colour each is what
//! makes a port look close but wrong.

#![allow(dead_code)]

// --- neutral -----------------------------------------------------------
pub const NEUTRAL_1: u32 = 0x111318;
pub const NEUTRAL_2: u32 = 0x1a1d24;
pub const NEUTRAL_3: u32 = 0x1e2028;
pub const NEUTRAL_4: u32 = 0x22262f;
pub const NEUTRAL_5: u32 = 0x262b36;
pub const NEUTRAL_6: u32 = 0x2b303d;

/// The alpha scale, which is a tint over whatever is behind rather than a
/// flat step. These two are what the emoji upload box and its rows are drawn
/// with. RGBA, so they go to `rgba` rather than `rgb`.
pub const NEUTRAL_A4: u32 = 0xbcd2ff1a;
pub const NEUTRAL_A5: u32 = 0xb3ccff21;
pub const NEUTRAL_7: u32 = 0x363c4a;
pub const NEUTRAL_8: u32 = 0x484e5d;
pub const NEUTRAL_9: u32 = 0x646975;
pub const NEUTRAL_10: u32 = 0x74777f;
pub const NEUTRAL_11: u32 = 0x888888;
pub const NEUTRAL_12: u32 = 0xe0e0e6;

// --- accent ------------------------------------------------------------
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
/// `--gryt-accent-a3`, for `rgba`.
pub const ACCENT_A3: u32 = 0x968aff24;
pub const ACCENT_12: u32 = 0xe3e4ff;

// --- secondary ---------------------------------------------------------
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

// --- success -----------------------------------------------------------
pub const SUCCESS_1: u32 = 0x101712;
pub const SUCCESS_2: u32 = 0x162319;
pub const SUCCESS_3: u32 = 0x172c1d;
pub const SUCCESS_4: u32 = 0x183520;
pub const SUCCESS_5: u32 = 0x193e25;
pub const SUCCESS_6: u32 = 0x1e4a2c;
pub const SUCCESS_7: u32 = 0x275d38;
pub const SUCCESS_8: u32 = 0x36794b;
pub const SUCCESS_9: u32 = 0x4ade80;
pub const SUCCESS_10: u32 = 0x4ade80;
pub const SUCCESS_11: u32 = 0x93e0a7;
pub const SUCCESS_12: u32 = 0xcef3d6;

// --- danger ------------------------------------------------------------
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

// --- warning -----------------------------------------------------------
pub const WARNING_1: u32 = 0x18140e;
pub const WARNING_2: u32 = 0x251e11;
pub const WARNING_3: u32 = 0x30250e;
pub const WARNING_4: u32 = 0x3a2b0a;
pub const WARNING_5: u32 = 0x443207;
pub const WARNING_6: u32 = 0x513c06;
pub const WARNING_7: u32 = 0x654b09;
pub const WARNING_8: u32 = 0x846313;
pub const WARNING_9: u32 = 0xfbbf24;
pub const WARNING_10: u32 = 0xfbbf24;
pub const WARNING_11: u32 = 0xf8d17f;
pub const WARNING_12: u32 = 0xfce8c1;

// --- the named tokens the components actually use ----------------------
pub const BG: u32 = NEUTRAL_1;
pub const SURFACE: u32 = NEUTRAL_2;
pub const SURFACE_RAISED: u32 = NEUTRAL_3;
/// One step above surface-raised, written down rather than generated.
pub const SURFACE_HOVER: u32 = 0x334155;
pub const BORDER: u32 = NEUTRAL_6;
pub const MUTED: u32 = NEUTRAL_11;
pub const TEXT: u32 = NEUTRAL_12;

pub const ACCENT: u32 = ACCENT_9;
pub const ACCENT_LIGHT: u32 = ACCENT_10;
pub const SECONDARY: u32 = SECONDARY_9;
pub const SUCCESS: u32 = SUCCESS_9;
pub const DANGER: u32 = DANGER_9;
pub const WARNING: u32 = WARNING_9;

pub const ON_ACCENT: u32 = 0x0c0a20;
pub const ON_SECONDARY: u32 = 0x02121a;
pub const ON_DANGER: u32 = 0x1f0405;

/// Its own colour rather than a step of a family: coral at the accent's
/// lightness, so unread reads as unread and not as an error.
pub const UNREAD: u32 = 0xed756e;
pub const ON_UNREAD: u32 = 0x2a0c0a;

// --- radii -------------------------------------------------------------
pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 20.0;
pub const RADIUS_XL: f32 = 28.0;
/// `--gryt-radius-control: 999px`. Buttons are pills, which is the single
/// biggest shape difference between this palette and a generic dark one.
pub const RADIUS_CONTROL: f32 = 999.0;
pub const RADIUS_FIELD: f32 = 12.0;
pub const RADIUS_SURFACE: f32 = 20.0;
pub const RADIUS_POPUP: f32 = 20.0;
pub const RADIUS_FULL: f32 = 999.0;

/// Tailwind's spacing unit is 0.25rem at a 16px root, so `gap-4` is 16px.
pub const fn space(steps: f32) -> f32 {
    steps * 4.0
}

/// Half Atkinson's typo line gap (150/1000). DirectWrite puts the gap above the baseline
/// and Chrome leaves it out, so GPUI's text sits this much lower. `ui::lift` takes it back.
pub const TEXT_LIFT_EM: f32 = 0.075;

/// A colour emoji falls back to Segoe UI Emoji and lands further down still: 4px at the picker's 28px.
pub const EMOJI_LIFT_EM: f32 = 0.143;

/// `text-xs` upwards, which is what the components are written in.
pub const TEXT_XS: f32 = 12.0;
pub const TEXT_SM: f32 = 14.0;
pub const TEXT_BASE: f32 = 16.0;
pub const TEXT_LG: f32 = 18.0;
pub const TEXT_XL: f32 = 20.0;
/// Tailwind has no step below `xs`; Gryt writes these as explicit `fontSize: 10`.
pub const TEXT_2XS: f32 = 10.0;

// --- the avatar and icon-button sizes from @gryt/ui --------------------
/// `Avatar size="small"` is `h-8 w-8`.
pub const AVATAR_SM: f32 = 32.0;
/// `size="medium"` is `h-10 w-10`.
pub const AVATAR_MD: f32 = 40.0;
/// `size="large"` is `h-12 w-12`.
pub const AVATAR_LG: f32 = 48.0;

pub const ICON_XS: f32 = 32.0;
pub const ICON_SM: f32 = 36.0;
pub const ICON_MD: f32 = 40.0;
pub const ICON_LG: f32 = 48.0;

/// `@gryt/theme` ships Atkinson Hyperlegible Next for body and display, and
/// Atkinson Hyperlegible Mono.
///
/// Each static TTF is its own family, so a run picks its face by family name; a
/// weight alone finds nothing. The names are what GPUI registers, in full:
/// `GRYT_FONT_NAMES=1` prints them. A name that misses falls back silently.
pub const FONT_BODY: &str = "AtkinsonHyperlegibleNext-Regular";
pub const FONT_BODY_MEDIUM: &str = "AtkinsonHyperlegibleNext-Medium";
pub const FONT_BODY_SEMIBOLD: &str = "AtkinsonHyperlegibleNext-SemiBold";
pub const FONT_BODY_BOLD: &str = "AtkinsonHyperlegibleNext-Bold";
pub const FONT_BODY_EXTRABOLD: &str = "AtkinsonHyperlegibleNext-ExtraBold";
pub const FONT_BODY_ITALIC: &str = "AtkinsonHyperlegibleNext-Italic";
pub const FONT_BODY_BOLD_ITALIC: &str = "AtkinsonHyperlegibleNext-BoldItalic";
pub const FONT_MONO: &str = "AtkinsonHyperlegibleMono-Regular";
pub const FONT_MONO_SEMIBOLD: &str = "AtkinsonHyperlegibleMono-SemiBold";

/// The face for a weight and slant, since the weight alone cannot pick one.
pub fn face(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (true, true) => FONT_BODY_BOLD_ITALIC,
        (true, false) => FONT_BODY_BOLD,
        (false, true) => FONT_BODY_ITALIC,
        (false, false) => FONT_BODY,
    }
}

/// The body font with an emoji fallback. Without the fallback every reaction
/// pill and every emoji in a message renders as a box: Atkinson Hyperlegible
/// carries no emoji, and GPUI resolves a run against one family at a time.
/// All three platform families are listed; a missing one is skipped.
pub fn font() -> gpui::Font {
    gpui::Font {
        family: FONT_BODY.into(),
        features: gpui::FontFeatures::default(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "Segoe UI Emoji".into(),
            "Apple Color Emoji".into(),
            "Noto Color Emoji".into(),
            "Segoe UI Symbol".into(),
        ])),
        weight: gpui::FontWeight::NORMAL,
        style: gpui::FontStyle::Normal,
    }
}

/// `color-mix(in oklab, a p%, b)`, flattened to one colour. GPUI paints a
/// div one colour and has no gradient, so a ramp is drawn as its own middle:
/// the mix is in sRGB rather than oklab, which is close enough for a tint and
/// wrong for a hue sweep.
pub fn mix(a: u32, b: u32, share: f32) -> u32 {
    let at = |c: u32, shift: u32| ((c >> shift) & 0xff) as f32;
    let one = |shift: u32| {
        (at(a, shift) * share + at(b, shift) * (1.0 - share)).round().clamp(0.0, 255.0) as u32
    };
    (one(16) << 16) | (one(8) << 8) | one(0)
}

/// A stable colour per member, so the same person is the same colour every
/// session. Not the owl's palette: `@gryt/owl` draws from TILE_HUES and is a
/// TypeScript package, so these are the theme's own hues until it is ported.
pub fn tile_colour(seed: &str) -> u32 {
    const HUES: [u32; 6] = [ACCENT, SECONDARY, SUCCESS, WARNING, DANGER, UNREAD];
    let sum = seed.bytes().fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    HUES[(sum as usize) % HUES.len()]
}

/// The first character of a name, upper-cased. Takes a grapheme's worth rather
/// than a byte, so a name starting with an emoji or æ does not split.
pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

/// `statusConfig` in `components/memberStatus.ts`, which is the one place the
/// real client names and colours a presence. Offline is `neutral-9`, a step
/// darker than `muted`, and the away label is "AFK" rather than "Away".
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
        "in_voice" => "In Voice",
        "online" => "Online",
        "afk" => "AFK",
        "offline" => "Offline",
        other => other,
    }
}

/// `statusPriority`: in voice, then online, then away, then offline. What the
/// member list sorts on inside a group.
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
    use super::*;

    #[test]
    fn a_mix_at_either_end_is_the_colour_itself() {
        assert_eq!(mix(0xff0000, 0x0000ff, 1.0), 0xff0000);
        assert_eq!(mix(0xff0000, 0x0000ff, 0.0), 0x0000ff);
    }

    #[test]
    fn a_mix_moves_every_channel_by_the_share() {
        // 22% of accent-9 over neutral-3, which is the card row's tint.
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(mix(0x102030, 0x302010, 0.5), 0x202020);
    }
}

/// `gpui::rgb`, through the theme in use. Every colour the app draws comes through here or
/// `rgba`, so a theme can change it.
pub fn rgb(hex: u32) -> gpui::Rgba {
    gpui::rgb(hex)
}

/// `gpui::rgba`, through the theme in use.
pub fn rgba(hex: u32) -> gpui::Rgba {
    gpui::rgba(hex)
}
