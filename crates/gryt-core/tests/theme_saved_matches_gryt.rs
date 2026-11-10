//! `theme_saved_fixtures.jsonl` is what the client's own `useCustomThemes` does,
//! run under bun with `localStorage` and React's hooks stood in for: ten stored
//! lists read back, then twelve saves, renames, picks and deletes in a row.
//! Plus the editor's `primaryFamily` and font list.

use gryt_core::theme::document::{theme_from_json, GrytTheme};
use gryt_core::theme::fonts::{primary_family, FONT_CHOICES};
use gryt_core::theme::saved::{read_themes, SavedTheme, SavedThemes};
use gryt_core::theme::share::theme_json;
use serde_json::Value;

/// Keys sorted at every level. `Value`'s own order is sorted only while serde_json's
/// `preserve_order` is off, and GPUI turns it on when the desktop is built alongside.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = m.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
        other => other,
    }
}

fn canonical(t: &GrytTheme) -> String {
    serde_json::to_string_pretty(&sorted(serde_json::from_str::<Value>(&theme_json(t)).unwrap())).unwrap()
}

fn same(got: &[SavedTheme], want: &Value, case: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{case}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g.id, w["id"].as_str().unwrap(), "{case}");
        assert_eq!(g.name, w["name"].as_str().unwrap(), "{case}");
        assert_eq!(g.saved_at, w["savedAt"].as_f64().unwrap(), "{case}");
        assert_eq!(canonical(&g.theme), w["theme"].as_str().unwrap(), "{case} {}", g.id);
    }
}

#[test]
fn saved_themes_match_gryt() {
    let mut store = SavedThemes::default();
    let mut ids: Vec<String> = Vec::new();
    let mut counts = [0; 4];
    for line in include_str!("theme_saved_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "read" => {
                same(&read_themes(f["raw"].as_str()), &f["themes"], &format!("read {}", f["raw"]));
                counts[0] += 1;
            }
            "op" => {
                let id = |v: &Value, ids: &[String]| v.as_u64().map(|i| ids[i as usize].clone()).or_else(|| v.as_str().map(String::from));
                let op = f["op"].as_str().unwrap();
                match op {
                    "save" => {
                        let theme = theme_from_json(&serde_json::from_str(f["theme"].as_str().unwrap()).unwrap()).unwrap();
                        let new = f["newId"].as_str().unwrap().to_string();
                        store.save(new.clone(), f["name"].as_str().unwrap(), &theme, f["savedAt"].as_f64().unwrap());
                        ids.push(new);
                    }
                    "rename" => store.rename(&id(&f["arg"], &ids).unwrap(), f["name"].as_str().unwrap()),
                    "active" => store.set_active(id(&f["arg"], &ids).as_deref()),
                    "delete" => store.delete(&id(&f["arg"], &ids).unwrap()),
                    other => panic!("unknown op {other}"),
                }
                let case = format!("{op} {}", f["arg"]);
                assert_eq!(store.active_id(), f["activeId"].as_str(), "{case}");
                assert_eq!(store.active_theme().map(canonical).as_deref(), f["activeTheme"].as_str(), "{case}");
                same(&store.themes, &f["themes"], &case);
                same(&read_themes(Some(&store.storage().0)), &f["reloaded"], &format!("reloaded after {case}"));
                counts[1] += 1;
            }
            "family" => {
                assert_eq!(primary_family(f["s"].as_str().unwrap()), f["out"].as_str().unwrap(), "{}", f["s"]);
                counts[2] += 1;
            }
            "choices" => {
                let stacks: Vec<&str> = FONT_CHOICES.iter().map(|c| c.stack).collect();
                let labels: Vec<&str> = FONT_CHOICES.iter().map(|c| c.label).collect();
                let want = |k: &str| f[k].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>();
                assert_eq!(stacks, want("stacks"));
                assert_eq!(labels, want("labels"));
                counts[3] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [10, 12, 7, 1]);
}
