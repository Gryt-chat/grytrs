//! `thread:create`, `thread:fetch`, `thread:status:set` and `thread:tags:set` from
//! `socket/handlers/chat.ts`. A thread lives in its channel; DMs have none.

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::messages::{self as msgs, Message, Thread};
use crate::http::State;
use crate::permissions;
use crate::send::{channel_recipients, dm_recipients, require_auth};
use crate::socket::Conn;

fn not_found() -> Value {
    json!({ "error": "thread_not_found", "message": "That thread no longer exists." })
}

fn read_only() -> Value {
    json!({ "error": "forbidden", "message": "This channel is read-only for your role.", "permission": "send_messages" })
}

fn run(state: &State, conn: &Conn, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return conn.emit("thread:error", failed.into()) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed}: {e}");
        conn.emit("thread:error", failed.into());
    }
}

/// The token, then access with refusals on `thread:error`: (sid, gryt, is_dm).
fn authorise(db: &Connection, state: &State, conn: &Conn, p: &Value) -> rusqlite::Result<Option<(String, String, bool)>> {
    let Some(auth) = require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(None) };
    match crate::chat::conversation_access(db, p["conversationId"].as_str().unwrap_or(""), &auth.server_user_id)? {
        Ok(kind) => Ok(Some((auth.server_user_id, auth.gryt_user_id, kind == "dm"))),
        Err(refusal) => {
            conn.emit("thread:error", refusal);
            Ok(None)
        }
    }
}

fn readers(state: &State, db: &Connection, conversation_id: &str, is_dm: bool, sender: Option<&str>) -> rusqlite::Result<Vec<Conn>> {
    if is_dm { dm_recipients(state, db, &crate::dm::member_ids(db, conversation_id)?, sender) } else { channel_recipients(state, db, conversation_id, sender) }
}

/// Start a thread from a message. Nothing is posted; the first reply is a chat:send with its id.
pub(crate) fn create(state: &State, conn: &Conn, p: &Value) {
    if !["conversationId", "rootMessageId", "accessToken"].iter().all(|k| p.get(*k).is_some_and(Value::is_string)) {
        return conn.emit("thread:error", "Invalid payload".into());
    }
    run(state, conn, "Failed to create thread", |db| {
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p)? else { return Ok(()) };
        let (conversation_id, root_id) = (p["conversationId"].as_str().unwrap(), p["rootMessageId"].as_str().unwrap());
        if is_dm {
            conn.emit("thread:error", json!({ "error": "threads_not_allowed", "message": "Threads are not available in direct messages." }));
            return Ok(());
        }
        if !permissions::may_in_channel(db, conversation_id, Some(&sid), "send_messages", Some(&gryt)) {
            conn.emit("thread:error", read_only());
            return Ok(());
        }
        let Some(root) = msgs::message_by_id(db, conversation_id, root_id)? else {
            conn.emit("thread:error", "Message not found".into());
            return Ok(());
        };
        if !root["thread_id"].is_null() {
            conn.emit("thread:error", json!({ "error": "already_in_thread", "message": "You can't start a thread from a message that is already in one." }));
            return Ok(());
        }
        // Idempotent: a double click, or two people at once, gets the one thread.
        let thread = match msgs::thread_by_root(db, root_id)? {
            Some(t) => t,
            None => {
                let title = p.get("title").and_then(Value::as_str).map(crate::js::trim).filter(|t| !t.is_empty()).map(|t| crate::js::slice(t, 200).to_string());
                let now = crate::time::iso_now();
                let thread = Thread {
                    thread_id: crate::db::members::random_uuid(), conversation_id: conversation_id.into(), root_message_id: root_id.into(), title,
                    created_by: Some(sid.clone()), status: "open".into(), tags: json!([]), reply_count: 0, locked: false, answer_message_id: None,
                    created_at: now.clone(), last_message_at: now,
                };
                db.execute(
                    "INSERT INTO threads (thread_id, conversation_id, root_message_id, title, created_by, status, reply_count, locked, created_at, last_message_at, tags) VALUES (?, ?, ?, ?, ?, 'open', 0, 0, ?, ?, NULL)",
                    rusqlite::params![thread.thread_id, thread.conversation_id, thread.root_message_id, thread.title, sid, thread.created_at, thread.last_message_at],
                )?;
                thread
            }
        };
        let summary = thread.summary(None);
        for r in readers(state, db, conversation_id, false, Some(&sid))? {
            r.emit("thread:created", summary.clone());
        }
        Ok(())
    });
}

