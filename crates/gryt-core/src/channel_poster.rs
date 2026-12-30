use crate::trf;
use crate::lang::{Msg, msg, tr};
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

// An uploaded picture or video, over the fill and pattern, and its colours to show while it loads.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub file_id: String,
    pub video: bool,
    pub palette: Vec<crate::links::PalettePoint>,
}

pub const PALETTE_MAX: usize = (crate::palette_mesh::BANNER * crate::palette_mesh::BANNER) as usize;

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
    let media = raw.get("image").and_then(Value::as_str).filter(|i| !i.is_empty()).map(|i| Media {
        file_id: i.to_string(),
        video: raw.get("video") == Some(&Value::Bool(true)),
        palette: raw.get("palette").map(|p| crate::links::read_palette_up_to(p, PALETTE_MAX)).unwrap_or_default(),
    });
    let words = raw.get("words") != Some(&Value::Bool(false));
    let shade = raw.get("shade").and_then(Value::as_u64).map_or(100, |s| s.min(100) as u8);
    Some(Poster { layout, c1: crate::card_style::hex_colour(raw.get("c1")), style, media, words, shade })
}

// The poster's fill, pattern and ink, in the CSS card_vars writes.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub fill: String,
    pub pattern: Option<String>,
    pub ink: Option<String>,
}

pub fn look(p: &Poster, seed: &str, light: bool) -> Look {
    use crate::card_vars::{card_vars, Appearance, VarsOptions};
    let (tile, mark) = crate::card_marks::pattern_assets_with(&p.style, "", None, &|_| None);
    let appearance = if light { Appearance::Light } else { Appearance::Dark };
    let owl = p.c1.as_deref().unwrap_or(OWL_FALLBACK);
    let vars = card_vars(&p.style, owl, &VarsOptions { appearance, seed: crate::card_pattern::seed_from_id(seed), tile, mark: mark.as_ref() }).vars;
    let fill = ["--fc-bg", "--band-bg", "--base"].iter().find_map(|k| vars.get(*k)).cloned().unwrap_or_else(|| owl.to_string());
    Look { fill, pattern: vars.get("--pat-img").cloned(), ink: vars.get("--gryt-text").cloned() }
}

// White words on a white picture need this much black behind them for 4.5:1.
pub const PICTURE_SHADE: f64 = 0.6;

// The ink for words on a fill, and how much black it needs behind it where neither ink reads on both ends of a gradient.
pub fn words_on(fill: &crate::card_look::FillPaint, ink: &str) -> (String, f64) {
    use crate::theme::oklch::contrast;
    let reads = |ink: &str, a: &str, b: &str| contrast(ink, a).min(contrast(ink, b)) >= 4.5;
    if let Some(ink) = [ink, "#ffffff", "#0c0a20"].into_iter().find(|ink| reads(ink, &fill.from, &fill.to)) {
        return (ink.into(), 0.0);
    }
    let dimmed = |c: &str, by: f64| crate::card_colour::blend(c, "#000000", by);
    let shade = (1..12).map(|i| f64::from(i) * 0.05).find(|by| reads("#ffffff", &dimmed(&fill.from, *by), &dimmed(&fill.to, *by)));
    ("#ffffff".into(), shade.unwrap_or(PICTURE_SHADE))
}

pub fn colour(value: Option<&str>) -> Option<String> {
    crate::card_style::hex_colour(value.map(Value::from).as_ref())
}

pub const OWL_FALLBACK: &str = "#7c5cff";
pub const LAYOUTS: [(Msg, &str); 4] = [(msg("None"), "none"), (msg("Classic"), "classic"), (msg("Centred"), "centred"), (msg("Quiet"), "quiet")];
pub const FILLS: [(Msg, &str); 3] = [(msg("Solid"), "solid"), (msg("Gradient"), "gradient"), (msg("Picture or video"), "media")];
pub const SECOND: &str = "#1a1d24";
pub const COLOUR_NOTE: Msg = msg("Colours this channel\u{2019}s icon in the list and its header. Everything else keeps each person\u{2019}s theme.");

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
        if !m.palette.is_empty() {
            v["palette"] = crate::palette_mesh::to_json(&m.palette);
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

pub fn with_media(poster: Option<&Value>, file_id: &str, video: bool, palette: &[crate::links::PalettePoint]) -> Value {
    let palette = (!palette.is_empty()).then(|| crate::palette_mesh::to_json(palette));
    let mut v = patched(poster, json!({ "image": file_id, "video": video.then_some(true), "palette": palette }));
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
        .map(|g| (tr(*g), all.iter().filter(|p| *g == p.2 && matches!(p.3, PatternKind::Svg | PatternKind::Tile)).map(|p| p.0).collect::<Vec<_>>()))
        .filter(|(_, ids)| !ids.is_empty())
        .collect()
}

pub const LABEL_ALONE: Msg = msg("Start of the channel");

pub fn label(server: Option<&str>) -> String {
    match server.filter(|s| !s.is_empty()) {
        Some(s) => trf!("{server} \u{b7} start of the channel", server = s),
        None => tr(LABEL_ALONE).to_string(),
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
        let red = [crate::links::PalettePoint { x: 0.5, y: 0.5, colour: 0xc80000 }];
        let p = with_media(None, "f1", true, &red);
        assert_eq!(parse(Some(&p)).unwrap().media, Some(Media { file_id: "f1".into(), video: true, palette: red.to_vec() }));
        assert_eq!(to_value(&parse(Some(&p)).unwrap()), p);
        let still = with_media(Some(&p), "f2", false, &[]);
        assert_eq!(with_media(Some(&json!({ "layout": "quiet", "fill": "solid", "c1": "#123456" })), "f3", false, &[])["layout"], "classic");
        assert_eq!((still["image"].as_str(), still.get("video"), still.get("palette")), (Some("f2"), None, None));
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
    fn a_name_reads_on_the_posters_own_fill() {
        use crate::card_look::{parse_gradient, rn_colour};
        for c1 in ["#5b4fd6", "#f5e642", "#0c0a20", "#ffffff"] {
            for light in [false, true] {
                let p = parse(Some(&json!({ "layout": "classic", "fill": "solid", "c1": c1, "pattern": "contours" }))).unwrap();
                let l = look(&p, "news", light);
                let (fill, ink) = (parse_gradient(Some(&l.fill)).unwrap(), rn_colour(&l.ink.unwrap()));
                assert!(crate::theme::oklch::contrast(&fill.from, &ink) >= 4.5, "{c1} {light}: {} on {}", ink, fill.from);
                assert!(l.pattern.is_some());
            }
        }
    }

    #[test]
    fn a_gradient_neither_ink_reads_on_is_dimmed_until_white_does() {
        let fill = |from: &str, to: &str| crate::card_look::FillPaint { from: from.into(), to: to.into(), angle: 135.0 };
        assert_eq!(words_on(&fill("#ffffff", "#f5e642"), "#201c05"), ("#201c05".into(), 0.0));
        assert_eq!(words_on(&fill("#0c0a20", "#202060"), "#111111"), ("#ffffff".into(), 0.0));
        let (ink, shade) = words_on(&fill("#5b4fd6", "#d6604f"), "#ffffff");
        assert!(ink == "#ffffff" && shade > 0.0 && shade < 0.5, "{shade}");
        assert_eq!(words_on(&fill("#000000", "#ffffff"), "#ffffff").1, 0.55);
    }

    #[test]
    fn the_label_names_the_server_when_there_is_one() {
        assert_eq!(label(Some("Camera test")), "Camera test \u{b7} start of the channel");
        assert_eq!(label(Some("")), tr(LABEL_ALONE));
    }
}
