use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::auth::tokens::TokenPayload;
use crate::http::State;
use crate::message_requests::{Gate, Shown};
use crate::permissions::Standing;
use crate::socket::{Conn, binary, bytes};

pub const MLS_MAX_DEVICES: i64 = 100;
pub const MLS_MAX_KEY_PACKAGES: usize = 20;
const CLAIM_MARGIN: i64 = 60 * 60;
const MAX_KEY_PACKAGE_BYTES: usize = 16 * 1024;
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
    Ok(last_resort_package(db, sid, device)?.map(|d| (d, true)))
}

fn last_resort_package(db: &Connection, sid: &str, device: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    db.query_row(
        "SELECT data FROM mls_key_packages WHERE server_user_id = ? AND device_id = ? AND last_resort = 1 AND claimed_at IS NULL AND not_before <= ? AND not_after >= ?",
        params![sid, device, now_s(), now_s() + CLAIM_MARGIN],
        |r| r.get(0),
    )
    .optional()
}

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

fn write_refusal(state: &State, conn: &Conn, db: &Connection, sid: &str, standing: &Standing, members: &[String]) -> rusqlite::Result<Option<Value>> {
    if crate::db::members::server_config(db).ok().flatten().is_some_and(|c| !c.allow_dms) {
        return Ok(Some(fail("dms_disabled", "Direct messages are turned off on this server")));
    }
    if !standing.has("send_direct_messages") {
        let mut v = fail("forbidden", "You do not have permission to send direct messages here.");
        v["permission"] = "send_direct_messages".into();
        return Ok(Some(v));
    }
    Ok(gate_to(db, sid, members)?.refusal(crate::message_requests::takes_requests(state, conn)).map(not_ok))
}

fn gate_to(db: &Connection, sid: &str, members: &[String]) -> rusqlite::Result<Gate> {
    members.iter().find(|m| *m != sid).map_or(Ok(Gate::Open), |peer| crate::message_requests::gate(db, sid, peer))
}

fn not_ok(refusal: Value) -> Value {
    json!({ "ok": false, "error": refusal["error"], "message": refusal["message"] })
}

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

