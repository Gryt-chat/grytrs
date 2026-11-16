//! The client's `useTheme`: appearance, accent and the display sizes, as
//! stored under `theme.*`. Reading goes through `get`, so any store will do.

use crate::js::{number_to_string, round, string_to_number};

pub const ACCENT_COLORS: [&str; 21] = [
    "yellow", "amber", "orange", "tomato", "red", "ruby", "pink", "plum", "purple", "violet", "iris", "indigo", "blue", "cyan", "teal",
    "jade", "green", "grass", "lime", "mint", "sky",
];
pub const GRAY_COLORS: [&str; 6] = ["gray", "mauve", "slate", "sage", "olive", "sand"];

const SCALE_STEP: f64 = 0.1;

/// JavaScript's `Math.max` and `Math.min`, which pass NaN through where Rust's drop it.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeSettings {
    /// `system`, `light` or `dark`, though any stored string is taken as it is.
    pub appearance_preference: String,
    pub accent_color: String,
    pub gray_color: String,
    pub radius: String,
    pub emoji_size: f64,
    pub chat_font_size: f64,
    pub message_style: String,
    pub own_message_side: String,
    pub ui_scale: f64,
    pub system_dark: bool,
}

/// `getItem(key) || fallback`: an empty string falls back too.
fn text(get: &dyn Fn(&str) -> Option<String>, key: &str, fallback: &str) -> String {
    get(key).filter(|v| !v.is_empty()).unwrap_or_else(|| fallback.into())
}

/// `Number(getItem(key)) || fallback`: 0 and NaN fall back, anything else stays.
fn number(get: &dyn Fn(&str) -> Option<String>, key: &str, fallback: f64) -> f64 {
    let n = get(key).map_or(0.0, |v| string_to_number(&v));
    if n == 0.0 || n.is_nan() { fallback } else { n }
}

impl ThemeSettings {
    pub fn load(get: &dyn Fn(&str) -> Option<String>, system_dark: bool) -> Self {
        let style = get("theme.messageStyle");
        ThemeSettings {
            appearance_preference: text(get, "theme.appearancePreference", "system"),
            accent_color: text(get, "theme.accentColor", "violet"),
            gray_color: text(get, "theme.grayColor", "slate"),
            radius: text(get, "theme.radius", "full"),
            emoji_size: number(get, "theme.emojiSize", 64.0),
            chat_font_size: number(get, "theme.chatFontSize", 16.0),
            message_style: match style.as_deref() {
                Some(s @ ("compact" | "bubbles")) => s.into(),
                _ => "cozy".into(),
            },
            own_message_side: if get("theme.ownMessageSide").as_deref() == Some("right") { "right" } else { "left" }.into(),
            ui_scale: number(get, "theme.uiScale", 1.0),
            system_dark,
        }
    }

    /// `resolvedAppearance`.
    pub fn resolved_appearance(&self) -> &str {
        if self.appearance_preference == "system" {
            if self.system_dark { "dark" } else { "light" }
        } else {
            &self.appearance_preference
        }
    }

    // Each setter returns the key and value to store.

    pub fn set_appearance_preference(&mut self, v: &str) -> (&'static str, String) {
        self.appearance_preference = v.into();
        ("theme.appearancePreference", v.into())
    }

    pub fn set_accent_color(&mut self, v: &str) -> (&'static str, String) {
        self.accent_color = v.into();
        ("theme.accentColor", v.into())
    }

    pub fn set_gray_color(&mut self, v: &str) -> (&'static str, String) {
        self.gray_color = v.into();
        ("theme.grayColor", v.into())
    }

    pub fn set_radius(&mut self, v: &str) -> (&'static str, String) {
        self.radius = v.into();
        ("theme.radius", v.into())
    }

    /// 12 to 96, in steps of 4.
    pub fn set_emoji_size(&mut self, v: f64) -> (&'static str, String) {
        self.emoji_size = round(js_max(12.0, js_min(96.0, v)) / 4.0) * 4.0;
        ("theme.emojiSize", number_to_string(self.emoji_size))
    }

    /// 10 to 24, whole pixels.
    pub fn set_chat_font_size(&mut self, v: f64) -> (&'static str, String) {
        self.chat_font_size = js_max(10.0, js_min(24.0, round(v)));
        ("theme.chatFontSize", number_to_string(self.chat_font_size))
    }

    pub fn set_message_style(&mut self, v: &str) -> (&'static str, String) {
        self.message_style = v.into();
        ("theme.messageStyle", v.into())
    }

    pub fn set_own_message_side(&mut self, v: &str) -> (&'static str, String) {
        self.own_message_side = v.into();
        ("theme.ownMessageSide", v.into())
    }

    /// 0.5 to 2, to the hundredth.
    pub fn set_ui_scale(&mut self, v: f64) -> (&'static str, String) {
        self.ui_scale = round(js_max(0.5, js_min(2.0, v)) * 100.0) / 100.0;
        ("theme.uiScale", number_to_string(self.ui_scale))
    }

    pub fn zoom_in(&mut self) -> (&'static str, String) {
        self.set_ui_scale(self.ui_scale + SCALE_STEP)
    }

    pub fn zoom_out(&mut self) -> (&'static str, String) {
        self.set_ui_scale(self.ui_scale - SCALE_STEP)
    }

    pub fn reset_zoom(&mut self) -> (&'static str, String) {
        self.set_ui_scale(1.0)
    }
}
