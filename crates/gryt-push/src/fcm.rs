//! `fcm.ts`: the service-account assertion, the OAuth token it buys, and the HTTP v1 send.

use std::sync::Mutex;
use std::time::Duration;

use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde_json::{Value, json};

use crate::config::FcmConfig;
use crate::notification::{Alert, SendResult};
use crate::pem::{b64, b64_json};

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const SEND_ORIGIN: &str = "https://fcm.googleapis.com";
const TIMEOUT: Duration = Duration::from_secs(10);

pub fn assertion(cfg: &FcmConfig, key: &RsaKeyPair, now_sec: i64) -> Option<String> {
    let claims = json!({ "iss": cfg.client_email, "scope": SCOPE, "aud": TOKEN_URL, "iat": now_sec, "exp": now_sec + 3600 });
    let body = format!("{}.{}", b64_json(&json!({ "alg": "RS256", "typ": "JWT" })), b64_json(&claims));
    let mut sig = vec![0u8; key.public().modulus_len()];
    key.sign(&RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), body.as_bytes(), &mut sig).ok()?;
    Some(format!("{body}.{}", b64(&sig)))
}

pub fn message(device_token: &str, alert: &Alert, opens: bool) -> Value {
    // Data-only, so Android hands it to the app to open instead of showing the fixed text itself.
    if let (true, Some(p)) = (opens, &alert.preview) {
        return json!({ "message": { "token": device_token, "android": { "priority": "high" }, "data": { "c": alert.tag, "p": p, "t": alert.title, "b": alert.body } } });
    }
    let mut data = json!({ "c": alert.tag });
    if let Some(p) = &alert.preview {
        data["p"] = p.clone().into();
    }
    json!({ "message": {
        "token": device_token,
        "notification": { "title": alert.title, "body": alert.body },
        "android": { "priority": "high", "notification": { "channel_id": "messages", "sound": "default" } },
        "data": data,
    } })
}

/// `String(v)`, for the regex and the log line.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|e| if e.is_null() { String::new() } else { js_string(e) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        v => v.to_string(),
    }
}

/// `fcmTokenIsDead`, with TS's TypeErrors as Err: those land in its catch, so not gone.
pub fn token_is_dead(status: u16, body: &Value) -> Result<bool, String> {
    if body.is_null() {
        return Err("Cannot read properties of null (reading 'error')".into());
    }
    let error = body.get("error").filter(|e| e.is_object());
    let codes = match error.and_then(|e| e.get("details")).filter(|d| !d.is_null()) {
        None => Vec::new(),
        Some(Value::Array(a)) => a.iter().map(|d| if d.is_null() { Err("Cannot read properties of null (reading 'errorCode')".to_string()) } else { Ok(d.get("errorCode")) }).collect::<Result<_, _>>()?,
        Some(_) => return Err("details.map is not a function".into()),
    };
    if status == 404 || codes.iter().any(|c| c.and_then(Value::as_str) == Some("UNREGISTERED")) {
        return Ok(true);
    }
    let message = error.and_then(|e| e.get("message")).filter(|m| !m.is_null()).map(js_string).unwrap_or_default();
    Ok(status == 400 && message.to_ascii_lowercase().contains("registration token"))
}

pub struct FcmSender {
    cfg: FcmConfig,
    key: RsaKeyPair,
    token_url: String,
    send_origin: String,
    access: Mutex<Option<(String, f64)>>,
}

impl FcmSender {
    /// The error says the key is unreadable and nothing about what's in it.
    pub fn new(cfg: FcmConfig, token_url: String, send_origin: String) -> Result<FcmSender, String> {
        let key = crate::pem::pkcs8(&cfg.private_key_pem).and_then(|der| RsaKeyPair::from_pkcs8(&der).ok()).ok_or("FCM private_key is not an RSA PKCS#8 key")?;
        Ok(FcmSender { cfg, key, token_url, send_origin, access: Mutex::new(None) })
    }

