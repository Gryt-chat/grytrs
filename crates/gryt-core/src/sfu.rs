use serde::{Deserialize, Serialize};

pub mod events {
    pub const CLIENT_JOIN: &str = "client_join";
    pub const KEEP_ALIVE: &str = "keep_alive";
    pub const STILL_HERE: &str = "still_here";

    pub const ROOM_JOINED: &str = "room_joined";
    pub const ROOM_ERROR: &str = "room_error";
    pub const PEER_JOINED: &str = "peer_joined";
    pub const PEER_LEFT: &str = "peer_left";
    pub const AUDIO_SENDERS: &str = "audio_senders";
    pub const VIDEO_SENDERS: &str = "video_senders";
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Envelope {
    pub event: String,
    #[serde(default)]
    pub data: String,
}

impl Envelope {
    pub fn new(event: &str, data: &impl Serialize) -> Result<Self, serde_json::Error> {
        Ok(Self { event: event.to_string(), data: serde_json::to_string(data)? })
    }

    pub fn bare(event: &str) -> Self {
        Self { event: event.to_string(), data: String::new() }
    }

    pub fn encode(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn decode(frame: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(frame)
    }

    pub fn payload<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        if self.data.trim().is_empty() {
            return None;
        }
        serde_json::from_str(&self.data).ok()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ClientJoin {
    #[serde(default)]
    pub room_id: String,
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub server_password: String,
    #[serde(default)]
    pub user_token: String,
    #[serde(default)]
    pub user_id: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct RoomJoined {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub call_alone_timeout_seconds: Option<serde_json::Value>,
    #[serde(default)]
    pub max_ingest_kbps: i64,
    #[serde(default)]
    pub audio_transport: Option<AudioTransport>,
}

impl RoomJoined {
    pub fn alone_seconds(&self) -> Option<i64> {
        let seconds = self.call_alone_timeout_seconds.as_ref()?.as_f64()?;
        (seconds.is_finite() && seconds >= 0.0).then(|| seconds.floor() as i64)
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct AudioTransport {
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(rename = "certHash", default)]
    pub cert_hash: String,
    #[serde(default)]
    pub ticket: String,
    #[serde(default)]
    pub udp: Option<AudioUdp>,
    #[serde(default)]
    pub video: Option<VideoTransport>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct VideoTransport {
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub ticket: String,
    #[serde(default)]
    pub udp: Option<AudioUdp>,
    #[serde(default)]
    pub ws: bool,
}

#[derive(Debug, Clone)]
pub struct VideoOffer {
    pub udp: Option<AudioUdp>,
    pub ws_url: Option<String>,
}

fn ws_url(signalling: &str, path: &str, ticket: &str) -> String {
    let host_at = signalling.find("://").map_or(0, |i| i + 3);
    let end = signalling[host_at..].find(['/', '?', '#']).map_or(signalling.len(), |i| host_at + i);
    format!("{}/{path}?ticket={ticket}", &signalling[..end])
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct AudioUdp {
    #[serde(default)]
    pub addrs: Vec<String>,
    #[serde(default)]
    pub session: u32,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub ws: bool,
    #[serde(skip)]
    pub ws_url: Option<String>,
}

impl AudioUdp {
    // As @gryt/voice's parseUdp: a session above 0, a 32-byte base64 key, and host:port addresses.
    fn checked(mut self) -> Option<Self> {
        let key = self.key.len() == 44 && self.key.ends_with('=') && self.key.as_bytes()[..43].iter().all(|&b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/');
        self.addrs.retain(|a| a.rsplit_once(':').is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())));
        (self.session > 0 && key && !self.addrs.is_empty()).then_some(self)
    }

    // No UDP offered: the engine needs an address to try before it goes to /audio-ws, so it gets one that never answers.
    fn only_ws(ticket: &str) -> Option<Self> {
        use base64::Engine;
        let mut key = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut key);
        let session = rand_core::RngCore::next_u32(&mut rand_core::OsRng).max(1);
        let key = base64::engine::general_purpose::STANDARD.encode(key);
        (!ticket.is_empty()).then(|| Self { addrs: vec!["127.0.0.1:9".into()], session, key, ws: true, ws_url: None })
    }

    pub fn start_line(&self, period_frames: u32) -> String {
        let mut line = format!("start {} {} {} {}", self.session, self.key, period_frames, self.addrs.join(" "));
        if let Some(url) = &self.ws_url {
            line = format!("{line} {url}");
        }
        line
    }
}

// 2.5 ms on macOS; 10 ms elsewhere, since Windows shared mode never ticks faster and asking for less only makes callbacks uneven.
#[cfg(target_os = "macos")]
pub const PERIOD_FRAMES: u32 = 120;
#[cfg(not(target_os = "macos"))]
pub const PERIOD_FRAMES: u32 = 480;

pub fn url(sfu_host: &str, secure: bool) -> String {
    let scheme = if secure { "wss" } else { "ws" };
    format!("{scheme}://{sfu_host}/")
}

pub fn url_from_grant(sfu_url: &str) -> String {
    if sfu_url.starts_with("ws://") || sfu_url.starts_with("wss://") {
        sfu_url.to_string()
    } else if sfu_url.starts_with("https://") {
        sfu_url.replacen("https://", "wss://", 1)
    } else if sfu_url.starts_with("http://") {
        sfu_url.replacen("http://", "ws://", 1)
    } else if crate::server_scheme::plain_first(sfu_url) {
        format!("ws://{sfu_url}")
    } else {
        format!("wss://{sfu_url}")
    }
}

#[derive(Debug)]
pub enum Error {
    Connect(String),
    Socket(String),
    Refused(String),
    NoUdpOffer,
    Closed,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "could not reach the SFU: {e}"),
            Self::Socket(e) => write!(f, "SFU socket: {e}"),
            Self::Refused(w) => write!(f, "SFU refused the join: {w}"),
            Self::NoUdpOffer => write!(
                f,
                "the SFU joined us but offers no voice transport: it's older than 1.0.76, or has no ICE_ADVERTISE_IP"
            ),
            Self::Closed => write!(f, "the SFU closed the connection"),
        }
    }
}

impl std::error::Error for Error {}

// As @gryt/voice: the socket opening and room_joined together, or the join fails.
const JOIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

pub async fn join(grant: &crate::protocol::VoiceGrant) -> Result<(AudioUdp, SfuLink), Error> {
    join_within(grant, JOIN_TIMEOUT).await
}

// As @gryt/voice's selectBestSfuUrl: of several, the first whose /health answers in 2 s, else the first listed.
async fn fastest(urls: &[String]) -> String {
    use futures_util::StreamExt;
    let ws: Vec<String> = urls.iter().map(|u| url_from_grant(u)).collect();
    let mut pings: futures_util::stream::FuturesUnordered<_> = ws
        .iter()
        .skip(usize::from(ws.len() < 2))
        .map(|u| async move {
            let health = format!("{}/health", u.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1).trim_end_matches('/'));
            matches!(tokio::time::timeout(std::time::Duration::from_secs(2), crate::http::get(&health, 4096)).await, Ok(Ok(_))).then_some(u)
        })
        .collect();
    while let Some(answer) = pings.next().await {
        if let Some(url) = answer {
            return url.clone();
        }
    }
    ws.first().cloned().unwrap_or_default()
}

async fn join_within(grant: &crate::protocol::VoiceGrant, limit: std::time::Duration) -> Result<(AudioUdp, SfuLink), Error> {
    let url = if grant.sfu_urls.is_empty() { url_from_grant(&grant.sfu_url) } else { fastest(&grant.sfu_urls).await };
    tokio::time::timeout(limit, handshake(&url, grant)).await.map_err(|_| Error::Connect(format!("{url}: timed out")))?
}

async fn handshake(url: &str, grant: &crate::protocol::VoiceGrant) -> Result<(AudioUdp, SfuLink), Error> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let (mut stream, _) = crate::tls::ws_connect(url, false).await.map_err(|e| Error::Connect(format!("{url}: {e}")))?;

