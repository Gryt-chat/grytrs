use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
use serde_json::{json, Value};

use crate::card_style::{for_wire, CardProfile, CardStyle, Fade, Fill};

pub const TITLE: Msg = msg("Edit my card");
pub const PAGE_TEXT: Msg = msg("The card people see when they hover your name. It's the same on every server you're on.");
pub const OPEN_TEXT: Msg = msg("Colours, patterns, banner, bio and styles, with your card beside you the whole time.");
pub const IN_MEMBER_LIST: Msg = msg("In the member list");
pub const OPEN_EDITOR: Msg = msg("Open the card editor");
pub const NOT_SAVED: Msg = msg("Not saved yet");
pub const COPY_LINK: Msg = msg("Copy link");
pub const COPIED: Msg = msg("Copied");
pub const PASTE_LINK: Msg = msg("Paste link");
pub const UNDO: Msg = msg("Undo changes");
pub const SAVE: Msg = msg("Save");
pub const CLOSE: Msg = msg("Close");
pub const SURPRISE: Msg = msg("Surprise me");
pub const SAVED: Msg = msg("Card saved");
pub const NO_CARD_COPIED: Msg = msg("There's no card in what you copied. Copy a card link first.");
pub const COLOUR_PANE: Msg = msg("Colour");
pub const ABOUT_PANE: Msg = msg("About you");

pub const CARD_COLOUR: (Msg, Msg) = (msg("Card colour"), msg("The owl's colour to start with. The text and buttons are worked out from it, so small text stays readable."));
pub const FILLS: (Msg, Msg) = (msg("Colour fills"), msg("The whole card, or only the banner."));
pub const FADE: (Msg, Msg) = (msg("Banner fade"), msg("Fade the bottom of the banner into the card, all of it, or not at all."));
pub const HEIGHT: (Msg, Msg) = (msg("Banner height"), msg("Tall shows more of your picture or pattern. With neither, the banner is short anyway."));
pub const OUTLINE: (Msg, Msg) = (msg("Outline"), msg("The line around the card. None at 0."));
pub const PRONOUNS: (Msg, Msg, &str) = (msg("Pronouns"), msg("Shown under your name."), "she/her, they/them\u{2026}");
pub const STATUS: (Msg, Msg, Msg) = (msg("Status line"), msg("Shown in the band on your card when you aren't playing anything."), msg("Around tonight for co-op."));
pub const BIO_PLACEHOLDER: Msg = msg("Mostly on after nine.");

pub fn bio_text() -> String {
    trf!("A line or two about you. Up to {max} characters.", max = crate::card_style::BIO_MAX)
}

pub const START: (&str, &str, i64) = ("#7c5cff", "#ff7a59", 135);

pub fn payload(card: &CardProfile) -> Value {
    json!({
        "cardStyle": for_wire(&card.card_style).unwrap_or_else(|| json!({ "plain": true })),
        "bio": card.bio,
        "pronouns": card.pronouns,
        "statusLine": card.status_line,
    })
}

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

pub const FADES: [(&str, Msg); 3] = [("bottom", msg("Bottom")), ("banner", msg("Whole banner")), ("none", msg("No fade"))];
pub const FILL_CHOICES: [(&str, Msg); 2] = [("card", msg("The whole card")), ("banner", msg("The banner"))];
pub const HEIGHTS: [(&str, Msg); 2] = [("tall", msg("Tall")), ("short", msg("Short"))];

pub const PATTERN_PANE: Msg = msg("Pattern");
pub const PATTERN: (Msg, Msg) = (msg("Pattern"), msg("Drawn from the colour, so there's nothing to upload."));
pub const PATTERN_COVERS: (Msg, Msg) = (msg("Pattern covers"), msg("Just the banner, or the whole card behind everything."));
pub const COVERS: [(&str, Msg); 2] = [("banner", msg("The banner")), ("card", msg("The whole card"))];
pub const CUSTOMISE: (Msg, Msg) = (msg("Customise pattern"), msg("Size, turn, strength and colour. The strength is turned down if it would make small text hard to read."));
pub const SELECTED: Msg = msg("Selected: {name}");
pub const USE_CARDS_OWN: Msg = msg("Use the card’s own");
pub const SHUFFLE: Msg = msg("Shuffle");
pub const RESET: Msg = msg("Reset");

