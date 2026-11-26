//! The MLS delivery service: `socket/handlers/mls.ts` and `db/sqlite/mls.ts`. Every blob is
//! opaque here; the columns beside it are what ordering, routing and retention read.
//! Every request answers through its ack, `{ ok: true, ... }` or `{ ok: false, error, message }`.
//! shortcut: no rate limits until slice 8.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::auth::tokens::TokenPayload;
use crate::http::State;
use crate::permissions::Standing;
use crate::socket::{Conn, binary, bytes};

/// Devices per person per server. @gryt/core holds the same number.
pub const MLS_MAX_DEVICES: i64 = 100;
/// Unclaimed KeyPackages a device may hold, not counting its last-resort one.
pub const MLS_MAX_KEY_PACKAGES: usize = 20;
/// In seconds. A package this close to its notAfter isn't handed out.
const CLAIM_MARGIN: i64 = 60 * 60;
/// A suite 1 KeyPackage is about 330 bytes plus the device certificate in its credential.
const MAX_KEY_PACKAGE_BYTES: usize = 16 * 1024;
/// socket.io-parser closes on a packet with more than ten binary parts, so nine where it's ours.
const MAX_CLAIM_DEVICES: usize = 9;

fn fail(error: &str, message: &str) -> Value {
    json!({ "ok": false, "error": error, "message": message })
}

fn now_s() -> i64 {
    crate::time::now_ms() / 1000
}

fn device_ok(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_device(db: &Connection, sid: &str, device: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT 1 FROM mls_devices WHERE server_user_id = ? AND device_id = ?", [sid, device], |_| Ok(())).optional().map(|r| r.is_some())
}

fn is_removed(db: &Connection, sid: &str, device: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT 1 FROM mls_removed_devices WHERE server_user_id = ? AND device_id = ?", [sid, device], |_| Ok(())).optional().map(|r| r.is_some())
}

/// `touchMlsDevice`: a new device past the cap is refused, and so is a removed one.
fn touch_device(db: &Connection, sid: &str, device: &str) -> rusqlite::Result<&'static str> {
    if is_removed(db, sid, device)? {
        return Ok("device_removed");
    }
    let at = crate::time::iso_now();
    if db.execute("UPDATE mls_devices SET last_seen_at = ? WHERE server_user_id = ? AND device_id = ?", [&at, sid, device])? > 0 {
        return Ok("ok");
    }
    let n: i64 = db.query_row("SELECT COUNT(*) AS n FROM mls_devices WHERE server_user_id = ?", [sid], |r| r.get(0))?;
    if n >= MLS_MAX_DEVICES {
        return Ok("too_many_devices");
    }
    db.execute("INSERT INTO mls_devices (server_user_id, device_id, created_at, last_seen_at) VALUES (?, ?, ?, ?)", [sid, device, &at, &at])?;
    Ok("ok")
}

struct Device {
    server_user_id: String,
    device_id: String,
    created_at: String,
    last_seen_at: String,
}

fn list_devices(db: &Connection, sids: &[String]) -> rusqlite::Result<Vec<Device>> {
    if sids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; sids.len()].join(", ");
    let sql = format!("SELECT server_user_id, device_id, created_at, last_seen_at FROM mls_devices WHERE server_user_id IN ({marks}) ORDER BY server_user_id, created_at");
    db.prepare(&sql)?
        .query_map(rusqlite::params_from_iter(sids), |r| Ok(Device { server_user_id: r.get(0)?, device_id: r.get(1)?, created_at: r.get(2)?, last_seen_at: r.get(3)? }))?
        .collect()
}

