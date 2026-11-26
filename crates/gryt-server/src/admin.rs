//! Moderation from `socket/handlers/admin.ts`: kick, ban, unban, the ban list, mute, deafen,
//! the audit log, and which invite a member came in on. shortcut: no rate limits until those are ported.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::http::State;
use crate::moderation::{audit, gryt_of};
use crate::reports::{auth_with, outranks};
use crate::socket::Conn;

const MAX_BAN_MINUTES: f64 = 525_600.0;
const MAX_MUTE_MINUTES: f64 = 1440.0;

fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

/// `resolveBanExpiry` and `resolveMuteExpiry`: anything unusable means no end, not a refusal.
fn expiry(v: Option<&Value>, cap: f64, now: i64) -> Option<i64> {
    let minutes = crate::polls::js_number(v.filter(|v| !v.is_null())?).floor();
    (minutes.is_finite() && minutes > 0.0).then(|| now + (minutes.min(cap) * 60_000.0) as i64)
}

/// TS trims whatever came, so a reason that isn't text throws.
fn reason_of(p: &Value) -> rusqlite::Result<Option<&str>> {
    match p.get("reason") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(r)) => Ok(Some(r)),
        Some(_) => Err(rusqlite::Error::InvalidQuery),
    }
}

/// What a handler that changed somebody's standing does last: everyone hears it, as in TS.
fn finish(state: &State, conn: &Conn, done: rusqlite::Result<bool>, event: &str, error: &str, message: &str) {
    match done {
        Ok(true) => {
            crate::members::sync_all_clients(state);
            crate::members::broadcast_member_list(state);
        }
        Ok(false) => {}
        Err(e) => {
            eprintln!("{event} failed {e}");
            fail(conn, error, message);
        }
    }
}

fn target_of(p: &Value) -> Option<&str> {
    p.get("targetServerUserId").and_then(Value::as_str)
}

pub(crate) fn kick(state: &State, conn: &Conn, p: &Value) {
    let Some(target) = target_of(p).map(crate::js::trim) else { return fail(conn, "invalid_payload", "targetServerUserId required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("kick_members"))? else { return Ok(false) };
        if !outranks(&db, conn, &auth, &st, target, "kick") {
            return Ok(false);
        }
        let Some(gryt) = gryt_of(state, &db, target)? else {
            fail(conn, "not_found", "Could not resolve user to kick.");
            return Ok(false);
        };
        crate::moderation::evict(state, &db, target, &gryt, "kick", reason_of(p)?)?;
        audit(&db, Some(&auth.server_user_id), "kick", Some(target), Some(json!({ "reason": p.get("reason").unwrap_or(&Value::Null) })));
        conn.emit("server:kick:success", json!({ "targetServerUserId": target }));
        Ok(true)
    })();
    finish(state, conn, done, "server:kick", "kick_failed", "Failed to kick user.");
}

/// Sent to the moderator alone: an invite code in the member list would hand every member working codes.
pub(crate) fn member_invite(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("create_invite"))?.is_none() {
            return Ok(());
        }
        let target = target_of(p).map(crate::js::trim).unwrap_or("");
        if target.is_empty() {
            fail(conn, "invalid_payload", "targetServerUserId required.");
            return Ok(());
        }
        let code = joined_with(&db, target)?;
        let invite = match code.as_deref().filter(|c| !c.is_empty()) {
            Some(c) => invite_of(&db, c)?,
            None => None,
        };
        conn.emit("server:member:invite", json!({
            "targetServerUserId": target, "code": code, "active": invite.is_some_and(|i| !i.revoked),
            "usesConsumed": invite.map_or(0, |i| i.uses_consumed), "maxUses": invite.map_or(0, |i| i.max_uses),
        }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:member:invite failed {e}");
        fail(conn, "member_invite_failed", "Could not look that up.");
    }
}

fn joined_with(db: &Connection, server_user_id: &str) -> rusqlite::Result<Option<String>> {
    Ok(db.query_row("SELECT joined_with_invite_code FROM users WHERE server_user_id = ?", [server_user_id], |r| r.get(0)).optional()?.flatten())
}