    fn cached(&self) -> std::sync::MutexGuard<'_, Option<(String, f64)>> {
        self.access.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Not single-flight: pushes in flight each refresh, as TS does (GRYT-2354).
    async fn access_token(&self, now: i64) -> Result<String, String> {
        if let Some((value, expires_at)) = self.cached().as_ref()
            && (now as f64) < expires_at - 60_000.0
        {
            return Ok(value.clone());
        }
        let jwt = assertion(&self.cfg, &self.key, now.div_euclid(1000)).ok_or("signing failed")?;
        let form = url::form_urlencoded::Serializer::new(String::new()).append_pair("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer").append_pair("assertion", &jwt).finish();
        let res = crate::fetch::post(&self.token_url, &[("content-type", "application/x-www-form-urlencoded")], &form, TIMEOUT).await?;
        if !res.ok() {
            return Err(format!("google token {}", res.status));
        }
        let body: Value = serde_json::from_str(&res.body).map_err(|_| "google token response was not JSON".to_string())?;
        // shortcut: a non-string access_token is refused, where TS would send whatever it is.
        let value = body.get("access_token").and_then(Value::as_str).filter(|t| !t.is_empty()).ok_or("google token response had no access_token")?;
        let expires_in = match body.get("expires_in") {
            None | Some(Value::Null) => 3600.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => crate::js::number(s),
            Some(_) => f64::NAN,
        };
        *self.cached() = Some((value.to_string(), now as f64 + expires_in * 1000.0));
        Ok(value.to_string())
    }

    pub async fn send(&self, device_token: &str, alert: &Alert, opens: bool, now: i64) -> SendResult {
        match self.try_send(device_token, alert, opens, now).await {
            Ok(r) => r,
            Err(e) => SendResult::Failed { gone: false, reason: format!("fcm: {e}") },
        }
    }

    async fn try_send(&self, device_token: &str, alert: &Alert, opens: bool, now: i64) -> Result<SendResult, String> {
        let url = format!("{}/v1/projects/{}/messages:send", self.send_origin, self.cfg.project_id);
        let auth = format!("Bearer {}", self.access_token(now).await?);
        let body = message(device_token, alert, opens).to_string();
        let res = crate::fetch::post(&url, &[("authorization", &auth), ("content-type", "application/json")], &body, TIMEOUT).await?;
        if res.ok() {
            return Ok(SendResult::Ok);
        }
        // A rejected access token is dropped so the next send fetches a fresh one.
        if res.status == 401 {
            *self.cached() = None;
        }
        let body: Value = serde_json::from_str(&res.body).unwrap_or(json!({}));
        let gone = token_is_dead(res.status, &body)?;
        let status = body.get("error").filter(|e| e.is_object()).and_then(|e| e.get("status")).filter(|s| !s.is_null()).map(js_string).unwrap_or_default();
        Ok(SendResult::Failed { gone, reason: format!("fcm {} {status}", res.status).trim().to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_tokens_are_read_as_ts_reads_them() {
        let v = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        assert_eq!(token_is_dead(404, &v("{}")), Ok(true));
        assert_eq!(token_is_dead(400, &v(r#"{"error":{"details":[{"errorCode":"UNREGISTERED"}]}}"#)), Ok(true));
        assert_eq!(token_is_dead(400, &v(r#"{"error":{"message":"The Registration Token is bad"}}"#)), Ok(true));
        assert_eq!(token_is_dead(400, &v(r#"{"error":{"message":["registration token"]}}"#)), Ok(true));
        assert_eq!(token_is_dead(500, &v(r#"{"error":{"message":"registration token"}}"#)), Ok(false));
        assert!(token_is_dead(404, &v("null")).is_err() && token_is_dead(404, &v(r#"{"error":{"details":"x"}}"#)).is_err());
        assert!(token_is_dead(404, &v(r#"{"error":{"details":[null]}}"#)).is_err());
        assert_eq!(token_is_dead(404, &v(r#"{"error":"x","details":"y"}"#)), Ok(true));
    }

    #[test]
    fn messages_keep_ts_key_order() {
        let a = Alert { title: "Gryt".into(), body: "New message".into(), tag: "t".into(), preview: Some("p".into()) };
        assert_eq!(message("d", &a, false).to_string(), r#"{"message":{"token":"d","notification":{"title":"Gryt","body":"New message"},"android":{"priority":"high","notification":{"channel_id":"messages","sound":"default"}},"data":{"c":"t","p":"p"}}}"#);
        assert_eq!(message("d", &a, true).to_string(), r#"{"message":{"token":"d","android":{"priority":"high"},"data":{"c":"t","p":"p","t":"Gryt","b":"New message"}}}"#);
    }
}
