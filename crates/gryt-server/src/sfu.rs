//! The server's control connection to the SFU: `sfu/client.ts`, `clientRooms.ts` and
//! `clientToken.ts`. Media never passes through here, apart from the Discord bridge's virtual
//! voice members; rooms, audio state and join tokens do.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use crate::http::State;

pub const CAP_SPEAK: &str = "speak";
pub const CAP_SHARE_VIDEO: &str = "share_video";
pub const CAP_SHARE_SCREEN: &str = "share_screen";
pub const CAP_VIDEO_CHECKED: &str = "video_checked";
const TOKEN_TTL_MS: i64 = 5 * 60 * 1000;
const RECONNECT_DELAY: Duration = Duration::from_secs(10);

fn sealed(secret: &str, payload: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(payload.as_bytes());
    format!("{}.{}", crate::auth::jws::b64url(payload.as_bytes()), crate::auth::jws::b64url(&mac.finalize().into_bytes()))
}

/// `signClientTokenV2`. Fixed by `internal/auth/clienttoken.go` in the SFU, which pins the same vectors.
pub fn sign_client_token(secret: &str, user_id: &str, room_id: &str, expires_at_ms: i64, nonce: &str, capabilities: &[&str]) -> String {
    format!("v2.{}", sealed(secret, &format!("{user_id}|{room_id}|{expires_at_ms}|{nonce}|{}", capabilities.join(","))))
}

#[derive(Clone)]
pub struct Tracked {
    pub room_id: String,
}

pub struct Sfu {
    server_id: String,
    secret: String,
    host: Mutex<String>,
    out: Mutex<Option<mpsc::UnboundedSender<Message>>>,
    registered: Mutex<HashSet<String>>,
    to_reregister: Mutex<HashSet<String>>,
    active: Mutex<HashMap<String, Tracked>>,
    /// `getConnectionStatus` reads these: healthy until a connection fails, attempts since the last open.
    healthy: std::sync::atomic::AtomicBool,
    reconnect_attempts: std::sync::atomic::AtomicU64,
    /// Voice members this server speaks for, as (user, room, listen) in the order added; the SFU
    /// drops them with the connection, so they're added again on reconnect.
    virtual_peers: Mutex<Vec<(String, String, bool)>>,
    on_virtual_audio: Mutex<Option<VirtualAudio>>,
}

/// The room's audio for a member that joined with `listen`: the listener, whose voice by user id, then the datagram.
pub type VirtualAudio = Arc<dyn Fn(&str, &str, &[u8]) + Send + Sync>;

/// `buildWebSocketUrl`: wss unless told otherwise, and always the `/server` path.
fn ws_url(host: &str) -> String {
    let mut url = if let Some(rest) = host.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = host.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if host.starts_with("wss://") || host.starts_with("ws://") {
        host.to_string()
    } else {
        format!("wss://{host}")
    };
    if !url.ends_with("/server") {
        url = format!("{}/server", url.strip_suffix('/').unwrap_or(&url));
    }
    url
}

impl Sfu {
    fn send(&self, event: &str, data: Value) -> bool {
        let frame = json!({ "event": event, "data": data.to_string() }).to_string();
        self.out.lock().unwrap().as_ref().is_some_and(|tx| tx.send(Message::text(frame)).is_ok())
    }

    fn with_password(&self, mut data: Value) -> Value {
        data["server_id"] = self.server_id.clone().into();
        data["server_password"] = self.secret.clone().into();
        data
    }

