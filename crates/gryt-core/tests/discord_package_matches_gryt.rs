//! `discord_package_fixtures.json` is what `@gryt/core`'s own `discordPackage.ts`
//! gives in Gryt's dev Electron, over CDP: 120 made-up data packages with
//! loose JSON, CSV messages, old and new folder names, a wrapping folder and
//! broken files, listed and read. Plus the parsers on their own.

use std::collections::HashMap;

use gryt_core::discord_package::{is_discord_package, links_expire_at, list_discord_dms, parse_csv, parse_discord_time, parse_loose_json, read_discord_dm, stringify, Message, PackageFiles, J};
use serde_json::Value;

struct Files(Vec<(String, String)>);

impl PackageFiles for Files {
    fn names(&self) -> Vec<String> {
        self.0.iter().map(|(n, _)| n.clone()).collect()
    }
    fn read(&self, name: &str) -> Result<String, String> {
        let map: HashMap<_, _> = self.0.iter().cloned().collect();
        map.get(name).cloned().ok_or_else(|| format!("{name} isn't in the zip."))
    }
}

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn same_messages(got: &[Message], want: &Value, what: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{what}");
    for (m, w) in got.iter().zip(want) {
        assert_eq!(m.discord_id, w["discordId"].as_str().unwrap(), "{what}");
        assert_eq!(m.sent_at, w["sentAt"].as_f64().unwrap(), "{what}");
        assert_eq!(m.text, w["text"].as_str().unwrap(), "{what}");
        let atts: Vec<String> = serde_json::from_value(w["attachments"].clone()).unwrap();
        assert_eq!(m.attachments, atts, "{what}");
    }
}

#[test]
fn packages_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("discord_package_fixtures.json")).unwrap();
    for (n, p) in f["packages"].as_array().unwrap().iter().enumerate() {
        let files = Files(serde_json::from_value(p["files"].clone()).unwrap());
        assert_eq!(is_discord_package(&files.names()), p["isPackage"].as_bool().unwrap(), "package {n}");
        match (list_discord_dms(&files), p.get("dms")) {
            (Ok(dms), Some(want)) => {
                let want = want.as_array().unwrap();
                assert_eq!(dms.len(), want.len(), "package {n}");
                for (d, w) in dms.iter().zip(want) {
                    let what = format!("package {n}, {}", d.channel_id);
                    assert_eq!(d.channel_id, w["channelId"].as_str().unwrap(), "{what}");
                    assert_eq!(d.name, w["name"].as_str().unwrap(), "{what}");
                    assert_eq!(d.user_id, opt_str(&w["userId"]), "{what}");
                    assert_eq!(d.avatar_url, opt_str(&w["avatarUrl"]), "{what}");
                    assert_eq!(d.messages as u64, w["messages"].as_u64().unwrap(), "{what}");
                    assert_eq!(d.files as u64, w["files"].as_u64().unwrap(), "{what}");
                    assert_eq!(d.first_at, w["firstAt"].as_f64().unwrap(), "{what}");
                    assert_eq!(d.last_at, w["lastAt"].as_f64().unwrap(), "{what}");
                }
            }
            (Err(_), None) => {}
            (got, _) => panic!("package {n}: {got:?} vs {}", p.get("listErr").unwrap_or(&Value::Null)),
        }
        for r in p["reads"].as_array().unwrap() {
            let id = r["id"].as_str().unwrap();
            let what = format!("package {n}, read {id}");
            match (read_discord_dm(&files, id), r.get("messages")) {
                (Ok(got), Some(want)) => same_messages(&got, want, &what),
                (Err(_), None) => {}
                (got, _) => panic!("{what}: {got:?} vs {}", r.get("err").unwrap_or(&Value::Null)),
            }
        }
    }
}

fn to_j(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Number(n) => J::Num(n.as_f64().unwrap()),
        Value::String(s) => J::Str(s.clone()),
        Value::Array(a) => J::Arr(a.iter().map(to_j).collect()),
        Value::Object(_) => panic!("not in the fixtures"),
    }
}

#[test]
fn parsers_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("discord_package_fixtures.json")).unwrap();
    for c in f["loose"].as_array().unwrap() {
        let text = c["text"].as_str().unwrap();
        match (parse_loose_json(text), c["out"].as_str()) {
            (Ok(j), Some(want)) => assert_eq!(stringify(&j), want, "{text:?}"),
            (Err(_), None) => {}
            (got, _) => panic!("{text:?}: {got:?}"),
        }
    }
    for c in f["csv"].as_array().unwrap() {
        let text = c["text"].as_str().unwrap();
        let got: Vec<Vec<(String, String)>> = parse_csv(text)
            .into_iter()
            .map(|row| match row {
                J::Obj(o) => o.into_iter().map(|(k, v)| (k, if let J::Str(s) = v { s } else { panic!() })).collect(),
                _ => panic!(),
            })
            .collect();
        let want: Vec<Vec<(String, String)>> = serde_json::from_value(c["rows"].clone()).unwrap();
        assert_eq!(got, want, "{text:?}");
    }
    for c in f["times"].as_array().unwrap() {
        assert_eq!(parse_discord_time(&to_j(&c["v"])), c["at"].as_f64(), "{}", c["v"]);
    }
    for c in f["expiries"].as_array().unwrap() {
        let urls: Vec<String> = serde_json::from_value(c["urls"].clone()).unwrap();
        assert_eq!(links_expire_at(&urls), c["at"].as_f64(), "{urls:?}");
    }
}
