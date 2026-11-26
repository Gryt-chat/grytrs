//! `apns.ts` up to the wire: the provider token, the payload, the request and reading Apple's
//! answer. Sending needs HTTP/2, which nothing in the tree speaks yet (PUSH.md).

use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use serde_json::{Value, json};

use crate::config::ApnsConfig;
use crate::notification::{Alert, SendResult};
use crate::pem::{b64, b64_json};

pub const PRODUCTION: &str = "https://api.push.apple.com";
pub const SANDBOX: &str = "https://api.sandbox.push.apple.com";
/// Apple refuses a token older than an hour and throttles one renewed under twenty minutes.
const TOKEN_TTL_MS: i64 = 45 * 60_000;
/// Apple's reasons that mean this device token will never work again.
const DEAD: [&str; 3] = ["BadDeviceToken", "Unregistered", "DeviceTokenNotForTopic"];

pub fn jwt(cfg: &ApnsConfig, key: &EcdsaKeyPair, now_sec: i64) -> Option<String> {
    let body = format!("{}.{}", b64_json(&json!({ "alg": "ES256", "kid": cfg.key_id })), b64_json(&json!({ "iss": cfg.team_id, "iat": now_sec })));
    let sig = key.sign(&ring::rand::SystemRandom::new(), body.as_bytes()).ok()?;
    Some(format!("{body}.{}", b64(sig.as_ref())))
}

pub fn payload(alert: &Alert) -> String {
    let mut aps = json!({ "alert": { "title": alert.title, "body": alert.body }, "sound": "default", "thread-id": alert.tag });
    let mut out = json!({ "aps": null, "c": alert.tag });
    if let Some(p) = &alert.preview {
        // Wakes the phone's notification extension, which swaps in the decrypted preview.
        aps["mutable-content"] = 1.into();
        out["p"] = p.clone().into();
    }
    out["aps"] = aps;
    out.to_string()
}

/// One POST to Apple, headers in the order TS sends them.
pub struct ApnsRequest {
    pub origin: &'static str,
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

/// What came back: the status, or None when the stream closed without one, and the body.
pub fn read_reply(status: Option<u16>, text: &str) -> SendResult {
    if status == Some(200) {
        return SendResult::Ok;
    }
    let reason = match serde_json::from_str::<Value>(text).ok().and_then(|v| v.get("reason").cloned()) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s,
        Some(v) => v.to_string(),
    };
    let gone = status == Some(410) || DEAD.contains(&reason.as_str());
    let status = status.filter(|&s| s != 0).map_or("timeout".into(), |s| s.to_string());
    SendResult::Failed { gone, reason: format!("apns {status} {reason}").trim().to_string() }
}

pub type Reply = Pin<Box<dyn Future<Output = Result<(Option<u16>, String), String>> + Send>>;

/// The HTTP/2 POST to Apple, with a 10 s timeout. No build implements it yet.
pub trait ApnsTransport: Send + Sync {
    fn post(&self, req: ApnsRequest) -> Reply;
}

pub struct ApnsSender {
    cfg: ApnsConfig,
    key: EcdsaKeyPair,
    jwt: Mutex<Option<(String, i64)>>,
}

impl ApnsSender {
    /// The error says the key is unreadable and nothing about what's in it.
    pub fn new(cfg: ApnsConfig) -> Result<ApnsSender, String> {
        let rng = ring::rand::SystemRandom::new();
        let key = crate::pem::pkcs8(&cfg.key_pem).and_then(|der| EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng).ok()).ok_or("APNS_KEY is not a P-256 PKCS#8 key")?;
        Ok(ApnsSender { cfg, key, jwt: Mutex::new(None) })
    }

    /// Renewed on age only, even after Apple's 403 for a bad token, as TS does (GRYT-2357).
    fn token(&self, now: i64) -> Option<String> {
        let mut cached = self.jwt.lock().unwrap_or_else(|p| p.into_inner());
        match cached.as_ref() {
            Some((value, at)) if now - at <= TOKEN_TTL_MS => Some(value.clone()),
            _ => {
                let value = jwt(&self.cfg, &self.key, now.div_euclid(1000))?;
                *cached = Some((value.clone(), now));
                Some(value)
            }
        }
    }

    pub fn request(&self, device_token: &str, env: &str, alert: &Alert, now: i64) -> Option<ApnsRequest> {
        let headers = vec![
            ("authorization", format!("bearer {}", self.token(now)?)),
            ("apns-topic", self.cfg.topic.clone()),
            ("apns-push-type", "alert".into()),
            ("apns-priority", "10".into()),
            ("content-type", "application/json".into()),
        ];
        let origin = if env == "sandbox" { SANDBOX } else { PRODUCTION };
        Some(ApnsRequest { origin, path: format!("/3/device/{device_token}"), headers, body: payload(alert) })
    }

    pub async fn send(&self, transport: &dyn ApnsTransport, device_token: &str, env: &str, alert: &Alert, now: i64) -> SendResult {
        let Some(req) = self.request(device_token, env, alert, now) else {
            return SendResult::Failed { gone: false, reason: "apns connect: signing failed".into() };
        };
        match transport.post(req).await {
            Ok((status, text)) => read_reply(status, &text),
            Err(e) => SendResult::Failed { gone: false, reason: format!("apns: {e}") },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_read_as_ts_reads_them() {
        let f = |gone, reason: &str| SendResult::Failed { gone, reason: reason.into() };
        assert_eq!(read_reply(Some(200), ""), SendResult::Ok);
        assert_eq!(read_reply(Some(400), r#"{"reason":"BadDeviceToken"}"#), f(true, "apns 400 BadDeviceToken"));
        assert_eq!(read_reply(Some(410), "x"), f(true, "apns 410"));
        assert_eq!(read_reply(None, ""), f(false, "apns timeout"));
        assert_eq!(read_reply(Some(500), "null"), f(false, "apns 500"));
        assert_eq!(read_reply(Some(400), r#"{"reason":5}"#), f(false, "apns 400 5"));
    }
}