    fn failed(&self) {
        self.healthy.store(false, std::sync::atomic::Ordering::Relaxed);
        self.reconnect_attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// `getConnectionStatus`.
    pub fn status(&self) -> serde_json::Value {
        json!({
            "connected": self.connected(), "healthy": self.healthy.load(std::sync::atomic::Ordering::Relaxed),
            "registeredRooms": self.registered.lock().unwrap().len(), "roomsToReregister": self.to_reregister.lock().unwrap().len(),
            "reconnectAttempts": self.reconnect_attempts.load(std::sync::atomic::Ordering::Relaxed),
        })
    }

    pub fn connected(&self) -> bool {
        self.out.lock().unwrap().is_some()
    }

    fn register_now(&self, room_id: &str) -> Result<(), String> {
        if !self.connected() {
            return Err("SFU connection not available".into());
        }
        if room_id.is_empty() {
            return Err("Invalid room ID".into());
        }
        if self.registered.lock().unwrap().contains(room_id) {
            return Ok(());
        }
        self.send("server_register", json!({ "server_id": self.server_id, "server_password": self.secret, "room_id": room_id }));
        self.registered.lock().unwrap().insert(room_id.into());
        Ok(())
    }

    /// Kept for the next reconnect too, since the SFU forgets rooms with the connection.
    pub fn register_room(&self, room_id: &str) -> Result<(), String> {
        self.to_reregister.lock().unwrap().insert(room_id.into());
        self.register_now(room_id)
    }

    /// The capabilities go inside the signed payload, so adding one to a token breaks it.
    pub fn join_token(&self, room_id: &str, user_id: &str, capabilities: &[&str]) -> Value {
        let mut nonce = [0u8; 12];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
        let nonce: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        let token = sign_client_token(&self.secret, user_id, room_id, crate::time::now_ms() + TOKEN_TTL_MS, &nonce, capabilities);
        json!({ "room_id": room_id, "server_id": self.server_id, "user_token": token, "user_id": user_id })
    }

    pub fn audio_state(&self, room_id: &str, user_id: &str, muted: bool, deafened: bool) {
        self.send("user_audio_control", json!({ "room_id": room_id, "user_id": user_id, "server_id": self.server_id, "server_password": self.secret, "is_muted": muted, "is_deafened": deafened }));
    }

    pub fn capabilities(&self, room_id: &str, user_id: &str, capabilities: &[&str]) {
        self.send("user_capabilities", self.with_password(json!({ "room_id": room_id, "user_id": user_id })).as_object().cloned().map(|mut o| {
            o.insert("capabilities".into(), json!(capabilities));
            Value::Object(o)
        }).unwrap());
    }

    /// Replaces the last list, so an empty one undoes it.
    pub fn hidden_peers(&self, room_id: &str, user_id: &str, hidden: &[String]) {
        let mut data = self.with_password(json!({ "room_id": room_id, "user_id": user_id }));
        data["hidden"] = json!(hidden);
        self.send("user_hidden_peers", data);
    }

    pub fn disconnect_user(&self, room_id: &str, user_id: &str) {
        self.send("disconnect_user", self.with_password(json!({ "room_id": room_id, "user_id": user_id })));
    }

    pub fn request_sync(&self) {
        self.send("sync_request", json!({ "server_id": self.server_id, "server_password": self.secret }));
    }

    /// One seat per member: false when they're already in a room.
    pub fn track(&self, room_id: &str, user_id: &str) -> bool {
        let mut active = self.active.lock().unwrap();
        if active.contains_key(user_id) {
            return false;
        }
        active.insert(user_id.into(), Tracked { room_id: room_id.into() });
        true
    }

    pub fn untrack(&self, user_id: &str) {
        self.active.lock().unwrap().remove(user_id);
    }

    pub fn tracked(&self, user_id: &str) -> Option<Tracked> {
        self.active.lock().unwrap().get(user_id).cloned()
    }

    pub fn active_users(&self) -> HashMap<String, Tracked> {
        self.active.lock().unwrap().clone()
    }

    /// A refusal on the published port names the control port. Only the port moves, so
    /// the password is never sent anywhere the operator didn't point at.
    fn adopt_control_port(&self, hinted: Option<&str>) -> bool {
        let Some(port) = hinted.and_then(|h| h.parse::<u16>().ok()).filter(|p| *p >= 1) else { return false };
        let Ok(mut url) = url::Url::parse(&ws_url(&self.host.lock().unwrap())) else { return false };
        if url.port() == Some(port) || url.set_port(Some(port)).is_err() {
            return false;
        }
        eprintln!("[SFU-Client] This SFU takes registration on port {port}. Using {url} instead; set SFU_WS_HOST to that.");
        *self.host.lock().unwrap() = url.to_string();
        true
    }

    /// Adds a voice member whose audio this server sends, such as someone in a Discord voice channel.
    pub fn virtual_voice_join(&self, room_id: &str, user_id: &str, listen: bool) {
        {
            let mut peers = self.virtual_peers.lock().unwrap();
            match peers.iter_mut().find(|p| p.0 == user_id) {
                Some(p) => (p.1, p.2) = (room_id.into(), listen),
                None => peers.push((user_id.into(), room_id.into(), listen)),
            }
        }
        self.send_virtual("virtual_voice_join", room_id, user_id, listen);
    }

    pub fn set_virtual_audio_handler(&self, f: Option<VirtualAudio>) {
        *self.on_virtual_audio.lock().unwrap() = f;
    }

    /// Op 2: peer id length, peer id, the speaker's user id length and id, then the datagram.
    fn virtual_frame(&self, b: &[u8]) {
        if b.len() < 2 || b[0] != 2 || b.len() < 3 + b[1] as usize {
            return;
        }
        let n = b[1] as usize;
        let peer = String::from_utf8_lossy(&b[2..2 + n]);
        let (user_len, at) = (b[2 + n] as usize, 3 + n);
        let Some(listener) = peer.strip_prefix("virtual:").filter(|_| b.len() >= at + user_len) else { return };
        let f = self.on_virtual_audio.lock().unwrap().clone();
        if let Some(f) = f {
            f(listener, &String::from_utf8_lossy(&b[at..at + user_len]), &b[at + user_len..]);
        }
    }

    pub fn virtual_voice_leave(&self, user_id: &str) {
        let room = {
            let mut peers = self.virtual_peers.lock().unwrap();
            let Some(i) = peers.iter().position(|p| p.0 == user_id) else { return };
            peers.remove(i).1
        };
        self.send_virtual("virtual_voice_leave", &room, user_id, false);
    }

    /// One own-transport datagram from a virtual member: op 1, peer id length, peer id, datagram.
    pub fn send_virtual_audio(&self, user_id: &str, datagram: &[u8]) {
        let peer = format!("virtual:{user_id}");
        if peer.len() > 255 || !self.virtual_peers.lock().unwrap().iter().any(|p| p.0 == user_id) {
            return;
        }
        if let Some(tx) = self.out.lock().unwrap().as_ref() {
            let _ = tx.send(Message::binary([&[1, peer.len() as u8][..], peer.as_bytes(), datagram].concat()));
        }
    }

    fn send_virtual(&self, event: &str, room_id: &str, user_id: &str, listen: bool) {
        self.send(event, json!({ "room_id": room_id, "user_id": user_id, "server_id": self.server_id, "server_password": self.secret, "listen": listen }));
    }

    fn opened(&self) {
        let pending: Vec<String> = self.to_reregister.lock().unwrap().drain().collect();
        for room in pending {
            if let Err(e) = self.register_now(&room) {
                eprintln!("Failed to re-register room {room}: {e}");
                self.to_reregister.lock().unwrap().insert(room);
            }
        }
        let peers = self.virtual_peers.lock().unwrap().clone();
        for (user, room, listen) in peers {
            self.send_virtual("virtual_voice_join", &room, &user, listen);
        }
        if !self.registered.lock().unwrap().is_empty() {
            self.request_sync();
        }
    }

    fn closed(&self) {
        *self.out.lock().unwrap() = None;
        let registered: Vec<String> = self.registered.lock().unwrap().drain().collect();
        self.to_reregister.lock().unwrap().extend(registered);
    }
}

/// `startSfuClient`: the signing key is `SERVER_PASSWORD`, or one generated into `server_config`.
pub(crate) fn start(state: &Arc<State>) {
    let Some(host) = state.cfg.sfu_ws_host.clone() else {
        return eprintln!("No SFU host defined! Server will not send or retrieve streams.");
    };
    let secret = state.cfg.sfu_secret.clone().or_else(|| state.db.as_ref().and_then(|db| stored_secret(&db.lock().unwrap()).ok()).filter(|s| !s.is_empty()));
    let Some(secret) = secret else {
        return eprintln!("No SFU signing key and none could be generated, so voice is disabled.");
    };
    let sfu = Arc::new(Sfu {
        server_id: state.cfg.server_id.clone(), secret, host: Mutex::new(host), out: Mutex::default(), registered: Mutex::default(),
        to_reregister: Mutex::default(), active: Mutex::default(), healthy: true.into(), reconnect_attempts: 0.into(),
        virtual_peers: Mutex::default(), on_virtual_audio: Mutex::default(),
    });
    if state.sfu.set(sfu.clone()).is_ok() {
        tokio::spawn(run(sfu, Arc::downgrade(state)));
    }
}

/// `getOrCreateSfuSecret`: 32 random bytes, kept in `server_config`.
fn stored_secret(db: &rusqlite::Connection) -> rusqlite::Result<String> {
    let read = || db.query_row("SELECT sfu_secret FROM server_config WHERE id = 'config'", [], |r| r.get::<_, Option<String>>(0)).map(|s| s.unwrap_or_default().trim().to_string());
    let existing = read()?;
    if !existing.is_empty() {
        return Ok(existing);
    }
    let mut bytes = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut bytes);
    let secret: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    db.execute("UPDATE server_config SET sfu_secret = ? WHERE id = 'config'", [&secret])?;
    read()
}

