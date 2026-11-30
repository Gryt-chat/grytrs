use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use base64::Engine;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use sha2::Digest;

use crate::http::State;
use crate::socket::Conn;

pub(crate) const DEFAULT_RELAY: &str = "https://push.gryt.chat";
const QUIET_MS: i64 = 15_000;
const STALE_DAYS: i64 = 30;
const MAX_DEVICES: i64 = 10;
const MAX_IDS: usize = 2000;
const TITLE_MAX: usize = 64;
const BODY_MAX: usize = 140;

fn relay() -> Option<&'static str> {
    static R: OnceLock<Option<String>> = OnceLock::new();
    R.get_or_init(|| {
        let Ok(raw) = std::env::var("GRYT_PUSH_RELAY_URL") else { return Some(DEFAULT_RELAY.into()) };
        let value = crate::js::trim(&raw);
        if value.is_empty() || value.eq_ignore_ascii_case("off") {
            return None;
        }
        let parsed = url::Url::parse(value).ok().filter(|u| {
            let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1"));
            u.scheme() == "https" || (local && u.scheme() == "http")
        });
        match parsed {
            Some(u) => Some(format!("{}{}", u.origin().ascii_serialization(), u.path().trim_end_matches('/'))),
            None => {
                eprintln!("GRYT_PUSH_RELAY_URL \"{value}\" is not an https URL, so pushes are off");
                None
            }
        }
    })
    .as_deref()
}

fn shaped(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn capability_shape(s: &str) -> bool {
    s.strip_prefix("p_").is_some_and(|rest| shaped(rest, 43, 43))
}

pub(crate) struct Device {
    pub capability: String,
    pub muted: HashSet<String>,
    pub loud: HashSet<String>,
    pub everyone: bool,
    pub preview_key: Option<String>,
    pub mls_device_id: Option<String>,
}

fn ids(raw: &str) -> HashSet<String> {
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => HashSet::new(),
    }
}

fn devices(db: &Connection, server_user_id: &str) -> rusqlite::Result<Vec<Device>> {
    let cutoff = crate::time::iso(crate::time::now_ms() - STALE_DAYS * 86_400_000);
    db.execute("DELETE FROM push_devices WHERE server_user_id = ? AND updated_at < ?", [server_user_id, &cutoff])?;
    db.prepare("SELECT capability, muted, loud, everyone, preview_key, mls_device_id FROM push_devices WHERE server_user_id = ?")?
        .query_map([server_user_id], |r| {
            Ok(Device {
                capability: r.get(0)?,
                muted: ids(&r.get::<_, String>(1)?),
                loud: ids(&r.get::<_, String>(2)?),
                everyone: r.get::<_, Option<i64>>(3)? == Some(1),
                preview_key: r.get(4)?,
                mls_device_id: r.get(5)?,
            })
        })?
        .collect()
}

