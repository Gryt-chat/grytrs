//! `socket/handlers/storage.ts` and `services/storageDelete.ts`: what an owner sees and
//! deletes on the Storage page.

use std::collections::HashMap;

use rusqlite::Connection;
use rusqlite::types::Value as Sql;
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::socket::Conn;

const MAX_DELETE: usize = 500;

/// One row per file a message still carries and that isn't deleted, at its first message.
const BASE: &str = "
  FROM files f
  JOIN message_attachments a ON a.file_id = f.file_id
   AND a.rowid = (SELECT MIN(rowid) FROM message_attachments WHERE file_id = f.file_id)
  LEFT JOIN messages m ON m.conversation_id = a.conversation_id AND m.message_id = a.message_id
  LEFT JOIN threads t ON t.thread_id = m.thread_id
  WHERE f.deleted_at IS NULL";

fn text(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?;
    let t = crate::js::trim(s);
    (!t.is_empty() && s.encode_utf16().count() <= max).then(|| t.to_string())
}

fn positive(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && *n > 0.0)
}

/// `filterFrom` as SQL. None when `olderThanDays` reaches past what a Date holds, where TS throws.
fn filter(p: &Value, now: i64) -> Option<(String, Vec<Sql>)> {
    let (mut sql, mut args) = (String::new(), Vec::new());
    let mut and = |part: &str, arg: Option<Sql>| {
        sql.push_str(" AND ");
        sql.push_str(part);
        args.extend(arg);
    };
    if let Some(c) = text(&p["conversationId"], 200) {
        and("a.conversation_id = ?", Some(Sql::Text(c)));
    }
    if let Some(u) = text(&p["uploader"], 200) {
        and("f.uploaded_by_server_user_id = ?", Some(Sql::Text(u)));
    }
    if let Some(q) = text(&p["q"], 100) {
        let escaped: String = q.chars().flat_map(|c| if matches!(c, '\\' | '%' | '_') { vec!['\\', c] } else { vec![c] }).collect();
        and("f.original_name LIKE ? ESCAPE '\\'", Some(Sql::Text(format!("%{escaped}%"))));
    }
    if let Some(days) = positive(&p["olderThanDays"]) {
        let ms = (now as f64 - days * 86_400_000.0).trunc();
        if ms.abs() > 8.64e15 {
            return None;
        }
        and("f.created_at < ?", Some(Sql::Text(crate::time::iso(ms as i64))));
    }
    if let Some(n) = positive(&p["minBytes"]) {
        and("f.size >= ?", Some(Sql::Real(n)));
    }
    match p["kind"].as_str() {
        Some("video") => and("f.mime LIKE 'video/%'", None),
        Some("image") => and("f.mime LIKE 'image/%'", None),
        Some("other") => and("(f.mime IS NULL OR (f.mime NOT LIKE 'video/%' AND f.mime NOT LIKE 'image/%'))", None),
        _ => {}
    }
    Some((sql, args))
}

