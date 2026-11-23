//! The Engine.IO v4 and Socket.IO v5 subset Gryt actually uses, as a codec.
//!
//! Gryt's server is socket.io 4.8.3 and every client connects with
//! `transports: ["websocket"]`, so there is no polling transport and no upgrade
//! to negotiate. Acks and binary attachments are only what the `mls:*` requests
//! need: our requests carry an ack id, and the answers and pushes may carry bytes.
//!
//! Wire format over one WebSocket: an Engine.IO digit, then for a MESSAGE a
//! Socket.IO digit, then an optional `/namespace,`, then JSON.
//!
//! ```text
//! 0{"sid":"..","pingInterval":25000,"pingTimeout":20000}   open
//! 40                                                       connect
//! 40{"sid":".."}                                           connected
//! 42["server:join",{"nickname":"Sivert"}]                  event
//! 2 / 3                                                    server pings, we pong
//! ```

use serde_json::Value;

/// `?EIO=4&transport=websocket` is not optional: without it the server answers
/// with the v3 protocol, whose ping direction is reversed.
pub const PATH: &str = "/socket.io/?EIO=4&transport=websocket";

pub fn url(host: &str, secure: bool) -> String {
    let scheme = if secure { "wss" } else { "ws" };
    format!("{scheme}://{host}{PATH}")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    /// Engine.IO OPEN, carrying the session and the heartbeat the server wants.
    Open(Handshake),
    Close,
    Ping,
    Pong,
    /// Socket.IO CONNECT. Sent bare by us, comes back with a sid.
    Connect(Option<Value>),
    Disconnect,
    Event { name: String, data: Vec<Value> },
    ConnectError(Option<Value>),
    /// The answer to a request we sent with this ack id. Placeholders in `data` name `binary`.
    Ack { id: u64, data: Vec<Value>, binary: Vec<Vec<u8>> },
    /// An event with bytes in it. Placeholders in `data` name `binary`.
    BinaryEvent { name: String, data: Vec<Value>, binary: Vec<Vec<u8>> },
    /// A header whose `expected` binary frames come next. `Reassembler` fills it in.
    AwaitingBinary { expected: usize, packet: Box<Packet> },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Handshake {
    pub sid: String,
    pub ping_interval_ms: u64,
    pub ping_timeout_ms: u64,
    pub max_payload: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum DecodeError {
    Empty,
    /// A type we deliberately do not implement. Carries the digits so a log line
    /// says which.
    Unsupported(String),
    BadJson(String),
    /// An EVENT whose array does not start with a string name.
    BadEvent,
    /// A namespace other than the default. Gryt uses only "/".
    Namespace(String),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "empty frame"),
            Self::Unsupported(t) => write!(f, "unsupported packet type {t}"),
            Self::BadJson(e) => write!(f, "bad json: {e}"),
            Self::BadEvent => write!(f, "event array does not start with a name"),
            Self::Namespace(ns) => write!(f, "unexpected namespace {ns}"),
        }
    }
}

impl std::error::Error for DecodeError {}

fn parse_json(s: &str) -> Result<Value, DecodeError> {
    serde_json::from_str(s).map_err(|e| DecodeError::BadJson(e.to_string()))
}

/// Strips a leading `/namespace,` if present. The default namespace is written
/// either as nothing or as `/,`, and both have to mean the same thing.
fn strip_namespace(rest: &str) -> Result<&str, DecodeError> {
    if !rest.starts_with('/') {
        return Ok(rest);
    }
    let (ns, after) = match rest.split_once(',') {
        Some((ns, after)) => (ns, after),
        // A namespace with no comma and no payload, e.g. "40/admin".
        None => (rest, ""),
    };
    if ns == "/" {
        Ok(after)
    } else {
        Err(DecodeError::Namespace(ns.to_string()))
    }
}

/// Leading digits, as Socket.IO writes an ack id or an attachment count.
fn digits(rest: &str) -> (Option<u64>, &str) {
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    (rest[..end].parse().ok(), &rest[end..])
}

fn event_of(body: &str) -> Result<(String, Vec<Value>), DecodeError> {
    let mut items = match parse_json(body)? {
        Value::Array(a) => a,
        _ => return Err(DecodeError::BadEvent),
    };
    if items.is_empty() {
        return Err(DecodeError::BadEvent);
    }
    match items.remove(0) {
        Value::String(name) => Ok((name, items)),
        _ => Err(DecodeError::BadEvent),
    }
}

fn args_of(body: &str) -> Result<Vec<Value>, DecodeError> {
    match parse_json(body)? {
        Value::Array(a) => Ok(a),
        _ => Err(DecodeError::BadEvent),
    }
}

