//! Roles from `socket/handlers/admin.ts`: who holds which, what a role is, and where joiners land.
//! shortcut: no rate limits until those are ported.

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::db::{members, roles};
use crate::http::State;
use crate::moderation::audit;
use crate::permissions::{PERMISSIONS, Standing};
use crate::reports::{auth_with, outranks};
use crate::socket::Conn;

const BUILT_IN: [&str; 5] = ["owner", "admin", "mod", "member", "guest"];

fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

/// `String(v || "").trim().toLowerCase()`.
fn id_of(v: Option<&Value>) -> String {
    v.filter(|v| crate::js::truthy(Some(v))).map(|v| crate::js::trim(&crate::js::string(v)).to_lowercase()).unwrap_or_default()
}

fn verified(state: &State) -> Vec<Conn> {
    let clients = state.clients.lock().unwrap();
    let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| clients.get(&c.id).is_some_and(|c| c.permissions.is_some())).cloned().collect();
    s.sort_by_key(|c| c.seq);
    s
}

fn to_verified(state: &State, event: &str, data: Value) {
    for c in verified(state) {
        c.emit(event, data.clone());
    }
}

/// Ends a handler that may have moved somebody's standing.
fn finish(state: &State, conn: &Conn, done: rusqlite::Result<bool>, event: &str, error: &str, message: &str) {
    match done {
        Ok(true) => crate::details::broadcast_ui_update(state),
        Ok(false) => {}
        Err(e) => {
            eprintln!("{event} failed {e}");
            fail(conn, error, message);
        }
    }
}

/// `roleEditorState`: the catalogue rides along, since the editor saves the whole set.
fn editor_state(state: &State, db: &Connection) -> rusqlite::Result<Value> {
    let mut list = Vec::new();
    for r in roles::definition_records(db)? {
        let holders: i64 = db.query_row("SELECT COUNT(DISTINCT server_user_id) AS cnt FROM roles WHERE role = ?", [r["role_id"].as_str().unwrap_or("")], |x| x.get(0))?;
        list.push(json!({
            "id": r["role_id"], "name": r["name"], "color": r["color"], "rank": r["rank"], "permissions": r["permissions"], "isSystem": r["is_system"],
            "autoGrantAfterDays": r["auto_grant_after_days"], "autoGrantAfterMessages": r["auto_grant_after_messages"],
            "grantableByInvite": r["grantable_by_invite"], "mentionable": r["mentionable"], "memberCount": holders,
        }));
    }
    let cfg = members::server_config(db)?;
    Ok(json!({
        "roles": list, "permissions": PERMISSIONS,
        "defaults": { "account": cfg.as_ref().map_or("member", |c| c.default_role_account.as_str()), "local": cfg.as_ref().map_or("member", |c| c.default_role_local.as_str()) },
        "identityTiers": state.cfg.identity_tiers,
    }))
}

pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_roles"))?.is_none() {
            return Ok(());
        }
        let rank: std::collections::HashMap<String, i64> = roles::list_role_definitions(&db)?.into_iter().map(|d| (d.role_id, d.rank)).collect();
        // One entry per member, in the order their first role was given; the last row's time wins.
        let rows: Vec<(String, String, String)> = db
            .prepare("SELECT server_user_id, role, updated_at FROM roles ORDER BY created_at ASC, role ASC")?
            .query_map([], |r| Ok((r.get(0)?, members::normalize_role_id(r.get::<_, Option<String>>(1)?.as_deref()), r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut by: Vec<(String, Vec<String>, String)> = Vec::new();
        for (sid, role, at) in rows {
            match by.iter_mut().find(|b| b.0 == sid) {
                Some(b) => {
                    b.1.push(role);
                    b.2 = at;
                }
                None => by.push((sid, vec![role], at)),
            }
        }
        let out: Vec<Value> = by
            .into_iter()
            .map(|(sid, mut held, at)| {
                held.sort_by_key(|r| std::cmp::Reverse(rank.get(r).copied().unwrap_or(-1)));
                json!({ "serverUserId": sid, "role": held[0], "roles": held, "updatedAt": crate::time::reiso(&at) })
            })
            .collect();
        conn.emit("server:roles", json!({ "serverId": state.cfg.server_id, "roles": out }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:roles:list failed {e}");
        fail(conn, "roles_failed", "Failed to list roles.");
    }
}

/// `resolveRoleChange`, shared by set, add and remove: one of them a check short is an escalation.
fn role_change(state: &State, db: &Connection, conn: &Conn, p: &Value, verb: &str) -> rusqlite::Result<Option<(String, String, String)>> {
    let Some((auth, st)) = auth_with(state, db, conn, p, Some("manage_roles"))? else { return Ok(None) };
    let role = crate::js::trim(p["role"].as_str().unwrap()).to_lowercase();
    if role == "owner" {
        fail(conn, "forbidden", "Owner role cannot be reassigned.");
        return Ok(None);
    }
    let Some(def) = roles::role_definition(db, &role)? else {
        fail(conn, "unknown_role", &format!("No such role: {role}"));
        return Ok(None);
    };
    let target = crate::js::trim(p["serverUserId"].as_str().unwrap()).to_string();
    if !outranks(db, conn, &auth, &st, &target, verb) {
        return Ok(None);
    }
    if def.rank >= st.rank {
        fail(conn, "forbidden", "Cannot grant a role at or above your own.");
        return Ok(None);
    }
    Ok(Some((target, role, auth.server_user_id)))
}

/// Set replaces everything they hold, add adds one, remove takes one away (to the joiner default if it was the last).
pub(crate) fn change(state: &State, conn: &Conn, p: &Value, kind: &str) {
    if !(p.get("serverUserId").is_some_and(Value::is_string) && p.get("role").is_some_and(Value::is_string)) {
        return fail(conn, "invalid_payload", "serverUserId and role required.");
    }
    let Some(db) = &state.db else { return };
    let verb = match kind {
        "set" => "change the role of",
        "add" => "give a role to",
        _ => "take a role from",
    };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((target, role, actor)) = role_change(state, &db, conn, p, verb)? else { return Ok(false) };
        let now = crate::time::now_ms();
        match kind {
            "set" => members::set_member_roles(&db, &target, &[&role], now)?,
            "add" => members::add_member_role(&db, &target, &role, now)?,
            _ => drop(db.execute("DELETE FROM roles WHERE server_user_id = ? AND role = ?", [&target, &role])?),
        }
        audit(&db, Some(&actor), &format!("role_{kind}"), Some(&target), Some(json!({ "role": role })));
        let held = members::member_roles(&db, &target)?;
        let shown = match kind {
            "set" => role.clone(),
            "add" => held.first().cloned().unwrap_or(role),
            _ => held.first().cloned().unwrap_or("member".into()),
        };
        to_verified(state, "server:role:updated", json!({ "serverId": state.cfg.server_id, "serverUserId": target, "role": shown, "roles": held }));
        Ok(true)
    })();
    finish(state, conn, done, &format!("server:roles:{kind}"), "roles_update_failed", "Failed to update role.");
}

pub(crate) fn definitions(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_roles"))?.is_none() {
            return Ok(());
        }
        conn.emit("server:roles:definitions", editor_state(state, &db)?);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:roles:definitions:list failed {e}");
        fail(conn, "roles_failed", "Failed to load roles.");
    }
}

/// `normalizeRoleColor`: `#rrggbb` only, since it goes straight into a style on every client.
fn color_of(v: Option<&Value>, fallback: Option<String>) -> Option<String> {
    match v {
        Some(Value::Null) => None,
        Some(Value::String(s)) => match crate::js::trim(s) {
            "" => None,
            t if t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit()) => Some(t.to_lowercase()),
            _ => fallback,
        },
        _ => fallback,
    }
}

