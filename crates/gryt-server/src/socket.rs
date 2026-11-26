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
}

/// What a client may send. Binary attachments wait for the slice that needs them.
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
            let end = body.find(|c: char| !c.is_ascii_digit()).unwrap_or(body.len());
            let ack = if end == 0 { None } else { Some(body[..end].parse().ok()?) };
            let Value::Array(mut items) = serde_json::from_str(&body[end..]).ok()? else { return None };
            let Value::String(name) = (!items.is_empty()).then(|| items.remove(0))? else { return None };
            Some(Inbound::Event { name, args: items, ack })
        }
        _ => None,
    }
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
    /// Connection order, which is the order TS lists clients in.
    pub seq: u64,
    /// `socket.handshake.issued`, in ms: a socket that came after a drop may be the same app back.
    pub connected_at: i64,
    out: mpsc::UnboundedSender<Option<String>>,
}

impl Conn {
    pub fn emit(&self, event: &str, data: Value) {
        self.emit_args(event, vec![data]);
    }

    /// `socket.emit(event, a, b)`: each argument its own array element.
    pub fn emit_args(&self, event: &str, args: Vec<Value>) {
        let mut frame = vec![Value::from(event)];
        frame.extend(args);
        let _ = self.out.send(Some(format!("42{}", Value::Array(frame))));
    }

    /// The client's callback for event `id`, called with `data`.
    pub fn ack(&self, id: u64, data: Value) {
        let _ = self.out.send(Some(format!("43{id}{}", Value::Array(vec![data]))));
    }

    /// `socket.disconnect(true)`: tells the client, then closes the connection.
    pub fn disconnect(&self) {
        let _ = self.out.send(Some("41".into()));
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
pub async fn run<S: AsyncRead + AsyncWrite + Unpin, H: Handler>(mut ws: WebSocketStream<S>, host: Option<String>, handler: Arc<H>) {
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
                let Some(frame) = frame else { break };
                if ws.send(Message::text(frame)).await.is_err() { break }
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
                    _ => break,
                };
                match decode(text.as_str()) {
                    Some(Inbound::Pong) => {
                        pong_due = None;
                        next_ping.reset();
                    }
                    Some(Inbound::Connect(auth)) if conn.is_none() => {
                        let id = random_id();
                        if ws.send(Message::text(format!("40{}", json!({ "sid": id })))).await.is_err() { break }
                        let c = conn.insert(Conn { id, host: host.clone(), seq: NEXT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed), connected_at: crate::time::now_ms(), out: out.clone() });
                        handler.connected(c, auth).await;
                    }
                    Some(Inbound::Event { name, args, ack }) if conn.is_some() => {
                        handler.event(conn.as_ref().expect("checked"), &name, args, ack).await;
                    }
                    // v4 clients never ping; engine.io closes on "invalid heartbeat direction".
                    Some(Inbound::Close | Inbound::Disconnect | Inbound::Ping) | None => break,
                    // Events before `40` have no socket, and socket.io drops them too.
                    Some(Inbound::Connect(_) | Inbound::Event { .. }) => {}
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