pub fn decode(frame: &str) -> Result<Packet, DecodeError> {
    let mut chars = frame.chars();
    let engine = chars.next().ok_or(DecodeError::Empty)?;
    let rest = &frame[engine.len_utf8()..];

    match engine {
        '0' => {
            let v = parse_json(rest)?;
            Ok(Packet::Open(Handshake {
                sid: v["sid"].as_str().unwrap_or_default().to_string(),
                ping_interval_ms: v["pingInterval"].as_u64().unwrap_or(25_000),
                ping_timeout_ms: v["pingTimeout"].as_u64().unwrap_or(20_000),
                max_payload: v["maxPayload"].as_u64(),
            }))
        }
        '1' => Ok(Packet::Close),
        '2' => Ok(Packet::Ping),
        '3' => Ok(Packet::Pong),
        '5' | '6' => Err(DecodeError::Unsupported(engine.to_string())),
        '4' => {
            let mut inner = rest.chars();
            let kind = inner.next().ok_or(DecodeError::Empty)?;
            let mut after = &rest[kind.len_utf8()..];
            // BINARY_EVENT and BINARY_ACK: `<count>-` comes before the namespace.
            let mut expected = None;
            if kind == '5' || kind == '6' {
                let (n, tail) = digits(after);
                after = tail.strip_prefix('-').ok_or(DecodeError::Unsupported(format!("4{kind} without a count")))?;
                expected = Some(n.ok_or(DecodeError::Unsupported(format!("4{kind} without a count")))? as usize);
            }
            let body = strip_namespace(after)?;
            let packet = match kind {
                '0' => Packet::Connect((!body.is_empty()).then(|| parse_json(body)).transpose()?),
                '1' => Packet::Disconnect,
                '2' | '5' => {
                    let (id, body) = digits(body);
                    // Gryt's server never asks us for an ack.
                    if id.is_some() {
                        return Err(DecodeError::Unsupported(format!("4{kind} with ack id")));
                    }
                    let (name, data) = event_of(body)?;
                    if kind == '2' {
                        Packet::Event { name, data }
                    } else {
                        Packet::BinaryEvent { name, data, binary: Vec::new() }
                    }
                }
                '3' | '6' => {
                    let (id, body) = digits(body);
                    let id = id.ok_or(DecodeError::Unsupported(format!("4{kind} without an id")))?;
                    Packet::Ack { id, data: args_of(body)?, binary: Vec::new() }
                }
                '4' => Packet::ConnectError((!body.is_empty()).then(|| parse_json(body)).transpose()?),
                other => return Err(DecodeError::Unsupported(format!("4{other}"))),
            };
            Ok(match expected {
                Some(n) if n > 0 => Packet::AwaitingBinary { expected: n, packet: Box::new(packet) },
                _ => packet,
            })
        }
        other => Err(DecodeError::Unsupported(other.to_string())),
    }
}

pub fn encode_connect() -> String {
    "40".to_string()
}

pub fn encode_pong() -> String {
    "3".to_string()
}

/// Where attachment `num` goes in a payload, as Socket.IO writes it.
pub fn placeholder(num: usize) -> Value {
    serde_json::json!({ "_placeholder": true, "num": num })
}

/// The bytes a placeholder stands for, or None for anything else.
pub fn bytes_of<'a>(value: &Value, binary: &'a [Vec<u8>]) -> Option<&'a [u8]> {
    if value.get("_placeholder") != Some(&Value::Bool(true)) {
        return None;
    }
    binary.get(value.get("num")?.as_u64()? as usize).map(Vec::as_slice)
}

/// A request that wants an answer. With attachments it's a BINARY_EVENT, and the
/// attachments go after it as binary frames, in order.
pub fn encode_request(name: &str, data: &[Value], id: u64, attachments: usize) -> String {
    let mut arr = vec![Value::String(name.to_string())];
    arr.extend_from_slice(data);
    let json = serde_json::to_string(&Value::Array(arr)).unwrap_or_else(|_| "[]".into());
    if attachments == 0 {
        format!("42{id}{json}")
    } else {
        format!("45{attachments}-{id}{json}")
    }
}

/// Puts the binary frames that follow a header back with it.
#[derive(Debug, Default)]
pub struct Reassembler {
    waiting: Option<(usize, Packet, Vec<Vec<u8>>)>,
}

impl Reassembler {
    /// None while a header waits for its binary frames.
    pub fn text(&mut self, frame: &str) -> Result<Option<Packet>, DecodeError> {
        if self.waiting.is_some() {
            self.waiting = None;
            return Err(DecodeError::Unsupported("text where a binary frame was due".into()));
        }
        match decode(frame)? {
            Packet::AwaitingBinary { expected, packet } => {
                self.waiting = Some((expected, *packet, Vec::new()));
                Ok(None)
            }
            p => Ok(Some(p)),
        }
    }

