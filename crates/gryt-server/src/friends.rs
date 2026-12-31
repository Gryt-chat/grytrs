use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::auth::tokens::TokenPayload;
use crate::db::members::{self, User};
use crate::dm::{either_has_blocked, sockets_of};
use crate::http::State;
use crate::message_requests::Gate;
use crate::socket::Conn;

const FRIEND_REQUEST_TTL_MS: i64 = 30 * 24 * 60 * 60_000;
const MAX_OUTGOING_FRIEND_REQUESTS: i64 = 100;
const MAX_REACHABLE_IDS: usize = 500;

fn cutoff() -> String {
    crate::time::iso(crate::time::now_ms() - FRIEND_REQUEST_TTL_MS)
}

pub(crate) fn ordered<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a < b { (a, b) } else { (b, a) }
}

fn people(db: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<(String, Value)>> {
    let mut stmt = db.prepare(sql)?;
    let rows = stmt.query_map(args, |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (gryt, sid, nickname, avatar, at) = row?;
        if let Some(sid) = sid.filter(|s| !s.is_empty()) {
            out.push((gryt, json!({ "serverUserId": sid, "nickname": nickname, "avatarFileId": avatar, "at": at })));
        }
    }
    Ok(out)
}

fn friend_list(db: &Connection, gryt: &str) -> rusqlite::Result<Value> {
    let since = cutoff();
    let friends = people(
        db,
        "SELECT f.other AS gryt_user_id, u.server_user_id, u.nickname, u.avatar_file_id, f.created_at AS at
           FROM (SELECT CASE WHEN a_gryt_user_id = ? THEN b_gryt_user_id ELSE a_gryt_user_id END AS other, created_at
                   FROM friendships WHERE a_gryt_user_id = ? OR b_gryt_user_id = ?) f
           LEFT JOIN users u ON u.gryt_user_id = f.other ORDER BY f.created_at",
        [gryt, gryt, gryt],
    )?;
    let incoming = people(
        db,
        "SELECT r.from_gryt_user_id AS gryt_user_id, u.server_user_id, u.nickname, u.avatar_file_id, r.created_at AS at
           FROM friend_requests r LEFT JOIN users u ON u.gryt_user_id = r.from_gryt_user_id
          WHERE r.to_gryt_user_id = ? AND r.ignored = 0 AND r.created_at > ? ORDER BY r.created_at",
        [gryt, &since],
    )?;
    let outgoing = people(
        db,
        "SELECT r.to_gryt_user_id AS gryt_user_id, u.server_user_id, u.nickname, u.avatar_file_id, r.created_at AS at
           FROM friend_requests r LEFT JOIN users u ON u.gryt_user_id = r.to_gryt_user_id
          WHERE r.from_gryt_user_id = ? AND r.created_at > ? ORDER BY r.created_at",
        [gryt, &since],
    )?;
    let mut shown = Vec::new();
    for (from, v) in incoming {
        if !either_has_blocked(db, gryt, &from)? {
            shown.push(v);
        }
    }
    let strip = |l: Vec<(String, Value)>| l.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
    Ok(json!({ "friends": strip(friends), "incoming": shown, "outgoing": strip(outgoing) }))
}

fn push_list(state: &State, db: &Connection, sid: &str, gryt: &str) -> rusqlite::Result<()> {
    let list = friend_list(db, gryt)?;
    for c in sockets_of(state, sid) {
        c.emit("friend:list", list.clone());
    }
    Ok(())
}

fn request_exists(db: &Connection, from: &str, to: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT ignored FROM friend_requests WHERE from_gryt_user_id = ? AND to_gryt_user_id = ? AND created_at > ?", [from, to, &cutoff()], |_| Ok(()))
        .optional()
        .map(|r| r.is_some())
}

fn drop_requests_between(db: &Connection, a: &str, b: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM friend_requests WHERE (from_gryt_user_id = ? AND to_gryt_user_id = ?) OR (from_gryt_user_id = ? AND to_gryt_user_id = ?)", [a, b, b, a]).map(drop)
}

fn make_friends(state: &State, db: &Connection, a: (&str, &str), b: (&str, &str)) -> rusqlite::Result<()> {
    let (x, y) = ordered(a.0, b.0);
    db.execute("INSERT OR IGNORE INTO friendships (a_gryt_user_id, b_gryt_user_id, created_at) VALUES (?, ?, ?)", [x, y, &crate::time::iso_now()])?;
    drop_requests_between(db, a.0, b.0)?;
    crate::message_requests::befriended(state, db, a.1, b.1)
}

fn unfriend(state: &State, db: &Connection, a: (&str, &str), b: (&str, &str)) -> rusqlite::Result<()> {
    let (x, y) = ordered(a.0, b.0);
    db.execute("DELETE FROM friendships WHERE a_gryt_user_id = ? AND b_gryt_user_id = ?", [x, y])?;
    crate::message_requests::ended(state, db, a, b)
}

fn forget_friendship(state: &State, db: &Connection, a: (&str, &str), b: (&str, &str)) -> rusqlite::Result<()> {
    unfriend(state, db, a, b)?;
    drop_requests_between(db, a.0, b.0)
}

fn ids(u: &User) -> (&str, &str) {
    (&u.gryt_user_id, &u.server_user_id)
}

#[track_caller]
fn friend_error(conn: &Conn, v: Value) {
    conn.emit("friend:error", v);
}

fn not_a_member(conn: &Conn, sid: &Value) {
    friend_error(conn, json!({ "error": "unknown_member", "message": "That person is not a member of this server", "serverUserId": sid }));
}

fn begin(state: &State, db: &Connection, conn: &Conn, p: &Value) -> rusqlite::Result<Option<(TokenPayload, User)>> {
    let Some(target) = p.get("serverUserId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        friend_error(conn, json!({ "error": "invalid_payload", "message": "Invalid payload" }));
        return Ok(None);
    };
    let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(None) };
    match members::user_by_server_id(db, target)? {
        Some(u) if target != auth.server_user_id && !u.gryt_user_id.starts_with(crate::auth::identity::BOT_SUB_PREFIX) => Ok(Some((auth, u))),
        _ => {
            not_a_member(conn, &p["serverUserId"]);
            Ok(None)
        }
    }
}

