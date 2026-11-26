//! `chat:search` from `socket/handlers/chat.ts` and `searchMessages` in `db/sqlite/messages.ts`.
//! Channels only, and only ones the asker may read.

use rusqlite::{Connection, types::Value as Sql};
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::socket::Conn;

const SEARCH_COUNT_CAP: i64 = 1000;

/// Up to eight words, NFC, with control characters gone: they'd collide with the snippet marks.
fn words(input: &str) -> Vec<String> {
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(input);
    crate::js::slice(&nfc, 200)
        .split(crate::js::is_space)
        .map(|w| w.chars().filter(|c| *c as u32 > 0x1f).collect::<String>())
        .filter(|w| !w.is_empty())
        .take(8)
        .collect()
}

/// Each word quoted and the last a prefix, so FTS operators never get through.
fn fts_query(input: &str) -> Option<String> {
    let w = words(input);
    let last = w.len().checked_sub(1)?;
    Some(w.iter().enumerate().map(|(i, w)| format!("\"{}\"{}", w.replace('"', "\"\""), if i == last { "*" } else { "" })).collect::<Vec<_>>().join(" "))
}

struct Query<'a> {
    files: bool,
    query: &'a str,
    conversation_ids: Vec<String>,
    sender: Option<&'a str>,
    before: Option<i64>,
    after: Option<i64>,
    has: Option<&'a str>,
    limit: i64,
}

const HAS_ATTACHMENT: &str = "EXISTS (SELECT 1 FROM message_attachments x WHERE x.conversation_id = m.conversation_id AND x.message_id = m.message_id)";

