use crate::trn;
use crate::lang::tr;
use crate::voice_note::{self, VoiceNote};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::mls_store;
use crate::server_pins::base64url_decode;

pub const VERSION: u64 = 1;
const MAX_ID: usize = 64;
const LINE_MAX: usize = 100;
const MAX_TEXT: usize = 32_000;
const MAX_ATTACHMENTS: usize = 10;
const MAX_LABEL: usize = 255;
const MAX_EMOJI_CODE_POINTS: usize = 12;
const MAX_HISTORY_ENTRIES: usize = 200;
const MAX_HISTORY_REACTIONS: usize = 20;
const MAX_REACTION_USERS: usize = 50;
const ARCHIVE_LABEL: &str = "gryt-rs-dm-archive-v1";

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    pub sender_id: String,
    pub sent_at: i64,
    pub text: String,
    pub reply_to: Option<String>,
    pub attachments: Option<Map<String, Value>>,
    pub reactions: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportEntry {
    pub id: String,
    pub sent_at: i64,
    pub text: String,
    pub attachments: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Message { id: String, text: String, reply_to: Option<String>, attachments: Option<Map<String, Value>> },
    // None keeps the files; Some is the whole new set, and an empty map removes them all.
    Edit { id: String, text: String, attachments: Option<Map<String, Value>> },
    Delete { id: String },
    Reaction { id: String, emoji: String, add: bool },
    History { id: String, entries: Vec<HistoryEntry> },
    Import { id: String, entries: Vec<ImportEntry> },
    ImportBundle { id: String, attachments: Map<String, Value> },
}

impl Content {
    pub fn id(&self) -> &str {
        match self {
            Content::Message { id, .. } | Content::Edit { id, .. } | Content::Delete { id } | Content::Reaction { id, .. } => id,
            Content::History { id, .. } | Content::Import { id, .. } | Content::ImportBundle { id, .. } => id,
        }
    }
}

pub fn notification_line(content: &Content) -> Option<String> {
    let Content::Message { text, attachments, .. } = content else { return None };
    if let Some(first) = text.split('\n').map(crate::js::trim).find(|s| !s.is_empty()) {
        let chars: Vec<char> = first.chars().collect();
        return Some(if chars.len() > LINE_MAX { chars[..LINE_MAX - 1].iter().collect::<String>() + "…" } else { first.into() });
    }
    let files: Vec<&Value> = attachments.iter().flat_map(Map::values).collect();
    let pictures = files.iter().all(|f| f["mime"].as_str().is_some_and(|m| m.starts_with("image/")));
    match (files.len(), pictures) {
        (0, _) => None,
        (1, _) if files[0]["voice"].is_object() => Some(tr(voice_note::LINE).into()),
        (1, true) => Some(tr("Sent a picture").into()),
        (1, false) => Some(tr("Sent a file").into()),
        (n, true) => Some(trn!(n, "Sent {count} picture", "Sent {count} pictures")),
        (n, false) => Some(trn!(n, "Sent {count} file", "Sent {count} files")),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    Content(Content),
    Newer,
    Junk,
}

fn is_id(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty() && s.encode_utf16().count() <= MAX_ID).map(String::from)
}

fn is_text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| s.encode_utf16().count() <= MAX_TEXT).map(String::from)
}

fn is_count(v: &Value) -> Option<i64> {
    v.as_i64().filter(|n| *n >= 0 && *n <= (1i64 << 53) - 1).filter(|_| v.is_u64())
}

fn is_reaction_emoji(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let custom = s.len() >= 4 && s.starts_with(':') && s.ends_with(':') && (2..=32).contains(&(s.len() - 2)) && s[1..s.len() - 1].chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let points: Vec<char> = s.chars().collect();
    let unicode = (1..=MAX_EMOJI_CODE_POINTS).contains(&points.len())
        && points.iter().all(|&c| crate::emoji_props::emoji_part(c))
        && points.iter().any(|&c| crate::emoji_props::emoji_base(c));
    (custom || unicode).then(|| s.to_string())
}

fn decodes_to(v: &Value, bytes: usize) -> bool {
    v.as_str().and_then(base64url_decode).is_some_and(|b| b.len() == bytes)
}

fn read_attachments(v: &Value) -> Option<Map<String, Value>> {
    let map = v.as_object()?;
    if map.len() > MAX_ATTACHMENTS {
        return None;
    }
    let mut out = Map::new();
    for (upload, key) in map {
        let ok_upload = !upload.is_empty() && upload.len() <= 128 && upload.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !ok_upload || is_id(&key["id"]).is_none() || !decodes_to(&key["key"], 32) || !decodes_to(&key["iv"], 12) {
            return None;
        }
        let mut k = Map::new();
        for f in ["id", "key", "iv"] {
            k.insert(f.into(), key[f].clone());
        }
        for f in ["name", "mime"] {
            match key.get(f) {
                None => {}
                Some(v) if v.as_str().is_some_and(|s| s.encode_utf16().count() <= MAX_LABEL) => {
                    k.insert(f.into(), v.clone());
                }
                _ => return None,
            }
        }
        for f in ["size", "width", "height"] {
            match key.get(f) {
                None => {}
                Some(v) if is_count(v).is_some() => {
                    k.insert(f.into(), v.clone());
                }
                _ => return None,
            }
        }
        if let Some(note) = VoiceNote::read(&key["voice"]) {
            k.insert("voice".into(), json!(note));
        }
        out.insert(upload.clone(), Value::Object(k));
    }
    Some(out)
}

