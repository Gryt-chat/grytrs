//! The SFU's own signalling, which is not the Gryt server's.
//!
//! Raw WebSocket, no Socket.IO, and a flat envelope whose `data` is a **JSON
//! string rather than nested JSON**:
//!
//! ```json
//! {"event":"client_join","data":"{\"room_id\":\"voice\",...}"}
//! ```
//!
//! Getting that wrong parses as an empty object rather than failing, so the
//! encode and decode here both go through `Envelope` and nothing hand-rolls it.
//!
//! What this is for: `room_joined` carries the audio transport offer, and its
//! `udp` part is exactly what `gryt-voice` wants on its `start` line.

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
    /// Same shape as audio_senders, for the video hub's own sender ids.
    pub const VIDEO_SENDERS: &str = "video_senders";
}

/// `data` is a string holding JSON, which is why it is not `serde_json::Value`.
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

    /// The inner JSON, parsed. Empty `data` is absent rather than an error:
    /// the SFU sends a bare string on some events a client can ignore.
    pub fn payload<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        if self.data.trim().is_empty() {
            return None;
        }
        serde_json::from_str(&self.data).ok()
    }
}

/// The whole `client_join` payload. The Gryt server builds this and hands it
/// over as `join_token`, so a client forwards it rather than assembling one:
/// `server_password` is the server's own SFU token and a client never knows it.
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
    pub call_alone_timeout_seconds: i64,
    #[serde(default)]
    pub max_ingest_kbps: i64,
    /// Absent when the own voice transport is off, which older SFUs and any
    /// SFU without AUDIO_UDP_PORT both are.
    #[serde(default)]
    pub audio_transport: Option<AudioTransport>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct AudioTransport {
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(rename = "certHash", default)]
    pub cert_hash: String,
    #[serde(default)]
    pub ticket: String,
    /// The plain UDP half, present only when AUDIO_UDP_PORT is set. This is
    /// the part the native engine uses; the rest is WebTransport.
    #[serde(default)]
    pub udp: Option<AudioUdp>,
    /// The video hub's session, only on an SFU with VIDEO_TRANSPORT on. Same shape of UDP offer, its own key.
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
    /// The SFU also serves `/video-ws`, for when UDP is blocked.
    #[serde(default)]
    pub ws: bool,
}

/// Everything the video link needs: UDP and the WebSocket fallback.
#[derive(Debug, Clone)]
pub struct VideoOffer {
    pub udp: Option<AudioUdp>,
    /// `/video-ws` on the SFU's own address with the video ticket in the query.
    pub ws_url: Option<String>,
}

/// `new URL(path, sfuUrl)`: the signalling URL's scheme and host, this path, the ticket.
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
    /// Base64, handed to the helper's `start` line as-is.
    #[serde(default)]
    pub key: String,
    /// The SFU answers a keep-alive and serves `/audio-ws`, so the engine may fall back to it.
    #[serde(default)]
    pub ws: bool,
    /// `/audio-ws` with the audio ticket, set by `join` when `ws` is.
    #[serde(skip)]
    pub ws_url: Option<String>,
}

impl AudioUdp {
    /// The helper's start line: `start <session> <key> <period> <addr>... [<ws url>]`.
    /// Period is frames, not milliseconds: 960 is 20ms at 48kHz, and passing
    /// 20 asks WASAPI for 0.4ms and takes the engine down.
    pub fn start_line(&self, period_frames: u32) -> String {
        let mut line = format!("start {} {} {} {}", self.session, self.key, period_frames, self.addrs.join(" "));
        if let Some(url) = &self.ws_url {
            line = format!("{line} {url}");
        }
        line
    }
}

/// 20ms at 48kHz. The engine's own default and what the client should ask for.
pub const PERIOD_FRAMES: u32 = 960;

pub fn url(sfu_host: &str, secure: bool) -> String {
    let scheme = if secure { "wss" } else { "ws" };
    format!("{scheme}://{sfu_host}/")
}

/// The grant's `sfu_url` already carries a scheme, so it is used as given
/// rather than rebuilt. An operator who published `ws://host:5005` means it.
pub fn url_from_grant(sfu_url: &str) -> String {
    if sfu_url.starts_with("ws://") || sfu_url.starts_with("wss://") {
        sfu_url.to_string()
    } else if sfu_url.starts_with("https://") {
        sfu_url.replacen("https://", "wss://", 1)
    } else if sfu_url.starts_with("http://") {
        sfu_url.replacen("http://", "ws://", 1)
    } else {
        format!("ws://{sfu_url}")
    }
}

#[derive(Debug)]
pub enum Error {
    Connect(String),
    Socket(String),
    /// The SFU answered `room_error`, or refused in words.
    Refused(String),
    /// Joined, but the SFU offers no plain UDP. That is an SFU without
    /// AUDIO_UDP_PORT, and the native engine has nothing to connect to.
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
                "the SFU joined us but offers no UDP, so it has no AUDIO_UDP_PORT set"
            ),
            Self::Closed => write!(f, "the SFU closed the connection"),
        }
    }
}

