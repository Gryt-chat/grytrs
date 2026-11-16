//! `theme_preset_fixtures.jsonl` is what `@gryt/theme` gives for every preset:
//! the picker's grouping, each one's link, and the variables `createGrytTheme`
//! makes from it in both appearances, as a SHA-256 of the sorted list.

use gryt_core::js::search_string;
use gryt_core::theme::create::{create_gryt_theme, Appearance};
use gryt_core::theme::document::{encode_gryt_theme, theme_to_options};
use gryt_core::theme::presets::{by_collection, preset, presets};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[test]
fn presets_match_gryt() {
    let mut counts = [0; 3];
    for line in include_str!("theme_preset_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "collection" => {
                let groups = by_collection();
                let (_, note, list) = groups.iter().find(|(c, _, _)| *c == f["collection"]).expect("the collection");
                assert_eq!(*note, f["note"].as_str().unwrap());
                let ids: Vec<&str> = list.iter().map(|p| p.id.as_str()).collect();
                let want: Vec<&str> = f["ids"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
                assert_eq!(ids, want, "{}", f["collection"]);
                counts[0] += 1;
            }
            "preset" => {
                let id = f["id"].as_str().unwrap();
                let look = if f["appearance"] == "light" { Appearance::Light } else { Appearance::Dark };
                let theme = &preset(id).expect("the preset").theme;
                let vars = create_gryt_theme(&theme_to_options(theme, look));
                let sorted: String = vars.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
                let hash: String = Sha256::digest(sorted.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
                assert_eq!(vars.len() as u64, f["count"].as_u64().unwrap(), "{id} {look:?}");
                assert_eq!(hash, f["vars"].as_str().unwrap(), "{id} {look:?}");
                assert_eq!(search_string(&encode_gryt_theme(theme, Some(look))), f["link"].as_str().unwrap(), "{id} {look:?}");
                counts[1] += 1;
            }
            "byId" => {
                assert_eq!(presets().len() as u64, f["count"].as_u64().unwrap());
                counts[2] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [10, 94, 1]);
}
