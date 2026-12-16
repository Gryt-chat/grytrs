use std::net::UdpSocket;
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use gryt_sfu::seal::{self, FROM_SFU, TO_SFU};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const PUBLIC: u16 = 6240;
const CONTROL: u16 = 6241;
const AUDIO_UDP: u16 = 6242;
const AUDIO_TRANSPORT: u16 = 6243;
const ROOM_EVENTS: [&str; 3] = ["room_joined", "webrtc_audio_wanted", "audio_senders"];

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn frame(event: &str, data: &Value) -> Message {
    Message::Text(json!({ "event": event, "data": data.to_string() }).to_string().into())
}

async fn events(ws: &mut Ws, wait: Duration) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    while let Ok(Some(Ok(m))) = tokio::time::timeout(wait, ws.next()).await {
        if let Message::Text(t) = m {
            let v: Value = serde_json::from_str(&t).unwrap();
            let data = serde_json::from_str(v["data"].as_str().unwrap()).unwrap_or(Value::Null);
            out.push((v["event"].as_str().unwrap().to_string(), data));
        }
    }
    out
}

async fn join(user: &str) -> (Ws, Value) {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{PUBLIC}")).await.unwrap();
    ws.send(frame("client_join", &json!({ "room_id": "srv_voice", "server_id": "srv", "server_password": "sec", "user_id": user }))).await.unwrap();
    let Ok(Some(Ok(Message::Text(t)))) = tokio::time::timeout(Duration::from_secs(2), ws.next()).await else { panic!("no answer to client_join") };
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["event"], "room_joined");
    (ws, serde_json::from_str(v["data"].as_str().unwrap()).unwrap())
}

struct Session {
    sock: UdpSocket,
    id: u32,
    key: ring::aead::LessSafeKey,
}