/// Only what can still be handed out, so a device tops up before its packages run out.
fn count_key_packages(db: &Connection, sid: &str, device: &str) -> rusqlite::Result<(i64, bool)> {
    let until = now_s() + CLAIM_MARGIN;
    let n = db.query_row(
        "SELECT COUNT(*) AS n FROM mls_key_packages WHERE server_user_id = ? AND device_id = ? AND last_resort = 0 AND claimed_at IS NULL AND not_after >= ?",
        params![sid, device, until],
        |r| r.get(0),
    )?;
    let last = db
        .query_row(
            "SELECT 1 FROM mls_key_packages WHERE server_user_id = ? AND device_id = ? AND last_resort = 1 AND claimed_at IS NULL AND not_after >= ?",
            params![sid, device, until],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    Ok((n, last))
}

struct NewKeyPackage {
    reference: String,
    data: Vec<u8>,
    last_resort: bool,
    not_before: i64,
    not_after: i64,
}

/// `addMlsKeyPackages`: up to the cap. A new last-resort package retires the old one, whose
/// row stays so a Welcome naming it can still be routed.
fn add_key_packages(db: &Connection, sid: &str, device: &str, packages: &[NewKeyPackage]) -> rusqlite::Result<Value> {
    let at = crate::time::iso_now();
    let mut unclaimed = count_key_packages(db, sid, device)?.0 as usize;
    let mut stored = 0;
    for p in packages {
        if !p.last_resort && unclaimed >= MLS_MAX_KEY_PACKAGES {
            continue;
        }
        let inserted = db.execute(
            "INSERT OR IGNORE INTO mls_key_packages (key_package_ref, server_user_id, device_id, data, last_resort, created_at, not_before, not_after) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![p.reference, sid, device, p.data, i64::from(p.last_resort), at, p.not_before, p.not_after],
        )?;
        if inserted == 0 {
            continue;
        }
        if p.last_resort {
            db.execute(
                "UPDATE mls_key_packages SET data = NULL, claimed_at = ? WHERE server_user_id = ? AND device_id = ? AND last_resort = 1 AND claimed_at IS NULL AND key_package_ref != ?",
                params![at, sid, device, p.reference],
            )?;
        }
        stored += 1;
        if !p.last_resort {
            unclaimed += 1;
        }
    }
    let (n, last) = count_key_packages(db, sid, device)?;
    Ok(json!({ "ok": true, "stored": stored, "unclaimed": n, "lastResort": last }))
}

/// `claimMlsKeyPackage`: oldest first, and its bytes forgotten. The last-resort one goes out
/// again and again once the rest are gone, which RFC 9420 allows.
fn claim_key_package(db: &Connection, sid: &str, device: &str) -> rusqlite::Result<Option<(Vec<u8>, bool)>> {
    let (now, until) = (now_s(), now_s() + CLAIM_MARGIN);
    let fresh: Option<(String, Vec<u8>)> = db
        .query_row(
            "SELECT key_package_ref, data FROM mls_key_packages WHERE server_user_id = ? AND device_id = ? AND last_resort = 0 AND claimed_at IS NULL
               AND not_before <= ? AND not_after >= ? ORDER BY created_at, rowid LIMIT 1",
            params![sid, device, now, until],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((reference, data)) = fresh {
        db.execute("UPDATE mls_key_packages SET data = NULL, claimed_at = ? WHERE key_package_ref = ?", params![crate::time::iso_now(), reference])?;
        return Ok(Some((data, false)));
    }
    db.query_row(
        "SELECT data FROM mls_key_packages WHERE server_user_id = ? AND device_id = ? AND last_resort = 1 AND claimed_at IS NULL AND not_before <= ? AND not_after >= ?",
        params![sid, device, now, until],
        |r| r.get::<_, Vec<u8>>(0),
    )
    .optional()
    .map(|d| d.map(|d| (d, true)))
}

/// Each device's current last-resort KeyPackage, whose certificate is how your other devices
/// learn its name without sharing a group.
fn last_resort_packages(db: &Connection, sid: &str) -> rusqlite::Result<std::collections::HashMap<String, Vec<u8>>> {
    let mut out = std::collections::HashMap::new();
    let mut stmt = db.prepare("SELECT device_id, data FROM mls_key_packages WHERE server_user_id = ? AND last_resort = 1 AND data IS NOT NULL ORDER BY created_at DESC")?;
    for row in stmt.query_map([sid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
        let (d, data) = row?;
        out.entry(d).or_insert(data);
    }
    Ok(out)
}

fn reply(conn: &Conn, ack: Option<u64>, v: Value) {
    if let Some(id) = ack {
        conn.ack(id, v);
    }
}

/// `begin`: the token, with the refusal back through the ack.
fn begin(state: &State, db: &Connection, conn: &Conn, p: &Value, ack: Option<u64>) -> rusqlite::Result<Option<(TokenPayload, Standing)>> {
    if !p.is_object() && !p.is_array() {
        reply(conn, ack, fail("invalid_payload", "Invalid payload"));
        return Ok(None);
    }
    let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else {
        reply(conn, ack, fail("unauthenticated", "Sign in to this server first."));
        return Ok(None);
    };
    let standing = crate::permissions::effective_standing(db, &auth.server_user_id, Some(&auth.gryt_user_id));
    Ok(Some((auth, standing)))
}

/// `ownDevice`.
fn own_device(db: &Connection, conn: &Conn, ack: Option<u64>, sid: &str, device: &Value, must_exist: bool) -> rusqlite::Result<Option<String>> {
    let Some(d) = device.as_str().filter(|d| device_ok(d)) else {
        reply(conn, ack, fail("invalid_device", "deviceId has to be 1 to 64 letters, digits, - or _."));
        return Ok(None);
    };
    if is_removed(db, sid, d)? {
        reply(conn, ack, fail("device_removed", "You removed this device from encrypted messages here."));
        return Ok(None);
    }
    if must_exist && !is_device(db, sid, d)? {
        reply(conn, ack, fail("unknown_device", "Publish KeyPackages from this device first."));
        return Ok(None);
    }
    Ok(Some(d.into()))
}

/// `dmOf`: one-to-one DMs only in stage 1.
fn dm_of(db: &Connection, conn: &Conn, ack: Option<u64>, conversation: Option<&Value>, sid: &str) -> rusqlite::Result<Option<Vec<String>>> {
    let Some(c) = conversation.and_then(Value::as_str).filter(|c| !c.is_empty()) else {
        reply(conn, ack, fail("invalid_payload", "conversationId is required."));
        return Ok(None);
    };
    match crate::chat::conversation_access(db, c, sid)? {
        Err(refusal) => {
            reply(conn, ack, json!({ "ok": false, "error": refusal["error"], "message": refusal["message"] }));
            Ok(None)
        }
        Ok("dm") if crate::db::messages::conversation_kind(db, c)?.as_deref() != Some("group") => Ok(Some(crate::dm::member_ids(db, c)?)),
        Ok(_) => {
            reply(conn, ack, fail("not_supported", "Only one-to-one direct messages use MLS so far."));
            Ok(None)
        }
    }
}

/// `writeRefusal`: anything that reaches the other person, a message or taking their KeyPackages.
fn write_refusal(db: &Connection, sid: &str, standing: &Standing, members: &[String]) -> rusqlite::Result<Option<Value>> {
    if crate::db::members::server_config(db).ok().flatten().is_some_and(|c| !c.allow_dms) {
        return Ok(Some(fail("dms_disabled", "Direct messages are turned off on this server")));
    }
    if !standing.has("send_direct_messages") {
        let mut v = fail("forbidden", "You do not have permission to send direct messages here.");
        v["permission"] = "send_direct_messages".into();
        return Ok(Some(v));
    }
    if let Some(peer) = members.iter().find(|m| *m != sid)
        && !crate::dm::may_message(db, sid, peer)?
    {
        return Ok(Some(json!({ "ok": false, "error": "contact_refused", "message": "They're not taking messages from you on this server." })));
    }
    Ok(None)
}

/// Identified sockets of these members, in connection order.
fn sockets_of(state: &State, sids: &[String]) -> Vec<Conn> {
    let clients = state.clients.lock().unwrap();
    let mut out: Vec<Conn> = state
        .sockets
        .lock()
        .unwrap()
        .values()
        .filter(|c| clients.get(&c.id).and_then(|c| c.server_user_id.as_ref()).is_some_and(|s| !s.is_empty() && !s.starts_with("temp_") && sids.contains(s)))
        .cloned()
        .collect();
    out.sort_by_key(|c| c.seq);
    out
}

/// `announceDevices`: whoever shares a DM with them adds the new device the next time they send.
fn announce_devices(state: &State, db: &Connection, sid: &str) -> rusqlite::Result<()> {
    let mut people = vec![sid.to_string()];
    let mut stmt = db.prepare(
        "SELECT o.server_user_id FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id
           JOIN conversation_members o ON o.conversation_id = c.conversation_id AND o.server_user_id != ?
         WHERE m.server_user_id = ? AND (c.kind != 'dm' OR c.last_message_at IS NOT NULL OR c.created_by_server_user_id = ?)",
    )?;
    for id in stmt.query_map([sid, sid, sid], |r| r.get::<_, String>(0))? {
        let id = id?;
        if !people.contains(&id) {
            people.push(id);
        }
    }
    for c in sockets_of(state, &people) {
        c.emit("mls:devices:changed", json!({ "serverUserId": sid }));
    }
    Ok(())
}

fn run(state: &State, conn: &Conn, ack: Option<u64>, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return reply(conn, ack, fail("failed", failed)) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed}: {e}");
        reply(conn, ack, fail("failed", failed));
    }
}

pub(crate) fn publish(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not store the KeyPackages", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let Some(device) = own_device(db, conn, ack, me, &p["deviceId"], false)? else { return Ok(()) };
        let regular: Vec<&Value> = p.get("keyPackages").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
        let mut raw: Vec<(&Value, bool)> = regular.iter().map(|b| (*b, false)).collect();
        if let Some(l) = p.get("lastResort").filter(|v| !v.is_null()) {
            raw.push((l, true));
        }
        if raw.is_empty() || regular.len() > MLS_MAX_KEY_PACKAGES {
            reply(conn, ack, fail("invalid_payload", &format!("Send 1 to {MLS_MAX_KEY_PACKAGES} KeyPackages, plus a last-resort one if you like.")));
            return Ok(());
        }
        let mut packages = Vec::new();
        for (b, last_resort) in raw {
            let Some(data) = bytes(b).filter(|d| d.len() <= MAX_KEY_PACKAGE_BYTES) else {
                reply(conn, ack, fail("invalid_key_package", "Each KeyPackage has to be binary and under 16 kB."));
                return Ok(());
            };
            let parsed = match crate::mls_wire::parse_key_package(&data, now_s() as u64) {
                Ok(k) => k,
                Err(r) => {
                    let mut v = fail(r.error, &r.message);
                    if let Some(t) = r.server_time {
                        v["serverTime"] = t.into();
                    }
                    reply(conn, ack, v);
                    return Ok(());
                }
            };
            if parsed.device_id != device {
                reply(conn, ack, fail("device_mismatch", "That KeyPackage's device certificate names another device."));
                return Ok(());
            }
            packages.push(NewKeyPackage { reference: parsed.reference, data, last_resort, not_before: parsed.not_before as i64, not_after: parsed.not_after as i64 });
        }
        let is_new = !is_device(db, me, &device)?;
        match touch_device(db, me, &device)? {
            "device_removed" => {
                reply(conn, ack, fail("device_removed", "You removed this device from encrypted messages here."));
                return Ok(());
            }
            "too_many_devices" => {
                reply(conn, ack, fail("too_many_devices", &format!("You have {MLS_MAX_DEVICES} devices using encrypted messages here. Remove one in Settings first.")));
                return Ok(());
            }
            _ => {}
        }
        reply(conn, ack, add_key_packages(db, me, &device, &packages)?);
        if is_new {
            announce_devices(state, db, me)?;
        }
        Ok(())
    });
}

