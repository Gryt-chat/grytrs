//! Gryt's dark palette and radii, copied from `@gryt/theme`'s
//! `createGrytTheme.ts`. These are the shipped values, not an approximation:
//! if the library changes them, this file is what goes out of step.

pub const BG: u32 = 0x111318;
pub const SURFACE: u32 = 0x1a1d24;
pub const SURFACE_RAISED: u32 = 0x1e2028;
pub const SURFACE_HOVER: u32 = 0x334155;
pub const BORDER: u32 = 0x2b303d;
pub const TEXT: u32 = 0xe0e0e6;
pub const MUTED: u32 = 0x888888;
pub const ACCENT: u32 = 0x968ff8;
pub const ACCENT_LIGHT: u32 = 0xb4afff;
pub const SECONDARY: u32 = 0x7dd3fc;
pub const SUCCESS: u32 = 0x4ade80;
pub const DANGER: u32 = 0xf87171;
pub const WARNING: u32 = 0xfbbf24;
pub const ON_ACCENT: u32 = 0x0c0a20;
/// Its own colour rather than a step of a family: coral at the accent's
/// lightness, so unread reads as unread and not as an error.
pub const UNREAD: u32 = 0xed756e;

pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 20.0;

/// `@gryt/theme` ships Atkinson Hyperlegible Next for body and display, and
/// Atkinson Hyperlegible Mono. GPUI falls back to the system stack when the
/// family is not installed, so this is a request rather than a guarantee.
pub const FONT_BODY: &str = "Atkinson Hyperlegible Next";

/// Presence, as the server spells it in `members:list`.
pub fn presence_colour(status: &str) -> u32 {
    match status {
        "online" => SUCCESS,
        "in_voice" => ACCENT,
        "afk" => WARNING,
        _ => MUTED,
    }
}

pub fn presence_label(status: &str) -> &str {
    match status {
        "online" => "Online",
        "in_voice" => "In voice",
        "afk" => "Away",
        "offline" => "Offline",
        other => other,
    }
}
