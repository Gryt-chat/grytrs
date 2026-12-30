use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::db::roles::RoleDefinition;
use crate::http::State;
use crate::moderation::audit;
use crate::reports::auth_with;
use crate::socket::Conn;

const ESCALATION: [&str; 4] = ["manage_roles", "manage_server", "replace_identity", "manage_bots"];

pub(crate) struct Invite {
    pub code: String,
    pub created_by: Option<String>,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub max_uses: i64,
    pub uses_remaining: i64,
    pub uses_consumed: i64,
    pub revoked: bool,
    pub note: Option<String>,
    pub granted_role_id: Option<String>,
    pub granted_role_rank: Option<i64>,
}

fn row_to_invite(r: &Row) -> rusqlite::Result<Invite> {
    let max = r.get::<_, Option<i64>>("max_uses")?.unwrap_or(1);
    let remaining = r.get::<_, Option<i64>>("uses_remaining")?.unwrap_or(0);
    let infinite = max < 0 || remaining < 0;
    Ok(Invite {
        code: r.get("code")?,
        created_by: r.get("created_by_server_user_id")?,
        created_at: r.get("created_at")?,
        expires_at: r.get::<_, Option<String>>("expires_at")?.filter(|e| !e.is_empty()),
        max_uses: if infinite { -1 } else { max },
        uses_remaining: if infinite { -1 } else { remaining },
        uses_consumed: r.get::<_, Option<i64>>("uses_consumed")?.unwrap_or(0),
        revoked: r.get::<_, Option<i64>>("revoked")? == Some(1),
        note: r.get("note")?,
        granted_role_id: r.get("granted_role_id")?,
        granted_role_rank: r.get("granted_role_rank")?,
    })
}

pub(crate) fn invite(db: &Connection, code: &str) -> rusqlite::Result<Option<Invite>> {
    db.query_row("SELECT * FROM invites WHERE code = ?", [code], row_to_invite).optional()
}

fn all(db: &Connection) -> rusqlite::Result<Vec<Invite>> {
    db.prepare("SELECT * FROM invites")?.query_map([], row_to_invite)?.collect()
}

pub(crate) fn consume(db: &Connection, code: &str, now: i64) -> rusqlite::Result<Result<(), &'static str>> {
    let norm = crate::js::trim(code).to_lowercase();
    if norm.is_empty() {
        return Ok(Err("not_found"));
    }
    let Some(i) = invite(db, &norm)? else { return Ok(Err("not_found")) };
    if let Err(reason) = usable(&i, now) {
        return Ok(Err(reason));
    }
    let infinite = i.max_uses < 0 || i.uses_remaining < 0;
    if infinite {
        db.execute("UPDATE invites SET uses_consumed = uses_consumed + 1 WHERE code = ? AND revoked = 0", [&norm])?;
        return Ok(Ok(()));
    }
    let next = i.uses_remaining - 1;
    let changed = db.execute(
        "UPDATE invites SET uses_remaining = ?, uses_consumed = uses_consumed + 1, revoked = ? WHERE code = ? AND uses_remaining = ? AND revoked = 0",
        params![next, i64::from(next <= 0), norm, i.uses_remaining],
    )?;
    Ok(if changed > 0 { Ok(()) } else { Err("used_up") })
}

fn usable(i: &Invite, now: i64) -> Result<(), &'static str> {
    if i.revoked {
        return Err("revoked");
    }
    if i.expires_at.as_deref().and_then(crate::time::parse_iso).is_some_and(|e| e <= now) {
        return Err("expired");
    }
    if i.max_uses >= 0 && i.uses_remaining == 0 {
        return Err("used_up");
    }
    Ok(())
}

pub(crate) fn preview_body(db: &Connection, server_name: &str, code: &str, now: i64) -> rusqlite::Result<(hyper::StatusCode, Value)> {
    use hyper::StatusCode;
    let norm = crate::js::trim(code).to_lowercase();
    let found = if norm.is_empty() { None } else { invite(db, &norm)? };
    let Some(i) = found else { return Ok((StatusCode::NOT_FOUND, json!({ "error": "not_found" }))) };
    if let Err(reason) = usable(&i, now) {
        return Ok((StatusCode::GONE, json!({ "error": reason })));
    }
    let inviter = match i.created_by.as_deref() {
        Some(by) => crate::db::members::user_by_server_id(db, by)?.filter(|u| u.is_active).map(|u| u.nickname),
        None => None,
    };
    Ok((StatusCode::OK, json!({
        "code": i.code, "serverName": server_name, "inviter": inviter,
        "expiresAt": i.expires_at.as_deref().map(crate::time::reiso),
        "usesRemaining": (i.uses_remaining >= 0 && i.max_uses >= 0).then_some(i.uses_remaining),
    })))
}

