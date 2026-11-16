//! npm's `semver` 7.7.4 and Gryt's own `updateFeedPin.ts`, run under node, against
//! `semver.rs` and `update_feed.rs`.

use gryt_core::semver::{self, Ident};
use gryt_core::update_feed::{self as uf, Choice, Release};
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("update_feed_fixtures.json")).unwrap()
}

fn ident_json(i: &Ident) -> Value {
    match i {
        Ident::Num(n) => Value::from(*n),
        Ident::Text(t) => Value::from(t.as_str()),
    }
}

#[test]
fn versions_parse_as_semver_does() {
    for row in fixtures()["valid"].as_array().unwrap() {
        let v = row["v"].as_str().unwrap();
        assert_eq!(semver::valid(v).map(Value::from).unwrap_or(Value::Null), row["valid"], "valid {v:?}");
        let pre = semver::prerelease(v).map(|p| Value::Array(p.iter().map(ident_json).collect())).unwrap_or(Value::Null);
        assert_eq!(pre, row["prerelease"], "prerelease {v:?}");
    }
}

#[test]
fn every_pair_compares_as_semver_does() {
    let rows = fixtures()["compare"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1225);
    for row in rows {
        let (a, b) = (row[0].as_str().unwrap(), row[1].as_str().unwrap());
        let ord = |o: Option<std::cmp::Ordering>| o.map(|o| o as i64).unwrap();
        assert_eq!(ord(semver::compare(a, b)), row[2].as_i64().unwrap(), "compare {a} {b}");
        assert_eq!(semver::gt(a, b), row[3].as_bool().unwrap(), "gt {a} {b}");
        assert_eq!(ord(semver::rcompare(a, b)), row[4].as_i64().unwrap(), "rcompare {a} {b}");
    }
}

fn lists() -> Vec<Vec<Release>> {
    let rel = |tag: &str, draft: bool, pre: bool| Release { tag_name: tag.into(), draft, prerelease: pre };
    vec![
        vec![rel("v1.2.0", false, false), rel("v1.3.0", false, false), rel("v1.10.0", false, false), rel("v1.3.0-beta.2", false, true), rel("v2.0.0", true, false), rel("nonsense", false, false), rel("v1.2.5", false, false)],
        vec![rel("v1.3.0-beta.1", false, true), rel("v1.3.0-beta.10", false, true), rel("v1.3.0-beta.9", false, true), rel("v1.2.9", false, false)],
        vec![],
        vec![rel("1.2.4", false, false), rel("v1.2.3", false, false)],
    ]
}

#[test]
fn the_feed_picks_what_gryt_picks() {
    let lists = lists();
    let rows = fixtures()["feed"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 144);
    for row in rows {
        let list = &lists[row["list"].as_u64().unwrap() as usize];
        let current = row["current"].as_str().unwrap();
        let (want, switch) = (row["wantPrerelease"].as_bool().unwrap(), row["variantSwitchPending"].as_bool().unwrap());
        let broken: Vec<String> = row["broken"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(uf::version_to_beat(current, want, switch), row["floor"].as_str().unwrap());
        let mut installable = |r: &Release| !broken.iter().any(|b| b == r.tag_name.trim_start_matches('v'));
        let got = match uf::choose_feed_release(list, current, want, switch, &mut installable) {
            Choice::Pinned { release, version, skipped } => serde_json::json!({ "kind": "pinned", "tag": release.tag_name, "version": version, "skipped": skipped }),
            Choice::NothingNewer => serde_json::json!({ "kind": "nothing-newer" }),
            Choice::NoneInstallable { skipped } => serde_json::json!({ "kind": "none-installable", "skipped": skipped }),
        };
        assert_eq!(got, row["choice"], "{row}");
    }
}

#[test]
fn newer_tags_rate_limits_and_the_message_match() {
    let f = fixtures();
    for row in f["tags"].as_array().unwrap() {
        let tags: Vec<String> = row["tags"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let got: Vec<Value> = uf::newer_release_tags(&tags, row["floor"].as_str().unwrap(), row["wantPrerelease"].as_bool().unwrap())
            .into_iter()
            .map(|(tag, version)| serde_json::json!({ "tag": tag, "version": version }))
            .collect();
        assert_eq!(Value::Array(got), row["result"], "{row}");
    }
    let now = f["now"].as_f64().unwrap();
    for row in f["limits"].as_array().unwrap() {
        let headers: Vec<(String, String)> = row["headers"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect();
        let pairs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(uf::rate_limit_reset_at(&pairs, now), row["result"].as_f64(), "{row}");
    }
    for row in f["messages"].as_array().unwrap() {
        let got = uf::lookup_failed_message(row["failure"]["retryAt"].as_f64(), now, &|at| format!("@{at}"));
        assert_eq!(got, row["result"].as_str().unwrap(), "{row}");
    }
}