fn run(state: &State, conn: &Conn, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return friend_error(conn, json!({ "error": "failed", "message": failed })) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed} {e}");
        friend_error(conn, json!({ "error": "failed", "message": failed }));
    }
}

pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "Couldn't load your friends.", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        conn.emit("friend:list", friend_list(db, &auth.gryt_user_id)?);
        Ok(())
    });
}

pub(crate) fn request(state: &State, conn: &Conn, p: &Value) {
    let timed_out = std::cell::Cell::new(false);
    run(state, conn, "Couldn't send the friend request.", |db| {
        let Some((auth, target)) = begin(state, db, conn, p)? else { return Ok(()) };
        let (me, them, me_sid, them_sid) = (auth.gryt_user_id.as_str(), target.gryt_user_id.as_str(), auth.server_user_id.as_str(), target.server_user_id.as_str());
        if !target.is_active {
            not_a_member(conn, &json!(them_sid));
            return Ok(());
        }
        let now = crate::time::now_ms();
        let Some(user) = members::user_by_server_id(db, me_sid)? else { return Ok(()) };
        if let Some(refusal) = crate::moderation::text_mute_error(&user, now) {
            friend_error(conn, refusal);
            return Ok(());
        }
        if request_exists(db, them, me)? {
            if either_has_blocked(db, me, them)? {
                return push_list(state, db, me_sid, me);
            }
            make_friends(state, db, (me, me_sid), ids(&target))?;
            push_list(state, db, me_sid, me)?;
            return push_list(state, db, them_sid, them);
        }
        let blocked = either_has_blocked(db, me, them)?;
        if !blocked && crate::dm::messages_rule(db, them)? == "nobody" {
            friend_error(conn, json!({ "error": "contact_refused", "message": "They're not taking friend requests on this server.", "serverUserId": them_sid }));
            return Ok(());
        }
        if request_exists(db, me, them)? {
            return push_list(state, db, me_sid, me);
        }
        let waiting: i64 = db.query_row("SELECT COUNT(*) AS n FROM friend_requests WHERE from_gryt_user_id = ? AND created_at > ?", [me, &cutoff()], |r| r.get(0))?;
        if waiting >= MAX_OUTGOING_FRIEND_REQUESTS {
            friend_error(conn, json!({ "error": "too_many_requests", "message": "You have too many friend requests waiting. Cancel some first." }));
            return Ok(());
        }
        let send = crate::spam::Send::Dm { conversation_id: format!("friend:{them_sid}"), recipients: vec![them_sid.into()], size: 0.0, new_conversation: true, attachments: 0.0 };
        let cfg = members::server_config(db).ok().flatten();
        if let Some(until) = crate::send::dropped_as_spam(state, db, cfg.as_ref(), &user, me, &send, true, now)? {
            friend_error(conn, crate::moderation::spam_refusal(until));
            timed_out.set(true);
            return Ok(());
        }
        db.execute("DELETE FROM friend_requests WHERE created_at <= ?", [&cutoff()])?;
        let stored = db.execute("INSERT OR IGNORE INTO friend_requests (from_gryt_user_id, to_gryt_user_id, ignored, created_at) VALUES (?, ?, 0, ?)", [me, them, &crate::time::iso_now()])? > 0;
        push_list(state, db, me_sid, me)?;
        if stored && !blocked {
            push_list(state, db, them_sid, them)?;
            let nickname = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.nickname.clone());
            for c in sockets_of(state, them_sid) {
                c.emit("friend:request:incoming", json!({ "serverUserId": me_sid, "nickname": nickname }));
            }
            let conversation = format!("friend:{me_sid}");
            let preview = || crate::push::message_preview(state, db, nickname.as_deref(), None, "Wants to be friends", &conversation, None);
            let push = crate::push::Push { kind: "friend", conversation_id: &conversation, accept: &|_| true, preview: Some(&preview), even_if_present: false, sealed_for: None };
            crate::push::notify(state, db, &[them_sid.to_string()], &push);
        }
        Ok(())
    });
    if timed_out.get() {
        crate::members::announce(state);
    }
}