// Shares the join's lockout per address, so codes can't be guessed here instead.
pub(crate) fn preview(state: &State, code: &str, ip: &str) -> crate::http::Res {
    let (key, now) = (format!("preview:{ip}"), crate::time::now_ms());
    if state.invite_cooldowns.lock().unwrap().locked(&key, ip, now).is_some() {
        return crate::http::json(hyper::StatusCode::TOO_MANY_REQUESTS, &json!({ "error": "rate_limited" }));
    }
    let Some(db) = &state.db else { return crate::http::json(hyper::StatusCode::NOT_FOUND, &json!({ "error": "not_found" })) };
    let db = db.lock().unwrap();
    let name = crate::http::server_name(&state.cfg, crate::db::members::server_config(&db).ok().flatten().as_ref());
    match preview_body(&db, &name, code, now) {
        Ok((status, body)) => {
            if status == hyper::StatusCode::NOT_FOUND {
                state.invite_cooldowns.lock().unwrap().failed(&key, ip, now);
            }
            crate::http::json(status, &body)
        }
        Err(e) => {
            eprintln!("invite preview failed {e}");
            crate::http::json(hyper::StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "invite_preview_failed" }))
        }
    }
}

pub(crate) fn refusal_text(reason: &str) -> &'static str {
    match reason {
        "unknown_role" => "no such role",
        "owner_role" => "the owner role is never granted by invite",
        "admin_role" => "admin is granted by hand, never by invite",
        "escalation_permission" => "the role carries a permission that can grant permissions",
        "not_grantable" => "the role is not marked as grantable by invite",
        "rank_not_below_actor" => "the role is at or above your own",
        _ => "the role has been raised since the invite was made",
    }
}

fn always_true(role: Option<&RoleDefinition>) -> Result<&RoleDefinition, &'static str> {
    let Some(role) = role else { return Err("unknown_role") };
    if role.role_id == "owner" {
        return Err("owner_role");
    }
    if role.role_id == "admin" {
        return Err("admin_role");
    }
    if role.permissions.iter().any(|p| ESCALATION.contains(p)) {
        return Err("escalation_permission");
    }
    if !role.grantable_by_invite {
        return Err("not_grantable");
    }
    Ok(role)
}

pub(crate) fn may_bind(role: Option<&RoleDefinition>, actor_rank: i64) -> Result<(), &'static str> {
    always_true(role).and_then(|r| if r.rank >= actor_rank { Err("rank_not_below_actor") } else { Ok(()) })
}

pub(crate) fn apply_role(db: &Connection, code: &str, server_user_id: &str, now: i64) -> rusqlite::Result<()> {
    let Some(i) = invite(db, code)? else { return Ok(()) };
    let Some(role_id) = i.granted_role_id.filter(|r| !r.is_empty()) else { return Ok(()) };
    let def = crate::db::roles::role_definition(db, &role_id)?;
    let verdict = always_true(def.as_ref()).and_then(|r| if i.granted_role_rank.is_none_or(|at| r.rank > at) { Err("rank_raised_since") } else { Ok(r) });
    match verdict {
        Err(reason) => audit(db, None, "invite_role_refused", Some(server_user_id), Some(json!({ "code": code, "role": role_id, "reason": reason, "detail": refusal_text(reason) }))),
        Ok(r) => {
            crate::db::members::add_member_role(db, server_user_id, &r.role_id, now)?;
            audit(db, None, "invite_role_granted", Some(server_user_id), Some(json!({ "code": code, "role": r.role_id })));
        }
    }
    Ok(())
}

#[track_caller]
fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

fn view(i: &Invite) -> Value {
    json!({
        "code": i.code, "createdAt": crate::time::reiso(&i.created_at), "expiresAt": i.expires_at.as_deref().map(crate::time::reiso),
        "maxUses": i.max_uses, "usesRemaining": i.uses_remaining, "usesConsumed": i.uses_consumed, "revoked": i.revoked, "note": i.note,
    })
}

pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_invites"))?.is_none() {
            return Ok(());
        }
        let mut invites = all(&db)?;
        invites.sort_by_key(|i| std::cmp::Reverse(crate::time::parse_iso(&i.created_at).unwrap_or(0)));
        conn.emit("server:invites", json!({ "serverId": state.cfg.server_id, "invites": invites.iter().map(view).collect::<Vec<_>>() }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:invites:list failed {e}");
        fail(conn, "invites_failed", "Failed to list invites.");
    }
}

