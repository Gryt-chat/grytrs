//! `theme_oklch_fixtures.jsonl` is what `@gryt/theme`'s own `oklch.ts` gives,
//! written by running it under bun over seeded colours.

use gryt_core::theme::oklch::{
    alpha_scale, contrast, hex_to_oklch, hue_scale, hue_scale_light, neutral_scale, neutral_scale_light, oklch_to_hex, Anchors, Oklch,
};
use serde_json::Value;

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn oklch_matches_gryt() {
    let mut counts = [0; 6];
    for line in include_str!("theme_oklch_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "oklch" => {
                let k = hex_to_oklch(f["hex"].as_str().unwrap());
                assert_eq!([k.l, k.c, k.h], [num(&f["l"]), num(&f["c"]), num(&f["h"])], "{}", f["hex"]);
                counts[0] += 1;
            }
            "hex" => {
                let k = Oklch { l: num(&f["l"]), c: num(&f["c"]), h: num(&f["h"]) };
                assert_eq!(oklch_to_hex(k), f["hex"].as_str().unwrap(), "{k:?}");
                counts[1] += 1;
            }
            "hue" => {
                let (solid, hover) = (f["solid"].as_str().unwrap(), f["hover"].as_str().unwrap());
                assert_eq!(hue_scale(solid, hover), strings(&f["dark"]), "{solid} {hover}");
                assert_eq!(hue_scale_light(solid), strings(&f["light"]), "{solid}");
                counts[2] += 1;
            }
            "neutral" => {
                let a = &f["anchors"];
                let s = |k: &str| a[k].as_str().unwrap().to_string();
                let anchors = Anchors {
                    bg: s("bg"),
                    surface: s("surface"),
                    surface_raised: s("surfaceRaised"),
                    border: s("border"),
                    muted: s("muted"),
                    text: s("text"),
                };
                assert_eq!(neutral_scale(&anchors), strings(&f["dark"]));
                assert_eq!(neutral_scale_light(&anchors), strings(&f["light"]));
                counts[3] += 1;
            }
            "alpha" => {
                assert_eq!(alpha_scale(&strings(&f["scale"]), f["bg"].as_str().unwrap()), strings(&f["out"]), "{}", f["bg"]);
                counts[4] += 1;
            }
            "contrast" => {
                assert_eq!(contrast(f["a"].as_str().unwrap(), f["b"].as_str().unwrap()), num(&f["ratio"]), "{} {}", f["a"], f["b"]);
                counts[5] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [59, 60, 20, 10, 10, 30]);
}