#[derive(Clone, Copy)]
struct Invite {
    revoked: bool,
    uses_consumed: i64,
    max_uses: i64,
}

/// The fields of `rowToInvite` these handlers read.
fn invite_of(db: &Connection, code: &str) -> rusqlite::Result<Option<Invite>> {
    db.query_row("SELECT revoked, uses_consumed, max_uses, uses_remaining FROM invites WHERE code = ?", [code], |r| {
        let (max, remaining): (Option<i64>, Option<i64>) = (r.get(2)?, r.get(3)?);
        let (max, remaining) = (max.unwrap_or(1), remaining.unwrap_or(0));
        Ok(Invite {
            revoked: r.get::<_, Option<i64>>(0)? == Some(1),
            uses_consumed: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
            max_uses: if max < 0 || remaining < 0 { -1 } else { max },
        })
    })
    .optional()
}

/// The invite they came in on, if it still works, so a forgotten link can't let them straight back.
fn revoke_their_invite(state: &State, db: &Connection, target: &str) -> rusqlite::Result<Option<String>> {
    let Some(code) = joined_with(db, target)?.filter(|c| !c.is_empty()) else { return Ok(None) };
    if !invite_of(db, &code)?.is_some_and(|i| !i.revoked) {
        return Ok(None);
    }
    db.execute("UPDATE invites SET revoked = 1 WHERE code = ?", [&code])?;
    let clients = state.clients.lock().unwrap();
    let mut verified: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| clients.get(&c.id).is_some_and(|c| c.permissions.is_some())).cloned().collect();
    verified.sort_by_key(|c| c.seq);
    for c in verified {
        c.emit("server:invite:revoked", json!({ "serverId": state.cfg.server_id, "code": code, "revoked": true }));
    }
    Ok(Some(code))
}

pub(crate) fn ban(state: &State, conn: &Conn, p: &Value) {
    let Some(target) = target_of(p).map(crate::js::trim) else { return fail(conn, "invalid_payload", "targetServerUserId required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("ban_members"))? else { return Ok(false) };
        let me = auth.server_user_id.as_str();
        if !outranks(&db, conn, &auth, &st, target, "ban") {
            return Ok(false);
        }
        let Some(gryt) = gryt_of(state, &db, target)? else {
            fail(conn, "not_found", "Could not resolve user for ban.");
            return Ok(false);
        };
        let reason = reason_of(p)?;
        let expires = expiry(p.get("expiresInMinutes"), MAX_BAN_MINUTES, crate::time::now_ms()).map(crate::time::iso);
        crate::moderation::ban(&db, &gryt, me, reason, expires.as_deref())?;
        crate::moderation::evict(state, &db, target, &gryt, "ban", reason)?;

        let purge = p.get("deleteContent") != Some(&Value::Bool(false));
        if purge {
            let deleted = crate::db::messages::purge_user_content(&db, target)?;
            let mut affected: Vec<&str> = Vec::new();
            for (c, _) in &deleted {
                if !affected.contains(&c.as_str()) {
                    affected.push(c);
                }
            }
            // Every socket gets the DM ids too, as in TS (GRYT-2300).
            let mut everyone: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
            everyone.sort_by_key(|c| c.seq);
            for s in everyone {
                s.emit("chat:purge_user", json!({ "sender_server_user_id": target, "affected_conversations": affected }));
            }
            eprintln!("Purged {} messages for {target}", deleted.len());
        }
        let mut revoked = None;
        if crate::js::truthy(p.get("revokeInvite")) {
            match revoke_their_invite(state, &db, target) {
                Ok(code) => revoked = code,
                Err(e) => eprintln!("Could not revoke the invite used by a banned user: {e}"),
            }
        }
        audit(&db, Some(me), "ban", Some(target), Some(json!({ "reason": reason, "deletedContent": purge, "revokedInvite": revoked })));
        conn.emit("server:ban:success", json!({ "targetServerUserId": target, "revokedInvite": revoked }));
        Ok(true)
    })();
    finish(state, conn, done, "server:ban", "ban_failed", "Failed to ban user.");
}

