//! `preprocessSmileys` from `remarkEmoji.ts`: text smileys like `:)` become
//! shortcodes before the Markdown is read. Code spans and fences are left be.

pub use crate::smileys_data::SMILEYS;

pub const TITLE: &str = "Smiley conversion";
pub const TEXT: &str = "Automatically convert text smileys like :) and :D into emoji";
pub const ENABLE_ALL: &str = "Enable All";
pub const DISABLE_ALL: &str = "Disable All";
pub const FOOT: &str = "Click a chip to toggle that conversion on or off. Disabled smileys stay as typed text.";

/// `CATEGORY_ORDER` in `SmileySettings`.
pub const CATEGORIES: &[(&str, &[&str])] = &[
    ("Happy", &["slightly_smiling_face", "smile", "grin", "blush", "smirk", "laughing", "joy", "sweat_smile", "wink"]),
    ("Love", &["kissing_heart", "heart", "broken_heart"]),
    ("Tongue", &["stuck_out_tongue", "stuck_out_tongue_winking_eye", "stuck_out_tongue_closed_eyes"]),
    ("Cool / Halo", &["sunglasses", "innocent"]),
    ("Sad", &["disappointed", "pensive", "cry", "sob", "anguished", "weary"]),
    ("Angry / Evil", &["angry", "rage", "smiling_imp", "imp"]),
    ("Surprised", &["open_mouth", "astonished", "scream"]),
    ("Confused / Neutral", &["confused", "neutral_face", "expressionless", "persevere", "flushed", "dizzy_face", "star_struck"]),
    ("Sealed / Tired", &["zipper_mouth_face", "no_mouth", "sleeping", "tired_face", "skull"]),
    ("Other", &["smiley_cat", "raised_hands", "wave"]),
];

/// `SMILEY_ENTRIES`: each shortcode once, with every smiley that makes it, in
/// the table's order.
pub fn entries() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for (smiley, code) in SMILEYS {
        match out.iter_mut().find(|(c, _)| c == code) {
            Some((_, list)) => {
                if !list.contains(smiley) {
                    list.push(smiley);
                }
            }
            None => out.push((code, vec![smiley])),
        }
    }
    out
}

/// `primarySmiley`: the first one of three characters or fewer.
pub fn primary(shortcode: &str) -> &'static str {
    let list = entries().into_iter().find(|(c, _)| *c == shortcode).map(|(_, l)| l).unwrap_or_default();
    list.iter().find(|s| s.chars().count() <= 3).or(list.first()).copied().unwrap_or("")
}

/// The smileys longest first, which is the order the regex tries them in.
fn by_length() -> &'static [(&'static str, &'static str)] {
    static SORTED: std::sync::OnceLock<Vec<(&str, &str)>> = std::sync::OnceLock::new();
    SORTED.get_or_init(|| {
        let mut v = SMILEYS.to_vec();
        v.sort_by(|a, b| b.0.chars().count().cmp(&a.0.chars().count()).then(a.0.cmp(b.0)));
        v
    })
}

fn edge(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

/// `convertSmileys`: scanned left to right, the longest smiley at each place.
/// One that isn't between whitespace stays as typed, and scanning goes on
/// after it, as `String.replace` does with a match its callback gives back.
fn convert(text: &str, disabled: &[String], out: &mut String) {
    let mut i = 0;
    let mut prev: Option<char> = None;
    while i < text.len() {
        let rest = &text[i..];
        if let Some((smiley, code)) = by_length().iter().find(|(s, _)| rest.starts_with(s)) {
            let after = rest[smiley.len()..].chars().next();
            if edge(prev) && edge(after) && !disabled.iter().any(|d| d == code) {
                out.push(':');
                out.push_str(code);
                out.push(':');
            } else {
                out.push_str(smiley);
            }
            prev = smiley.chars().last();
            i += smiley.len();
            continue;
        }
        let c = rest.chars().next().expect("not at the end");
        out.push(c);
        prev = Some(c);
        i += c.len_utf8();
    }
}

/// Where the code part starting at `i` ends, if one starts there: a fence
/// first, then an inline span, as the split's alternation tries them.
fn code_end(text: &str, i: usize) -> Option<usize> {
    let rest = &text[i..];
    if rest.starts_with("```") {
        if let Some(close) = rest[3..].find("```") {
            return Some(i + 3 + close + 3);
        }
    }
    let body = rest.strip_prefix('`')?;
    let run = body.find(['`', '\n']).unwrap_or(body.len());
    (run > 0 && body[run..].starts_with('`')).then_some(i + 1 + run + 1)
}

pub fn preprocess(content: &str, disabled: &[String]) -> String {
    let mut out = String::with_capacity(content.len());
    let mut plain_from = 0;
    let mut i = 0;
    while i < content.len() {
        if content.as_bytes()[i] == b'`' {
            if let Some(end) = code_end(content, i) {
                convert(&content[plain_from..i], disabled, &mut out);
                out.push_str(&content[i..end]);
                i = end;
                plain_from = end;
                continue;
            }
        }
        i += content[i..].chars().next().map_or(1, char::len_utf8);
    }
    convert(&content[plain_from..], disabled, &mut out);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn primary_is_the_short_one() {
        assert_eq!(super::primary("innocent"), "O:)");
        assert_eq!(super::primary("heart"), "<3");
    }
}
