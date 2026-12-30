// A server's theme: a name and colours. Fonts, corners, motion, glass, sizes and the look stay the member's.
use crate::lang::{Msg, msg};
use std::collections::BTreeMap;

use crate::dm_theme::{self as dt, DmTheme, Mode};
use crate::theme::document::{gryt_theme, GrytTheme, HUE_KEYS};
use crate::theme::share::{import_theme, theme_json};

pub const MAX_LEN: usize = 8192;
pub const ASK: &str = "Use {name}\u{2019}s theme?";
pub const YOURS: Msg = msg("Yours");
pub const NEVER: Msg = msg("Never");
pub const NOT_THIS: Msg = msg("Not this server");
pub const YES: Msg = msg("Yes");
pub const LATER: Msg = msg("Change it later in Settings \u{203a} Theme, or by right-clicking the server.");
pub const MENU_ITEM: Msg = msg("Use server theme");
pub const GROUP: Msg = msg("Server themes");
pub const LISTED: Msg = msg("Servers with a theme");
pub const FOLLOWS: [(Follow, Msg); 3] = [(Follow::Ask, msg("Ask for each server")), (Follow::Always, msg("Always use them")), (Follow::Never, msg("Never"))];
pub const CHOICES: [(Option<Choice>, Msg); 3] = [(Some(Choice::Use), msg("Use theme")), (Some(Choice::Mine), msg("Use mine")), (None, msg("Ask"))];
pub const OVERVIEW: Msg = msg("Theme");
pub const CHOOSE: Msg = msg("Choose a theme");
pub const REMOVE: Msg = msg("Remove");
pub const MEMBERS_PICK: Msg = msg("Members pick whether they see it.");
pub const YOUR_THEMES: Msg = msg("Your themes");
pub const GRYT_THEMES: Msg = msg("Gryt themes");
pub const APPLY: Msg = msg("Apply");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    Ask,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Use,
    Mine,
}

impl Follow {
    pub fn key(self) -> &'static str {
        match self {
            Follow::Ask => "ask",
            Follow::Always => "always",
            Follow::Never => "never",
        }
    }

    pub fn from_key(k: &str) -> Follow {
        match k {
            "always" => Follow::Always,
            "never" => Follow::Never,
            _ => Follow::Ask,
        }
    }
}

impl Choice {
    pub fn key(self) -> &'static str {
        if self == Choice::Use { "use" } else { "mine" }
    }

    pub fn from_key(k: &str) -> Option<Choice> {
        match k {
            "use" => Some(Choice::Use),
            "mine" => Some(Choice::Mine),
            _ => None,
        }
    }
}

// Some(true) wears it, Some(false) keeps yours, None means ask first.
pub fn wears(follow: Follow, choice: Option<Choice>) -> Option<bool> {
    match (follow, choice) {
        (Follow::Never, _) => Some(false),
        (_, Some(c)) => Some(c == Choice::Use),
        (Follow::Always, None) => Some(true),
        (Follow::Ask, None) => None,
    }
}

pub fn colours_only(t: &GrytTheme) -> GrytTheme {
    GrytTheme {
        name: t.name.clone(),
        hue: t.hue.clone(),
        light_hue: t.light_hue.clone(),
        dark: t.dark.clone(),
        light: t.light.clone(),
        radius: BTreeMap::new(),
        fonts: None,
        motion: None,
        glass: BTreeMap::new(),
        look: None,
        sizes: BTreeMap::new(),
    }
}

// A theme link or JSON as a server stores it, or None when it isn't a theme or is too long.
pub fn read(raw: &str) -> Option<GrytTheme> {
    if raw.len() > MAX_LEN {
        return None;
    }
    let mut t = colours_only(&import_theme(raw).ok()?.0);
    // The importer starts from Gryt's palette, so a null lightHue would come back as Gryt's purple.
    if serde_json::from_str::<serde_json::Value>(raw).ok().is_some_and(|v| v.get("lightHue").is_some_and(|h| h.is_null())) {
        t.light_hue = None;
    }
    Some(t)
}

pub fn stored(t: &GrytTheme) -> String {
    theme_json(&colours_only(t))
}

// The member's own theme wearing the server's colours.
pub fn over(own: &GrytTheme, server: &GrytTheme) -> GrytTheme {
    GrytTheme { hue: server.hue.clone(), light_hue: server.light_hue.clone(), dark: server.dark.clone(), light: server.light.clone(), ..own.clone() }
}

pub fn ask(server_name: &str) -> String {
    ASK.replace("{name}", server_name)
}

// The chat theme that came with the colours, if the server has one. Apps from before it show the colours alone.
pub fn chat(raw: &str) -> Option<DmTheme> {
    let v: serde_json::Value = serde_json::from_str(raw).ok().filter(|_| raw.len() <= MAX_LEN)?;
    dt::parse(v.get("chat")?)
}

