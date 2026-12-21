use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::auth::jws;
use crate::http::State;
use crate::socket::Conn;

const MAX_BINDING_BYTES: usize = 4096;
const SEEN_WRITE_EVERY_MS: i64 = 60 * 60 * 1000;

fn compact_jwt(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

fn claims(jwt: &str) -> Option<Value> {
    jws::b64url_decode(jwt.split('.').nth(1).unwrap_or("")).and_then(|b| serde_json::from_slice(&b).ok())
}

fn claimed_scope(jwt: &str) -> Option<String> {
    claims(jwt)?.get("scope")?.as_str().map(String::from)
}

fn dm_binding_identity(binding: &str) -> Option<String> {
    gryt_core::dm_binding::verify(binding, &claimed_scope(binding)?, None).ok().map(|v| v.identity_thumbprint)
}

fn names_another_member(binding: &str, sid: &str) -> bool {
    claims(binding).and_then(|c| c.get("sub").cloned()).is_some_and(|sub| sub.as_str() != Some(sid))
}

fn dm_binding_fits_member(binding: &str, sid: &str) -> bool {
    let payload = claims(binding);
    if payload.as_ref().is_none_or(|p| p.get("sub").is_none() && p.get("pop").is_none()) {
        return true;
    }
    claimed_scope(binding).is_some_and(|scope| gryt_core::dm_binding::verify(binding, &scope, Some(sid)).is_ok_and(|v| v.proven))
}

fn check_person_binding(binding: &str, dm_binding: Option<&str>, sid: &str) -> Result<(), (&'static str, String)> {
    let refuse = |e: &'static str, m: &str| Err((e, m.to_string()));
    if binding.len() > MAX_BINDING_BYTES || !compact_jwt(binding) {
        return refuse("invalid_binding", "That isn't a person key binding.");
    }
    let Some(scope) = claimed_scope(binding) else { return refuse("invalid_binding", "That person key binding names no scope.") };
    if names_another_member(binding, sid) {
        return refuse("wrong_member", "That person key binding was signed for a different member.");
    }
    let person = gryt_core::person_key::verify_binding(binding, &scope, Some(sid)).map_err(|m| ("invalid_binding", m))?;
    let Some((dm_binding, dm_scope)) = dm_binding.and_then(|b| Some((b, claimed_scope(b)?))) else {
        return refuse("no_dm_key", "Publish your DM key first. The person key is checked against the identity that signed it.");
    };
    let Ok(dm) = gryt_core::dm_binding::verify(dm_binding, &dm_scope, None) else {
        return refuse("no_dm_key", "Your DM key binding here doesn't verify, so there's nothing to check the person key against.");
    };
    if person.identity_thumbprint != dm.identity_thumbprint {
        return refuse("wrong_identity", "The person key binding is signed by a different identity key than your DM key binding.");
    }
    if person.scope != dm.scope {
        return refuse("wrong_identity", "The person key binding was signed for a different server than your DM key binding.");
    }
    Ok(())
}

fn proves_account_key(proof: Option<&Value>, binding: &str, account_key: Option<&str>) -> bool {
    let (Some(account_key), Some(proof)) = (account_key.filter(|k| !k.is_empty()), proof.and_then(Value::as_str)) else { return false };
    if proof.len() > MAX_BINDING_BYTES {
        return false;
    }
    let Ok(header) = jws::es256_header(proof) else { return false };
    let Some(jwk) = header.get("jwk").and_then(Value::as_object).filter(|j| !j.contains_key("d")) else { return false };
    let Ok(key) = jws::import_p256(jwk) else { return false };
    let Ok(payload) = jws::verify_es256(proof, &key, &jws::Checks::default(), crate::time::now_ms() / 1000) else { return false };
    let is_text = |k: &str| jwk.get(k).is_some_and(Value::is_string);
    payload.get("binding").and_then(Value::as_str) == Some(binding) && ["crv", "kty", "x", "y"].iter().all(|k| is_text(k)) && crate::auth::identity::thumbprint(jwk) == account_key
}

struct Keys {
    dm_key_binding: Option<String>,
    person_key_binding: Option<String>,
    dm_key_seen_at: Option<i64>,
    dm_key_holder: Option<String>,
    account_key: Option<String>,
}

fn keys(db: &Connection, sid: &str) -> rusqlite::Result<Option<Keys>> {
    let text = |v: Option<String>| v.filter(|s| !s.is_empty());
    db.query_row("SELECT dm_key_binding, person_key_binding, dm_key_seen_at, dm_key_holder, account_key FROM users WHERE server_user_id = ?", [sid], |r| {
        Ok(Keys { dm_key_binding: r.get(0)?, person_key_binding: r.get(1)?, dm_key_seen_at: r.get(2)?, dm_key_holder: text(r.get(3)?), account_key: text(r.get(4)?) })
    })
    .optional()
}

fn socket_user(state: &State, conn: &Conn) -> Option<String> {
    state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty())
}