pub(crate) fn members_invites(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_invites"))?.is_none() {
            return Ok(());
        }
        let invites = all(&db)?;
        let users: Vec<(String, String)> = db
            .prepare("SELECT server_user_id, joined_with_invite_code FROM users WHERE is_active = 1 AND joined_with_invite_code IS NOT NULL AND joined_with_invite_code != ''")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let members: Vec<Value> = users
            .into_iter()
            .map(|(sid, code)| {
                let i = invites.iter().find(|i| i.code == code);
                json!({
                    "serverUserId": sid, "code": code, "note": i.and_then(|i| i.note.clone()), "revoked": i.map(|i| i.revoked),
                    "usesConsumed": i.map(|i| i.uses_consumed), "maxUses": i.map(|i| i.max_uses),
                })
            })
            .collect();
        conn.emit("server:members:invites", json!({ "serverId": state.cfg.server_id, "members": members }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:members:invites failed {e}");
        fail(conn, "member_invites_failed", "Failed to look up how members joined.");
    }
}

fn insert(db: &Connection, by: &str, infinite: bool, max_uses: Option<f64>, expires_at: Option<&str>, note: Option<&str>, custom: Option<&str>, role: Option<(&str, i64)>, now: &str) -> rusqlite::Result<Option<Invite>> {
    let max = if infinite { -1 } else { max_uses.unwrap_or(1.0).floor().clamp(1.0, 1000.0) as i64 };
    let note = note.map(|n| crate::js::slice(n, 200).to_string());
    let write = |code: &str| {
        db.execute(
            "INSERT INTO invites (code, created_by_server_user_id, expires_at, max_uses, uses_remaining, uses_consumed, revoked, note, created_at, granted_role_id, granted_role_rank) VALUES (?, ?, ?, ?, ?, 0, 0, ?, ?, ?, ?)",
            params![code, by, expires_at, max, max, note, now, role.map(|r| r.0), role.map(|r| r.1)],
        )
    };
    let made = |code: String| Invite {
        code, created_by: Some(by.into()), created_at: now.into(), expires_at: expires_at.map(String::from), max_uses: max, uses_remaining: max, uses_consumed: 0, revoked: false,
        note: note.clone(), granted_role_id: role.map(|r| r.0.to_string()), granted_role_rank: role.map(|r| r.1),
    };
    if let Some(raw) = custom.map(|c| crate::js::trim(c).to_lowercase()).filter(|c| !c.is_empty()) {
        let shape = regex::Regex::new("^[a-z0-9][a-z0-9_-]{1,30}[a-z0-9]$").unwrap();
        if !shape.is_match(&raw) || invite(db, &raw)?.is_some() {
            return Ok(None);
        }
        write(&raw)?;
        return Ok(Some(made(raw)));
    }
    for _ in 0..5 {
        let mut b = [0u8; 9];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
        let code = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b).to_lowercase();
        if write(&code).is_ok() {
            return Ok(Some(made(code)));
        }
    }
    Ok(None)
}

pub(crate) fn create(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("create_invite"))? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let infinite = p.get("infinite") == Some(&Value::Bool(true));
        let max_uses = (!infinite).then(|| p.get("maxUses").and_then(Value::as_f64).unwrap_or(1.0));
        let now = crate::time::now_ms();
        let expires_at = p.get("expiresInHours").and_then(Value::as_f64).filter(|h| *h > 0.0).map(|h| crate::time::iso(now + (h.min(24.0 * 365.0) * 3_600_000.0) as i64));
        let custom = p.get("customCode").and_then(Value::as_str);
        let wants = p.get("grantsRole").and_then(Value::as_str).map(|r| crate::js::trim(r).to_lowercase()).unwrap_or_default();
        let mut role = None;
        if !wants.is_empty() {
            if !st.has("manage_roles") {
                fail(conn, "forbidden", "Binding a role to an invite needs manage_roles.");
                return Ok(());
            }
            let def = crate::db::roles::role_definition(&db, &wants)?;
            match (may_bind(def.as_ref(), st.rank), def) {
                (Err(reason), _) => {
                    fail(conn, "role_not_bindable", &format!("Cannot bind that role: {}.", refusal_text(reason)));
                    return Ok(());
                }
                (Ok(()), r) => role = r.map(|r| (r.role_id, r.rank)),
            }
        }
        let note = p.get("note").filter(|n| crate::js::truthy(Some(n))).map(crate::js::string);
        let made = insert(&db, me, infinite, max_uses, expires_at.as_deref(), note.as_deref(), custom, role.as_ref().map(|(id, rank)| (id.as_str(), *rank)), &crate::time::iso(now))?;
        let Some(i) = made else { return Err(rusqlite::Error::InvalidQuery) };
        audit(&db, Some(me), "invite_create", Some(&i.code), Some(json!({
            "infinite": infinite, "maxUses": i.max_uses, "expiresAt": i.expires_at, "grantsRole": i.granted_role_id, "grantsRoleRank": i.granted_role_rank,
        })));
        let mut out = view(&i);
        out["grantsRole"] = json!(i.granted_role_id);
        conn.emit("server:invite:created", json!({ "serverId": state.cfg.server_id, "invite": out }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:invites:create failed {e}");
        fail(conn, "invite_create_failed", "Failed to create invite.");
    }
}

