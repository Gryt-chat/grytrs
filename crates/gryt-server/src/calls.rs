//! Ringing a DM: `socket/handlers/calls.ts` and `socket/utils/callRings.ts`. There's no
//! `call:accept`: answering is joining the SFU room.

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::dm::sockets_of;
use crate::http::State;
use crate::socket::Conn;

const RING_TTL_MS: i64 = 30_000;

pub struct Ring {
    conversation_id: String,
    pub(crate) from: String,
    to: Vec<String>,
    timer: Option<tokio::task::AbortHandle>,
}

fn emit_to(state: &State, sid: &str, event: &str, payload: &Value) {
    for c in sockets_of(state, sid) {
        c.emit(event, payload.clone());
    }
}

/// The caller too: they aren't being rung, and would otherwise sit on "ringing…".
fn withdraw(state: &State, ring: &Ring, reason: &str, ended_by: Option<&str>) {
    let payload = json!({ "conversation_id": ring.conversation_id, "reason": reason, "ended_by": ended_by });
    for id in &ring.to {
        emit_to(state, id, "call:withdrawn", &payload);
    }
    emit_to(state, &ring.from, "call:withdrawn", &payload);
}

fn end_ring(state: &State, conversation_id: &str) -> Option<Ring> {
    let ring = state.rings.lock().unwrap().remove(conversation_id)?;
    if let Some(t) = &ring.timer {
        t.abort();
    }
    Some(ring)
}

/// `endRingsFor({ conversationId, answeredBy })`: answering is joining the room.
pub(crate) fn answered(state: &State, conversation_id: &str, by: &str) {
    if let Some(ring) = end_ring(state, conversation_id) {
        withdraw(state, &ring, "answered", Some(by));
    }
}

/// `endRingsFor({ withdrawn })`: ended by the server, naming nobody, so a block reads as the caller giving up.
pub(crate) fn withdrawn(state: &State, conversation_id: &str) {
    if let Some(ring) = end_ring(state, conversation_id) {
        withdraw(state, &ring, "cancelled", None);
    }
}

/// `endRingsFor({ callerGone })`: only the rings they started, once their last socket is gone.
pub(crate) fn caller_gone(state: &State, server_user_id: &str) {
    let mine: Vec<String> = state.rings.lock().unwrap().values().filter(|r| r.from == server_user_id).map(|r| r.conversation_id.clone()).collect();
    for id in mine {
        if let Some(ring) = end_ring(state, &id) {
            withdraw(state, &ring, "cancelled", None);
        }
    }
}

fn call_error(conn: &Conn, v: Value) {
    conn.emit("call:error", v);
}

fn valid(p: &Value) -> bool {
    p.get("accessToken").is_some_and(Value::is_string) && p.get("conversationId").is_some_and(Value::is_string)
}

/// Who a ring can't reach: whoever blocked the caller, and in a one-to-one whoever they blocked.
fn unreachable(db: &Connection, sid: &str, group: bool) -> rusqlite::Result<std::collections::HashSet<String>> {
    let mut out = crate::db::messages::blockers_of_sender(db, sid)?;
    if !group {
        out.extend(crate::db::messages::blocked_server_ids_for(db, sid)?);
    }
    Ok(out)
}