pub(crate) fn announce_devices(state: &State, db: &Connection, sid: &str) -> rusqlite::Result<()> {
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
        let keys = crate::push::dm_preview_keys(db, &members)?;
        let list: Vec<Value> = list_devices(db, &members)?
            .into_iter()
            .map(|d| {
                let mut v = json!({ "serverUserId": d.server_user_id, "deviceId": d.device_id });
                if let Some((key, sig)) = keys.get(&d.device_id) {
                    v["dmPreviewKey"] = key.clone().into();
                    v["dmPreviewSig"] = sig.clone().into();
                }
                v
            })
            .collect();
        reply(conn, ack, json!({ "ok": true, "devices": list }));
        Ok(())
    });
}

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
            if let Some(refusal) = write_refusal(state, conn, db, &me, &standing, &members)? {
                reply(conn, ack, refusal);
                return Ok(());
            }
            for peer in peers {
                let user = crate::db::members::user_by_server_id(db, peer)?;
                if user.as_ref().is_none_or(|u| crate::dm::either_has_blocked(db, &auth.gryt_user_id, &u.gryt_user_id).unwrap_or(true)) {
                    reply(conn, ack, fail("unknown_member", "That person is not a member of this server"));
                    return Ok(());
                }
            }
        }
        let (mut key_packages, mut missing) = (Vec::new(), Vec::new());
        // A stranger only gets the reusable one, so requests can't use up somebody's KeyPackages.
        let asking = gate_to(db, &me, &members)? == Gate::Request;
        for d in &targets {
            let claimed = if asking && d.server_user_id != me { last_resort_package(db, &d.server_user_id, &d.device_id)?.map(|k| (k, true)) } else { claim_key_package(db, &d.server_user_id, &d.device_id)? };
            match claimed {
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

const MAX_HANDSHAKE_BYTES: usize = 256 * 1024;
const SEALED_MAX_LENGTH: usize = 64 * 1024;
const MAX_LOG_PAGE: i64 = 10;
const MAX_SYNC_WELCOMES: usize = 9;
const MAX_ATTACHMENTS: usize = 50;
const DEFAULT_UPLOAD_MAX_BYTES: i64 = 25 * 1024 * 1024;
const DUPLICATE_WINDOW: i64 = 100;
const ADD_ASK_TTL_MS: i64 = 24 * 60 * 60_000;

fn group_id_ok(id: &str) -> bool {
    (2..=128).contains(&id.len()) && id.len() % 2 == 0 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone)]
struct Group {
    group_id: String,
    conversation_id: String,
    epoch: i64,
    head_seq: i64,
}

// When the group last changed: its head entry, or once the log is pruned, the message that carried it.
fn head_at(db: &Connection, g: &Group) -> rusqlite::Result<Option<String>> {
    let created: String = db.query_row("SELECT created_at FROM mls_groups WHERE group_id = ?", [&g.group_id], |r| r.get(0))?;
    if g.head_seq == 0 {
        return Ok(Some(created));
    }
    let log = db.query_row("SELECT created_at FROM mls_log WHERE group_id = ? AND seq = ?", params![g.group_id, g.head_seq], |r| r.get(0)).optional()?;
    if log.is_some() {
        return Ok(log);
    }
    db.query_row(
        "SELECT created_at FROM messages WHERE conversation_id = ? AND mls_seq = ? AND created_at >= ? ORDER BY created_at DESC LIMIT 1",
        params![g.conversation_id, g.head_seq, created],
        |r| r.get(0),
    )
    .optional()
}

impl Group {
    fn view(&self) -> Value {
        json!({ "conversationId": self.conversation_id, "groupId": self.group_id, "epoch": self.epoch, "headSeq": self.head_seq })
    }
}

fn group_where(db: &Connection, column: &str, value: &str) -> rusqlite::Result<Option<Group>> {
    db.query_row(&format!("SELECT group_id, conversation_id, epoch, head_seq FROM mls_groups WHERE {column} = ?"), [value], |r| {
        Ok(Group { group_id: r.get(0)?, conversation_id: r.get(1)?, epoch: r.get(2)?, head_seq: r.get(3)? })
    })
    .optional()
}

fn group_for(db: &Connection, conversation_id: &str) -> rusqlite::Result<Option<Group>> {
    group_where(db, "conversation_id", conversation_id)
}

fn insert_group(db: &Connection, group_id: &str, conversation_id: &str, by: &str) -> rusqlite::Result<Group> {
    db.execute(
        "INSERT INTO mls_groups (group_id, conversation_id, epoch, head_seq, created_by_server_user_id, created_at) VALUES (?, ?, 0, 0, ?, ?)",
        params![group_id, conversation_id, by, crate::time::iso_now()],
    )?;
    Ok(group_where(db, "group_id", group_id)?.expect("just inserted"))
}

fn group_info(db: &Connection, group_id: &str) -> rusqlite::Result<Option<(i64, Vec<u8>)>> {
    db.query_row("SELECT group_info_epoch, group_info FROM mls_groups WHERE group_id = ? AND group_info IS NOT NULL", [group_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

fn fail_with(error: &str, message: &str, extra: Value) -> Value {
    let mut v = fail(error, message);
    for (k, x) in extra.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    v
}

fn member_devices_for(db: &Connection, refs: &[String], members: &[String]) -> rusqlite::Result<Option<Vec<(String, String)>>> {
    let mut owners = Vec::new();
    for r in refs {
        let owner: Option<(String, String)> = db.query_row("SELECT server_user_id, device_id FROM mls_key_packages WHERE key_package_ref = ?", [r], |x| Ok((x.get(0)?, x.get(1)?))).optional()?;
        match owner {
            Some(o) if members.contains(&o.0) => owners.push(o),
            _ => return Ok(None),
        }
    }
    Ok(Some(owners))
}

struct Entry {
    group_id: String,
    seq: i64,
    kind: String,
    epoch: i64,
    sender: String,
    device: String,
    data: Vec<u8>,
    created_at: String,
}

impl Entry {
    fn view(&self, conversation_id: &str) -> Value {
        json!({
            "conversationId": conversation_id, "groupId": self.group_id, "seq": self.seq, "kind": self.kind, "epoch": self.epoch,
            "senderServerUserId": self.sender, "senderDeviceId": self.device, "data": binary(&self.data), "createdAt": self.created_at,
        })
    }
}

fn recent_duplicate(db: &Connection, g: &Group, data: &[u8]) -> rusqlite::Result<Option<(i64, i64, String)>> {
    db.query_row("SELECT seq, epoch, created_at FROM mls_log WHERE group_id = ? AND seq > ? AND data = ? LIMIT 1", params![g.group_id, g.head_seq - DUPLICATE_WINDOW, data], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })
    .optional()
}

fn insert_entry(db: &Connection, kind: &str, g: &Group, epoch: i64, sid: &str, device: &str, data: &[u8], seq: i64, at: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO mls_log (group_id, seq, kind, epoch, sender_server_user_id, sender_device_id, data, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![g.group_id, seq, kind, epoch, sid, device, data, at],
    )
    .map(drop)
}

fn fan_out(state: &State, db: &Connection, members: &[String], e: &Entry, conversation_id: &str) -> rusqlite::Result<()> {
    let mut audience = members.to_vec();
    if e.kind != "commit" {
        let blockers = crate::db::messages::blockers_of_sender(db, &e.sender)?;
        audience.retain(|id| *id == e.sender || !blockers.contains(id));
    }
    let view = e.view(conversation_id);
    for c in crate::message_requests::audience(state, db, conversation_id, sockets_of(state, &audience))? {
        c.emit("mls:message", view.clone());
    }
    Ok(())
}

pub(crate) fn group_create(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not create the group", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let Some(_) = dm_of(db, conn, ack, p.get("conversationId"), &auth.server_user_id)? else { return Ok(()) };
        let Some(group_id) = p.get("groupId").and_then(Value::as_str).filter(|g| group_id_ok(g)) else {
            reply(conn, ack, fail("invalid_group_id", "groupId has to be 1 to 64 bytes of lower-case hex."));
            return Ok(());
        };
        let conversation_id = p["conversationId"].as_str().unwrap();
        if let Some(existing) = group_for(db, conversation_id)? {
            reply(conn, ack, fail_with("group_exists", "This conversation already has a group.", json!({ "group": existing.view() })));
        } else if group_where(db, "group_id", group_id)?.is_some() {
            reply(conn, ack, fail("group_id_taken", "Pick another group id."));
        } else {
            let g = insert_group(db, group_id, conversation_id, &auth.server_user_id)?;
            reply(conn, ack, json!({ "ok": true, "group": g.view() }));
        }
        Ok(())
    });
}

pub(crate) fn group_replace(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not replace the group", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(_) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(members) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let Some(group_id) = p.get("groupId").and_then(Value::as_str).filter(|g| group_id_ok(g)) else {
            reply(conn, ack, fail("invalid_group_id", "groupId has to be 1 to 64 bytes of lower-case hex."));
            return Ok(());
        };
        let conversation_id = p["conversationId"].as_str().unwrap();
        let stale = |g: Option<&Group>| fail_with("stale_group", "That isn't this conversation's group anymore.", g.map_or(json!({}), |g| json!({ "group": g.view() })));
        let group = group_for(db, conversation_id)?;
        let Some(group) = group.filter(|g| p.get("oldGroupId").and_then(Value::as_str) == Some(g.group_id.as_str())) else {
            reply(conn, ack, stale(group_for(db, conversation_id)?.as_ref()));
            return Ok(());
        };
        let tree = group_info(db, &group.group_id)?.and_then(|(_, d)| crate::mls_wire::group_info_people(&d));
        let registered = list_devices(db, &members)?;
        let abandoned = match &tree {
            Some(t) => !t.devices.iter().any(|d| registered.iter().any(|r| &r.device_id == d)),
            None => head_at(db, &group)?.is_some_and(|at| registered.iter().all(|r| r.created_at > at)),
        };
        if !abandoned {
            reply(conn, ack, fail("not_abandoned", "Somebody in this group can still add devices."));
            return Ok(());
        }
        if group_where(db, "group_id", group_id)?.is_some() {
            reply(conn, ack, stale(Some(&group)));
            return Ok(());
        }
        crate::dm::drop_mls_group(db, conversation_id)?;
        let g = insert_group(db, group_id, conversation_id, &me)?;
        reply(conn, ack, json!({ "ok": true, "group": g.view() }));
        Ok(())
    });
}

