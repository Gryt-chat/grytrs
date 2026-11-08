//! The Engine.IO v4 and Socket.IO v5 subset Gryt actually uses, as a codec.
//!
//! Gryt's server is socket.io 4.8.3 and every client connects with
//! `transports: ["websocket"]`, so there is no polling transport and no upgrade
//! to negotiate. No handler uses an ack callback and no payload is binary, so
//! ACK, BINARY_EVENT and BINARY_ACK are rejected rather than implemented.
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

/// Skips an ack id so the error names ACK rather than failing on the digits.
fn has_ack_id(rest: &str) -> bool {
    rest.chars().next().is_some_and(|c| c.is_ascii_digit())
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
            let body = strip_namespace(&rest[kind.len_utf8()..])?;
            match kind {
                '0' => Ok(Packet::Connect(
                    (!body.is_empty()).then(|| parse_json(body)).transpose()?,
                )),
                '1' => Ok(Packet::Disconnect),
                '2' => {
                    if has_ack_id(body) {
                        return Err(DecodeError::Unsupported("4 2 with ack id".into()));
                    }
                    let arr = parse_json(body)?;
                    let mut items = match arr {
                        Value::Array(a) => a,
                        _ => return Err(DecodeError::BadEvent),
                    };
                    if items.is_empty() {
                        return Err(DecodeError::BadEvent);
                    }
                    let name = match items.remove(0) {
                        Value::String(s) => s,
                        _ => return Err(DecodeError::BadEvent),
                    };
                    Ok(Packet::Event { name, data: items })
                }
                '4' => Ok(Packet::ConnectError(
                    (!body.is_empty()).then(|| parse_json(body)).transpose()?,
                )),
                '3' | '5' | '6' => Err(DecodeError::Unsupported(format!("4{kind}"))),
                other => Err(DecodeError::Unsupported(format!("4{other}"))),
            }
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

    /// Rejected on purpose. If the server ever starts using these the error
    /// names them, instead of a payload being silently misparsed.
    #[test]
    fn acks_and_binary_are_rejected_by_name() {
        assert!(matches!(
            decode(r#"421["x"]"#),
            Err(DecodeError::Unsupported(_))
        ));
        assert_eq!(
            decode(r#"43["x"]"#),
            Err(DecodeError::Unsupported("43".into()))
        );
        assert_eq!(
            decode(r#"45["x"]"#),
            Err(DecodeError::Unsupported("45".into()))
        );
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