    pub fn binary(&mut self, bytes: &[u8]) -> Result<Option<Packet>, DecodeError> {
        let Some((expected, _, got)) = self.waiting.as_mut() else {
            return Err(DecodeError::Unsupported("a binary frame with no header".into()));
        };
        got.push(bytes.to_vec());
        if got.len() < *expected {
            return Ok(None);
        }
        let (_, packet, got) = self.waiting.take().unwrap();
        Ok(Some(match packet {
            Packet::BinaryEvent { name, data, .. } => Packet::BinaryEvent { name, data, binary: got },
            Packet::Ack { id, data, .. } => Packet::Ack { id, data, binary: got },
            other => other,
        }))
    }
}

pub fn encode_event(name: &str, data: &[Value]) -> String {
    let mut arr = Vec::with_capacity(data.len() + 1);
    arr.push(Value::String(name.to_string()));
    arr.extend_from_slice(data);
    format!(
        "42{}",
        serde_json::to_string(&Value::Array(arr)).unwrap_or_else(|_| "[]".into())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_url_carries_eio_4() {
        assert_eq!(
            url("chat.example.com", true),
            "wss://chat.example.com/socket.io/?EIO=4&transport=websocket"
        );
        assert!(url("127.0.0.1:5001", false).starts_with("ws://"));
    }

    #[test]
    fn decodes_open() {
        let p = decode(r#"0{"sid":"abc","upgrades":[],"pingInterval":25000,"pingTimeout":20000,"maxPayload":1000000}"#).unwrap();
        assert_eq!(
            p,
            Packet::Open(Handshake {
                sid: "abc".into(),
                ping_interval_ms: 25_000,
                ping_timeout_ms: 20_000,
                max_payload: Some(1_000_000),
            })
        );
    }

    /// The server dictates the heartbeat, so a missing field must not become 0
    /// and spin the loop.
    #[test]
    fn open_without_intervals_falls_back_to_the_socket_io_defaults() {
        let Packet::Open(h) = decode(r#"0{"sid":"x"}"#).unwrap() else {
            panic!("not open")
        };
        assert_eq!(h.ping_interval_ms, 25_000);
        assert_eq!(h.ping_timeout_ms, 20_000);
    }

    #[test]
    fn decodes_the_heartbeat_and_we_answer_it() {
        assert_eq!(decode("2").unwrap(), Packet::Ping);
        assert_eq!(decode("3").unwrap(), Packet::Pong);
        assert_eq!(encode_pong(), "3");
    }

    #[test]
    fn decodes_connect_bare_and_with_a_sid() {
        assert_eq!(decode("40").unwrap(), Packet::Connect(None));
        assert_eq!(
            decode(r#"40{"sid":"zzz"}"#).unwrap(),
            Packet::Connect(Some(json!({"sid":"zzz"})))
        );
        assert_eq!(encode_connect(), "40");
    }

    #[test]
    fn decodes_a_gryt_event() {
        let p = decode(r#"42["server:challenge",{"nonce":"n","serverHost":"h"}]"#).unwrap();
        assert_eq!(
            p,
            Packet::Event {
                name: "server:challenge".into(),
                data: vec![json!({"nonce":"n","serverHost":"h"})],
            }
        );
    }

    #[test]
    fn an_event_may_carry_nothing_or_several_arguments() {
        let Packet::Event { name, data } = decode(r#"42["connect"]"#).unwrap() else {
            panic!()
        };
        assert_eq!(name, "connect");
        assert!(data.is_empty());

        let Packet::Event { data, .. } = decode(r#"42["x",1,"two",{"three":3}]"#).unwrap() else {
            panic!()
        };
        assert_eq!(data, vec![json!(1), json!("two"), json!({"three":3})]);
    }

    #[test]
    fn round_trips_an_event() {
        let encoded = encode_event("server:join", &[json!({"nickname":"Sivert"})]);
        assert_eq!(encoded, r#"42["server:join",{"nickname":"Sivert"}]"#);
        assert_eq!(
            decode(&encoded).unwrap(),
            Packet::Event {
                name: "server:join".into(),
                data: vec![json!({"nickname":"Sivert"})],
            }
        );
    }

    /// The default namespace comes over the wire as nothing or as "/,".
    #[test]
    fn the_default_namespace_is_accepted_either_way() {
        assert_eq!(decode("40").unwrap(), Packet::Connect(None));
        assert_eq!(decode("40/,").unwrap(), Packet::Connect(None));
        let a = decode(r#"42["x",1]"#).unwrap();
        let b = decode(r#"42/,["x",1]"#).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn another_namespace_is_an_error_rather_than_a_misread_event() {
        assert_eq!(
            decode(r#"42/admin,["x"]"#),
            Err(DecodeError::Namespace("/admin".into()))
        );
    }

    #[test]
    fn an_ack_comes_back_with_its_id_plain_or_with_bytes() {
        assert_eq!(decode(r#"4312[{"ok":true}]"#).unwrap(), Packet::Ack { id: 12, data: vec![json!({"ok":true})], binary: vec![] });
        let mut r = Reassembler::default();
        assert_eq!(r.text(r#"462-7[{"a":{"_placeholder":true,"num":0},"b":{"_placeholder":true,"num":1}}]"#).unwrap(), None);
        assert_eq!(r.binary(&[1, 2]).unwrap(), None);
        let Some(Packet::Ack { id, data, binary }) = r.binary(&[3]).unwrap() else { panic!() };
        assert_eq!(id, 7);
        assert_eq!(bytes_of(&data[0]["a"], &binary), Some(&[1u8, 2][..]));
        assert_eq!(bytes_of(&data[0]["b"], &binary), Some(&[3u8][..]));
        assert_eq!(bytes_of(&json!({"num":0}), &binary), None);
    }

    #[test]
    fn a_pushed_event_with_bytes_is_put_back_together() {
        let mut r = Reassembler::default();
        assert_eq!(r.text(r#"451-["mls:message",{"data":{"_placeholder":true,"num":0}}]"#).unwrap(), None);
        let Some(Packet::BinaryEvent { name, data, binary }) = r.binary(b"x").unwrap() else { panic!() };
        assert_eq!((name.as_str(), bytes_of(&data[0]["data"], &binary)), ("mls:message", Some(&b"x"[..])));
        assert_eq!(r.text(r#"42["plain"]"#).unwrap(), Some(Packet::Event { name: "plain".into(), data: vec![] }));
        // A count of zero is a plain packet; a stray binary frame or a text frame mid-way is an error.
        assert!(matches!(r.text(r#"450-["x"]"#).unwrap(), Some(Packet::BinaryEvent { .. })));
        assert!(r.binary(b"stray").is_err());
        r.text(r#"461-3[{}]"#).unwrap();
        assert!(r.text("2").is_err());
        assert_eq!(r.text("2").unwrap(), Some(Packet::Ping));
    }

    #[test]
    fn a_request_carries_its_id_and_says_how_many_attachments_follow() {
        assert_eq!(encode_request("mls:sync", &[json!({"deviceId":"d"})], 4, 0), r#"424["mls:sync",{"deviceId":"d"}]"#);
        assert_eq!(encode_request("mls:send", &[json!({"message":placeholder(0)})], 5, 1), r#"451-5["mls:send",{"message":{"_placeholder":true,"num":0}}]"#);
        assert_eq!(encode_request("x", &[], 9, 2), r#"452-9["x"]"#);
    }

    /// The server never asks us to ack, so an event with an ack id is still refused by name.
    #[test]
    fn an_event_asking_us_for_an_ack_is_rejected_by_name() {
        assert!(matches!(decode(r#"421["x"]"#), Err(DecodeError::Unsupported(_))));
        assert!(matches!(decode(r#"43["x"]"#), Err(DecodeError::Unsupported(_))));
        assert!(matches!(decode(r#"45["x"]"#), Err(DecodeError::Unsupported(_))));
        assert_eq!(decode("5"), Err(DecodeError::Unsupported("5".into())));
    }

    #[test]
    fn decodes_connect_error_and_disconnect() {
        assert_eq!(
            decode(r#"44{"message":"nope"}"#).unwrap(),
            Packet::ConnectError(Some(json!({"message":"nope"})))
        );
        assert_eq!(decode("41").unwrap(), Packet::Disconnect);
    }

    #[test]
    fn rubbish_is_an_error_rather_than_a_panic() {
        assert_eq!(decode(""), Err(DecodeError::Empty));
        assert!(matches!(decode("9"), Err(DecodeError::Unsupported(_))));
        assert!(matches!(decode("0not json"), Err(DecodeError::BadJson(_))));
        assert!(matches!(decode(r#"42{"not":"an array"}"#), Err(DecodeError::BadEvent)));
        assert!(matches!(decode("42[]"), Err(DecodeError::BadEvent)));
        assert!(matches!(decode("42[5]"), Err(DecodeError::BadEvent)));
    }
}
