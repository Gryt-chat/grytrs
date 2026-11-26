//! `app.ts` and `http.ts`: the public port.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Request, Response, StatusCode};
use serde_json::{Value, json};

use crate::caps::{capability_tag, hash_capability, is_capability, new_capability};
use crate::config::Config;
use crate::json::J;
use crate::limits::RateLimiter;
use crate::notification::{Alert, KINDS, SendResult, alert_for, preview_shape};
use crate::store::{Device, Store};

pub type Res = Response<Full<Bytes>>;
pub type Sent = Pin<Box<dyn Future<Output = SendResult> + Send>>;
pub type IosSender = Box<dyn Fn(String, String, Alert) -> Sent + Send + Sync>;
pub type AndroidSender = Box<dyn Fn(String, Alert, bool) -> Sent + Send + Sync>;

#[derive(Default)]
pub struct Senders {
    pub ios: Option<IosSender>,
    pub android: Option<AndroidSender>,
}

const MAX_BODY: usize = 8 * 1024;
const MINUTE: i64 = 60_000;
/// Node's `requestTimeout`, for headers and body together: every body here is a few hundred bytes.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// `TOKEN_SHAPE`. APNs tokens are 32 bytes of hex today and Apple has said they may grow.
fn token_shape(platform: &str, t: &str) -> bool {
    match platform {
        "ios" => (64..=200).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_hexdigit()),
        _ => (32..=4096).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_:.-".contains(&b)),
    }
}

struct Limits {
    registrations: RateLimiter,
    per_device: RateLimiter,
    per_ip: RateLimiter,
}

pub struct App {
    pub cfg: Config,
    pub store: Store,
    senders: Senders,
    limits: Mutex<Limits>,
    clock: fn() -> i64,
}

/// `HttpError`, or anything else that becomes a 500.
enum Fail {
    Http(StatusCode, &'static str),
    Internal(String),
}

impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        Fail::Internal(e.to_string())
    }
}

fn err(status: u16, code: &'static str) -> Fail {
    Fail::Http(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), code)
}

/// `sendJson`.
pub fn send_json(status: StatusCode, body: Option<Value>) -> Res {
    let mut res = Response::new(Full::new(body.as_ref().map_or(Bytes::new(), |b| Bytes::from(b.to_string()))));
    *res.status_mut() = status;
    let h = res.headers_mut();
    if body.is_some() {
        h.insert("content-type", "application/json; charset=utf-8".parse().expect("static"));
        h.insert("cache-control", "no-store".parse().expect("static"));
    }
    h.insert("x-content-type-options", "nosniff".parse().expect("static"));
    res
}

/// Node keeps header bytes as latin1, and keeps only the first `authorization`.
fn header(req: &Request<Incoming>, name: &str) -> Option<String> {
    req.headers().get(name).map(|v| v.as_bytes().iter().map(|&b| b as char).collect())
}

/// Node joins a repeated forwarding header with ", ".
fn header_joined(req: &Request<Incoming>, name: &str) -> Option<String> {
    let all: Vec<String> = req.headers().get_all(name).iter().map(|v| v.as_bytes().iter().map(|&b| b as char).collect()).collect();
    (!all.is_empty()).then(|| all.join(", "))
}

/// `clientIp`: forwarding headers are believed only from a proxy that was named, or any when none was,
/// so with no proxy named a caller picks its own key, as in TS (GRYT-2353).
fn client_ip(cfg: &Config, req: &Request<Incoming>, peer: SocketAddr) -> String {
    let peer = peer.ip().to_string();
    let peer = peer.strip_prefix("::ffff:").map(String::from).unwrap_or(peer);
    if !cfg.trust_proxy || (!cfg.trusted_proxies.is_empty() && !cfg.trusted_proxies.contains(&peer)) {
        return peer;
    }
    if let Some(cf) = header_joined(req, "cf-connecting-ip").filter(|v| !v.is_empty()) {
        return cf;
    }
    let forwarded = header_joined(req, "x-forwarded-for").unwrap_or_default();
    let last = forwarded.split(',').map(crate::js::trim).rfind(|s| !s.is_empty()).map(String::from);
    last.unwrap_or(peer)
}