pub(crate) fn commit(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not accept the commit", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(device) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(members) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let conversation_id = p["conversationId"].as_str().unwrap().to_string();
        let Some(group) = group_for(db, &conversation_id)? else {
            reply(conn, ack, fail("no_group", "This conversation has no group yet."));
            return Ok(());
        };
        let commit = bytes(&p["commit"]);
        let welcome_given = p.get("welcome").is_some_and(|w| !w.is_null());
        let welcome = if welcome_given { bytes(&p["welcome"]) } else { None };
        if commit.as_ref().is_none_or(|c| c.len() > MAX_HANDSHAKE_BYTES) || (welcome_given && welcome.as_ref().is_none_or(|w| w.len() > MAX_HANDSHAKE_BYTES)) {
            reply(conn, ack, fail("invalid_payload", "commit and welcome have to be binary and under 256 kB."));
            return Ok(());
        }
        let commit = commit.unwrap();
        let parsed = match crate::mls_wire::parse_group_message(&commit) {
            Ok(h) => h,
            Err(r) => {
                reply(conn, ack, fail(r.error, &r.message));
                return Ok(());
            }
        };
        if parsed.kind != "commit" {
            reply(conn, ack, fail("not_a_commit", "Send proposals and application messages with mls:send."));
            return Ok(());
        }
        if parsed.group_id != group.group_id {
            reply(conn, ack, fail_with("wrong_group", "That commit is for another group.", json!({ "group": group.view() })));
            return Ok(());
        }
        let Some(added) = member_devices_for(db, &parsed.added_refs, &members)? else {
            reply(conn, ack, fail("not_a_member_device", "A commit here can only add devices of people in the conversation."));
            return Ok(());
        };
        let own_add = !added.is_empty() && added.iter().all(|(sid, _)| *sid == me) && parsed.other_proposals == 0 && parsed.referenced_proposals == 0;
        if !own_add && let Some(r) = crate::rate::limited(state, conn, "mls:commit", &crate::rate::MLS_COMMIT) {
            reply(conn, ack, json!({ "ok": false, "error": "rate_limited", "message": r["message"], "retryAfterMs": r["retryAfterMs"] }));
            return Ok(());
        }
        if let Some((joiner, person)) = &parsed.joiner {
            if *joiner != device || welcome.is_some() {
                reply(conn, ack, fail("not_own_device", "A device joining by itself can only bring itself in, and makes no Welcome."));
                return Ok(());
            }
            let tree = group_info(db, &group.group_id)?.filter(|(e, _)| *e as u64 == parsed.epoch).and_then(|(_, d)| crate::mls_wire::group_info_people(&d));
            if !tree.is_some_and(|t| t.people.contains(person)) {
                reply(conn, ack, fail("not_in_group", "None of this person's devices is in the group any more, so a member has to add this one."));
                return Ok(());
            }
        }
        let mut welcomes: Vec<(String, String)> = Vec::new();
        if let Some(w) = &welcome {
            let recipients = match crate::mls_wire::parse_welcome(w) {
                Ok(r) => r,
                Err(r) => {
                    reply(conn, ack, fail(r.error, &r.message));
                    return Ok(());
                }
            };
            let Some(devices) = member_devices_for(db, &recipients, &members)? else {
                reply(conn, ack, fail("not_a_member_device", "That Welcome is for somebody outside the conversation."));
                return Ok(());
            };
            for d in devices {
                if !welcomes.contains(&d) {
                    welcomes.push(d);
                }
            }
        }
        if let Some((seq, epoch, _)) = recent_duplicate(db, &group, &commit)? {
            reply(conn, ack, json!({ "ok": true, "seq": seq, "epoch": epoch + 1 }));
            return Ok(());
        }
        if parsed.epoch as i64 != group.epoch {
            reply(conn, ack, fail_with("stale_epoch", "Another commit got there first. Fetch the log and try again.", json!({ "epoch": group.epoch, "headSeq": group.head_seq })));
            return Ok(());
        }
        if !crate::message_requests::has_room(db, &conversation_id, &group.group_id, &members, &me, commit.len() + welcome.as_ref().map_or(0, |w| w.len() * welcomes.len()))? {
            reply(conn, ack, too_full());
            return Ok(());
        }
        let at = crate::time::iso_now();
        let seq = group.head_seq + 1;
        let tx = db.unchecked_transaction()?;
        insert_entry(db, "commit", &group, parsed.epoch as i64, &me, &device, &commit, seq, &at)?;
        db.execute("UPDATE mls_groups SET epoch = ?, head_seq = ? WHERE group_id = ?", params![group.epoch + 1, seq, group.group_id])?;
        let mut ids = Vec::new();
        for (sid, dev) in &welcomes {
            let id = crate::db::members::random_uuid();
            db.execute(
                "INSERT INTO mls_welcomes (welcome_id, server_user_id, device_id, group_id, data, created_at) VALUES (?, ?, ?, ?, ?, ?)",
                params![id, sid, dev, group.group_id, welcome.as_ref().unwrap(), at],
            )?;
            ids.push(id);
        }
        tx.commit()?;
        let entry = Entry { group_id: group.group_id.clone(), seq, kind: "commit".into(), epoch: parsed.epoch as i64, sender: me.clone(), device: device.clone(), data: commit, created_at: at.clone() };
        fan_out(state, db, &members, &entry, &conversation_id)?;
        for ((sid, dev), id) in welcomes.iter().zip(&ids) {
            if let Some(asks) = state.add_asks.lock().unwrap().get_mut(&conversation_id) {
                asks.retain(|(d, _, _)| d != dev);
            }
            let w = json!({ "welcomeId": id, "conversationId": conversation_id, "groupId": group.group_id, "deviceId": dev, "data": binary(welcome.as_ref().unwrap()), "createdAt": at });
            for c in crate::message_requests::audience(state, db, &conversation_id, sockets_of(state, std::slice::from_ref(sid)))? {
                c.emit("mls:welcome", w.clone());
            }
        }
        reply(conn, ack, json!({ "ok": true, "seq": seq, "epoch": group.epoch + 1 }));
        Ok(())
    });
}

