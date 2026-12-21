use gryt_core::dm_theme::{backdrop, look, parse, pattern_alpha, pattern_ink, text, tokens, DmTheme, Fill, Mode, Pattern};
use serde_json::{json, Value};

#[test]
fn dm_themes_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("dm_theme_fixtures.json")).unwrap();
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
    for c in f["pattern"].as_array().unwrap() {
        let (surface, ink, muted) = (c["surface"].as_str().unwrap(), c["ink"].as_str().unwrap(), c["muted"].as_str().unwrap());
        let mode: Mode = serde_json::from_value(c["mode"].clone()).unwrap();
        assert_eq!(serde_json::to_value(backdrop(surface, mode)).unwrap(), c["backdrop"], "{c}");
        let a = pattern_alpha(surface, ink, muted, mode, c["wanted"].as_f64().unwrap());
        assert!((a - c["alpha"].as_f64().unwrap()).abs() < 1e-9, "{c} gave {a}");
    }
    for c in f["ink"].as_array().unwrap() {
        let pattern: Option<Pattern> = serde_json::from_value(c["pattern"].clone()).unwrap();
        let mode: Mode = serde_json::from_value(c["mode"].clone()).unwrap();
        assert_eq!(pattern_ink(pattern.as_ref(), mode), c["ink"].as_str().unwrap(), "{c}");
    }
}
