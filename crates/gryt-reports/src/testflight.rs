use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use gryt_core::http;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};

use crate::config::AscConfig;
use crate::http::{State, obj};
use crate::json::{self, JsStr, Obj, Value, is_space};
use crate::{db, report, time};

const CAP: usize = 16 << 20;

fn b64(v: &Value) -> String {
    URL_SAFE_NO_PAD.encode(json::stringify(v))
}

fn pkcs8(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).flat_map(|l| l.chars().filter(|c| !c.is_whitespace())).collect();
    STANDARD.decode(body).ok()
}

pub fn token(asc: &AscConfig, pem: &str, now_ms: i64) -> Result<String, String> {
    let iat = now_ms.div_euclid(1000) as f64;
    let head = format!(
        "{}.{}",
        b64(&obj(&[("alg", json::s("ES256")), ("kid", json::s(&asc.key_id)), ("typ", json::s("JWT"))])),
        b64(&obj(&[("iss", json::s(&asc.issuer_id)), ("iat", Value::Num(iat)), ("exp", Value::Num(iat + 600.0)), ("aud", json::s("appstoreconnect-v1"))])),
    );
    let rng = ring::rand::SystemRandom::new();
    let key = pkcs8(pem).and_then(|der| EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng).ok()).ok_or("the ASC key is not a P-256 PKCS#8 key")?;
    let sig = key.sign(&rng, head.as_bytes()).map_err(|_| "signing failed")?;
    Ok(format!("{head}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())))
}

fn text(v: Option<&Value>) -> Option<JsStr> {
    match v {
        Some(Value::Str(s)) if !json::trim(s).is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn opt(v: Option<JsStr>) -> Value {
    v.map_or(Value::Null, Value::Str)
}

fn num(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Num(n)) => Value::Num(*n),
        _ => Value::Null,
    }
}

fn line_break(u: u16) -> bool {
    matches!(u, 0x0a | 0x0d | 0x2028 | 0x2029)
}

fn line_starts(s: &[u16]) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(0).chain((0..s.len()).filter(|&i| line_break(s[i])).map(|i| i + 1)).filter(|&p| p <= s.len())
}

fn exception_type(log: &[u16]) -> Option<JsStr> {
    let key = json::u("Exception Type:");
    for p in line_starts(log).filter(|&p| log[p..].starts_with(&key)) {
        let q = p + key.len();
        let mut k = q;
        while k < log.len() && is_space(log[k]) {
            k += 1;
        }
        loop {
            if k < log.len() && !line_break(log[k]) {
                let end = (k..log.len()).find(|&i| line_break(log[i])).unwrap_or(log.len());
                return Some(log[k..end].to_vec());
            }
            if k == q {
                break;
            }
            k -= 1;
        }
    }
    None
}

fn version(log: &[u16]) -> Option<(JsStr, JsStr)> {
    let key = json::u("Version:");
    let n = log.len();
    for p in line_starts(log).filter(|&p| log[p..].starts_with(&key)) {
        let mut r = p + key.len();
        while r < n && is_space(log[r]) {
            r += 1;
        }
        let m = (r..n).find(|&i| is_space(log[i])).unwrap_or(n) - r;
        for j in (1..=m).rev() {
            let mut t = r + j;
            while t < n && is_space(log[t]) {
                t += 1;
            }
            if t < n && log[t] == u16::from(b'(') {
                let mut d = t + 1;
                while d < n && (u16::from(b'0')..=u16::from(b'9')).contains(&log[d]) {
                    d += 1;
                }
                if d > t + 1 && d < n && log[d] == u16::from(b')') {
                    return Some((log[r..r + j].to_vec(), log[t + 1..d].to_vec()));
                }
            }
        }
    }
    None
}

fn tmpl(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(v) => json::utf8(&crate::task::js_string(Some(v))),
    }
}

fn get<'a>(o: &'a Value, k: &str) -> Option<&'a Value> {
    match o {
        Value::Obj(o) => o.get(k),
        _ => None,
    }
}

struct Built {
    id: String,
    received_at: String,
    ty: String,
    title: Option<String>,
    message: String,
    contact: Option<String>,
    app_version: Option<String>,
    app_build: Option<String>,
    platform: Option<String>,
    os_version: Option<String>,
    device_model: Option<String>,
    payload: String,
}

