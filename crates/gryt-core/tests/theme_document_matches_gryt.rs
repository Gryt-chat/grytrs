//! `theme_document_fixtures.jsonl` is what `@gryt/theme`'s own `theme.ts`
//! gives: links and JSON decoded, themes encoded and turned into variables.
//! It writes a lone surrogate as U+FFFD, which is all a Rust string can hold.

use gryt_core::js::search_string;
use gryt_core::theme::create::{create_gryt_theme, Appearance, Curve, Motion};
use gryt_core::theme::document::{
    decode_gryt_theme, encode_gryt_theme, gryt_theme, is_font_stack, is_hex_color, normalize_hex_color, normalize_theme_name,
    theme_to_options, GrytTheme, Palette,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

fn canon(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), canon(v))).collect()),
        v => v.clone(),
    }
}

fn curve_value(c: &Curve) -> Value {
    match c {
        Curve::Spring => json!("spring"),
        Curve::Smooth => json!("smooth"),
        Curve::Linear => json!("linear"),
        Curve::Bezier(b) => json!(b),
    }
}

fn to_value(t: &GrytTheme) -> Value {
    let mut o = Map::new();
    if let Some(n) = &t.name {
        o.insert("name".into(), json!(n));
    }
    o.insert("hue".into(), json!(t.hue));
    o.insert("lightHue".into(), t.light_hue.as_ref().map_or(Value::Null, |h| json!(h)));
    o.insert("dark".into(), json!(t.dark));
    o.insert("light".into(), json!(t.light));
    o.insert("radius".into(), json!(t.radius));
    if let Some(f) = &t.fonts {
        o.insert("fonts".into(), json!(f));
    }
    if let Some(m) = &t.motion {
        o.insert("motion".into(), json!({ "scale": m.scale, "curve": curve_value(&m.curve) }));
    }
    canon(&Value::Object(o))
}

fn palette(v: &Value) -> Palette {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect()
}

fn from_value(v: &Value) -> GrytTheme {
    GrytTheme {
        name: v["name"].as_str().map(String::from),
        hue: palette(&v["hue"]),
        light_hue: v["lightHue"].as_object().map(|_| palette(&v["lightHue"])),
        dark: palette(&v["dark"]),
        light: palette(&v["light"]),
        radius: v["radius"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap())).collect(),
        fonts: v["fonts"].as_object().map(|_| palette(&v["fonts"])),
        motion: v["motion"].as_object().map(|m| Motion {
            scale: m["scale"].as_f64().unwrap(),
            curve: match &m["curve"] {
                Value::Array(a) => Curve::Bezier([0, 1, 2, 3].map(|i| a[i].as_f64().unwrap())),
                s => match s.as_str().unwrap() {
                    "smooth" => Curve::Smooth,
                    "linear" => Curve::Linear,
                    _ => Curve::Spring,
                },
            },
        }),
    }
}

fn appearance(v: &Value) -> Appearance {
    if v == "light" { Appearance::Light } else { Appearance::Dark }
}

#[test]
fn the_default_theme_is_gryts_own() {
    let t = gryt_theme();
    assert_eq!(t.light_hue.as_ref().unwrap()["accentLight"], "#4e42ff");
    assert_eq!(t.radius["full"], 999.0);
}

#[test]
fn documents_match_gryt() {
    let mut counts = [0; 6];
    for line in include_str!("theme_document_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "decode" => {
                let input = f["input"].as_str().unwrap();
                let got = decode_gryt_theme(input).map(|(t, a)| {
                    json!({ "theme": to_value(&t), "appearance": if a == Appearance::Light { "light" } else { "dark" } })
                });
                assert_eq!(got.unwrap_or(Value::Null), canon(&f["result"]), "decode {input:?}");
                counts[0] += 1;
            }
            "encode" => {
                let theme = from_value(&f["theme"]);
                assert_eq!(search_string(&encode_gryt_theme(&theme, Some(appearance(&f["appearance"])))), f["out"].as_str().unwrap());
                counts[1] += 1;
            }
            "options" => {
                let theme = from_value(&f["theme"]);
                let want: BTreeMap<String, String> =
                    f["vars"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect();
                assert_eq!(create_gryt_theme(&theme_to_options(&theme, appearance(&f["appearance"]))), want, "options {}", f["theme"]);
                counts[2] += 1;
            }
            "font" => {
                let s = f["s"].as_str().unwrap();
                assert_eq!(is_font_stack(s), f["ok"].as_bool().unwrap(), "{s:?}");
                counts[3] += 1;
            }
            "name" => {
                assert_eq!(normalize_theme_name(f["s"].as_str().unwrap()), f["out"].as_str().unwrap());
                counts[4] += 1;
            }
            "hex" => {
                let s = f["s"].as_str().unwrap();
                assert_eq!(is_hex_color(s), f["ok"].as_bool().unwrap(), "{s:?}");
                assert_eq!(normalize_hex_color(s), f["norm"].as_str().unwrap(), "{s:?}");
                counts[5] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [79, 25, 25, 11, 3, 6]);
}
