use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::db::members::{self, User};
use crate::dm::{direct_conversation_id, is_friend_of, member_ids, messages_rule};
use crate::http::State;
use crate::socket::Conn;

// How long a request waits, and how long before the same person may send another.
const WAIT_MS: i64 = 30 * 24 * 60 * 60_000;
const DAY_MS: i64 = 24 * 60 * 60_000;
const MAX_PER_DAY: i64 = 10;
const MAX_CHARS: usize = 1_000;
const MAX_SEALED: usize = 8 * 1024;
// Everything one conversation may leave on the server before the other side has said yes.
const MAX_HELD: i64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Gate {
    Open,
    Request,
    Waiting,
    TooMany,
    Refused,
}

impl Gate {
    pub fn refusal(self, new_app: bool) -> Option<Value> {
        let (error, message) = match self {
            Gate::Open => return None,
            Gate::Request if new_app => return None,
            Gate::Waiting if new_app => ("request_waiting", "You can write more once they accept your message.".into()),
            Gate::TooMany if new_app => ("too_many_requests", format!("You've written to {MAX_PER_DAY} new people today. Try again tomorrow.")),
            _ => ("contact_refused", "They're not taking messages from you on this server.".into()),
        };
        Some(json!({ "error": error, "message": message }))
    }
}