// A chat theme's colours as a plain theme.
pub fn colours_of(theme: &DmTheme, name: &str) -> GrytTheme {
    let mut t = GrytTheme { name: Some(name.into()), ..colours_only(gryt_theme()) };
    for (mode, hue) in [(Mode::Dark, &mut t.hue), (Mode::Light, t.light_hue.get_or_insert_with(BTreeMap::new))] {
        let neutral = if mode == Mode::Dark { &mut t.dark } else { &mut t.light };
        for (k, v) in dt::tokens(theme, mode) {
            if HUE_KEYS.contains(&k) { hue.insert(k.into(), v) } else { neutral.insert(k.into(), v) };
        }
    }
    t
}

// A chat theme for a whole server: its colours, with the chat theme alongside.
pub fn of_chat(theme: &DmTheme, name: &str) -> String {
    with_chat(&colours_of(theme, name), theme)
}

fn with_chat(t: &GrytTheme, chat: &DmTheme) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&stored(t)).unwrap_or_default();
    v["chat"] = serde_json::to_value(chat).unwrap_or_default();
    v.to_string()
}

// What a server keeps of a theme it's sent, or None when it isn't one.
pub fn kept(raw: &str) -> Option<String> {
    let t = read(raw)?;
    Some(chat(raw).map_or_else(|| stored(&t), |c| with_chat(&t, &c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::create::{create_gryt_theme, with_readable_text, Appearance};
    use crate::theme::document::{gryt_theme, theme_to_options};
    use crate::theme::presets::preset;

    #[test]
    fn only_colours_cross_over_and_the_member_keeps_the_rest() {
        let server = preset("cupertino").map(|p| p.theme.clone()).unwrap();
        let mut own = gryt_theme().clone();
        own.fonts = Some([("body".to_string(), "Georgia".to_string())].into());
        let read = read(&stored(&server)).unwrap();
        assert_eq!((read.look.clone(), read.radius.is_empty(), read.hue.clone()), (None, true, server.hue.clone()));
        let worn = over(&own, &read);
        assert_eq!((worn.fonts, worn.radius, worn.look, worn.dark), (own.fonts.clone(), own.radius.clone(), own.look.clone(), server.dark.clone()));
    }

    #[test]
    fn a_chat_theme_brings_its_colours_and_survives_being_kept() {
        let ocean = dt::of_preset(dt::preset("ocean").unwrap());
        let raw = of_chat(&ocean, "Den");
        let kept = kept(&raw).unwrap();
        assert_eq!((chat(&kept).as_ref(), read(&kept)), (Some(&ocean), read(&raw)));
        let t = read(&kept).unwrap();
        assert_eq!((t.name.as_deref(), t.dark["bg"].as_str(), t.light["bg"].as_str()), (Some("Den"), "#0b1e3d", "#eff6ff"));
        assert!(chat(&stored(gryt_theme())).is_none());
        assert!(chat(&raw.replace("\"id\":\"ocean\"", "\"id\":7")).is_none());
    }

    #[test]
    fn a_theme_without_light_hues_keeps_its_own_in_light_mode() {
        let rose = preset("owl-rose").map(|p| p.theme.clone()).unwrap();
        assert!(rose.light_hue.is_none());
        let back = read(&stored(&rose)).unwrap();
        assert_eq!((back.light_hue, back.hue["accent"].to_lowercase()), (None, rose.hue["accent"].to_lowercase()));
    }

    #[test]
    fn junk_and_oversized_themes_are_refused() {
        assert!(read("not a theme").is_none());
        assert!(read(&"x".repeat(MAX_LEN + 1)).is_none());
    }

    #[test]
    fn the_choice_and_the_setting_decide_together() {
        assert_eq!(wears(Follow::Ask, None), None);
        assert_eq!(wears(Follow::Ask, Some(Choice::Mine)), Some(false));
        assert_eq!(wears(Follow::Always, None), Some(true));
        assert_eq!(wears(Follow::Always, Some(Choice::Mine)), Some(false));
        assert_eq!(wears(Follow::Never, Some(Choice::Use)), Some(false));
        for f in [Follow::Ask, Follow::Always, Follow::Never] {
            assert_eq!(Follow::from_key(f.key()), f);
        }
    }

    #[test]
    fn text_stays_readable_in_both_modes() {
        let mut server = gryt_theme().clone();
        server.dark.insert("muted".into(), "#1a1d24".into());
        for mode in [Appearance::Dark, Appearance::Light] {
            let vars = with_readable_text(&create_gryt_theme(&theme_to_options(&over(gryt_theme(), &server), mode)));
            let (muted, surface) = (&vars["--gryt-muted"], &vars["--gryt-surface"]);
            assert!(crate::theme::oklch::contrast(muted, surface) >= 4.5, "{mode:?} {muted} on {surface}");
        }
    }
}
