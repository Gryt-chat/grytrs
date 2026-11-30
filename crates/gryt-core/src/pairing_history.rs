use std::collections::{BTreeMap, HashSet};

use serde_json::{json, Map, Value};

use crate::dm_archive::{Archived, Reaction};
use crate::history_chunks::{self as hc, Entry, Record};
use crate::pairing::HistoryProgress;

pub const SNAPSHOT_MAX_BYTES: usize = 248 * 1024 * 1024;
pub const ENVELOPE_ENTRIES: usize = 400;
pub const PAGE_ENTRIES: usize = 180;
const MAX_CHUNKS: usize = ENVELOPE_ENTRIES + 40 * PAGE_ENTRIES;
const TOKEN_WAIT_SECS: u64 = 90;
const NETWORK_PATIENCE_SECS: u64 = 180;

pub fn to_record(scope: &str, conversation_id: &str, m: &Archived) -> Record {
    let mut message = Map::new();
    message.insert("senderId".into(), json!(m.sender_id));
    message.insert("text".into(), json!(m.text));
    message.insert("attachments".into(), Value::Object(m.attachments.clone().unwrap_or_default()));
    if let Some(d) = &m.sender_device_id {
        message.insert("senderDeviceId".into(), json!(d));
    }
    if let Some(e) = m.edited_at {
        message.insert("editedAt".into(), json!(e));
    }
    if let Some(r) = &m.reply_to {
        message.insert("replyTo".into(), json!(r));
    }
    if !m.reactions.is_empty() {
        message.insert("reactions".into(), json!(m.reactions));
    }
    Record { scope: scope.into(), conversation_id: conversation_id.into(), message_id: m.message_id.clone(), sent_at: m.sent_at, message: Value::Object(message) }
}

pub fn from_record(r: &Record) -> Option<Archived> {
    let m = r.message.as_object()?;
    let (sender_id, text, attachments) = (m.get("senderId")?.as_str()?, m.get("text")?.as_str()?, m.get("attachments")?.as_object()?);
    let attachments: Map<String, Value> = attachments
        .iter()
        .filter(|(_, k)| k.get("id").is_some_and(Value::is_string) && k.get("key").is_some_and(Value::is_string))
        .map(|(id, k)| (id.clone(), k.clone()))
        .collect();
    let reactions: Vec<Reaction> = m.get("reactions").and_then(Value::as_array).into_iter().flatten().filter_map(|r| serde_json::from_value(r.clone()).ok()).collect();
    Some(Archived {
        message_id: r.message_id.clone(),
        sent_at: r.sent_at,
        sender_id: sender_id.into(),
        sender_device_id: m.get("senderDeviceId").and_then(Value::as_str).map(str::to_string),
        text: text.into(),
        reply_to: m.get("replyTo").and_then(Value::as_str).map(str::to_string),
        attachments: (!attachments.is_empty()).then_some(attachments),
        reactions,
        edited_at: m.get("editedAt").and_then(Value::as_i64),
        shared_by: None,
        imported_from: None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    Network,
    Full,
    Missing,
    Refused,
}

pub fn store_error(status: u16) -> StoreError {
    match status {
        404 => StoreError::Missing,
        413 | 429 => StoreError::Full,
        401 => StoreError::Network,
        s if s >= 500 && s != 503 => StoreError::Network,
        _ => StoreError::Refused,
    }
}

pub type TokenFor = std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Clone)]
pub struct ServerStore {
    pub base: String,
    pub transfer: String,
    pub token: TokenFor,
}