fn to_report(crash: bool, s: &Value, crash_log: Option<&JsStr>, st: &State) -> Result<Built, String> {
    let attrs = match get(s, "attributes") {
        None | Some(Value::Null) => return Err("Cannot read properties of undefined (reading 'screenshots')".into()),
        Some(a) => a,
    };
    let a = |k: &str| get(attrs, k);
    let id = tmpl(get(s, "id"));
    let log = crash_log.filter(|l| !l.is_empty());
    let nl = [10u16];
    let lines: Vec<Value> = log.map(|l| l.split(|&u| u == nl[0]).take(st.cfg.report.max_log_lines).map(|x| Value::Str(x.to_vec())).collect()).unwrap_or_default();
    let shots: Vec<Value> = match a("screenshots") {
        Some(Value::Arr(xs)) => xs.iter().filter_map(|x| text(get(x, "url")).map(Value::Str)).collect(),
        _ => Vec::new(),
    };
    let message = text(a("comment")).unwrap_or_else(|| json::u(if crash { "Crashed, no comment." } else { "No comment." }));
    let mut raw = Obj::default();
    let mut put = |k: &str, v: Value| raw.set(json::u(k), v);
    put("type", json::s(if crash { "bug" } else { "feedback" }));
    put("title", json::s(if crash { "TestFlight crash" } else { "TestFlight feedback" }));
    put("message", Value::Str(message));
    put("contact", opt(text(a("email"))));
    put("app", obj(&[("locale", opt(text(a("locale"))))]));
    put("device", obj(&[
        ("platform", Value::Str(text(a("devicePlatform")).map(|p| json::lower(&p)).unwrap_or_else(|| json::u("ios")))),
        ("osVersion", opt(text(a("osVersion")))),
        ("model", opt(text(a("deviceModel")))),
        ("arch", opt(text(a("architecture")))),
        ("batteryPct", num(a("batteryPercentage"))),
        ("timezone", opt(text(a("timeZone")))),
        ("screen", obj(&[("width", num(a("screenWidthInPoints"))), ("height", num(a("screenHeightInPoints")))])),
    ]));
    if let Some(l) = log {
        put("error", obj(&[("name", json::s("TestFlight crash")), ("message", opt(exception_type(l)))]));
    }
    put("logs", Value::Arr(lines));
    put("extra", obj(&[("source", json::s("testflight")), ("submissionId", get(s, "id").cloned().unwrap_or(Value::Null)), ("bundleId", opt(text(a("buildBundleId")))), ("screenshots", Value::Arr(shots))]));
    let r = report::normalise(&Value::Obj(raw), "mobile", &st.cfg.report).map_err(|e| e.message)?;
    let v = log.and_then(|l| version(l));
    Ok(Built {
        id: format!("tf_{id}"),
        received_at: text(a("createdDate")).map(|d| json::utf8(&d)).unwrap_or_else(time::iso_now),
        ty: r.field(&["type"]).unwrap_or_default(),
        title: r.field(&["title"]),
        message: r.field(&["message"]).unwrap_or_default(),
        contact: r.field(&["contact"]),
        app_version: v.as_ref().map(|v| json::utf8(&v.0)),
        app_build: v.as_ref().map(|v| json::utf8(&v.1)),
        platform: r.field(&["device", "platform"]),
        os_version: r.field(&["device", "osVersion"]),
        device_model: r.field(&["device", "model"]),
        payload: json::stringify(&r.payload),
    })
}

// Follows a redirect as fetch does: the bearer only goes back to the API's own origin, and only https may leave it.
fn next_hop(current: &str, location: &str, api: &str) -> Result<(String, bool), String> {
    let next = url::Url::parse(current).and_then(|u| u.join(location)).map_err(|e| e.to_string())?;
    let home = url::Url::parse(api).map(|u| u.origin()).map_err(|e| e.to_string())?;
    let same = next.origin() == home;
    if !same && next.scheme() != "https" {
        return Err("a redirect left https".into());
    }
    Ok((next.into(), same))
}

async fn follow(asc: &AscConfig, token: &str, path: &str) -> Result<http::Response, String> {
    let (mut url, mut bearer) = (format!("{}{path}", asc.api), true);
    for _ in 0..5 {
        let res = http::get_with(&url, CAP, bearer.then_some(token)).await.map_err(|e| e.to_string())?;
        match (res.status, &res.location) {
            (301 | 302 | 303 | 307 | 308, Some(location)) => (url, bearer) = next_hop(&url, location, &asc.api)?,
            _ => return Ok(res),
        }
    }
    Err("too many redirects".into())
}