/// `readBody`: counted as bytes arrive, not from Content-Length, which is whatever the sender says.
async fn read_json(req: Request<Incoming>, deadline: tokio::time::Instant) -> Result<std::collections::HashMap<String, J>, Fail> {
    let mut body = req.into_body();
    let mut raw = Vec::new();
    let read = async {
        while let Some(frame) = body.frame().await {
            let Ok(frame) = frame else { return Err(Fail::Internal("request body broke off".into())) };
            if let Some(data) = frame.data_ref() {
                if raw.len() + data.len() > MAX_BODY {
                    return Err(err(413, "body_too_large"));
                }
                raw.extend_from_slice(data);
            }
        }
        Ok(())
    };
    match tokio::time::timeout_at(deadline, read).await {
        Ok(r) => r?,
        Err(_) => return Err(Fail::Http(StatusCode::REQUEST_TIMEOUT, "")),
    }
    crate::json::object(&raw).ok_or(err(400, "bad_json"))
}

impl App {
    pub fn new(cfg: Config, store: Store, senders: Senders, clock: fn() -> i64) -> App {
        let limits = Limits {
            registrations: RateLimiter::new(60 * MINUTE, cfg.registrations_per_hour_per_ip),
            per_device: RateLimiter::new(MINUTE, cfg.pushes_per_minute_per_device),
            per_ip: RateLimiter::new(MINUTE, cfg.pushes_per_minute_per_ip),
        };
        App { cfg, store, senders, limits: Mutex::new(limits), clock }
    }

    fn limits(&self) -> std::sync::MutexGuard<'_, Limits> {
        self.limits.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn cap_from(req: &Request<Incoming>) -> Result<String, Fail> {
        let auth = header(req, "authorization").unwrap_or_default();
        let cap = auth.strip_prefix("Bearer ").map(crate::js::trim).unwrap_or("");
        if !is_capability(cap) {
            return Err(err(401, "missing_capability"));
        }
        Ok(cap.to_string())
    }

    async fn register(&self, req: Request<Incoming>, ip: &str, deadline: tokio::time::Instant) -> Result<Res, Fail> {
        let body = read_json(req, deadline).await?;
        let platform = match body.get("platform") {
            Some(J::Str(p)) if p == "ios" || p == "android" => p.clone(),
            _ => return Err(err(400, "bad_platform")),
        };
        let token = match body.get("token") {
            Some(J::Str(t)) if token_shape(&platform, t) => t.clone(),
            _ => return Err(err(400, "bad_token")),
        };
        let env = if matches!(body.get("env"), Some(J::Str(e)) if e == "sandbox") { "sandbox" } else { "production" };
        let available = if platform == "ios" { self.senders.ios.is_some() } else { self.senders.android.is_some() };
        if !available {
            return Err(err(503, if platform == "ios" { "ios_unavailable" } else { "android_unavailable" }));
        }
        let now = (self.clock)();
        if !self.limits().registrations.take(ip, now) {
            return Err(err(429, "too_many_registrations"));
        }
        let cap = new_capability().ok_or(Fail::Internal("no randomness".into()))?;
        let opens = platform == "android" && body.get("opens") == Some(&J::True);
        let device = Device { platform: platform.clone(), token, env: env.into(), opens };
        self.store.add(&hash_capability(&cap), &device, now)?;
        self.store.bump("registered", &platform, "", now)?;
        Ok(send_json(StatusCode::CREATED, Some(json!({ "capability": cap }))))
    }

