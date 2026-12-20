use gryt_core::dm_theme::{parse, presets, text, Fill};
use serde_json::{json, Value};

#[test]
fn dm_themes_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("dm_theme_fixtures.json")).unwrap();
    let ours: Vec<Value> = presets()
        .into_iter()
        .map(|p| {
            let mut v = serde_json::to_value(&p.theme).unwrap();
            v["name"] = json!(p.name);
            v
        })
        .collect();
    assert_eq!(Value::Array(ours), f["presets"]);
    for c in f["text"].as_array().unwrap() {
        let fill: Fill = serde_json::from_value(c["fill"].clone()).unwrap();
        assert_eq!(text(&fill), c["text"], "{c}");
    }
    for c in f["parse"].as_array().unwrap() {
        assert_eq!(serde_json::to_value(parse(&c["input"])).unwrap(), c["output"], "{c}");
    }
}
