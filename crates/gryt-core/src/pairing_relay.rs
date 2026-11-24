//! `relayClient.ts` and `channel.ts` from `@gryt/core`: the pairing relay's HTTP API under
//! `{origin}/api/v1/pairing`, the long-polled mailbox, and why a pairing stopped.

use base64::Engine as _;
use serde_json::{json, Value};

use crate::pairing_crypto::Session;

/// A refusal from the relay: its status and the `error` it sent, or "network" when nothing came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayError {
    pub status: u16,
    pub code: String,
}

/// Why a pairing stopped: one of `PairingEndReason`'s strings, which `pairing::new_device_end_text` reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    Ended(String),
    Relay(RelayError),
}

impl From<RelayError> for Stop {
    fn from(e: RelayError) -> Self {
        Stop::Relay(e)
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn ended(reason: &str) -> Stop {
    Stop::Ended(reason.into())
}

/// `reasonFor`.
pub fn reason_for(stop: &Stop) -> String {
    match stop {
        Stop::Ended(r) => r.clone(),
        Stop::Relay(e) if e.status == 410 => if e.code == "closed" { "cancelled_by_other" } else { "expired" }.into(),
        Stop::Relay(e) if e.code == "already_claimed" => "already_claimed".into(),
        Stop::Relay(e) if e.status == 404 => "unknown_code".into(),
        Stop::Relay(e) if e.status == 429 => "rate_limited".into(),
        Stop::Relay(_) => "relay_error".into(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub seq: u64,
    pub kind: String,
    pub pk_a: Option<String>,
    pub pk_n: Option<String>,
    pub body: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Created {
    pub id: String,
    pub code: String,
    pub token: String,
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct Claimed {
    pub id: String,
    pub token: String,
    pub commit: String,
    pub location: Option<String>,
    pub your_location: Option<String>,
}

pub enum ClaimBy<'a> {
    Id(&'a str),
    Code(&'a str),
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

pub struct Relay {
    base: String,
}

impl Relay {
    pub fn new(origin: &str) -> Relay {
        Relay { base: format!("{}/api/v1/pairing/sessions", origin.trim_end_matches('/')) }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>, token: Option<&str>, wait_secs: u64) -> Result<Value, RelayError> {
        let bytes = body.map(|b| b.to_string().into_bytes());
        let sent = bytes.as_deref().map(crate::http::Body::json);
        let url = format!("{}{path}", self.base);
        let fut = crate::http::send(method, &url, 4 * 1024 * 1024, token, sent.as_ref());
        let network = || RelayError { status: 0, code: "network".into() };
        let res = tokio::time::timeout(std::time::Duration::from_secs(wait_secs + 20), fut).await.map_err(|_| network())?.map_err(|_| network())?;
        if res.status == 204 {
            return Ok(json!({}));
        }
        let parsed: Option<Value> = serde_json::from_slice(&res.body).ok().filter(Value::is_object);
        match parsed {
            Some(v) if res.status < 400 => Ok(v),
            other => Err(RelayError { status: res.status, code: other.as_ref().and_then(|v| v.get("error")).map_or("unknown".into(), |e| e.as_str().map_or(e.to_string(), str::to_string)) }),
        }
    }

    fn path(id: &str) -> String {
        format!("/{}", crate::js::form_encode(id))
    }

    pub async fn create(&self, commit: &str) -> Result<Created, RelayError> {
        let v = self.call("POST", "", Some(json!({ "commit": commit })), None, 0).await?;
        Ok(Created { id: s(&v, "id"), code: s(&v, "code"), token: s(&v, "token"), expires_at: s(&v, "expiresAt") })
    }

    pub async fn claim(&self, by: ClaimBy<'_>, pk_a: &str) -> Result<Claimed, RelayError> {
        let body = match by {
            ClaimBy::Id(id) => json!({ "id": id, "pkA": pk_a }),
            ClaimBy::Code(code) => json!({ "code": code, "pkA": pk_a }),
        };
        let v = self.call("POST", "/claim", Some(body), None, 0).await?;
        let opt = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Ok(Claimed { id: s(&v, "id"), token: s(&v, "token"), commit: s(&v, "commit"), location: opt("location"), your_location: opt("yourLocation") })
    }

    pub async fn post(&self, id: &str, token: &str, message: Value) -> Result<(), RelayError> {
        self.call("POST", &format!("{}/messages", Self::path(id)), Some(message), Some(token), 0).await.map(drop)
    }

    /// The other side's messages after `after`, waiting up to `wait` seconds. Asking past one acks it.
    pub async fn poll(&self, id: &str, token: &str, after: u64, wait: u64) -> Result<Vec<Message>, RelayError> {
        let v = self.call("GET", &format!("{}/messages?after={after}&wait={wait}", Self::path(id)), None, Some(token), wait).await?;
        let opt = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).map(str::to_string);
        Ok(v["messages"].as_array().into_iter().flatten().map(|m| Message { seq: m["seq"].as_u64().unwrap_or(0), kind: s(m, "type"), pk_a: opt(m, "pkA"), pk_n: opt(m, "pkN"), body: opt(m, "body") }).collect())
    }

    pub async fn close(&self, id: &str, token: &str) -> Result<(), RelayError> {
        self.call("DELETE", &Self::path(id), None, Some(token), 0).await.map(drop)
    }

    pub async fn put_chunk(&self, id: &str, token: &str, n: u64, sealed: &[u8]) -> Result<(), RelayError> {
        self.call("PUT", &format!("{}/chunks/{n}", Self::path(id)), Some(json!({ "body": b64(sealed) })), Some(token), 0).await.map(drop)
    }

    pub async fn get_chunk(&self, id: &str, token: &str, n: u64) -> Result<Vec<u8>, RelayError> {
        let v = self.call("GET", &format!("{}/chunks/{n}", Self::path(id)), None, Some(token), 0).await?;
        v["body"].as_str().and_then(unb64).ok_or(RelayError { status: 200, code: "invalid_body".into() })
    }

    pub async fn delete_chunk(&self, id: &str, token: &str, n: u64) -> Result<(), RelayError> {
        self.call("DELETE", &format!("{}/chunks/{n}", Self::path(id)), None, Some(token), 0).await.map(drop)
    }
}

const MAX_NETWORK_RETRIES: u32 = 5;

/// The other side's messages in order, long-polling the relay.
pub struct Mailbox {
    pub id: String,
    pub token: String,
    after: u64,
    queue: std::collections::VecDeque<Message>,
}

impl Mailbox {
    pub fn new(id: &str, token: &str) -> Mailbox {
        Mailbox { id: id.into(), token: token.into(), after: 0, queue: Default::default() }
    }

    /// The next message, or None once `deadline_ms` passes.
    pub async fn next(&mut self, relay: &Relay, deadline_ms: Option<i64>) -> Result<Option<Message>, RelayError> {
        let mut failures = 0;
        loop {
            if let Some(m) = self.queue.pop_front() {
                return Ok(Some(m));
            }
            let left = deadline_ms.map_or(25_000, |d| d - now_ms());
            if left <= 0 {
                return Ok(None);
            }
            match relay.poll(&self.id, &self.token, self.after, (left as f64 / 1000.0).ceil().min(25.0) as u64).await {
                Ok(messages) => {
                    for m in messages {
                        if m.seq > self.after {
                            self.after = m.seq;
                            self.queue.push_back(m);
                        }
                    }
                    failures = 0;
                }
                Err(e) if e.code == "network" && failures < MAX_NETWORK_RETRIES => {
                    failures += 1;
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

pub fn seal_json(session: &mut Session, value: &Value) -> Result<String, Stop> {
    session.seal(value.to_string().as_bytes()).map(|b| b64(&b)).map_err(|_| ended("tampered"))
}

/// The next sealed message as JSON with a `t`, or the pairing ends as tampered.
pub fn open_json(session: &mut Session, message: Option<&Message>, t: Option<&str>) -> Result<Value, Stop> {
    let opened = message
        .filter(|m| m.kind == "sealed")
        .and_then(|m| unb64(m.body.as_deref()?))
        .and_then(|b| session.open(&b).ok())
        .and_then(|plain| serde_json::from_slice::<Value>(&plain).ok());
    match opened {
        Some(v) if v.get("t").and_then(Value::as_str).is_some_and(|got| t.is_none_or(|want| got == want)) => Ok(v),
        _ => Err(ended("tampered")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_read_as_grytss_do() {
        let r = |status, code: &str| reason_for(&Stop::Relay(RelayError { status, code: code.into() }));
        assert_eq!(r(410, "closed"), "cancelled_by_other");
        assert_eq!(r(410, "expired"), "expired");
        assert_eq!(r(409, "already_claimed"), "already_claimed");
        assert_eq!(r(404, "not_found"), "unknown_code");
        assert_eq!(r(429, "slow"), "rate_limited");
        assert_eq!(r(0, "network"), "relay_error");
        assert_eq!(reason_for(&ended("mismatch")), "mismatch");
    }
}
