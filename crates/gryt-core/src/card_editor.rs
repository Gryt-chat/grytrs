//! `CardSettings` and `MemberCardEditor`'s colour half: what Save sends, and the wording.

use serde_json::{json, Value};

use crate::card_style::{for_wire, CardProfile, CardStyle, Fade, Fill};

pub const TITLE: &str = "Edit my card";
pub const PAGE_TEXT: &str = "The card people see when they hover your name. It's the same on every server you're on.";
pub const OPEN_TEXT: &str = "Colours, patterns, banner, bio and styles, with your card beside you the whole time.";
/// Over `RowPreview`, which `uppercase` sets in capitals.
pub const IN_MEMBER_LIST: &str = "In the member list";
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

pub const PATTERN_PANE: &str = "Pattern";
pub const PATTERN: (&str, &str) = ("Pattern", "Drawn from the colour, so there's nothing to upload.");
pub const PATTERN_COVERS: (&str, &str) = ("Pattern covers", "Just the banner, or the whole card behind everything.");
pub const COVERS: [(&str, &str); 2] = [("banner", "The banner"), ("card", "The whole card")];
pub const CUSTOMISE: (&str, &str) = ("Customise pattern", "Size, turn, strength and colour. The strength is turned down if it would make small text hard to read.");
pub const SELECTED: &str = "Selected: ";
pub const USE_CARDS_OWN: &str = "Use the card’s own";
pub const SHUFFLE: &str = "Shuffle";
pub const RESET: &str = "Reset";

/// `PATTERN_GROUPS`, in the order Edit my card lists them.
pub const PATTERN_GROUPS: [&str; 7] = ["Classic", "Gryt", "Lines", "Waves", "Grids", "Shapes", "Decorative"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternKind {
    None,
    Base,
    Svg,
    Scatter,
    Tile,
}

/// `CARD_PATTERNS`: id, name, group and kind, the built-ins first and then every tile.
pub fn patterns() -> Vec<(&'static str, &'static str, &'static str, PatternKind)> {
    use PatternKind::*;
    let mut all = vec![
        ("none", "None", "Classic", None),
        ("gradient", "Gradient", "Classic", Base),
        ("dots", "Dots", "Classic", Svg),
        ("contours", "Contours", "Classic", Svg),
        ("weave", "Weave", "Classic", Svg),
        ("dusk", "Dusk", "Classic", Base),
        ("gryt-faces", "Gryt faces", "Gryt", Scatter),
        ("my-owl", "My owl", "Gryt", Scatter),
        ("icon", "An icon", "Gryt", Scatter),
        ("emoji", "An emoji", "Gryt", Scatter),
    ];
    all.extend(crate::card_patterns_data::TILES.iter().map(|(id, name, group)| (*id, *name, *group, Tile)));
    all
}

/// `cardPattern`: an id this build doesn't know reads as None.
pub fn pattern(id: &str) -> (&'static str, &'static str, &'static str, PatternKind) {
    patterns().into_iter().find(|p| p.0 == id).unwrap_or(("none", "None", "Classic", PatternKind::None))
}

/// `isTunable`: size, turn and strength only mean something for lines, tiles and marks.
pub fn is_tunable(id: &str) -> bool {
    matches!(pattern(id).3, PatternKind::Svg | PatternKind::Tile | PatternKind::Scatter)
}

pub fn fade_label(fade: &str) -> &'static str {
    match fade {
        "top" => "Fade to the top",
        "bottom" => "Fade to the bottom",
        "left" => "Fade to the left",
        "right" => "Fade to the right",
        "radial" => "Fade to the edges",
        _ => "No fade",
    }
}

/// `Held at N%`: the strength asked for is over what keeps small text readable.
pub fn held_line(strength: i64) -> String {
    format!("Held at {strength}% so the small text on your card stays readable.")
}

pub const BANNER: &str = "Banner";
pub const UPLOAD_BANNER: &str = "Upload a banner";
pub const CHANGE_BANNER: &str = "Change banner";
pub const REMOVE_BANNER: &str = "Remove banner";

/// `emojiLabel` in `Choose emoji · ✨`: the character, or `server emoji` for one of a server's own.
pub fn choose_emoji(picked: Option<&str>) -> String {
    let label = match picked {
        Some(p) => p.strip_prefix("unicode:").unwrap_or("server emoji"),
        None => &crate::card_marks::DEFAULT_EMOJI["unicode:".len()..],
    };
    format!("Choose emoji \u{b7} {label}")
}