impl std::error::Error for Error {}

/// Connects to the SFU, joins the room, and returns the UDP offer. Holds the
/// socket open by returning it: the SFU drops a session whose signalling has
/// gone, so the caller keeps this alive for as long as it wants voice.
pub async fn join(grant: &crate::protocol::VoiceGrant) -> Result<(AudioUdp, SfuLink), Error> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let url = url_from_grant(&grant.sfu_url);
    let (mut stream, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|e| Error::Connect(format!("{url}: {e}")))?;

    // Forwarded as given. Rebuilding it would drop server_password, and the
    // SFU would refuse a join it has no way to attribute to a server.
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
                let transport = joined.audio_transport.ok_or(Error::NoUdpOffer)?;
                let video = transport.video.and_then(|v| {
                    let ws_url = v.ws.then(|| ws_url(&url, "video-ws", &v.ticket));
                    (v.udp.is_some() || ws_url.is_some()).then_some(VideoOffer { udp: v.udp, ws_url })
                });
                let mut udp = transport.udp.ok_or(Error::NoUdpOffer)?;
                udp.ws_url = udp.ws.then(|| ws_url(&url, "audio-ws", &transport.ticket));
                return Ok((udp, SfuLink { stream, video }));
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

/// `parseAudioSenders`: the SFU's sender ids to user ids. An id that isn't 1 to 10 digits, or a
/// user that isn't a string of 1 to 256 characters, is dropped.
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

/// The live signalling socket. Dropping it tells the SFU we left.
pub struct SfuLink {
    stream: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    /// The video hub's session, when the SFU runs with VIDEO_TRANSPORT on.
    pub video: Option<VideoOffer>,
}

impl SfuLink {
    /// Reads and discards until the socket closes, answering the keep-alives
    /// that stop the SFU sweeping the session.
    pub async fn keep_alive(self) {
        self.keep_alive_with(|_| {}).await;
    }

    /// `keep_alive`, handing on each `audio_senders` as it comes.
    pub async fn keep_alive_with(self, on_senders: impl FnMut(std::collections::HashMap<u64, String>)) {
        self.keep_alive_with_video(on_senders, |_| {}).await;
    }

    /// `keep_alive_with`, handing on `video_senders` too: the video hub's own ids, in the same shape.
    pub async fn keep_alive_with_video(
        mut self,
        mut on_senders: impl FnMut(std::collections::HashMap<u64, String>),
        mut on_video: impl FnMut(std::collections::HashMap<u64, String>),
    ) {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        while let Some(Ok(msg)) = self.stream.next().await {
            match msg {
                Message::Ping(p) => {
                    if self.stream.send(Message::Pong(p)).await.is_err() {
                        return;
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

    /// `data` is a string holding JSON. Nesting it instead parses as an empty
    /// object rather than failing, so this is pinned both ways.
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
        // The inner JSON is escaped, which is what proves it is a string.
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
        assert_eq!(joined.call_alone_timeout_seconds, 300);
        let udp = joined.audio_transport.unwrap().udp.unwrap();
        assert_eq!(udp.session, 7);
        assert_eq!(udp.addrs.len(), 2);
        assert_eq!(
            udp.start_line(PERIOD_FRAMES),
            "start 7 AAAA 960 10.0.0.1:3478 10.0.0.2:3478"
        );
    }

    /// An SFU without AUDIO_UDP_PORT sends the transport with no `udp`, and
    /// an older one sends no transport at all. Neither is an error.
    #[test]
    fn room_joined_without_the_udp_half() {
        let no_udp = r#"{"message":"ok","audio_transport":{"urls":[],"certHash":"","ticket":"t"}}"#;
        let joined: RoomJoined = Envelope { event: "room_joined".into(), data: no_udp.into() }
            .payload()
            .unwrap();
        assert!(joined.audio_transport.unwrap().udp.is_none());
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

    /// The server connection gets a plain string on room_joined where a client
    /// gets an object. Reading it as an object must not panic.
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
    fn period_is_frames_not_milliseconds() {
        let mut udp = AudioUdp { addrs: vec!["h:1".into()], session: 1, key: "k".into(), ws: false, ws_url: None };
        assert!(udp.start_line(PERIOD_FRAMES).contains(" 960 "));
        udp.ws_url = Some("ws://h/audio-ws?ticket=t".into());
        assert_eq!(udp.start_line(PERIOD_FRAMES), "start 1 k 960 h:1 ws://h/audio-ws?ticket=t");
        assert_eq!(PERIOD_FRAMES, 960, "20ms at 48kHz");
    }
}
