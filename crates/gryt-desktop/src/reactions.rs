use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gryt_core::recent_reactions as rr;

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("recent-reactions.json"))
}

fn held() -> &'static Mutex<HashMap<String, String>> {
    static HELD: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    HELD.get_or_init(|| {
        let read = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok());
        Mutex::new(read.unwrap_or_default())
    })
}

type Lists = HashMap<(String, bool, usize), Vec<String>>;

fn lists() -> &'static Mutex<Lists> {
    static LISTS: OnceLock<Mutex<Lists>> = OnceLock::new();
    LISTS.get_or_init(Default::default)
}

fn list(host: &str, by_count: bool, count: usize) -> Vec<String> {
    let key = (host.to_string(), by_count, count);
    if let Some(hit) = lists().lock().expect("reactions").get(&key) {
        return hit.clone();
    }
    let raw = held().lock().expect("reactions").get(&rr::storage_key(Some(host))).cloned();
    let now = crate::now_ms() as f64;
    let out = if by_count { rr::frequent_reactions(raw.as_deref(), now, count) } else { rr::recent_reactions(raw.as_deref(), now, count) };
    lists().lock().expect("reactions").insert(key, out.clone());
    out
}

pub fn frequent(host: &str, count: usize) -> Vec<String> {
    list(host, true, count)
}

pub fn recent(host: &str, count: usize) -> Vec<String> {
    list(host, false, count)
}

pub fn record(host: &str, src: &str) {
    lists().lock().expect("reactions").clear();
    let mut all = held().lock().expect("reactions");
    let key = rr::storage_key(Some(host));
    let next = rr::record_reaction(all.get(&key).map(String::as_str), src, crate::now_ms() as f64);
    all.insert(key, next);
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string(&*all)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}