fn send_refusal(state: &State, conn: &Conn, db: &Connection, auth: &TokenPayload, standing: &Standing, conversation_id: &str, members: &[String], files: &[String]) -> rusqlite::Result<Option<Value>> {
    let me = auth.server_user_id.as_str();
    if let Some(user) = crate::db::members::user_by_server_id(db, me)?
        && let Some(mut m) = crate::moderation::text_mute_error(&user, crate::time::now_ms())
    {
        m.as_object_mut().unwrap().shift_insert(0, "ok".into(), false.into());
        return Ok(Some(m));
    }
    if !crate::permissions::may_in_channel(db, conversation_id, Some(me), "send_messages", Some(&auth.gryt_user_id)) {
        return Ok(Some(fail_with("forbidden", "You don't have permission to send messages on this server.", json!({ "permission": "send_messages" }))));
    }
    if let Some(r) = write_refusal(state, conn, db, me, standing, members)? {
        return Ok(Some(r));
    }
    if files.is_empty() {
        return Ok(None);
    }
    if files.len() > MAX_ATTACHMENTS {
        return Ok(Some(fail("too_many_attachments", &format!("A message can carry at most {MAX_ATTACHMENTS} files."))));
    }
    if !crate::permissions::may_in_channel(db, conversation_id, Some(me), "attach_files", Some(&auth.gryt_user_id)) {
        return Ok(Some(fail_with("forbidden", "You do not have permission to attach files here.", json!({ "permission": "attach_files" }))));
    }
    let max = crate::db::members::server_config(db).ok().flatten().and_then(|c| c.upload_max_bytes).unwrap_or(DEFAULT_UPLOAD_MAX_BYTES);
    for id in files {
        let row = crate::db::messages::file_row(db, id)?;
        let readable = row.is_some() && crate::files::read_verdict(db, id, Some(me), Some(&auth.gryt_user_id)) == crate::files::Verdict::Allowed;
        let Some(row) = row.filter(|_| readable) else { return Ok(Some(fail("attachment_not_found", &format!("Attachment not found: {id}")))) };
        if max > 0 && row.size.is_some_and(|n| n > max) {
            let name = row.original_name.filter(|n| !n.is_empty()).unwrap_or(id.clone());
            return Ok(Some(fail("attachment_too_large", &format!("File \"{name}\" is too large. Max {:.1}MB.", max as f64 / 1_048_576.0))));
        }
    }
    Ok(None)
}

