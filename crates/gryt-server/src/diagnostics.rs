//! `diagnostics.ts`, `server:version:check` and `voiceLatency.ts`.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::http::State;
use crate::reports::auth_with;
use crate::socket::Conn;

static STARTED: OnceLock<Instant> = OnceLock::new();

/// `process.uptime()` counts from here.
pub(crate) fn mark_start() {
    STARTED.get_or_init(Instant::now);
}

/// `Math.round(n * 10) / 10` for a number, null for anything else.
fn tenth(v: &Value) -> Value {
    match v.as_f64() {
        Some(n) => {
            let r = (n * 10.0 + 0.5).floor() / 10.0;
            if r.fract() == 0.0 && r.abs() < 9.0e15 { json!(r as i64) } else { json!(r) }
        }
        None => Value::Null,
    }
}

/// `voice:latency:report`: kept on the client for diagnostics, and shown to the rest of the call.
pub(crate) fn latency(state: &State, conn: &Conn, p: &Value) {
    // `typeof payload === "object"`, which an array passes.
    if !p.is_object() && !p.is_array() {
        return;
    }
    let stats = json!({
        "estimatedOneWayMs": tenth(&p["estimatedOneWayMs"]), "networkRttMs": tenth(&p["networkRttMs"]), "jitterMs": tenth(&p["jitterMs"]),
        "codec": p["codec"].as_str(), "bitrateKbps": tenth(&p["bitrateKbps"]),
    });
    let channel = {
        let mut clients = state.clients.lock().unwrap();
        let Some(c) = clients.get_mut(&conn.id).filter(|c| c.voice.has_joined_channel) else { return };
        c.latency = Some(stats.clone());
        c.voice.voice_channel_id.clone()
    };
    let update = json!({ "clientId": conn.id, "latency": stats });
    let clients = state.clients.lock().unwrap();
    let mut peers: Vec<Conn> = state
        .sockets
        .lock()
        .unwrap()
        .values()
        .filter(|s| s.id != conn.id && clients.get(&s.id).is_some_and(|c| c.voice.has_joined_channel && c.voice.voice_channel_id == channel))
        .cloned()
        .collect();
    drop(clients);
    peers.sort_by_key(|c| c.seq);
    for s in peers {
        s.emit("voice:latency:update", update.clone());
    }
}

/// `diagnostics:ping`: the server's clock, for the client to measure the round trip against.
pub(crate) fn ping(conn: &Conn, p: &Value) {
    if let Some(t0) = p.get("t0").filter(|t| t.is_number()) {
        conn.emit("diagnostics:pong", json!({ "t0": t0, "serverNow": crate::time::now_ms() }));
    }
}

/// `presence:heartbeat`: a socket that isn't a member any more is told so it can rejoin.
pub(crate) fn heartbeat(state: &State, conn: &Conn) {
    let member = state.clients.lock().unwrap().get(&conn.id).is_some_and(|c| c.server_user_id.as_deref().is_some_and(|s| !s.is_empty() && !s.starts_with("temp_")));
    if !member {
        return conn.emit_args("presence:stale", Vec::new());
    }
    crate::members::sync_all_clients(state);
    crate::members::broadcast_member_list(state);
}

/// Only the `gryt_sfu_*` series, summed over their labels.
fn sfu_metrics(text: &str) -> Value {
    let mut out = Map::new();
    for line in text.split('\n') {
        let Some(rest) = line.strip_prefix("gryt_sfu_") else { continue };
        let name_len = rest.bytes().take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_').count();
        if name_len == 0 {
            continue;
        }
        let (name, mut tail) = (format!("gryt_sfu_{}", &rest[..name_len]), &rest[name_len..]);
        if tail.starts_with('{') {
            let Some(end) = tail.find('}') else { continue };
            tail = &tail[end + 1..];
        }
        if !tail.starts_with([' ', '\t']) {
            continue;
        }
        let Some(value) = tail.split_whitespace().next() else { continue };
        let Some(n) = value.parse::<f64>().ok().filter(|n| n.is_finite()) else { continue };
        let sum = out.get(&name).and_then(Value::as_f64).unwrap_or(0.0) + n;
        out.insert(name, json!(sum));
    }
    Value::Object(out)
}

