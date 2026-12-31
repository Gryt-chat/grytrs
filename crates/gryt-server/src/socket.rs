use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use rand_core::{OsRng, RngCore};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

pub const PING_INTERVAL: Duration = Duration::from_millis(15_000);
pub const PING_TIMEOUT: Duration = Duration::from_millis(10_000);
static PROXY_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const MAX_PAYLOAD: usize = 1_000_000;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(45_000);
// Each server:join restarts it, since a joiner waiting for approval asks again every minute.
const IDENTIFY_TIMEOUT: Duration = Duration::from_millis(if cfg!(test) { 1_000 } else { 120_000 });

#[derive(Debug, PartialEq)]
pub enum Inbound {
    Close,
    Ping,
    Pong,
    Connect(Option<Value>),
    Disconnect,
    Event { name: String, args: Vec<Value>, ack: Option<u64> },
    BinaryEvent { name: String, args: Vec<Value>, ack: Option<u64>, attachments: usize },
}

const MAX_ATTACHMENTS: usize = 10;

static NONCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(random_id);

pub fn binary(bytes: &[u8]) -> Value {
    json!({ "$binary": base64::engine::general_purpose::STANDARD.encode(bytes), "$nonce": *NONCE })
}

pub fn bytes(v: &Value) -> Option<Vec<u8>> {
    let o = v.as_object().filter(|o| o.len() == 2 && o.get("$nonce").and_then(Value::as_str) == Some(NONCE.as_str()))?;
    base64::engine::general_purpose::STANDARD.decode(o.get("$binary")?.as_str()?).ok()
}

fn reconstruct(v: Value, parts: &[Vec<u8>]) -> Option<Value> {
    match v {
        Value::Object(o) if o.get("_placeholder") == Some(&Value::Bool(true)) => {
            let n = o.get("num").and_then(Value::as_f64).filter(|n| n.fract() == 0.0 && *n >= 0.0)?;
            parts.get(n as usize).map(|b| binary(b))
        }
        Value::Array(a) => a.into_iter().map(|x| reconstruct(x, parts)).collect::<Option<Vec<_>>>().map(Value::Array),
        Value::Object(o) => o.into_iter().map(|(k, x)| reconstruct(x, parts).map(|x| (k, x))).collect::<Option<serde_json::Map<_, _>>>().map(Value::Object),
        other => Some(other),
    }
}

fn deconstruct(v: Value, parts: &mut Vec<Vec<u8>>) -> Value {
    if let Some(b) = bytes(&v) {
        parts.push(b);
        return json!({ "_placeholder": true, "num": parts.len() - 1 });
    }
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(|x| deconstruct(x, parts)).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, x)| (k, deconstruct(x, parts))).collect()),
        other => other,
    }
}

fn encode(kind: u8, id: Option<u64>, data: Value) -> Vec<Frame> {
    let mut parts = Vec::new();
    let data = deconstruct(data, &mut parts);
    let id = id.map(|i| i.to_string()).unwrap_or_default();
    let head = if parts.is_empty() { format!("4{kind}{id}{data}") } else { format!("4{}{}-{id}{data}", kind + 3, parts.len()) };
    std::iter::once(Frame::Text(head)).chain(parts.into_iter().map(Frame::Binary)).collect()
}

enum Frame {
    Text(String),
    Binary(Vec<u8>),
}

impl Frame {
    fn len(&self) -> usize {
        match self {
            Frame::Text(t) => t.len(),
            Frame::Binary(b) => b.len(),
        }
    }
}

