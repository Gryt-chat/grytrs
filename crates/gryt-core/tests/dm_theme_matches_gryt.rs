use gryt_core::dm_theme::{look, parse, presets, text, tokens, DmTheme, Fill, Mode};
use serde_json::{json, Value};

#[test]
fn dm_themes_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("dm_theme_fixtures.json")).unwrap();
    assert_eq!(serde_json::to_value(presets()).unwrap(), f["presets"]);
    for c in f["text"].as_array().unwrap() {
        let fill: Fill = serde_json::from_value(c["fill"].clone()).unwrap();
        assert_eq!(text(&fill), c["text"], "{c}");
    }
    for c in f["parse"].as_array().unwrap() {
        assert_eq!(serde_json::to_value(parse(&c["input"])).unwrap(), c["output"], "{c}");
    }
    for c in f["look"].as_array().unwrap() {
        let theme: DmTheme = serde_json::from_value(c["theme"].clone()).unwrap();
        let mode: Mode = serde_json::from_value(c["mode"].clone()).unwrap();
        assert_eq!(serde_json::to_value(look(&theme, mode)).unwrap(), c["look"], "{c}");
        let ours: serde_json::Map<String, Value> = tokens(&theme, mode).into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        assert_eq!(Value::Object(ours), c["tokens"], "{c}");
    }
}
