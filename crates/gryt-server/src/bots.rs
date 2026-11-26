//! The bot registry: `db/sqlite/bots.ts`, the `server:bots:` handlers in `admin.ts`, and
//! `admitBot` from `join.ts`.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::http::State;
use crate::moderation::audit;
use crate::permissions::{Permission, Standing, normalize, parse_permissions};
use crate::reports::auth_with;
use crate::socket::Conn;

struct Bot {
    registration_id: String,
    bot_id: Option<String>,
    claim_token: Option<String>,
    nickname: String,
    description: Option<String>,
    requested: Vec<Permission>,
    granted: Vec<Permission>,
    more: Vec<Permission>,
    declined: Vec<Permission>,
    rank: f64,
    status: &'static str,
    created_at: String,
    decided_at: Option<String>,
}

fn row(r: &Row) -> rusqlite::Result<Bot> {
    let perms = |k: &str| r.get::<_, Option<String>>(k).map(|v| parse_permissions(v.as_deref()));
    let status = r.get::<_, Option<String>>("status")?.unwrap_or_default().to_lowercase();
    Ok(Bot {
        registration_id: r.get("registration_id")?,
        bot_id: r.get("bot_id")?,
        claim_token: r.get("claim_token")?,
        nickname: r.get::<_, Option<String>>("nickname")?.unwrap_or("Bot".into()),
        description: r.get("description")?,
        requested: perms("requested_permissions")?,
        granted: perms("granted_permissions")?,
        more: perms("more_permissions")?,
        declined: perms("declined_permissions")?,
        rank: r.get::<_, Option<f64>>("rank")?.unwrap_or(0.0),
        status: match status.as_str() {
            "approved" => "approved",
            "denied" => "denied",
            _ => "pending",
        },
        created_at: r.get("created_at")?,
        decided_at: r.get::<_, Option<String>>("decided_at")?.filter(|d| !d.is_empty()),
    })
}

fn by(db: &Connection, col: &str, id: &str) -> rusqlite::Result<Option<Bot>> {
    db.query_row(&format!("SELECT * FROM bots WHERE {col} = ?"), [id], row).optional()
}

/// `JSON.stringify` of a number: 3 and not 3.0.
fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 { json!(n as i64) } else { json!(n) }
}

/// `normalizePermissions` of a union, in catalogue order.
fn perms_json(list: impl IntoIterator<Item = Permission>) -> String {
    let all: Vec<Value> = list.into_iter().map(Value::from).collect();
    Value::from(normalize(&Value::Array(all))).to_string()
}

/// `botsView`. The claim token is left out: it's shown once, in the reply to a register.
fn view(db: &Connection) -> rusqlite::Result<Value> {
    let policy: Option<String> = db.query_row("SELECT bot_join_policy FROM server_config WHERE id = 'config'", [], |r| r.get(0)).optional()?.flatten();
    let bots: Vec<Bot> = db.prepare("SELECT * FROM bots ORDER BY created_at DESC")?.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
    let bots: Vec<Value> = bots
        .iter()
        .map(|b| {
            json!({
                "registrationId": b.registration_id, "botId": b.bot_id, "nickname": b.nickname, "description": b.description,
                "requested": b.requested, "granted": b.granted, "more": b.more, "rank": number(b.rank), "status": b.status,
                "awaitingClaim": b.bot_id.is_none(), "createdAt": crate::time::reiso(&b.created_at), "decidedAt": b.decided_at.as_deref().map(crate::time::reiso),
            })
        })
        .collect();
    let policy = if policy.as_deref().map(str::to_lowercase).as_deref() == Some("request") { "request" } else { "disabled" };
    Ok(json!({ "policy": policy, "bots": bots }))
}