fn search(db: &Connection, q: &Query) -> rusqlite::Result<(Vec<Value>, i64)> {
    if q.conversation_ids.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let (mut args, mut wh): (Vec<Sql>, Vec<String>) = (Vec::new(), Vec::new());
    let (from, select);
    if q.files {
        from = "message_attachments a JOIN files f ON f.file_id = a.file_id JOIN messages m ON m.conversation_id = a.conversation_id AND m.message_id = a.message_id";
        select = "substr(coalesce(m.text, ''), 1, 160) AS snippet, f.file_id, f.original_name, f.mime, f.size";
        for w in words(q.query) {
            wh.push(r"f.original_name LIKE ? ESCAPE '\'".into());
            let mut like = String::from("%");
            for c in w.chars() {
                if matches!(c, '\\' | '%' | '_') {
                    like.push('\\');
                }
                like.push(c);
            }
            like.push('%');
            args.push(Sql::Text(like));
        }
    } else {
        if let Some(m) = fts_query(q.query) {
            from = "messages_fts JOIN messages m ON m.rowid = messages_fts.rowid";
            select = "snippet(messages_fts, 0, char(2), char(3), '…', 16) AS snippet";
            wh.push("messages_fts MATCH ?".into());
            args.push(Sql::Text(m));
        } else {
            from = "messages m";
            select = "substr(coalesce(m.text, ''), 1, 160) AS snippet";
            wh.push(format!("(m.text IS NOT NULL OR {HAS_ATTACHMENT})"));
        }
        match q.has {
            Some("file") => wh.push(HAS_ATTACHMENT.into()),
            Some("image") => wh.push("EXISTS (SELECT 1 FROM message_attachments x JOIN files xf ON xf.file_id = x.file_id WHERE x.conversation_id = m.conversation_id AND x.message_id = m.message_id AND xf.mime LIKE 'image/%')".into()),
            Some("link") => wh.push("(m.text LIKE '%http://%' OR m.text LIKE '%https://%')".into()),
            _ => {}
        }
    }
    wh.push("m.conversation_id IN (SELECT value FROM json_each(?))".into());
    wh.push("m.mls_seq IS NULL".into());
    args.push(Sql::Text(json!(q.conversation_ids).to_string()));
    if let Some(s) = q.sender {
        wh.push("m.sender_server_id = ?".into());
        args.push(Sql::Text(s.into()));
    }
    if let Some(a) = q.after {
        wh.push("m.created_at > ?".into());
        args.push(Sql::Text(crate::time::iso(a)));
    }
    let wh = wh.join(" AND ");
    let mut page_args = args.clone();
    let page = match q.before {
        Some(b) => {
            page_args.push(Sql::Text(crate::time::iso(b)));
            " AND m.created_at < ?"
        }
        None => "",
    };
    page_args.push(Sql::Integer(q.limit));
    let sql = format!(
        "SELECT m.conversation_id, m.message_id, m.thread_id, t.root_message_id AS thread_root_message_id, m.sender_server_id, m.sender_display_name, m.created_at, {select}
           FROM {from} LEFT JOIN threads t ON t.thread_id = m.thread_id WHERE {wh}{page} ORDER BY m.created_at DESC LIMIT ?"
    );
    let mut stmt = db.prepare(&sql)?;
    let items = stmt
        .query_map(rusqlite::params_from_iter(page_args), |r| {
            let text = |i: usize| -> rusqlite::Result<Value> { Ok(r.get::<_, Option<String>>(i)?.map_or(Value::Null, Value::from)) };
            let mut o = Map::new();
            for (i, k) in ["conversation_id", "message_id", "thread_id", "thread_root_message_id", "sender_server_id", "sender_display_name", "created_at", "snippet"].iter().enumerate() {
                o.insert((*k).into(), text(i)?);
            }
            if o["snippet"].is_null() {
                o["snippet"] = "".into();
            }
            if q.files {
                let size: Option<i64> = r.get(11)?;
                o.insert("file".into(), json!({ "file_id": text(8)?, "name": text(9)?, "mime": text(10)?, "size": size }));
            }
            Ok(Value::Object(o))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let total = db.query_row(&format!("SELECT count(*) AS n FROM (SELECT 1 FROM {from} WHERE {wh} LIMIT {SEARCH_COUNT_CAP})"), rusqlite::params_from_iter(args), |r| r.get(0))?;
    Ok((items, total))
}

/// `new Date(v)` for what a client sends. shortcut: ISO forms only, not every string V8 accepts.
fn date_of(v: Option<&Value>) -> Option<i64> {
    v.and_then(Value::as_str).and_then(crate::time::parse_iso)
}

pub(crate) fn search_messages(state: &State, conn: &Conn, p: &Value) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    let request_id = p.get("requestId").and_then(Value::as_str).map(|r| crate::js::slice(r, 64).to_string());
    let reply = |mut v: Value, rid: Option<Value>| {
        if let Some(r) = rid {
            v.as_object_mut().unwrap().shift_insert(0, "requestId".into(), r);
        }
        conn.emit("chat:search:results", v);
    };
    let failed = || reply(json!({ "items": [], "error": "failed" }), p.get("requestId").cloned());
    let Some(db) = &state.db else { return failed() };
    let db = db.lock().unwrap();
    let sid = client.as_ref().and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"));
    let gryt = client.as_ref().and_then(|c| c.gryt_user_id.clone());
    let Some(sid) = sid.filter(|s| crate::permissions::effective_standing(&db, s, gryt.as_deref()).has("read_messages")) else {
        return reply(json!({ "items": [], "error": "forbidden" }), request_id.map(Value::from));
    };
    if let Some(r) = crate::rate::limited(state, conn, "chat:search", &crate::rate::SEARCH) {
        return reply(json!({ "items": [], "error": "rate_limited", "retryAfterMs": r["retryAfterMs"] }), request_id.map(Value::from));
    }
    // TS reads `payload.conversationId` unguarded, so a missing payload ends in its catch.
    if p.is_null() {
        return failed();
    }
    let query = p.get("query").and_then(Value::as_str).unwrap_or("");
    let result = (|| -> rusqlite::Result<()> {
        let visible = crate::permissions::visible_channel_ids(&db, Some(&sid), gryt.as_deref());
        let text: Vec<String> = crate::db::channels::list_channels(&db)?.into_iter().filter(|c| c.kind == "text").map(|c| c.channel_id).collect();
        let mut conversation_ids: Vec<String> = visible.into_iter().filter(|id| text.contains(id)).collect();
        let scoped = p.get("conversationId").and_then(Value::as_str);
        if let Some(c) = scoped {
            conversation_ids = if conversation_ids.iter().any(|id| id == c) { vec![c.into()] } else { Vec::new() };
        }
        let (before, after) = (date_of(p.get("before")), date_of(p.get("after")));
        let files = p.get("kind").and_then(Value::as_str) == Some("files");
        let kind = if files { "files" } else { "messages" };
        let has = p.get("has").and_then(Value::as_str).filter(|h| ["image", "link", "file"].contains(h));
        let sender = p.get("senderServerId").and_then(Value::as_str).filter(|s| !s.is_empty());
        let limit = p.get("limit").and_then(Value::as_f64).unwrap_or(25.0).floor().clamp(1.0, 50.0) as i64;
        let rid = request_id.clone().map(Value::from);
        if crate::js::trim(query).is_empty() && sender.is_none() && has.is_none() && after.is_none() && before.is_none() && scoped.is_none() {
            reply(json!({ "query": query, "kind": kind, "items": [], "total": 0, "hasMore": false }), rid);
            return Ok(());
        }
        let (hits, total) = search(&db, &Query { files, query, conversation_ids, sender, before, after, has, limit })?;
        let has_more = hits.len() as i64 >= limit;
        let hidden = crate::db::messages::blocked_server_ids_for(&db, &sid)?;
        let mut nickname = crate::chat::nickname_lookup(&db);
        let items: Vec<Value> = hits
            .into_iter()
            .filter(|h| !h["sender_server_id"].as_str().is_some_and(|s| hidden.contains(s)))
            .map(|mut h| {
                h["snippet"] = crate::mentions::as_text(h["snippet"].as_str().unwrap_or(""), &mut nickname).into();
                if let Some(c) = h["created_at"].as_str() {
                    h["created_at"] = crate::time::reiso(c).into();
                }
                h
            })
            .collect();
        reply(json!({ "query": query, "kind": kind, "items": items, "total": total, "hasMore": has_more }), rid);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("[chat:search] {e}");
        failed();
    }
}