impl ServerStore {
    async fn token(&self) -> Result<String, StoreError> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(TOKEN_WAIT_SECS);
        loop {
            if let Some(t) = (self.token)() {
                return Ok(t);
            }
            if std::time::Instant::now() > until {
                return Err(StoreError::Refused);
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }

    async fn call(&self, method: &str, n: usize, body: Option<&[u8]>) -> Result<Vec<u8>, StoreError> {
        let token = self.token().await?;
        let url = format!("{}/api/link-history/{}/{n}", self.base.trim_end_matches('/'), self.transfer);
        let sent = body.map(|bytes| crate::http::Body { content_type: "application/octet-stream", bytes });
        let r = crate::http::send(method, &url, hc::MAX_BYTES + 1024, Some(&token), sent.as_ref()).await.map_err(|_| StoreError::Network)?;
        if (200..300).contains(&r.status) { Ok(r.body) } else { Err(store_error(r.status)) }
    }

    async fn patiently(&self, method: &str, n: usize, body: Option<&[u8]>) -> Result<Vec<u8>, StoreError> {
        let start = std::time::Instant::now();
        let mut wait = 2;
        loop {
            match self.call(method, n, body).await {
                Err(StoreError::Network) if start.elapsed().as_secs() < NETWORK_PATIENCE_SECS => {
                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                    wait = (wait * 2).min(15);
                }
                other => return other,
            }
        }
    }

    pub async fn put(&self, n: usize, sealed: &[u8]) -> Result<(), StoreError> {
        self.patiently("PUT", n, Some(sealed)).await.map(drop)
    }

    pub async fn get(&self, n: usize) -> Result<Vec<u8>, StoreError> {
        self.patiently("GET", n, None).await
    }

    pub async fn delete(&self, n: usize) {
        let _ = self.call("DELETE", n, None).await;
    }
}

pub async fn takes_link_history(base: &str) -> bool {
    let url = format!("{}/info", base.trim_end_matches('/'));
    matches!(crate::http::get(&url, 256 * 1024).await, Ok(r) if r.status == 200 && serde_json::from_slice::<Value>(&r.body).is_ok_and(|v| v["linkHistory"] == json!(true)))
}

pub fn new_transfer() -> String {
    let mut b = [0u8; 18];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    crate::pairing_relay::b64(&b)
}

fn listed(n: usize, e: &Entry) -> Value {
    let mut v = serde_json::to_value(e).unwrap_or_default();
    v["n"] = json!(n);
    v
}

pub struct Sender {
    pub store: ServerStore,
    pub key: [u8; 32],
    queue: std::collections::VecDeque<(Vec<Record>, bool)>,
    unlisted: Vec<(usize, Entry)>,
    slot: usize,
    bytes: usize,
    pub progress: HistoryProgress,
    pub hold: bool,
}

impl Sender {
    pub fn new(store: ServerStore, records: &[Record]) -> Result<Sender, String> {
        let queue = hc::plan(records)?.into_iter().map(|c| (c, true)).collect();
        let progress = HistoryProgress { total: Some(records.len() as u64), ..Default::default() };
        Ok(Sender { store, key: hc::new_key(), queue, unlisted: Vec::new(), slot: 0, bytes: 0, progress, hold: false })
    }

    pub fn add_tail(&mut self, records: &[Record]) -> Result<(), String> {
        self.queue.extend(hc::plan(records)?.into_iter().map(|c| (c, false)));
        Ok(())
    }

    pub async fn upload_one(&mut self) -> Result<bool, StoreError> {
        let Some((records, capped)) = self.queue.pop_front() else { return Ok(false) };
        let (entry, sealed) = hc::seal(&self.key, &records).map_err(|_| StoreError::Refused)?;
        if capped && (self.bytes + sealed.len() > SNAPSHOT_MAX_BYTES || self.slot >= MAX_CHUNKS) {
            return Ok(self.truncate());
        }
        let n = self.slot;
        match self.store.put(n, &sealed).await {
            Ok(()) => {}
            Err(StoreError::Full) if capped => return Ok(self.truncate()),
            Err(e) => return Err(e),
        }
        self.slot += 1;
        self.bytes += sealed.len();
        self.progress.messages += entry.count as u64;
        self.progress.oldest = Some(self.progress.oldest.map_or(entry.first, |o| o.min(entry.first)));
        self.unlisted.push((n, entry));
        Ok(true)
    }

    fn truncate(&mut self) -> bool {
        self.queue.retain(|(_, capped)| !capped);
        self.progress.truncated = true;
        false
    }