async fn run(sfu: Arc<Sfu>, state: Weak<State>) {
    loop {
        let url = ws_url(&sfu.host.lock().unwrap());
        let attempt = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(url.as_str())).await;
        let ws = match attempt {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(WsError::Http(resp))) if resp.status() == 403 && sfu.adopt_control_port(resp.headers().get("x-gryt-control-port").and_then(|v| v.to_str().ok())) => continue,
            Ok(Err(e)) => {
                eprintln!("[SFU-Client] Connection error: {e}");
                sfu.failed();
                tokio::time::sleep(RECONNECT_DELAY).await;
                continue;
            }
            Err(_) => {
                eprintln!("[SFU-Client] Connection timeout (10s) to {url}");
                sfu.failed();
                tokio::time::sleep(RECONNECT_DELAY).await;
                continue;
            }
        };
        eprintln!("[SFU-Client] Connected to SFU server at {url}");
        let (mut sink, mut stream) = ws.split();
        let (tx, mut rx) = mpsc::unbounded_channel();
        *sfu.out.lock().unwrap() = Some(tx);
        sfu.reconnect_attempts.store(0, std::sync::atomic::Ordering::Relaxed);
        sfu.healthy.store(true, std::sync::atomic::Ordering::Relaxed);
        sfu.opened();
        let mut keep_alive = tokio::time::interval_at(tokio::time::Instant::now() + Duration::from_secs(15), Duration::from_secs(15));
        let mut sync = tokio::time::interval_at(tokio::time::Instant::now() + Duration::from_secs(2), Duration::from_secs(2));
        loop {
            tokio::select! {
                frame = stream.next() => match frame {
                    Some(Ok(Message::Text(t))) => {
                        if let Some(s) = state.upgrade() {
                            handle(&sfu, &s, &t);
                        }
                    }
                    Some(Ok(Message::Binary(b))) => sfu.virtual_frame(&b),
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => {}
                },
                Some(m) = rx.recv() => if sink.send(m).await.is_err() { break },
                _ = keep_alive.tick() => {
                    sfu.send("keep_alive", json!({ "timestamp": crate::time::now_ms(), "server_id": sfu.server_id }));
                }
                _ = sync.tick() => if !sfu.registered.lock().unwrap().is_empty() { sfu.request_sync() },
            }
        }
        eprintln!("[SFU-Client] Connection closed");
        sfu.closed();
        if state.upgrade().is_none() {
            return;
        }
        sfu.failed();
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