pub fn decode(frame: &str) -> Option<Inbound> {
    let (engine, rest) = frame.split_at_checked(1)?;
    match engine {
        "1" => return Some(Inbound::Close),
        "2" => return Some(Inbound::Ping),
        "3" => return Some(Inbound::Pong),
        "4" => {}
        _ => return None,
    }
    let (kind, rest) = rest.split_at_checked(1)?;
    let body = match rest.strip_prefix('/') {
        Some(_) => rest.strip_prefix("/,").or((rest == "/").then_some(""))?,
        None => rest,
    };
    match kind {
        "0" if body.is_empty() => Some(Inbound::Connect(None)),
        "0" => serde_json::from_str::<Value>(body).ok().filter(Value::is_object).map(|v| Inbound::Connect(Some(v))),
        "1" => Some(Inbound::Disconnect),
        "2" => {
            let (name, args, ack) = event_body(body)?;
            Some(Inbound::Event { name, args, ack })
        }
        // The count comes before the namespace, so `45` is matched on the raw rest.
        "5" => {
            let (count, after) = rest.split_once('-')?;
            let attachments: usize = count.parse().ok().filter(|n| (1..=MAX_ATTACHMENTS).contains(n))?;
            let body = match after.strip_prefix('/') {
                Some(_) => after.strip_prefix("/,")?,
                None => after,
            };
            let (name, args, ack) = event_body(body)?;
            Some(Inbound::BinaryEvent { name, args, ack, attachments })
        }
        _ => None,
    }
}

fn event_body(body: &str) -> Option<(String, Vec<Value>, Option<u64>)> {
    let end = body.find(|c: char| !c.is_ascii_digit()).unwrap_or(body.len());
    let ack = if end == 0 { None } else { Some(body[..end].parse().ok()?) };
    let Value::Array(mut items) = serde_json::from_str(&body[end..]).ok()? else { return None };
    let Value::String(name) = (!items.is_empty()).then(|| items.remove(0))? else { return None };
    Some((name, items, ack))
}

fn random_id() -> String {
    let mut b = [0u8; 15];
    OsRng.fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn open_packet(sid: &str) -> String {
    let v = json!({
        "sid": sid,
        "upgrades": [],
        "pingInterval": PING_INTERVAL.as_millis() as u64,
        "pingTimeout": PING_TIMEOUT.as_millis() as u64,
        "maxPayload": MAX_PAYLOAD,
    });
    format!("0{v}")
}

static NEXT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const OUTBOX_FRAMES: usize = 4096;
const OUTBOX_BYTES: usize = 64 << 20;
// What a client that never answers a ping gets.
const STALLED: Duration = Duration::from_millis(25_000);

static PER_IP: std::sync::Mutex<Option<std::collections::HashMap<String, usize>>> = std::sync::Mutex::new(None);

pub struct IpSlot(String);

impl IpSlot {
    pub fn claim(ip: &str, max: usize) -> Option<IpSlot> {
        let mut lock = PER_IP.lock().unwrap();
        let n = lock.get_or_insert_default().entry(ip.to_string()).or_default();
        if *n >= max {
            return None;
        }
        *n += 1;
        Some(IpSlot(ip.to_string()))
    }
}

impl Drop for IpSlot {
    fn drop(&mut self) {
        let mut lock = PER_IP.lock().unwrap();
        let all = lock.get_or_insert_default();
        if let Some(n) = all.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.0);
            }
        }
    }
}

#[derive(Clone)]
pub struct Conn {
    pub id: String,
    pub host: Option<String>,
    pub user_agent: Option<String>,
    pub seq: u64,
    pub connected_at: i64,
    pub ip: String,
    pub own_address: bool,
    out: mpsc::Sender<Option<Frame>>,
    queued: Arc<AtomicUsize>,
    slow: Arc<tokio::sync::Notify>,
}

impl Conn {
    #[cfg(test)]
    pub(crate) fn test(id: &str) -> Conn {
        let (out, _) = mpsc::channel(64);
        Conn { id: id.into(), host: None, user_agent: None, seq: 0, connected_at: 0, ip: String::new(), own_address: false, out, queued: Default::default(), slow: Default::default() }
    }

    fn push(&self, frame: Option<Frame>) {
        let size = frame.as_ref().map_or(0, Frame::len);
        let before = self.queued.fetch_add(size, Ordering::Relaxed);
        if before > OUTBOX_BYTES || matches!(self.out.try_send(frame), Err(mpsc::error::TrySendError::Full(_))) {
            self.slow.notify_one();
        }
    }

    #[track_caller]
    pub fn emit(&self, event: &str, data: Value) {
        self.emit_args(event, vec![data]);
    }

