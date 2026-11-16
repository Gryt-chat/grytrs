//! `theme_create_fixtures.jsonl` is what `@gryt/theme`'s own `createGrytTheme`
//! and `sampleCurve` give, written by running them under bun.

use gryt_core::theme::create::{create_gryt_theme, Appearance, Curve, Motion, ThemeOptions};
use gryt_core::theme::motion::{sample_curve, SPRING_SAMPLES, SPRING_TIGHT_SAMPLES};
use serde_json::Value;
use std::collections::BTreeMap;

fn pairs<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<(String, T)> {
    v.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), f(v))).collect()).unwrap_or_default()
}

fn options(v: &Value) -> ThemeOptions {
    let motion = v.get("motion").map(|m| Motion {
        scale: m["scale"].as_f64().unwrap(),
        curve: match &m["curve"] {
            Value::Array(a) => Curve::Bezier([0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())),
            c => match c.as_str().unwrap() {
                "smooth" => Curve::Smooth,
                "linear" => Curve::Linear,
                _ => Curve::Spring,
            },
        },
    });
    ThemeOptions {
        appearance: if v["appearance"] == "light" { Appearance::Light } else { Appearance::Dark },
        color: pairs(&v["color"], |s| s.as_str().unwrap().to_string()),
        radius: pairs(&v["radius"], |n| n.as_f64().unwrap()),
        fonts: pairs(&v["fonts"], |s| s.as_str().unwrap().to_string()),
        motion,
    }
}

#[test]
fn create_matches_gryt() {
    let mut counts = [0; 2];
    for line in include_str!("theme_create_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "create" => {
                let want: BTreeMap<String, String> = pairs(&f["vars"], |s| s.as_str().unwrap().to_string()).into_iter().collect();
                assert_eq!(create_gryt_theme(&options(&f["options"])), want, "{}", f["options"]);
                counts[0] += 1;
            }
            "sample" => {
                let t = f["t"].as_f64().unwrap();
                assert_eq!(sample_curve(&SPRING_SAMPLES, t), f["spring"].as_f64().unwrap(), "spring {t}");
                assert_eq!(sample_curve(&SPRING_TIGHT_SAMPLES, t), f["tight"].as_f64().unwrap(), "tight {t}");
                assert_eq!(sample_curve(&[], t), f["empty"].as_f64().unwrap(), "empty {t}");
                counts[1] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [21, 11]);
}