fn write_placeholder(state: &State, db: &Connection, me: &str, members: &[String], conversation_id: &str, seq: i64, created_at: &str) -> rusqlite::Result<()> {
    let Some(sender) = crate::db::members::user_by_server_id(db, me)? else { return Ok(()) };
    let text = format!("[@{}](mention:{me}) sent an end-to-end encrypted message. Update Gryt to read it.", crate::system_messages::label(&sender.nickname));
    let message_id = crate::db::members::random_uuid();
    db.execute(
        "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, attachments, reactions, reply_to_message_id, thread_id, cards, text_fallback, sender_display_name, sender_avatar_file_id, mls_seq, mls_sender_server_id, poll, created_at) VALUES (?, ?, 'system', ?, NULL, NULL, NULL, NULL, NULL, NULL, 0, NULL, NULL, ?, ?, NULL, ?)",
        params![conversation_id, message_id, text, seq, me, created_at],
    )?;
    crate::message_cache::appended(state, db, conversation_id, &message_id);
    let blockers = crate::db::messages::blockers_of_sender(db, me)?;
    let mut audience: Vec<String> = members.iter().filter(|id| *id != me && !blockers.contains(*id)).cloned().collect();
    // Only an app that reads MLS hears of a request, and it doesn't need this.
    audience.retain(|id| crate::message_requests::shown(db, conversation_id, id).is_ok_and(|s| s == Shown::All));
    let mut msg = Map::new();
    for (k, v) in [
        ("conversation_id", json!(conversation_id)), ("sender_server_id", json!("system")), ("text", json!(text)), ("attachments", Value::Null),
        ("reactions", Value::Null), ("mls_placeholder", json!({ "seq": seq, "sender_server_id": me })), ("created_at", json!(created_at)),
        ("message_id", json!(message_id)), ("sender_nickname", json!("System")),
    ] {
        msg.insert(k.into(), v);
    }
    for c in sockets_of(state, &audience) {
        c.emit("chat:new", Value::Object(msg.clone()));
    }
    Ok(())
}

