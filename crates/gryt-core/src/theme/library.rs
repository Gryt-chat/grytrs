//! `themeLibrary.tsx`'s rules: which collection opens, the generator link, the corner glyph
//! and the words.

use super::document::{encode_gryt_theme, GrytTheme};
use super::presets::presets;

pub const GENERATOR: &str = "https://ui.gryt.chat/theme/generator";
/// Imported themes aren't a collection in the library, so they get a name here.
pub const YOURS: &str = "Yours";
pub const YOURS_NOTE: &str = "Imported from a link.";
pub const IMPORTED: &str = "Imported";
pub const IMPORT: &str = "Import a theme";
pub const MAKE_ONE: &str = "Make one";
pub const IN_USE: &str = "In use";
pub const COPIED: &str = "Link copied \u{2014} it opens in the generator";
pub const COPY_FAILED: &str = "Could not copy the link";
pub const DELETE_TEXT: &str = "The theme is only on this machine. If you have the link it came from you can import it again; if you do not, this is the only copy.";
pub const DELETE: &str = "Delete";
pub const KEEP: &str = "Keep it";
/// Wide enough that the four panels still read as four panels.
pub const PREVIEW_WIDTH: f64 = 208.0;

pub fn delete_title(name: &str) -> String {
    format!("Delete {name}?")
}

/// The collection holding the theme in use, so the page opens where you are.
pub fn open_collection(active_id: Option<&str>) -> String {
    let Some(id) = active_id else { return "Gryt".into() };
    let Some(id) = id.strip_prefix("preset:") else { return YOURS.into() };
    presets().iter().find(|p| p.id == id).map_or_else(|| "Gryt".into(), |p| p.collection.clone())
}

/// `openInGenerator` and `copyLink`: the theme loaded into the generator.
pub fn generator_link(theme: &GrytTheme) -> String {
    format!("{GENERATOR}?{}", crate::js::search_string(&encode_gryt_theme(theme, None)))
}

/// `RadiusGlyph`: the corner drawn at a size you can see, at most 11px.
pub fn glyph_corner(lg: f64) -> f64 {
    (lg * 0.5).min(11.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_collection_in_use_opens() {
        assert_eq!(open_collection(None), "Gryt");
        assert_eq!(open_collection(Some("custom-1")), YOURS);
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
