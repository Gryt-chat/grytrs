//! Message, thread and conversation reads: `db/sqlite/{messages,threads,conversations,blocks}.ts`.
//! A message stays JSON, since every caller spreads it into what it sends.

use std::collections::{HashMap, HashSet};

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Row, params_from_iter};
use serde_json::{Map, Value, json};

use crate::time::reiso;

pub type Message = Map<String, Value>;

/// Corrupt JSON in a column fails the whole read, as `JSON.parse` does in TS.
fn parse(raw: &str) -> rusqlite::Result<Value> {
    serde_json::from_str(raw).map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
}

fn text(r: &Row, k: &str) -> rusqlite::Result<Option<String>> {
    r.get(k)
}

/// `rowToMessage`, key for key. The optional ones are left out when empty, as TS spreads them.
fn row_to_message(r: &Row) -> rusqlite::Result<Message> {
    let truthy = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
    let json_or_null = |v: Option<String>| -> rusqlite::Result<Value> { if truthy(&v) { parse(&v.unwrap()) } else { Ok(Value::Null) } };
    let mut m = Map::new();
    m.insert("conversation_id".into(), r.get::<_, String>("conversation_id")?.into());
    m.insert("message_id".into(), r.get::<_, String>("message_id")?.into());
    m.insert("sender_server_id".into(), r.get::<_, String>("sender_server_id")?.into());
    m.insert("text".into(), text(r, "text")?.into());
    m.insert("sealed".into(), text(r, "sealed")?.into());
    m.insert("created_at".into(), text(r, "created_at")?.filter(|s| !s.is_empty()).map_or_else(|| crate::time::iso(0), |s| reiso(&s)).into());
    m.insert("edited_at".into(), text(r, "edited_at")?.filter(|s| !s.is_empty()).map(|s| reiso(&s)).into());
    m.insert("attachments".into(), json_or_null(text(r, "attachments")?)?);
    m.insert("reactions".into(), json_or_null(text(r, "reactions")?)?);
    m.insert("reply_to_message_id".into(), text(r, "reply_to_message_id")?.into());
    m.insert("thread_id".into(), text(r, "thread_id")?.into());
    if let Some(c) = text(r, "cards")?.filter(|s| !s.is_empty()) {
        m.insert("cards".into(), parse(&c)?);
    }
    if r.get::<_, Option<i64>>("text_fallback")?.is_some_and(|v| v != 0) {
        m.insert("text_fallback".into(), true.into());
    }
    for k in ["sender_display_name", "sender_avatar_file_id"] {
        if let Some(v) = text(r, k)?.filter(|s| !s.is_empty()) {
            m.insert(k.into(), v.into());
        }
    }
    if let Some(p) = text(r, "poll")?.filter(|s| !s.is_empty()) {
        m.insert("poll".into(), parse(&p)?);
    }
    if let Some(at) = text(r, "pinned_at")?.filter(|s| !s.is_empty()) {
        m.insert("pinned_at".into(), reiso(&at).into());
        m.insert("pinned_by".into(), text(r, "pinned_by")?.into());
    }
    if let Some(seq) = r.get::<_, Option<i64>>("mls_seq")? {
        m.insert("mls_placeholder".into(), json!({ "seq": seq, "sender_server_id": text(r, "mls_sender_server_id")? }));
    }
    Ok(m)
}

fn collect(db: &Connection, sql: &str, args: &[&dyn rusqlite::ToSql]) -> rusqlite::Result<Vec<Message>> {
    let mut stmt = db.prepare(sql)?;
    stmt.query_map(args, row_to_message)?.collect()
}

pub fn message_by_id(db: &Connection, conversation_id: &str, message_id: &str) -> rusqlite::Result<Option<Message>> {
    db.query_row("SELECT * FROM messages WHERE conversation_id = ? AND message_id = ?", [conversation_id, message_id], row_to_message).optional()
}

