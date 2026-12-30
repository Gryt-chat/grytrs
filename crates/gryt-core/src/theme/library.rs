use crate::lang::{Msg, msg, tr};
use crate::trf;
use super::document::{decode_gryt_theme, encode_gryt_theme, GrytTheme};
use super::presets::presets;
use super::saved::SavedThemes;

pub const GENERATOR: &str = "https://ui.gryt.chat/theme/generator";
pub const YOURS: Msg = msg("Yours");
pub const YOURS_NOTE: Msg = msg("Imported from a link.");
pub const IMPORTED: Msg = msg("Imported");
pub const IMPORT: Msg = msg("Import a theme");
pub const MAKE_ONE: Msg = msg("Make one");
pub const IN_USE: Msg = msg("In use");
pub const COPIED: Msg = msg("Link copied \u{2014} it opens in the generator");
pub const COPY_FAILED: Msg = msg("Could not copy the link");
pub const DELETE_TEXT: Msg = msg("The theme is only on this machine. If you have the link it came from you can import it again; if you do not, this is the only copy.");
pub const DELETE: Msg = msg("Delete");
pub const KEEP: Msg = msg("Keep it");
pub const PREVIEW_WIDTH: f64 = 208.0;

pub fn delete_title(name: &str) -> String {
    trf!("Delete {name}?", name)
}

pub fn open_collection(active_id: Option<&str>) -> String {
    let Some(id) = active_id else { return "Gryt".into() };
    let Some(id) = id.strip_prefix("preset:") else { return tr(YOURS).into() };
    presets().iter().find(|p| p.id == id).map_or_else(|| "Gryt".into(), |p| p.collection.clone())
}

pub fn generator_link(theme: &GrytTheme) -> String {
    format!("{GENERATOR}?{}", crate::js::search_string(&encode_gryt_theme(theme, None)))
}

pub const UNNAMED: Msg = msg("Shared theme");
pub const SAVED: Msg = msg("Saved");
pub const SAVE: Msg = msg("Save and use it");
pub const APPLY: Msg = msg("Apply");
pub const APPLIED: Msg = msg("Applied");
pub const NO_THEME_TITLE: Msg = msg("Theme link");
pub const NO_THEME: Msg = msg("There is no theme in this link.");

pub fn is_theme_link(url: &str) -> bool {
    url.strip_prefix(GENERATOR).is_some_and(|rest| rest.is_empty() || rest.starts_with('?'))
}

pub fn theme_in(url: &str) -> Option<GrytTheme> {
    is_theme_link(url).then(|| decode_gryt_theme(url)).flatten().map(|(theme, _)| theme)
}

pub fn name_of(theme: &GrytTheme) -> String {
    theme.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| tr(UNNAMED).into())
}

pub fn same(a: &GrytTheme, b: &GrytTheme) -> bool {
    GrytTheme { name: None, ..a.clone() } == GrytTheme { name: None, ..b.clone() }
}

pub fn saved_id(saved: &SavedThemes, theme: &GrytTheme) -> Option<String> {
    saved.themes.iter().find(|e| same(&e.theme, theme)).map(|e| e.id.clone())
}

pub fn shared_line(who: Option<&str>, mine: bool, state: &str) -> String {
    let base = match who {
        _ if mine => tr("Your theme").to_string(),
        Some(who) if !who.is_empty() => trf!("{who} shared a theme", who),
        _ => tr(UNNAMED).to_string(),
    };
    if state.is_empty() { base } else { format!("{base} \u{b7} {state}") }
}

pub fn glyph_corner(lg: f64) -> f64 {
    (lg * 0.5).min(11.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_carries_the_theme_and_its_name() {
        let link = "https://ui.gryt.chat/theme/generator?accent=8a3ffc&name=Dusk";
        let theme = theme_in(link).expect("a theme");
        assert_eq!(name_of(&theme), "Dusk");
        assert!(same(&theme, &GrytTheme { name: Some("Ours".into()), ..theme.clone() }));
        assert!(theme_in(GENERATOR).is_none());
        assert!(!is_theme_link("https://ui.gryt.chat/theme/generatorx?accent=8a3ffc"));
        assert!(crate::links::card_only(link));
        assert!(!crate::links::card_only(&format!("try {link}")));
        assert_eq!(shared_line(Some("Finch"), false, tr(IN_USE)), "Finch shared a theme \u{b7} In use");
    }

    #[test]
    fn the_collection_in_use_opens() {
        assert_eq!(open_collection(None), "Gryt");
        assert_eq!(open_collection(Some("custom-1")), tr(YOURS));
        assert_eq!(open_collection(Some("preset:gone")), "Gryt");
        let p = &presets()[presets().len() - 1];
        assert_eq!(open_collection(Some(&format!("preset:{}", p.id))), p.collection);
    }

    #[test]
    fn the_link_opens_the_generator() {
        let theme = &presets()[0].theme;
        let link = generator_link(theme);
        assert!(link.starts_with("https://ui.gryt.chat/theme/generator?"));
        let query = link.split_once('?').unwrap().1;
        assert_eq!(crate::js::search_params(query), encode_gryt_theme(theme, None));
        assert_eq!(glyph_corner(8.0), 4.0);
        assert_eq!(glyph_corner(40.0), 11.0);
    }
}