/// `normalizeThreshold`: absent leaves it alone (None), anything not positive clears it.
fn threshold(v: Option<&Value>) -> Option<Option<i64>> {
    let n = crate::polls::js_number(v?);
    Some((n.is_finite() && n > 0.0).then(|| n.floor().min(1_000_000.0) as i64))
}

fn may_edit(conn: &Conn, st: &Standing, rank: i64) -> bool {
    if rank >= st.rank {
        fail(conn, "forbidden", "Cannot edit a role at or above your own.");
    }
    rank < st.rank
}

/// Create a role or edit one: the editor doesn't know which it's doing.
pub(crate) fn save(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_roles"))? else { return Ok(false) };
        let me = auth.server_user_id.as_str();
        let role_id = id_of(p.get("roleId"));
        let valid = regex::Regex::new("^[a-z0-9][a-z0-9_-]{0,31}$").unwrap();
        if !valid.is_match(&role_id) {
            fail(conn, "invalid_payload", "Role id must be lowercase letters, numbers, dashes or underscores.");
            return Ok(false);
        }
        let existing = roles::role_definition(&db, &role_id)?;
        let record = roles::definition_record(&db, &role_id)?;
        let now = crate::time::iso_now();
        // Permissions fall back to this role, so only its colour is writable.
        if role_id == "owner" {
            let others = ["name", "rank", "permissions", "autoGrantAfterDays", "autoGrantAfterMessages", "grantableByInvite", "mentionable"];
            let colour_only = p.get("color").is_some() && others.iter().all(|k| p.get(*k).is_none());
            let Some(existing) = existing.filter(|_| colour_only) else {
                fail(conn, "forbidden", "Only the owner role's colour can be changed.");
                return Ok(false);
            };
            if st.rank < existing.rank {
                fail(conn, "forbidden", "Cannot edit a role at or above your own.");
                return Ok(false);
            }
            let color = color_of(p.get("color"), existing.color.clone());
            let old = record.unwrap_or_default();
            // `updateRoleDefinition` writes every column back, the permissions normalised.
            db.execute(
                "UPDATE role_definitions SET name = ?, color = ?, rank = ?, permissions = ?, auto_grant_after_days = ?, auto_grant_after_messages = ?, updated_at = ?, grantable_by_invite = ?, mentionable = ? WHERE role_id = ?",
                params![existing.name, color, existing.rank, Value::from(existing.permissions.clone()).to_string(), old["auto_grant_after_days"].as_i64(), old["auto_grant_after_messages"].as_i64(), now, i64::from(existing.grantable_by_invite), i64::from(existing.mentionable), role_id],
            )?;
            let Some(saved) = roles::definition_record(&db, &role_id)? else {
                fail(conn, "roles_failed", "Failed to save the role.");
                return Ok(false);
            };
            audit(&db, Some(me), "role_definition_update", Some(&role_id), Some(json!({ "color": saved["color"] })));
            to_verified(state, "server:roles:definition:updated", json!({ "serverId": state.cfg.server_id, "role": saved }));
            return Ok(true);
        }
        let name = match p.get("name") {
            Some(Value::String(n)) => Some(crate::js::slice(crate::js::trim(n), 32).to_string()),
            _ => existing.as_ref().map(|e| e.name.clone()),
        };
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            fail(conn, "invalid_payload", "A role needs a name.");
            return Ok(false);
        };
        let color = color_of(p.get("color"), existing.as_ref().and_then(|e| e.color.clone()));
        // `Math.round`, which rounds halves up.
        let rank = match p.get("rank").and_then(Value::as_f64) {
            Some(r) => (r + 0.5).floor().clamp(0.0, 99.0) as i64,
            None => existing.as_ref().map_or(0, |e| e.rank),
        };
        if rank >= st.rank {
            fail(conn, "forbidden", "Cannot create or move a role to your own rank or above.");
            return Ok(false);
        }
        if existing.as_ref().is_some_and(|e| !may_edit(conn, &st, e.rank)) {
            return Ok(false);
        }
        let permissions = match p.get("permissions").filter(|v| crate::js::truthy(Some(v))) {
            Some(v) => crate::permissions::normalize(v),
            None => existing.as_ref().map(|e| e.permissions.clone()).unwrap_or_default(),
        };
        let overreach: Vec<&str> = permissions.iter().copied().filter(|x| !st.has(x)).collect();
        if !overreach.is_empty() {
            fail(conn, "forbidden", &format!("Cannot grant permissions you do not have: {}", overreach.join(", ")));
            return Ok(false);
        }
        let days = threshold(p.get("autoGrantAfterDays"));
        let messages = threshold(p.get("autoGrantAfterMessages"));
        let mut grantable = existing.as_ref().is_some_and(|e| e.grantable_by_invite);
        if let Some(g) = p.get("grantableByInvite").and_then(Value::as_bool) {
            grantable = g;
            let candidate = roles::RoleDefinition {
                role_id: role_id.clone(), name: name.clone(), color: None, rank, grantable_by_invite: true, mentionable: false, permissions: permissions.clone(), is_system: false,
            };
            // Only making it grantable is checked: turning that off needs nothing.
            if g && let Err(reason) = crate::invites::may_bind(Some(&candidate), st.rank) {
                fail(conn, "role_not_bindable", &format!("Cannot make that role invite-grantable: {}.", crate::invites::refusal_text(reason)));
                return Ok(false);
            }
        }
        let mentionable = p.get("mentionable").and_then(Value::as_bool).unwrap_or(existing.as_ref().is_some_and(|e| e.mentionable));
        let perms = Value::from(permissions.clone()).to_string();
        let flag = |b: bool| i64::from(b);
        if existing.is_some() {
            let old = record.unwrap_or_default();
            let keep = |k: &str, v: Option<Option<i64>>| v.unwrap_or_else(|| old[k].as_i64());
            db.execute(
                "UPDATE role_definitions SET name = ?, color = ?, rank = ?, permissions = ?, auto_grant_after_days = ?, auto_grant_after_messages = ?, updated_at = ?, grantable_by_invite = ?, mentionable = ? WHERE role_id = ?",
                params![name, color, rank, perms, keep("auto_grant_after_days", days), keep("auto_grant_after_messages", messages), now, flag(grantable), flag(mentionable), role_id],
            )?;
        } else {
            let added = db.execute(
                "INSERT OR IGNORE INTO role_definitions (role_id, name, color, rank, permissions, is_system, auto_grant_after_days, auto_grant_after_messages, created_at, updated_at, grantable_by_invite, mentionable) VALUES (?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?)",
                params![role_id, name, color, rank, perms, days.flatten(), messages.flatten(), now, now, flag(grantable), flag(mentionable)],
            )?;
            if added == 0 {
                return Err(rusqlite::Error::InvalidQuery);
            }
        }
        // `JSON.stringify` leaves an absent threshold out of the row.
        let mut meta = Map::new();
        meta.insert("name".into(), name.into());
        meta.insert("rank".into(), rank.into());
        meta.insert("permissions".into(), permissions.into());
        if let Some(d) = days {
            meta.insert("autoGrantAfterDays".into(), d.into());
        }
        if let Some(m) = messages {
            meta.insert("autoGrantAfterMessages".into(), m.into());
        }
        meta.insert("grantableByInvite".into(), grantable.into());
        meta.insert("mentionable".into(), mentionable.into());
        let action = if existing.is_some() { "role_definition_update" } else { "role_definition_create" };
        audit(&db, Some(me), action, Some(&role_id), Some(Value::Object(meta)));
        let saved = roles::definition_record(&db, &role_id)?;
        to_verified(state, "server:roles:definition:updated", json!({ "serverId": state.cfg.server_id, "role": saved }));
        Ok(true)
    })();
    finish(state, conn, done, "server:roles:definitions:save", "roles_update_failed", "Failed to save role.");
}