fn sealed_previews(raw: Option<&Value>) -> Option<std::collections::HashMap<String, String>> {
    let shaped = |v: &Value, min: usize, max: usize| v.as_str().filter(|s| (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).map(String::from);
    let list = raw?.as_array()?;
    Some(list.iter().take(64).filter_map(|e| Some((shaped(e.get("deviceId")?, 1, 64)?, shaped(e.get("blob")?, 40, 2048)?))).collect())
}

pub(crate) fn send(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    let timed_out = std::cell::Cell::new(false);
    run(state, conn, ack, "Could not send", |db| {
        let Some((auth, standing)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(device) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        if p.get("placeholder").is_some_and(|v| !v.is_boolean()) {
            reply(conn, ack, fail("invalid_payload", "placeholder has to be true or false."));
            return Ok(());
        }
        let mut files: Vec<String> = Vec::new();
        if let Some(raw) = p.get("attachmentIds") {
            let Some(list) = raw.as_array().filter(|a| a.iter().all(|id| id.as_str().is_some_and(|s| !s.is_empty() && crate::js::len(s) <= 128))) else {
                reply(conn, ack, fail("invalid_payload", "attachmentIds has to be a list of upload ids."));
                return Ok(());
            };
            for id in list.iter().filter_map(Value::as_str) {
                if !files.iter().any(|f| f == id) {
                    files.push(id.into());
                }
            }
        }
        let Some(members) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let conversation_id = p["conversationId"].as_str().unwrap().to_string();
        let Some(group) = group_for(db, &conversation_id)? else {
            reply(conn, ack, fail("no_group", "This conversation has no group yet."));
            return Ok(());
        };
        let Some(message) = bytes(&p["message"]).filter(|m| m.len() <= SEALED_MAX_LENGTH) else {
            reply(conn, ack, fail("invalid_payload", "message has to be binary and under 64 kB."));
            return Ok(());
        };
        let parsed = match crate::mls_wire::parse_group_message(&message) {
            Ok(h) => h,
            Err(r) => {
                reply(conn, ack, fail(r.error, &r.message));
                return Ok(());
            }
        };
        if parsed.kind == "commit" {
            reply(conn, ack, fail("use_commit", "Send commits with mls:commit, so they're ordered."));
            return Ok(());
        }
        if parsed.group_id != group.group_id {
            reply(conn, ack, fail_with("wrong_group", "That message is for another group.", json!({ "group": group.view() })));
            return Ok(());
        }
        if member_devices_for(db, &parsed.added_refs, &members)?.is_none() {
            reply(conn, ack, fail("not_a_member_device", "A proposal here can only add devices of people in the conversation."));
            return Ok(());
        }
        let application = parsed.kind == "application";
        if !application && !files.is_empty() {
            reply(conn, ack, fail("invalid_payload", "Only an application message can carry files."));
            return Ok(());
        }
        // Before the refusals: a resend whose answer got lost is already in, and may have used up a request.
        if let Some((seq, _, _)) = recent_duplicate(db, &group, &message)? {
            reply(conn, ack, json!({ "ok": true, "seq": seq }));
            return Ok(());
        }
        let mut was_empty = false;
        let gate = gate_to(db, &me, &members)?;
        if application {
            if let Some(r) = send_refusal(state, conn, db, &auth, &standing, &conversation_id, &members, &files)?.or_else(|| crate::message_requests::too_much(gate, 0, message.len(), files.len()).map(not_ok)) {
                reply(conn, ack, r);
                return Ok(());
            }
            was_empty = crate::dm::is_empty(db, &conversation_id)?;
            let Some(user) = crate::db::members::user_by_server_id(db, &me)? else {
                reply(conn, ack, fail("unknown_member", "User not found. Please rejoin."));
                return Ok(());
            };
            let recipients: Vec<String> = members.iter().filter(|m| **m != me).cloned().collect();
            let check = crate::spam::Send::Dm { conversation_id: conversation_id.clone(), recipients, size: message.len() as f64, new_conversation: was_empty, attachments: files.len() as f64 };
            let cfg = crate::db::members::server_config(db).ok().flatten();
            if let Some(until) = crate::send::dropped_as_spam(state, db, cfg.as_ref(), &user, &auth.gryt_user_id, &check, true, crate::time::now_ms())? {
                let mut r = crate::moderation::spam_refusal(until);
                r.as_object_mut().unwrap().shift_insert(0, "ok".into(), false.into());
                reply(conn, ack, r);
                timed_out.set(true);
                return Ok(());
            }
        }
        if parsed.epoch as i64 > group.epoch {
            reply(conn, ack, fail_with("future_epoch", "That epoch hasn't happened yet.", json!({ "epoch": group.epoch })));
            return Ok(());
        }
        if !crate::message_requests::has_room(db, &conversation_id, &group.group_id, &members, &me, message.len())? {
            reply(conn, ack, too_full());
            return Ok(());
        }
        let at = crate::time::iso_now();
        let seq = group.head_seq + 1;
        insert_entry(db, parsed.kind, &group, parsed.epoch as i64, &me, &device, &message, seq, &at)?;
        db.execute("UPDATE mls_groups SET head_seq = ? WHERE group_id = ?", params![seq, group.group_id])?;
        for f in &files {
            db.execute("INSERT OR IGNORE INTO mls_attachments (file_id, group_id, seq) VALUES (?, ?, ?)", params![f, group.group_id, seq])?;
        }
        if application {
            crate::dm::touch(db, &conversation_id, &at)?;
            if !crate::message_requests::written(state, db, &conversation_id, &me, &members, gate)? && was_empty {
                crate::send::announce_conversation(state, db, &conversation_id, &members);
            }
        }
        let entry = Entry { group_id: group.group_id.clone(), seq, kind: parsed.kind.into(), epoch: parsed.epoch as i64, sender: me.clone(), device, data: message, created_at: at.clone() };
        fan_out(state, db, &members, &entry, &conversation_id)?;
        if application && p.get("placeholder") != Some(&Value::Bool(false)) {
            match crate::db::messages::blockers_of_sender(db, &me) {
                Ok(_) if gate == Gate::Request => {}
                Ok(blockers) => {
                    let to: Vec<String> = members.iter().filter(|m| **m != me && !blockers.contains(*m)).cloned().collect();
                    let nickname = crate::db::members::user_by_server_id(db, &me).ok().flatten().map(|u| u.nickname);
                    let preview = || crate::push::message_preview(state, db, nickname.as_deref(), None, "New direct message", &conversation_id, None);
                    let sealed = sealed_previews(p.get("previews"));
                    crate::push::notify(state, db, &to, &crate::push::Push { kind: "dm", conversation_id: &conversation_id, accept: &|_| true, preview: Some(&preview), even_if_present: false, sealed_for: sealed.as_ref() });
                }
                Err(e) => eprintln!("mls push failed {conversation_id} {e}"),
            }
            if let Err(e) = write_placeholder(state, db, &me, &members, &conversation_id, seq, &at) {
                eprintln!("mls placeholder failed {conversation_id} {e}");
            }
        }
        reply(conn, ack, json!({ "ok": true, "seq": seq }));
        Ok(())
    });
    if timed_out.get() {
        crate::members::announce(state);
    }
}

fn too_full() -> Value {
    fail("request_too_long", "That's too much before they've accepted your message.")
}

// The Welcomes one person's devices haven't taken in a conversation, as they're pushed.
pub(crate) fn welcomes(db: &Connection, sid: &str, conversation_id: &str) -> rusqlite::Result<Vec<Value>> {
    db.prepare("SELECT w.welcome_id, w.group_id, w.device_id, w.data, w.created_at FROM mls_welcomes w JOIN mls_groups g ON g.group_id = w.group_id WHERE w.server_user_id = ? AND g.conversation_id = ?")?
        .query_map([sid, conversation_id], |r| {
            Ok(json!({
                "welcomeId": r.get::<_, String>(0)?, "conversationId": conversation_id, "groupId": r.get::<_, String>(1)?,
                "deviceId": r.get::<_, String>(2)?, "data": binary(&r.get::<_, Vec<u8>>(3)?), "createdAt": r.get::<_, String>(4)?,
            }))
        })?
        .collect()
}

pub(crate) fn log_fetch(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not read the log", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(_) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let Some(after) = p.get("after").and_then(Value::as_f64).filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= 9_007_199_254_740_991.0).map(|n| n as i64) else {
            reply(conn, ack, fail("invalid_payload", "after has to be a seq, 0 for the start."));
            return Ok(());
        };
        let limit = p.get("limit").and_then(Value::as_f64).filter(|n| *n >= 1.0).map_or(MAX_LOG_PAGE, |n| (n.floor() as i64).min(MAX_LOG_PAGE));
        let conversation_id = p["conversationId"].as_str().unwrap();
        let Some(group) = group_for(db, conversation_id)? else {
            reply(conn, ack, json!({ "ok": true, "group": null, "entries": [], "nextCursor": after, "hasMore": false, "gap": false }));
            return Ok(());
        };
        let mut stmt = db.prepare("SELECT group_id, seq, kind, epoch, sender_server_user_id, sender_device_id, data, created_at FROM mls_log WHERE group_id = ? AND seq > ? ORDER BY seq LIMIT ?")?;
        let rows: Vec<Entry> = stmt
            .query_map(params![group.group_id, after, limit + 1], |r| {
                Ok(Entry { group_id: r.get(0)?, seq: r.get(1)?, kind: r.get(2)?, epoch: r.get(3)?, sender: r.get(4)?, device: r.get(5)?, data: r.get(6)?, created_at: r.get(7)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let has_more = rows.len() as i64 > limit;
        let page = &rows[..rows.len().min(limit as usize)];
        let blocked = crate::db::messages::blocked_server_ids_for(db, &me)?;
        let entries: Vec<Value> = page.iter().filter(|e| e.kind == "commit" || !blocked.contains(&e.sender)).map(|e| e.view(conversation_id)).collect();
        let oldest: Option<i64> = db.query_row("SELECT MIN(seq) AS s FROM mls_log WHERE group_id = ?", [&group.group_id], |r| r.get(0))?;
        let gap = after < group.head_seq && oldest.is_none_or(|o| o > after + 1);
        let next = page.last().map_or(if gap { after.max(group.head_seq) } else { after }, |e| e.seq);
        reply(conn, ack, json!({ "ok": true, "group": group.view(), "entries": entries, "nextCursor": next, "hasMore": has_more, "gap": gap }));
        Ok(())
    });
}

fn open_add_asks(state: &State, conversation_id: &str) -> Vec<(String, String)> {
    let mut all = state.add_asks.lock().unwrap();
    let Some(asks) = all.get_mut(conversation_id) else { return Vec::new() };
    let now = crate::time::now_ms();
    asks.retain(|(_, _, at)| now - at <= ADD_ASK_TTL_MS);
    let out = asks.iter().map(|(d, s, _)| (s.clone(), d.clone())).collect();
    if asks.is_empty() {
        all.remove(conversation_id);
    }
    out
}

fn groups_for_member(db: &Connection, sid: &str) -> rusqlite::Result<Vec<(Group, Option<i64>)>> {
    let mut stmt = db.prepare(
        "SELECT g.group_id, g.conversation_id, g.epoch, g.head_seq, (SELECT MIN(seq) FROM mls_log l WHERE l.group_id = g.group_id) AS oldest_seq
           FROM mls_groups g JOIN conversation_members m ON m.conversation_id = g.conversation_id WHERE m.server_user_id = ?",
    )?;
    stmt.query_map([sid], |r| Ok((Group { group_id: r.get(0)?, conversation_id: r.get(1)?, epoch: r.get(2)?, head_seq: r.get(3)? }, r.get(4)?)))?.collect()
}

pub(crate) fn sync(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not sync", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(device) = own_device(db, conn, ack, &me, &p["deviceId"], false)? else { return Ok(()) };
        let registered = is_device(db, &me, &device)?;
        if registered {
            touch_device(db, &me, &device)?;
        }
        let asks = crate::message_requests::takes_requests(state, conn);
        let hidden = |conversation_id: &str| crate::message_requests::shown(db, conversation_id, &me).map(|s| s == Shown::Nobody || (s == Shown::Asking && !asks));
        let mut waiting: Vec<Value> = if registered {
            let mut stmt = db.prepare(
                "SELECT w.welcome_id, w.group_id, g.conversation_id, w.device_id, w.data, w.created_at FROM mls_welcomes w LEFT JOIN mls_groups g ON g.group_id = w.group_id
                 WHERE w.server_user_id = ? AND w.device_id = ? ORDER BY w.created_at, w.rowid",
            )?;
            stmt.query_map([&me, &device], |r| {
                Ok(json!({
                    "welcomeId": r.get::<_, String>(0)?, "groupId": r.get::<_, String>(1)?, "conversationId": r.get::<_, Option<String>>(2)?,
                    "deviceId": r.get::<_, String>(3)?, "data": binary(&r.get::<_, Vec<u8>>(4)?), "createdAt": r.get::<_, String>(5)?,
                }))
            })?
            .collect::<rusqlite::Result<_>>()?
        } else {
            Vec::new()
        };
        let mut groups: Vec<Value> = Vec::new();
        for (g, oldest) in groups_for_member(db, &me)? {
            if hidden(&g.conversation_id)? {
                waiting.retain(|w| w["conversationId"] != g.conversation_id.as_str());
                continue;
            }
            let mut v = g.view();
            v["oldestSeq"] = oldest.into();
            groups.push(v);
        }
        let (unclaimed, last_resort) = count_key_packages(db, &me, &device)?;
        reply(conn, ack, json!({
            "ok": true, "registered": registered, "groups": groups, "welcomes": waiting.iter().take(MAX_SYNC_WELCOMES).collect::<Vec<_>>(),
            "moreWelcomes": waiting.len() > MAX_SYNC_WELCOMES, "keyPackages": { "unclaimed": unclaimed, "lastResort": last_resort, "target": MLS_MAX_KEY_PACKAGES },
        }));
        if registered {
            for (g, _) in groups_for_member(db, &me)? {
                for (sid, dev) in open_add_asks(state, &g.conversation_id) {
                    if dev != device {
                        conn.emit("mls:add:requested", json!({ "conversationId": g.conversation_id, "serverUserId": sid, "deviceId": dev }));
                    }
                }
            }
        }
        Ok(())
    });
}

pub(crate) fn add_request(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not ask to be added", |db| {
        let Some((auth, standing)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(device) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(members) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        if let Some(r) = write_refusal(state, conn, db, &me, &standing, &members)? {
            reply(conn, ack, r);
            return Ok(());
        }
        let conversation_id = p["conversationId"].as_str().unwrap().to_string();
        if group_for(db, &conversation_id)?.is_none() {
            reply(conn, ack, fail("no_group", "This conversation has no group yet."));
            return Ok(());
        }
        reply(conn, ack, json!({ "ok": true }));
        {
            let mut all = state.add_asks.lock().unwrap();
            let asks = all.entry(conversation_id.clone()).or_default();
            let at = crate::time::now_ms();
            match asks.iter_mut().find(|(d, _, _)| *d == device) {
                Some(a) => *a = (device.clone(), me.clone(), at),
                None => asks.push((device.clone(), me.clone(), at)),
            }
        }
        for c in crate::message_requests::audience(state, db, &conversation_id, sockets_of(state, &members))? {
            c.emit("mls:add:requested", json!({ "conversationId": conversation_id, "serverUserId": me, "deviceId": device }));
        }
        Ok(())
    });
}