    pub async fn for_envelope(&mut self, until: std::time::Instant) -> Result<hc::Manifest, StoreError> {
        while std::time::Instant::now() < until && self.unlisted.len() < ENVELOPE_ENTRIES && self.upload_one().await? {}
        let take = self.unlisted.len().min(ENVELOPE_ENTRIES);
        let chunks = self.unlisted.drain(..take).map(|(_, e)| e).collect();
        Ok(hc::Manifest { chunks })
    }

    pub async fn next_message(&mut self, finished: &mut bool) -> Result<Option<Value>, StoreError> {
        if *finished {
            return Ok(None);
        }
        while self.unlisted.len() < PAGE_ENTRIES && !self.queue.is_empty() {
            self.upload_one().await?;
        }
        if self.hold && self.unlisted.is_empty() {
            return Ok(None);
        }
        let take = self.unlisted.len().min(PAGE_ENTRIES);
        let chunks: Vec<Value> = self.unlisted.drain(..take).map(|(n, e)| listed(n, &e)).collect();
        let last = self.queue.is_empty() && self.unlisted.is_empty() && !self.hold;
        let mut m = json!({ "t": "history", "chunks": chunks });
        if let Some(t) = self.progress.total {
            m["total"] = json!(t);
        }
        if self.progress.truncated {
            m["truncated"] = json!(true);
        }
        if last {
            m["final"] = json!(true);
            *finished = true;
            self.progress.complete = true;
        }
        Ok(Some(m))
    }
}

#[derive(Debug, Clone)]
pub struct Noted {
    pub host: String,
    pub conversation_id: String,
    pub seq: u64,
    pub epoch: i64,
    pub record: Record,
}

pub type Snap = std::collections::HashMap<String, std::collections::HashMap<String, u64>>;
pub type Added = std::collections::HashMap<String, std::collections::HashMap<String, (u64, u64)>>;

pub fn tail(noted: Vec<Noted>, snap: &Snap, added: &Added) -> Vec<Record> {
    noted
        .into_iter()
        .filter(|m| snap.get(&m.host).and_then(|g| g.get(&m.conversation_id)).is_none_or(|&cut| m.seq > cut))
        .filter(|m| !added.get(&m.host).and_then(|g| g.get(&m.conversation_id)).is_some_and(|&(seq, epoch)| m.seq >= seq && m.epoch >= epoch as i64))
        .map(|m| m.record)
        .collect()
}

pub struct Receiver {
    pub store: ServerStore,
    key: Vec<u8>,
    pending: BTreeMap<usize, Entry>,
    slots: HashSet<usize>,
    ids: HashSet<String>,
    stored: HashSet<(String, String, String)>,
    pub final_seen: bool,
    pub progress: HistoryProgress,
}

impl Receiver {
    pub fn new(store: ServerStore, key: Vec<u8>) -> Receiver {
        Receiver { store, key, pending: BTreeMap::new(), slots: HashSet::new(), ids: HashSet::new(), stored: HashSet::new(), final_seen: false, progress: HistoryProgress::default() }
    }

    fn add(&mut self, n: usize, entry: Entry) -> Result<(), ()> {
        if !self.slots.insert(n) || !self.ids.insert(entry.id.clone()) {
            return Err(());
        }
        self.pending.insert(n, entry);
        Ok(())
    }

    pub fn list_manifest(&mut self, manifest: &hc::Manifest) -> Result<(), ()> {
        for (n, e) in manifest.chunks.iter().enumerate() {
            self.add(n, e.clone())?;
        }
        Ok(())
    }

    pub fn list(&mut self, message: &Value) -> Result<(), ()> {
        let chunks = message["chunks"].as_array().filter(|_| !self.final_seen).ok_or(())?;
        for c in chunks {
            let n = c["n"].as_u64().ok_or(())? as usize;
            self.add(n, hc::parse_entry(c).map_err(drop)?)?;
        }
        if let Some(t) = message["total"].as_u64() {
            self.progress.total = Some(t);
        }
        if message["truncated"] == json!(true) {
            self.progress.truncated = true;
        }
        if message["final"] == json!(true) {
            self.final_seen = true;
        }
        Ok(())
    }