/// `listMessages`: the newest page, or the one before `before` (ISO), oldest first.
pub fn list_messages(db: &Connection, conversation_id: &str, limit: i64, before: Option<&str>) -> rusqlite::Result<Vec<Message>> {
    let mut rows = match before {
        Some(b) => collect(db, "SELECT * FROM messages WHERE conversation_id = ? AND thread_id IS NULL AND created_at < ? ORDER BY created_at DESC, message_id DESC LIMIT ?", &[&conversation_id, &b, &limit])?,
        None => collect(db, "SELECT * FROM messages WHERE conversation_id = ? AND thread_id IS NULL ORDER BY created_at DESC, message_id DESC LIMIT ?", &[&conversation_id, &limit])?,
    };
    rows.reverse();
    Ok(rows)
}

/// `listPinnedMessages`: newest pin first.
pub fn pinned_messages(db: &Connection, conversation_id: &str, limit: i64) -> rusqlite::Result<Vec<Message>> {
    collect(db, "SELECT * FROM messages WHERE conversation_id = ? AND pinned_at IS NOT NULL ORDER BY pinned_at DESC LIMIT ?", &[&conversation_id, &limit])
}

/// `listMessagesAfter`, oldest first.
pub fn list_messages_after(db: &Connection, conversation_id: &str, limit: i64, after: &str) -> rusqlite::Result<Vec<Message>> {
    collect(db, "SELECT * FROM messages WHERE conversation_id = ? AND thread_id IS NULL AND created_at > ? ORDER BY created_at ASC, message_id ASC LIMIT ?", &[&conversation_id, &after, &limit])
}

pub fn delete_message(db: &Connection, conversation_id: &str, message_id: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM messages WHERE conversation_id = ? AND message_id = ?", [conversation_id, message_id]).map(drop)
}

/// `blockedServerIdsFor`: whom this member has blocked, by server id.
pub fn blocked_server_ids_for(db: &Connection, server_user_id: &str) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = db.prepare(
        "SELECT blocked.server_user_id AS server_user_id FROM blocks b JOIN users blocker ON blocker.gryt_user_id = b.blocker_gryt_user_id JOIN users blocked ON blocked.gryt_user_id = b.blocked_gryt_user_id WHERE blocker.server_user_id = ?",
    )?;
    stmt.query_map([server_user_id], |r| r.get(0))?.collect()
}

/// `blockersOfSender`: who has blocked this sender, by server id.
pub fn blockers_of_sender(db: &Connection, sender_server_user_id: &str) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = db.prepare(
        "SELECT blocker.server_user_id AS server_user_id FROM blocks b JOIN users sender ON sender.gryt_user_id = b.blocked_gryt_user_id JOIN users blocker ON blocker.gryt_user_id = b.blocker_gryt_user_id WHERE sender.server_user_id = ?",
    )?;
    stmt.query_map([sender_server_user_id], |r| r.get(0))?.collect()
}

/// A DM or group: its kind, if the id is one.
pub fn conversation_kind(db: &Connection, conversation_id: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT kind FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get::<_, Option<String>>(0)).optional().map(|k| k.map(Option::unwrap_or_default))
}

pub fn is_conversation_member(db: &Connection, conversation_id: &str, server_user_id: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT 1 AS ok FROM conversation_members WHERE conversation_id = ? AND server_user_id = ?", [conversation_id, server_user_id], |_| Ok(())).optional().map(|r| r.is_some())
}

