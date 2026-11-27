//! The server half of Engine.IO v4 and Socket.IO v5, WebSocket transport only.
//! The TS server runs socket.io 4.8 with pingInterval 15 s and pingTimeout 10 s.

use std::sync::Arc;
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
/// socket.io's `maxHttpBufferSize` default, which is also the WebSocket frame cap.
pub const MAX_PAYLOAD: usize = 1_000_000;
/// socket.io's `connectTimeout` default: an engine session that never sends `40` is dropped.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(45_000);

#[derive(Debug, PartialEq)]
pub enum Inbound {
    Close,
    Ping,
    Pong,
    Connect(Option<Value>),
    Disconnect,
    Event { name: String, args: Vec<Value>, ack: Option<u64> },
    /// `45<n>-`: an event whose `n` binary parts follow as their own frames.
    BinaryEvent { name: String, args: Vec<Value>, ack: Option<u64>, attachments: usize },
}

/// socket.io-parser's `maxAttachments`: more, and it closes the connection.
const MAX_ATTACHMENTS: usize = 10;

/// What a binary part becomes in a handler's `Value`. The nonce is this process's, so JSON a
/// client sends can't pass for bytes, as `asBytes` takes only a real Buffer.
static NONCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(random_id);

/// Bytes for `emit`, sent as a binary part.
pub fn binary(bytes: &[u8]) -> Value {
    json!({ "$binary": base64::engine::general_purpose::STANDARD.encode(bytes), "$nonce": *NONCE })
}

/// `asBytes`: the bytes a client sent as a binary part, or None for anything else.
pub fn bytes(v: &Value) -> Option<Vec<u8>> {
    let o = v.as_object().filter(|o| o.len() == 2 && o.get("$nonce").and_then(Value::as_str) == Some(NONCE.as_str()))?;
    base64::engine::general_purpose::STANDARD.decode(o.get("$binary")?.as_str()?).ok()
}

/// `_reconstructPacket`: a placeholder outside the parts received is "illegal attachments".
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

/// `_deconstructPacket`: binary markers out to placeholders, in the order they're met.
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

/// A packet out: its text frame, then any binary parts. `kind` is `2` for an event, `3` for an ack.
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

/// What a client may send. A binary event's parts arrive as the frames after it.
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

/// One connected socket, as a handler sees it. A clone writes to the same socket.
#[derive(Clone)]
pub struct Conn {
    pub id: String,
    /// The upgrade request's `Host`, which the TS server reads as `socket.handshake.headers.host`.
    pub host: Option<String>,
    pub user_agent: Option<String>,
    /// Connection order, which is the order TS lists clients in.
    pub seq: u64,
    /// `socket.handshake.issued`, in ms: a socket that came after a drop may be the same app back.
    pub connected_at: i64,
    /// `getClientIp()` and `clientAddressIsOwn()`, settled at the upgrade.
    pub ip: String,
    pub own_address: bool,
    out: mpsc::UnboundedSender<Option<Frame>>,
}

impl Conn {
    pub fn emit(&self, event: &str, data: Value) {
        self.emit_args(event, vec![data]);
    }

    /// `socket.emit(event, a, b)`: each argument its own array element.
    pub fn emit_args(&self, event: &str, args: Vec<Value>) {
        let mut frame = vec![Value::from(event)];
        frame.extend(args);
        for f in encode(2, None, Value::Array(frame)) {
            let _ = self.out.send(Some(f));
        }
    }

    /// The client's callback for event `id`, called with `data`.
    pub fn ack(&self, id: u64, data: Value) {
        for f in encode(3, Some(id), Value::Array(vec![data])) {
            let _ = self.out.send(Some(f));
        }
    }

    /// `socket.disconnect(true)`: tells the client, then closes the connection.
    pub fn disconnect(&self) {
        let _ = self.out.send(Some(Frame::Text("41".into())));
        let _ = self.out.send(None);
    }
}

pub trait Handler: Send + Sync + 'static {
    /// After `40`, with the `auth` the client sent in it.
    fn connected(&self, conn: &Conn, auth: Option<Value>) -> impl Future<Output = ()> + Send;
    /// Awaited before the next frame is read, so one socket's events run in order.
    fn event(&self, conn: &Conn, name: &str, args: Vec<Value>, ack: Option<u64>) -> impl Future<Output = ()> + Send;
    fn disconnected(&self, conn: &Conn);
}

/// One engine session, from the open packet until either side goes away.
pub async fn run<S: AsyncRead + AsyncWrite + Unpin, H: Handler>(mut ws: WebSocketStream<S>, (host, user_agent): (Option<String>, Option<String>), from: (String, bool), handler: Arc<H>) {
    let engine_sid = random_id();
    if ws.send(Message::text(open_packet(&engine_sid))).await.is_err() {
        return;
    }
    let (out, mut outbox) = mpsc::unbounded_channel();
    let mut conn: Option<Conn> = None;
    let connect_deadline = tokio::time::sleep(CONNECT_TIMEOUT);
    tokio::pin!(connect_deadline);
    let mut next_ping = tokio::time::interval_at(tokio::time::Instant::now() + PING_INTERVAL, PING_INTERVAL);
    let mut pong_due: Option<tokio::time::Instant> = None;
    type Pending = (String, Vec<Value>, Option<u64>, usize, Vec<Vec<u8>>);
    let mut pending: Option<Pending> = None;

    loop {
        let pong_wait = async {
            match pong_due {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = &mut connect_deadline, if conn.is_none() => break,
            Some(frame) = outbox.recv() => {
                let msg = match frame {
                    Some(Frame::Text(t)) => Message::text(t),
                    Some(Frame::Binary(b)) => Message::binary(b),
                    None => break,
                };
                if ws.send(msg).await.is_err() { break }
            }
            _ = pong_wait => break,
            _ = next_ping.tick(), if pong_due.is_none() => {
                if ws.send(Message::text("2")).await.is_err() { break }
                pong_due = Some(tokio::time::Instant::now() + PING_TIMEOUT);
            }
            msg = ws.next() => {
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    // A part for the binary event waiting on it; one with none waiting is a parse error.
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
                // socket.io-parser refuses any other packet while it's waiting for parts.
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
                        let c = conn.insert(Conn { id, host: host.clone(), user_agent: user_agent.clone(), seq: NEXT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed), connected_at: crate::time::now_ms(), ip: from.0.clone(), own_address: from.1, out: out.clone() });
                        handler.connected(c, auth).await;
                    }
                    Some(Inbound::Event { name, args, ack }) if conn.is_some() => {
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
    let _ = ws.close(None).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `{ "hex": "..." }` in the corpus is a Buffer; here it's the binary marker.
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
}