fn page(db: &Connection, w: &(String, Vec<Sql>), order: &str, limit: f64, offset: i64) -> rusqlite::Result<(Vec<Map<String, Value>>, i64, i64)> {
    let mut args = w.1.clone();
    args.extend([Sql::Real(limit), Sql::Integer(offset)]);
    let sql = format!(
        "SELECT f.file_id, f.original_name, f.mime, COALESCE(f.size, 0) AS size, f.created_at,
            f.uploaded_by_server_user_id AS uploader, a.conversation_id, a.message_id, m.thread_id, t.title AS thread_title
       {BASE}{} ORDER BY {order} LIMIT ? OFFSET ?",
        w.0
    );
    let mut st = db.prepare(&sql)?;
    let names: Vec<String> = st.column_names().into_iter().map(String::from).collect();
    let items = st
        .query_map(rusqlite::params_from_iter(args), |r| {
            let mut m = Map::new();
            for (i, n) in names.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Integer(n) => json!(n),
                    rusqlite::types::ValueRef::Real(n) => json!(n),
                    rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    _ => Value::Null,
                };
                m.insert(n.clone(), v);
            }
            Ok(m)
        })?
        .collect::<rusqlite::Result<_>>()?;
    let (n, bytes) = db.query_row(&format!("SELECT COUNT(*), COALESCE(SUM(f.size), 0) {BASE}{}", w.0), rusqlite::params_from_iter(w.1.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((items, n, bytes))
}

fn channel_names(db: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    Ok(crate::db::channels::list_channels(db)?.into_iter().map(|c| (c.channel_id, c.name)).collect())
}

/// `withPeople`: each row's channel name and its uploader's nickname and picture.
fn with_people(db: &Connection, rows: Vec<Map<String, Value>>) -> rusqlite::Result<Vec<Value>> {
    let names = channel_names(db)?;
    let mut people: HashMap<String, (Value, Value)> = HashMap::new();
    for id in rows.iter().filter_map(|r| r["uploader"].as_str().filter(|u| !u.is_empty())) {
        if !people.contains_key(id) {
            let u = crate::db::members::user_by_server_id(db, id)?;
            people.insert(id.into(), (json!(u.as_ref().map(|u| &u.nickname)), json!(u.and_then(|u| u.avatar_file_id))));
        }
    }
    Ok(rows
        .into_iter()
        .map(|mut r| {
            let who = r["uploader"].as_str().filter(|u| !u.is_empty()).and_then(|u| people.get(u)).cloned().unwrap_or((Value::Null, Value::Null));
            let channel = r["conversation_id"].as_str().and_then(|c| names.get(c)).map_or(Value::Null, |n| n.as_str().into());
            r.insert("channel_name".into(), channel);
            r.insert("uploader_nickname".into(), who.0);
            r.insert("uploader_avatar_file_id".into(), who.1);
            Value::Object(r)
        })
        .collect())
}

/// `deleteStoredFiles`: the bytes go and the row stays, marked, so its messages say "Deleted".
pub(crate) fn delete_stored(state: &State, db: &Connection, ids: &[String]) -> rusqlite::Result<(i64, i64)> {
    let (mut deleted, mut bytes) = (0, 0);
    for id in ids {
        let Some(f) = crate::db::messages::file_row(db, id)? else { continue };
        if f.deleted {
            continue;
        }
        let (key, thumb, size): (String, Option<String>, Option<i64>) = db.query_row("SELECT s3_key, thumbnail_key, size FROM files WHERE file_id = ?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if let Err(e) = crate::storage::remove(&state.cfg.data_dir, &key) {
            eprintln!("[storage] Could not delete {id}, left as it was {e}");
            continue;
        }
        if let Some(t) = thumb {
            let _ = crate::storage::remove(&state.cfg.data_dir, &t);
        }
        db.execute("UPDATE files SET deleted_at = ? WHERE file_id = ? AND deleted_at IS NULL", [&crate::time::iso_now(), id])?;
        deleted += 1;
        bytes += size.unwrap_or(0);
        if let Err(e) = resend_with_file(state, db, id) {
            eprintln!("[storage] Could not resend messages for {id} {e}");
        }
    }
    Ok((deleted, bytes))
}

/// `resendMessagesWithFile`: each message carrying it goes out again with its files as they are now.
pub(crate) fn resend_with_file(state: &State, db: &Connection, file_id: &str) -> rusqlite::Result<()> {
    let carriers: Vec<(String, String)> =
        db.prepare("SELECT conversation_id, message_id FROM message_attachments WHERE file_id = ?")?.query_map([file_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (c, m) in carriers {
        let Some(message) = crate::db::messages::message_by_id(db, &c, &m)? else { continue };
        let sender = message.get("sender_server_id").and_then(Value::as_str).unwrap_or("").to_string();
        let Ok(kind) = crate::chat::conversation_access(db, &c, &sender)? else { continue };
        let Some(enriched) = crate::chat::enrich_attachments(db, vec![message])?.pop() else { continue };
        let Some(files) = enriched.get("enriched_attachments") else { continue };
        let payload = json!({ "conversation_id": c, "message_id": m, "enriched_attachments": files });
        for r in crate::edits::recipients(state, db, &c, kind == "dm")? {
            r.emit("chat:attachments", payload.clone());
        }
    }
    Ok(())
}

pub(crate) fn plan_storage_bytes() -> Value {
    let n = std::env::var("GRYT_PLAN_STORAGE_BYTES").map_or(f64::NAN, |v| crate::polls::js_number(&Value::String(v)));
    if n.is_finite() && n > 0.0 { json!(n.floor() as i64) } else { Value::Null }
}

/// `allowed`, then `f` with the database; a failed read sends nothing, as a TS throw does.
fn run(state: &State, conn: &Conn, event: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    if !crate::presence::socket_may(state, &db, conn, "manage_server") {
        return conn.emit("storage:error", json!({ "error": "forbidden", "message": "You need Manage server to see this server's storage." }));
    }
    if let Err(e) = f(&db) {
        eprintln!("{event} failed: {e}");
    }
}

pub(crate) fn overview(state: &State, conn: &Conn, _p: &Value) {
    run(state, conn, "storage:overview", |db| {
        let mut by_kind = Map::new();
        let mut used = 0;
        let kinds = "SELECT CASE WHEN instr(s3_key, '/') > 0 THEN substr(s3_key, 1, instr(s3_key, '/') - 1) ELSE 'other' END AS kind,
            COALESCE(SUM(size), 0) AS bytes FROM files WHERE deleted_at IS NULL GROUP BY kind";
        for row in db.prepare(kinds)?.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (k, b) = row?;
            by_kind.insert(k, b.into());
            used += b;
        }
        let names = channel_names(db)?;
        let channels: Vec<Value> = db
            .prepare(&format!("SELECT a.conversation_id, COUNT(*) AS files, COALESCE(SUM(f.size), 0) AS bytes {BASE} GROUP BY a.conversation_id ORDER BY bytes DESC LIMIT ?"))?
            .query_map([5], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?
            .map(|row| row.map(|(c, n, b)| json!({ "conversation_id": c, "files": n, "bytes": b, "channel_name": names.get(&c) })))
            .collect::<rusqlite::Result<_>>()?;
        let (top, _, _) = page(db, &(String::new(), Vec::new()), "f.size DESC, f.file_id", 5.0, 0)?;
        conn.emit("storage:overview", json!({ "used": used, "byKind": by_kind, "limit": plan_storage_bytes(), "channels": channels, "files": with_people(db, top)? }));
        Ok(())
    });
}

pub(crate) fn files(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "storage:files", |db| {
        let column = match p["sort"].as_str() {
            Some("date") => "f.created_at",
            Some("name") => "f.original_name COLLATE NOCASE",
            Some("uploader") => "f.uploaded_by_server_user_id",
            _ => "f.size",
        };
        let dir = if p["dir"].as_str() == Some("asc") { "ASC" } else { "DESC" };
        let limit = positive(&p["limit"]).unwrap_or(50.0).min(200.0);
        let offset = p["offset"].as_f64().filter(|n| *n >= 0.0).map_or(0, |n| n.floor() as i64);
        let Some(w) = filter(p, crate::time::now_ms()) else { return Ok(()) };
        let (items, total, bytes) = page(db, &w, &format!("{column} {dir}, f.file_id"), limit, offset)?;
        let mut out = json!({ "items": with_people(db, items)?, "total": total, "totalBytes": bytes, "offset": offset });
        if let Some(id) = text(&p["requestId"], 64) {
            out["requestId"] = id.into();
        }
        conn.emit("storage:files", out);
        Ok(())
    });
}

pub(crate) fn delete(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "storage:delete", |db| {
        let ids: Vec<String> = p["fileIds"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).take(MAX_DELETE).collect()).unwrap_or_default();
        let (deleted, bytes) = delete_stored(state, db, &ids)?;
        conn.emit("storage:deleted", json!({ "deleted": deleted, "bytes": bytes }));
        Ok(())
    });
}

/// Everything a filter matches. `dryRun` counts it first, so the dialog can say how much goes.
pub(crate) fn purge(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "storage:purge", |db| {
        let Some(w) = filter(p, crate::time::now_ms()) else { return Ok(()) };
        let matches: Vec<(String, i64)> =
            db.prepare(&format!("SELECT f.file_id, COALESCE(f.size, 0) {BASE}{}", w.0))?.query_map(rusqlite::params_from_iter(w.1.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        if p["dryRun"] == Value::Bool(true) {
            let bytes: i64 = matches.iter().map(|m| m.1).sum();
            conn.emit("storage:purge", json!({ "dryRun": true, "count": matches.len(), "bytes": bytes }));
            return Ok(());
        }
        let ids: Vec<String> = matches.into_iter().map(|m| m.0).collect();
        let (deleted, bytes) = delete_stored(state, db, &ids)?;
        conn.emit("storage:purge", json!({ "dryRun": false, "count": deleted, "bytes": bytes }));
        Ok(())
    });
}