fn in_list(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// `toThreadSummary` over `listThreadsByRootMessageIds`, with up to three recent repliers each.
pub fn thread_summaries(db: &Connection, conversation_id: &str, root_ids: &[String]) -> rusqlite::Result<Vec<Value>> {
    if root_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = db.prepare(&format!("SELECT * FROM threads WHERE root_message_id IN ({})", in_list(root_ids.len())))?;
    let threads: Vec<Map<String, Value>> = stmt
        .query_map(params_from_iter(root_ids.iter()), |r| {
            let tags = match text(r, "tags")?.filter(|s| !s.is_empty()) {
                Some(t) => parse(&t)?,
                None => json!([]),
            };
            let date = |k: &str| -> rusqlite::Result<String> { Ok(text(r, k)?.filter(|s| !s.is_empty()).map_or_else(|| crate::time::iso(0), |s| reiso(&s))) };
            let mut m = Map::new();
            m.insert("answer_message_id".into(), text(r, "answer_message_id")?.into());
            m.insert("recent_repliers".into(), json!([]));
            m.insert("thread_id".into(), r.get::<_, String>("thread_id")?.into());
            m.insert("conversation_id".into(), r.get::<_, String>("conversation_id")?.into());
            m.insert("root_message_id".into(), r.get::<_, String>("root_message_id")?.into());
            m.insert("title".into(), text(r, "title")?.into());
            m.insert("created_by".into(), text(r, "created_by")?.into());
            m.insert("status".into(), text(r, "status")?.unwrap_or("open".into()).into());
            m.insert("reply_count".into(), r.get::<_, Option<i64>>("reply_count")?.unwrap_or(0).into());
            m.insert("locked".into(), (r.get::<_, Option<i64>>("locked")? == Some(1)).into());
            m.insert("tags".into(), tags);
            m.insert("created_at".into(), date("created_at")?.into());
            m.insert("last_message_at".into(), date("last_message_at")?.into());
            Ok(m)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|t| t["conversation_id"] == conversation_id)
        .collect();
    if threads.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = threads.iter().map(|t| t["thread_id"].as_str().unwrap().to_string()).collect();
    let mut repliers = recent_repliers(db, &ids)?;
    Ok(threads
        .into_iter()
        .map(|mut t| {
            t["recent_repliers"] = Value::Array(repliers.remove(t["thread_id"].as_str().unwrap()).unwrap_or_default());
            Value::Object(t)
        })
        .collect())
}

/// `listRecentRepliers`: up to three senders per thread, newest first.
pub fn recent_repliers(db: &Connection, thread_ids: &[String]) -> rusqlite::Result<HashMap<String, Vec<Value>>> {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new();
    if thread_ids.is_empty() {
        return Ok(out);
    }
    let mut stmt = db.prepare(&format!(
        "SELECT thread_id, sender_server_id, MAX(created_at) AS at FROM messages WHERE thread_id IN ({}) GROUP BY thread_id, sender_server_id ORDER BY at DESC",
        in_list(thread_ids.len())
    ))?;
    for row in stmt.query_map(params_from_iter(thread_ids.iter()), |r| Ok((r.get::<_, String>(0)?, r.get::<_, Sql>(1)?)))? {
        let (thread, sender) = row?;
        let list = out.entry(thread).or_default();
        if list.len() < 3 {
            list.push(match sender {
                Sql::Text(s) => s.into(),
                _ => Value::Null,
            });
        }
    }
    Ok(out)
}

pub struct Thread {
    pub thread_id: String,
    pub conversation_id: String,
    pub root_message_id: String,
    pub title: Option<String>,
    pub created_by: Option<String>,
    pub status: String,
    pub tags: Value,
    pub reply_count: i64,
    pub locked: bool,
    pub answer_message_id: Option<String>,
    pub created_at: String,
    pub last_message_at: String,
}

impl Thread {
    /// `toThreadSummary`: the wire shape `thread:created` and a reload both use.
    pub fn summary(&self, recent_repliers: Option<Vec<Value>>) -> Value {
        let mut m = Map::new();
        m.insert("answer_message_id".into(), self.answer_message_id.clone().into());
        if let Some(r) = recent_repliers {
            m.insert("recent_repliers".into(), r.into());
        }
        for (k, v) in [
            ("thread_id", json!(self.thread_id)), ("conversation_id", json!(self.conversation_id)), ("root_message_id", json!(self.root_message_id)),
            ("title", json!(self.title)), ("created_by", json!(self.created_by)), ("status", json!(self.status)), ("reply_count", json!(self.reply_count)),
            ("locked", json!(self.locked)), ("tags", self.tags.clone()), ("created_at", json!(self.created_at)), ("last_message_at", json!(self.last_message_at)),
        ] {
            m.insert(k.into(), v);
        }
        Value::Object(m)
    }
}

fn row_to_thread(r: &Row) -> rusqlite::Result<Thread> {
    let date = |k: &str| -> rusqlite::Result<String> { Ok(text(r, k)?.filter(|s| !s.is_empty()).map_or_else(|| crate::time::iso(0), |s| reiso(&s))) };
    Ok(Thread {
        thread_id: r.get("thread_id")?,
        conversation_id: r.get("conversation_id")?,
        root_message_id: r.get("root_message_id")?,
        title: text(r, "title")?,
        created_by: text(r, "created_by")?,
        status: text(r, "status")?.unwrap_or("open".into()),
        tags: match text(r, "tags")?.filter(|s| !s.is_empty()) {
            Some(t) => parse(&t)?,
            None => json!([]),
        },
        reply_count: r.get::<_, Option<i64>>("reply_count")?.unwrap_or(0),
        locked: r.get::<_, Option<i64>>("locked")? == Some(1),
        answer_message_id: text(r, "answer_message_id")?,
        created_at: date("created_at")?,
        last_message_at: date("last_message_at")?,
    })
}

pub fn thread(db: &Connection, thread_id: &str) -> rusqlite::Result<Option<Thread>> {
    db.query_row("SELECT * FROM threads WHERE thread_id = ?", [thread_id], row_to_thread).optional()
}

pub fn thread_by_root(db: &Connection, root_message_id: &str) -> rusqlite::Result<Option<Thread>> {
    db.query_row("SELECT * FROM threads WHERE root_message_id = ?", [root_message_id], row_to_thread).optional()
}

/// `listThreadMessages`: a page of replies, oldest first.
pub fn thread_messages(db: &Connection, thread_id: &str, limit: i64, before: Option<&str>) -> rusqlite::Result<Vec<Message>> {
    let mut rows = match before {
        Some(b) => collect(db, "SELECT * FROM messages WHERE thread_id = ? AND created_at < ? ORDER BY created_at DESC, message_id DESC LIMIT ?", &[&thread_id, &b, &limit])?,
        None => collect(db, "SELECT * FROM messages WHERE thread_id = ? ORDER BY created_at DESC, message_id DESC LIMIT ?", &[&thread_id, &limit])?,
    };
    rows.reverse();
    Ok(rows)
}

/// `bumpThreadOnReply`.
pub fn bump_thread(db: &Connection, thread_id: &str, at: &str) -> rusqlite::Result<Option<Thread>> {
    if db.execute("UPDATE threads SET reply_count = reply_count + 1, last_message_at = ? WHERE thread_id = ?", [at, thread_id])? == 0 {
        return Ok(None);
    }
    thread(db, thread_id)
}

/// What a message's attachments resolve to: (mime, size, original_name, width, height, thumbnail, deleted, quarantine).
pub struct FileRow {
    pub mime: Option<String>,
    pub size: Option<i64>,
    pub original_name: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub has_thumbnail: bool,
    pub deleted: bool,
    pub quarantined: bool,
}

pub fn file_row(db: &Connection, file_id: &str) -> rusqlite::Result<Option<FileRow>> {
    db.query_row("SELECT * FROM files WHERE file_id = ?", [file_id], |r| {
        Ok(FileRow {
            mime: r.get("mime")?,
            size: r.get("size")?,
            original_name: r.get("original_name")?,
            width: r.get("width")?,
            height: r.get("height")?,
            has_thumbnail: text(r, "thumbnail_key")?.is_some_and(|s| !s.is_empty()),
            deleted: text(r, "deleted_at")?.is_some_and(|s| !s.is_empty()),
            quarantined: r.get::<_, String>("s3_key")?.starts_with("quarantine/"),
        })
    })
    .optional()
}

/// Whether the image worker gave up on a quarantined file.
pub fn image_job_failed(db: &Connection, file_id: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT status FROM image_jobs WHERE file_id = ? ORDER BY created_at DESC LIMIT 1", [file_id], |r| r.get::<_, Option<String>>(0))
        .optional()
        .map(|s| s.flatten().as_deref() == Some("error"))
}

/// `purgeUserContent`: everything they wrote, and their name off every reaction. Returns what went.
/// shortcut: the files those messages carried wait for the media sweep until uploads are ported.
/// `purgeUserContent`: their messages and reactions, and the files nothing else carries now.
pub fn purge_user_content(db: &Connection, sid: &str) -> rusqlite::Result<(Vec<(String, String)>, Vec<String>)> {
    let rows: Vec<(String, String, Option<String>)> = db
        .prepare("SELECT conversation_id, message_id, attachments FROM messages WHERE sender_server_id = ?")?
        .query_map([sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut files: Vec<String> = Vec::new();
    for raw in rows.iter().filter_map(|r| r.2.as_deref()) {
        if let Ok(serde_json::Value::Array(list)) = serde_json::from_str(raw) {
            for id in list.iter().filter_map(serde_json::Value::as_str) {
                if !files.iter().any(|f| f == id) {
                    files.push(id.into());
                }
            }
        }
    }
    let deleted: Vec<(String, String)> = rows.into_iter().map(|(c, m, _)| (c, m)).collect();
    db.execute("DELETE FROM messages WHERE sender_server_id = ?", [sid])?;
    // The LIKE only narrows it: the parse decides, since an id can contain this one.
    let candidates: Vec<(String, String, String)> = db
        .prepare("SELECT conversation_id, message_id, reactions FROM messages WHERE reactions IS NOT NULL AND reactions LIKE ?")?
        .query_map([format!("%{sid}%")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (c, m, raw) in candidates {
        let Ok(serde_json::Value::Array(list)) = serde_json::from_str(&raw) else { continue };
        let mut touched = false;
        let next: Vec<serde_json::Value> = list
            .into_iter()
            .map(|mut r| {
                let Some(users) = r["users"].as_array().filter(|u| u.iter().any(|x| x == sid)) else { return r };
                touched = true;
                let users: Vec<serde_json::Value> = users.iter().filter(|x| *x != sid).cloned().collect();
                let amount = users.len();
                r["users"] = users.into();
                r["amount"] = amount.into();
                r
            })
            .filter(|r| r["users"].as_array().is_some_and(|u| !u.is_empty()))
            .collect();
        if touched {
            let value = (!next.is_empty()).then(|| serde_json::Value::from(next).to_string());
            db.execute("UPDATE messages SET reactions = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![value, c, m])?;
        }
    }
    let still = referenced_by_messages(db)?;
    files.retain(|f| !still.contains(f));
    Ok((deleted, files))
}

/// `getAllReferencedAttachmentIds`: what messages, cards and MLS messages still carry.
pub fn referenced_by_messages(db: &Connection) -> rusqlite::Result<std::collections::HashSet<String>> {
    let mut ids = std::collections::HashSet::new();
    for raw in db.prepare("SELECT attachments FROM messages WHERE attachments IS NOT NULL")?.query_map([], |r| r.get::<_, String>(0))? {
        // A row that won't parse throws in TS, and so fails whatever asked.
        let list: Vec<String> = serde_json::from_str(&raw?).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
        ids.extend(list);
    }
    for id in db.prepare("SELECT file_id FROM message_attachments UNION SELECT file_id FROM mls_attachments")?.query_map([], |r| r.get::<_, String>(0))? {
        ids.insert(id?);
    }
    Ok(ids)
}