pub(crate) fn accept(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "Couldn't accept the friend request.", |db| {
        let Some((auth, target)) = begin(state, db, conn, p)? else { return Ok(()) };
        let (me, them) = (auth.gryt_user_id.as_str(), target.gryt_user_id.as_str());
        if !request_exists(db, them, me)? || either_has_blocked(db, me, them)? {
            db.execute("DELETE FROM friend_requests WHERE from_gryt_user_id = ? AND to_gryt_user_id = ?", [them, me])?;
            return push_list(state, db, &auth.server_user_id, me);
        }
        make_friends(state, db, (me, &auth.server_user_id), ids(&target))?;
        push_list(state, db, &auth.server_user_id, me)?;
        push_list(state, db, &target.server_user_id, them)
    });
}

pub(crate) fn decline(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "Couldn't decline the friend request.", |db| {
        let Some((auth, target)) = begin(state, db, conn, p)? else { return Ok(()) };
        db.execute("UPDATE friend_requests SET ignored = 1 WHERE from_gryt_user_id = ? AND to_gryt_user_id = ?", [&target.gryt_user_id, &auth.gryt_user_id])?;
        push_list(state, db, &auth.server_user_id, &auth.gryt_user_id)
    });
}

pub(crate) fn cancel(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "Couldn't cancel the friend request.", |db| {
        let Some((auth, target)) = begin(state, db, conn, p)? else { return Ok(()) };
        db.execute("DELETE FROM friend_requests WHERE from_gryt_user_id = ? AND to_gryt_user_id = ?", [&auth.gryt_user_id, &target.gryt_user_id])?;
        push_list(state, db, &auth.server_user_id, &auth.gryt_user_id)?;
        push_list(state, db, &target.server_user_id, &target.gryt_user_id)
    });
}