pub(crate) fn dm_publish(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    let reply = |v: Value| {
        if let Some(id) = ack {
            conn.ack(id, v);
        }
    };
    let (Some(sid), Some(db)) = (socket_user(state, conn), &state.db) else { return };
    if crate::rate::over(state, conn, "dm:key:publish", &crate::rate::DM_KEY) {
        return;
    }
    let changed = {
        let db = db.lock().unwrap();
        let Ok(Some(user)) = keys(&db, &sid) else { return };
        let binding = match p.get("binding") {
            None | Some(Value::Null) => None,
            Some(Value::String(b)) if b.len() <= MAX_BINDING_BYTES && compact_jwt(b) => Some(b.as_str()),
            _ => return,
        };
        // A clear would let the next identity skip the handover, so only the owner's dm-key reset does it.
        if binding.is_none() && user.dm_key_binding.as_deref().is_some_and(|b| !b.is_empty()) {
            reply(json!({ "ok": false, "error": "clear_refused", "message": "A device can't withdraw your DM key here. The server owner can reset it." }));
            return;
        }
        if binding.is_some_and(|b| !dm_binding_fits_member(b, &sid)) {
            reply(json!({ "ok": false, "error": "wrong_member", "message": "That DM key binding was signed for a different member." }));
            return;
        }
        let device = p.get("deviceName").and_then(Value::as_str).map(|d| crate::js::slice(d, 64)).filter(|d| !d.is_empty());
        let now = crate::time::now_ms();
        let seen = |at: i64, holder: Option<&str>| db.execute("UPDATE users SET dm_key_seen_at = ?, dm_key_holder = ? WHERE server_user_id = ?", params![at, holder, sid]).map(drop);
        let result = (|| -> rusqlite::Result<bool> {
            if user.dm_key_binding.as_deref() == binding {
                if binding.is_some() && (now - user.dm_key_seen_at.unwrap_or(0) > SEEN_WRITE_EVERY_MS || device.is_some_and(|d| Some(d) != user.dm_key_holder.as_deref())) {
                    seen(now, device.or(user.dm_key_holder.as_deref()))?;
                }
                reply(json!({ "ok": true, "changed": false }));
                return Ok(false);
            }
            if let (Some(b), Some(old)) = (binding, user.dm_key_binding.as_deref().filter(|o| !o.is_empty())) {
                let (had, sent) = (dm_binding_identity(old), dm_binding_identity(b));
                if had.is_some() && sent != had {
                    if p.get("replace") != Some(&Value::Bool(true)) {
                        reply(json!({ "ok": false, "error": "other_identity", "message": "Your account already has a different key here. Link this device from one you use." }));
                        return Ok(false);
                    }
                    if !proves_account_key(p.get("account"), b, user.account_key.as_deref()) {
                        reply(json!({ "ok": false, "error": "handover_required", "message": "This device can't show it has your account's key." }));
                        return Ok(false);
                    }
                }
            }
            db.execute("UPDATE users SET dm_key_binding = ? WHERE server_user_id = ?", params![binding, sid])?;
            if binding.is_some() {
                close_ask(state, &sid, &conn.id);
                seen(now, device)?;
            }
            reply(json!({ "ok": true, "changed": true }));
            Ok(true)
        })();
        result.unwrap_or_else(|e| {
            eprintln!("dm:key:publish failed {e}");
            false
        })
    };
    if changed {
        crate::members::broadcast_member_list(state);
    }
}

pub(crate) fn person_publish(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    let reply = |v: Value| {
        if let Some(id) = ack {
            conn.ack(id, v);
        }
    };
    let fail = |e: &str, m: &str| reply(json!({ "ok": false, "error": e, "message": m }));
    if !p.is_object() && !p.is_array() {
        return fail("invalid_payload", "Invalid payload");
    }
    let Some(db) = &state.db else { return fail("failed", "Could not store the person key binding") };
    let changed = {
        let db = db.lock().unwrap();
        let result = (|| -> rusqlite::Result<bool> {
            let Some(auth) = crate::send::require_auth(&db, state, conn, p, crate::time::now_ms())? else {
                fail("unauthenticated", "Sign in to this server first.");
                return Ok(false);
            };
            let binding = match p.get("binding") {
                Some(Value::Null) => None,
                Some(Value::String(b)) => Some(b.as_str()),
                _ => {
                    fail("invalid_payload", "binding has to be a string, or null to withdraw it.");
                    return Ok(false);
                }
            };
            let Some(user) = keys(&db, &auth.server_user_id)? else {
                fail("unknown_member", "User not found. Please rejoin.");
                return Ok(false);
            };
            if let Some(b) = binding
                && let Err((e, m)) = check_person_binding(b, user.dm_key_binding.as_deref(), &auth.server_user_id)
            {
                fail(e, &m);
                return Ok(false);
            }
            if user.person_key_binding.as_deref() == binding {
                reply(json!({ "ok": true, "changed": false }));
                return Ok(false);
            }
            db.execute("UPDATE users SET person_key_binding = ? WHERE server_user_id = ?", params![binding, auth.server_user_id])?;
            reply(json!({ "ok": true, "changed": true }));
            Ok(true)
        })();
        result.unwrap_or_else(|e| {
            eprintln!("mls:person:publish failed {e}");
            fail("failed", "Could not store the person key binding");
            false
        })
    };
    if changed {
        crate::members::broadcast_member_list(state);
    }
}