pub const WITH_A_GAME: &str = "With a game";
pub const LIGHT_APP: &str = "Light app";
pub const DARK_APP: &str = "Dark app";
pub const SHOW_YOUR_GAME: &str = "Show your game";

/// `SAMPLE_GAME`: the preview's game when you aren't playing one, so the band can be seen.
/// `started` is when the app started, as Gryt takes it when the module loads.
pub fn sample_game(started: i64) -> crate::activity::RichActivity {
    crate::activity::RichActivity {
        kind: "playing".into(),
        name: "Minecraft".into(),
        app_id: Some("1402418491272986635".into()),
        details: Some("Harbourtown SMP".into()),
        state: Some("Survival".into()),
        party: Some(crate::activity::Party { size: 2, max: Some(8) }),
        started_at: Some(started - (23 * 60 + 41) * 1000),
        ..Default::default()
    }
}

/// `BannerCropDialog`.
pub const CROP_TITLE: &str = "Frame your banner";
pub const CROP_TEXT: &str = "Drag to move it, scroll or pinch to zoom. The box is exactly what your card shows.";
pub const ZOOM: &str = "Zoom";
pub const CANCEL: &str = "Cancel";
pub const USE_THIS: &str = "Use this";
pub const CANT_OPEN: &str = "Couldn't open that picture";
pub const CANT_CROP: &str = "Couldn't crop the banner";

/// The Banner group's line: every server you're on, or only the ones that let you upload.
pub fn banner_text(hosts: usize, connected: usize) -> String {
    if hosts == connected {
        "A picture across the top of your card. Everywhere else your pattern shows instead.".into()
    } else {
        format!("A picture across the top of your card, on the {hosts} of your servers that let you upload. The others show your pattern.")
    }
}

/// `bannerHint`: whether a video banner can go up, by how many of the banner's servers take one.
pub fn banner_hint(video_hosts: usize, hosts: usize) -> String {
    if video_hosts == 0 {
        "Pictures only: none of your servers takes a video banner.".into()
    } else if video_hosts < hosts {
        format!("A video banner goes to the {video_hosts} of your servers that take one. The others keep the banner they have.")
    } else {
        "A picture or a short video. A video plays silently, up to ten seconds.".into()
    }
}

/// `mayUpload`: `upload_banner_image`, or the avatar's where a server has no banner permission
/// of its own. A server that hasn't said what you hold is left out.
pub fn may_upload_banner(catalogue: &[String], permissions: Option<&[String]>) -> bool {
    let Some(held) = permissions else { return false };
    if held.iter().any(|p| p == "upload_banner_image") {
        return true;
    }
    !catalogue.iter().any(|p| p == "upload_banner_image") && held.iter().any(|p| p == "upload_avatar_image")
}

/// `sendBanner`'s error: a server with no banner route, or what it said.
pub fn banner_error(status: u16, body: &[u8]) -> String {
    if status == 404 {
        return "this server can't take a banner yet".into();
    }
    let text = String::from_utf8_lossy(body).trim().to_string();
    if text.is_empty() { format!("HTTP {status}") } else { text }
}

pub fn banner_failed(uploading: bool, why: &str) -> String {
    format!("Couldn't {} the banner: {why}", if uploading { "upload" } else { "remove" })
}

pub fn saved_but_refused(failed: usize) -> String {
    format!("Card saved, but {failed} server{} refused the banner", if failed > 1 { "s" } else { "" })
}

pub const FROM_BANNER: (&str, &str) = ("From your banner", "Colour the card to match the picture. The first is where the banner meets the card.");
pub const BOTTOM_EDGE: &str = "Bottom edge";
pub const PATTERN_SITS: (&str, &str) = ("Pattern sits", "Over your banner picture, or behind it so the picture covers it.");
pub const SITS: [(&str, &str); 2] = [("behind", "Behind the banner"), ("front", "In front of the banner")];

/// A banner swatch: the bottom edge, then the palette. A flat bottom edge needs only the short
/// fade, and anything else is faded all the way down.
pub fn banner_swatches(read: &crate::banner_colours::BannerColours) -> Vec<(String, Fade)> {
    let mut out = vec![(read.bottom.clone(), if read.flat { Fade::Bottom } else { Fade::Banner })];
    out.extend(read.palette.iter().map(|hex| (hex.clone(), Fade::Banner)));
    out
}