/// Your own devices with no conversation named; with one, every member's device ids.
pub(crate) fn devices(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not list devices", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        if p.get("conversationId").is_none() {
            let named = last_resort_packages(db, &me)?;
            let list: Vec<Value> = list_devices(db, std::slice::from_ref(&me))?
                .into_iter()
                .map(|d| {
                    let kp = named.get(&d.device_id).map_or(Value::Null, |b| binary(b));
                    json!({ "serverUserId": d.server_user_id, "deviceId": d.device_id, "createdAt": d.created_at, "lastSeenAt": d.last_seen_at, "lastResortKeyPackage": kp })
                })
                .collect();
            reply(conn, ack, json!({ "ok": true, "devices": list }));
            return Ok(());
        }
        let Some(members) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let list: Vec<Value> = list_devices(db, &members)?.into_iter().map(|d| json!({ "serverUserId": d.server_user_id, "deviceId": d.device_id })).collect();
        reply(conn, ack, json!({ "ok": true, "devices": list }));
        Ok(())
    });
}

/// Its KeyPackages and waiting Welcomes go with it, and the id can never register again.
pub(crate) fn device_remove(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not remove the device", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let Some(device) = own_device(db, conn, ack, me, &p["deviceId"], true)? else { return Ok(()) };
        db.execute("INSERT OR IGNORE INTO mls_removed_devices (server_user_id, device_id, removed_at) VALUES (?, ?, ?)", [me, &device, &crate::time::iso_now()])?;
        for table in ["mls_devices", "mls_key_packages", "mls_welcomes"] {
            db.execute(&format!("DELETE FROM {table} WHERE server_user_id = ? AND device_id = ?"), [me, &device])?;
        }
        reply(conn, ack, json!({ "ok": true }));
        announce_devices(state, db, me)
    });
}

