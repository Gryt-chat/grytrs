//! `server:info` and restoring a session from a saved access token, from
//! `server/src/socket/index.ts` and `socket/utils/server.ts`.

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::auth::tokens::{self, TokenPayload};
use crate::db::members;
use crate::http::{Client, State};
use crate::socket::Conn;
use crate::time::now_ms;

/// Sent on connect, so it goes to people who haven't joined. The version doesn't.
pub fn send_info(state: &State, conn: &Conn) {
    let (members, is_member) = {
        let clients = state.clients.lock().unwrap();
        let count = clients.values().filter(|c| c.server_user_id.is_some()).count();
        (count, clients.get(&conn.id).is_some_and(|c| c.gryt_user_id.is_some()))
    };
    let row = state.db.as_ref().and_then(|db| members::server_config(&db.lock().unwrap()).ok().flatten());
    let cfg = &state.cfg;
    let pick = |v: Option<&String>, env: &Option<String>, d: &str| v.filter(|v| !v.is_empty()).or(env.as_ref()).map_or(d.to_string(), Clone::clone);
    let mut info = json!({
        "name": pick(row.as_ref().and_then(|r| r.display_name.as_ref()), &cfg.server_name, "Unknown Server"),
        "description": pick(row.as_ref().and_then(|r| r.description.as_ref()), &cfg.description, "A Gryt server"),
        "members": members.to_string(),
    });
    if is_member {
        info["version"] = cfg.server_version.clone().into();
    }
    info["identityTiers"] = json!(cfg.identity_tiers);
    info["joinPolicy"] = row.as_ref().map_or("invite", |r| r.join_policy).into();
    info["encryptedDirectMessages"] = true.into();
    info["mls"] = json!({ "version": 1, "ciphersuites": [1], "retentionDays": cfg.mls_retention_days, "reports": true });
    conn.emit("server:info", info);
}

/// A saved token, from `session:restore` or an older client's handshake `auth`.
/// A token that doesn't verify for this host is ignored, as in TS.
pub fn restore(state: &State, conn: &Conn, token: &str) {
    let now = now_ms();
    let Some(p) = tokens::verify_access_token(token, &state.cfg.jwt_secret, now / 1000, false) else { return };
    if Some(p.server_host.as_str()) != conn.host.as_deref() {
        return;
    }
    let result = state.db.as_ref().ok_or(rusqlite::Error::InvalidQuery).and_then(|db| restore_with(state, conn, &db.lock().unwrap(), token, p, now));
    match result {
        Ok(true) => {
            crate::members::announce(state);
            crate::details::send_details(state, conn);
            send_info(state, conn);
        }
        Ok(false) => {}
        Err(e) => {
            eprintln!("Error restoring session for {}: {e}", conn.id);
            conn.emit("token:invalid", "Database error. Please rejoin.".into());
        }
    }
}

fn restore_with(state: &State, conn: &Conn, db: &Connection, token: &str, p: TokenPayload, now: i64) -> rusqlite::Result<bool> {
    let version = members::server_config(db)?.map_or(0, |c| c.token_version);
    if p.token_version != version {
        conn.emit("token:revoked", json!({ "reason": "token_version_mismatch", "message": "Session stale. Please rejoin." }));
        return Ok(false);
    }
    let user = match members::check_session(db, &p.gryt_user_id, &p.server_user_id, now)? {
        Ok(u) => u,
        // Only a ban says `server:kicked`, which drops the server from the sidebar.
        Err(("banned", message)) => {
            conn.emit("server:kicked", json!({ "action": "ban", "reason": message }));
            conn.disconnect();
            return Ok(false);
        }
        Err((code, message)) => {
            conn.emit("token:revoked", json!({ "reason": code, "message": message }));
            return Ok(false);
        }
    };
    if p.user_token_version.unwrap_or(0) != user.token_version {
        conn.emit("token:revoked", json!({ "reason": "user_token_version_mismatch", "message": "Your session was ended. Please sign in again." }));
        return Ok(false);
    }
    let (muted, deafened) = user.moderation(crate::time::now_ms());
    state.clients.lock().unwrap().insert(
        conn.id.clone(),
        Client {
            gryt_user_id: Some(p.gryt_user_id.clone()),
            server_user_id: Some(p.server_user_id.clone()),
            nickname: Some(p.nickname.clone()),
            access_token: Some(token.into()),
            is_server_muted: muted,
            is_server_deafened: deafened,
            seq: conn.seq,
            permissions: Some(crate::permissions::effective_standing(db, &p.server_user_id, Some(&p.gryt_user_id)).permissions),
            color: crate::members::random_color(),
            ..Client::default()
        },
    );
    let keyed = TokenPayload { token_version: version, user_token_version: Some(user.token_version), ..p };
    conn.emit("file:key", tokens::file_url_key(&keyed, &state.cfg.jwt_secret, now));
    Ok(true)
}