async fn fetch(asc: &AscConfig, token: &str, path: &str) -> Result<Value, String> {
    let res = tokio::time::timeout(Duration::from_secs(300), follow(asc, token, path)).await.map_err(|_| "timed out".to_string())??;
    if !(200..300).contains(&res.status) {
        return Err(format!("{path} answered {}", res.status));
    }
    json::parse(&json::u(&String::from_utf8_lossy(&res.body))).ok_or("Unexpected token in JSON".to_string())
}

async fn poll_once(st: &Arc<State>, asc: &AscConfig, now: i64) -> Result<usize, String> {
    let pem = std::fs::read_to_string(&asc.key_path).map_err(|e| e.to_string())?;
    let token = token(asc, &pem, now)?;
    let mut added = 0;
    for crash in [true, false] {
        let list = fetch(asc, &token, &format!("/v1/apps/{}/betaFeedback{}Submissions?limit=50&sort=-createdDate", asc.app_id, if crash { "Crash" } else { "Screenshot" })).await?;
        let subs: Vec<Value> = match get(&list, "data") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Arr(a)) => a.clone(),
            Some(_) => return Err("is not iterable".into()),
        };
        for s in &subs {
            let id = tmpl(get(s, "id"));
            if matches!(db::get_report(&st.db.lock().unwrap_or_else(|e| e.into_inner()), &format!("tf_{id}")), Ok(Some(_))) {
                continue;
            }
            let mut log = None;
            if crash {
                let got = fetch(asc, &token, &format!("/v1/betaFeedbackCrashSubmissions/{id}/crashLog")).await.ok();
                log = got.as_ref().and_then(|g| get(g, "data")).and_then(|d| get(d, "attributes")).and_then(|a| get(a, "logText")).and_then(|t| match t {
                    Value::Str(s) => Some(s.clone()),
                    _ => None,
                });
            }
            let report = to_report(crash, s, log.as_ref(), st)?;
            let stored = {
                let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
                let new = db::NewReport {
                    id: &report.id,
                    received_at: &report.received_at,
                    ty: &report.ty,
                    title: report.title.clone(),
                    message: report.message.clone(),
                    contact: report.contact.clone(),
                    app_id: "mobile",
                    app_version: report.app_version.clone(),
                    app_build: report.app_build.clone(),
                    app_channel: Some("testflight".into()),
                    app_commit: None,
                    install_id: None,
                    platform: report.platform.clone(),
                    os_version: report.os_version.clone(),
                    device_model: report.device_model.clone(),
                    identity_subject: None,
                    ip: None,
                    user_agent: None,
                    payload: report.payload.clone(),
                };
                db::insert_report(&db, &new).map_err(|e| e.to_string())?;
                (st.cfg.notify_on == "receive").then(|| db::get_report(&db, &report.id).ok().flatten()).flatten()
            };
            let st = st.clone();
            tokio::spawn(async move {
                if let Some(stored) = stored {
                    crate::notify::notify(&st, &stored).await;
                }
                crate::triage::tick(st).await;
            });
            added += 1;
        }
    }
    if added > 0 {
        eprintln!("[testflight] {added} new submission(s)");
    }
    Ok(added)
}

pub async fn poll(st: &Arc<State>, now: i64) -> usize {
    let Some(asc) = &st.cfg.asc else { return 0 };
    poll_once(st, asc, now).await.unwrap_or_else(|e| {
        eprintln!("[testflight] poll failed: {e}");
        0
    })
}

pub fn start(st: &Arc<State>) {
    let Some(asc) = &st.cfg.asc else { return };
    let st = st.clone();
    let every = Duration::from_secs(asc.poll_minutes as u64 * 60);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(every);
        loop {
            ticker.tick().await;
            poll(&st, time::now_ms()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_keep_the_bearer_only_on_the_api_origin() {
        let api = "https://api.example";
        assert_eq!(next_hop("https://api.example/v1/a", "/v1/b", api).unwrap(), ("https://api.example/v1/b".into(), true));
        assert_eq!(next_hop("https://api.example/v1/a", "https://cdn.example/log", api).unwrap(), ("https://cdn.example/log".into(), false));
        assert!(next_hop("https://api.example/v1/a", "http://cdn.example/log", api).is_err());
        assert_eq!(next_hop("http://127.0.0.1:9/asc/a", "/asc/b", "http://127.0.0.1:9/asc").unwrap().1, true);
    }
}
