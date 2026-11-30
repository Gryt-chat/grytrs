use base64::Engine as _;
use gryt_core::dm_archive::{self, Content, HistoryEntry};
use gryt_core::reencrypt::{mark_done, reencrypt_mine, Deps, Page};
use serde_json::{json, Value};

struct Run {
    pages: Vec<Value>,
    sent: Vec<Content>,
    ids: usize,
    stop_at: Option<i64>,
    stops: i64,
}

impl Deps for Run {
    async fn fetch_older(&mut self, _: Option<String>) -> Result<Page, String> {
        let p = if self.pages.is_empty() { json!({ "items": [], "hasMore": false }) } else { self.pages.remove(0) };
        Ok(Page { items: p["items"].as_array().cloned().unwrap_or_default(), has_more: p["hasMore"] == true })
    }
    async fn send(&mut self, content: &Content) -> Result<(), String> {
        self.sent.push(content.clone());
        Ok(())
    }
    async fn keep(&mut self, _: &[HistoryEntry], _: i64) -> Result<(), String> {
        Ok(())
    }
    fn remove(&mut self, _: &str) {}
    async fn sleep(&mut self, _: u64) {}
    fn now(&mut self) -> i64 {
        0
    }
    fn new_id(&mut self) -> String {
        self.ids += 1;
        format!("rust-batch-{}", self.ids)
    }
    fn stopped(&mut self) -> bool {
        self.stops += 1;
        self.stop_at == Some(self.stops - 1)
    }
    fn report(&mut self, _: usize, _: usize) {}
}

fn main() {
    let f: Value = serde_json::from_str(include_str!("../tests/reencrypt_fixtures.json")).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    for (n, c) in f["cases"].as_array().unwrap().iter().enumerate() {
        let pages = c["script"]["pages"].as_array().unwrap().iter().map(expand).collect();
        let mut run = Run { pages, sent: Vec::new(), ids: 0, stop_at: c["script"]["stopAt"].as_i64(), stops: 0 };
        if rt.block_on(reencrypt_mine(&mut run, c["script"]["me"].as_str().unwrap())).is_err() {
            continue;
        }
        for content in &run.sent {
            println!("{}", json!({ "case": n, "history": base64::engine::general_purpose::STANDARD.encode(dm_archive::encode(content)) }));
        }
    }
    for d in f["done"].as_array().unwrap() {
        let id = d["id"].as_str().unwrap();
        if let Some(stored) = mark_done(d["stored"].as_str(), id, 1_764_500_000_000) {
            println!("{}", json!({ "done": stored, "id": id }));
        }
    }
}

fn expand(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(expand).collect()),
        Value::Object(o) => match (o.get("$repeat").and_then(Value::as_str), o.get("times").and_then(Value::as_u64)) {
            (Some(s), Some(n)) => json!(s.repeat(n as usize)),
            _ => Value::Object(o.iter().map(|(k, x)| (k.clone(), expand(x))).collect()),
        },
        other => other.clone(),
    }
}