pub(crate) fn dm_preview_keys(db: &Connection, people: &[String]) -> rusqlite::Result<HashMap<String, (String, String)>> {
    if people.is_empty() {
        return Ok(HashMap::new());
    }
    let marks = vec!["?"; people.len()].join(", ");
    let sql = format!("SELECT mls_device_id, dm_preview_key, dm_preview_sig FROM push_devices WHERE server_user_id IN ({marks}) AND dm_preview_key IS NOT NULL ORDER BY updated_at");
    db.prepare(&sql)?.query_map(rusqlite::params_from_iter(people), |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect()
}

pub(crate) fn loud_accounts(db: &Connection, conversation_id: &str) -> rusqlite::Result<Vec<String>> {
    db.prepare("SELECT DISTINCT p.server_user_id AS id FROM push_devices p, json_each(p.loud) j WHERE j.value = ?")?
        .query_map([conversation_id], |r| r.get(0))?
        .collect()
}

pub(crate) struct Preview {
    pub title: String,
    pub subtitle: Option<String>,
    pub body: String,
    pub conversation_id: Option<String>,
    pub message_id: Option<String>,
    pub dm: bool,
}

fn clip(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max { text.into() } else { chars[..max - 1].iter().collect::<String>() + "…" }
}

pub(crate) fn message_preview(state: &State, db: &Connection, sender: Option<&str>, channel_id: Option<&str>, body: &str, conversation_id: &str, message_id: Option<&str>) -> Preview {
    let server = crate::db::members::server_config(db).ok().flatten().and_then(|c| c.display_name).filter(|n| !n.is_empty())
        .or_else(|| state.cfg.server_name.clone().filter(|n| !n.is_empty()))
        .unwrap_or("Gryt".into());
    let channel = channel_id.and_then(|id| crate::db::channels::list_channels(db).ok()?.into_iter().find(|c| c.channel_id == id).map(|c| c.name));
    Preview {
        title: sender.filter(|s| !s.is_empty()).unwrap_or("Someone").into(),
        subtitle: Some(channel.map_or(server.clone(), |c| format!("#{c} · {server}"))),
        body: body.into(),
        conversation_id: Some(conversation_id.into()),
        message_id: message_id.map(String::from),
        dm: channel_id.is_none(),
    }
}

fn seal(preview_key: &str, capability: &str, p: &Preview) -> Option<String> {
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let key = b64.decode(preview_key).ok().filter(|k| k.len() == 32)?;
    let mut plain = Map::new();
    plain.insert("t".into(), clip(&p.title, TITLE_MAX).into());
    if let Some(s) = p.subtitle.as_deref().filter(|s| !s.is_empty()) {
        plain.insert("s".into(), clip(s, TITLE_MAX).into());
    }
    plain.insert("b".into(), clip(&p.body, BODY_MAX).into());
    if let Some(o) = p.conversation_id.as_deref().filter(|o| !o.is_empty()) {
        plain.insert("o".into(), o.into());
    }
    if let Some(m) = p.message_id.as_deref().filter(|m| !m.is_empty()) {
        plain.insert("m".into(), m.into());
    }
    if p.dm {
        plain.insert("d".into(), 1.into());
    }
    let tag: String = sha2::Sha256::digest(capability.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let aad = format!("gryt-push-1|{}", &tag[..16]);
    let mut nonce = [0u8; 12];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(&key).ok()?;
    let sealed = cipher.encrypt(&nonce.into(), Payload { msg: Value::Object(plain).to_string().as_bytes(), aad: aad.as_bytes() }).ok()?;
    let mut out = vec![1u8];
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Some(b64.encode(out))
}

pub(crate) fn preview_text(markdown: Option<&str>, attachments: usize) -> String {
    let link = regex::Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap();
    let plain = link.replace_all(markdown.unwrap_or(""), "$1");
    let first = plain.split('\n').map(|l| l.split(crate::js::is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")).find(|l| !l.is_empty());
    match (first, attachments) {
        (Some(l), _) => clip(&l, BODY_MAX),
        (None, 1) => "Sent an attachment".into(),
        (None, n) if n > 1 => format!("Sent {n} attachments"),
        _ => "New message".into(),
    }
}

fn present(state: &State, server_user_id: &str) -> bool {
    state.clients.lock().unwrap().values().any(|c| c.server_user_id.as_deref() == Some(server_user_id) && !c.voice.is_afk && !c.app_in_background)
}

pub(crate) struct Push<'a> {
    pub kind: &'static str,
    pub conversation_id: &'a str,
    pub accept: &'a dyn Fn(&Device) -> bool,
    pub preview: Option<&'a dyn Fn() -> Preview>,
    pub even_if_present: bool,
    pub sealed_for: Option<&'a HashMap<String, String>>,
}

pub(crate) fn notify(state: &State, db: &Connection, people: &[String], push: &Push) {
    let Some(relay) = relay() else { return };
    let now = crate::time::now_ms();
    let mut built: Option<Option<Preview>> = None;
    let mut seen = HashSet::new();
    for sid in people.iter().filter(|s| seen.insert(s.as_str())) {
        if !push.even_if_present && present(state, sid) {
            continue;
        }
        let list = match devices(db, sid) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("listing push devices failed {e}");
                continue;
            }
        };
        for device in list {
            if device.muted.contains(push.conversation_id) || !(push.accept)(&device) {
                continue;
            }
            let key = format!("{}:{}", device.capability, push.conversation_id);
            {
                let mut last = state.push_sent.lock().unwrap();
                if now - last.get(&key).copied().unwrap_or(0) < QUIET_MS {
                    continue;
                }
                last.insert(key, now);
            }
            let from_sender = device.mls_device_id.as_ref().and_then(|d| push.sealed_for?.get(d)).cloned();
            let sealed = from_sender.or_else(|| match (&device.preview_key, push.preview) {
                (Some(k), Some(make)) => built.get_or_insert_with(|| Some(make())).as_ref().and_then(|p| seal(k, &device.capability, p)),
                _ => None,
            });
            let body = match sealed {
                Some(s) => json!({ "kind": push.kind, "preview": s }),
                None => json!({ "kind": push.kind }),
            };
            send(state, format!("{relay}/v1/push"), device.capability, body.to_string());
        }
    }
    let mut last = state.push_sent.lock().unwrap();
    if last.len() > 5_000 {
        last.retain(|_, at| now - *at < QUIET_MS);
    }
}

fn send(state: &State, url: String, capability: String, body: String) {
    let weak = state.this.get().cloned();
    tokio::spawn(async move {
        let auth = format!("Bearer {capability}");
        let reply = crate::fetch::post(&url, &[("authorization", &auth), ("content-type", "application/json")], &body, Duration::from_secs(5)).await;
        let Ok(r) = reply else { return };
        if r.status == 404 || r.status == 410 {
            let Some(state) = weak.and_then(|w| w.upgrade()) else { return };
            if let Some(db) = &state.db {
                let _ = db.lock().unwrap().execute("DELETE FROM push_devices WHERE capability = ?", [&capability]);
            }
        }
    });
}

pub(crate) fn enabled() -> bool {
    relay().is_some()
}

const REGISTER: crate::rate::Rule = crate::rate::Rule { limit: 20, window_ms: 60_000, ban_ms: None, score_per_action: 1.0, max_score: 12.0, score_decay_ms: 3_000 };

fn reply(conn: &Conn, ack: Option<u64>, v: Value) {
    if let Some(id) = ack {
        conn.ack(id, v);
    }
}

fn no(conn: &Conn, ack: Option<u64>, error: &str) {
    reply(conn, ack, json!({ "ok": false, "error": error }));
}

fn ids_from(v: Option<&Value>) -> Option<Vec<String>> {
    let Some(v) = v else { return Some(Vec::new()) };
    let list = v.as_array().filter(|a| a.len() <= MAX_IDS)?;
    let mut out: Vec<String> = Vec::new();
    for id in list {
        let s = id.as_str().filter(|s| !s.is_empty() && crate::js::len(s) <= 128)?;
        if !out.iter().any(|o| o == s) {
            out.push(s.into());
        }
    }
    Some(out)
}

pub(crate) fn register(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    if !enabled() {
        return no(conn, ack, "push_off");
    }
    if crate::rate::over(state, conn, "push:register", &REGISTER) {
        return no(conn, ack, "rate_limited");
    }
    let install = p.get("installId").and_then(Value::as_str).filter(|i| shaped(i, 8, 64));
    let capability = p.get("capability").and_then(Value::as_str).filter(|c| capability_shape(c));
    let (Some(install), Some(capability)) = (install, capability) else { return no(conn, ack, "invalid_payload") };
    let (muted, loud) = (ids_from(p.get("muted")), ids_from(p.get("all")));
    let everyone = p.get("everyone");
    let preview_key = p.get("previewKey");
    let (Some(muted), Some(loud)) = (muted, loud) else { return no(conn, ack, "invalid_payload") };
    if everyone.is_some_and(|e| !e.is_boolean()) || preview_key.is_some_and(|k| !k.as_str().is_some_and(|k| shaped(k, 43, 43))) {
        return no(conn, ack, "invalid_payload");
    }
    let text = |k: &str, min, max| p.get(k).and_then(Value::as_str).filter(|v| shaped(v, min, max));
    let dm_preview = match (text("mlsDeviceId", 1, 64), text("dmPreviewKey", 43, 43), text("dmPreviewSig", 86, 86)) {
        (Some(d), Some(k), Some(s)) => Some((d, k, s)),
        _ => None,
    };
    let Some(db) = &state.db else { return no(conn, ack, "failed") };
    let db = db.lock().unwrap();
    let saved = (|| -> rusqlite::Result<bool> {
        let Some(auth) = crate::send::require_auth(&db, state, conn, p, crate::time::now_ms())? else { return Ok(false) };
        let sid = auth.server_user_id.as_str();
        let loud: Vec<&String> = loud.iter().filter(|id| !muted.contains(id)).collect();
        let at = crate::time::iso_now();
        let own = match dm_preview {
            Some(d) => db.query_row("SELECT 1 FROM mls_devices WHERE server_user_id = ? AND device_id = ?", [sid, d.0], |_| Ok(())).optional()?.map(|_| d),
            None => None,
        };
        db.execute(
            "INSERT INTO push_devices (server_user_id, install_id, capability, muted, loud, everyone, preview_key, mls_device_id, dm_preview_key, dm_preview_sig, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(server_user_id, install_id) DO UPDATE SET capability = excluded.capability, muted = excluded.muted, loud = excluded.loud, everyone = excluded.everyone, preview_key = excluded.preview_key, mls_device_id = excluded.mls_device_id,
             dm_preview_key = excluded.dm_preview_key, dm_preview_sig = excluded.dm_preview_sig, updated_at = excluded.updated_at",
            params![sid, install, capability, json!(muted).to_string(), json!(loud).to_string(), i64::from(everyone == Some(&Value::Bool(true))), preview_key.and_then(Value::as_str), own.map(|d| d.0), own.map(|d| d.1), own.map(|d| d.2), at],
        )?;
        db.execute(
            "DELETE FROM push_devices WHERE server_user_id = ?1 AND install_id NOT IN (SELECT install_id FROM push_devices WHERE server_user_id = ?1 ORDER BY updated_at DESC, install_id LIMIT ?2)",
            params![sid, MAX_DEVICES],
        )?;
        Ok(true)
    })();
    match saved {
        Ok(true) => reply(conn, ack, json!({ "ok": true })),
        Ok(false) => no(conn, ack, "unauthorized"),
        Err(e) => {
            eprintln!("push:register failed {e}");
            no(conn, ack, "failed");
        }
    }
}

pub(crate) fn unregister(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    if crate::rate::over(state, conn, "push:unregister", &REGISTER) {
        return no(conn, ack, "rate_limited");
    }
    let Some(install) = p.get("installId").and_then(Value::as_str).filter(|i| shaped(i, 8, 64)) else { return no(conn, ack, "invalid_payload") };
    let Some(db) = &state.db else { return no(conn, ack, "failed") };
    let db = db.lock().unwrap();
    let done = (|| -> rusqlite::Result<bool> {
        let Some(auth) = crate::send::require_auth(&db, state, conn, p, crate::time::now_ms())? else { return Ok(false) };
        db.execute("DELETE FROM push_devices WHERE server_user_id = ? AND install_id = ?", [&auth.server_user_id, install])?;
        Ok(true)
    })();
    match done {
        Ok(true) => reply(conn, ack, json!({ "ok": true })),
        Ok(false) => no(conn, ack, "unauthorized"),
        Err(e) => {
            eprintln!("push:unregister failed {e}");
            no(conn, ack, "failed");
        }
    }
}

pub(crate) fn presence(state: &State, conn: &Conn, p: &Value) {
    if let (Some(c), Some(bg)) = (state.clients.lock().unwrap().get_mut(&conn.id), p.get("background").and_then(Value::as_bool)) {
        c.app_in_background = bg;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_preview_opens_with_the_key() {
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let key = [7u8; 32];
        let p = Preview { title: "Ada".into(), subtitle: Some("#general · Gryt".into()), body: "x".repeat(200), conversation_id: Some("general".into()), message_id: None, dm: false };
        let raw = b64.decode(seal(&b64.encode(key), "p_cap", &p).unwrap()).unwrap();
        assert_eq!(raw[0], 1);
        let tag: String = sha2::Sha256::digest(b"p_cap").iter().map(|b| format!("{b:02x}")).collect();
        let aad = format!("gryt-push-1|{}", &tag[..16]);
        let plain = aes_gcm::Aes256Gcm::new_from_slice(&key).unwrap().decrypt(&<[u8; 12]>::try_from(&raw[1..13]).unwrap().into(), Payload { msg: &raw[13..], aad: aad.as_bytes() }).unwrap();
        let v: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(v["t"], "Ada");
        assert_eq!(v["b"].as_str().unwrap().chars().count(), BODY_MAX);
        assert!(v.get("d").is_none() && v.get("m").is_none());
        assert!(capability_shape(&format!("p_{}", "a".repeat(43))) && !capability_shape("p_short"));
    }
}