fn ticket_expires_at(ticket: &str) -> i64 {
    claims(ticket).and_then(|c| c.get("exp")?.as_f64()).map_or(0, |e| (e * 1000.0) as i64)
}

fn open_asks(state: &State, sid: &str) -> Vec<(String, String)> {
    let clients = state.clients.lock().unwrap();
    let mut asks = state.approve_asks.lock().unwrap();
    let Some(list) = asks.get_mut(sid) else { return Vec::new() };
    let now = crate::time::now_ms();
    list.retain(|(ask, ticket)| clients.get(ask).and_then(|c| c.server_user_id.as_deref()) == Some(sid) && ticket_expires_at(ticket) > now);
    let out = list.clone();
    if out.is_empty() {
        asks.remove(sid);
    }
    out
}

fn close_ask(state: &State, sid: &str, ask_id: &str) {
    let removed = state.approve_asks.lock().unwrap().get_mut(sid).is_some_and(|l| {
        let before = l.len();
        l.retain(|(a, _)| a != ask_id);
        l.len() != before
    });
    if removed {
        for c in crate::dm::sockets_of(state, sid) {
            c.emit("device:approve:closed", json!({ "askId": ask_id }));
        }
    }
}

pub(crate) fn approve_ask(state: &State, conn: &Conn, p: &Value) {
    let Some(sid) = socket_user(state, conn) else { return };
    let Some(ticket) = p.get("ticket").and_then(Value::as_str).filter(|t| t.len() <= 2048 && compact_jwt(t)) else { return };
    if crate::rate::over(state, conn, "device:approve:ask", &crate::rate::DM_KEY) {
        return;
    }
    open_asks(state, &sid);
    {
        let mut asks = state.approve_asks.lock().unwrap();
        let list = asks.entry(sid.clone()).or_default();
        match list.iter_mut().find(|(a, _)| *a == conn.id) {
            Some(entry) => entry.1 = ticket.into(),
            None => list.push((conn.id.clone(), ticket.into())),
        }
    }
    for c in crate::dm::sockets_of(state, &sid).into_iter().filter(|c| c.id != conn.id) {
        c.emit("device:approve:asked", json!({ "askId": conn.id, "ticket": ticket }));
    }
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let conversation = format!("device:{sid}");
    let preview = || crate::push::message_preview(state, &db, Some("New device"), None, "Wants to open your messages. Tap to check it's you.", &conversation, None);
    let push = crate::push::Push { kind: "approve", conversation_id: &conversation, accept: &|_| true, preview: Some(&preview), even_if_present: true, sealed_for: None };
    crate::push::notify(state, &db, std::slice::from_ref(&sid), &push);
}

pub(crate) fn approve_pending(state: &State, conn: &Conn, ack: Option<u64>) {
    let Some(id) = ack else { return };
    let asks = socket_user(state, conn).map(|sid| open_asks(state, &sid)).unwrap_or_default();
    let list: Vec<Value> = asks.into_iter().filter(|(a, _)| *a != conn.id).map(|(a, t)| json!({ "askId": a, "ticket": t })).collect();
    conn.ack(id, json!(list));
}