    async fn push(&self, req: Request<Incoming>, ip: &str, deadline: tokio::time::Instant) -> Result<Res, Fail> {
        let cap = Self::cap_from(&req)?;
        let body = read_json(req, deadline).await?;
        let kind = match body.get("kind") {
            Some(J::Str(k)) if KINDS.contains(&k.as_str()) => k.clone(),
            _ => return Err(err(400, "bad_kind")),
        };
        let preview = match body.get("preview") {
            None => None,
            Some(J::Str(p)) if preview_shape(p) => Some(p.clone()),
            Some(_) => return Err(err(400, "bad_preview")),
        };
        let now = (self.clock)();
        if !self.limits().per_ip.take(ip, now) {
            return Err(err(429, "too_many_pushes"));
        }
        let cap_hash = hash_capability(&cap);
        let Some(device) = self.store.get(&cap_hash)? else { return Err(err(404, "unknown_capability")) };
        if !self.limits().per_device.take(&cap_hash, now) {
            return Err(err(429, "too_many_pushes"));
        }
        let alert = alert_for(&kind, capability_tag(&cap), preview).ok_or(err(400, "bad_kind"))?;
        let sent = if device.platform == "ios" {
            self.senders.ios.as_ref().map(|s| s(device.token.clone(), device.env.clone(), alert))
        } else {
            self.senders.android.as_ref().map(|s| s(device.token.clone(), alert, device.opens))
        };
        let Some(sent) = sent else {
            return Err(err(503, if device.platform == "ios" { "ios_unavailable" } else { "android_unavailable" }));
        };
        match sent.await {
            SendResult::Ok => {
                self.store.touch(&cap_hash, now)?;
                self.store.bump("sent", &device.platform, &kind, now)?;
                Ok(send_json(StatusCode::ACCEPTED, Some(json!({ "ok": true }))))
            }
            SendResult::Failed { gone: true, reason } => {
                // Every server holding a capability for this phone learns it on its next push. Across
                // both platforms, as TS does (GRYT-2352).
                self.store.remove_token(&device.token)?;
                self.store.bump("gone", &device.platform, "", now)?;
                crate::log::info(&format!("dropped a dead {} token: {reason}", device.platform));
                Err(err(410, "gone"))
            }
            SendResult::Failed { reason, .. } => {
                self.store.bump("failed", &device.platform, "", now)?;
                crate::log::warn(&format!("push failed: {reason}"));
                Err(err(502, "upstream_failed"))
            }
        }
    }

    fn unregister(&self, req: &Request<Incoming>) -> Result<Res, Fail> {
        let removed = self.store.remove(&hash_capability(&Self::cap_from(req)?))?;
        Ok(if removed { send_json(StatusCode::NO_CONTENT, None) } else { send_json(StatusCode::NOT_FOUND, Some(json!({ "error": "unknown_capability" }))) })
    }

    /// `deadline` is when this request's first byte came in, plus `REQUEST_TIMEOUT`.
    pub async fn handle(&self, req: Request<Incoming>, peer: SocketAddr, deadline: tokio::time::Instant) -> Res {
        // `req.url`, which keeps an absolute-form target whole, so it routes nowhere.
        let url = req.uri().to_string();
        let path = url.split('?').next().unwrap_or("").to_string();
        let ip = client_ip(&self.cfg, &req, peer);
        let method = req.method().as_str().to_string();
        let result = match (method.as_str(), path.as_str()) {
            ("GET", "/healthz") => Ok(send_json(StatusCode::OK, Some(json!({ "ok": true, "version": self.cfg.version })))),
            ("POST", "/v1/devices") => self.register(req, &ip, deadline).await,
            ("POST", "/v1/push") => self.push(req, &ip, deadline).await,
            ("DELETE", "/v1/push") => self.unregister(&req),
            _ => Err(err(404, "not_found")),
        };
        match result {
            Ok(res) => res,
            Err(Fail::Http(StatusCode::REQUEST_TIMEOUT, _)) => {
                let mut res = Response::new(Full::new(Bytes::new()));
                *res.status_mut() = StatusCode::REQUEST_TIMEOUT;
                res.headers_mut().insert("connection", "close".parse().expect("static"));
                res
            }
            Err(Fail::Http(status, code)) => send_json(status, Some(json!({ "error": code }))),
            Err(Fail::Internal(e)) => {
                crate::log::warn(&format!("request failed {e}"));
                send_json(StatusCode::INTERNAL_SERVER_ERROR, Some(json!({ "error": "internal" })))
            }
        }
    }

    pub fn has_ios(&self) -> bool {
        self.senders.ios.is_some()
    }

    pub fn has_android(&self) -> bool {
        self.senders.android.is_some()
    }

    pub fn prune(&self) {
        let now = (self.clock)();
        let mut l = self.limits();
        l.registrations.prune(now);
        l.per_device.prune(now);
        l.per_ip.prune(now);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn token_shapes() {
        assert!(super::token_shape("ios", &"aF".repeat(32)) && !super::token_shape("ios", &"a".repeat(63)) && !super::token_shape("ios", &"g".repeat(64)));
        assert!(super::token_shape("android", &"a:b.c-d_".repeat(4)) && !super::token_shape("android", &"a/".repeat(20)));
    }
}
