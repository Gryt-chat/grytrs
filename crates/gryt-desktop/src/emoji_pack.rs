use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

pub static GRYT_EMOJI: AtomicBool = AtomicBool::new(true);
pub const PREFIX: &str = "gryt-emoji:";

static PACK: &[u8] = include_bytes!("../assets/emoji/fluent-color.pack");

struct Index {
    blobs: usize,
    entries: HashMap<&'static str, (usize, usize)>,
    longest: usize,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    assert!(&PACK[..4] == b"GEMJ" && PACK[4] == 1, "emoji pack");
    let count = u32::from_le_bytes(PACK[8..12].try_into().unwrap()) as usize;
    let (mut at, mut entries, mut longest) = (12, HashMap::with_capacity(count), 0);
    let u32_at = |i: usize| u32::from_le_bytes(PACK[i..i + 4].try_into().unwrap()) as usize;
    for _ in 0..count {
        let len = PACK[at] as usize;
        let key = std::str::from_utf8(&PACK[at + 1..at + 1 + len]).expect("emoji key");
        entries.insert(key, (u32_at(at + 1 + len), u32_at(at + 5 + len)));
        longest = longest.max(len);
        at += 9 + len;
    }
    Index { blobs: at, entries, longest }
});

pub fn load(style: Option<&str>) {
    GRYT_EMOJI.store(style != Some("system"), Ordering::Relaxed);
}

pub fn set(on: bool) {
    GRYT_EMOJI.store(on, Ordering::Relaxed);
    crate::user_store_file::set("emojiStyle", if on { "gryt" } else { "system" }.into());
}

pub fn bytes(url: &str) -> Option<&'static [u8]> {
    let (offset, len) = *INDEX.entries.get(url.strip_prefix(PREFIX)?)?;
    PACK.get(INDEX.blobs + offset..INDEX.blobs + offset + len)
}

// In a text, a lone \u{a9} or \u{2122} is a letter; picked as a reaction it's an emoji.
pub fn at_start(text: &str) -> Option<(usize, String)> {
    find(text).filter(|(n, _)| text.chars().next().is_some_and(|c| *n > c.len_utf8() || gryt_core::emoji_props::drawn_alone(c)))
}

fn find(text: &str) -> Option<(usize, String)> {
    if !GRYT_EMOJI.load(Ordering::Relaxed) {
        return None;
    }
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if first.is_ascii() && !matches!(text[1..].chars().next(), Some('\u{fe0f}' | '\u{20e3}')) {
        return None;
    }
    let (mut key, mut best) = (String::from(first), None);
    let mut end = first.len_utf8();
    loop {
        if INDEX.entries.contains_key(key.as_str()) {
            best = Some((end, format!("{PREFIX}{key}")));
        }
        let Some((i, c)) = chars.next() else { break };
        end = i + c.len_utf8();
        if c != '\u{fe0f}' {
            key.push(c);
        }
        if key.len() > INDEX.longest {
            break;
        }
    }
    best
}

pub fn in_pack(text: &str) -> bool {
    find(text).is_some_and(|(n, _)| n == text.len())
}

pub fn picture(text: &str, size: f32, cx: &mut gpui::App) -> Option<gpui::AnyElement> {
    use gpui::{px, IntoElement, StyledImage, Styled};
    let (_, url) = find(text).filter(|(n, _)| *n == text.len())?;
    let image = crate::chat::emoji_picture(&url, cx)?;
    Some(gpui::img(image).flex_none().size(px(size)).object_fit(gpui::ObjectFit::Contain).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_missing_emoji_cross_is_in_the_pack() {
        assert!(in_pack("\u{274c}"));
    }

    #[test]
    fn finds_toned_joined_keycap_and_flag_emoji() {
        assert_eq!(at_start("😊 hi").map(|(n, _)| n), Some("😊".len()));
        assert_eq!(at_start("👋🏽!").map(|(n, _)| n), Some("👋🏽".len()));
        assert_eq!(at_start("🧑‍💻 x").map(|(n, _)| n), Some("🧑‍💻".len()));
        assert_eq!(at_start("❤️ x").map(|(n, u)| (n, u)), Some(("❤️".len(), format!("{PREFIX}❤"))));
        assert_eq!(at_start("1️⃣").map(|(n, _)| n), Some("1️⃣".len()));
        assert_eq!(at_start("🇳🇴🇸🇪").map(|(n, u)| (n, u)), Some(("🇳🇴".len(), format!("{PREFIX}🇳🇴"))));
        assert_eq!(at_start("🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f} x").map(|(n, _)| n), Some(28));
        assert_eq!(at_start("🏴 x").map(|(n, _)| n), Some("🏴".len()));
        assert_eq!(at_start("hello"), None);
        for letters in ["\u{a9} 2026", "\u{2122}", "\u{2194} x", "1"] {
            assert_eq!(at_start(letters), None, "{letters}");
        }
        assert_eq!(at_start("\u{a9}\u{fe0f} x").map(|(n, _)| n), Some(5));
        assert!(in_pack("\u{2764}") && at_start("\u{26a1}").is_some());
        assert!(bytes(&at_start("🔥").unwrap().1).is_some_and(|b| &b[4..8] == b"ftyp"));
    }
}