/// The replies in a thread, and its root on the first page. Token-less, like chat:fetch.
/// TS takes `limit` and `before` as given here, unlike chat:fetch (GRYT-2295); so does this.
pub(crate) fn fetch(state: &State, conn: &Conn, p: &Value) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    let Some(db) = &state.db else { return conn.emit("thread:error", "Failed to fetch thread".into()) };
    let db = db.lock().unwrap();
    let sid = client.as_ref().and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"));
    let gryt = client.as_ref().and_then(|c| c.gryt_user_id.clone());
    let Some(sid) = sid.filter(|s| permissions::effective_standing(&db, s, gryt.as_deref()).has("read_messages")) else {
        let identified = client.as_ref().and_then(|c| c.server_user_id.as_deref()).is_some_and(|s| !s.is_empty() && !s.starts_with("temp_"));
        return crate::chat::refuse_read(conn, identified, "thread:error");
    };
    if let Some(r) = crate::rate::limited(state, conn, "chat:fetch", &crate::rate::FETCH) {
        return conn.emit("thread:error", r);
    }
    let (Some(conversation_id), Some(thread_id)) = (p.get("conversationId").and_then(Value::as_str), p.get("threadId").and_then(Value::as_str)) else {
        return conn.emit("thread:error", "Invalid fetch payload".into());
    };
    let result = (|| -> rusqlite::Result<()> {
        if let Err(refusal) = crate::chat::conversation_access(&db, conversation_id, &sid)? {
            conn.emit("thread:error", refusal);
            return Ok(());
        }
        let Some(thread) = msgs::thread(&db, thread_id)?.filter(|t| t.conversation_id == conversation_id) else {
            conn.emit("thread:error", not_found());
            return Ok(());
        };
        // `new Date(before)` in TS: an unreadable one throws, and the reply is the generic failure.
        let before = match p.get("before").and_then(Value::as_str) {
            Some(b) => match crate::time::parse_iso(b) {
                Some(ms) => Some(crate::time::iso(ms)),
                None => return Err(rusqlite::Error::InvalidParameterName("before".into())),
            },
            None => None,
        };
        // SQLite refuses a fractional LIMIT, so TS fails the request; so does this.
        let limit = match p.get("limit").and_then(Value::as_f64) {
            Some(l) if l.fract() != 0.0 || !l.is_finite() => return Err(rusqlite::Error::InvalidParameterName("limit".into())),
            Some(l) => l as i64,
            None => 50,
        };
        let hidden = msgs::blocked_server_ids_for(&db, &sid)?;
        let replies = msgs::thread_messages(&db, thread_id, limit, before.as_deref())?;
        // Before the block filter, unlike chat:fetch: a page of blocked senders shouldn't end the scrollback.
        let has_more = replies.len() as i64 >= limit;
        let now = crate::time::now_ms();
        let enrich = |list: Vec<Message>| -> rusqlite::Result<Vec<Message>> {
            let list = crate::chat::enrich_senders(&db, list)?.into_iter().map(|m| crate::chat::poll_for_viewer(m, Some(&sid), now)).collect();
            crate::chat::enrich_attachments(&db, list)
        };
        let visible: Vec<Message> = replies.into_iter().filter(|m| !hidden.contains(m["sender_server_id"].as_str().unwrap_or(""))).collect();
        let items = enrich(visible)?;
        let mut root = Value::Null;
        if before.is_none()
            && let Some(r) = msgs::message_by_id(&db, conversation_id, &thread.root_message_id)?
            && !hidden.contains(r["sender_server_id"].as_str().unwrap_or(""))
        {
            root = enrich(vec![r])?.pop().map_or(Value::Null, Value::Object);
        }
        let mut out = json!({
            "conversation_id": conversation_id,
            "thread": {
                "thread_id": thread.thread_id, "conversation_id": thread.conversation_id, "root_message_id": thread.root_message_id, "title": thread.title,
                "created_by": thread.created_by, "status": thread.status, "reply_count": thread.reply_count, "locked": thread.locked,
                "answer_message_id": thread.answer_message_id, "created_at": thread.created_at, "last_message_at": thread.last_message_at,
            },
            "root": root, "items": items, "hasMore": has_more,
        });
        if before.is_some() {
            out["before"] = p["before"].clone();
        }
        conn.emit("thread:history", out);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("thread:fetch failed: {e}");
        conn.emit("thread:error", "Failed to fetch thread".into());
    }
}