/// `SFU_METRICS_URL`, or the SFU's default metrics port on the host `SFU_WS_HOST` names.
fn metrics_url() -> Option<String> {
    if let Ok(u) = std::env::var("SFU_METRICS_URL").map(|u| u.trim().to_string()).as_deref()
        && !u.is_empty()
    {
        return Some(u.to_string());
    }
    let host = url::Url::parse(&std::env::var("SFU_WS_HOST").ok()?).ok()?.host_str()?.to_string();
    Some(format!("http://{host}:9091/metrics"))
}

pub(crate) fn diagnostics(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let allowed = auth_with(state, &db.lock().unwrap(), conn, p, Some("view_diagnostics"));
    if !matches!(allowed, Ok(Some(_))) {
        return;
    }
    let mut rooms: Vec<(String, Vec<Value>)> = Vec::new();
    let mut online = 0;
    {
        let clients = state.clients.lock().unwrap();
        let mut list: Vec<&crate::http::Client> = clients.values().collect();
        list.sort_by_key(|c| c.seq);
        for c in list {
            if c.server_user_id.as_deref().is_none_or(|s| s.is_empty() || s.starts_with("temp_")) {
                continue;
            }
            online += 1;
            let v = &c.voice;
            if !v.has_joined_channel || v.voice_channel_id.is_empty() {
                continue;
            }
            // TS has no `screenShares` until a share starts, so the flag answers until then.
            let shares = if v.screen_shares.is_empty() { usize::from(v.screen_share_enabled) } else { v.screen_shares.len() };
            let member = json!({
                "nickname": c.nickname, "muted": v.is_muted, "deafened": v.is_deafened, "serverMuted": c.is_server_muted,
                "camera": v.camera_enabled, "screenShares": shares, "latency": c.latency,
            });
            match rooms.iter_mut().find(|(id, _)| *id == v.voice_channel_id) {
                Some((_, m)) => m.push(member),
                None => rooms.push((v.voice_channel_id.clone(), vec![member])),
            }
        }
    }
    let sfu = state.sfu.get().map(|s| s.status());
    let conn = conn.clone();
    tokio::spawn(async move {
        let metrics = match metrics_url() {
            Some(u) => crate::fetch::get(&u, &[], Duration::from_secs(2)).await.ok().filter(|r| r.ok()).map(|r| sfu_metrics(&r.body)),
            None => None,
        };
        conn.emit("server:diagnostics", json!({
            "serverVersion": std::env::var("SERVER_VERSION").ok().filter(|v| !v.is_empty()).unwrap_or("0.0.0".into()),
            "uptimeSeconds": STARTED.get().map_or(0, |s| (s.elapsed().as_secs_f64() + 0.5) as u64),
            "online": online, "sfu": sfu, "sfuMetrics": metrics,
            "voice": rooms.into_iter().map(|(channel_id, members)| json!({ "channelId": channel_id, "members": members })).collect::<Vec<_>>(),
        }));
    });
}

pub(crate) fn version_check(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    if !matches!(auth_with(state, &db.lock().unwrap(), conn, p, Some("view_server_status")), Ok(Some(_))) {
        return;
    }
    let conn = conn.clone();
    tokio::spawn(async move { conn.emit("server:version:status", crate::version::status().await) });
}

#[cfg(test)]
mod tests {
    #[test]
    fn sfu_metrics_keep_only_gryt_series() {
        let text = "# HELP x\ngryt_sfu_peers 3\ngryt_sfu_rooms{kind=\"a\"} 2\ngryt_sfu_rooms{kind=\"b\"} 1.5\ngo_goroutines 40\ngryt_sfu_bad NaN\ngryt_sfu_x{a=\"1\"}2\n";
        assert_eq!(super::sfu_metrics(text), serde_json::json!({ "gryt_sfu_peers": 3.0, "gryt_sfu_rooms": 3.5 }));
    }
}