/// Takes either id: a ban speaks server user ids, and unban used to want a Gryt id.
pub(crate) fn unban(state: &State, conn: &Conn, p: &Value) {
    let id = |k: &str| p.get(k).and_then(Value::as_str).map(crate::js::trim).unwrap_or("");
    let (direct, via) = (id("grytUserId"), id("targetServerUserId"));
    if direct.is_empty() && via.is_empty() {
        return fail(conn, "invalid_payload", "grytUserId or targetServerUserId required.");
    }
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("ban_members"))? else { return Ok(false) };
        let gryt = match direct {
            "" => crate::db::members::user_by_server_id(&db, via)?.map(|u| u.gryt_user_id).unwrap_or_default(),
            d => d.to_string(),
        };
        if gryt.is_empty() {
            fail(conn, "not_found", "Could not resolve user to unban.");
            return Ok(false);
        }
        db.execute("DELETE FROM bans WHERE gryt_user_id = ?", [&gryt])?;
        audit(&db, Some(&auth.server_user_id), "unban", Some(&gryt), None);
        conn.emit("server:unban:success", json!({ "grytUserId": gryt }));
        Ok(false)
    })();
    finish(state, conn, done, "server:unban", "unban_failed", "Failed to unban user.");
}

/// `listBans`: lapsed rows go first. LEFT JOINed, because a banned member's row can be gone.
pub(crate) fn bans_list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("view_bans"))?.is_none() {
            return Ok(());
        }
        let now = crate::time::iso_now();
        db.execute("DELETE FROM bans WHERE expires_at IS NOT NULL AND expires_at <= ?", [&now])?;
        let bans: Vec<Value> = db
            .prepare(
                "SELECT b.gryt_user_id, b.banned_by_server_user_id, b.reason, b.created_at, b.expires_at, u.nickname, a.nickname FROM bans b
                 LEFT JOIN users u ON u.gryt_user_id = b.gryt_user_id LEFT JOIN users a ON a.server_user_id = b.banned_by_server_user_id
                 WHERE b.expires_at IS NULL OR b.expires_at > ? ORDER BY b.created_at DESC",
            )?
            .query_map([&now], |r| {
                Ok(json!({
                    "gryt_user_id": r.get::<_, String>(0)?, "banned_by_server_user_id": r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    "reason": r.get::<_, Option<String>>(2)?, "created_at": crate::time::reiso(&r.get::<_, String>(3)?),
                    "expires_at": r.get::<_, Option<String>>(4)?.filter(|e| !e.is_empty()).map(|e| crate::time::reiso(&e)),
                    "nickname": r.get::<_, Option<String>>(5)?, "banned_by_nickname": r.get::<_, Option<String>>(6)?,
                }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        conn.emit("server:bans", json!({ "serverId": state.cfg.server_id, "bans": bans }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:bans:list failed {e}");
        fail(conn, "bans_failed", "Failed to list bans.");
    }
}

/// The row is the truth and the socket flag its cache: without the write a reconnect cleared it.
/// An unmute still reports the end it was given, as in TS.
pub(crate) fn mute(state: &State, conn: &Conn, p: &Value) {
    let (Some(target), Some(muted)) = (target_of(p).map(crate::js::trim), p.get("muted").and_then(Value::as_bool)) else {
        return fail(conn, "invalid_payload", "targetServerUserId and muted required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("mute_members"))? else { return Ok(false) };
        if !outranks(&db, conn, &auth, &st, target, "server-mute") {
            return Ok(false);
        }
        let until = expiry(p.get("expiresInMinutes"), MAX_MUTE_MINUTES, crate::time::now_ms());
        db.execute(
            "UPDATE users SET is_server_muted = ?, server_mute_expires_at = ? WHERE server_user_id = ?",
            params![i64::from(muted), until.filter(|_| muted).map(crate::time::iso), target],
        )?;
        crate::moderation::announce_mute(state, target, muted, until, false);
        let action = if muted { "server_mute" } else { "server_unmute" };
        audit(&db, Some(&auth.server_user_id), action, Some(target), Some(json!({ "expiresAt": until.map(crate::time::iso) })));
        conn.emit("server:mute:success", json!({ "targetServerUserId": target, "muted": muted }));
        Ok(true)
    })();
    finish(state, conn, done, "server:mute", "mute_failed", "Failed to mute user.");
}

pub(crate) fn deafen(state: &State, conn: &Conn, p: &Value) {
    let (Some(target), Some(deafened)) = (target_of(p).map(crate::js::trim), p.get("deafened").and_then(Value::as_bool)) else {
        return fail(conn, "invalid_payload", "targetServerUserId and deafened required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("deafen_members"))? else { return Ok(false) };
        if !outranks(&db, conn, &auth, &st, target, "server-deafen") {
            return Ok(false);
        }
        db.execute("UPDATE users SET is_server_deafened = ? WHERE server_user_id = ?", params![i64::from(deafened), target])?;
        {
            let mut clients = state.clients.lock().unwrap();
            let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
            sockets.sort_by_key(|c| c.seq);
            for s in sockets {
                let Some(c) = clients.get_mut(&s.id).filter(|c| c.server_user_id.as_deref() == Some(target)) else { continue };
                c.is_server_deafened = deafened;
                s.emit("server:deafened", json!({ "deafened": deafened }));
                crate::moderation::push_audio(state, c);
            }
        }
        let action = if deafened { "server_deafen" } else { "server_undeafen" };
        audit(&db, Some(&auth.server_user_id), action, Some(target), None);
        conn.emit("server:deafen:success", json!({ "targetServerUserId": target, "deafened": deafened }));
        Ok(true)
    })();
    finish(state, conn, done, "server:deafen", "deafen_failed", "Failed to deafen user.");
}

/// Rank doesn't gate the log, so a row naming a channel this person can't see is dropped whole.
/// shortcut: `before` is read as ISO only, where `new Date` takes more shapes.
pub(crate) fn audit_list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("view_audit_log"))? else { return Ok(()) };
        let limit = p.get("limit").and_then(Value::as_f64).unwrap_or(50.0).floor().clamp(1.0, 200.0) as i64;
        let before = p.get("before").and_then(Value::as_str).and_then(crate::time::parse_iso).map(crate::time::iso);
        let mut sql = "SELECT created_at, event_id, actor_server_user_id, action, target, meta_json FROM audit_log".to_string();
        if before.is_some() {
            sql += " WHERE created_at < ?1";
        }
        sql += if before.is_some() { " ORDER BY created_at DESC LIMIT ?2" } else { " ORDER BY created_at DESC LIMIT ?1" };
        let mut stmt = db.prepare(&sql)?;
        let map = |r: &rusqlite::Row| -> rusqlite::Result<(String, String, Option<String>, Option<String>, Option<String>, Option<String>)> {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        };
        let rows: Vec<_> = match &before {
            Some(b) => stmt.query_map(params![b, limit], map)?.collect::<rusqlite::Result<_>>()?,
            None => stmt.query_map(params![limit], map)?.collect::<rusqlite::Result<_>>()?,
        };
        let mut items = Vec::new();
        for (created_at, event_id, actor, action, target, meta) in rows {
            if let Some(t) = target.as_deref().filter(|t| !t.is_empty())
                && !crate::permissions::may_view_channel(&db, t, &auth.server_user_id, Some(&auth.gryt_user_id))?
            {
                continue;
            }
            let meta = meta.filter(|m| !m.is_empty()).map(|m| serde_json::from_str(&m).unwrap_or(Value::String(m)));
            items.push(json!({
                "createdAt": crate::time::reiso(&created_at), "eventId": event_id, "actorServerUserId": actor,
                "action": action.unwrap_or_default(), "target": target, "meta": meta,
            }));
        }
        conn.emit("server:audit", json!({ "serverId": state.cfg.server_id, "items": items }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:audit:list failed {e}");
        fail(conn, "audit_failed", "Failed to load audit log.");
    }
}
