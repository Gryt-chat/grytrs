use crate::trn;
use crate::lang::tr;
use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::dm_archive::{history_batches, read_history_entry, Content, HistoryEntry};
use crate::protocol::{iso_to_ms, ms_to_iso};

pub const DELETE_GAP_MS: u64 = 3_100;
pub const FETCH_GAP_MS: u64 = 700;
pub const SWITCH: &str = "gryt.reencryptOn";
pub const DONE_KEY: &str = "gryt.reencrypted";
pub const PAGE: usize = 100;

pub fn reencrypted_id(message_id: &str) -> String {
    format!("re-{message_id}")
}

pub fn moved_toast(moved: usize) -> String {
    trn!(moved, "Encrypted {count} of your older messages", "Encrypted {count} of your older messages")
}

pub struct Page {
    pub items: Vec<Value>,
    pub has_more: bool,
}

#[allow(async_fn_in_trait)]
pub trait Deps {
    async fn fetch_older(&mut self, before: Option<String>) -> Result<Page, String>;
    async fn send(&mut self, content: &Content) -> Result<(), String>;
    async fn keep(&mut self, entries: &[HistoryEntry], received_at: i64) -> Result<(), String>;
    fn remove(&mut self, message_id: &str);
    async fn sleep(&mut self, ms: u64);
    fn now(&mut self) -> i64;
    fn new_id(&mut self) -> String;
    fn stopped(&mut self) -> bool;
    fn report(&mut self, done: usize, total: usize);
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn has_length(v: &Value) -> bool {
    match v {
        Value::Array(a) => !a.is_empty(),
        Value::String(s) => !s.is_empty(),
        _ => false,
    }
}

fn date_ms(v: &Value) -> Option<i64> {
    match v {
        Value::Null => Some(0),
        Value::String(s) => iso_to_ms(s),
        Value::Number(n) => n.as_f64().filter(|f| f.abs() <= 8.64e15).map(|f| f.trunc() as i64),
        _ => None,
    }
}

fn can_move(m: &Value, me: &str) -> bool {
    m["sender_server_id"].as_str() == Some(me)
        && truthy(&m["text"])
        && !truthy(&m["mls"])
        && !truthy(&m["sealed"])
        && !truthy(&m["mls_placeholder"])
        && !has_length(&m["attachments"])
        && !truthy(&m["poll"])
        && !truthy(&m["pinned_at"])
        && !truthy(&m["thread_id"])
}

async fn plaintext_of_mine(deps: &mut impl Deps, me: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    let mut before = None;
    loop {
        let Page { items, has_more } = deps.fetch_older(before).await?;
        out.extend(items.iter().filter(|m| can_move(m, me)).cloned());
        if !has_more || items.is_empty() || deps.stopped() {
            return Ok(out);
        }
        let oldest = items.iter().map(|m| date_ms(&m["created_at"])).collect::<Option<Vec<_>>>().ok_or(tr("Invalid time value"))?;
        before = oldest.into_iter().min().map(ms_to_iso);
        deps.sleep(FETCH_GAP_MS).await;
    }
}

fn reactions_of(m: &Value) -> Result<Vec<Value>, String> {
    let list = match &m["reactions"] {
        Value::Null => return Ok(Vec::new()),
        Value::Array(list) => list,
        _ => return Err("reactions aren't a list".into()),
    };
    let mut out = Vec::new();
    for r in list {
        if r.is_null() {
            return Err("a reaction is null".into());
        }
        let users = match &r["users"] {
            Value::Array(u) if !u.is_empty() => u.clone(),
            Value::String(s) if !s.is_empty() => s.chars().map(|c| json!(c.to_string())).collect(),
            _ => continue,
        };
        out.push(json!({ "emoji": r["src"], "users": users }));
    }
    Ok(out)
}

pub async fn reencrypt_mine(deps: &mut impl Deps, me: &str) -> Result<usize, String> {
    let mine = plaintext_of_mine(deps, me).await?;
    let ids: HashSet<&str> = mine.iter().filter_map(|m| m["message_id"].as_str()).collect();
    let mut originals = HashMap::new();
    let mut entries = Vec::new();
    for m in &mine {
        let reactions = reactions_of(m)?;
        let Some(id) = m["message_id"].as_str() else { continue };
        originals.insert(reencrypted_id(id), id.to_string());
        let mut body = json!({ "id": reencrypted_id(id), "senderId": me, "sentAt": date_ms(&m["created_at"]), "text": m["text"] });
        let reply = &m["reply_to_message_id"];
        // GRYT-2512: this can name an entry history_batches drops later, as in the TS.
        if truthy(reply) {
            body["replyTo"] = match reply.as_str() {
                Some(r) if ids.contains(r) => json!(reencrypted_id(r)),
                _ => reply.clone(),
            };
        }
        if !reactions.is_empty() {
            body["reactions"] = json!(reactions);
        }
        entries.extend(read_history_entry(&body));
    }
    let batches = history_batches(entries, || deps.new_id());
    let entries_of = |c: &Content| if let Content::History { entries, .. } = c { entries.clone() } else { Vec::new() };
    let total = batches.iter().map(|b| entries_of(b).len()).sum();
    let mut done = 0;
    deps.report(done, total);
    for batch in &batches {
        if deps.stopped() {
            return Ok(done);
        }
        deps.send(batch).await?;
        let entries = entries_of(batch);
        let now = deps.now();
        deps.keep(&entries, now).await?;
        for e in &entries {
            deps.remove(&originals[&e.id]);
            done += 1;
            deps.report(done, total);
            deps.sleep(DELETE_GAP_MS).await;
        }
    }
    Ok(done)
}

pub fn ready(on_mls: bool, problems: &crate::mls_notice::Problems, lost_history: bool, peer_key_changed: bool, peer_message_opened: bool) -> bool {
    on_mls && problems.undecryptable == 0 && problems.lost.is_none() && !lost_history && !peer_key_changed && peer_message_opened
}

fn spread(raw: Option<&str>) -> Option<serde_json::Map<String, Value>> {
    Some(match serde_json::from_str::<Value>(raw.unwrap_or("{}")).ok()? {
        Value::Object(o) => o,
        Value::Array(a) => a.into_iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
        Value::String(s) => s.chars().enumerate().map(|(i, c)| (i.to_string(), json!(c.to_string()))).collect(),
        _ => serde_json::Map::new(),
    })
}

pub fn done_here(stored: Option<&str>, id: &str) -> bool {
    let Some(raw) = serde_json::from_str::<Value>(stored.unwrap_or("{}")).ok() else { return false };
    match raw {
        Value::Object(o) => o.get(id).is_some_and(truthy),
        Value::Array(a) => id.parse::<usize>().ok().filter(|i| i.to_string() == id).and_then(|i| a.get(i)).is_some_and(truthy),
        Value::String(s) => id.parse::<usize>().ok().filter(|i| i.to_string() == id).is_some_and(|i| i < s.encode_utf16().count()),
        _ => false,
    }
}

pub fn mark_done(stored: Option<&str>, id: &str, now: i64) -> Option<String> {
    let mut all = spread(stored)?;
    all.insert(id.into(), json!(now));
    Some(Value::Object(all).to_string())
}

pub fn page_items(items: &Value) -> Result<Vec<Value>, String> {
    match items {
        Value::Null => Ok(Vec::new()),
        Value::Array(a) => Ok(a.clone()),
        _ => Err("items.filter is not a function".into()),
    }
}