fn handle(_sfu: &Sfu, state: &State, text: &str) {
    let Ok(m) = serde_json::from_str::<Value>(text) else { return eprintln!("[SFU-Client] Error parsing SFU message") };
    let data = || m["data"].as_str().and_then(|d| serde_json::from_str::<Value>(d).ok()).unwrap_or(Value::Null);
    match m["event"].as_str() {
        Some("room_error") => eprintln!("[SFU-Client] Room error from SFU: {}", m["data"]),
        Some("peer_joined") => {
            let d = data();
            if let (Some(room), Some(user)) = (d["room_id"].as_str(), d["user_id"].as_str()) {
                crate::voice::on_peer_joined(state, room, user);
            }
        }
        Some("peer_left") => {
            if let Some(user) = data()["user_id"].as_str() {
                crate::voice::on_peer_left(state, user);
            }
        }
        Some("sync_response") => {
            let d = data();
            crate::voice::on_sync(state, d["rooms"].as_array().map_or(&[][..], |r| r.as_slice()));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    const SECRET: &str = "shared-server-secret";

    #[test]
    fn join_tokens_match_the_vectors_the_sfu_pins() {
        let t = |caps: &[&str]| super::sign_client_token(SECRET, "user-abc", "room-xyz", 1_788_000_000_000, "nonce-1", caps);
        assert_eq!(t(&["speak"]), "v2.dXNlci1hYmN8cm9vbS14eXp8MTc4ODAwMDAwMDAwMHxub25jZS0xfHNwZWFr.Sl_XerGqvdjvr6PFkUIBTtaf_zBFWetug06e8elPPzk");
        assert_eq!(t(&[]), "v2.dXNlci1hYmN8cm9vbS14eXp8MTc4ODAwMDAwMDAwMHxub25jZS0xfA.caTW8CLQDzyjZJbUzMtPb_OAsKzfH6lPOO2G9kBEeWE");
        assert_eq!(
            t(&["speak", "video_checked", "share_video", "share_screen"]),
            "v2.dXNlci1hYmN8cm9vbS14eXp8MTc4ODAwMDAwMDAwMHxub25jZS0xfHNwZWFrLHZpZGVvX2NoZWNrZWQsc2hhcmVfdmlkZW8sc2hhcmVfc2NyZWVu.Qx-j1KxaPI1WbjnTkvxx3duSBx4WMK3Jg03pQIZZZ2g"
        );
    }

    /// The frames `SFUClient` sends against the same calls, read off a fake SFU.
    #[tokio::test]
    async fn virtual_voice_frames_match_the_ts_client() {
        use futures_util::{SinkExt, StreamExt};
        use std::sync::{Arc, Mutex};
        use tokio_tungstenite::tungstenite::Message;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("ws://{}", listener.local_addr().unwrap());
        let sfu = Arc::new(super::Sfu {
            server_id: "srv".into(), secret: "sec".into(), host: Mutex::new(host), out: Mutex::default(), registered: Mutex::default(),
            to_reregister: Mutex::default(), active: Mutex::default(), healthy: true.into(), reconnect_attempts: 0.into(),
            virtual_peers: Mutex::default(), on_virtual_audio: Mutex::default(),
        });
        let heard = Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        sfu.set_virtual_audio_handler(Some(Arc::new(move |l, s, d| h.lock().unwrap().push(format!("{l} {s} {}", d.iter().map(|b| format!("{b:02x}")).collect::<String>())))));
        sfu.virtual_voice_join("r1", "discord:7", false);
        sfu.virtual_voice_join("r1", "discord-bridge", true);
        tokio::spawn(super::run(sfu.clone(), std::sync::Weak::new()));
        let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
        let frame = |op: u8, peer: &[u8], user: &str, d: &[u8]| Message::binary([&[op, peer.len() as u8][..], peer, &[user.len() as u8], user.as_bytes(), d].concat());
        let peer = b"virtual:discord-bridge";
        for m in [frame(2, peer, "a", &[1, 0, 0, 0, 0, 0, 0, 0, 7]), frame(1, peer, "a", &[8]), frame(2, b"discord-bridge", "a", &[9]), Message::binary(vec![2, 30, 1]), frame(2, peer, "", &[])] {
            ws.send(m).await.unwrap();
        }
        let mut got = vec![];
        while got.len() < 2 {
            got.push(ws.next().await.unwrap().unwrap().into_text().unwrap().to_string());
        }
        sfu.send_virtual_audio("discord:7", &[1, 0, 0, 0, 0, 0, 0, 0, 9]);
        sfu.send_virtual_audio("nobody", &[1, 0, 0, 0, 0, 0, 0, 0, 9]);
        sfu.virtual_voice_leave("discord:7");
        sfu.virtual_voice_leave("discord:7");
        sfu.send_virtual_audio("discord:7", &[1, 0, 0, 0, 0, 0, 0, 0, 10]);
        sfu.virtual_voice_join("r2", "discord:8", false);
        while got.len() < 5 {
            match ws.next().await.unwrap().unwrap() {
                Message::Binary(b) => got.push(b.iter().map(|b| format!("{b:02x}")).collect()),
                m => got.push(m.into_text().unwrap().to_string()),
            }
        }
        let join = |room: &str, user: &str, listen: bool| format!(r#"{{"event":"virtual_voice_join","data":"{{\"room_id\":\"{room}\",\"user_id\":\"{user}\",\"server_id\":\"srv\",\"server_password\":\"sec\",\"listen\":{listen}}}"}}"#);
        assert_eq!(got[..2], [join("r1", "discord:7", false), join("r1", "discord-bridge", true)]);
        assert_eq!(got[2], "01117669727475616c3a646973636f72643a37010000000000000009");
        assert_eq!(got[3], join("r1", "discord:7", false).replace("virtual_voice_join", "virtual_voice_leave"));
        assert_eq!(got[4], join("r2", "discord:8", false));
        assert_eq!(*heard.lock().unwrap(), ["discord-bridge a 010000000000000007", "discord-bridge  "]);
    }

    #[test]
    fn the_control_url_is_wss_on_the_server_path() {
        assert_eq!(super::ws_url("sfu.example.com"), "wss://sfu.example.com/server");
        assert_eq!(super::ws_url("http://127.0.0.1:9292/"), "ws://127.0.0.1:9292/server");
        assert_eq!(super::ws_url("ws://h/server"), "ws://h/server");
    }
}