pub(crate) fn remove(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "Couldn't remove the friend.", |db| {
        let Some((auth, target)) = begin(state, db, conn, p)? else { return Ok(()) };
        unfriend(state, db, (&auth.gryt_user_id, &auth.server_user_id), ids(&target))?;
        push_list(state, db, &auth.server_user_id, &auth.gryt_user_id)?;
        push_list(state, db, &target.server_user_id, &target.gryt_user_id)
    });
}

#[track_caller]
pub(crate) fn server_error(conn: &Conn, v: Value) {
    conn.emit("server:error", v);
}

pub(crate) fn run_server(state: &State, conn: &Conn, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return server_error(conn, json!({ "error": failed })) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed} {e}");
        server_error(conn, json!({ "error": failed }));
    }
}

pub(crate) fn block(state: &State, conn: &Conn, p: &Value) {
    if !crate::js::truthy(p.get("serverUserId")) {
        return server_error(conn, json!({ "error": "invalid_payload" }));
    }
    run_server(state, conn, "block_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let target_id = p["serverUserId"].as_str();
        if target_id == Some(auth.server_user_id.as_str()) {
            server_error(conn, json!({ "error": "cannot_block_self" }));
            return Ok(());
        }
        let Some(target) = target_id.map(|t| members::user_by_server_id(db, t)).transpose()?.flatten() else {
            server_error(conn, json!({ "error": "user_not_found" }));
            return Ok(());
        };
        db.execute("INSERT OR IGNORE INTO blocks (blocker_gryt_user_id, blocked_gryt_user_id, created_at) VALUES (?, ?, ?)", [&auth.gryt_user_id, &target.gryt_user_id, &crate::time::iso_now()])?;
        crate::voice::end_one_to_one_call(state, &auth.server_user_id, &target.server_user_id);
        crate::voice::sync_hidden_peers(state, db, &auth.server_user_id)?;
        forget_friendship(state, db, (&auth.gryt_user_id, &auth.server_user_id), ids(&target))?;
        push_list(state, db, &auth.server_user_id, &auth.gryt_user_id)?;
        push_list(state, db, &target.server_user_id, &target.gryt_user_id)?;
        conn.emit("user:blocked", json!({ "serverUserId": p["serverUserId"] }));
        Ok(())
    });
}

pub(crate) fn unblock(state: &State, conn: &Conn, p: &Value) {
    if !crate::js::truthy(p.get("serverUserId")) {
        return server_error(conn, json!({ "error": "invalid_payload" }));
    }
    run_server(state, conn, "unblock_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        if let Some(target) = p["serverUserId"].as_str().map(|t| members::user_by_server_id(db, t)).transpose()?.flatten() {
            db.execute("DELETE FROM blocks WHERE blocker_gryt_user_id = ? AND blocked_gryt_user_id = ?", [&auth.gryt_user_id, &target.gryt_user_id])?;
            crate::voice::sync_hidden_peers(state, db, &auth.server_user_id)?;
            forget_friendship(state, db, (&auth.gryt_user_id, &auth.server_user_id), ids(&target))?;
            push_list(state, db, &target.server_user_id, &target.gryt_user_id)?;
        }
        conn.emit("user:unblocked", json!({ "serverUserId": p["serverUserId"] }));
        Ok(())
    });
}

pub(crate) fn blocks_list(state: &State, conn: &Conn, p: &Value) {
    run_server(state, conn, "blocks_list_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        conn.emit("user:blocks", json!({ "blocked": blocked_by(db, &auth.gryt_user_id)? }));
        Ok(())
    });
}

// Released desktop builds can't read the list without grytUserId, so the key stays and is always empty.
fn blocked_by(db: &Connection, gryt: &str) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = db.prepare(
        "SELECT b.created_at, u.server_user_id, u.nickname FROM blocks b
         LEFT JOIN users u ON u.gryt_user_id = b.blocked_gryt_user_id WHERE b.blocker_gryt_user_id = ? ORDER BY b.created_at DESC",
    )?;
    stmt.query_map([gryt], |r| {
        Ok(json!({ "grytUserId": "", "serverUserId": r.get::<_, Option<String>>(1)?, "nickname": r.get::<_, Option<String>>(2)?, "createdAt": r.get::<_, String>(0)? }))
    })?
    .collect()
}