pub const FROM_AVATAR: (&str, &str) = ("From your avatar", "Colour the card to match your picture.");

/// `avatarSwatches`: the picture's palette, or its bottom edge when nothing in it stands apart.
pub fn avatar_swatches(read: &crate::banner_colours::BannerColours) -> Vec<String> {
    if read.palette.is_empty() { vec![read.bottom.clone()] } else { read.palette.clone() }
}

/// A swatch from a picture: a solid card in that colour, filling the whole card.
pub fn in_colour(style: &CardStyle, hex: &str) -> CardStyle {
    let mut next = style.clone();
    next.fill = Fill::Solid;
    next.c1 = Some(hex.into());
    next.c2 = Some(hex.into());
    next.colours_banner = false;
    next
}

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
    fn the_catalogue_reads_as_cardpattern() {
        let all = patterns();
        assert_eq!(all.len(), 10 + crate::card_patterns_data::TILES.len());
        assert_eq!(pattern("contours").1, "Contours");
        assert_eq!(pattern("nope").0, "none");
        assert!(is_tunable("dots") && is_tunable("waves-1") && is_tunable("my-owl"));
        assert!(!is_tunable("gradient") && !is_tunable("none"));
        assert!(all.iter().all(|p| PATTERN_GROUPS.contains(&p.2)));
    }

    #[test]
    fn the_banner_goes_where_you_may_upload() {
        let s = |v: &[&str]| v.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert!(!may_upload_banner(&s(&["upload_banner_image"]), None));
        assert!(may_upload_banner(&s(&["upload_banner_image"]), Some(&s(&["upload_banner_image"]))));
        assert!(!may_upload_banner(&s(&["upload_banner_image", "upload_avatar_image"]), Some(&s(&["upload_avatar_image"]))));
        assert!(may_upload_banner(&s(&["upload_avatar_image"]), Some(&s(&["upload_avatar_image"]))));
        assert_eq!(banner_error(404, b"x"), "this server can't take a banner yet");
        assert_eq!(banner_error(413, b""), "HTTP 413");
        assert_eq!(saved_but_refused(1), "Card saved, but 1 server refused the banner");
        assert_eq!(banner_hint(0, 2), "Pictures only: none of your servers takes a video banner.");
        assert_eq!(banner_hint(1, 3), "A video banner goes to the 1 of your servers that take one. The others keep the banner they have.");
        assert!(banner_hint(2, 2).starts_with("A picture or a short video."));
        assert_eq!(banner_text(2, 3), "A picture across the top of your card, on the 2 of your servers that let you upload. The others show your pattern.");
    }

    #[test]
    fn a_flat_banner_edge_keeps_the_short_fade() {
        use crate::banner_colours::BannerColours;
        let flat = BannerColours { bottom: "#102030".into(), flat: true, palette: vec!["#ff0000".into()] };
        assert_eq!(banner_swatches(&flat), vec![("#102030".to_string(), Fade::Bottom), ("#ff0000".to_string(), Fade::Banner)]);
        let busy = BannerColours { flat: false, ..flat };
        assert_eq!(banner_swatches(&busy)[0].1, Fade::Banner);
    }

    #[test]
    fn the_emoji_button_names_the_pick() {
        assert_eq!(choose_emoji(None), "Choose emoji \u{b7} \u{2728}");
        assert_eq!(choose_emoji(Some("unicode:\u{1f989}")), "Choose emoji \u{b7} \u{1f989}");
        assert_eq!(choose_emoji(Some("server:party")), "Choose emoji \u{b7} server emoji");
    }

    #[test]
    fn a_picture_with_no_palette_offers_its_edge() {
        use crate::banner_colours::BannerColours;
        let flat = BannerColours { bottom: "#102030".into(), flat: true, palette: vec![] };
        assert_eq!(avatar_swatches(&flat), vec!["#102030".to_string()]);
        let busy = BannerColours { bottom: "#102030".into(), flat: false, palette: vec!["#ff0000".into(), "#00ff00".into()] };
        assert_eq!(avatar_swatches(&busy), vec!["#ff0000".to_string(), "#00ff00".to_string()]);
        let mut banner = CardStyle::default();
        banner.colours_banner = true;
        let next = in_colour(&banner, "#ff0000");
        assert_eq!((next.fill, next.c1.as_deref(), next.c2.as_deref(), next.colours_banner), (Fill::Solid, Some("#ff0000"), Some("#ff0000"), false));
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
