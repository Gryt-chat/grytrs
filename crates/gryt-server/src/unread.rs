//! Read markers and the mention list: `socket/handlers/readMarkers.ts` and `mentions.ts`.

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::socket::Conn;

fn rows(db: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = db.prepare(sql)?;
    let names: Vec<String> = stmt.column_names().map(String::from).collect();
    stmt.query_map(args, |r| {
        let mut o = Map::new();
        for (i, n) in names.iter().enumerate() {
            o.insert(n.clone(), match r.get_ref(i)? {
                rusqlite::types::ValueRef::Null => Value::Null,
                rusqlite::types::ValueRef::Integer(n) => n.into(),
                rusqlite::types::ValueRef::Real(f) => f.into(),
                v => v.as_str().map(Into::into).unwrap_or(Value::Null),
            });
        }
        Ok(Value::Object(o))
    })?
    .collect()
}

fn counts(db: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<(String, i64)>> {
    db.prepare(sql)?.query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn user(state: &State, conn: &Conn) -> Option<String> {
    state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"))
}

fn allowed(db: &Connection, row: &Value, sid: &str) -> rusqlite::Result<bool> {
    Ok(crate::chat::conversation_access(db, row["conversation_id"].as_str().unwrap_or(""), sid)?.is_ok())
}

fn send_state(db: &Connection, conn: &Conn, sid: &str) -> rusqlite::Result<()> {
    let markers = rows(db, "SELECT conversation_id, read_through_at, read_through_message_id FROM read_markers WHERE server_user_id = ?", [sid])?;
    let by_conversation = counts(
        db,
        "SELECT m.conversation_id AS conversation_id, COUNT(*) AS n FROM read_markers r JOIN messages m ON m.conversation_id = r.conversation_id
           AND (m.created_at > r.read_through_at OR (m.created_at = r.read_through_at AND m.message_id > r.read_through_message_id))
         WHERE r.server_user_id = ? AND m.thread_id IS NULL AND m.sender_server_id != ? AND m.sender_server_id != 'system' GROUP BY m.conversation_id",
        [sid, sid],
    )?;
    let unopened = counts(
        db,
        "SELECT m.conversation_id AS conversation_id, COUNT(*) AS n FROM users u JOIN channels c JOIN messages m ON m.conversation_id = c.channel_id
         LEFT JOIN read_markers r ON r.server_user_id = u.server_user_id AND r.conversation_id = c.channel_id
         WHERE u.server_user_id = ? AND r.conversation_id IS NULL
           AND m.created_at > MAX(u.created_at, COALESCE((SELECT unread_from FROM server_config LIMIT 1), ''))
           AND m.thread_id IS NULL AND m.sender_server_id != u.server_user_id AND m.sender_server_id != 'system' GROUP BY m.conversation_id",
        [sid],
    )?;
    let visible_channels = crate::permissions::visible_channel_ids(db, Some(sid), None);
    let mut visible = Vec::new();
    for m in markers {
        if allowed(db, &m, sid)? {
            visible.push(m);
        }
    }
    let mut open = Map::new();
    for (id, n) in by_conversation {
        if visible.iter().any(|m| m["conversation_id"] == id.as_str()) {
            open.insert(id, n.into());
        }
    }
    for (id, n) in unopened {
        if visible_channels.contains(&id) {
            open.insert(id, n.into());
        }
    }
    conn.emit("read:list", json!({ "markers": visible, "counts": open }));
    Ok(())
}

fn report(what: &str, r: rusqlite::Result<()>) {
    if let Err(e) = r {
        eprintln!("{what} failed: {e}");
    }
}

pub(crate) fn read_list(state: &State, conn: &Conn) {
    let (Some(sid), Some(db)) = (user(state, conn), &state.db) else { return };
    if crate::rate::over(state, conn, "read:list", &crate::rate::LIST) {
        return;
    }
    report("read:list", send_state(&db.lock().unwrap(), conn, &sid));
}

/// Forward only: two devices race, and the one that finishes last isn't the one that read furthest.
pub(crate) fn read_set(state: &State, conn: &Conn, p: &Value) {
    let (Some(sid), Some(db)) = (user(state, conn), &state.db) else { return };
    if crate::rate::over(state, conn, "read:set", &crate::rate::SEEN) {
        return;
    }
    let Some(conversation_id) = p.get("conversationId").filter(|v| crate::js::truthy(Some(v))).and_then(Value::as_str) else { return };
    let db = db.lock().unwrap();
    report("read:set", (|| {
        // A DM's marker would be a read receipt on an encrypted message.
        if crate::chat::conversation_access(&db, conversation_id, &sid)? != Ok("channel") {
            return Ok(());
        }
        let at: Option<(String, String)> = match p.get("messageId").filter(|v| crate::js::truthy(Some(v))).and_then(Value::as_str) {
            Some(id) => db.query_row("SELECT created_at, message_id FROM messages WHERE conversation_id = ? AND message_id = ?", [conversation_id, id], |r| Ok((r.get(0)?, r.get(1)?))),
            None => db.query_row(
                "SELECT created_at, message_id FROM messages WHERE conversation_id = ? ORDER BY created_at DESC, message_id DESC LIMIT 1",
                [conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ),
        }
        .map(Some)
        .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?;
        if let Some((created_at, message_id)) = at {
            db.execute(
                "INSERT INTO read_markers (server_user_id, conversation_id, read_through_at, read_through_message_id) VALUES (?, ?, ?, ?)
                 ON CONFLICT(server_user_id, conversation_id) DO UPDATE SET read_through_at = excluded.read_through_at, read_through_message_id = excluded.read_through_message_id
                  WHERE excluded.read_through_at > read_markers.read_through_at
                     OR (excluded.read_through_at = read_markers.read_through_at AND excluded.read_through_message_id > read_markers.read_through_message_id)",
                params![sid, conversation_id, created_at, message_id],
            )?;
        }
        send_state(&db, conn, &sid)
    })());
}

fn send_mentions(db: &Connection, conn: &Conn, sid: &str) -> rusqlite::Result<()> {
    let mut mentions = Vec::new();
    for m in rows(
        db,
        "SELECT m.conversation_id, m.message_id, m.created_at, m.kind, msg.thread_id FROM mentions m
         JOIN messages msg ON msg.conversation_id = m.conversation_id AND msg.message_id = m.message_id
         WHERE m.server_user_id = ? AND m.seen_at IS NULL ORDER BY m.created_at ASC LIMIT ?",
        params![sid, 100],
    )? {
        if allowed(db, &m, sid)? {
            mentions.push(m);
        }
    }
    let (mut counts, mut thread_counts) = (Map::new(), Map::new());
    for m in &mentions {
        let bump = |o: &mut Map<String, Value>, k: &str| {
            let n = o.get(k).and_then(Value::as_i64).unwrap_or(0) + 1;
            o.insert(k.into(), n.into());
        };
        bump(&mut counts, m["conversation_id"].as_str().unwrap_or(""));
        if let Some(t) = m["thread_id"].as_str().filter(|t| !t.is_empty()) {
            bump(&mut thread_counts, t);
        }
    }
    conn.emit("mentions:list", json!({ "mentions": mentions, "counts": counts, "threadCounts": thread_counts }));
    Ok(())
}

pub(crate) fn mentions_list(state: &State, conn: &Conn) {
    let (Some(sid), Some(db)) = (user(state, conn), &state.db) else { return };
    if crate::rate::over(state, conn, "mentions:list", &crate::rate::LIST) {
        return;
    }
    report("mentions:list", send_mentions(&db.lock().unwrap(), conn, &sid));
}

/// A conversation clears its timeline, a thread that thread, `includeThreads` both, nothing the lot.
pub(crate) fn mentions_seen(state: &State, conn: &Conn, p: &Value) {
    let (Some(sid), Some(db)) = (user(state, conn), &state.db) else { return };
    if crate::rate::over(state, conn, "mentions:seen", &crate::rate::SEEN) {
        return;
    }
    let db = db.lock().unwrap();
    let field = |k: &str| p.get(k).filter(|v| crate::js::truthy(Some(v)));
    let conversation_id = field("conversationId").and_then(Value::as_str);
    report("mentions:seen", (|| {
        let seen_at = crate::time::iso(crate::time::now_ms());
        match conversation_id {
            Some(c) => {
                if crate::chat::conversation_access(&db, c, &sid)?.is_err() {
                    return Ok(());
                }
                if let Some(t) = field("threadId").and_then(Value::as_str) {
                    db.execute(
                        "UPDATE mentions SET seen_at = ? WHERE server_user_id = ? AND conversation_id = ? AND seen_at IS NULL
                         AND message_id IN (SELECT message_id FROM messages WHERE conversation_id = ? AND thread_id = ?)",
                        params![seen_at, sid, c, c, t],
                    )?;
                } else if field("includeThreads").is_some() {
                    db.execute("UPDATE mentions SET seen_at = ? WHERE server_user_id = ? AND conversation_id = ? AND seen_at IS NULL", params![seen_at, sid, c])?;
                } else {
                    db.execute(
                        "UPDATE mentions SET seen_at = ? WHERE server_user_id = ? AND conversation_id = ? AND seen_at IS NULL
                         AND message_id IN (SELECT message_id FROM messages WHERE conversation_id = ? AND thread_id IS NULL)",
                        params![seen_at, sid, c, c],
                    )?;
                }
            }
            None => {
                db.execute("UPDATE mentions SET seen_at = ? WHERE server_user_id = ? AND seen_at IS NULL", params![seen_at, sid])?;
            }
        }
        send_mentions(&db, conn, &sid)
    })());
}