fn contact_rule(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str).filter(|r| ["everyone", "friends", "nobody"].contains(r))
}

fn send_prefs(db: &Connection, conn: &Conn, gryt: &str) -> rusqlite::Result<()> {
    let row: Option<(String, String)> = db.query_row("SELECT messages, calls FROM contact_prefs WHERE gryt_user_id = ?", [gryt], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let (m, c) = row.unwrap_or_default();
    let rule = |v: String| contact_rule(Some(&Value::String(v))).unwrap_or("friends").to_string();
    conn.emit("contact:prefs", json!({ "messages": rule(m), "calls": rule(c) }));
    Ok(())
}

pub(crate) fn prefs_get(state: &State, conn: &Conn, p: &Value) {
    run_server(state, conn, "contact_prefs_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        send_prefs(db, conn, &auth.gryt_user_id)
    });
}

pub(crate) fn prefs_set(state: &State, conn: &Conn, p: &Value) {
    let (Some(messages), Some(calls)) = (contact_rule(p.get("messages")), contact_rule(p.get("calls"))) else {
        return server_error(conn, json!({ "error": "invalid_payload" }));
    };
    run_server(state, conn, "contact_prefs_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        if messages == "friends" && calls == "friends" {
            db.execute("DELETE FROM contact_prefs WHERE gryt_user_id = ?", [&auth.gryt_user_id])?;
        } else {
            db.execute(
                "INSERT INTO contact_prefs (gryt_user_id, messages, calls, updated_at) VALUES (?, ?, ?, ?)
                 ON CONFLICT(gryt_user_id) DO UPDATE SET messages = excluded.messages, calls = excluded.calls, updated_at = excluded.updated_at",
                params![auth.gryt_user_id, messages, calls, crate::time::iso_now()],
            )?;
        }
        if messages == "everyone" {
            crate::message_requests::open_to_all(state, db, &auth.gryt_user_id)?;
        }
        send_prefs(db, conn, &auth.gryt_user_id)
    });
}

pub(crate) fn reachable(state: &State, conn: &Conn, p: &Value) {
    let Some(ids) = p.get("ids").and_then(Value::as_array).filter(|a| a.len() <= MAX_REACHABLE_IDS && a.iter().all(Value::is_string)) else {
        return server_error(conn, json!({ "error": "invalid_payload" }));
    };
    run_server(state, conn, "contact_reachable_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let mut seen: Vec<&str> = Vec::new();
        let (mut out, mut requests) = (Vec::new(), Vec::new());
        let asks = crate::message_requests::takes_requests(state, conn);
        for id in ids.iter().filter_map(Value::as_str) {
            if seen.contains(&id) || id == me {
                seen.push(id);
                continue;
            }
            seen.push(id);
            let open: bool = db.query_row("SELECT 1 FROM conversations WHERE conversation_id = ?", [crate::dm::direct_conversation_id(me, id)], |_| Ok(())).optional()?.is_some();
            let gate = crate::message_requests::gate(db, me, id)?;
            if open || gate == Gate::Open {
                out.push(id);
            } else if asks && gate == Gate::Request {
                requests.push(id);
            }
        }
        conn.emit("contact:reachable", if asks { json!({ "ids": out, "requests": requests }) } else { json!({ "ids": out }) });
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_block_list_names_the_member_but_not_their_account() {
        let dir = std::env::temp_dir().join(format!("gryt-friends-blocks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let kari = crate::db::members::upsert_user(&db, "acct-kari", "kari", None, 0).unwrap();
        db.execute("INSERT INTO blocks (blocker_gryt_user_id, blocked_gryt_user_id, created_at) VALUES ('acct-mia', 'acct-kari', 'x')", []).unwrap();
        let list = super::blocked_by(&db, "acct-mia").unwrap();
        assert_eq!(list, vec![serde_json::json!({ "grytUserId": "", "serverUserId": kari.server_user_id, "nickname": "kari", "createdAt": "x" })]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