pub(crate) fn approve_deny(state: &State, conn: &Conn, p: &Value) {
    let Some(sid) = socket_user(state, conn) else { return };
    let Some(ask_id) = p.get("askId").and_then(Value::as_str) else { return };
    let same = state.clients.lock().unwrap().get(ask_id).and_then(|c| c.server_user_id.clone()) == Some(sid.clone());
    if !same {
        return;
    }
    if let Some(c) = state.sockets.lock().unwrap().get(ask_id) {
        c.emit("device:approve:denied", json!({}));
    }
    close_ask(state, &sid, ask_id);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_compact_jwt_is_three_base64url_parts() {
        assert!(super::compact_jwt("a.b-_.C9"));
        assert!(!super::compact_jwt("a.b"));
        assert!(!super::compact_jwt("a..c"));
        assert!(!super::compact_jwt("a.b.c="));
    }

    #[test]
    fn clearing_the_dm_key_does_not_skip_the_handover() {
        use gryt_core::{account_cert, dm_binding, seed};
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!("gryt-dm-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = crate::Config::from_map(&Default::default());
        cfg.data_dir = dir.clone();
        let state = crate::http::State::new(cfg, Some(crate::db::open(&dir).unwrap()));
        let scope = "srv:clear";
        let seed_of = |n: u8| (n..n + 32).collect::<Vec<u8>>();
        let account = seed::local_identity(&seed_of(90), account_cert::PROOF_SCOPE).unwrap();
        state.db.as_ref().unwrap().lock().unwrap().execute(
            "INSERT INTO users (gryt_user_id, server_user_id, nickname, created_at, last_seen, account_key) VALUES ('g1', 'u1', 'Kari', '', '', ?)",
            [account.public_jwk().thumbprint()],
        ).unwrap();
        state.clients.lock().unwrap().insert("c".into(), crate::http::Client { server_user_id: Some("u1".into()), ..Default::default() });
        let conn = crate::socket::Conn::test("c");
        let binding = |n: u8| {
            let s = seed_of(n);
            dm_binding::sign_proven(&seed::local_identity(&s, scope).unwrap(), &seed::dm_key_pair(&s, scope).unwrap(), scope, "u1", None, 1).unwrap()
        };
        let stored = || state.db.as_ref().unwrap().lock().unwrap().query_row("SELECT dm_key_binding FROM users WHERE server_user_id = 'u1'", [], |r| r.get::<_, Option<String>>(0)).unwrap();
        let publish = |p: serde_json::Value| {
            *state.limiter.lock().unwrap() = Default::default();
            super::dm_publish(&state, &conn, &p, None);
        };
        let (a, b, c) = (binding(1), binding(40), binding(140));

        publish(json!({ "binding": a }));
        assert_eq!(stored().as_deref(), Some(a.as_str()));
        publish(json!({ "binding": null }));
        assert_eq!(stored().as_deref(), Some(a.as_str()), "a device withdrew the DM key");
        publish(json!({ "binding": b, "replace": true }));
        assert_eq!(stored().as_deref(), Some(a.as_str()), "another identity got in without the account key");

        let now = crate::time::now_ms() / 1000;
        publish(json!({ "binding": b, "replace": true, "account": account_cert::account_key_proof(&account, &b, now) }));
        assert_eq!(stored().as_deref(), Some(b.as_str()), "a handover with the account key was refused");

        state.db.as_ref().unwrap().lock().unwrap().execute("UPDATE users SET dm_key_binding = NULL WHERE server_user_id = 'u1'", []).unwrap();
        publish(json!({ "binding": c }));
        assert_eq!(stored().as_deref(), Some(c.as_str()), "the first key after an owner reset was refused");
        drop(state);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_binding_naming_another_member_or_a_bad_proof_is_refused() {
        use gryt_core::{dm_binding, person_key, seed};
        let (scope, s) = ("srv:pop", (1..=32u8).collect::<Vec<u8>>());
        let identity = seed::local_identity(&s, scope).unwrap();
        let (dm, person) = (seed::dm_key_pair(&s, scope).unwrap(), person_key::derive(&s, scope).unwrap());
        let dm_v2 = dm_binding::sign_proven(&identity, &dm, scope, "u1", None, 1).unwrap();
        assert!(super::dm_binding_fits_member(&dm_v2, "u1"));
        assert!(!super::dm_binding_fits_member(&dm_v2, "u2"));
        assert!(super::dm_binding_fits_member(&dm_binding::sign(&identity, &dm.public_key, scope, 1), "u2"));

        let person_v2 = person_key::sign_proven_binding(&identity, &person, scope, "u1", None, 1).unwrap();
        assert_eq!(super::check_person_binding(&person_v2, Some(&dm_v2), "u1"), Ok(()));
        assert_eq!(super::check_person_binding(&person_v2, Some(&dm_v2), "u2").unwrap_err().0, "wrong_member");
        assert_eq!(super::check_person_binding(&person_key::sign_binding(&identity, &person.public_key, scope, 1), Some(&dm_v2), "u2"), Ok(()));

        let header = person_v2.split('.').next().unwrap();
        let payload = format!(r#"{{"iss":"{}","scope":"{scope}","person":"{}","iat":1,"sub":"u1","pop":"{}"}}"#, person_key::ISSUER, gryt_core::identity::b64url(&person.public_key), gryt_core::identity::b64url(&[7; 64]));
        let input = format!("{header}.{}", gryt_core::identity::b64url(payload.as_bytes()));
        let bad = format!("{input}.{}", gryt_core::identity::b64url(&identity.sign_es256(input.as_bytes())));
        assert_eq!(super::check_person_binding(&bad, Some(&dm_v2), "u1").unwrap_err().0, "invalid_binding");
    }
}
