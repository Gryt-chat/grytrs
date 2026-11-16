//! `ForumTagsField`'s rules: what a typed name becomes, and when it is
//! refused.

use serde::{Deserialize, Serialize};

/// A forum's tag palette is capped. Forty is what the field allows.
pub const MAX_TAGS: usize = 40;

/// And one name is cut at forty characters, twice: once as it is typed and
/// once in the slug.
pub const MAX_NAME: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// `slugifyTag`: lowercased, anything but a letter or a digit folded to a
/// dash, the runs squeezed, the ends trimmed, cut at forty.
///
/// The TypeScript falls back to `tag-<random>` for a name that leaves
/// nothing. That is a name nobody typed, so this answers None and the caller
/// decides.
pub fn slug(name: &str) -> Option<String> {
    let folded: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let mut out = String::with_capacity(folded.len());
    let mut run = false;
    for ch in folded.trim_matches('-').chars() {
        if ch == '-' {
            if run {
                continue;
            }
            run = true;
        } else {
            run = false;
        }
        out.push(ch);
    }
    let out: String = out.chars().take(MAX_NAME).collect();
    (!out.is_empty()).then_some(out)
}

/// What happens when somebody presses Enter in the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    /// Nothing typed, or the palette is full, or that slug is already there.
    /// All three clear the field and change nothing.
    Nothing,
    Tag(Tag),
}

/// `add()`. A duplicate and a full palette both clear the draft silently,
/// which is what the field does rather than saying no.
pub fn add(tags: &[Tag], typed: &str) -> Added {
    let name: String = typed.trim().chars().take(MAX_NAME).collect();
    if name.is_empty() {
        return Added::Nothing;
    }
    let Some(id) = slug(&name) else {
        return Added::Nothing;
    };
    if tags.len() >= MAX_TAGS || tags.iter().any(|t| t.id == id) {
        return Added::Nothing;
    }
    Added::Tag(Tag { id, name, emoji: None, color: None })
}

/// The chip's own label: the emoji, a space, then the name.
pub fn chip_label(tag: &Tag) -> String {
    match tag.emoji.as_deref().filter(|e| !e.is_empty()) {
        Some(emoji) => format!("{emoji} {}", tag.name),
        None => tag.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(id: &str) -> Tag {
        Tag { id: id.into(), name: id.into(), emoji: None, color: None }
    }

    #[test]
    fn a_name_becomes_a_slug() {
        assert_eq!(slug("Linux"), Some("linux".into()));
        assert_eq!(slug("macOS  Sonoma!"), Some("macos-sonoma".into()));
        assert_eq!(slug("  --Voice--  "), Some("voice".into()));
        assert_eq!(slug("!!!"), None, "nothing left to call it");
        assert_eq!(slug(&"x".repeat(60)).expect("a slug").len(), 40);
    }

    #[test]
    fn adding_refuses_quietly() {
        assert_eq!(add(&[], "  "), Added::Nothing);
        assert_eq!(add(&[tag("linux")], "Linux"), Added::Nothing, "already there");
        let full: Vec<Tag> = (0..MAX_TAGS).map(|n| tag(&format!("t{n}"))).collect();
        assert_eq!(add(&full, "One more"), Added::Nothing, "forty is the lot");
    }

    #[test]
    fn a_new_tag_keeps_what_was_typed_as_its_name() {
        let Added::Tag(t) = add(&[], "  macOS Sonoma  ") else {
            panic!("a tag");
        };
        assert_eq!(t.name, "macOS Sonoma", "trimmed, not folded");
        assert_eq!(t.id, "macos-sonoma");
        assert_eq!(t.emoji, None);
    }

    #[test]
    fn a_long_name_is_cut_before_it_is_slugged() {
        let Added::Tag(t) = add(&[], &"ab".repeat(40)) else {
            panic!("a tag");
        };
        assert_eq!(t.name.len(), 40);
        assert_eq!(t.id.len(), 40);
    }

    #[test]
    fn an_emoji_goes_before_the_name() {
        let mut t = tag("linux");
        assert_eq!(chip_label(&t), "linux");
        t.emoji = Some("\u{1f427}".into());
        assert_eq!(chip_label(&t), "\u{1f427} linux");
        t.emoji = Some(String::new());
        assert_eq!(chip_label(&t), "linux", "empty is no emoji");
    }
}
