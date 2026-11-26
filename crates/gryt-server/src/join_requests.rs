//! The join queue for a server on the `request` policy: `db/sqlite/joinRequests.ts` and its
//! handlers in `admin.ts`. Readable whatever the policy, so switching away hides nobody owed a decision.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::http::State;
use crate::moderation::audit;
use crate::reports::auth_with;
use crate::socket::Conn;

pub(crate) struct Request {
    pub gryt_user_id: String,
    pub nickname: String,
    pub note: Option<String>,
    pub status: &'static str,
    pub created_at: String,
}

/// Anything unrecognised reads as pending, so an odd row leaves somebody outside.
fn row(r: &Row) -> rusqlite::Result<Request> {
    let status = r.get::<_, Option<String>>("status")?.unwrap_or_default().to_lowercase();
    Ok(Request {
        gryt_user_id: r.get("gryt_user_id")?,
        nickname: r.get::<_, Option<String>>("nickname")?.unwrap_or_default(),
        note: r.get("note")?,
        status: match status.as_str() {
            "approved" => "approved",
            "denied" => "denied",
            _ => "pending",
        },
        created_at: r.get("created_at")?,
    })
}

fn get(db: &Connection, gryt: &str) -> rusqlite::Result<Option<Request>> {
    db.query_row("SELECT * FROM join_requests WHERE gryt_user_id = ?", [gryt], row).optional()
}

/// `createOrRefreshJoinRequest`: a decided row is left alone, and a pending one keeps its place.
pub(crate) fn ask(db: &Connection, gryt: &str, nickname: &str, note: Option<&str>, now: i64) -> rusqlite::Result<Request> {
    let existing = get(db, gryt)?;
    if let Some(r) = existing.as_ref().filter(|r| r.status != "pending") {
        return get(db, &r.gryt_user_id).map(|r| r.expect("just read"));
    }
    let nickname = crate::js::slice(crate::js::trim(if nickname.is_empty() { "User" } else { nickname }), 50);
    let note = note.map(|n| crate::js::slice(crate::js::trim(n), 300)).filter(|n| !n.is_empty());
    if existing.is_some() {
        db.execute("UPDATE join_requests SET nickname = ?, note = COALESCE(?, note) WHERE gryt_user_id = ?", params![nickname, note, gryt])?;
    } else {
        db.execute("INSERT INTO join_requests (gryt_user_id, nickname, note, status, created_at) VALUES (?, ?, ?, 'pending', ?)", params![gryt, nickname, note, crate::time::iso(now)])?;
    }
    Ok(get(db, gryt)?.expect("just written"))
}

/// The row goes, so leaving later puts them back at the door rather than readmitting them.
pub(crate) fn clear(db: &Connection, gryt: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM join_requests WHERE gryt_user_id = ?", [gryt]).map(drop)
}

fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

/// shortcut: no rate limit until those are ported.
pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_join_requests"))?.is_none() {
            return Ok(());
        }
        let pending: Vec<Request> = db.prepare("SELECT * FROM join_requests WHERE status = 'pending' ORDER BY created_at ASC")?.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
        let requests: Vec<Value> = pending
            .iter()
            .map(|r| json!({ "grytUserId": r.gryt_user_id, "nickname": r.nickname, "note": r.note, "createdAt": crate::time::reiso(&r.created_at) }))
            .collect();
        conn.emit("server:joinRequests", json!({ "serverId": state.cfg.server_id, "requests": requests }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:joinRequests:list failed {e}");
        fail(conn, "join_requests_failed", "Failed to load join requests.");
    }
}

/// Everyone who can act on the queue sees it change, so two moderators don't both decide one person.
pub(crate) fn decide(state: &State, conn: &Conn, p: &Value) {
    let decision = p.get("decision").and_then(Value::as_str).filter(|d| ["approved", "denied"].contains(d));
    let (Some(gryt), Some(decision)) = (p.get("grytUserId").and_then(Value::as_str), decision) else {
        return fail(conn, "invalid_payload", "grytUserId and decision are required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_join_requests"))? else { return Ok(false) };
        let gryt = crate::js::trim(gryt);
        if get(&db, gryt)?.is_none() {
            fail(conn, "join_request_missing", "No such join request.");
            return Ok(false);
        }
        db.execute(
            "UPDATE join_requests SET status = ?, decided_at = ?, decided_by_server_user_id = ? WHERE gryt_user_id = ?",
            params![decision, crate::time::iso_now(), auth.server_user_id, gryt],
        )?;
        let decided = get(&db, gryt)?.expect("just written");
        let action = if decision == "approved" { "join_request_approve" } else { "join_request_deny" };
        audit(&db, Some(&auth.server_user_id), action, Some(&decided.gryt_user_id), Some(json!({ "nickname": decided.nickname })));
        // Before the broadcast, which TS sends after its awaits.
        conn.emit("server:joinRequest:decided", json!({ "serverId": state.cfg.server_id, "grytUserId": decided.gryt_user_id, "decision": decision }));
        Ok(true)
    })();
    match done {
        Ok(true) => crate::details::broadcast_ui_update(state),
        Ok(false) => {}
        Err(e) => {
            eprintln!("server:joinRequests:decide failed {e}");
            fail(conn, "join_request_decide_failed", "Failed to decide join request.");
        }
    }
}