pub fn read_history_entry(v: &Value) -> Option<HistoryEntry> {
    let mut e = HistoryEntry {
        id: is_id(&v["id"])?,
        sender_id: is_id(&v["senderId"])?,
        sent_at: is_count(&v["sentAt"])?,
        text: is_text(&v["text"])?,
        reply_to: None,
        attachments: None,
        reactions: Vec::new(),
    };
    if !v.is_object() {
        return None;
    }
    if let Some(r) = v.get("replyTo") {
        e.reply_to = Some(is_id(r)?);
    }
    if let Some(a) = v.get("attachments") {
        e.attachments = Some(read_attachments(a)?);
    }
    if let Some(rs) = v.get("reactions") {
        let rs = rs.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_HISTORY_REACTIONS)?;
        for r in rs {
            let users = r["users"].as_array().filter(|u| !u.is_empty() && u.len() <= MAX_REACTION_USERS)?;
            let users = users.iter().map(is_id).collect::<Option<Vec<_>>>()?;
            e.reactions.push((is_reaction_emoji(&r["emoji"])?, users));
        }
    }
    Some(e)
}

fn read_import_entry(v: &Value) -> Option<ImportEntry> {
    if !v.is_object() {
        return None;
    }
    let mut e = ImportEntry { id: is_id(&v["id"])?, sent_at: is_count(&v["sentAt"])?, text: is_text(&v["text"])?, attachments: None };
    if let Some(a) = v.get("attachments") {
        e.attachments = Some(read_attachments(a)?);
    }
    Some(e)
}

pub fn read_import_bundle(bytes: &[u8]) -> Option<Vec<ImportEntry>> {
    let raw: Value = serde_json::from_slice(bytes).ok()?;
    if raw["v"] != json!(VERSION) {
        return None;
    }
    raw["entries"].as_array()?.iter().map(read_import_entry).collect()
}

const DISCORD_EPOCH: i64 = 1_420_070_400_000;

fn from_raw(raw: &Value) -> Option<Content> {
    if raw["v"] != json!(VERSION) {
        return None;
    }
    let id = is_id(&raw["id"])?;
    match raw["type"].as_str()? {
        "history" => {
            let entries = raw["entries"].as_array().filter(|e| !e.is_empty() && e.len() <= MAX_HISTORY_ENTRIES)?;
            Some(Content::History { id, entries: entries.iter().map(read_history_entry).collect::<Option<_>>()? })
        }
        "message" => {
            let text = is_text(&raw["text"])?;
            let reply_to = match raw.get("replyTo") {
                None => None,
                Some(r) => Some(is_id(r)?),
            };
            let attachments = match raw.get("attachments") {
                None => None,
                Some(a) => Some(read_attachments(a)?),
            };
            Some(Content::Message { id, text, reply_to, attachments })
        }
        "import" if raw["source"] == "discord" => {
            let entries = raw["entries"].as_array().filter(|e| !e.is_empty() && e.len() <= MAX_HISTORY_ENTRIES)?;
            Some(Content::Import { id, entries: entries.iter().map(read_import_entry).collect::<Option<_>>()? })
        }
        "import_bundle" if raw["source"] == "discord" => {
            let attachments = read_attachments(&raw["attachments"]).filter(|a| a.len() == 1)?;
            Some(Content::ImportBundle { id, attachments })
        }
        "edit" => {
            let attachments = match raw.get("attachments") {
                None => None,
                Some(a) => Some(read_attachments(a)?),
            };
            Some(Content::Edit { id, text: is_text(&raw["text"])?, attachments })
        }
        "delete" => Some(Content::Delete { id }),
        "reaction" => {
            let add = match raw["action"].as_str()? {
                "add" => true,
                "remove" => false,
                _ => return None,
            };
            Some(Content::Reaction { id, emoji: is_reaction_emoji(&raw["emoji"])?, add })
        }
        _ => None,
    }
}

const KNOWN: [&str; 7] = ["message", "edit", "delete", "reaction", "history", "import", "import_bundle"];

pub fn read(bytes: &[u8]) -> Read {
    let Ok(raw) = std::str::from_utf8(bytes).map_err(drop).and_then(|s| serde_json::from_str::<Value>(s).map_err(drop)) else {
        return Read::Junk;
    };
    if !raw.is_object() {
        return Read::Junk;
    }
    if let Some(c) = from_raw(&raw) {
        return Read::Content(c);
    }
    let kind = raw["type"].as_str().unwrap_or_default();
    let named = !kind.is_empty() && kind.len() <= 32 && kind.starts_with(|c: char| c.is_ascii_lowercase()) && kind.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    let newer = named
        && if raw["v"] == json!(VERSION) {
            !KNOWN.contains(&kind) && is_id(&raw["id"]).is_some()
        } else {
            raw["v"].as_u64().is_some_and(|v| v > VERSION)
        };
    if newer { Read::Newer } else { Read::Junk }
}