/// The access token from an `auth` or `session:restore` payload, if it's a string.
pub fn token_of(v: Option<&Value>) -> Option<&str> {
    v?.get("accessToken")?.as_str().filter(|t| !t.is_empty())
}

/// `session:revoke_others`: sign out of this server everywhere but here. The bump invalidates
/// this socket's token too, so a new one goes out before the others are dropped.
/// shortcut: a dropped socket isn't taken out of voice until voice signalling is ported.
pub(crate) fn revoke_others(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let now = now_ms();
        let Some(auth) = crate::send::require_auth(&db, state, conn, p, now)? else { return Ok(()) };
        let gryt = auth.gryt_user_id.clone();
        db.execute("UPDATE users SET token_version = token_version + 1 WHERE gryt_user_id = ?", [&gryt])?;
        db.execute("UPDATE refresh_tokens SET revoked = 1 WHERE gryt_user_id = ? AND revoked = 0", [&gryt])?;
        let Some(user) = members::user_by_server_id(&db, &auth.server_user_id)? else {
            conn.emit("server:error", json!({ "error": "membership_required", "message": "Could not find your membership on this server." }));
            return Ok(());
        };
        let token_version = members::server_config(&db)?.map_or(0, |c| c.token_version);
        let renewed = TokenPayload {
            gryt_user_id: gryt.clone(),
            server_user_id: auth.server_user_id.clone(),
            nickname: user.nickname.clone(),
            server_host: conn.host.clone().filter(|h| !h.is_empty()).unwrap_or("unknown".into()),
            token_version,
            user_token_version: Some(user.token_version),
        };
        let secret = &state.cfg.jwt_secret;
        let access = tokens::access_token(&renewed, secret, now / 1000);
        let refresh = members::create_refresh_token(&db, &gryt, &auth.server_user_id, state.cfg.refresh_token_ttl_days, now)?;
        drop(db);
        if let Some(c) = state.clients.lock().unwrap().get_mut(&conn.id) {
            c.access_token = Some(access.clone());
        }
        conn.emit("token:refreshed", json!({
            "accessToken": access, "fileToken": tokens::file_token(&renewed, secret, now / 1000),
            "fileKey": tokens::file_url_key(&renewed, secret, now), "refreshToken": refresh,
        }));
        let others: Vec<Conn> = {
            let clients = state.clients.lock().unwrap();
            let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| c.id != conn.id && clients.get(&c.id).and_then(|c| c.gryt_user_id.as_deref()) == Some(gryt.as_str())).cloned().collect();
            s.sort_by_key(|c| c.seq);
            s
        };
        for c in &others {
            c.emit("token:revoked", json!({ "reason": "signed_out_elsewhere", "message": "You signed out of this device from somewhere else." }));
            c.disconnect();
        }
        conn.emit("session:revoked_others", json!({ "sessions": others.len() }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("session:revoke_others failed {e}");
        conn.emit("server:error", json!({ "error": "revoke_failed", "message": "Could not sign out your other devices." }));
    }
}
