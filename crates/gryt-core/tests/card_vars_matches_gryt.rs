//! `card_vars_fixtures.jsonl` is what `@gryt/ui`'s own `cardVars` gives for
//! 12 styles, 3 owls and both appearances, none with a pattern.
//! `card_vars_pattern_fixtures.jsonl` draws one: every kind over the five
//! colourings, with tiles and marks. Both were written by running it under bun.

use gryt_core::card_colour::to_fixed;
use gryt_core::card_marks::{gryt_mark, owl_mark, unicode_emoji_mark};
use gryt_core::card_pattern::tile;
use gryt_core::card_style::normalize;
use gryt_core::card_vars::{card_vars, Appearance, VarsOptions};
use std::collections::BTreeMap;

fn strings(v: &serde_json::Value) -> BTreeMap<String, String> {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect()
}

fn appearance(v: &serde_json::Value) -> Appearance {
    if v == "dark" { Appearance::Dark } else { Appearance::Light }
}

#[test]
fn card_vars_match_gryt() {
    let mut checked = 0;
    for line in include_str!("card_vars_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: serde_json::Value = serde_json::from_str(line).unwrap();
        let opts = VarsOptions { appearance: appearance(&f["appearance"]), seed: 1, tile: None, mark: None };
        let got = card_vars(&normalize(&f["raw"]), f["owl"].as_str().unwrap(), &opts);
        let case = format!("{} {} {}", f["raw"], f["owl"], f["appearance"]);
        assert_eq!(got.attrs, strings(&f["attrs"]), "attrs {case}");
        assert_eq!(got.vars, strings(&f["vars"]), "vars {case}");
        assert_eq!(got.contrast.map(|c| to_fixed(c, 6)), f["contrast"].as_str().map(str::to_string), "contrast {case}");
        assert_eq!(got.pattern_ink, f["patternInk"].as_str().unwrap(), "ink {case}");
        assert_eq!(to_fixed(got.pattern_alpha, 6), f["patternAlpha"].as_str().unwrap(), "alpha {case}");
        checked += 1;
    }
    assert_eq!(checked, 72);
}

#[test]
fn patterned_card_vars_match_gryt() {
    let mut checked = 0;
    for line in include_str!("card_vars_pattern_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: serde_json::Value = serde_json::from_str(line).unwrap();
        let m = &f["mark"];
        let mark = match m["kind"].as_str() {
            Some("gryt") => Some(gryt_mark().clone()),
            Some("owl") => owl_mark(m["name"].as_str().unwrap(), m["worn"].as_str()),
            Some("emoji") => Some(unicode_emoji_mark(m["emoji"].as_str().unwrap())),
            _ => None,
        };
        let opts = VarsOptions {
            appearance: appearance(&f["appearance"]),
            seed: 905,
            tile: f["tile"].as_str().and_then(tile),
            mark: mark.as_ref(),
        };
        let got = card_vars(&normalize(&f["raw"]), "#7c5cff", &opts);
        let case = format!("{} {}", f["raw"], f["appearance"]);
        assert_eq!(got.attrs, strings(&f["attrs"]), "attrs {case}");
        assert_eq!(got.vars, strings(&f["vars"]), "vars {case}");
        checked += 1;
    }
    assert_eq!(checked, 55);
}