fn import_body(e: &ImportEntry) -> Value {
    let mut b = json!({ "id": e.id, "sentAt": e.sent_at, "text": e.text });
    if let Some(a) = e.attachments.as_ref().filter(|a| !a.is_empty()) {
        b["attachments"] = Value::Object(a.clone());
    }
    b
}

pub fn encode_import_bundle(entries: &[ImportEntry]) -> Vec<u8> {
    serde_json::to_vec(&json!({ "v": VERSION, "entries": entries.iter().map(import_body).collect::<Vec<_>>() })).expect("entries serialise")
}

fn history_body(e: &HistoryEntry) -> Value {
    let mut b = json!({ "id": e.id, "senderId": e.sender_id, "sentAt": e.sent_at, "text": e.text });
    if let Some(r) = &e.reply_to { b["replyTo"] = json!(r); }
    if let Some(a) = &e.attachments { b["attachments"] = Value::Object(a.clone()); }
    if !e.reactions.is_empty() { b["reactions"] = e.reactions.iter().map(|(emoji, users)| json!({ "emoji": emoji, "users": users })).collect(); }
    b
}

pub fn encode(content: &Content) -> Vec<u8> {
    let body = match content {
        Content::Message { id, text, reply_to, attachments } => {
            let mut b = json!({ "v": VERSION, "type": "message", "id": id, "text": text });
            if let Some(r) = reply_to {
                b["replyTo"] = json!(r);
            }
            if let Some(a) = attachments.as_ref().filter(|a| !a.is_empty()) {
                b["attachments"] = Value::Object(a.clone());
            }
            b
        }
        Content::Edit { id, text, attachments } => {
            let mut b = json!({ "v": VERSION, "type": "edit", "id": id, "text": text });
            if let Some(a) = attachments {
                b["attachments"] = Value::Object(a.clone());
            }
            b
        }
        Content::Delete { id } => json!({ "v": VERSION, "type": "delete", "id": id }),
        Content::Reaction { id, emoji, add } => json!({ "v": VERSION, "type": "reaction", "id": id, "emoji": emoji, "action": if *add { "add" } else { "remove" } }),
        Content::Import { id, entries } => json!({ "v": VERSION, "type": "import", "id": id, "source": "discord", "entries": entries.iter().map(import_body).collect::<Vec<_>>() }),
        Content::ImportBundle { id, attachments } => json!({ "v": VERSION, "type": "import_bundle", "id": id, "source": "discord", "attachments": attachments }),
        Content::History { id, entries } => json!({ "v": VERSION, "type": "history", "id": id, "entries": entries.iter().map(history_body).collect::<Vec<_>>() }),
    };
    serde_json::to_vec(&body).expect("content serialises")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    pub src: String,
    pub amount: usize,
    pub users: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Archived {
    pub message_id: String,
    pub sent_at: i64,
    pub sender_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_device_id: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_from: Option<String>,
}

pub fn apply_reaction(reactions: &mut Vec<Reaction>, emoji: &str, user: &str, add: bool) {
    match (reactions.iter_mut().find(|r| r.src == emoji), add) {
        (None, true) => reactions.push(Reaction { src: emoji.into(), amount: 1, users: vec![user.into()] }),
        (Some(r), true) if !r.users.iter().any(|u| u == user) => {
            r.users.push(user.into());
            r.amount = r.users.len();
        }
        (Some(r), false) => {
            r.users.retain(|u| u != user);
            r.amount = r.users.len();
        }
        _ => {}
    }
    reactions.retain(|r| r.amount > 0);
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Archive {
    pub conversations: BTreeMap<String, Vec<Archived>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outbox: Vec<Outboxed>,
    // The highest seq of the old phone app's groups already handed over, per conversation.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub old_read: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outboxed {
    pub conversation_id: String,
    pub id: String,
    pub text: String,
    pub reply_to: Option<String>,
    pub at: i64,
    // The send as it goes on the wire; outboxes from before it only held plain messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    // Upload id to the file on this device, to upload again if the server swept it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub local: BTreeMap<String, String>,
}

impl Outboxed {
    pub fn new(conversation_id: &str, content: &Content, files: &[String], at: i64) -> Self {
        let (text, reply_to) = match content {
            Content::Message { text, reply_to, .. } => (text.clone(), reply_to.clone()),
            _ => (String::new(), None),
        };
        let wire = String::from_utf8(encode(content)).ok();
        Self { conversation_id: conversation_id.into(), id: content.id().into(), text, reply_to, at, content: wire, files: files.to_vec(), local: BTreeMap::new() }
    }

    pub fn content(&self) -> Content {
        match self.content.as_deref().map(|c| read(c.as_bytes())) {
            Some(Read::Content(c)) => c,
            _ => Content::Message { id: self.id.clone(), text: self.text.clone(), reply_to: self.reply_to.clone(), attachments: None },
        }
    }

    pub fn is_message(&self) -> bool {
        matches!(self.content(), Content::Message { .. })
    }
}

pub const MAX_HISTORY_BATCH_BYTES: usize = 48 * 1024;

pub fn history_batches(mut entries: Vec<HistoryEntry>, mut new_id: impl FnMut() -> String) -> Vec<Content> {
    let size = |batch: &[HistoryEntry]| encode(&Content::History { id: "x".repeat(MAX_ID), entries: batch.to_vec() }).len();
    entries.sort_by_key(|e| e.sent_at);
    let mut out: Vec<Vec<HistoryEntry>> = Vec::new();
    let mut batch: Vec<HistoryEntry> = Vec::new();
    for e in entries {
        if read_history_entry(&history_body(&e)).is_none() || size(std::slice::from_ref(&e)) > MAX_HISTORY_BATCH_BYTES {
            continue;
        }
        batch.push(e);
        if batch.len() > MAX_HISTORY_ENTRIES || size(&batch) > MAX_HISTORY_BATCH_BYTES {
            let last = batch.pop().expect("just pushed");
            out.push(std::mem::take(&mut batch));
            batch.push(last);
        }
    }
    if !batch.is_empty() {
        out.push(batch);
    }
    out.into_iter().map(|entries| Content::History { id: new_id(), entries }).collect()
}

const MAX_FILES_PER_SEND: usize = 10;

pub fn import_batches(mut entries: Vec<ImportEntry>, mut new_id: impl FnMut() -> String) -> Vec<Content> {
    let size = |batch: &[ImportEntry]| encode(&Content::Import { id: "x".repeat(MAX_ID), entries: batch.to_vec() }).len();
    entries.sort_by_key(|e| e.sent_at);
    let mut sized: Vec<Vec<ImportEntry>> = Vec::new();
    let mut batch: Vec<ImportEntry> = Vec::new();
    for e in entries {
        if read_import_entry(&import_body(&e)).is_none() || size(std::slice::from_ref(&e)) > MAX_HISTORY_BATCH_BYTES {
            continue;
        }
        batch.push(e);
        if batch.len() > MAX_HISTORY_ENTRIES || size(&batch) > MAX_HISTORY_BATCH_BYTES {
            let last = batch.pop().expect("just pushed");
            sized.push(std::mem::take(&mut batch));
            batch.push(last);
        }
    }
    if !batch.is_empty() {
        sized.push(batch);
    }
    let mut out = Vec::new();
    for batch in sized {
        let mut current: Vec<ImportEntry> = Vec::new();
        let mut files = 0;
        for e in batch {
            let count = e.attachments.as_ref().map_or(0, Map::len);
            if !current.is_empty() && files + count > MAX_FILES_PER_SEND {
                out.push(Content::Import { id: new_id(), entries: std::mem::take(&mut current) });
                files = 0;
            }
            current.push(e);
            files += count;
        }
        if !current.is_empty() {
            out.push(Content::Import { id: new_id(), entries: current });
        }
    }
    out
}

impl Archive {
    pub fn history(&self, conversation_id: &str) -> Vec<HistoryEntry> {
        self.messages(conversation_id)
            .iter()
            .map(|m| HistoryEntry {
                id: m.message_id.clone(),
                sender_id: m.sender_id.clone(),
                sent_at: m.sent_at,
                text: m.text.clone(),
                reply_to: m.reply_to.clone(),
                attachments: m.attachments.clone().filter(|a| !a.is_empty()),
                reactions: m.reactions.iter().map(|r| (r.src.clone(), r.users.clone())).collect(),
            })
            .collect()
    }

    // Newest first, over every conversation.
    pub fn find(&self, query: &str, most: usize) -> Vec<(String, Archived)> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(&String, &Archived)> = self.conversations.iter().flat_map(|(c, ms)| ms.iter().map(move |m| (c, m))).filter(|(_, m)| m.text.to_lowercase().contains(&needle)).collect();
        hits.sort_by_key(|(_, m)| std::cmp::Reverse(m.sent_at));
        hits.into_iter().take(most).map(|(c, m)| (c.clone(), m.clone())).collect()
    }

    pub fn messages(&self, conversation_id: &str) -> &[Archived] {
        self.conversations.get(conversation_id).map_or(&[], Vec::as_slice)
    }

    fn put(&mut self, conversation_id: &str, m: Archived) {
        let list = self.conversations.entry(conversation_id.into()).or_default();
        list.retain(|x| x.message_id != m.message_id);
        let at = list.partition_point(|x| x.sent_at <= m.sent_at);
        list.insert(at, m);
    }

    pub fn adopt(&mut self, conversation_id: &str, m: Archived) {
        self.put(conversation_id, m);
    }

    // History handed over again leaves this device's copy of a message alone.
    pub fn adopt_missing(&mut self, conversation_id: &str, m: Archived) {
        if !self.messages(conversation_id).iter().any(|x| x.message_id == m.message_id) {
            self.put(conversation_id, m);
        }
    }

    pub fn apply(&mut self, conversation_id: &str, sender_id: &str, sender_device_id: Option<&str>, content: Content, at: i64) {
        let find = |a: &Self, id: &str| a.messages(conversation_id).iter().find(|m| m.message_id == id).cloned();
        match content {
            Content::Import { entries, .. } => {
                for e in entries.into_iter().filter(|e| (DISCORD_EPOCH..=at).contains(&e.sent_at)) {
                    if find(self, &e.id).is_some() {
                        continue;
                    }
                    let m = Archived { message_id: e.id, sent_at: e.sent_at, sender_id: sender_id.into(), sender_device_id: None, text: e.text, reply_to: None, attachments: e.attachments, reactions: Vec::new(), edited_at: None, shared_by: None, imported_from: Some("discord".into()) };
                    self.put(conversation_id, m);
                }
            }
            Content::ImportBundle { .. } => {}
            Content::History { entries, .. } => {
                for e in entries {
                    if find(self, &e.id).is_some() {
                        continue;
                    }
                    let reactions = e.reactions.into_iter().map(|(src, users)| Reaction { src, amount: users.len(), users }).collect();
                    let m = Archived { message_id: e.id, sent_at: e.sent_at.min(at), sender_id: e.sender_id, sender_device_id: None, text: e.text, reply_to: e.reply_to, attachments: e.attachments, reactions, edited_at: None, shared_by: Some(sender_id.into()), imported_from: None };
                    self.put(conversation_id, m);
                }
            }
            Content::Reaction { id, emoji, add } => {
                if let Some(mut m) = find(self, &id) {
                    apply_reaction(&mut m.reactions, &emoji, sender_id, add);
                    self.put(conversation_id, m);
                }
            }
            Content::Message { id, text, reply_to, attachments } => {
                let existing = find(self, &id);
                if existing.as_ref().is_some_and(|e| e.sender_id != sender_id) {
                    return;
                }
                let m = Archived {
                    message_id: id,
                    sent_at: existing.as_ref().map_or(at, |e| e.sent_at),
                    sender_id: sender_id.into(),
                    sender_device_id: sender_device_id.map(String::from),
                    text,
                    reply_to,
                    attachments,
                    reactions: existing.map(|e| e.reactions).unwrap_or_default(),
                    edited_at: None,
                    shared_by: None,
                    imported_from: None,
                };
                self.put(conversation_id, m);
            }
            Content::Edit { id, text, attachments } => {
                if let Some(mut m) = find(self, &id).filter(|m| m.sender_id == sender_id) {
                    m.text = text;
                    if let Some(a) = attachments {
                        m.attachments = (!a.is_empty()).then_some(a);
                    }
                    m.edited_at = Some(at);
                    self.put(conversation_id, m);
                }
            }
            Content::Delete { id } => {
                if find(self, &id).is_some_and(|m| m.sender_id == sender_id) {
                    if let Some(list) = self.conversations.get_mut(conversation_id) {
                        list.retain(|m| m.message_id != id);
                    }
                }
            }
        }
    }

    pub fn seal(&self, seed: &[u8], scope: &str) -> Vec<u8> {
        mls_store::seal_as(ARCHIVE_LABEL, seed, scope, &serde_json::to_vec(self).expect("archive serialises"))
    }

    pub fn open(seed: &[u8], scope: &str, sealed: &[u8]) -> Result<Self, String> {
        let plain = mls_store::open_as(ARCHIVE_LABEL, seed, scope, sealed)?;
        serde_json::from_slice(&plain).map_err(|_| "That archive is damaged.".to_string())
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn finds_words_in_every_conversation_newest_first() {
        let mut a = Archive::default();
        let mut say = |c: &str, id: &str, text: &str, at| a.apply(c, "u", None, Content::Message { id: id.into(), text: text.into(), reply_to: None, attachments: None }, at);
        say("x", "1", "Coffee later?", 1);
        say("y", "2", "more COFFEE", 2);
        say("y", "3", "tea", 3);
        let ids = |q: &str, n| a.find(q, n).into_iter().map(|(c, m)| (c, m.message_id)).collect::<Vec<_>>();
        assert_eq!(ids(" coffee ", 9), [("y".to_string(), "2".to_string()), ("x".into(), "1".into())]);
        assert_eq!(ids("coffee", 1).len(), 1);
        assert!(ids(" ", 9).is_empty());
    }

    #[test]
    fn a_voice_message_keeps_its_wave_and_a_broken_one_is_still_a_file() {
        let key = |voice: Value| json!({ "v": VERSION, "type": "message", "id": "m1", "text": "", "attachments": { "f1": { "id": "a", "key": crate::pairing_relay::b64(&[1; 32]), "iv": crate::pairing_relay::b64(&[2; 12]), "mime": "audio/mp4", "voice": voice, "later": 1 } } });
        let file = |v: Value| match from_raw(&v) {
            Some(c @ Content::Message { .. }) => (notification_line(&c), match c { Content::Message { attachments, .. } => attachments.unwrap()["f1"].clone(), _ => unreachable!() }),
            _ => panic!("unread"),
        };
        let (line, kept) = file(key(json!({ "seconds": 4, "wave": "0gv" })));
        assert_eq!((line.as_deref(), &kept["voice"]["wave"]), (Some("Sent a voice message"), &json!("0gv")));
        let (line, kept) = file(key(json!({ "seconds": -4 })));
        assert_eq!((line.as_deref(), kept.get("voice")), (Some("Sent a file"), None));
    }

    #[test]
    fn an_outbox_survives_sealing_and_old_archives_still_open() {
        let mut a = Archive::default();
        a.outbox.push(Outboxed { conversation_id: "dm_1".into(), id: "m1".into(), text: "hei".into(), reply_to: None, at: 5, ..Default::default() });
        let seed = [7u8; 32];
        assert_eq!(Archive::open(&seed, "s", &a.seal(&seed, "s")).unwrap().outbox, a.outbox);
        let old: Archive = serde_json::from_str(r#"{"conversations":{}}"#).unwrap();
        assert!(old.outbox.is_empty());
    }

    #[test]
    fn every_kind_of_send_comes_back_out_of_the_outbox_whole() {
        let files = Map::from_iter([("f1".to_string(), json!({ "id": "a", "key": crate::pairing_relay::b64(&[1; 32]), "iv": crate::pairing_relay::b64(&[2; 12]), "mime": "image/png" }))]);
        let sends = [
            Content::Message { id: "m1".into(), text: "hei".into(), reply_to: Some("m0".into()), attachments: Some(files.clone()) },
            Content::Edit { id: "m1".into(), text: "hallo".into(), attachments: Some(files) },
            Content::Delete { id: "m1".into() },
            Content::Reaction { id: "m1".into(), emoji: "👍".into(), add: true },
        ];
        for c in sends {
            let o = Outboxed::new("dm_1", &c, &["f1".into()], 5);
            let back: Outboxed = serde_json::from_slice(&serde_json::to_vec(&o).unwrap()).unwrap();
            assert_eq!((back.content(), back.files.as_slice(), back.is_message()), (c.clone(), &["f1".to_string()][..], matches!(c, Content::Message { .. })));
        }
        let old: Outboxed = serde_json::from_str(r#"{"conversationId":"dm_1","id":"m1","text":"hei","replyTo":null,"at":5}"#).unwrap();
        assert_eq!(old.content(), Content::Message { id: "m1".into(), text: "hei".into(), reply_to: None, attachments: None });
    }

    #[test]
    fn imports_are_read_checked_and_filed_under_the_sender() {
        let body = br#"{"v":1,"type":"import","id":"i1","source":"discord","entries":[{"id":"d1","sentAt":1700000000000,"text":"old"},{"id":"d2","sentAt":1000,"text":"too old"}]}"#;
        let Read::Content(content) = read(body) else { panic!("unread") };
        assert_eq!(read(&encode(&content)), Read::Content(content.clone()));
        let mut a = Archive::default();
        a.apply("dm", "alice", None, content, 1_800_000_000_000);
        let m = a.messages("dm");
        assert_eq!((m.len(), m[0].sender_id.as_str(), m[0].imported_from.as_deref()), (1, "alice", Some("discord")));
        assert_eq!(read(br#"{"v":1,"type":"import","id":"i1","source":"slack","entries":[{"id":"d1","sentAt":1,"text":"x"}]}"#), Read::Junk);
        assert!(read_import_bundle(br#"{"v":1,"entries":[{"id":"d1","sentAt":1700000000000,"text":"hi"}]}"#).is_some_and(|e| e.len() == 1));
        assert!(read_import_bundle(br#"{"v":1,"entries":[{"id":"","sentAt":1,"text":"hi"}]}"#).is_none());
    }
}

#[cfg(test)]
mod emoji_tests {
    use super::*;

    #[test]
    fn reactions_are_what_gryt_takes() {
        for (v, ok) in [("👍", true), ("👍🏽", true), ("🇳🇴", true), ("1️⃣", true), ("#️⃣", true), (":party_parrot:", true), ("a", false), ("hello", false), ("👍a", false), ("©", true), ("#", false), ("\u{200d}", false), ("❤️", true), ("👨‍👩‍👧‍👦", true), ("★", false), ("→", false)] {
            assert_eq!(is_reaction_emoji(&Value::from(v)).is_some(), ok, "{v:?}");
        }
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    fn entry(i: i64, text: &str) -> HistoryEntry {
        HistoryEntry { id: format!("m{i}"), sender_id: "u".into(), sent_at: i, text: text.into(), reply_to: None, attachments: None, reactions: Vec::new() }
    }

    #[test]
    fn a_shared_row_dated_after_it_arrived_is_dated_when_it_arrived() {
        let mut a = Archive::default();
        a.apply("dm", "bob", None, Content::History { id: "h".into(), entries: vec![entry(9_000, "future"), entry(10, "past")] }, 500);
        let m = a.messages("dm");
        assert_eq!(m.iter().map(|m| (m.sent_at, m.shared_by.as_deref())).collect::<Vec<_>>(), [(10, Some("bob")), (500, Some("bob"))]);
    }

    #[test]
    fn batches_stay_under_gryts_limits_and_drop_what_cant_fit() {
        let big = "x".repeat(20_000);
        let entries: Vec<HistoryEntry> = (0..5).rev().map(|i| entry(i, &big)).chain([entry(9, &"y".repeat(60_000))]).collect();
        let mut n = 0;
        let batches = history_batches(entries, || { n += 1; format!("b{n}") });
        let sizes: Vec<usize> = batches.iter().map(|b| if let Content::History { entries, .. } = b { entries.len() } else { 0 }).collect();
        assert_eq!(sizes, [2, 2, 1]);
        assert!(batches.iter().all(|b| encode(b).len() <= MAX_HISTORY_BATCH_BYTES));
        let Content::History { entries, .. } = &batches[0] else { panic!() };
        assert_eq!(entries[0].id, "m0");
        let many: Vec<HistoryEntry> = (0..450).map(|i| entry(i, "hi")).collect();
        assert_eq!(history_batches(many, String::new).len(), 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_handed_over_again_keeps_the_copy_already_here() {
        let m = |id: &str, text: &str| Archived { message_id: id.into(), sent_at: 1, sender_id: "u1".into(), sender_device_id: None, text: text.into(), reply_to: None, attachments: None, reactions: Vec::new(), edited_at: Some(2), shared_by: None, imported_from: None };
        let mut a = Archive::default();
        a.adopt("dm_1", m("a", "edited here"));
        a.adopt_missing("dm_1", m("a", "older copy"));
        a.adopt_missing("dm_1", m("b", "new"));
        let texts: Vec<&str> = a.messages("dm_1").iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["edited here", "new"]);
    }

    #[test]
    fn the_notification_line_matches_gryt() {
        let m = |text: &str, files: &[Option<&str>]| Content::Message {
            id: "a".into(),
            text: text.into(),
            reply_to: None,
            attachments: (!files.is_empty()).then(|| files.iter().enumerate().map(|(i, mime)| (format!("f{i}"), mime.map_or(json!({}), |m| json!({ "mime": m })))).collect()),
        };
        let owl = "🦉".repeat(99) + "…";
        let cases = [
            (m("hei", &[]), Some("hei")),
            (m("\n  \n  first line  \nsecond", &[]), Some("first line")),
            (m(&"🦉".repeat(120), &[]), Some(owl.as_str())),
            (m(&"x".repeat(100), &[]), Some(&*"x".repeat(100))),
            (m(&"x".repeat(101), &[]), Some(&*("x".repeat(99) + "…"))),
            (m("", &[Some("image/png")]), Some("Sent a picture")),
            (m("", &[Some("text/plain")]), Some("Sent a file")),
            (m("  ", &[Some("image/png"), Some("image/jpeg")]), Some("Sent 2 pictures")),
            (m("", &[Some("image/png"), None]), Some("Sent 2 files")),
            (m("", &[]), None),
            (Content::Edit { id: "a".into(), text: "x".into(), attachments: None }, None),
            (m("\u{a0}nbsp\u{3000}", &[]), Some("nbsp")),
        ];
        for (content, want) in cases {
            assert_eq!(notification_line(&content).as_deref(), want, "{content:?}");
        }
    }

    #[test]
    fn batches_an_import_as_gryt_does() {
        let sealed = serde_json::to_value(crate::sealed_attachment::seal(b"x", "dm", None, None, None).1).unwrap();
        let key = |n: usize| (0..n).map(|i| (format!("f{i}"), sealed.clone())).collect::<Map<String, Value>>();
        let e = |i: i64, files: usize| ImportEntry { id: format!("discord-{i}"), sent_at: 1_600_000_000_000 + i, text: "x".repeat(300), attachments: (files > 0).then(|| key(files)) };
        let mut n = 0;
        let batches = import_batches((0..450).rev().map(|i| e(i, 0)).chain([e(1000, 6), e(1001, 6)]).collect(), || { n += 1; n.to_string() });
        let sizes: Vec<usize> = batches.iter().map(|b| match b { Content::Import { entries, .. } => entries.len(), _ => 0 }).collect();
        assert!(batches.iter().all(|b| encode(b).len() <= MAX_HISTORY_BATCH_BYTES));
        assert_eq!(sizes.iter().sum::<usize>(), 452);
        assert_eq!(sizes.last(), Some(&1), "the second six-file entry goes on its own");
        let Content::Import { entries, .. } = &batches[0] else { panic!() };
        assert_eq!(entries[0].id, "discord-0");
        let bundle = encode_import_bundle(&[e(1, 0)]);
        assert_eq!(read_import_bundle(&bundle), Some(vec![e(1, 0)]));
    }

    fn msg(id: &str, text: &str) -> Content {
        Content::Message { id: id.into(), text: text.into(), reply_to: None, attachments: None }
    }

    #[test]
    fn content_round_trips_and_reads_what_gryt_writes() {
        for c in [msg("m1", "hei"), Content::Edit { id: "m1".into(), text: "hallo".into(), attachments: None }, Content::Delete { id: "m1".into() }, Content::Reaction { id: "m1".into(), emoji: "🦉".into(), add: true }] {
            assert_eq!(read(&encode(&c)), Read::Content(c));
        }
        let gryt = br#"{"v":1,"type":"message","id":"a1","text":"hi","replyTo":"a0"}"#;
        assert_eq!(read(gryt), Read::Content(Content::Message { id: "a1".into(), text: "hi".into(), reply_to: Some("a0".into()), attachments: None }));
        assert_eq!(read(br#"{"v":2,"type":"message","id":"a1","text":"hi"}"#), Read::Newer);
        assert_eq!(read(br#"{"v":1,"type":"sticker","id":"a1"}"#), Read::Newer);
        assert_eq!(read(br#"{"v":1,"type":"message","id":"a1"}"#), Read::Junk);
        assert_eq!(read(br#"{"v":1,"type":"reaction","id":"a1","emoji":"a sentence","action":"add"}"#), Read::Junk);
        assert_eq!(read(b"\xff"), Read::Junk);
        let long = format!(r#"{{"v":1,"type":"message","id":"{}","text":"x"}}"#, "i".repeat(65));
        assert_eq!(read(long.as_bytes()), Read::Junk);
    }

    #[test]
    fn an_edit_can_replace_or_keep_a_messages_files() {
        let key = serde_json::to_value(crate::sealed_attachment::seal(b"x", "dm", None, None, None).1).unwrap();
        let files = |ids: &[&str]| ids.iter().map(|i| (i.to_string(), key.clone())).collect::<Map<String, Value>>();
        let edit = |text: &str, a: Option<Map<String, Value>>| Content::Edit { id: "m1".into(), text: text.into(), attachments: a };
        for c in [edit("", Some(files(&["f1"]))), edit("x", Some(Map::new()))] {
            assert_eq!(read(&encode(&c)), Read::Content(c));
        }
        let mut a = Archive::default();
        a.apply("c", "me", None, Content::Message { id: "m1".into(), text: "hei".into(), reply_to: None, attachments: Some(files(&["f1", "f2"])) }, 1);
        let ids = |a: &Archive| a.messages("c")[0].attachments.iter().flatten().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        a.apply("c", "me", None, edit("hei", None), 2);
        assert_eq!(ids(&a), ["f1", "f2"]);
        a.apply("c", "them", None, edit("", Some(files(&["f3"]))), 3);
        assert_eq!(ids(&a), ["f1", "f2"], "only the sender can edit");
        a.apply("c", "me", None, edit("", Some(files(&["f2", "f3"]))), 4);
        assert_eq!((ids(&a), a.messages("c")[0].text.as_str()), (vec!["f2".to_string(), "f3".to_string()], ""));
        a.apply("c", "me", None, edit("bare", Some(Map::new())), 5);
        assert_eq!(a.messages("c")[0].attachments, None);
        assert_eq!(read(br#"{"v":1,"type":"edit","id":"m1","text":"x","attachments":{"f1":{"id":"nope"}}}"#), Read::Junk);
    }

    #[test]
    fn the_archive_follows_gryts_rules_for_edits_deletes_and_reactions() {
        let mut a = Archive::default();
        a.apply("c", "me", Some("d1"), msg("m1", "hei"), 10);
        a.apply("c", "them", None, msg("m2", "hallo"), 5);
        assert_eq!(a.messages("c").iter().map(|m| m.message_id.as_str()).collect::<Vec<_>>(), ["m2", "m1"]);
        a.apply("c", "them", None, Content::Edit { id: "m1".into(), text: "x".into(), attachments: None }, 11);
        a.apply("c", "them", None, Content::Delete { id: "m1".into() }, 11);
        a.apply("c", "them", None, msg("m1", "hijacked"), 11);
        assert_eq!(a.messages("c")[1].text, "hei");
        a.apply("c", "them", None, Content::Reaction { id: "m1".into(), emoji: "🦉".into(), add: true }, 12);
        a.apply("c", "me", None, Content::Reaction { id: "m1".into(), emoji: "🦉".into(), add: true }, 12);
        a.apply("c", "me", None, Content::Reaction { id: "m1".into(), emoji: "🦉".into(), add: true }, 12);
        assert_eq!(a.messages("c")[1].reactions[0].amount, 2);
        a.apply("c", "me", None, Content::Edit { id: "m1".into(), text: "heisann".into(), attachments: None }, 13);
        a.apply("c", "me", None, msg("m1", "heisann"), 99);
        assert_eq!((a.messages("c")[1].text.as_str(), a.messages("c")[1].sent_at, a.messages("c")[1].reactions.len()), ("heisann", 10, 1));
        a.apply("c", "me", None, Content::Delete { id: "m1".into() }, 14);
        assert_eq!(a.messages("c").len(), 1);

        let sealed = a.seal(&[7u8; 32], "srv:x");
        assert_eq!(Archive::open(&[7u8; 32], "srv:x", &sealed).unwrap(), a);
        assert!(Archive::open(&[8u8; 32], "srv:x", &sealed).is_err());
        assert!(crate::mls_store::open(&[7u8; 32], "srv:x", &sealed).is_err(), "the archive has its own key");
    }
}
