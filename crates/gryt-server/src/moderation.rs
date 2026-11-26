//! Timed mutes: `moderation/spamTimeout.ts` and `announceMute` in `moderation/timeout.ts`.

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::spam::{STRIKE_MEMORY_MS, Verdict, timeout_minutes};

const SPAM_AUDIT_ACTION: &str = "spam_timeout";

/// A number as `JSON.stringify` writes it: 13 and not 13.0.
fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 { json!(n as i64) } else { json!(n) }
}

fn rounded(n: f64) -> f64 {
    (n * 10.0).round() / 10.0
}

/// The member's sockets learn the mute and its end. The row is written first, or a reconnect clears it.
/// shortcut: no SFU audio push until voice signalling is ported.
pub(crate) fn announce_mute(state: &State, server_user_id: &str, until_ms: Option<i64>, spam: bool) {
    let muted = until_ms.is_some();
    let mut clients = state.clients.lock().unwrap();
    let sockets: Vec<crate::socket::Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    let mut payload = json!({ "muted": muted, "expiresAt": until_ms.map(crate::time::iso) });
    if spam {
        payload["reason"] = "spam".into();
    }
    for conn in sockets {
        let Some(c) = clients.get_mut(&conn.id).filter(|c| c.server_user_id.as_deref() == Some(server_user_id)) else { continue };
        c.is_server_muted = muted;
        conn.emit("server:muted", payload.clone());
    }
    drop(clients);
    if let Some(until) = until_ms {
        schedule_lift(state, server_user_id, until);
    }
}

/// The row lapses by itself, but the sockets only learn on a reconnect, so this tells them when.
/// A newer mute leaves the row muted, so an older timer firing finds it so and does nothing.
fn schedule_lift(state: &State, server_user_id: &str, until_ms: i64) {
    let Some(weak) = state.this.get().cloned() else { return };
    let wait = (until_ms - crate::time::now_ms()).max(0) as u64 + 250;
    let sid = server_user_id.to_string();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        let Some(state) = weak.upgrade() else { return };
        let still = state.db.as_ref().and_then(|db| crate::db::members::user_by_server_id(&db.lock().unwrap(), &sid).ok().flatten());
        let Some(user) = still else { return };
        if user.moderation(crate::time::now_ms()).0 {
            return;
        }
        announce_mute(&state, &sid, None, false);
        crate::members::announce(&state);
    });
}

/// `timeOutSpammer`: the same timeout a moderator gives, one step longer per strike this week.
/// Returns when it ends. The caller announces the member list once its lock is gone.
pub(crate) fn time_out_spammer(state: &State, db: &Connection, sid: &str, verdict: &Verdict, sensitivity: &str, place: &str, now: i64) -> rusqlite::Result<i64> {
    let prior: i64 = db.query_row(
        "SELECT COUNT(*) AS n FROM audit_log WHERE action = ? AND target = ? AND created_at >= ?",
        params![SPAM_AUDIT_ACTION, sid, crate::time::iso(now - STRIKE_MEMORY_MS)],
        |r| r.get(0),
    )?;
    let minutes = timeout_minutes(prior);
    let until = now + minutes * 60_000;
    db.execute("UPDATE users SET is_server_muted = ?, server_mute_expires_at = ? WHERE server_user_id = ?", params![1, crate::time::iso(until), sid])?;
    announce_mute(state, sid, Some(until), true);

    let mut signals = Map::new();
    for (name, points) in &verdict.signals {
        signals.insert((*name).into(), js_number(rounded(*points)));
    }
    let meta = json!({
        "signals": signals, "score": js_number(rounded(verdict.score)), "threshold": js_number(verdict.threshold),
        "newMemberWeight": js_number(verdict.weight), "sensitivity": sensitivity, "in": place, "strike": prior + 1,
        "minutes": minutes, "expiresAt": crate::time::iso(until),
    });
    let text = crate::js::slice(&meta.to_string(), 4000).to_string();
    let inserted = db.execute(
        "INSERT INTO audit_log (event_id, actor_server_user_id, action, target, meta_json, created_at) VALUES (?, NULL, ?, ?, ?, ?)",
        params![crate::db::members::random_uuid(), SPAM_AUDIT_ACTION, crate::js::slice(sid, 120), text, crate::time::iso(now)],
    );
    if let Err(e) = inserted {
        eprintln!("audit log write failed: {e}");
    }
    eprintln!("Spam filter timeout user={sid} minutes={minutes} strike={} score={}", prior + 1, rounded(verdict.score));
    Ok(until)
}

/// `textMuteFor` and `textMuteError`: named, with the expiry, so the composer can say when it lifts.
pub(crate) fn text_mute_error(user: &crate::db::members::User, now: i64) -> Option<Value> {
    if !user.moderation(now).0 {
        return None;
    }
    let until = user.server_mute_expires_at.as_deref().map(crate::time::reiso);
    let message = until.as_ref().map_or("You are muted on this server.".to_string(), |u| format!("You are muted on this server until {u}."));
    Some(json!({ "error": "muted", "expiresAt": until, "message": message }))
}

/// `spamRefusal`.
pub(crate) fn spam_refusal(until: i64) -> Value {
    let iso = crate::time::iso(until);
    json!({ "error": "muted", "expiresAt": iso, "message": format!("The spam filter muted you on this server until {iso}."), "reason": "spam" })
}