    let frame = Envelope::new(events::CLIENT_JOIN, &grant.join_token)
        .and_then(|e| e.encode())
        .map_err(|e| Error::Socket(e.to_string()))?;
    stream
        .send(Message::Text(frame.into()))
        .await
        .map_err(|e| Error::Socket(e.to_string()))?;

    while let Some(msg) = stream.next().await {
        let msg = msg.map_err(|e| Error::Socket(e.to_string()))?;
        let Message::Text(text) = msg else {
            continue;
        };
        let Ok(env) = Envelope::decode(&text) else {
            continue;
        };
        match env.event.as_str() {
            events::ROOM_JOINED => {
                let joined: RoomJoined = env.payload().unwrap_or_default();
                let alone_seconds = joined.alone_seconds();
                let transport = joined.audio_transport.ok_or(Error::NoUdpOffer)?;
                let video = transport.video.and_then(|v| {
                    let ws_url = v.ws.then(|| ws_url(url, "video-ws", &v.ticket));
                    (v.udp.is_some() || ws_url.is_some()).then_some(VideoOffer { udp: v.udp, ws_url })
                });
                let mut udp = transport.udp.and_then(AudioUdp::checked).or_else(|| AudioUdp::only_ws(&transport.ticket)).ok_or(Error::NoUdpOffer)?;
                udp.ws_url = udp.ws.then(|| ws_url(url, "audio-ws", &transport.ticket));
                return Ok((udp, SfuLink { stream, video, alone_seconds }));
            }
            events::ROOM_ERROR => {
                return Err(Error::Refused(if env.data.is_empty() {
                    "no reason given".into()
                } else {
                    env.data
                }))
            }
            _ => {}
        }
    }
    Err(Error::Closed)
}

