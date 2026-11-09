//! `@gryt/ui`'s `memberCard/marks.ts` and `grytMark.ts`: the marks a scatter
//! pattern strews. An image emoji needs a fetch, so it isn't here.

use crate::card_pattern::Mark;
use crate::owl;
use std::sync::OnceLock;

/// The emoji a card with the emoji pattern and no pick of its own strews.
pub const DEFAULT_EMOJI: &str = "unicode:✨";

const CIRCLE: &str = "<circle cx='512' cy='512' r='512'/>";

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
