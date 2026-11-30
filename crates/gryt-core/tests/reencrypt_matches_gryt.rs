use base64::Engine as _;
use gryt_core::dm_archive::{self, Content, HistoryEntry, Read};
use gryt_core::reencrypt::{done_here, mark_done, reencrypt_mine, reencrypted_id, Deps, Page};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

fn squash(v: &Value) -> Value {
    match v {
        Value::String(s) if s.encode_utf16().count() > 120 => {
            json!({ "len": s.encode_utf16().count(), "sha": Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>() })
        }
        Value::Array(a) => Value::Array(a.iter().map(squash).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), squash(x))).collect()),
        other => other.clone(),
    }
}

fn expand(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(expand).collect()),
        Value::Object(o) => match (o.get("$repeat").and_then(Value::as_str), o.get("times").and_then(Value::as_u64)) {
            (Some(s), Some(n)) => json!(s.repeat(n as usize)),
            _ => Value::Object(o.iter().map(|(k, x)| (k.clone(), expand(x))).collect::<Map<_, _>>()),
        },
        other => other.clone(),
    }
}

fn entry_json(e: &HistoryEntry) -> Value {
    let mut b = json!({ "id": e.id, "senderId": e.sender_id, "sentAt": e.sent_at, "text": e.text });
    if let Some(r) = &e.reply_to {
        b["replyTo"] = json!(r);
    }
    if !e.reactions.is_empty() {
        b["reactions"] = e.reactions.iter().map(|(emoji, users)| json!({ "emoji": emoji, "users": users })).collect();
    }
    b
}

struct Harness {
    script: Value,
    log: Vec<Value>,
    page: usize,
    stops: i64,
    sends: i64,
    keeps: i64,
    clock: i64,
    ids: usize,
}

impl Deps for Harness {
    async fn fetch_older(&mut self, before: Option<String>) -> Result<Page, String> {
        self.log.push(json!(["fetch", before]));
        let p = expand(self.script["pages"].get(self.page).ok_or("no more pages")?);
        self.page += 1;
        Ok(Page { items: p["items"].as_array().unwrap().clone(), has_more: p["hasMore"] == true })
    }
    async fn send(&mut self, content: &Content) -> Result<(), String> {
        let Content::History { id, entries } = content else { panic!("not history") };
        self.log.push(json!(["send", squash(&json!({ "type": "history", "id": id, "entries": entries.iter().map(entry_json).collect::<Vec<_>>() }))]));
        self.sends += 1;
        if self.script["failSendAt"].as_i64() == Some(self.sends - 1) {
            return Err("send failed".into());
        }
        Ok(())
    }
    async fn keep(&mut self, entries: &[HistoryEntry], received_at: i64) -> Result<(), String> {
        self.log.push(json!(["keep", squash(&Value::Array(entries.iter().map(entry_json).collect())), received_at]));
        self.keeps += 1;
        if self.script["failKeepAt"].as_i64() == Some(self.keeps - 1) {
            return Err("keep failed".into());
        }
        Ok(())
    }
    fn remove(&mut self, message_id: &str) {
        self.log.push(json!(["remove", message_id]));
    }
    async fn sleep(&mut self, ms: u64) {
        self.log.push(json!(["sleep", ms]));
    }
    fn now(&mut self) -> i64 {
        self.log.push(json!(["now"]));
        self.clock += 7;
        self.clock
    }
    fn new_id(&mut self) -> String {
        self.log.push(json!(["newId"]));
        self.ids += 1;
        format!("batch-{}", self.ids)
    }
    fn stopped(&mut self) -> bool {
        let s = self.script["stopAt"].as_i64() == Some(self.stops);
        self.stops += 1;
        self.log.push(json!(["stopped", s]));
        s
    }
    fn report(&mut self, done: usize, total: usize) {
        self.log.push(json!(["report", done, total]));
    }
}

#[tokio::test]
async fn reencrypt_mine_makes_the_same_calls_as_gryt() {
    let f: Value = serde_json::from_str(include_str!("reencrypt_fixtures.json")).unwrap();
    for pair in f["reencryptedIds"].as_array().unwrap() {
        assert_eq!(reencrypted_id(pair[0].as_str().unwrap()), pair[1]);
    }
    for (n, c) in f["cases"].as_array().unwrap().iter().enumerate() {
        let mut h = Harness { script: c["script"].clone(), log: Vec::new(), page: 0, stops: 0, sends: 0, keeps: 0, clock: 1_000, ids: 0 };
        let me = c["script"]["me"].as_str().unwrap().to_string();
        let result = match reencrypt_mine(&mut h, &me).await {
            Ok(done) => json!({ "done": done }),
            Err(_) => json!("error"),
        };
        assert_eq!(result, c["result"], "case {n}");
        let want = c["log"].as_array().unwrap();
        for (i, (got, want)) in h.log.iter().zip(want).enumerate() {
            assert_eq!(got, want, "case {n}, call {i}");
        }
        assert_eq!(h.log.len(), want.len(), "case {n}");
    }
}

fn fixtures() -> Value {
    serde_json::from_str(include_str!("reencrypt_fixtures.json")).unwrap()
}

#[test]
fn the_done_list_reads_and_writes_like_gryt() {
    for c in fixtures()["done"].as_array().unwrap() {
        let (stored, id) = (c["stored"].as_str(), c["id"].as_str().unwrap());
        assert_eq!(done_here(stored, id), c["done"] == true, "{c}");
        let marked = mark_done(stored, id, 1_764_500_000_000).map(|m| serde_json::from_str::<Value>(&m).unwrap());
        let want = c["marked"].as_str().map(|m| serde_json::from_str::<Value>(m).unwrap());
        assert_eq!(marked, want, "{c}");
    }
}

#[test]
fn history_the_ts_sent_reads_back_the_same() {
    for b in fixtures()["encoded"].as_array().unwrap() {
        let bytes = base64::engine::general_purpose::STANDARD.decode(b.as_str().unwrap()).unwrap();
        let Read::Content(content) = dm_archive::read(&bytes) else { panic!("unreadable") };
        let again: Value = serde_json::from_slice(&dm_archive::encode(&content)).unwrap();
        assert_eq!(again, serde_json::from_slice::<Value>(&bytes).unwrap());
        assert_eq!(dm_archive::encode(&content).len(), bytes.len());
    }
}
