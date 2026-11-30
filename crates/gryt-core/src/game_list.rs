use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::bug_report::cap_utf16;
use crate::game_programs::{ListedGame, Os};

pub const SNAPSHOT_JSON: &str = include_str!("games_snapshot.json");
pub const SOURCES: [&str; 2] = [
    "https://raw.githubusercontent.com/Gryt-chat/rich-presence/main/games.json",
    "https://cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/games.json",
];
pub const REFRESH_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
pub const FETCH_TIMEOUT_MS: u64 = 15_000;
pub const FETCH_CAP: usize = 16 * 1024 * 1024;
pub const CACHE_FILE: &str = "rich-presence-games.json";
pub const UNKNOWN_FLUSH_MS: i64 = 10 * 60 * 1000;
pub const UNKNOWN_PER_SEND: usize = 20;
const MAX_ENTRIES: usize = 50_000;
const MIN_ACCEPTABLE: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub programs: HashMap<Os, Vec<String>>,
}

impl Listed {
    pub fn for_index(&self) -> ListedGame {
        ListedGame { id: self.id.clone(), programs: self.programs.clone() }
    }
}

fn is_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

pub fn read_games_file(value: &Value) -> Vec<Listed> {
    let Some(list) = value.as_array().or_else(|| value.get("games").and_then(Value::as_array)).filter(|l| l.len() <= MAX_ENTRIES) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in list {
        let id = entry.get("id").and_then(Value::as_str).filter(|id| is_id(id));
        let name = entry.get("name").and_then(Value::as_str).map(|n| cap_utf16(crate::js::trim(n), 64)).unwrap_or_default();
        let Some(id) = id.filter(|_| !name.is_empty()) else { continue };
        let mut programs = HashMap::new();
        for os in [Os::Windows, Os::Mac, Os::Linux] {
            let names: Vec<String> = entry
                .get("programs")
                .and_then(|p| p.get(os.word()))
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_str).filter(|n| !n.is_empty() && n.encode_utf16().count() <= 128).take(8).map(String::from).collect())
                .unwrap_or_default();
            if !names.is_empty() {
                programs.insert(os, names);
            }
        }
        out.push(Listed { id: id.to_string(), name: name.to_string(), programs });
    }
    out
}

pub fn snapshot() -> Vec<Listed> {
    serde_json::from_str(SNAPSHOT_JSON).map(|v: Value| read_games_file(&v)).unwrap_or_default()
}

pub fn accept_fetched(body: &[u8]) -> Option<Vec<Listed>> {
    let entries = read_games_file(&serde_json::from_slice(body).ok()?);
    (entries.len() >= MIN_ACCEPTABLE).then_some(entries)
}

pub fn lookup(entries: Vec<Listed>) -> HashMap<String, Listed> {
    let mut by_id = HashMap::new();
    for entry in entries {
        by_id.entry(entry.id.clone()).or_insert(entry);
    }
    by_id
}

pub fn resolve_name(ours: Option<String>, downloaded: &HashMap<String, Listed>, bundled: &HashMap<String, Listed>, app_id: &str) -> Option<String> {
    ours.or_else(|| downloaded.get(app_id).or_else(|| bundled.get(app_id)).map(|l| l.name.clone()))
}

pub fn cache_json(entries: &[Listed], now: i64) -> String {
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            let mut programs = Map::new();
            for os in [Os::Windows, Os::Mac, Os::Linux] {
                if let Some(names) = e.programs.get(&os) {
                    programs.insert(os.word().into(), json!(names));
                }
            }
            json!({ "id": e.id, "name": e.name, "programs": programs })
        })
        .collect();
    json!({ "fetchedAt": now, "entries": list }).to_string()
}

pub fn read_cache(text: &str) -> Option<(i64, Vec<Listed>)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let at = v.get("fetchedAt").and_then(Value::as_i64).filter(|a| *a != 0)?;
    let entries = read_games_file(v.get("entries")?);
    (!entries.is_empty()).then_some((at, entries))
}