pub const PATTERN_GROUPS: [Msg; 7] = [msg("Classic"), msg("Gryt"), msg("Lines"), msg("Waves"), msg("Grids"), msg("Shapes"), msg("Decorative")];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternKind {
    None,
    Base,
    Svg,
    Scatter,
    Tile,
}

pub fn patterns() -> Vec<(&'static str, &'static str, &'static str, PatternKind)> {
    use PatternKind::*;
    let mut all = vec![
        ("none", tr("None"), tr("Classic"), None),
        ("gradient", tr("Gradient"), tr("Classic"), Base),
        ("dots", tr("Dots"), tr("Classic"), Svg),
        ("contours", tr("Contours"), tr("Classic"), Svg),
        ("weave", tr("Weave"), tr("Classic"), Svg),
        ("dusk", tr("Dusk"), tr("Classic"), Base),
        ("gryt-faces", tr("Gryt faces"), "Gryt", Scatter),
        ("my-owl", tr("My owl"), "Gryt", Scatter),
        ("icon", tr("An icon"), "Gryt", Scatter),
        ("emoji", tr("An emoji"), "Gryt", Scatter),
    ];
    all.extend(crate::card_patterns_data::TILES.iter().map(|(id, name, group)| (*id, *name, *group, Tile)));
    all
}

pub fn pattern(id: &str) -> (&'static str, &'static str, &'static str, PatternKind) {
    patterns().into_iter().find(|p| p.0 == id).unwrap_or(("none", tr("None"), tr("Classic"), PatternKind::None))
}

pub fn is_tunable(id: &str) -> bool {
    matches!(pattern(id).3, PatternKind::Svg | PatternKind::Tile | PatternKind::Scatter)
}

pub fn fade_label(fade: &str) -> &'static str {
    match fade {
        "top" => tr("Fade to the top"),
        "bottom" => tr("Fade to the bottom"),
        "left" => tr("Fade to the left"),
        "right" => tr("Fade to the right"),
        "radial" => tr("Fade to the edges"),
        _ => tr("No fade"),
    }
}

pub fn held_line(strength: i64) -> String {
    trf!("Held at {percent}% so the small text on your card stays readable.", percent = strength)
}

pub const BANNER: Msg = msg("Banner");
pub const UPLOAD_BANNER: Msg = msg("Upload a banner");
pub const CHANGE_BANNER: Msg = msg("Change banner");
pub const REMOVE_BANNER: Msg = msg("Remove banner");

pub fn choose_emoji(picked: Option<&str>) -> String {
    let label = match picked {
        Some(p) => p.strip_prefix("unicode:").unwrap_or("server emoji"),
        None => &crate::card_marks::DEFAULT_EMOJI["unicode:".len()..],
    };
    trf!("Choose emoji \u{b7} {name}", name = label)
}

pub const WITH_A_GAME: Msg = msg("With a game");
pub const LIGHT_APP: Msg = msg("Light app");
pub const DARK_APP: Msg = msg("Dark app");
pub const SHOW_YOUR_GAME: Msg = msg("Show your game");

pub fn sample_game(started: i64) -> crate::activity::RichActivity {
    crate::activity::RichActivity {
        kind: "playing".into(),
        name: tr("Minecraft").into(),
        app_id: Some("1402418491272986635".into()),
        details: Some(tr("Harbourtown SMP").into()),
        state: Some(tr("Survival").into()),
        party: Some(crate::activity::Party { size: 2, max: Some(8) }),
        started_at: Some(started - (23 * 60 + 41) * 1000),
        ..Default::default()
    }
}

pub const CROP_TITLE: Msg = msg("Frame your banner");
pub const CROP_TEXT: Msg = msg("Drag to move it, scroll or pinch to zoom. The box is exactly what your card shows.");
pub const ZOOM: Msg = msg("Zoom");
pub const CANCEL: Msg = msg("Cancel");
pub const USE_THIS: Msg = msg("Use this");
pub const CANT_OPEN: Msg = msg("Couldn't open that picture");
pub const CANT_CROP: Msg = msg("Couldn't crop the banner");

pub fn banner_text(hosts: usize, connected: usize) -> String {
    if hosts == connected {
        tr("A picture across the top of your card. Everywhere else your pattern shows instead.").into()
    } else {
        trf!("A picture across the top of your card, on the {servers} of your servers that let you upload. The others show your pattern.", servers = hosts)
    }
}