    #[track_caller]
    pub fn emit_args(&self, event: &str, mut args: Vec<Value>) {
        if event.ends_with(":error") {
            say_where(event, &mut args, std::panic::Location::caller());
        }
        let mut frame = vec![Value::from(event)];
        frame.extend(args);
        for f in encode(2, None, Value::Array(frame)) {
            self.push(Some(f));
        }
    }

    pub fn ack(&self, id: u64, data: Value) {
        for f in encode(3, Some(id), Value::Array(vec![data])) {
            self.push(Some(f));
        }
    }

    pub fn disconnect(&self) {
        self.push(Some(Frame::Text("41".into())));
        self.push(None);
    }
}

// Tells the app's log and ours which line refused it. The first argument is left as it is, for older clients.
fn say_where(event: &str, args: &mut Vec<Value>, from: &std::panic::Location) {
    let at = format!("{}:{}", from.file().rsplit(['/', '\\']).next().unwrap_or_default(), from.line());
    if args.first().is_some_and(|a| a["error"] != "rate_limited") {
        eprintln!("refused  {event} {} at {at}", gryt_core::server_error::brief(&args[0]));
    }
    match args.get_mut(1) {
        Some(Value::Object(about)) => drop(about.insert("at".into(), at.into())),
        Some(_) => {}
        None => args.push(json!({ "at": at })),
    }
}

pub trait Handler: Send + Sync + 'static {
    fn connected(&self, conn: &Conn, auth: Option<Value>) -> impl Future<Output = ()> + Send;
    fn event(&self, conn: &Conn, name: &str, args: Vec<Value>, ack: Option<u64>) -> impl Future<Output = ()> + Send;
    fn disconnected(&self, conn: &Conn);
    fn identified(&self, conn: &Conn) -> bool;
}

async fn sent<S: AsyncRead + AsyncWrite + Unpin>(ws: &mut WebSocketStream<S>, msg: Message, slow: &tokio::sync::Notify) -> bool {
    tokio::select! {
        done = tokio::time::timeout(STALLED, ws.send(msg)) => matches!(done, Ok(Ok(()))),
        _ = slow.notified() => false,
    }
}