pub fn is_stale(fetched_at: Option<i64>, now: i64) -> bool {
    fetched_at.is_none_or(|at| now - at >= REFRESH_INTERVAL_MS)
}

pub fn unknown_apps_endpoint(base: &str) -> String {
    format!("{}/v1/unknown-apps", base.trim_end_matches('/'))
}

#[derive(Default)]
pub struct UnknownQueue {
    pending: Vec<String>,
    sent: HashSet<String>,
}

impl UnknownQueue {
    pub fn note(&mut self, app_id: &str) -> bool {
        let ok = (17..=20).contains(&app_id.len()) && app_id.bytes().all(|b| b.is_ascii_digit());
        if !ok || self.sent.contains(app_id) || self.pending.iter().any(|p| p == app_id) {
            return false;
        }
        self.pending.push(app_id.to_string());
        true
    }

    pub fn batch(&self) -> Vec<String> {
        self.pending.iter().take(UNKNOWN_PER_SEND).cloned().collect()
    }

    pub fn sent(&mut self, ids: &[String]) {
        self.pending.retain(|p| !ids.contains(p));
        self.sent.extend(ids.iter().cloned());
    }
}

pub fn unknown_body(ids: &[String]) -> String {
    json!({ "ids": ids }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snapshot_names_games() {
        let by_id = lookup(snapshot());
        assert!(by_id.len() > 20_000);
        assert_eq!(by_id.get("356875221078245376").map(|g| g.name.as_str()), Some("Overwatch"));
    }

    #[test]
    fn a_bad_entry_is_one_game_missing() {
        let v = json!({ "games": [
            { "id": "12", "name": " Game ", "programs": { "win32": ["a.exe", "", 5], "darwin": [] } },
            { "id": "x", "name": "No" }, { "id": "13", "name": "  " }, 7
        ] });
        let read = read_games_file(&v);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].name, "Game");
        assert_eq!(read[0].programs, HashMap::from([(Os::Windows, vec!["a.exe".to_string()])]));
        assert!(accept_fetched(v.to_string().as_bytes()).is_none());
    }

    #[test]
    fn the_cache_reads_back_and_goes_stale_after_a_day() {
        let entries = read_games_file(&json!([{ "id": "5", "name": "A", "programs": { "linux": ["a"] } }]));
        let (at, back) = read_cache(&cache_json(&entries, 1_000)).unwrap();
        assert_eq!((at, back), (1_000, entries));
        assert!(!is_stale(Some(1_000), 1_000 + REFRESH_INTERVAL_MS - 1));
        assert!(is_stale(Some(1_000), 1_000 + REFRESH_INTERVAL_MS) && is_stale(None, 0));
    }

    #[test]
    fn names_come_from_ours_then_downloaded_then_the_snapshot() {
        let one = |n: &str| lookup(vec![Listed { id: "5".into(), name: n.into(), programs: HashMap::new() }]);
        assert_eq!(resolve_name(Some("Ours".into()), &one("D"), &one("B"), "5").as_deref(), Some("Ours"));
        assert_eq!(resolve_name(None, &one("D"), &one("B"), "5").as_deref(), Some("D"));
        assert_eq!(resolve_name(None, &HashMap::new(), &one("B"), "5").as_deref(), Some("B"));
        assert_eq!(resolve_name(None, &HashMap::new(), &HashMap::new(), "5"), None);
    }

    #[test]
    fn unknown_ids_go_once_in_batches_of_twenty() {
        let mut q = UnknownQueue::default();
        assert!(!q.note("123") && !q.note("12345678901234567x"));
        for i in 0..25u64 {
            assert!(q.note(&format!("{}", 10_000_000_000_000_000u64 + i)));
        }
        assert!(!q.note("10000000000000000"));
        let first = q.batch();
        assert_eq!(first.len(), UNKNOWN_PER_SEND);
        q.sent(&first);
        assert_eq!(q.batch().len(), 5);
        assert!(!q.note(&first[0]));
    }
}
