//! `CardSettings` and `MemberCardEditor`'s colour half: what Save sends, and the wording.

use serde_json::{json, Value};

use crate::card_style::{for_wire, CardProfile, CardStyle, Fade, Fill};

pub const TITLE: &str = "Edit my card";
pub const PAGE_TEXT: &str = "The card people see when they hover your name. It's the same on every server you're on.";
pub const OPEN_TEXT: &str = "Colours, patterns, banner, bio and styles, with your card beside you the whole time.";
pub const OPEN_EDITOR: &str = "Open the card editor";
pub const NOT_SAVED: &str = "Not saved yet";
pub const COPY_LINK: &str = "Copy link";
pub const COPIED: &str = "Copied";
pub const PASTE_LINK: &str = "Paste link";
pub const UNDO: &str = "Undo changes";
pub const SAVE: &str = "Save";
pub const CLOSE: &str = "Close";
pub const SURPRISE: &str = "Surprise me";
pub const SAVED: &str = "Card saved";
pub const NO_CARD_COPIED: &str = "There's no card in what you copied. Copy a card link first.";
pub const COLOUR_PANE: &str = "Colour";
pub const ABOUT_PANE: &str = "About you";

pub const CARD_COLOUR: (&str, &str) = ("Card colour", "The owl's colour to start with. The text and buttons are worked out from it, so small text stays readable.");
pub const FILLS: (&str, &str) = ("Colour fills", "The whole card, or only the banner.");
pub const FADE: (&str, &str) = ("Banner fade", "Fade the bottom of the banner into the card, all of it, or not at all.");
pub const HEIGHT: (&str, &str) = ("Banner height", "Tall shows more of your picture or pattern. With neither, the banner is short anyway.");
pub const OUTLINE: (&str, &str) = ("Outline", "The line around the card. None at 0.");
pub const PRONOUNS: (&str, &str, &str) = ("Pronouns", "Shown under your name.", "she/her, they/them\u{2026}");
pub const STATUS: (&str, &str, &str) = ("Status line", "Shown in the band on your card when you aren't playing anything.", "Around tonight for co-op.");
pub const BIO_PLACEHOLDER: &str = "Mostly on after nine.";

pub fn bio_text() -> String {
    format!("A line or two about you. Up to {} characters.", crate::card_style::BIO_MAX)
}

/// `START`: the colours a Solid or Gradient pick starts from.
pub const START: (&str, &str, i64) = ("#7c5cff", "#ff7a59", 135);

/// `cardUpdatePayload`: null clears a field, and the plain card goes as a choice.
pub fn payload(card: &CardProfile) -> Value {
    json!({
        "cardStyle": for_wire(&card.card_style).unwrap_or_else(|| json!({ "plain": true })),
        "bio": card.bio,
        "pronouns": card.pronouns,
        "statusLine": card.status_line,
    })
}

/// `colourOf`: switching the fill keeps the picks for when it comes back.
pub fn with_fill(style: &CardStyle, fill: Fill, picks: &(String, String, i64)) -> CardStyle {
    let mut next = style.clone();
    next.fill = fill;
    match fill {
        Fill::Owl => {
            next.c1 = None;
            next.c2 = None;
        }
        Fill::Solid => {
            next.c1 = Some(picks.0.clone());
            next.c2 = Some(picks.0.clone());
            next.angle = picks.2;
        }
        Fill::Gradient => {
            next.c1 = Some(picks.0.clone());
            next.c2 = Some(picks.1.clone());
            next.angle = picks.2;
        }
    }
    next
}

/// A `#rrggbb` typed by hand, lower-cased, or None.
pub fn hex_input(text: &str) -> Option<String> {
    let t = text.trim().trim_start_matches('#');
    (t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", t.to_ascii_lowercase()))
}

pub fn fade_value(f: Fade) -> &'static str {
    match f {
        Fade::Bottom => "bottom",
        Fade::Banner => "banner",
        Fade::None => "none",
    }
}

pub const FADES: [(&str, &str); 3] = [("bottom", "Bottom"), ("banner", "Whole banner"), ("none", "No fade")];
pub const FILL_CHOICES: [(&str, &str); 2] = [("card", "The whole card"), ("banner", "The banner")];
pub const HEIGHTS: [(&str, &str); 2] = [("tall", "Tall"), ("short", "Short")];

/// The link `CopyCardLink` copies.
pub fn link(style: &CardStyle) -> String {
    let code = crate::card_style::encode(style);
    if code.is_empty() { "https://ui.gryt.chat/card".into() } else { format!("https://ui.gryt.chat/card?{code}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plain_card_is_sent_as_a_choice() {
        let card = CardProfile::default();
        assert_eq!(payload(&card), json!({ "cardStyle": { "plain": true }, "bio": null, "pronouns": null, "statusLine": null }));
    }

    #[test]
    fn switching_fill_keeps_the_picks() {
        let picks = ("#112233".to_string(), "#445566".to_string(), 90);
        let solid = with_fill(&CardStyle::default(), Fill::Solid, &picks);
        assert_eq!((solid.c1.as_deref(), solid.c2.as_deref()), (Some("#112233"), Some("#112233")));
        let grad = with_fill(&solid, Fill::Gradient, &picks);
        assert_eq!((grad.c2.as_deref(), grad.angle), (Some("#445566"), 90));
        let owl = with_fill(&grad, Fill::Owl, &picks);
        assert_eq!(owl.c1, None);
        assert_eq!(hex_input(" #AbCdEf "), Some("#abcdef".into()));
        assert_eq!(hex_input("#abc"), None);
    }
}
