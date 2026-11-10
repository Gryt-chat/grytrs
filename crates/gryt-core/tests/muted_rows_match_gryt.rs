//! `muted_rows_fixtures.jsonl` is what the client's own `hiddenMutedRows` gives for 200
//! random sidebars, run in Gryt's dev Electron through a dynamic import over CDP.

use gryt_core::notification_prefs::{hidden_muted_rows, Level, Prefs, ServerPrefs};
use gryt_core::sidebar::Item;
use serde_json::Value;

fn level(v: &Value) -> Option<Level> {
    v.as_str().and_then(Level::parse)
}

fn prefs(v: &Value) -> Prefs {
    let mut p = Prefs { global: level(&v["global"]).unwrap_or_default(), ..Default::default() };
    for (host, s) in v["servers"].as_object().unwrap() {
        let map = |key: &str| {
            s[key].as_object().map(|m| m.iter().filter_map(|(k, l)| Some((k.clone(), level(l)?))).collect()).unwrap_or_default()
        };
        p.servers.insert(host.clone(), ServerPrefs { server: level(&s["server"]), folders: map("folders"), channels: map("channels") });
    }
    p
}

#[test]
fn hidden_muted_rows_match_gryt() {
    let mut n = 0;
    for line in include_str!("muted_rows_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let items: Vec<Item> = serde_json::from_value(f["items"].clone()).unwrap();
        let defaults: Vec<(String, Option<Level>)> = f["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["id"].as_str().unwrap().to_string(), level(&c["defaultNotificationLevel"])))
            .collect();
        let keep: Vec<String> = serde_json::from_value(f["keep"].clone()).unwrap();
        let (rows, hidden) = hidden_muted_rows(&prefs(&f["prefs"]), "h", &items, &defaults, &keep);
        let want: Vec<String> = serde_json::from_value(f["rows"].clone()).unwrap();
        assert_eq!(rows.into_iter().collect::<Vec<_>>(), want, "rows for case {n}");
        assert_eq!(hidden, f["channels_hidden"].as_u64().unwrap() as usize, "count for case {n}");
        n += 1;
    }
    assert_eq!(n, 200);
}