    pub fn idle(&self) -> bool {
        self.pending.is_empty()
    }

    pub async fn fetch_one(&mut self, sink: &mut (dyn FnMut(Vec<Record>) -> Result<(), String> + Send)) -> Result<(), String> {
        let Some((&n, _)) = self.pending.iter().max_by_key(|(_, e)| e.last) else { return Ok(()) };
        let entry = self.pending.remove(&n).expect("just found");
        let sealed = match self.store.get(n).await {
            Ok(b) => b,
            Err(StoreError::Missing) => {
                self.progress.missing += 1;
                return Ok(());
            }
            Err(e) => return Err(format!("{e:?}")),
        };
        let Ok(records) = hc::open(&self.key, &entry, &sealed) else {
            self.progress.refused += 1;
            return Ok(());
        };
        let fresh: Vec<Record> = records.into_iter().filter(|r| self.stored.insert((r.scope.clone(), r.conversation_id.clone(), r.message_id.clone()))).collect();
        self.progress.messages += fresh.len() as u64;
        if !fresh.is_empty() {
            sink(fresh)?;
        }
        self.progress.oldest = Some(self.progress.oldest.map_or(entry.first, |o| o.min(entry.first)));
        self.store.delete(n).await;
        Ok(())
    }

    pub fn abandon(&mut self) {
        self.progress.missing += self.pending.len() as u64;
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_is_what_the_new_device_cant_read() {
        let noted = |seq, epoch, id: &str| Noted {
            host: "h".into(),
            conversation_id: "dm".into(),
            seq,
            epoch,
            record: Record { scope: "s".into(), conversation_id: "dm".into(), message_id: id.into(), sent_at: 0, message: json!({}) },
        };
        let snap: Snap = [("h".to_string(), [("dm".to_string(), 3)].into())].into();
        let added: Added = [("h".to_string(), [("dm".to_string(), (6, 2))].into())].into();
        let all = vec![
            noted(3, 1, "in the snapshot"),
            noted(4, 1, "before the add"),
            noted(5, -1, "sent before the add"),
            noted(7, 1, "old epoch, after the add"),
            noted(7, 2, "N can read it"),
            noted(8, -1, "sent after the add"),
        ];
        let ids: Vec<String> = tail(all.clone(), &snap, &added).into_iter().map(|r| r.message_id).collect();
        assert_eq!(ids, ["before the add", "sent before the add", "old epoch, after the add", "sent after the add"]);
        assert_eq!(tail(all, &Snap::new(), &Added::new()).len(), 6);
    }

    #[test]
    fn a_message_round_trips_as_a_record() {
        let mut attachments = Map::new();
        attachments.insert("f1".into(), json!({ "id": "f1", "key": "k", "name": "a.png" }));
        attachments.insert("bad".into(), json!({ "id": 3 }));
        let m = Archived {
            message_id: "m1".into(),
            sent_at: 1_760_000_000_000,
            sender_id: "u1".into(),
            sender_device_id: Some("d1".into()),
            text: "hei".into(),
            reply_to: Some("m0".into()),
            attachments: Some(attachments),
            reactions: vec![Reaction { src: "👍".into(), amount: 1, users: vec!["u2".into()] }],
            edited_at: Some(5),
            shared_by: None,
            imported_from: None,
        };
        let r = to_record("s", "dm_1", &m);
        assert_eq!(r.message["attachments"].as_object().unwrap().len(), 2);
        let back = from_record(&r).unwrap();
        assert_eq!(back.attachments.as_ref().unwrap().len(), 1, "the unopenable one is dropped");
        assert_eq!((back.text.as_str(), back.reply_to.as_deref(), back.edited_at, back.reactions.len()), ("hei", Some("m0"), Some(5), 1));
        let bare = Record { message: json!({ "text": "x" }), ..r };
        assert!(from_record(&bare).is_none());
        assert_eq!(store_error(404), StoreError::Missing);
        assert_eq!(store_error(413), StoreError::Full);
        assert_eq!(store_error(503), StoreError::Refused);
        assert_eq!(store_error(502), StoreError::Network);
    }
}