pub(crate) fn gate(db: &Connection, sender: &str, recipient: &str) -> rusqlite::Result<Gate> {
    let Some(r) = members::user_by_server_id(db, recipient)? else { return Ok(Gate::Refused) };
    match messages_rule(db, &r.gryt_user_id)?.as_str() {
        "everyone" => return Ok(Gate::Open),
        "nobody" => return Ok(Gate::Refused),
        _ => {}
    }
    let Some(s) = members::user_by_server_id(db, sender)? else { return Ok(Gate::Refused) };
    if is_friend_of(db, &r, &s)? {
        return Ok(Gate::Open);
    }
    if s.gryt_user_id.starts_with(crate::auth::identity::BOT_SUB_PREFIX) {
        return Ok(Gate::Refused);
    }
    let now = crate::time::now_ms();
    let row: Option<(String, Option<String>)> = db
        .query_row("SELECT state, sent_at FROM message_requests WHERE from_gryt_user_id = ? AND to_gryt_user_id = ?", [&s.gryt_user_id, &r.gryt_user_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    if let Some((state, sent_at)) = row {
        if state == "accepted" {
            return Ok(Gate::Open);
        }
        if sent_at.is_some_and(|at| at > crate::time::iso(now - WAIT_MS)) {
            return Ok(Gate::Waiting);
        }
    }
    let today: i64 = db.query_row("SELECT COUNT(*) FROM message_requests WHERE from_gryt_user_id = ? AND sent_at > ?", [&s.gryt_user_id, &crate::time::iso(now - DAY_MS)], |r| r.get(0))?;
    Ok(if today >= MAX_PER_DAY { Gate::TooMany } else { Gate::Request })
}

pub(crate) fn accepted(db: &Connection, by: &User, from: &User) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS (SELECT 1 FROM message_requests WHERE from_gryt_user_id = ? AND to_gryt_user_id = ? AND state = 'accepted')", [&from.gryt_user_id, &by.gryt_user_id], |r| r.get(0))
}

pub(crate) fn too_much(gate: Gate, chars: usize, sealed: usize, files: usize) -> Option<Value> {
    if gate != Gate::Request {
        return None;
    }
    if files > 0 {
        return Some(json!({ "error": "request_text_only", "message": "You can send files once they accept your message." }));
    }
    (chars > MAX_CHARS || sealed > MAX_SEALED).then(|| json!({ "error": "request_too_long", "message": "That's too long for a first message." }))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shown {
    All,
    // Only the apps that ask for message requests.
    Asking,
    Nobody,
}

pub(crate) fn shown(db: &Connection, conversation_id: &str, sid: &str) -> rusqlite::Result<Shown> {
    let dm: Option<(Option<String>, Option<String>)> = db
        .query_row("SELECT created_by_server_user_id, last_message_at FROM conversations WHERE conversation_id = ? AND kind = 'dm'", [conversation_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((created_by, last)) = dm else { return Ok(Shown::All) };
    let Some(peer) = member_ids(db, conversation_id)?.into_iter().find(|m| m != sid) else { return Ok(Shown::All) };
    let state: Option<String> = db
        .query_row(
            "SELECT q.state FROM message_requests q JOIN users f ON f.gryt_user_id = q.from_gryt_user_id JOIN users t ON t.gryt_user_id = q.to_gryt_user_id
              WHERE f.server_user_id = ? AND t.server_user_id = ?",
            [&peer, sid],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match state.as_deref() {
        Some("pending") => Shown::Asking,
        Some("deleted") if !wrote_in(db, conversation_id, sid)? => Shown::Nobody,
        // Opened by the other side, with nothing said yet.
        None if last.is_none() && created_by.as_deref() != Some(sid) && gate(db, &peer, sid)? != Gate::Open => Shown::Nobody,
        _ => Shown::All,
    })
}

fn wrote_in(db: &Connection, conversation_id: &str, sid: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS (SELECT 1 FROM messages WHERE conversation_id = ? AND (sender_server_id = ? OR mls_sender_server_id = ?))", [conversation_id, sid, sid], |r| r.get(0))
}

pub(crate) fn takes_requests(state: &State, conn: &Conn) -> bool {
    state.clients.lock().unwrap().get(&conn.id).is_some_and(|c| c.message_requests)
}

pub(crate) fn audience(state: &State, db: &Connection, conversation_id: &str, conns: Vec<Conn>) -> rusqlite::Result<Vec<Conn>> {
    let who: Vec<(String, bool)> = {
        let clients = state.clients.lock().unwrap();
        conns.iter().map(|c| clients.get(&c.id).map(|c| (c.server_user_id.clone().unwrap_or_default(), c.message_requests)).unwrap_or_default()).collect()
    };
    let mut known: HashMap<&str, Shown> = HashMap::new();
    let mut out = Vec::new();
    for (conn, (sid, asks)) in conns.into_iter().zip(&who) {
        let shown = match known.get(sid.as_str()) {
            Some(s) => *s,
            None => *known.entry(sid).or_insert(shown(db, conversation_id, sid)?),
        };
        if shown == Shown::All || (shown == Shown::Asking && *asks) {
            out.push(conn);
        }
    }
    Ok(out)
}

pub(crate) fn has_room(db: &Connection, conversation_id: &str, group_id: &str, members: &[String], me: &str, more: usize) -> rusqlite::Result<bool> {
    let Some(peer) = members.iter().find(|m| *m != me) else { return Ok(true) };
    if shown(db, conversation_id, peer)? == Shown::All {
        return Ok(true);
    }
    let held: i64 = db.query_row(
        "SELECT (SELECT COALESCE(SUM(LENGTH(data)), 0) FROM mls_log WHERE group_id = ?1) + (SELECT COALESCE(SUM(LENGTH(data)), 0) FROM mls_welcomes WHERE group_id = ?1)",
        [group_id],
        |r| r.get(0),
    )?;
    Ok(held + more as i64 <= MAX_HELD)
}

fn pending(db: &Connection, me: &User) -> rusqlite::Result<Vec<String>> {
    db.prepare(
        "SELECT u.server_user_id FROM message_requests q JOIN users u ON u.gryt_user_id = q.from_gryt_user_id
          WHERE q.to_gryt_user_id = ?1 AND q.state = 'pending' AND q.sent_at > ?2 AND u.is_active = 1
            AND NOT EXISTS (SELECT 1 FROM blocks WHERE (blocker_gryt_user_id = ?1 AND blocked_gryt_user_id = q.from_gryt_user_id) OR (blocker_gryt_user_id = q.from_gryt_user_id AND blocked_gryt_user_id = ?1))
          ORDER BY q.sent_at DESC",
    )?
    .query_map([&me.gryt_user_id, &crate::time::iso(crate::time::now_ms() - WAIT_MS)], |r| r.get(0))?
    .collect()
}

fn push_list(state: &State, db: &Connection, sid: &str) -> rusqlite::Result<()> {
    let Some(me) = members::user_by_server_id(db, sid)? else { return Ok(()) };
    let mut items = Vec::new();
    for from in pending(db, &me)? {
        items.extend(crate::dm::view_for(db, sid, &direct_conversation_id(&from, sid))?);
    }
    for c in crate::dm::sockets_of(state, sid).into_iter().filter(|c| takes_requests(state, c)) {
        c.emit("dm:requests", json!({ "items": items }));
    }
    Ok(())
}

// Called with the gate the message came through, once it's stored and before it goes out. True when both sides have the conversation again.
pub(crate) fn written(state: &State, db: &Connection, conversation_id: &str, me: &str, members: &[String], gate: Gate) -> rusqlite::Result<bool> {
    let Some(peer) = members.iter().find(|m| *m != me) else { return Ok(false) };
    let (Some(from), Some(to)) = (members::user_by_server_id(db, me)?, members::user_by_server_id(db, peer)?) else { return Ok(false) };
    let at = crate::time::iso_now();
    let answered = db.execute(
        "INSERT INTO message_requests (from_gryt_user_id, to_gryt_user_id, state) VALUES (?, ?, 'accepted')
         ON CONFLICT(from_gryt_user_id, to_gryt_user_id) DO UPDATE SET state = 'accepted' WHERE state != 'accepted'",
        [&to.gryt_user_id, &from.gryt_user_id],
    )? > 0;
    if gate == Gate::Request {
        db.execute(
            "INSERT INTO message_requests (from_gryt_user_id, to_gryt_user_id, state, sent_at) VALUES (?, ?, 'pending', ?)
             ON CONFLICT(from_gryt_user_id, to_gryt_user_id) DO UPDATE SET state = 'pending', sent_at = excluded.sent_at",
            [&from.gryt_user_id, &to.gryt_user_id, &at],
        )?;
        push_list(state, db, peer)?;
        send_welcomes(state, db, conversation_id, peer)?;
    }
    if answered {
        push_list(state, db, me)?;
    }
    let announced = answered || gate == Gate::Request;
    if announced {
        crate::send::announce_conversation(state, db, conversation_id, members);
    }
    Ok(announced)
}

fn send_welcomes(state: &State, db: &Connection, conversation_id: &str, sid: &str) -> rusqlite::Result<()> {
    let conns = audience(state, db, conversation_id, crate::dm::sockets_of(state, sid))?;
    for w in crate::mls::welcomes(db, sid, conversation_id)? {
        for c in &conns {
            c.emit("mls:welcome", w.clone());
        }
    }
    Ok(())
}

fn let_in(state: &State, db: &Connection, from_sid: &str, me_sid: &str) -> rusqlite::Result<()> {
    let changed = db.execute(
        "UPDATE message_requests SET state = 'accepted' WHERE state IN ('pending', 'deleted')
            AND from_gryt_user_id = (SELECT gryt_user_id FROM users WHERE server_user_id = ?) AND to_gryt_user_id = (SELECT gryt_user_id FROM users WHERE server_user_id = ?)",
        [from_sid, me_sid],
    )?;
    if changed == 0 {
        return Ok(());
    }
    push_list(state, db, me_sid)?;
    let id = direct_conversation_id(from_sid, me_sid);
    crate::send::announce_conversation(state, db, &id, &[from_sid.to_string(), me_sid.to_string()]);
    send_welcomes(state, db, &id, me_sid)
}

pub(crate) fn befriended(state: &State, db: &Connection, a: &str, b: &str) -> rusqlite::Result<()> {
    let_in(state, db, a, b)?;
    let_in(state, db, b, a)
}

// Each is a gryt id and a server id. When a request was sent is kept, so ending things can't be used to send another.
pub(crate) fn ended(state: &State, db: &Connection, a: (&str, &str), b: (&str, &str)) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE message_requests SET state = CASE state WHEN 'accepted' THEN 'closed' WHEN 'pending' THEN 'deleted' ELSE state END
          WHERE (from_gryt_user_id = ?1 AND to_gryt_user_id = ?2) OR (from_gryt_user_id = ?2 AND to_gryt_user_id = ?1)",
        [a.0, b.0],
    )?;
    push_list(state, db, a.1)?;
    push_list(state, db, b.1)
}

pub(crate) fn open_to_all(state: &State, db: &Connection, gryt: &str) -> rusqlite::Result<()> {
    let Some(me) = members::user_by_gryt_id(db, gryt)? else { return Ok(()) };
    for from in pending(db, &me)? {
        let_in(state, db, &from, &me.server_user_id)?;
    }
    Ok(())
}

pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    crate::dm::run(state, conn, "Could not list message requests", |db| {
        let Some(a) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        if let Some(c) = state.clients.lock().unwrap().get_mut(&conn.id) {
            c.message_requests = true;
        }
        push_list(state, db, &a.server_user_id)
    });
}

pub(crate) fn answer(state: &State, conn: &Conn, p: &Value, accept: bool) {
    crate::dm::run(state, conn, "Could not answer the message request", |db| {
        let Some(a) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let me = a.server_user_id.as_str();
        let members = member_ids(db, p["conversationId"].as_str().unwrap_or_default())?;
        let from = members.iter().find(|m| *m != me).filter(|from| direct_conversation_id(from, me) == p["conversationId"] && members.iter().any(|m| m == me));
        let Some(from) = from else {
            crate::dm::err(conn, "not_found", "No such conversation");
            return Ok(());
        };
        if accept {
            return let_in(state, db, from, me);
        }
        db.execute(
            "UPDATE message_requests SET state = 'deleted' WHERE state = 'pending'
                AND from_gryt_user_id = (SELECT gryt_user_id FROM users WHERE server_user_id = ?) AND to_gryt_user_id = ?",
            [from, &a.gryt_user_id],
        )?;
        db.execute(
            "DELETE FROM mls_welcomes WHERE server_user_id = ? AND group_id IN (SELECT g.group_id FROM mls_groups g WHERE g.conversation_id = ?)",
            [me, &direct_conversation_id(from, me)],
        )?;
        push_list(state, db, me)
    });
}