/// `admitBot`: an approved bot gets in on what it already holds, and anything new it declares
/// waits for an admin. Ok(nickname) or the refusal, and whether the UI needs a broadcast.
pub(crate) fn admit(db: &Connection, bot_id: &str, decl: Option<&crate::auth::identity::BotDeclaration>, declared_name: &str) -> rusqlite::Result<(Result<String, Value>, bool)> {
    let pending = || json!({ "error": "bot_not_approved", "message": "This bot is waiting to be approved by a server admin.", "canReapply": true });
    let declared = normalize(&json!(decl.map(|d| d.permissions.clone()).unwrap_or_default()));
    if let Some(b) = by(db, "bot_id", bot_id)? {
        if b.status != "approved" {
            return Ok((Err(pending()), false));
        }
        let known: std::collections::HashSet<Permission> = b.requested.iter().chain(&b.declined).chain(&b.more).copied().collect();
        let fresh: Vec<Permission> = declared.into_iter().filter(|p| !known.contains(p)).collect();
        if fresh.is_empty() {
            return Ok((Ok(b.nickname), false));
        }
        db.execute("UPDATE bots SET more_permissions = ?, updated_at = ? WHERE bot_id = ?", params![perms_json(b.more.iter().copied().chain(fresh)), crate::time::iso_now(), bot_id])?;
        let asked = by(db, "bot_id", bot_id)?.map(|x| x.more).unwrap_or_default();
        audit(db, None, "bot_asked_more", Some(bot_id), Some(json!({ "nickname": b.nickname, "asked": asked })));
        return Ok((Ok(b.nickname), true));
    }
    if let Some(token) = decl.and_then(|d| d.claim_token.as_deref()).map(crate::js::trim).filter(|t| !t.is_empty()) {
        let claimed = db.execute("UPDATE bots SET bot_id = ?, claim_token = NULL, updated_at = ? WHERE claim_token = ? AND bot_id IS NULL", params![bot_id, crate::time::iso_now(), token])?;
        return Ok(match by(db, "bot_id", bot_id)?.filter(|_| claimed > 0) {
            Some(b) => (Ok(b.nickname), false),
            None => (Err(json!({ "error": "bot_token_invalid", "message": "That bot token is not valid, or has already been used by another bot.", "canReapply": false })), false),
        });
    }
    let policy: Option<String> = db.query_row("SELECT bot_join_policy FROM server_config WHERE id = 'config'", [], |r| r.get(0)).optional()?.flatten();
    if policy.map(|p| p.to_lowercase()).as_deref() != Some("request") {
        return Ok((Err(json!({ "error": "bot_join_disabled", "message": "This server does not accept bots that have not been set up by an admin.", "canReapply": false })), false));
    }
    let name = Some(crate::js::slice(crate::js::trim(declared_name), 32).to_string()).filter(|n| !n.is_empty()).unwrap_or("Bot".into());
    let description = decl.and_then(|d| d.description.as_deref()).map(|d| crate::js::slice(crate::js::trim(d), 200).to_string()).filter(|d| !d.is_empty());
    let now = crate::time::iso_now();
    db.execute(
        "INSERT INTO bots (registration_id, bot_id, claim_token, nickname, description, requested_permissions, granted_permissions, rank, status, created_at, updated_at) VALUES (?, ?, NULL, ?, ?, ?, '[]', 0, 'pending', ?, ?)",
        params![crate::db::members::random_uuid(), bot_id, name, description, perms_json(declared), now, now],
    )?;
    let Some(b) = by(db, "bot_id", bot_id)? else { return Err(rusqlite::Error::QueryReturnedNoRows) };
    audit(db, None, "bot_knocked", Some(bot_id), Some(json!({ "nickname": b.nickname, "requested": b.requested })));
    Ok((Err(pending()), true))
}

fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

/// A moderator can't route around their own ceiling by granting a greedier bot.
fn within(conn: &Conn, st: &Standing, wanted: &[Permission]) -> bool {
    let over: Vec<&str> = wanted.iter().copied().filter(|p| !st.has(p)).collect();
    if !over.is_empty() {
        fail(conn, "forbidden", &format!("Cannot grant permissions you do not have: {}", over.join(", ")));
    }
    over.is_empty()
}

/// `Number.isFinite(rank) ? rank : 0`, refused at or above the moderator's own rank.
fn rank_of(conn: &Conn, st: &Standing, p: &Value) -> Option<f64> {
    let rank = p.get("rank").and_then(Value::as_f64).unwrap_or(0.0);
    if rank >= st.rank as f64 {
        fail(conn, "forbidden", "Cannot give a bot your own rank or above.");
        return None;
    }
    Some(rank)
}

fn wanted(p: &Value) -> Vec<Permission> {
    p.get("permissions").map(normalize).unwrap_or_default()
}

/// Runs a handler body; an error answers with `message`. A body returning the list wants the UI
/// broadcast, with the list going out between the info and the details, as in TS.
fn run(state: &State, conn: &Conn, event: &str, message: &str, body: impl FnOnce(&Connection) -> rusqlite::Result<Option<Value>>) {
    let Some(db) = &state.db else { return };
    let done = body(&db.lock().unwrap());
    match done {
        Ok(Some(list)) => crate::details::broadcast_ui_update_then(state, || conn.emit("server:bots", list)),
        Ok(None) => {}
        Err(e) => {
            eprintln!("{event} failed {e}");
            fail(conn, "bots_failed", message);
        }
    }
}

pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "server:bots:list", "Failed to load bots.", |db| {
        if auth_with(state, db, conn, p, Some("manage_bots"))?.is_some() {
            conn.emit("server:bots", view(db)?);
        }
        Ok(None)
    });
}