pub(crate) fn group_info_put(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not store the GroupInfo", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(_) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(_) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let group = group_for(db, p["conversationId"].as_str().unwrap())?;
        let info = bytes(&p["groupInfo"]).filter(|b| b.len() <= MAX_HANDSHAKE_BYTES);
        let (Some(group), Some(info)) = (group.clone(), info) else {
            reply(conn, ack, if group.is_some() { fail("invalid_payload", "groupInfo has to be binary and under 256 kB.") } else { fail("no_group", "This conversation has no group yet.") });
            return Ok(());
        };
        let (id, epoch) = match crate::mls_wire::parse_group_info(&info) {
            Ok(x) => x,
            Err(r) => {
                reply(conn, ack, fail(r.error, &r.message));
                return Ok(());
            }
        };
        let stored = id == group.group_id
            && db.execute("UPDATE mls_groups SET group_info = ?, group_info_epoch = ? WHERE group_id = ? AND epoch = ?", params![info, epoch as i64, group.group_id, epoch as i64])? > 0;
        if !stored {
            reply(conn, ack, fail_with("stale_epoch", "That GroupInfo isn't for this group's current epoch.", json!({ "group": group.view() })));
            return Ok(());
        }
        reply(conn, ack, json!({ "ok": true }));
        Ok(())
    });
}