pub fn banner_hint(video_hosts: usize, hosts: usize) -> String {
    if video_hosts == 0 {
        tr("Pictures only: none of your servers takes a video banner.").into()
    } else if video_hosts < hosts {
        trf!("A video banner goes to the {servers} of your servers that take one. The others keep the banner they have.", servers = video_hosts)
    } else {
        tr("A picture or a short video. A video plays silently, up to ten seconds.").into()
    }
}

pub fn may_upload_banner(catalogue: &[String], permissions: Option<&[String]>) -> bool {
    let Some(held) = permissions else { return false };
    if held.iter().any(|p| p == "upload_banner_image") {
        return true;
    }
    !catalogue.iter().any(|p| p == "upload_banner_image") && held.iter().any(|p| p == "upload_avatar_image")
}

pub fn banner_error(status: u16, body: &[u8]) -> String {
    if status == 404 {
        return tr("this server can't take a banner yet").into();
    }
    let message = serde_json::from_slice::<Value>(body).ok().and_then(|v| Some(crate::lang::server(v.get("message")?.as_str()?.trim())));
    message.filter(|m| !m.is_empty()).unwrap_or_else(|| trf!("the server refused it (HTTP {status})", status))
}

pub fn banner_failed(uploading: bool, why: &str) -> String {
    if uploading { trf!("Couldn't upload the banner: {why}", why) } else { trf!("Couldn't remove the banner: {why}", why) }
}

pub fn saved_but_refused(failed: usize) -> String {
    trn!(failed, "Card saved, but {count} server refused the banner", "Card saved, but {count} servers refused the banner")
}

pub const FROM_BANNER: (Msg, Msg) = (msg("From your banner"), msg("Colour the card to match the picture. The first is where the banner meets the card."));
pub const BOTTOM_EDGE: Msg = msg("Bottom edge");
pub const PATTERN_SITS: (Msg, Msg) = (msg("Pattern sits"), msg("Over your banner picture, or behind it so the picture covers it."));
pub const SITS: [(&str, Msg); 2] = [("behind", msg("Behind the banner")), ("front", msg("In front of the banner"))];

pub fn banner_swatches(read: &crate::banner_colours::BannerColours) -> Vec<(String, Fade)> {
    let mut out = vec![(read.bottom.clone(), if read.flat { Fade::Bottom } else { Fade::Banner })];
    out.extend(read.palette.iter().map(|hex| (hex.clone(), Fade::Banner)));
    out
}

pub const FROM_AVATAR: (Msg, Msg) = (msg("From your avatar"), msg("Colour the card to match your picture."));

pub fn avatar_swatches(read: &crate::banner_colours::BannerColours) -> Vec<String> {
    if read.palette.is_empty() { vec![read.bottom.clone()] } else { read.palette.clone() }
}

pub fn in_colour(style: &CardStyle, hex: &str) -> CardStyle {
    let mut next = style.clone();
    next.fill = Fill::Solid;
    next.c1 = Some(hex.into());
    next.c2 = Some(hex.into());
    next.colours_banner = false;
    next
}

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
        assert!(all.iter().all(|p| PATTERN_GROUPS.iter().any(|g| *g == p.2)));
    }

    #[test]
    fn the_banner_goes_where_you_may_upload() {
        let s = |v: &[&str]| v.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert!(!may_upload_banner(&s(&["upload_banner_image"]), None));
        assert!(may_upload_banner(&s(&["upload_banner_image"]), Some(&s(&["upload_banner_image"]))));
        assert!(!may_upload_banner(&s(&["upload_banner_image", "upload_avatar_image"]), Some(&s(&["upload_avatar_image"]))));
        assert!(may_upload_banner(&s(&["upload_avatar_image"]), Some(&s(&["upload_avatar_image"]))));
        assert_eq!(banner_error(404, b"x"), "this server can't take a banner yet");
        assert_eq!(banner_error(413, b""), "the server refused it (HTTP 413)");
        assert_eq!(banner_error(400, br#"{"error":"invalid_file","message":"A banner can't be an SVG."}"#), "A banner can't be an SVG.");
        assert_eq!(banner_error(400, br#"{"error":"invalid_upload"}"#), "the server refused it (HTTP 400)");
        assert_eq!(banner_error(502, b"<html>Bad gateway</html>"), "the server refused it (HTTP 502)");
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