pub(crate) fn revoke(state: &State, conn: &Conn, p: &Value) {
    let Some(code) = p.get("code").and_then(Value::as_str).map(crate::js::trim) else { return fail(conn, "invalid_payload", "code is required.") };
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_invites"))? else { return Ok(()) };
        db.execute("UPDATE invites SET revoked = 1 WHERE code = ?", [code])?;
        audit(&db, Some(&auth.server_user_id), "invite_revoke", Some(code), Some(json!({ "revoked": true })));
        conn.emit("server:invite:revoked", json!({ "serverId": state.cfg.server_id, "code": code, "revoked": true }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:invites:revoke failed {e}");
        fail(conn, "invite_revoke_failed", "Failed to revoke invite.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: &str, rank: i64, grantable: bool, perms: Vec<&'static str>) -> RoleDefinition {
        RoleDefinition { role_id: id.into(), name: id.into(), color: None, rank, grantable_by_invite: grantable, mentionable: false, permissions: perms, is_system: false }
    }

    #[test]
    fn bindable_roles() {
        assert_eq!(always_true(None).err(), Some("unknown_role"));
        assert_eq!(always_true(Some(&role("owner", 100, true, vec![]))).err(), Some("owner_role"));
        assert_eq!(always_true(Some(&role("admin", 80, true, vec![]))).err(), Some("admin_role"));
        assert_eq!(always_true(Some(&role("x", 50, true, vec!["manage_bots"]))).err(), Some("escalation_permission"));
        assert_eq!(always_true(Some(&role("x", 50, false, vec![]))).err(), Some("not_grantable"));
        assert!(always_true(Some(&role("x", 50, true, vec!["kick_members"]))).is_ok());
    }

    #[test]
    fn a_preview_names_the_inviter_and_refuses_dead_codes() {
        let dir = std::env::temp_dir().join(format!("gryt-server-invite-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        db.execute_batch(
            "INSERT INTO users (gryt_user_id, server_user_id, nickname, is_active, created_at, last_seen) VALUES ('g1', 'u1', 'Kari', 1, '', ''), ('g2', 'u2', 'Gone', 0, '', '');
             INSERT INTO invites (code, created_by_server_user_id, expires_at, max_uses, uses_remaining, created_at) VALUES
               ('live', 'u1', '2026-12-20T00:00:00.000Z', 5, 3, ''), ('forever', 'u2', NULL, -1, -1, ''),
               ('old', 'u1', '2026-01-01T00:00:00.000Z', 1, 1, ''), ('spent', 'u1', NULL, 1, 0, '');
             INSERT INTO invites (code, created_by_server_user_id, max_uses, uses_remaining, revoked, created_at) VALUES ('pulled', 'u1', 1, 1, 1, '');",
        )
        .unwrap();
        let now = crate::time::parse_iso("2026-12-17T00:00:00.000Z").unwrap();
        let (status, body) = preview_body(&db, "Den", " LIVE ", now).unwrap();
        assert_eq!(status, hyper::StatusCode::OK);
        assert_eq!(body, json!({ "code": "live", "serverName": "Den", "inviter": "Kari", "expiresAt": "2026-12-20T00:00:00.000Z", "usesRemaining": 3 }));
        let (_, body) = preview_body(&db, "Den", "forever", now).unwrap();
        assert_eq!((&body["inviter"], &body["expiresAt"], &body["usesRemaining"]), (&Value::Null, &Value::Null, &Value::Null), "a member who left is not named");
        for (code, status, error) in [("nope", 404, "not_found"), ("", 404, "not_found"), ("old", 410, "expired"), ("spent", 410, "used_up"), ("pulled", 410, "revoked")] {
            let (s, body) = preview_body(&db, "Den", code, now).unwrap();
            assert_eq!((s.as_u16(), body), (status, json!({ "error": error })), "{code}");
        }
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
