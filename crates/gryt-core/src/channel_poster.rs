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
    pub media: Option<Media>,
    pub words: bool,
    // How dark the shade behind the words is over a picture, in percent.
    pub shade: u8,
}

// An uploaded picture or video, over the fill and pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub file_id: String,
    pub video: bool,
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
    let media = raw.get("image").and_then(Value::as_str).filter(|i| !i.is_empty()).map(|i| Media { file_id: i.to_string(), video: raw.get("video") == Some(&Value::Bool(true)) });
    let words = raw.get("words") != Some(&Value::Bool(false));
    let shade = raw.get("shade").and_then(Value::as_u64).map_or(100, |s| s.min(100) as u8);
    Some(Poster { layout, c1: crate::card_style::hex_colour(raw.get("c1")), style, media, words, shade })
}

pub fn colour(value: Option<&str>) -> Option<String> {
    crate::card_style::hex_colour(value.map(Value::from).as_ref())
}

pub const OWL_FALLBACK: &str = "#7c5cff";
pub const LAYOUTS: [(&str, &str); 4] = [("None", "none"), ("Classic", "classic"), ("Centred", "centred"), ("Quiet", "quiet")];
pub const FILLS: [(&str, &str); 3] = [("Solid", "solid"), ("Gradient", "gradient"), ("Picture or video", "media")];
pub const SECOND: &str = "#1a1d24";
pub const COLOUR_NOTE: &str = "Colours this channel\u{2019}s icon in the list and its header. Everything else keeps each person\u{2019}s theme.";

pub fn default_c1() -> &'static str {
    crate::role_order::PRESETS[0].1
}

// What the editor holds and the server takes: `ChannelPoster` in Gryt's types.
pub fn to_value(p: &Poster) -> Value {
    let layout = match p.layout {
        Layout::Classic => "classic",
        Layout::Centred => "centred",
        Layout::Quiet => "quiet",
    };
    let gradient = p.style.fill == crate::card_style::Fill::Gradient;
    let mut v = json!({ "layout": layout, "fill": if gradient { "gradient" } else { "solid" } });
    if let Some(c1) = &p.c1 {
        v["c1"] = json!(c1);
    }
    if gradient {
        v["c2"] = json!(p.style.c2);
        v["angle"] = json!(p.style.angle);
    }
    if p.style.pattern != "none" {
        v["pattern"] = json!(p.style.pattern);
    }
    if let Some(m) = &p.media {
        v["image"] = json!(m.file_id);
        if m.video {
            v["video"] = json!(true);
        }
    }
    if !p.words {
        v["words"] = json!(false);
    }
    if p.shade < 100 {
        v["shade"] = json!(p.shade);
    }
    v
}

pub fn with_media(poster: Option<&Value>, file_id: &str, video: bool) -> Value {
    let mut v = patched(poster, json!({ "image": file_id, "video": video.then_some(true) }));
    // A quiet poster draws no picture.
    if v["layout"] == "quiet" {
        v["layout"] = "classic".into();
    }
    v
}

// Gryt's `edit`: the patch over the poster, or over the default when there is none. A null drops the key.
pub fn patched(poster: Option<&Value>, patch: Value) -> Value {
    let mut v = poster.cloned().unwrap_or_else(|| json!({ "layout": "classic", "fill": "solid", "c1": default_c1() }));
    if let (Some(map), Value::Object(patch)) = (v.as_object_mut(), patch) {
        for (k, val) in patch {
            if val.is_null() {
                map.remove(&k);
            } else {
                map.insert(k, val);
            }
        }
    }
    v
}

pub fn with_fill(poster: &Value, gradient: bool) -> Value {
    if gradient {
        let c2 = poster.get("c2").and_then(Value::as_str).unwrap_or(SECOND).to_string();
        patched(Some(poster), json!({ "fill": "gradient", "c2": c2, "image": null, "video": null }))
    } else {
        patched(Some(poster), json!({ "fill": "solid", "c2": null, "image": null, "video": null }))
    }
}

// Line patterns only: a base pattern replaces the fill, and the scatter ones need an owl, icon or emoji a poster doesn't store.
pub fn swatch_patterns() -> Vec<(&'static str, Vec<&'static str>)> {
    use crate::card_editor::{patterns, PatternKind, PATTERN_GROUPS};
    let all = patterns();
    PATTERN_GROUPS
        .iter()
        .map(|g| (*g, all.iter().filter(|p| p.2 == *g && matches!(p.3, PatternKind::Svg | PatternKind::Tile)).map(|p| p.0).collect::<Vec<_>>()))
        .filter(|(_, ids)| !ids.is_empty())
        .collect()
}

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
    fn an_edit_starts_from_the_default_and_a_null_drops_the_key() {
        let p = patched(None, json!({ "layout": "quiet" }));
        assert_eq!(p, json!({ "layout": "quiet", "fill": "solid", "c1": "#df6862" }));
        let g = with_fill(&p, true);
        assert_eq!(g["c2"], json!(SECOND));
        assert!(with_fill(&g, false).get("c2").is_none());
    }

    #[test]
    fn a_parsed_poster_goes_back_to_what_it_came_from() {
        let raw = json!({ "layout": "centred", "fill": "gradient", "c1": "#d6604f", "c2": "#4f8fd6", "angle": 135, "pattern": "dots" });
        assert_eq!(to_value(&parse(Some(&raw)).unwrap()), raw);
        let solid = json!({ "layout": "classic", "fill": "solid", "c1": "#5b4fd6" });
        assert_eq!(to_value(&parse(Some(&solid)).unwrap()), solid);
        let bare = json!({ "layout": "classic", "fill": "solid", "c1": "#5b4fd6", "image": "f1", "words": false, "shade": 40 });
        assert_eq!(to_value(&parse(Some(&bare)).unwrap()), bare);
    }

    #[test]
    fn a_picture_goes_there_and_back_and_a_plain_fill_drops_it() {
        let p = with_media(None, "f1", true);
        assert_eq!(parse(Some(&p)).unwrap().media, Some(Media { file_id: "f1".into(), video: true }));
        assert_eq!(to_value(&parse(Some(&p)).unwrap()), p);
        let still = with_media(Some(&p), "f2", false);
        assert_eq!(with_media(Some(&json!({ "layout": "quiet", "fill": "solid", "c1": "#123456" })), "f3", false)["layout"], "classic");
        assert_eq!((still["image"].as_str(), still.get("video")), (Some("f2"), None));
        assert!(with_fill(&still, false).get("image").is_none());
    }

    #[test]
    fn the_pattern_picker_has_line_patterns_only() {
        let groups = swatch_patterns();
        let ids: Vec<&str> = groups.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
        assert!(ids.contains(&"contours") && ids.contains(&"dots"));
        assert!(!ids.contains(&"gradient") && !ids.contains(&"my-owl") && !ids.contains(&"none"));
    }

    #[test]
    fn the_label_names_the_server_when_there_is_one() {
        assert_eq!(label(Some("Camera test")), "Camera test \u{b7} start of the channel");
        assert_eq!(label(Some("")), LABEL_ALONE);
    }
}
