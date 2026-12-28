use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::dm_theme::{of_preset, read_art, with_art, DmTheme, Preset};
use crate::server_theme::colours_of;
use crate::theme::document::GrytTheme;

// Chat theme pictures by name, theme-art:/art/<file> in full and /thumbs/<file> for a tile. packs.rs knows where they are.
pub const PREFIX: &str = "theme-art:";

// The iPhone app has them as files, since this library is in its notification extension too.
#[cfg(target_os = "ios")]
const PREVIEWS: &[(&str, &[u8])] = &[];
#[cfg(not(target_os = "ios"))]
const PREVIEWS: &[(&str, &[u8])] = &include!("../data/chat-themes/previews.rs");
pub static PREVIEW_DIR: OnceLock<PathBuf> = OnceLock::new();

// The preview the app was built with, unless the index has another picture for that name now.
pub fn preview(name: &str, sha256: &str) -> Option<Cow<'static, [u8]>> {
    let file = name.strip_prefix(PREFIX)?.strip_prefix("/thumbs/")?;
    crate::packs::built_in().file(name).filter(|f| f.sha256 == sha256)?;
    match PREVIEW_DIR.get() {
        Some(dir) => std::fs::read(dir.join(file)).ok().map(Cow::Owned),
        None => PREVIEWS.iter().find(|(f, _)| *f == file).map(|(_, bytes)| Cow::Borrowed(*bytes)),
    }
}

pub fn presets() -> Vec<Preset> {
    crate::packs::current().presets.clone()
}

// A painted theme picked for the whole app: its colours everywhere, its picture only behind chats.
pub const APP_PREFIX: &str = "art:";

pub struct AppTheme {
    pub theme: GrytTheme,
    pub chat: DmTheme,
}

static APP_THEMES: Mutex<BTreeMap<String, &'static AppTheme>> = Mutex::new(BTreeMap::new());

pub fn app_theme(id: &str) -> Option<&'static AppTheme> {
    let id = id.strip_prefix(APP_PREFIX)?;
    let mut all = APP_THEMES.lock().expect("app themes");
    if let Some(theme) = all.get(id) {
        return Some(theme);
    }
    let p = with_art().iter().find(|p| p.id == id)?;
    let chat = of_preset(p);
    let theme: &'static AppTheme = Box::leak(Box::new(AppTheme { theme: colours_of(&chat, &p.name), chat }));
    all.insert(id.into(), theme);
    Some(theme)
}

// Themes from a folder on this device stay, the rest come from the new index.
pub fn index_changed() {
    let local = with_art().iter().filter(|p| !p.light.art.as_deref().is_some_and(|a| a.starts_with(PREFIX))).cloned();
    crate::dm_theme::set_with_art(presets().into_iter().chain(local).collect());
    APP_THEMES.lock().expect("app themes").clear();
}

// A ready-made theme from an index newer than ours.
pub fn unheard_of(theme: &DmTheme) -> bool {
    theme.id != "custom" && theme.modes.is_none() && theme.image.is_none() && crate::dm_theme::preset(&theme.id).is_none()
}

pub fn thumb(art: &str) -> String {
    art.replace("/art/", "/thumbs/")
}

// Unreleased themes from a folder on this device, for dev builds. No folder, no themes.
pub fn local(dir: &str) -> Vec<Preset> {
    let Ok(json) = std::fs::read_to_string(format!("{dir}/presets.json")) else { return Vec::new() };
    read_art(&json, dir).unwrap_or_else(|e| {
        eprintln!("themes   {dir}/presets.json: {e}");
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_painted_theme_can_be_the_apps_own() {
        let own = app_theme("art:dunes").unwrap();
        assert_eq!((own.theme.name.as_deref(), own.chat.id.as_str()), (Some("Dunes"), "dunes"));
        let tokens: BTreeMap<_, _> = crate::dm_theme::tokens(&own.chat, crate::dm_theme::Mode::Dark).into_iter().collect();
        assert_eq!((own.theme.dark.get("bg"), own.theme.hue.get("accent")), (tokens.get("bg"), tokens.get("accent")));
        assert!(app_theme("dunes").is_none() && app_theme("art:nope").is_none());
    }

    #[test]
    fn every_theme_comes_with_its_previews_and_keeps_its_picked_colours() {
        let raw: serde_json::Value = serde_json::from_str(include_str!("../data/chat-themes/index.json")).unwrap();
        let index = crate::packs::built_in();
        assert_eq!(index.presets.len(), raw["themes"].as_array().unwrap().len());
        assert_eq!(PREVIEWS.len(), index.presets.len() * 2, "run scripts/update-themes.sh");
        for (p, raw) in index.presets.iter().zip(raw["themes"].as_array().unwrap()) {
            for (l, side) in [(&p.light, "light"), (&p.dark, "dark")] {
                let name = thumb(l.art.as_deref().unwrap());
                let file = index.file(&name).unwrap();
                assert!(file.matches(&preview(&name, &file.sha256).unwrap()), "{name}");
                assert_eq!(serde_json::to_value(&l.sent).unwrap(), raw[side]["sent"], "{} needs colours one ink reads on", p.id);
            }
        }
    }
}
