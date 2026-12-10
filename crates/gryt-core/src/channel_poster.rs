use serde_json::{json, Value};

use crate::card_style::{normalize, CardStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Classic,
    Centred,
    Quiet,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Poster {
    pub layout: Layout,
    pub c1: Option<String>,
    pub style: CardStyle,
}

// The server's `normaliseChannelPoster`: an unknown layout is no poster, a bad colour or pattern is dropped.
pub fn parse(value: Option<&Value>) -> Option<Poster> {
    let raw = value?.as_object()?;
    let layout = match raw.get("layout")?.as_str()? {
        "classic" => Layout::Classic,
        "centred" => Layout::Centred,
        "quiet" => Layout::Quiet,
        _ => return None,
    };
    let style = normalize(&json!({
        "fill": raw.get("fill"),
        "c1": raw.get("c1"),
        "c2": raw.get("c2"),
        "angle": raw.get("angle"),
        "pattern": raw.get("pattern"),
    }));
    Some(Poster { layout, c1: crate::card_style::hex_colour(raw.get("c1")), style })
}

pub fn colour(value: Option<&str>) -> Option<String> {
    crate::card_style::hex_colour(value.map(Value::from).as_ref())
}

pub const OWL_FALLBACK: &str = "#7c5cff";
pub const LABEL_ALONE: &str = "Start of the channel";

pub fn label(server: Option<&str>) -> String {
    match server.filter(|s| !s.is_empty()) {
        Some(s) => format!("{s} \u{b7} start of the channel"),
        None => LABEL_ALONE.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_layout_and_drops_an_unknown_one() {
        let p = parse(Some(&json!({ "layout": "centred", "fill": "solid", "c1": "#5B4FD6", "pattern": "contours" }))).unwrap();
        assert_eq!(p.layout, Layout::Centred);
        assert_eq!(p.c1.as_deref(), Some("#5b4fd6"));
        assert_eq!(p.style.pattern, "contours");
        assert!(parse(Some(&json!({ "layout": "loud" }))).is_none());
        assert!(parse(Some(&json!(null))).is_none());
        assert!(parse(None).is_none());
    }

    #[test]
    fn a_bad_colour_is_none() {
        assert_eq!(colour(Some("5B4FD6")).as_deref(), Some("#5b4fd6"));
        assert_eq!(colour(Some("#fff")), None);
        assert_eq!(colour(None), None);
    }

    #[test]
    fn the_label_names_the_server_when_there_is_one() {
        assert_eq!(label(Some("Camera test")), "Camera test \u{b7} start of the channel");
        assert_eq!(label(Some("")), LABEL_ALONE);
    }
}