/// Three permissions: `send_direct_messages` so this isn't a way back into DMs, `join_voice` so
/// the room is joinable, and `start_calls`.
pub(crate) fn ring(state: &State, conn: &Conn, p: &Value) {
    if !valid(p) {
        return call_error(conn, json!({ "error": "invalid_payload", "message": "Invalid payload" }));
    }
    if let Some(r) = crate::rate::limited(state, conn, "call:ring", &crate::rate::RING) {
        return call_error(conn, r);
    }
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some(auth) = crate::send::require_auth(&db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let standing = crate::permissions::effective_standing(&db, &auth.server_user_id, Some(&auth.gryt_user_id));
        for perm in ["send_direct_messages", "start_calls", "join_voice"] {
            if !standing.has(perm) {
                conn.emit("server:error", json!({ "error": "forbidden", "message": format!("You do not have permission to do that ({perm})."), "permission": perm }));
                return Ok(());
            }
        }
        let me = auth.server_user_id.as_str();
        let conversation_id = p["conversationId"].as_str().unwrap();
        match crate::chat::conversation_access(&db, conversation_id, me)? {
            Err(refusal) => {
                call_error(conn, json!({ "error": refusal["error"], "message": refusal["message"] }));
                return Ok(());
            }
            Ok("channel") => {
                call_error(conn, json!({ "error": "not_a_conversation", "message": "A channel does not need ringing — just join it." }));
                return Ok(());
            }
            Ok(_) => {}
        }
        let others: Vec<String> = crate::dm::member_ids(&db, conversation_id)?.into_iter().filter(|id| id != me).collect();
        if others.is_empty() {
            call_error(conn, json!({ "error": "nobody_to_ring", "message": "There is nobody else in this conversation" }));
            return Ok(());
        }
        // Dropped without a word, like their messages: a block is never given away.
        let group = crate::db::messages::conversation_kind(&db, conversation_id)?.as_deref() == Some("group");
        let blocked = unreachable(&db, me, group)?;
        let rung: Vec<&String> = others.iter().filter(|id| !blocked.contains(*id)).collect();
        let mut callable = Vec::new();
        for id in &rung {
            if crate::dm::may_call(&db, me, id)? {
                callable.push((*id).clone());
            }
        }
        if !rung.is_empty() && callable.is_empty() {
            let message = if others.len() == 1 { "They're not taking calls from you on this server." } else { "Nobody in this group is taking calls from you on this server." };
            call_error(conn, json!({ "error": "contact_refused", "message": message }));
            return Ok(());
        }
        let now = crate::time::now_ms();
        {
            let mut rings = state.rings.lock().unwrap();
            // Two people pressing call at once is one call, and restarting the clock never times out.
            if rings.contains_key(conversation_id) {
                call_error(conn, json!({ "error": "already_ringing", "message": "This conversation is already ringing" }));
                return Ok(());
            }
            let timer = state.this.get().cloned().map(|weak| {
                let id = conversation_id.to_string();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(RING_TTL_MS as u64)).await;
                    let Some(state) = weak.upgrade() else { return };
                    let expired = {
                        let mut rings = state.rings.lock().unwrap();
                        // A newer ring may have replaced this one after the sleep, too late for its abort.
                        if rings.get(&id).and_then(|r| r.timer.as_ref()).map(tokio::task::AbortHandle::id) != Some(tokio::task::id()) {
                            return;
                        }
                        rings.remove(&id)
                    };
                    if let Some(r) = expired {
                        withdraw(&state, &r, "timeout", None);
                    }
                })
                .abort_handle()
            });
            rings.insert(conversation_id.into(), Ring { conversation_id: conversation_id.into(), from: me.into(), to: callable.clone(), timer });
        }
        let nickname = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.nickname.clone()).filter(|n| !n.is_empty()).unwrap_or(auth.nickname.clone());
        let incoming = json!({ "conversation_id": conversation_id, "from": { "server_user_id": me, "nickname": nickname }, "expires_at": now + RING_TTL_MS });
        for id in &callable {
            emit_to(state, id, "call:incoming", &incoming);
        }
        // The caller's own devices, so a ring started on the phone shows on the laptop too.
        emit_to(state, me, "call:ringing", &incoming);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("[Call] ring failed: {e}");
        call_error(conn, json!({ "error": "failed", "message": "Could not start the call" }));
    }
}

/// Ends the ring for everybody, or a group keeps ringing after the caller was told no.
/// `cancel` is the caller's own: anybody else saying stop is a decline.
fn answer(state: &State, conn: &Conn, p: &Value, cancel: bool) {
    if !valid(p) {
        return call_error(conn, json!({ "error": "invalid_payload", "message": "Invalid payload" }));
    }
    // A refused cancel goes unanswered, as in TS.
    if let Some(r) = crate::rate::limited(state, conn, if cancel { "call:cancel" } else { "call:decline" }, &crate::rate::CALL_ANSWER) {
        if !cancel {
            call_error(conn, r);
        }
        return;
    }
    let Some(db) = &state.db else { return };
    let auth = match crate::send::require_auth(&db.lock().unwrap(), state, conn, p, crate::time::now_ms()) {
        Ok(Some(a)) => a,
        _ => return,
    };
    let me = auth.server_user_id.as_str();
    let conversation_id = p["conversationId"].as_str().unwrap();
    let mine = state.rings.lock().unwrap().get(conversation_id).is_some_and(|r| if cancel { r.from == me } else { r.to.iter().any(|t| t == me) });
    // Silently fine: a ring that timed out just before the tap landed is the ordinary case.
    if !mine {
        return;
    }
    if let Some(ring) = end_ring(state, conversation_id) {
        withdraw(state, &ring, if cancel { "cancelled" } else { "declined" }, Some(me));
    }
}

pub(crate) fn decline(state: &State, conn: &Conn, p: &Value) {
    answer(state, conn, p, false);
}

pub(crate) fn cancel(state: &State, conn: &Conn, p: &Value) {
    answer(state, conn, p, true);
}