pub fn parse_audio_senders(data: &str) -> std::collections::HashMap<u64, String> {
    let mut out = std::collections::HashMap::new();
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(data) else {
        return out;
    };
    let Some(senders) = parsed.get("senders").and_then(serde_json::Value::as_object) else {
        return out;
    };
    for (id, user) in senders {
        let digits = (1..=10).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
        let user = user.as_str().filter(|u| (1..=256).contains(&u.encode_utf16().count()));
        if let (true, Some(user), Ok(id)) = (digits, user, id.parse::<u64>()) {
            out.insert(id, user.to_string());
        }
    }
    out
}

pub struct SfuLink {
    stream: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    pub video: Option<VideoOffer>,
    pub alone_seconds: Option<i64>,
}

pub async fn probe_audio(offer: &AudioUdp) -> bool {
    use std::time::Duration;
    let Some(mut sealer) = crate::video_seal::Session::new(offer.session, &offer.key) else { return false };
    for endpoint in offer.addrs.iter().take(4) {
        let attempt = async {
            let to: std::net::SocketAddr = tokio::net::lookup_host(endpoint.as_str()).await.ok()?.next()?;
            let socket = tokio::net::UdpSocket::bind(crate::video_link::local_for(to)).await.ok()?;
            socket.connect(endpoint).await.ok()?;
            socket.send(&sealer.seal(&[0; 8], &[])?).await.ok()?;
            let mut buf = [0u8; 2048];
            let n = socket.recv(&mut buf).await.ok()?;
            let (header, ping) = sealer.open(&buf[..n], 12)?;
            if header[..6] != [0, 0, 0, 0, 1, 2] || ping.len() != 5 || ping[0] != 1 {
                return None;
            }
            let pong = [&[2][..], &ping[1..], &[0, 0]].concat();
            socket.send(&sealer.seal(&[1, 2, 0, 0, 0, 0, 0, 0], &pong)?).await.ok()?;
            socket.send(&sealer.seal(&[0; 8], &[])?).await.ok()?;
            let n = socket.recv(&mut buf).await.ok()?;
            let (header, data) = sealer.open(&buf[..n], 12)?;
            (header == [0; 12] && data.is_empty()).then_some(())
        };
        if matches!(tokio::time::timeout(Duration::from_secs(2), attempt).await, Ok(Some(()))) {
            return true;
        }
    }
    false
}

impl SfuLink {
    pub async fn keep_alive(self) {
        self.keep_alive_with(|_| {}).await;
    }

    pub async fn keep_alive_with(self, on_senders: impl FnMut(std::collections::HashMap<u64, String>)) {
        self.keep_alive_with_video(on_senders, |_| {}).await;
    }