pub(crate) fn group_info_get(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not read the GroupInfo", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(_) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(_) = dm_of(db, conn, ack, p.get("conversationId"), &me)? else { return Ok(()) };
        let group = group_for(db, p["conversationId"].as_str().unwrap())?;
        let info = group.as_ref().map(|g| group_info(db, &g.group_id)).transpose()?.flatten();
        match (&group, info) {
            (Some(g), Some((epoch, data))) if epoch == g.epoch => reply(conn, ack, json!({ "ok": true, "epoch": epoch, "groupInfo": binary(&data) })),
            _ => reply(conn, ack, fail(if group.is_some() { "no_group_info" } else { "no_group" }, "There's nothing to join from yet.")),
        }
        Ok(())
    });
}

pub(crate) fn welcome_ack(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    run(state, conn, ack, "Could not delete the Welcomes", |db| {
        let Some((auth, _)) = begin(state, db, conn, p, ack)? else { return Ok(()) };
        let me = auth.server_user_id.clone();
        let Some(device) = own_device(db, conn, ack, &me, &p["deviceId"], true)? else { return Ok(()) };
        let Some(ids) = p.get("welcomeIds").and_then(Value::as_array).filter(|a| a.len() <= 100) else {
            reply(conn, ack, fail("invalid_payload", "welcomeIds has to be a list of up to 100."));
            return Ok(());
        };
        let mut deleted = 0;
        for id in ids.iter().filter_map(Value::as_str) {
            deleted += db.execute("DELETE FROM mls_welcomes WHERE welcome_id = ? AND server_user_id = ? AND device_id = ?", [id, &me, &device])?;
        }
        reply(conn, ack, json!({ "ok": true, "deleted": deleted }));
        Ok(())
    });
}

#[test]
fn a_pruned_head_falls_back_to_the_message_that_carried_it() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("db/schema.sql")).unwrap();
    db.execute("INSERT INTO mls_groups (group_id, conversation_id, epoch, head_seq, created_by_server_user_id, created_at) VALUES ('g', 'dm_a_b', 3, 0, 'a', '2026-01-01T00:00:00.000Z')", []).unwrap();
    let mut g = Group { group_id: "g".into(), conversation_id: "dm_a_b".into(), epoch: 3, head_seq: 0 };
    assert_eq!(head_at(&db, &g).unwrap().as_deref(), Some("2026-01-01T00:00:00.000Z"));
    g.head_seq = 7;
    assert_eq!(head_at(&db, &g).unwrap(), None);
    db.execute(concat!("INSERT INTO ", "messages (conversation_id, message_id, sender_server_id, text, text_fallback, mls_seq, created_at) VALUES ('dm_a_b', 'm', 'system', '', 0, 7, '2026-02-01T00:00:00.000Z')"), []).unwrap();
    assert_eq!(head_at(&db, &g).unwrap().as_deref(), Some("2026-02-01T00:00:00.000Z"));
}
