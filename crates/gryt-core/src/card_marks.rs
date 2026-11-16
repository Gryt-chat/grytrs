//! `@gryt/ui`'s `memberCard/marks.ts` and `grytMark.ts`: the marks a scatter
//! pattern strews. An image emoji needs a fetch, so it isn't here.

use crate::card_pattern::{Mark, Tile};
use crate::card_style::CardStyle;
use crate::owl;
use std::sync::OnceLock;

/// The emoji a card with the emoji pattern and no pick of its own strews.
pub const DEFAULT_EMOJI: &str = "unicode:✨";

const CIRCLE: &str = "<circle cx='512' cy='512' r='512'/>";

/// `usePatternAssets`: the tile or mark a card's pattern draws with. An icon needs Gryt's
/// icon set and a server emoji its picture, so those two draw the default emoji or nothing.
pub fn pattern_assets(style: &CardStyle, nickname: &str, worn: Option<&str>) -> (Option<&'static Tile>, Option<Mark>) {
    pattern_assets_with(style, nickname, worn, &|_| None)
}

/// The same, with `server_emoji` handing over a `server:<name>` pick's picture as a data URL
/// once it has one. Until then, and for a name the server lacks, the default emoji draws.
pub fn pattern_assets_with(style: &CardStyle, nickname: &str, worn: Option<&str>, server_emoji: &dyn Fn(&str) -> Option<String>) -> (Option<&'static Tile>, Option<Mark>) {
    let id = crate::card_style::pattern_id(&serde_json::json!(style.pattern));
    if let Some(tile) = crate::card_pattern::tile(&id) {
        return (Some(tile), None);
    }
    let fallback = || unicode_emoji_mark(&DEFAULT_EMOJI["unicode:".len()..]);
    let mark = match id.as_str() {
        "gryt-faces" => Some(Mark { mono: false, ..gryt_mark().clone() }),
        "my-owl" => owl_mark(nickname, worn),
        "icon" => crate::card_icons::mark(style.p_icon.as_deref().unwrap_or(crate::card_icons::DEFAULT_ICON)).or_else(|| crate::card_icons::mark(crate::card_icons::DEFAULT_ICON)),
        "emoji" => Some(match style.p_emoji.as_deref().unwrap_or(DEFAULT_EMOJI).strip_prefix("unicode:") {
            Some(text) => unicode_emoji_mark(text),
            None => style.p_emoji.as_deref().and_then(server_emoji).map_or_else(fallback, |url| image_emoji_mark(&url)),
        }),
        _ => None,
    };
    (None, mark)
}

/// The owl head off gryt.chat's logo, for `gryt-faces`. From Gryt's `GRYT_MARK`.
pub fn gryt_mark() -> &'static Mark {
    static MARK: OnceLock<Mark> = OnceLock::new();
    MARK.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!("../data/gryt_mark.json")).expect("the Gryt mark");
        let text = |k: &str| v[k].as_str().expect("a Gryt mark field").to_string();
        Mark { view_box: text("viewBox"), body: text("body"), clip: Some(text("clip")), mono: false, tint: true }
    })
}

/// `owlMark`: the member's own owl head, cut to a circle like the Gryt mark.
pub fn owl_mark(nickname: &str, worn: Option<&str>) -> Option<Mark> {
    let seed = owl::avatar_seed(nickname)?;
    let options = owl::Options { background: false, ..owl::decode_worn(worn).unwrap_or_default() };
    let svg = owl::svg_with(&seed, 256, &options);
    let body = match svg.find('>') {
        Some(end) if svg.starts_with("<svg") => &svg[end + 1..],
        _ => &svg[..],
    };
    let body = body.trim_end().strip_suffix("</svg>").unwrap_or(body);
    Some(Mark { view_box: "0 0 1024 1024".into(), body: body.into(), clip: Some(CIRCLE.into()), mono: false, tint: true })
}

fn xml(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&apos;").replace('"', "&quot;")
}

/// `unicodeEmojiMark`: drawn in its own colours.
/// `imageEmojiMark`: a server's own emoji, from its picture, in its own colours.
pub fn image_emoji_mark(data_url: &str) -> Mark {
    Mark {
        view_box: "0 0 100 100".into(),
        body: format!("<image href='{}' width='100' height='100' preserveAspectRatio='xMidYMid meet'/>", xml(data_url)),
        clip: None,
        mono: false,
        tint: false,
    }
}

pub fn unicode_emoji_mark(emoji: &str) -> Mark {
    Mark {
        view_box: "0 0 100 100".into(),
        body: format!(
            "<text x='50' y='78' text-anchor='middle' font-size='78' font-family='Apple Color Emoji,Segoe UI Emoji,Noto Color Emoji,sans-serif'>{}</text>",
            xml(emoji)
        ),
        clip: None,
        mono: false,
        tint: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pattern: &str, emoji: Option<&str>) -> CardStyle {
        CardStyle { pattern: pattern.into(), p_emoji: emoji.map(Into::into), ..CardStyle::default() }
    }

    #[test]
    fn each_pattern_draws_with_what_use_pattern_assets_loads() {
        let (tile, mark) = pattern_assets(&with("waves-1", None), "Echo", None);
        assert_eq!(tile.map(|t| t.id.as_str()), Some("waves-1"));
        assert!(mark.is_none());
        assert!(!pattern_assets(&with("gryt-faces", None), "Echo", None).1.unwrap().mono);
        assert!(pattern_assets(&with("my-owl", None), "Echo", None).1.unwrap().body.contains("<"));
        let picked = pattern_assets(&with("emoji", Some("unicode:🦉")), "Echo", None).1.unwrap();
        assert_eq!(picked.body, unicode_emoji_mark("🦉").body);
        let server = pattern_assets(&with("emoji", Some("srv:party")), "Echo", None).1.unwrap();
        assert_eq!(server.body, unicode_emoji_mark("✨").body, "a server emoji falls back to the default");
        let party = |id: &str| (id == "server:party").then(|| "data:image/png;base64,AAAA".to_string());
        let found = pattern_assets_with(&with("emoji", Some("server:party")), "Echo", None, &party).1.unwrap();
        assert_eq!(found.body, "<image href='data:image/png;base64,AAAA' width='100' height='100' preserveAspectRatio='xMidYMid meet'/>");
        assert!(!found.mono && !found.tint);
        let missing = pattern_assets_with(&with("emoji", Some("server:gone")), "Echo", None, &party).1.unwrap();
        assert_eq!(missing.body, unicode_emoji_mark("✨").body);
        let star = pattern_assets(&with("icon", None), "Echo", None).1.unwrap();
        assert_eq!(star.body, crate::card_icons::mark("star").unwrap().body);
        let coffee = CardStyle { p_icon: Some("coffee".into()), ..with("icon", None) };
        assert_eq!(pattern_assets(&coffee, "Echo", None).1.unwrap().body, crate::card_icons::mark("coffee").unwrap().body);
        let gone = CardStyle { p_icon: Some("not-an-icon".into()), ..with("icon", None) };
        assert_eq!(pattern_assets(&gone, "Echo", None).1.unwrap().body, star.body, "a name this build lacks draws the star");
        for none in ["dots", "none", "gradient", "nonsense"] {
            let (tile, mark) = pattern_assets(&with(none, None), "Echo", None);
            assert!(tile.is_none() && mark.is_none(), "{none}");
        }
    }
}