/// One KeyPackage for each device named, or for every device in the conversation but the
/// caller's. Handed out once; a device with none left is listed as missing.
pub(crate) fn claim(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not hand out KeyPackages", |db| {
        let Some((auth, standing)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(device) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(members) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let mut targets: Vec<Device> = list_devices(db, &members)?.into_iter().filter(|d| !(d.server_user_id == me && d.device_id == device)).collect();
        if let Some(asked) = p.get("devices") {
            let Some(asked) = asked.as_array() else {
                reply(conn, ack, fail("invalid_payload", "devices has to be a list."));
                return Ok(());
            };
            let key = |s: &Value, d: &Value| format!("{}\u{0}{}", crate::js::string(s), crate::js::string(d));
            let wanted: Vec<String> = asked.iter().map(|d| key(d.get("serverUserId").unwrap_or(&Value::Null), d.get("deviceId").unwrap_or(&Value::Null))).collect();
            targets.retain(|d| wanted.contains(&format!("{}\u{0}{}", d.server_user_id, d.device_id)));
        }
        let more: Vec<Value> = targets.iter().skip(MAX_CLAIM_DEVICES).map(|d| json!({ "serverUserId": d.server_user_id, "deviceId": d.device_id })).collect();
        targets.truncate(MAX_CLAIM_DEVICES);
        let mut peers: Vec<&String> = Vec::new();
        for t in &targets {
            if t.server_user_id != me && !peers.contains(&&t.server_user_id) {
                peers.push(&t.server_user_id);
            }
        }
        if !peers.is_empty() {
            if let Some(refusal) = write_refusal(db, &me, &standing, &members)? {
                reply(conn, ack, refusal);
                return Ok(());
            }
            for peer in peers {
                let user = crate::db::members::user_by_server_id(db, peer)?;
                // As dm:open answers it, so a block reads the same as somebody who isn't there.
                if user.as_ref().is_none_or(|u| crate::dm::either_has_blocked(db, &auth.gryt_user_id, &u.gryt_user_id).unwrap_or(true)) {
                    reply(conn, ack, fail("unknown_member", "That person is not a member of this server"));
                    return Ok(());
                }
            }
        }
        let (mut key_packages, mut missing) = (Vec::new(), Vec::new());
        for d in &targets {
            match claim_key_package(db, &d.server_user_id, &d.device_id)? {
                Some((data, last_resort)) => {
                    let mut o = Map::new();
                    o.insert("serverUserId".into(), d.server_user_id.clone().into());
                    o.insert("deviceId".into(), d.device_id.clone().into());
                    o.insert("keyPackage".into(), binary(&data));
                    o.insert("lastResort".into(), last_resort.into());
                    key_packages.push(Value::Object(o));
                }
                None => missing.push(json!({ "serverUserId": d.server_user_id, "deviceId": d.device_id })),
            }
        }
        reply(conn, ack, json!({ "ok": true, "keyPackages": key_packages, "missing": missing, "more": more }));
        Ok(())
    });
}