/// The checks status and tags share: send rights here, the thread, and author or moderator.
fn editable(db: &Connection, conn: &Conn, p: &Value, sid: &str, gryt: &str) -> rusqlite::Result<Option<Thread>> {
    let conversation_id = p["conversationId"].as_str().unwrap_or("");
    let may = |perm| permissions::may_in_channel(db, conversation_id, Some(sid), perm, Some(gryt));
    if !may("send_messages") {
        conn.emit("thread:error", read_only());
        return Ok(None);
    }
    let Some(thread) = msgs::thread(db, p["threadId"].as_str().unwrap_or(""))?.filter(|t| t.conversation_id == conversation_id) else {
        conn.emit("thread:error", not_found());
        return Ok(None);
    };
    if thread.created_by.as_deref() != Some(sid) && !may("manage_messages") {
        conn.emit("thread:error", json!({ "error": "forbidden", "message": "Only the topic's author or a moderator can change this.", "permission": "manage_messages" }));
        return Ok(None);
    }
    Ok(Some(thread))
}

fn update_of(t: &Thread) -> Value {
    json!({
        "conversation_id": t.conversation_id, "thread_id": t.thread_id, "root_message_id": t.root_message_id,
        "reply_count": t.reply_count, "last_message_at": t.last_message_at, "status": t.status,
    })
}

/// 'solved' stays repliable; 'closed' stops new replies, which chat:send checks.
pub(crate) fn set_status(state: &State, conn: &Conn, p: &Value) {
    if !["conversationId", "threadId", "accessToken"].iter().all(|k| p.get(*k).is_some_and(Value::is_string)) {
        return conn.emit("thread:error", "Invalid payload".into());
    }
    let Some(status) = p.get("status").and_then(Value::as_str).filter(|s| ["open", "solved", "closed"].contains(s)) else {
        return conn.emit("thread:error", json!({ "error": "bad_status", "message": "A topic is open, solved or closed." }));
    };
    run(state, conn, "Failed to update the topic.", |db| {
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p)? else { return Ok(()) };
        let Some(thread) = editable(db, conn, p, &sid, &gryt)? else { return Ok(()) };
        let conversation_id = p["conversationId"].as_str().unwrap();
        // The answer has to be a reply in this thread, and only rides on solved.
        let mut answer = None;
        if status == "solved"
            && let Some(id) = p.get("answerMessageId").and_then(Value::as_str)
        {
            match msgs::message_by_id(db, conversation_id, id)? {
                Some(reply) if reply["thread_id"] == thread.thread_id.as_str() => answer = Some(id.to_string()),
                _ => {
                    conn.emit("thread:error", json!({ "error": "bad_answer", "message": "The answer has to be a reply in this topic." }));
                    return Ok(());
                }
            }
        }
        if db.execute("UPDATE threads SET status = ?, answer_message_id = ? WHERE thread_id = ?", rusqlite::params![status, answer, thread.thread_id])? == 0 {
            conn.emit("thread:error", "Failed to update the topic.".into());
            return Ok(());
        }
        let Some(updated) = msgs::thread(db, &thread.thread_id)? else { return Ok(()) };
        let mut upd = update_of(&updated);
        upd["answer_message_id"] = updated.answer_message_id.clone().into();
        for r in readers(state, db, conversation_id, is_dm, None)? {
            r.emit("thread:updated", upd.clone());
        }
        Ok(())
    });
}

/// Unknown tag ids are dropped against the channel's own list.
pub(crate) fn set_tags(state: &State, conn: &Conn, p: &Value) {
    if !["conversationId", "threadId", "accessToken"].iter().all(|k| p.get(*k).is_some_and(Value::is_string)) || !p.get("tagIds").is_some_and(Value::is_array) {
        return conn.emit("thread:error", "Invalid payload".into());
    }
    run(state, conn, "Failed to update the topic.", |db| {
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p)? else { return Ok(()) };
        let Some(thread) = editable(db, conn, p, &sid, &gryt)? else { return Ok(()) };
        let conversation_id = p["conversationId"].as_str().unwrap();
        let channel = crate::db::channels::list_channels(db)?.into_iter().find(|c| c.channel_id == conversation_id);
        let valid: Vec<String> = channel.map(|c| c.forum_tags.iter().filter_map(|t| t["id"].as_str().map(String::from)).collect()).unwrap_or_default();
        let tags: Vec<&str> = p["tagIds"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|t| valid.iter().any(|v| v == t)).take(20).collect();
        let stored = (!tags.is_empty()).then(|| json!(tags).to_string());
        if db.execute("UPDATE threads SET tags = ? WHERE thread_id = ?", rusqlite::params![stored, thread.thread_id])? == 0 {
            conn.emit("thread:error", "Failed to update the topic.".into());
            return Ok(());
        }
        let Some(updated) = msgs::thread(db, &thread.thread_id)? else { return Ok(()) };
        let mut upd = update_of(&updated);
        upd["tags"] = updated.tags.clone();
        for r in readers(state, db, conversation_id, is_dm, None)? {
            r.emit("thread:updated", upd.clone());
        }
        Ok(())
    });
}
