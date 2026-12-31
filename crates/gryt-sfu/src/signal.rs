use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use serde_json::{Value, json};

use crate::config::Config;
use crate::conn::{self, Conn, Ended, Read, Reader};
use crate::hub::Hub;
use crate::rooms::Manager;
use crate::udp::Udp;

pub struct Sfu {
    pub cfg: Config,
    pub rooms: Manager,
    pub audio: Arc<Hub>,
    pub video: Option<Arc<Hub>>,
    pub udp: Option<Arc<Udp>>,
    pub wt: Option<Arc<crate::wt::Wt>>,
    pub virtual_users: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

pub fn users_in(sfu: &Sfu, room_id: &str) -> std::collections::HashMap<String, String> {
    let mut users: std::collections::HashMap<String, String> = sfu.rooms.connections(room_id).into_iter().map(|(c, u, _)| (c, u)).collect();
    users.extend(sfu.virtual_users.lock().unwrap().iter().map(|(p, u)| (p.clone(), u.clone())));
    users
}

pub fn send_senders(sfu: &Sfu, event: &str, room_id: &str, senders: &std::collections::HashMap<String, u32>) {
    let conns = sfu.rooms.connections(room_id);
    let named = users_in(sfu, room_id);
    let users: std::collections::BTreeMap<String, &str> = senders.iter().filter_map(|(p, id)| named.get(p).map(|u| (id.to_string(), u.as_str()))).collect();
    let msg = json!({ "senders": users }).to_string();
    for (_, _, conn) in &conns {
        conn.send(event, msg.clone());
    }
    webrtc_audio_wanted(sfu, room_id, senders);
}

fn webrtc_audio_wanted(sfu: &Sfu, room_id: &str, senders: &std::collections::HashMap<String, u32>) {
    let conns = sfu.rooms.connections(room_id);
    let wanted = conns.iter().any(|(c, _, _)| !senders.contains_key(c));
    for (_, _, conn) in &conns {
        conn.send_json("webrtc_audio_wanted", &json!({ "wanted": wanted }));
    }
}

fn room_changed(sfu: &Sfu, room_id: &str) {
    // Counted here and not only by the sweep: a host that restarts this for an update asks first whether anybody is in a call.
    crate::metrics::PEERS.store(sfu.rooms.stats().1 as i64, Relaxed);
    if sfu.wt.is_some() {
        webrtc_audio_wanted(sfu, room_id, &sfu.audio.senders(room_id));
    }
}

fn client_id() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn envelope(raw: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let event = v.get("event").and_then(Value::as_str).unwrap_or_default().to_string();
    let data = v.get("data").and_then(Value::as_str).unwrap_or_default().to_string();
    Some((event, data))
}

fn decode(data: &str, strings: &[&str]) -> Option<Value> {
    match serde_json::from_str::<Value>(data).ok()? {
        Value::Null => Some(json!({})),
        Value::Object(o) => strings.iter().all(|k| o.get(*k).is_none_or(|v| v.is_string() || v.is_null())).then_some(Value::Object(o)),
        _ => None,
    }
}

fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub async fn connection(sfu: Arc<Sfu>, ws: conn::Stream, server: bool) {
    let (c, mut reader, writer) = conn::open(ws, client_id(), sfu.cfg.ping_interval, sfu.cfg.pong_timeout);
    crate::metrics::WEBSOCKETS.fetch_add(1, Relaxed);
    let ended = if server { control(&sfu, &c, &mut reader).await } else { client(&sfu, &c, &mut reader).await };
    if matches!(ended, Ended::Unresponsive) {
        crate::metrics::PING_TIMEOUTS.fetch_add(1, Relaxed);
    }
    crate::metrics::WEBSOCKETS.fetch_sub(1, Relaxed);
    conn::finish(&c, &reader, &ended);
    drop(c);
    let _ = writer.await;
    drop(reader);
}

async fn control(sfu: &Arc<Sfu>, c: &Conn, reader: &mut Reader) -> Ended {
    let mut virtuals = crate::virtual_voice::Set::default();
    let ended = loop {
        let raw = match reader.next().await {
            Read::Text(t) => t,
            Read::Binary(b) => {
                crate::virtual_voice::forward(sfu, &virtuals, &b);
                continue;
            }
            Read::Closed | Read::Failed => break Ended::Error,
            Read::TimedOut => break Ended::Unresponsive,
        };
        let Some((event, data)) = envelope(&raw) else { continue };
        let parsed = decode(&data, &["server_id", "server_password", "room_id", "user_id"]);
        let d = parsed.clone().unwrap_or(Value::Null);
        let (server_id, password, room_id, user_id) = (field(&d, "server_id"), field(&d, "server_password"), field(&d, "room_id"), field(&d, "user_id"));
        match event.as_str() {
            "server_register" => {
                if parsed.is_none() {
                    c.send("room_error", "Invalid registration data".into());
                    continue;
                }
                match sfu.rooms.register_server(server_id, password, room_id) {
                    Ok(()) => {
                        sfu.rooms.set_admitting(server_id, d["admits"] == true);
                        sfu.rooms.set_server_connection(server_id, c.clone());
                        c.send("room_joined", "Server registered successfully".into());
                    }
                    Err(e) => {
                        debug_log!("[WEBSOCKET] ❌ Server registration failed for {server_id}: {e}");
                        c.send("room_error", format!("Registration failed: {e}"));
                    }
                }
            }
            "disconnect_user" if sfu.rooms.server_owns_room(server_id, password, room_id) => sfu.rooms.disconnect_user(room_id, user_id),
            "user_admit" if sfu.rooms.server_owns_room(server_id, password, room_id) => sfu.rooms.admit(room_id, user_id),
            "user_audio_control" if sfu.rooms.server_owns_room(server_id, password, room_id) => sfu.rooms.set_deafened(room_id, user_id, d["is_deafened"] == true),
            "user_hidden_peers" if sfu.rooms.server_owns_room(server_id, password, room_id) => {
                let hidden = d["hidden"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                sfu.rooms.set_hidden(room_id, user_id, hidden);
            }
            "user_capabilities" if sfu.rooms.server_owns_room(server_id, password, room_id) => {
                let caps = d["capabilities"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                sfu.rooms.set_capabilities(room_id, user_id, caps);
                if let Some(video) = &sfu.video {
                    video.refresh_ceilings(room_id);
                }
            }
            "sync_request" if sfu.rooms.credentials_ok(server_id, password) => c.send_json("sync_response", &sfu.rooms.sync_rooms(server_id)),
            "virtual_voice_join" if parsed.is_some() && d.get("listen").is_none_or(|v| v.is_boolean() || v.is_null()) => crate::virtual_voice::join(sfu, c, &mut virtuals, &d),
            "virtual_voice_leave" if parsed.is_some() => crate::virtual_voice::leave(sfu, &mut virtuals, &crate::virtual_voice::peer_id(user_id)),
            _ => {}
        }
    };
    crate::virtual_voice::leave_all(sfu, &mut virtuals);
    ended
}

async fn client(sfu: &Sfu, c: &Conn, reader: &mut Reader) -> Ended {
    let raw = match reader.next().await {
        Read::Text(t) => t,
        Read::Binary(b) => String::from_utf8_lossy(&b).into_owned(),
        Read::TimedOut => return Ended::Unresponsive,
        Read::Closed | Read::Failed => return Ended::Error,
    };
    let Some((event, data)) = envelope(&raw) else { return Ended::Error };
    if event != "client_join" {
        c.send("room_error", "Expected client_join event".into());
        return Ended::Error;
    }
    let Some(join) = decode(&data, &["room_id", "server_id", "server_password", "user_token", "user_id"]) else {
        c.send("room_error", "Invalid join data".into());
        return Ended::Error;
    };
    let (room_id, user_id) = (field(&join, "room_id").to_string(), field(&join, "user_id").to_string());
    let claims = match sfu.rooms.validate_join(&room_id, field(&join, "server_id"), field(&join, "server_password"), field(&join, "user_token"), &user_id, now_ms()) {
        Ok(c) => c,
        Err(e) => {
            debug_log!("[WEBSOCKET] ❌ Client join validation failed for {}: {e}", c.id);
            c.send("room_error", format!("Join validation failed: {e}"));
            return Ended::Error;
        }
    };
    let max = sfu.cfg.max_peers;
    let current = sfu.rooms.total_peers();
    if max > 0 && current >= max {
        c.send("room_error", format!("Sorry, there are no seats left in this voice server ({current}/{max}). Try again later."));
        return Ended::Full;
    }
    let per_server = sfu.cfg.max_peers_per_server;
    let theirs = sfu.rooms.peers_of_server(field(&join, "server_id"));
    if per_server > 0 && theirs >= per_server {
        c.send("room_error", format!("Sorry, this server has no seats left on this voice server ({theirs}/{per_server}). Try again later."));
        return Ended::Full;
    }
    if let Err(e) = sfu.rooms.add_peer(&room_id, &c.id, &user_id, c.clone(), claims) {
        debug_log!("❌ Error adding peer {} to room {room_id}: {e}", c.id);
        c.send("room_error", "Failed to join room".into());
        return Ended::Error;
    }
    let mut joined = serde_json::Map::new();
    joined.insert("message".into(), "Successfully joined room".into());
    joined.insert("call_alone_timeout_seconds".into(), sfu.cfg.call_alone_timeout.as_secs().into());
    if sfu.cfg.max_ingest_kbps != 0 {
        joined.insert("max_ingest_kbps".into(), sfu.cfg.max_ingest_kbps.into());
    }
    if let Some(wt) = &sfu.wt {
        let mut offer = json!({ "urls": wt.urls("audio"), "certHash": wt.certs.current().map(|c| c.1).unwrap_or_default(), "ticket": wt.tickets.issue(&c.id, &room_id) });
        if let Some(udp) = &sfu.udp {
            offer["udp"] = udp.offer(&sfu.audio, &c.id, &room_id);
            // Native clients move to /audio-ws only on an SFU that answers their keep-alive.
            offer["udp"]["ws"] = true.into();
        }
        if let Some(video) = &sfu.video {
            // Go upgrades any path to signalling, so clients try /video-ws only when this says it's real.
            offer["video"] = json!({ "urls": wt.urls("video"), "ticket": wt.video_tickets.issue(&c.id, &room_id), "ws": true });
            if let Some(udp) = &sfu.udp {
                offer["video"]["udp"] = udp.offer(video, &c.id, &room_id);
            }
        }
        joined.insert("audio_transport".into(), offer);
    }
    c.send_json("room_joined", &Value::Object(joined));
    room_changed(sfu, &room_id);
    let mut last_still_here: Option<std::time::Instant> = None;
    let ended = loop {
        let raw = match reader.next().await {
            Read::Text(t) => t,
            Read::Binary(_) => continue,
            Read::Closed => break Ended::Normal,
            Read::Failed => break Ended::Error,
            Read::TimedOut => break Ended::Unresponsive,
        };
        let Some((event, _)) = envelope(&raw) else { continue };
        if event == "still_here" && last_still_here.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1)) {
            last_still_here = Some(std::time::Instant::now());
            sfu.rooms.still_here(&room_id);
        }
    };
    // Out of the room first, so a media join racing this cleanup is refused rather than left behind.
    sfu.rooms.remove_peer(&room_id, &c.id);
    if sfu.wt.is_some() {
        sfu.audio.drop_peer(&c.id);
        if let Some(video) = &sfu.video {
            video.drop_peer(&c.id);
        }
        if let Some(udp) = &sfu.udp {
            udp.forget(&c.id);
        }
    }
    room_changed(sfu, &room_id);
    ended
}

pub fn start_sweeps(sfu: &Arc<Sfu>) {
    let s = sfu.clone();
    tokio::spawn(async move {
        let mut t = tokio::time::interval_at(tokio::time::Instant::now() + std::time::Duration::from_secs(15), std::time::Duration::from_secs(15));
        loop {
            t.tick().await;
            let (rooms, peers) = s.rooms.stats();
            crate::metrics::ROOMS.store(rooms as i64, Relaxed);
            crate::metrics::PEERS.store(peers as i64, Relaxed);
            let now = std::time::Instant::now();
            let tracks: usize = [Some(&s.audio), s.video.as_ref()].into_iter().flatten().map(|h| h.active_tracks(now, std::time::Duration::from_secs(15))).sum();
            crate::metrics::TRACKS.store(tracks as i64, Relaxed);
        }
    });
    let s = sfu.clone();
    tokio::spawn(async move {
        let mut t = tokio::time::interval_at(tokio::time::Instant::now() + std::time::Duration::from_secs(300), std::time::Duration::from_secs(300));
        loop {
            t.tick().await;
            s.rooms.cleanup_empty(std::time::Duration::from_secs(30 * 60));
        }
    });
    let timeout = sfu.cfg.call_alone_timeout;
    if timeout.is_zero() {
        return log!("📴 Abandoned-call sweep off (SFU_CALL_ALONE_TIMEOUT=0)");
    }
    let s = sfu.clone();
    tokio::spawn(async move {
        let mut t = tokio::time::interval_at(tokio::time::Instant::now() + std::time::Duration::from_secs(15), std::time::Duration::from_secs(15));
        loop {
            t.tick().await;
            s.rooms.end_abandoned_calls(timeout);
        }
    });
}