    pub async fn keep_alive_with_video(
        self,
        on_senders: impl FnMut(std::collections::HashMap<u64, String>),
        on_video: impl FnMut(std::collections::HashMap<u64, String>),
    ) {
        let (_keep, mut still_here) = tokio::sync::mpsc::unbounded_channel();
        let _ = self.keep_alive_answering(on_senders, on_video, &mut still_here).await;
    }

    // True when the SFU ended it with a clean 1000 (a kick, the alone timeout): as @gryt/voice, that isn't a drop to recover from.
    pub async fn keep_alive_answering(
        mut self,
        mut on_senders: impl FnMut(std::collections::HashMap<u64, String>),
        mut on_video: impl FnMut(std::collections::HashMap<u64, String>),
        still_here: &mut tokio::sync::mpsc::UnboundedReceiver<()>,
    ) -> bool {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::{protocol::frame::coding::CloseCode, Message};
        let mut clean = false;
        loop {
            let msg = tokio::select! {
                msg = self.stream.next() => msg,
                Some(()) = still_here.recv() => {
                    let Ok(frame) = Envelope::bare(events::STILL_HERE).encode() else { continue };
                    if self.stream.send(Message::Text(frame.into())).await.is_err() {
                        return clean;
                    }
                    continue;
                }
            };
            let Some(Ok(msg)) = msg else { return clean };
            match msg {
                Message::Close(frame) => clean = frame.is_some_and(|f| f.code == CloseCode::Normal),
                Message::Ping(p) => {
                    if self.stream.send(Message::Pong(p)).await.is_err() {
                        return clean;
                    }
                }
                Message::Text(text) => {
                    if let Ok(env) = Envelope::decode(&text) {
                        if env.event == events::AUDIO_SENDERS {
                            on_senders(parse_audio_senders(&env.data));
                        } else if env.event == events::VIDEO_SENDERS {
                            on_video(parse_audio_senders(&env.data));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_senders_keeps_what_parse_audio_senders_keeps() {
        let got = parse_audio_senders(r#"{"senders":{"1":"u1","42":"u2","x":"u3","12345678901":"u4","7":"","8":5,"9":null}}"#);
        assert_eq!(got.len(), 2);
        assert_eq!(got[&1], "u1");
        assert_eq!(got[&42], "u2");
        assert!(parse_audio_senders("not json").is_empty());
        assert!(parse_audio_senders(r#"{"senders":[]}"#).is_empty());
        assert!(parse_audio_senders(r#"{"senders":{"1":"a"}}"#).contains_key(&1));
        let long = "a".repeat(257);
        assert!(parse_audio_senders(&format!(r#"{{"senders":{{"1":"{long}"}}}}"#)).is_empty());
    }

    #[test]
    fn the_envelope_carries_json_as_a_string() {
        let join = ClientJoin {
            room_id: "voice".into(),
            server_id: "s1".into(),
            server_password: String::new(),
            user_token: "tok".into(),
            user_id: "key:abc".into(),
        };
        let frame = Envelope::new(events::CLIENT_JOIN, &join).unwrap().encode().unwrap();
        let _ = &join;
        assert!(frame.starts_with(r#"{"event":"client_join","data":"{"#));
        assert!(frame.contains(r#"\"room_id\":\"voice\""#));

        let back = Envelope::decode(&frame).unwrap();
        assert_eq!(back.event, "client_join");
        let inner: serde_json::Value = back.payload().unwrap();
        assert_eq!(inner["room_id"], "voice");
    }

    #[test]
    fn room_joined_with_a_udp_offer() {
        let data = r#"{"message":"ok","call_alone_timeout_seconds":300,"max_ingest_kbps":2000,"audio_transport":{"urls":["https://sfu:5005/audio"],"certHash":"abc","ticket":"t","udp":{"addrs":["10.0.0.1:3478","10.0.0.2:3478"],"session":7,"key":"AAAA"}}}"#;
        let env = Envelope { event: events::ROOM_JOINED.into(), data: data.into() };
        let joined: RoomJoined = env.payload().unwrap();
        assert_eq!(joined.alone_seconds(), Some(300));
        let udp = joined.audio_transport.unwrap().udp.unwrap();
        assert_eq!(udp.session, 7);
        assert_eq!(udp.addrs.len(), 2);
        assert_eq!(udp.start_line(120), "start 7 AAAA 120 10.0.0.1:3478 10.0.0.2:3478");
    }

    #[test]
    fn the_alone_timeout_reads_as_gryt_parses_it() {
        let seconds = |v: &str| serde_json::from_str::<RoomJoined>(&format!(r#"{{"call_alone_timeout_seconds":{v}}}"#)).unwrap().alone_seconds();
        assert_eq!(seconds("0"), Some(0));
        assert_eq!(seconds("90.7"), Some(90));
        assert_eq!(seconds("-1"), None);
        assert_eq!(seconds(r#""300""#), None);
        assert_eq!(seconds("null"), None);
        assert_eq!(serde_json::from_str::<RoomJoined>("{}").unwrap().alone_seconds(), None);
    }

    #[test]
    fn room_joined_without_the_udp_half() {
        let no_udp = r#"{"message":"ok","audio_transport":{"urls":[],"certHash":"","ticket":"t"}}"#;
        let joined: RoomJoined = Envelope { event: "room_joined".into(), data: no_udp.into() }
            .payload()
            .unwrap();
        let transport = joined.audio_transport.unwrap();
        assert!(transport.udp.is_none());
        let only = AudioUdp::only_ws(&transport.ticket).unwrap();
        assert!(only.ws && only.clone().checked().is_some(), "the engine takes it");
        assert_ne!(only.session, AudioUdp::only_ws("t").unwrap().session, "everybody has their own");
        assert!(AudioUdp::only_ws("").is_none());
    }

    #[test]
    fn room_joined_with_a_video_offer() {
        let data = r#"{"audio_transport":{"urls":[],"certHash":"","ticket":"t","video":{"urls":["https://sfu:5005/video"],"ticket":"v","udp":{"addrs":["10.0.0.1:3478"],"session":9,"key":"BBBB"}}}}"#;
        let joined: RoomJoined = Envelope { event: "room_joined".into(), data: data.into() }.payload().unwrap();
        let video = joined.audio_transport.unwrap().video.unwrap();
        assert_eq!(video.ticket, "v");
        assert_eq!(video.udp.unwrap().session, 9);
        assert!(!video.ws);

        let none = r#"{"message":"ok"}"#;
        let joined: RoomJoined = Envelope { event: "room_joined".into(), data: none.into() }
            .payload()
            .unwrap();
        assert!(joined.audio_transport.is_none());
    }

    #[test]
    fn a_bare_string_payload_is_absent_rather_than_a_crash() {
        let env = Envelope { event: "room_joined".into(), data: "joined".into() };
        assert!(env.payload::<RoomJoined>().is_none());

        let empty = Envelope::bare("keep_alive");
        assert!(empty.payload::<RoomJoined>().is_none());
        assert_eq!(empty.encode().unwrap(), r#"{"event":"keep_alive","data":""}"#);
    }

    #[test]
    fn the_websockets_are_on_the_signalling_host() {
        assert_eq!(ws_url("wss://sfu.example:5005/", "video-ws", "t"), "wss://sfu.example:5005/video-ws?ticket=t");
        assert_eq!(ws_url("ws://10.0.0.1:5005", "audio-ws", "t"), "ws://10.0.0.1:5005/audio-ws?ticket=t");
        assert_eq!(ws_url("wss://example/sfu?x=1", "video-ws", "t"), "wss://example/video-ws?ticket=t");
    }

    #[test]
    fn a_bare_sfu_host_is_plain_only_on_this_machine_or_the_lan() {
        assert_eq!(url_from_grant("127.0.0.1:5005"), "ws://127.0.0.1:5005");
        assert_eq!(url_from_grant("10.0.0.5:5005"), "ws://10.0.0.5:5005");
        assert_eq!(url_from_grant("box.local:5005"), "ws://box.local:5005");
        assert_eq!(url_from_grant("sfu.example.com"), "wss://sfu.example.com");
        assert_eq!(url_from_grant("ws://sfu.example.com"), "ws://sfu.example.com");
        assert_eq!(url_from_grant("https://sfu.example.com"), "wss://sfu.example.com");
    }

    #[test]
    fn of_several_sfus_the_one_that_answers_is_dialled() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let live = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (dead, up) = (silent.local_addr().unwrap(), live.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let _held = silent.accept().await.unwrap();
                let (mut tcp, _) = live.accept().await.unwrap();
                let _ = tcp.read(&mut [0u8; 1024]).await;
                tcp.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await.unwrap();
                drop(tcp);
                std::future::pending::<()>().await
            });
            let started = std::time::Instant::now();
            assert_eq!(fastest(&[format!("{dead}"), format!("{up}")]).await, format!("ws://{up}"));
            assert!(started.elapsed() < std::time::Duration::from_secs(1), "waited for the silent one");
            assert_eq!(fastest(&[format!("{dead}")]).await, format!("ws://{dead}"), "one is dialled without a ping");
            server.abort();
        });
    }

    #[test]
    fn a_silent_sfu_fails_the_join_instead_of_hanging() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = tcp.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let _ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
                std::future::pending::<()>().await
            });
            let grant = crate::protocol::VoiceGrant { room_id: "r".into(), join_token: ClientJoin::default(), sfu_url: format!("ws://{addr}"), sfu_urls: vec![] };
            let joined = join_within(&grant, std::time::Duration::from_millis(300)).await;
            assert!(matches!(joined, Err(Error::Connect(e)) if e.ends_with("timed out")));
            server.abort();
        });
    }

    #[test]
    fn a_udp_offer_is_checked_like_parse_udp() {
        let key = format!("{}=", "A".repeat(43));
        let offer = |session: u32, key: &str, addrs: &[&str]| AudioUdp { addrs: addrs.iter().map(|a| a.to_string()).collect(), session, key: key.into(), ws: false, ws_url: None };
        assert_eq!(offer(7, &key, &["h:1", "nope", "h:", "h:x", "[::1]:9"]).checked().unwrap().addrs, ["h:1", "[::1]:9"]);
        assert!(offer(0, &key, &["h:1"]).checked().is_none());
        assert!(offer(7, "short=", &["h:1"]).checked().is_none());
        assert!(offer(7, &format!("{}=", "A".repeat(42) + "-"), &["h:1"]).checked().is_none());
        assert!(offer(7, &key, &["nope"]).checked().is_none());
    }

    #[test]
    fn a_clean_close_is_told_apart_from_a_drop() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::{protocol::{frame::coding::CloseCode, CloseFrame}, Message};
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        for code in [Some(CloseCode::Normal), Some(CloseCode::Away), None] {
            let clean = rt.block_on(async {
                let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = tcp.local_addr().unwrap();
                let server = tokio::spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
                    ws.next().await;
                    let udp = r#"{"audio_transport":{"udp":{"addrs":["h:1"],"session":1,"key":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}}}"#;
                    ws.send(Message::Text(Envelope { event: events::ROOM_JOINED.into(), data: udp.into() }.encode().unwrap().into())).await.unwrap();
                    match code {
                        Some(code) => ws.close(Some(CloseFrame { code, reason: "".into() })).await.unwrap(),
                        None => drop(ws),
                    }
                });
                let grant = crate::protocol::VoiceGrant { room_id: "r".into(), join_token: ClientJoin::default(), sfu_url: format!("ws://{addr}"), sfu_urls: vec![] };
                let (_, link) = join_within(&grant, std::time::Duration::from_secs(5)).await.unwrap();
                let (_keep, mut still_here) = tokio::sync::mpsc::unbounded_channel();
                let clean = link.keep_alive_answering(|_| {}, |_| {}, &mut still_here).await;
                server.await.unwrap();
                clean
            });
            assert_eq!(clean, code == Some(CloseCode::Normal), "{code:?}");
        }
    }

    #[test]
    fn period_is_frames_not_milliseconds() {
        let mut udp = AudioUdp { addrs: vec!["h:1".into()], session: 1, key: "k".into(), ws: false, ws_url: None };
        assert!(udp.start_line(120).contains(" 120 "));
        udp.ws_url = Some("ws://h/audio-ws?ticket=t".into());
        assert_eq!(udp.start_line(480), "start 1 k 480 h:1 ws://h/audio-ws?ticket=t");
        assert_eq!(PERIOD_FRAMES, if cfg!(target_os = "macos") { 120 } else { 480 }, "2.5 ms on macOS, 10 ms elsewhere, at 48kHz");
    }
}
