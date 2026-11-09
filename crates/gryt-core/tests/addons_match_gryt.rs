//! `addons_fixtures.jsonl` is what the client's own `capabilities.ts` and
//! Electron's `addonManager.ts` give, run under bun with `localStorage`,
//! `fetch` and `semver` stood in for.

use gryt_core::addons::{
    addon_may, addon_risk, declared_capabilities, grant_key, grant_value, granted_capabilities, is_valid_manifest, is_valid_repository,
    release_tag, stale_grants, Risk,
};
use serde_json::Value;

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

#[test]
fn addons_match_gryt() {
    let mut counts = [0; 8];
    for line in include_str!("addons_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "risk" => {
                let caps = strs(&f["caps"]);
                let refs: Vec<&str> = caps.iter().map(String::as_str).collect();
                let got = addon_risk(&refs).map(|r| match r {
                    Risk::Low => "low",
                    Risk::Medium => "medium",
                    Risk::High => "high",
                });
                assert_eq!(got, f["risk"].as_str(), "{caps:?}");
                counts[0] += 1;
            }
            "declared" => {
                assert_eq!(declared_capabilities(&f["value"]), strs(&f["out"]), "{}", f["value"]);
                counts[1] += 1;
            }
            "granted" => {
                let raw = f["raw"].as_str();
                assert_eq!(granted_capabilities(raw), strs(&f["out"]), "{raw:?}");
                let may: Vec<bool> = ["status", "activity"].iter().map(|c| addon_may(raw, c, &["status"])).collect();
                let want: Vec<bool> = f["may"].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
                assert_eq!(may, want, "{raw:?}");
                counts[2] += 1;
            }
            "set" => {
                let caps = strs(&f["caps"]);
                let refs: Vec<&str> = caps.iter().map(String::as_str).collect();
                assert_eq!(grant_value(&refs), f["stored"].as_str().unwrap());
                assert_eq!(grant_key("b"), "addons.capabilities.b");
                counts[3] += 1;
            }
            "prune" => {
                let keys = strs(&f["keys"]);
                let installed = strs(&f["installed"]);
                let refs: Vec<&str> = installed.iter().map(String::as_str).collect();
                let stale = stale_grants(&keys, &refs);
                let left: Vec<String> = keys.into_iter().filter(|k| !stale.contains(k)).collect();
                assert_eq!(left, strs(&f["left"]), "{installed:?}");
                counts[4] += 1;
            }
            "repo" => {
                assert_eq!(is_valid_repository(&f["value"]), f["ok"].as_bool().unwrap(), "{}", f["value"]);
                counts[5] += 1;
            }
            "manifest" => {
                assert_eq!(is_valid_manifest(&f["value"]), f["ok"].as_bool().unwrap(), "{}", f["value"]);
                counts[6] += 1;
            }
            "tag" => {
                let got = release_tag(f["location"].as_str());
                let want = f["out"].as_object().map(|o| (o["tag"].as_str().unwrap().to_string(), o["url"].as_str().unwrap().to_string()));
                assert_eq!(got, want, "{}", f["location"]);
                counts[7] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [5, 7, 7, 1, 3, 13, 20, 11]);
}
