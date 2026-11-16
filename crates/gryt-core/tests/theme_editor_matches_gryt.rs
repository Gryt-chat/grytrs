//! `theme_editor_fixtures.jsonl` is what `@gryt/ui`'s theme editor logic gives:
//! 20 generated themes from a seeded `Math.random`, the 47 presets and three
//! broken links, each checked, repaired and shared; plus `ensureContrast`,
//! `readableOn` and `importTheme`. Long outputs are compared by SHA-256.
//! Ratios go to ten places: JavaScriptCore's `pow` and the CRT's differ by an ulp on some inputs.

use gryt_core::card_colour::to_fixed;
use gryt_core::card_pattern::random;
use gryt_core::js::number_to_string;
use gryt_core::theme::create::Appearance;
use gryt_core::theme::document::{decode_gryt_theme, GrytTheme};
use gryt_core::theme::editor::{
    contrast_checks, count_failures, ensure_contrast, failing_paths, generate_draft, labels_are_auto, needs_repair, readable_on,
    repair_draft, theme_style, Level,
};
use gryt_core::theme::presets::preset;
use gryt_core::theme::share::{import_theme, theme_code, theme_json};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn checks(draft: &GrytTheme, a: Appearance, want: &Value, label: &str) {
    let list = contrast_checks(draft, &theme_style(draft, a), a);
    let text: Vec<String> = list
        .iter()
        .map(|c| {
            let level = match c.level {
                Level::Pass => "pass",
                Level::Tight => "tight",
                Level::Fail => "fail",
            };
            [
                c.id.clone(),
                c.label.clone(),
                c.foreground.clone(),
                c.background.clone(),
                to_fixed(c.ratio, 10),
                number_to_string(c.min),
                level.into(),
                c.advisory.to_string(),
                c.paths.join(","),
            ]
            .join("|")
        })
        .collect();
    assert_eq!(sha(&text.join("\n")), want["sha"].as_str().unwrap(), "checks {label} {a:?}");
    let failing: Vec<String> = failing_paths(&list).into_iter().collect();
    let want_failing: Vec<String> = want["failing"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(failing, want_failing, "failing {label} {a:?}");
    assert_eq!(count_failures(&list) as u64, want["failures"].as_u64().unwrap());
}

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

#[test]
fn editor_matches_gryt() {
    let mut counts = [0; 3];
    for line in include_str!("theme_editor_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "draft" => {
                let label = f["label"].as_str().unwrap();
                let draft = if let Some(seed) = f["seed"].as_u64() {
                    let d = generate_draft(&mut random(seed as u32));
                    assert_eq!(theme_json(&d), f["json"].as_str().unwrap(), "{label}");
                    d
                } else if let Some(id) = f["preset"].as_str() {
                    preset(id).expect("the preset").theme.clone()
                } else {
                    decode_gryt_theme(f["link"].as_str().unwrap()).unwrap().0
                };
                // A preset's key order is how it was built, so it's compared sorted.
                let json = if f["seed"].is_u64() {
                    theme_json(&draft)
                } else {
                    serde_json::to_string_pretty(&sorted(serde_json::from_str::<Value>(&theme_json(&draft)).unwrap())).unwrap()
                };
                assert_eq!(sha(&json), f["jsonSha"].as_str().unwrap(), "json {label}");
                assert_eq!(sha(&theme_code(&draft)), f["codeSha"].as_str().unwrap(), "code {label}");
                checks(&draft, Appearance::Dark, &f["dark"], label);
                checks(&draft, Appearance::Light, &f["light"], label);
                assert_eq!(needs_repair(&draft), f["needsRepair"].as_bool().unwrap(), "needs repair {label}");
                assert_eq!(sha(&theme_json(&repair_draft(&draft))), f["repairedSha"].as_str().unwrap(), "repaired {label}");
                assert_eq!(labels_are_auto(&draft.hue), f["labelsAuto"].as_bool().unwrap(), "labels {label}");
                counts[0] += 1;
            }
            "ensure" => {
                let (fg, bg) = (f["fg"].as_str().unwrap(), f["bg"].as_str().unwrap());
                assert_eq!(ensure_contrast(fg, bg, f["min"].as_f64().unwrap()), f["out"].as_str().unwrap(), "{fg} on {bg}");
                assert_eq!(readable_on(bg), f["readable"].as_str().unwrap(), "on {bg}");
                counts[1] += 1;
            }
            "import" => {
                let input = f["input"].as_str().unwrap();
                match import_theme(input) {
                    Ok((theme, a)) => {
                        assert_eq!(theme_json(&theme), f["json"].as_str().unwrap(), "{input:?}");
                        assert_eq!(if a == Appearance::Light { "light" } else { "dark" }, f["appearance"].as_str().unwrap());
                    }
                    Err(e) => assert_eq!(e, f["error"].as_str().unwrap(), "{input:?}"),
                }
                counts[2] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [70, 40, 7]);
}