/// `decideBot`: what's granted is intersected with what the bot asked for, so approving is never a blank cheque.
fn decide_bot(db: &Connection, bot_id: &str, approved: bool, by_sid: &str, grant: &[Permission], rank: f64) -> rusqlite::Result<Option<Bot>> {
    let Some(b) = by(db, "bot_id", bot_id)? else { return Ok(None) };
    let now = crate::time::iso_now();
    // An approved bot's later ask: a no keeps what it had, and only the new ones become declined.
    if b.status == "approved" && !b.more.is_empty() {
        let granted: Vec<Permission> = if approved { grant.iter().copied().filter(|x| b.requested.contains(x) || b.more.contains(x)).collect() } else { b.granted.clone() };
        let given = |x: &&str| granted.contains(x);
        db.execute(
            "UPDATE bots SET requested_permissions = ?, granted_permissions = ?, more_permissions = '[]', declined_permissions = ?, decided_at = ?, decided_by_server_user_id = ?, updated_at = ? WHERE bot_id = ?",
            params![
                perms_json(b.requested.iter().copied().chain(b.more.iter().copied().filter(given))),
                perms_json(granted.iter().copied()),
                perms_json(b.declined.iter().copied().chain(b.more.iter().copied().filter(|x| !given(x)))),
                now, by_sid, now, bot_id
            ],
        )?;
        return by(db, "bot_id", bot_id);
    }
    let granted: Vec<Permission> = if approved { grant.iter().copied().filter(|x| b.requested.contains(x)).collect() } else { Vec::new() };
    db.execute(
        "UPDATE bots SET status = ?, granted_permissions = ?, rank = ?, decided_at = ?, decided_by_server_user_id = ?, updated_at = ? WHERE bot_id = ?",
        params![if approved { "approved" } else { "denied" }, perms_json(granted), if approved { rank.floor().max(0.0) as i64 } else { 0 }, now, by_sid, now, bot_id],
    )?;
    by(db, "bot_id", bot_id)
}

pub(crate) fn decide(state: &State, conn: &Conn, p: &Value) {
    let decision = p.get("decision").and_then(Value::as_str).filter(|d| ["approved", "denied"].contains(d));
    let (Some(bot_id), Some(decision)) = (p.get("botId").and_then(Value::as_str), decision) else {
        return fail(conn, "invalid_payload", "botId and decision are required.");
    };
    run(state, conn, "server:bots:decide", "Failed to answer the bot.", |db| {
        let Some((auth, st)) = auth_with(state, db, conn, p, Some("manage_bots"))? else { return Ok(None) };
        let grant = wanted(p);
        if !within(conn, &st, &grant) {
            return Ok(None);
        }
        let Some(rank) = rank_of(conn, &st, p) else { return Ok(None) };
        let Some(b) = decide_bot(db, crate::js::trim(bot_id), decision == "approved", &auth.server_user_id, &grant, rank)? else {
            fail(conn, "bot_missing", "No such bot.");
            return Ok(None);
        };
        let action = if decision == "approved" { "bot_approve" } else { "bot_deny" };
        audit(db, Some(&auth.server_user_id), action, b.bot_id.as_deref(), Some(json!({ "nickname": b.nickname, "granted": b.granted, "rank": number(b.rank) })));
        let verified: Vec<Conn> = {
            let clients = state.clients.lock().unwrap();
            let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| clients.get(&c.id).is_some_and(|c| c.permissions.is_some())).cloned().collect();
            s.sort_by_key(|c| c.seq);
            s
        };
        for c in verified {
            c.emit("server:bot:updated", json!({ "serverId": state.cfg.server_id, "botId": b.bot_id }));
        }
        Ok(Some(view(db)?))
    });
}

/// The unattended path: approved from the start, with a one-time claim token.
pub(crate) fn register(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "server:bots:register", "Failed to create the bot.", |db| {
        let Some((auth, st)) = auth_with(state, db, conn, p, Some("manage_bots"))? else { return Ok(None) };
        let grant = wanted(p);
        if !within(conn, &st, &grant) {
            return Ok(None);
        }
        let Some(rank) = rank_of(conn, &st, p) else { return Ok(None) };
        let name = p.get("nickname").filter(|v| !v.is_null()).map(crate::js::string).unwrap_or_default();
        let name = Some(crate::js::slice(crate::js::trim(&name), 32).to_string()).filter(|n| !n.is_empty()).unwrap_or("Bot".into());
        let description = p.get("description").and_then(Value::as_str).map(|d| crate::js::slice(crate::js::trim(d), 200).to_string()).filter(|d| !d.is_empty());
        let id = crate::db::members::random_uuid();
        let mut b = [0u8; 24];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
        let token = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b);
        let now = crate::time::iso_now();
        let perms = perms_json(grant.iter().copied());
        db.execute(
            "INSERT INTO bots (registration_id, bot_id, claim_token, nickname, description, requested_permissions, granted_permissions, rank, status, created_at, updated_at, decided_at, decided_by_server_user_id) VALUES (?, NULL, ?, ?, ?, ?, ?, ?, 'approved', ?, ?, ?, ?)",
            params![id, token, name, description, perms, perms, rank.floor().max(0.0) as i64, now, now, now, auth.server_user_id],
        )?;
        let Some(made) = by(db, "registration_id", &id)? else { return Err(rusqlite::Error::QueryReturnedNoRows) };
        audit(db, Some(&auth.server_user_id), "bot_register", Some(&id), Some(json!({ "nickname": made.nickname, "granted": made.granted, "rank": number(made.rank) })));
        conn.emit("server:bot:registered", json!({ "serverId": state.cfg.server_id, "registrationId": id, "nickname": made.nickname, "claimToken": made.claim_token }));
        conn.emit("server:bots", view(db)?);
        Ok(None)
    });
}