pub async fn run<S: AsyncRead + AsyncWrite + Unpin, H: Handler>(mut ws: WebSocketStream<S>, (host, user_agent): (Option<String>, Option<String>), from: (String, bool), handler: Arc<H>) {
    let engine_sid = random_id();
    if ws.send(Message::text(open_packet(&engine_sid))).await.is_err() {
        return;
    }
    let (out, mut outbox) = mpsc::channel::<Option<Frame>>(OUTBOX_FRAMES);
    let (queued, slow) = (Arc::new(AtomicUsize::new(0)), Arc::new(tokio::sync::Notify::new()));
    let mut conn: Option<Conn> = None;
    let connect_deadline = tokio::time::sleep(CONNECT_TIMEOUT);
    tokio::pin!(connect_deadline);
    let mut next_ping = tokio::time::interval_at(tokio::time::Instant::now() + PING_INTERVAL, PING_INTERVAL);
    let mut pong_due: Option<tokio::time::Instant> = None;
    let mut identify_by: Option<tokio::time::Instant> = None;
    type Pending = (String, Vec<Value>, Option<u64>, usize, Vec<Vec<u8>>);
    let mut pending: Option<Pending> = None;

    loop {
        let pong_wait = async {
            match pong_due {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        let identify_wait = async {
            match identify_by {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = &mut connect_deadline, if conn.is_none() => break,
            _ = slow.notified() => break,
            Some(frame) = outbox.recv() => {
                queued.fetch_sub(frame.as_ref().map_or(0, Frame::len), Ordering::Relaxed);
                let msg = match frame {
                    Some(Frame::Text(t)) => Message::text(t),
                    Some(Frame::Binary(b)) => Message::binary(b),
                    None => break,
                };
                if !sent(&mut ws, msg, &slow).await { break }
            }
            _ = pong_wait => break,
            _ = identify_wait => {
                if !conn.as_ref().is_some_and(|c| handler.identified(c)) { break }
                identify_by = None;
            }
            _ = next_ping.tick(), if pong_due.is_none() => {
                if !sent(&mut ws, Message::text("2"), &slow).await { break }
                pong_due = Some(tokio::time::Instant::now() + PING_TIMEOUT);
            }
            msg = ws.next() => {
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Binary(b))) => {
                        let Some((_, _, _, want, parts)) = pending.as_mut() else { break };
                        parts.push(b.to_vec());
                        if parts.len() < *want {
                            continue;
                        }
                        let (name, args, ack, _, parts) = pending.take().expect("checked");
                        let Some(Value::Array(args)) = reconstruct(Value::Array(args), &parts) else { break };
                        if let Some(c) = conn.as_ref() {
                            handler.event(c, &name, args, ack).await;
                        }
                        continue;
                    }
                    _ => break,
                };
                let decoded = decode(text.as_str());
                if pending.is_some() && !matches!(decoded, Some(Inbound::Pong)) {
                    break;
                }
                match decoded {
                    Some(Inbound::BinaryEvent { name, args, ack, attachments }) if conn.is_some() => {
                        pending = Some((name, args, ack, attachments, Vec::new()));
                    }
                    Some(Inbound::Pong) => {
                        pong_due = None;
                        next_ping.reset();
                    }
                    Some(Inbound::Connect(auth)) if conn.is_none() => {
                        let id = random_id();
                        if ws.send(Message::text(format!("40{}", json!({ "sid": id })))).await.is_err() { break }
                        if !from.1 && !PROXY_WARNED.swap(true, Ordering::Relaxed) {
                            eprintln!("Sockets arrive through a proxy but GRYT_TRUSTED_PROXY_HOPS is 0, so every member shares {} for rate limits and bans. Set it to the number of proxies in front of this server.", from.0);
                        }
                        identify_by = Some(tokio::time::Instant::now() + IDENTIFY_TIMEOUT);
                        let c = conn.insert(Conn { id, host: host.clone(), user_agent: user_agent.clone(), seq: NEXT_SEQ.fetch_add(1, Ordering::Relaxed), connected_at: crate::time::now_ms(), ip: from.0.clone(), own_address: from.1, out: out.clone(), queued: queued.clone(), slow: slow.clone() });
                        handler.connected(c, auth).await;
                    }
                    Some(Inbound::Event { name, args, ack }) if conn.is_some() => {
                        if name == "server:join" && identify_by.is_some() {
                            identify_by = Some(tokio::time::Instant::now() + IDENTIFY_TIMEOUT);
                        }
                        handler.event(conn.as_ref().expect("checked"), &name, args, ack).await;
                    }
                    // v4 clients never ping; engine.io closes on "invalid heartbeat direction".
                    Some(Inbound::Close | Inbound::Disconnect | Inbound::Ping) | None => break,
                    // Events before `40` have no socket, and socket.io drops them too.
                    Some(Inbound::Connect(_) | Inbound::Event { .. } | Inbound::BinaryEvent { .. }) => {}
                }
            }
        }
    }
    if let Some(conn) = &conn {
        handler.disconnected(conn);
    }
    let _ = tokio::time::timeout(PING_TIMEOUT, ws.close(None)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_holds_at_most_its_share_of_sockets() {
        let a = IpSlot::claim("203.0.113.7", 2).unwrap();
        let b = IpSlot::claim("203.0.113.7", 2).unwrap();
        assert!(IpSlot::claim("203.0.113.7", 2).is_none());
        assert!(IpSlot::claim("203.0.113.8", 2).is_some());
        drop(a);
        assert!(IpSlot::claim("203.0.113.7", 2).is_some());
        drop(b);
    }

    #[test]
    fn a_full_outbox_tells_the_socket_to_close() {
        let (out, _outbox) = mpsc::channel(1);
        let slow = Arc::new(tokio::sync::Notify::new());
        let c = Conn { id: "c".into(), host: None, user_agent: None, seq: 0, connected_at: 0, ip: String::new(), own_address: false, out, queued: Default::default(), slow: slow.clone() };
        c.emit("a", json!(1));
        c.emit("b", json!(2));
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async { tokio::time::timeout(Duration::from_millis(50), slow.notified()).await.expect("told to close") });
    }

    #[test]
    fn an_outbox_is_full_by_bytes_too_but_takes_one_large_frame() {
        let (out, _outbox) = mpsc::channel(8);
        let c = Conn { out, ..Conn::test("c") };
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let told = || rt.block_on(async { tokio::time::timeout(Duration::from_millis(50), c.slow.notified()).await.is_ok() });
        c.push(Some(Frame::Binary(vec![0; OUTBOX_BYTES + 1])));
        assert!(!told());
        c.push(Some(Frame::Text("2".into())));
        assert!(told());
    }

    #[test]
    fn a_send_ends_when_the_socket_is_told_to_close() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async {
            let (ours, _theirs) = tokio::io::duplex(16);
            let mut ws = WebSocketStream::from_raw_socket(ours, tokio_tungstenite::tungstenite::protocol::Role::Server, None).await;
            let slow = tokio::sync::Notify::new();
            let sending = sent(&mut ws, Message::text("x".repeat(1_000)), &slow);
            tokio::pin!(sending);
            assert!(tokio::time::timeout(Duration::from_millis(50), &mut sending).await.is_err());
            slow.notify_one();
            assert!(!sending.await);
        });
    }

    fn from_corpus(v: &Value) -> Value {
        match v {
            Value::Object(o) if o.len() == 1 && o.contains_key("hex") => {
                let h = o["hex"].as_str().unwrap();
                binary(&(0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect::<Vec<_>>())
            }
            Value::Array(a) => Value::Array(a.iter().map(from_corpus).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), from_corpus(x))).collect()),
            other => other.clone(),
        }
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn binary_packets_match_socket_io_parser() {
        let corpus: Vec<Value> = serde_json::from_str(include_str!("binary_corpus.json")).unwrap();
        for c in &corpus {
            let data = from_corpus(&c["data"]);
            let id = c["id"].as_u64();
            let want: Vec<String> = c["frames"].as_array().unwrap().iter().map(|f| f.get("text").map_or_else(|| format!("bin:{}", f["hex"].as_str().unwrap()), |t| format!("4{}", t.as_str().unwrap()))).collect();
            let got: Vec<String> = encode(c["kind"].as_u64().unwrap() as u8, id, data.clone())
                .into_iter()
                .map(|f| match f {
                    Frame::Text(t) => t,
                    Frame::Binary(b) => format!("bin:{}", hex(&b)),
                })
                .collect();
            assert_eq!(got, want, "encoding {}", c["data"]);
            if c["kind"] != 2 {
                continue;
            }
            let parts: Vec<Vec<u8>> = c["frames"].as_array().unwrap()[1..].iter().map(|f| from_corpus(&json!({ "hex": f["hex"] }))).map(|v| bytes(&v).unwrap()).collect();
            let (name, args, ack) = match decode(&want[0]).unwrap() {
                Inbound::BinaryEvent { name, args, ack, attachments } => {
                    assert_eq!(attachments, parts.len());
                    (name, reconstruct(Value::Array(args), &parts).unwrap(), ack)
                }
                Inbound::Event { name, args, ack } => (name, Value::Array(args), ack),
                other => panic!("{other:?}"),
            };
            let mut full = vec![Value::from(name)];
            full.extend(args.as_array().unwrap().iter().cloned());
            assert_eq!(Value::Array(full), data);
            assert_eq!(ack, id);
        }
    }

    #[test]
    fn only_real_parts_read_as_bytes() {
        assert_eq!(bytes(&binary(b"ok")), Some(b"ok".to_vec()));
        assert_eq!(bytes(&json!({ "$binary": "b2s=", "$nonce": "guess" })), None);
        assert_eq!(reconstruct(json!([{ "_placeholder": true, "num": 1 }]), &[vec![1]]), None);
        assert_eq!(decode("4511-[\"x\"]"), None);
    }

    #[test]
    fn decodes_what_clients_send() {
        assert_eq!(decode("40"), Some(Inbound::Connect(None)));
        assert_eq!(decode("40/,"), Some(Inbound::Connect(None)));
        assert_eq!(decode(r#"40{"token":"t"}"#), Some(Inbound::Connect(Some(json!({"token":"t"})))));
        assert_eq!(decode("3"), Some(Inbound::Pong));
        assert_eq!(decode("41"), Some(Inbound::Disconnect));
        assert_eq!(
            decode(r#"42["server:join",{"a":1}]"#),
            Some(Inbound::Event { name: "server:join".into(), args: vec![json!({"a":1})], ack: None })
        );
        assert_eq!(
            decode(r#"4217["chat:fetch"]"#),
            Some(Inbound::Event { name: "chat:fetch".into(), args: vec![], ack: Some(17) })
        );
    }

    #[test]
    fn rejects_what_gryt_never_sends() {
        for f in ["", "4", "40/admin,", "40[1]", "42{}", "42[1]", "42[]", "6", "45", "4299999999999999999999[\"x\"]", "é"] {
            assert_eq!(decode(f), None, "{f}");
        }
    }

    #[test]
    fn open_packet_carries_the_ts_heartbeat() {
        let v: Value = serde_json::from_str(&open_packet("abc")[1..]).unwrap();
        assert_eq!(v, json!({"sid":"abc","upgrades":[],"pingInterval":15000,"pingTimeout":10000,"maxPayload":1000000}));
        assert_eq!(random_id().len(), 20);
    }

    struct Signs(std::sync::atomic::AtomicBool);

    impl Handler for Signs {
        async fn connected(&self, _: &Conn, _: Option<Value>) {}
        async fn event(&self, _: &Conn, name: &str, _: Vec<Value>, _: Option<u64>) {
            if name == "signed:in" {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        fn disconnected(&self, _: &Conn) {}
        fn identified(&self, _: &Conn) -> bool {
            self.0.load(Ordering::Relaxed)
        }
    }

    type Client = WebSocketStream<tokio::io::DuplexStream>;

    async fn connected() -> Client {
        use tokio_tungstenite::tungstenite::protocol::Role;
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let server = WebSocketStream::from_raw_socket(ours, Role::Server, None).await;
        let mut client = WebSocketStream::from_raw_socket(theirs, Role::Client, None).await;
        tokio::spawn(run(server, (None, None), ("203.0.113.7".into(), true), Arc::new(Signs(Default::default()))));
        assert!(client.next().await.unwrap().unwrap().to_text().unwrap().starts_with('0'));
        client.send(Message::text("40")).await.unwrap();
        assert!(client.next().await.unwrap().unwrap().to_text().unwrap().starts_with("40"));
        client
    }

    async fn closed_within(ws: &mut Client, wait: Duration) -> bool {
        let until = tokio::time::Instant::now() + wait;
        loop {
            match tokio::time::timeout_at(until, ws.next()).await {
                Err(_) => return false,
                Ok(Some(Ok(Message::Text(t)))) if t.as_str() == "2" => ws.send(Message::text("3")).await.unwrap(),
                Ok(Some(Ok(Message::Text(_) | Message::Ping(_) | Message::Pong(_)))) => {}
                Ok(_) => return true,
            }
        }
    }

    #[test]
    fn a_socket_that_never_signs_in_is_closed() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let mut ws = connected().await;
            let start = tokio::time::Instant::now();
            assert!(closed_within(&mut ws, IDENTIFY_TIMEOUT * 4).await);
            assert!(start.elapsed() >= IDENTIFY_TIMEOUT);
        });
    }

    #[test]
    fn join_attempts_buy_time_and_a_signed_in_socket_stays() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let mut ws = connected().await;
            assert!(!closed_within(&mut ws, IDENTIFY_TIMEOUT / 2).await);
            ws.send(Message::text(r#"42["server:join"]"#)).await.unwrap();
            assert!(!closed_within(&mut ws, IDENTIFY_TIMEOUT * 3 / 4).await);
            ws.send(Message::text(r#"42["signed:in"]"#)).await.unwrap();
            assert!(!closed_within(&mut ws, IDENTIFY_TIMEOUT * 2).await);
        });
    }
}