/// Holders move to `reassignTo`, or to the account default when that isn't a role.
pub(crate) fn delete(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_roles"))? else { return Ok(false) };
        let role_id = id_of(p.get("roleId"));
        if BUILT_IN.contains(&role_id.as_str()) {
            fail(conn, "forbidden", "Built-in roles cannot be deleted. Edit their permissions instead.");
            return Ok(false);
        }
        let Some(existing) = roles::role_definition(&db, &role_id)? else {
            fail(conn, "unknown_role", &format!("No such role: {role_id}"));
            return Ok(false);
        };
        if existing.rank >= st.rank {
            fail(conn, "forbidden", "Cannot delete a role at or above your own.");
            return Ok(false);
        }
        let cfg = members::server_config(&db)?;
        // Can come out as the role being deleted, as in TS (GRYT-2307).
        let requested = id_of(p.get("reassignTo"));
        let reassign = if roles::role_definition(&db, &requested)?.is_some() {
            requested
        } else {
            cfg.as_ref().map(|c| c.default_role_account.clone()).filter(|d| !d.is_empty()).unwrap_or("member".into())
        };
        let now = crate::time::iso_now();
        // Two statements: somebody can hold both, and the key is the pair.
        let tx = db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO roles (server_user_id, role, created_at, updated_at) SELECT server_user_id, ?, created_at, ? FROM roles WHERE role = ? ON CONFLICT(server_user_id, role) DO NOTHING",
            params![reassign, now, role_id],
        )?;
        let moved = tx.execute("DELETE FROM roles WHERE role = ?", [&role_id])?;
        tx.commit()?;
        db.execute("DELETE FROM role_definitions WHERE role_id = ? AND is_system = 0", [&role_id])?;
        for (col, current) in [("default_role_account", cfg.as_ref().map(|c| &c.default_role_account)), ("default_role_local", cfg.as_ref().map(|c| &c.default_role_local))] {
            if current == Some(&role_id) {
                db.execute(&format!("UPDATE server_config SET updated_at = ?, {col} = ? WHERE id = 'config'"), params![now, members::normalize_role_id(Some(&reassign))])?;
            }
        }
        audit(&db, Some(&auth.server_user_id), "role_definition_delete", Some(&role_id), Some(json!({ "reassignTo": reassign, "moved": moved })));
        to_verified(state, "server:roles:definition:deleted", json!({ "serverId": state.cfg.server_id, "roleId": role_id, "reassignTo": reassign, "moved": moved }));
        Ok(true)
    })();
    finish(state, conn, done, "server:roles:definitions:delete", "roles_update_failed", "Failed to delete role.");
}