/// Still bounded by what it first asked for. The new rank isn't checked against the
/// moderator's own, as in TS (GRYT-2308).
pub(crate) fn update(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "server:bots:update", "Failed to update the bot.", |db| {
        let Some((auth, st)) = auth_with(state, db, conn, p, Some("manage_bots"))? else { return Ok(None) };
        let Some(reg) = p.get("registrationId").and_then(Value::as_str).map(crate::js::trim) else {
            fail(conn, "invalid_payload", "registrationId is required.");
            return Ok(None);
        };
        let grant = wanted(p);
        if !within(conn, &st, &grant) {
            return Ok(None);
        }
        let Some(b) = by(db, "registration_id", reg)? else {
            fail(conn, "bot_missing", "No such bot.");
            return Ok(None);
        };
        let granted: Vec<Permission> = grant.into_iter().filter(|x| b.requested.contains(x)).collect();
        // `Math.max(0, Math.floor(rank))`; TS's SQLite refuses to bind the NaN a non-number gives.
        let rank = match p.get("rank") {
            None => b.rank,
            Some(v) => crate::polls::js_number(v).floor(),
        };
        // `f64::max` drops a NaN where `Math.max` keeps it.
        if rank.is_nan() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let rank = rank.max(0.0);
        db.execute(
            "UPDATE bots SET granted_permissions = ?, rank = ?, updated_at = ? WHERE registration_id = ?",
            params![perms_json(granted), rank as i64, crate::time::iso_now(), reg],
        )?;
        let Some(b) = by(db, "registration_id", reg)? else { return Err(rusqlite::Error::QueryReturnedNoRows) };
        audit(db, Some(&auth.server_user_id), "bot_update", Some(&b.registration_id), Some(json!({ "granted": b.granted, "rank": number(b.rank) })));
        Ok(Some(view(db)?))
    });
}

/// Both halves: the permission goes with the row, and a bot that's a member is kicked.
pub(crate) fn revoke(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "server:bots:revoke", "Failed to revoke the bot.", |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, Some("manage_bots"))? else { return Ok(None) };
        let Some(reg) = p.get("registrationId").and_then(Value::as_str).map(crate::js::trim) else {
            fail(conn, "invalid_payload", "registrationId is required.");
            return Ok(None);
        };
        let existing = by(db, "registration_id", reg)?;
        if db.execute("DELETE FROM bots WHERE registration_id = ?", [reg])? == 0 {
            fail(conn, "bot_missing", "No such bot.");
            return Ok(None);
        }
        let target = existing.as_ref().and_then(|b| b.bot_id.as_deref()).unwrap_or(reg);
        audit(db, Some(&auth.server_user_id), "bot_revoke", Some(target), Some(json!({ "nickname": existing.as_ref().map(|b| &b.nickname) })));
        if let Some(bot) = existing.as_ref().and_then(|b| b.bot_id.as_deref())
            && let Some(member) = crate::db::members::user_by_gryt_id(db, bot)?
            && let Err(e) = crate::moderation::evict(state, db, &member.server_user_id, bot, "kick", Some("Bot registration withdrawn"))
        {
            eprintln!("evicting revoked bot failed {e}");
        }
        Ok(Some(view(db)?))
    });
}

pub(crate) fn policy(state: &State, conn: &Conn, p: &Value) {
    run(state, conn, "server:bots:policy:set", "Failed to change the setting.", |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, Some("manage_bots"))? else { return Ok(None) };
        let policy = if p.get("policy").and_then(Value::as_str) == Some("request") { "request" } else { "disabled" };
        db.execute("UPDATE server_config SET updated_at = ?, bot_join_policy = ? WHERE id = 'config'", params![crate::time::iso_now(), policy])?;
        audit(db, Some(&auth.server_user_id), "bot_policy_set", None, Some(json!({ "policy": policy })));
        conn.emit("server:bots", view(db)?);
        Ok(None)
    });
}
