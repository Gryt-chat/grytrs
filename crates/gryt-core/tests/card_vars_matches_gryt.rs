//! `card_vars_fixtures.jsonl` is what `@gryt/ui`'s own `cardVars` gives for
//! 12 styles, 3 owls and both appearances, written by running it under bun.
//! None of them has a pattern, so `patternSvg`'s layers never come into it.

use gryt_core::card_colour::to_fixed;
use gryt_core::card_style::normalize;
use gryt_core::card_vars::{card_vars, Appearance};
use std::collections::BTreeMap;

fn strings(v: &serde_json::Value) -> BTreeMap<String, String> {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect()
}

#[test]
fn card_vars_match_gryt() {
    let mut checked = 0;
    for line in include_str!("card_vars_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: serde_json::Value = serde_json::from_str(line).unwrap();
        let look = if f["appearance"] == "dark" { Appearance::Dark } else { Appearance::Light };
        let got = card_vars(&normalize(&f["raw"]), f["owl"].as_str().unwrap(), look);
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