impl Session {
    fn open(joined: &Value) -> Session {
        let udp = &joined["audio_transport"]["udp"];
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(udp["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        Session { sock, id: udp["session"].as_u64().unwrap() as u32, key: seal::key(&raw) }
    }

    fn send(&self, counter: u32, opus: &[u8]) {
        self.sock.send_to(&seal::seal(&self.key, TO_SFU, self.id, counter, &[1, 0, 0, 0, 0, 0, 0, 0], opus), ("127.0.0.1", AUDIO_UDP)).unwrap();
    }

    fn answer_ping(&self, counter: u32) {
        let ping = self.receive();
        assert_eq!((ping[0], ping.len()), (1, 5), "the SFU sent something other than its ping to an unproven address");
        let pong = [&[2], &ping[1..5], &[0, 0][..]].concat();
        self.sock.send_to(&seal::seal(&self.key, TO_SFU, self.id, counter, &[1, 2, 0, 0, 0, 0, 0, 0], &pong), ("127.0.0.1", AUDIO_UDP)).unwrap();
    }

    fn receive(&self) -> Vec<u8> {
        self.receive_within(Duration::from_secs(2)).expect("nothing heard")
    }

    fn receive_within(&self, wait: Duration) -> Option<Vec<u8>> {
        self.sock.set_read_timeout(Some(wait)).unwrap();
        let mut buf = [0u8; 2048];
        loop {
            let n = self.sock.recv(&mut buf).ok()?;
            let (_, opus) = seal::open(&self.key, FROM_SFU, &buf[..n], 12, &mut Default::default()).unwrap();
            if !opus.is_empty() {
                return Some(opus);
            }
        }
    }
}

fn names(events: &[(String, Value)]) -> Vec<&str> {
    events.iter().map(|(e, _)| e.as_str()).collect()
}

fn last_wanted(events: &[(String, Value)]) -> Option<bool> {
    events.iter().rev().find(|(e, _)| e == "webrtc_audio_wanted").map(|(_, d)| d["wanted"] == true)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn own_transport_clients_get_no_webrtc_signalling_and_hear_each_other() {
    let env = [
        ("PORT", PUBLIC.to_string()),
        ("SFU_CONTROL_PORT", CONTROL.to_string()),
        ("SFU_CONTROL_HOST", "127.0.0.1".into()),
        ("AUDIO_UDP_PORT", AUDIO_UDP.to_string()),
        ("AUDIO_TRANSPORT_PORT", AUDIO_TRANSPORT.to_string()),
        ("ICE_ADVERTISE_IP", "127.0.0.1".into()),
        ("SFU_METRICS_PORT", "0".into()),
        ("DEBUG", "false".into()),
        ("SFU_REQUIRE_CLIENT_TOKEN", "false".into()),
    ];
    let mut cfg = gryt_sfu::config::Config::from(&env.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).unwrap();
    cfg.public_host = "127.0.0.1".into();
    tokio::spawn(gryt_sfu::http::run(cfg));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (mut server, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{CONTROL}/server")).await.unwrap();
    server.send(frame("server_register", &json!({ "server_id": "srv", "server_password": "sec", "room_id": "srv_voice" }))).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let (mut ws_a, joined_a) = join("a").await;
    let (mut ws_b, joined_b) = join("b").await;
    let (a, b) = (Session::open(&joined_a), Session::open(&joined_b));
    b.send(1, &[]);
    b.answer_ping(2);
    tokio::time::sleep(Duration::from_millis(100)).await;
    a.send(1, b"opus");
    assert_eq!(b.receive(), b"opus");

    let speak = |caps: &[&str]| frame("user_capabilities", &json!({ "server_id": "srv", "server_password": "sec", "room_id": "srv_voice", "user_id": "a", "capabilities": caps }));
    server.send(speak(&[])).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    a.send(2, b"muted");
    assert_eq!(b.receive_within(Duration::from_millis(300)), None, "a sender without speak was heard");
    server.send(speak(&["speak"])).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    a.send(3, b"back");
    assert_eq!(b.receive(), b"back");

    let (mut other, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{CONTROL}/server")).await.unwrap();
    other.send(frame("server_register", &json!({ "server_id": "other", "server_password": "sec2", "room_id": "other_voice" }))).await.unwrap();
    for event in ["user_audio_control", "user_hidden_peers", "disconnect_user"] {
        other.send(frame(event, &json!({ "server_id": "other", "server_password": "sec2", "room_id": "srv_voice", "user_id": "b", "is_deafened": true, "hidden": ["a"] }))).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    a.send(4, b"still");
    assert_eq!(b.receive(), b"still", "another server on this SFU reached into srv's room");

    let (seen_a, seen_b) = (events(&mut ws_a, Duration::from_millis(500)).await, events(&mut ws_b, Duration::from_millis(500)).await);
    for seen in [&seen_a, &seen_b] {
        assert!(names(seen).iter().all(|e| ROOM_EVENTS.contains(e)), "unexpected events: {:?}", names(seen));
        assert_eq!(last_wanted(seen), Some(false));
    }

    let (mut ws_c, joined_c) = join("c").await;
    assert!(joined_c["audio_transport"]["udp"]["session"].is_u64());
    let seen_c = events(&mut ws_c, Duration::from_millis(500)).await;
    assert!(names(&seen_c).iter().all(|e| ROOM_EVENTS.contains(e)), "unexpected events: {:?}", names(&seen_c));
    assert_eq!(last_wanted(&events(&mut ws_a, Duration::from_millis(300)).await), Some(true));

    ws_c.close(None).await.unwrap();
    let seen_a = events(&mut ws_a, Duration::from_millis(500)).await;
    assert!(names(&seen_a).iter().all(|e| ROOM_EVENTS.contains(e)), "unexpected events: {:?}", names(&seen_a));
    assert_eq!(last_wanted(&seen_a), Some(false));

    let media = |joined: &Value| format!("ws://127.0.0.1:{PUBLIC}/audio-ws?ticket={}", joined["audio_transport"]["ticket"].as_str().unwrap());
    match tokio_tungstenite::connect_async(media(&joined_c)).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(res)) => assert_eq!(res.status(), 401),
        other => panic!("a ticket was redeemed after its peer left: {:?}", other.map(|_| ())),
    }
    assert!(tokio_tungstenite::connect_async(media(&joined_a)).await.is_ok(), "a peer still in the room lost its ticket");
}
