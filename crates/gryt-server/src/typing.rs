use rusqlite::Connection;
use serde_json::{Value, json};

use crate::http::State;
use crate::socket::Conn;

const TYPING_TIMEOUT_MS: u64 = 8_000;
const MAX_THREAD_ID: usize = 64;

fn key(sid: &str, conversation_id: &str, thread_id: Option<&str>) -> String {
    format!("{sid}:{conversation_id}:{}", thread_id.unwrap_or(""))
}

fn audience(state: &State, db: &Connection, conversation_id: &str, typist: &str, own_socket: &str) -> rusqlite::Result<Option<Vec<Conn>>> {
    let Ok(kind) = crate::chat::conversation_access(db, conversation_id, typist)? else { return Ok(None) };
    let blockers = crate::db::messages::blockers_of_sender(db, typist)?;
    let members = if kind == "dm" { crate::dm::member_ids(db, conversation_id)? } else { Vec::new() };
    let clients = state.clients.lock().unwrap().clone();
    let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    sockets.sort_by_key(|c| c.seq);
    let mut out = Vec::new();
    for conn in sockets {
        let Some(sid) = clients.get(&conn.id).and_then(|c| c.server_user_id.clone()) else { continue };
        if conn.id == own_socket || blockers.contains(&sid) {
            continue;
        }
        let ok = if kind == "dm" { members.contains(&sid) } else { crate::permissions::may_view_channel(db, conversation_id, &sid, None)? };
        if ok {
            out.push(conn);
        }
    }
    Ok(Some(if kind == "dm" { crate::message_requests::audience(state, db, conversation_id, out)? } else { out }))
}

fn stop(state: &State, db: &Connection, sid: &str, conversation_id: &str, thread_id: Option<&str>, own_socket: &str) -> rusqlite::Result<()> {
    if let Some(t) = state.typing.lock().unwrap().remove(&key(sid, conversation_id, thread_id)) {
        t.abort();
    }
    for r in audience(state, db, conversation_id, sid, own_socket)?.unwrap_or_default() {
        r.emit("chat:stop_typing", json!({ "serverUserId": sid, "conversationId": conversation_id, "threadId": thread_id }));
    }
    Ok(())
}

fn typist(state: &State, conn: &Conn, p: &Value) -> Option<(String, String, Option<String>)> {
    let sid = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone())?;
    let conversation_id = p.get("conversationId").filter(|v| crate::js::truthy(Some(v))).map(crate::js::string)?;
    let thread_id = p.get("threadId").filter(|v| !v.is_null()).map(crate::js::string);
    if thread_id.as_ref().is_some_and(|t| crate::js::len(t) > MAX_THREAD_ID) {
        return None;
    }
    Some((sid, conversation_id, thread_id))
}

pub(crate) fn typing(state: &State, conn: &Conn, p: &Value) {
    let Some((sid, conversation_id, thread_id)) = typist(state, conn, p) else { return };
    if crate::rate::over(state, conn, "chat:typing", &crate::rate::TYPING) {
        return;
    }
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let Ok(Some(user)) = crate::db::members::user_by_server_id(&db, &sid) else { return };
    if user.moderation(crate::time::now_ms()).0 {
        return;
    }
    let Ok(Some(to)) = audience(state, &db, &conversation_id, &sid, &conn.id) else { return };
    let k = key(&sid, &conversation_id, thread_id.as_deref());
    if let Some(weak) = state.this.get().cloned() {
        let (sid2, conv2, thread2, own) = (sid.clone(), conversation_id.clone(), thread_id.clone(), conn.id.clone());
        let task = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(TYPING_TIMEOUT_MS)).await;
            let Some(state) = weak.upgrade() else { return };
            let Some(db) = &state.db else { return };
            let db = db.lock().unwrap();
            let mut timers = state.typing.lock().unwrap();
            let k = key(&sid2, &conv2, thread2.as_deref());
            if timers.get(&k).map(tokio::task::AbortHandle::id) != Some(tokio::task::id()) {
                return;
            }
            timers.remove(&k);
            drop(timers);
            if let Ok(Some(to)) = audience(&state, &db, &conv2, &sid2, &own) {
                for r in to {
                    r.emit("chat:stop_typing", json!({ "serverUserId": sid2, "conversationId": conv2, "threadId": thread2 }));
                }
            }
        });
        if let Some(old) = state.typing.lock().unwrap().insert(k, task.abort_handle()) {
            old.abort();
        }
    }
    let payload = json!({
        "serverUserId": sid, "nickname": user.nickname, "avatarFileId": user.avatar_file_id, "avatarWorn": user.avatar_worn,
        "conversationId": conversation_id, "threadId": thread_id,
    });
    for r in to {
        r.emit("chat:typing", payload.clone());
    }
}

pub(crate) fn stop_typing(state: &State, conn: &Conn, p: &Value) {
    let Some((sid, conversation_id, thread_id)) = typist(state, conn, p) else { return };
    // The typing timer ends it when this is one too many.
    if crate::rate::over(state, conn, "chat:stop_typing", &crate::rate::TYPING) {
        return;
    }
    let Some(db) = &state.db else { return };
    let _ = stop(state, &db.lock().unwrap(), &sid, &conversation_id, thread_id.as_deref(), &conn.id);
}