/// Which role people land on when they join, per identity tier. Answers the editor alone.
pub(crate) fn defaults(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_roles"))? else { return Ok(()) };
        let mut patch = Map::new();
        for (key, field, col) in [("accountRoleId", "defaultRoleAccount", "default_role_account"), ("localRoleId", "defaultRoleLocal", "default_role_local")] {
            let Some(raw) = p.get(key) else { continue };
            let role_id = id_of(Some(raw));
            let Some(def) = roles::role_definition(&db, &role_id)? else {
                fail(conn, "unknown_role", &format!("No such role: {role_id}"));
                return Ok(());
            };
            if role_id == "owner" || def.rank >= st.rank {
                fail(conn, "forbidden", "Cannot make a role at or above your own the joining default.");
                return Ok(());
            }
            patch.insert(field.into(), json!([col, role_id]));
        }
        if patch.is_empty() {
            fail(conn, "invalid_payload", "Nothing to change.");
            return Ok(());
        }
        let now = crate::time::iso_now();
        for v in patch.values_mut() {
            db.execute(&format!("UPDATE server_config SET updated_at = ?, {} = ? WHERE id = 'config'", v[0].as_str().unwrap()), params![now, v[1].as_str()])?;
            *v = v[1].take();
        }
        audit(&db, Some(&auth.server_user_id), "role_defaults_set", None, Some(Value::Object(patch)));
        conn.emit("server:roles:definitions", editor_state(state, &db)?);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:roles:defaults:set failed {e}");
        fail(conn, "roles_update_failed", "Failed to set joining defaults.");
    }
}
