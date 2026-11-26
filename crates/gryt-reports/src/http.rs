//! `index.ts` and `http.ts`: the listener, CORS, and the public routes. Headers are read the way
//! Node hands them over: latin1, duplicates joined with ", " except the ones Node keeps first.

use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{HeaderMap, Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rusqlite::Connection;

use crate::config::Config;
use crate::json::{self, Obj, Value};
use crate::{db, time};

pub type Res = Response<Full<Bytes>>;

#[derive(Debug)]
pub struct HttpError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub retry_after: Option<i64>,
}

impl HttpError {
    pub fn new(status: u16, code: &'static str, message: &str) -> Self {
        HttpError { status, code, message: message.into(), retry_after: None }
    }

    /// What `respondToError` says for anything that isn't an HttpError.
    pub fn internal() -> Self {
        Self::new(500, "internal", "Something went wrong")
    }
}

pub struct State {
    pub cfg: Config,
    pub db: Mutex<Connection>,
}

const KEPT_FIRST: [&str; 18] = [
    "age", "authorization", "content-length", "content-type", "etag", "expires", "from", "host", "if-modified-since", "if-unmodified-since",
    "last-modified", "location", "max-forwards", "proxy-authorization", "referer", "retry-after", "server", "user-agent",
];

fn latin1(v: &HeaderValue) -> String {
    v.as_bytes().iter().map(|&b| char::from(b)).collect()
}

/// `req.headers[name]`.
fn raw_header(h: &HeaderMap, name: &str) -> Option<String> {
    let mut all = h.get_all(name).iter().map(latin1);
    let first = all.next()?;
    if KEPT_FIRST.contains(&name) {
        return Some(first);
    }
    Some(all.fold(first, |acc, v| format!("{acc}, {v}")))
}

/// `header()`: trimmed, and empty is absent.
fn header(h: &HeaderMap, name: &str) -> Option<String> {
    raw_header(h, name).map(|v| json::utf8(json::trim(&json::u(&v)))).filter(|v| !v.is_empty())
}

fn json_res(status: u16, body: &Value, extra: &[(&'static str, String)], cors: &[(&'static str, String)]) -> Res {
    let text = json::stringify(body);
    let mut res = Response::new(Full::new(Bytes::from(text.clone())));
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let hs = res.headers_mut();
    for (k, v) in cors.iter().chain([("content-type", "application/json; charset=utf-8".to_string()), ("content-length", text.len().to_string()), ("x-content-type-options", "nosniff".into())].iter()).chain(extra) {
        if let Ok(v) = HeaderValue::from_bytes(v.as_bytes()) {
            hs.insert(*k, v);
        }
    }
    res
}

fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Obj(Obj(fields.iter().map(|(k, v)| (json::u(k), v.clone())).collect()))
}

fn error_res(e: &HttpError, cors: &[(&'static str, String)]) -> Res {
    let extra: Vec<_> = e.retry_after.map(|r| ("retry-after", r.to_string())).into_iter().collect();
    json_res(e.status, &obj(&[("error", json::s(e.code)), ("message", json::s(&e.message))]), &extra, cors)
}

/// `isAllowedOrigin`: listed, or loopback over http(s), which a browser can't forge.
pub fn is_allowed_origin(origin: &str, allowed: &[String]) -> bool {
    if allowed.iter().any(|a| a == "*" || a == origin) {
        return true;
    }
    let Ok(u) = url::Url::parse(origin) else { return false };
    matches!(u.scheme(), "http" | "https") && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

fn cors_headers(h: &HeaderMap, allowed: &[String]) -> Vec<(&'static str, String)> {
    let Some(origin) = header(h, "origin").filter(|o| is_allowed_origin(o, allowed)) else { return Vec::new() };
    vec![
        ("access-control-allow-origin", origin),
        ("vary", "origin".into()),
        ("access-control-allow-headers", "content-type, x-gryt-app, x-gryt-app-key, x-gryt-identity".into()),
        ("access-control-allow-methods", "POST, OPTIONS".into()),
        ("access-control-max-age", "86400".into()),
    ]
}

async fn handle(st: Arc<State>, req: Request<Incoming>) -> Result<Res, Infallible> {
    let (parts, _body) = req.into_parts();
    let h = &parts.headers;
    // `new URL(req.url, "http://" + host)` throws before CORS is applied, so a bad Host is a 500.
    let host = raw_header(h, "host").unwrap_or("localhost".into());
    let target = parts.uri.to_string();
    let Some(path) = url::Url::parse(&format!("http://{host}")).ok().and_then(|base| base.join(&target).ok()).map(|u| u.path().to_string()) else {
        return Ok(error_res(&HttpError::internal(), &[]));
    };
    let cors = cors_headers(h, &st.cfg.cors_origins);

    if parts.method == Method::OPTIONS {
        let mut res = Response::new(Full::new(Bytes::new()));
        *res.status_mut() = StatusCode::NO_CONTENT;
        for (k, v) in &cors {
            if let Ok(v) = HeaderValue::from_bytes(v.as_bytes()) {
                res.headers_mut().insert(*k, v);
            }
        }
        return Ok(res);
    }
    if path == "/" || path == "/healthz" {
        return Ok(json_res(200, &obj(&[("ok", Value::Bool(true))]), &[], &cors));
    }
    Ok(error_res(&HttpError::new(404, "not_found", "No such endpoint"), &cors))
}

pub async fn run(cfg: Config) -> std::io::Result<()> {
    let db = db::open(&cfg.data_dir).map_err(std::io::Error::other)?;
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    eprintln!("[reports] {} on {}:{} — reports in, inbox at /admin", cfg.version, cfg.host, cfg.port);
    eprintln!("[reports] {} app key(s), signature {}", cfg.app_keys.len(), if cfg.require_signature { "required" } else { "optional" });
    if cfg.trust_proxy && cfg.trusted_proxies.is_empty() {
        eprintln!("[reports] Forwarding headers are believed from any peer. Anything that can reach this port directly can name its own address and opt out of every rate limit and ban. Set REPORTS_TRUSTED_PROXIES.");
    }
    let st = Arc::new(State { cfg, db: Mutex::new(db) });
    scrub(&st);
    let hourly = st.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + std::time::Duration::from_secs(3600), std::time::Duration::from_secs(3600));
        loop {
            every.tick().await;
            let _ = db::prune_rate_events(&hourly.db.lock().unwrap_or_else(|e| e.into_inner()), time::now_ms() - 86_400_000);
            scrub(&hourly);
        }
    });
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let st = st.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |req| handle(st.clone(), req));
            let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), svc).await;
        });
    }
}

/// `scrubOldIdentifiers`: forget who sent a report once nothing reads it.
fn scrub(st: &State) {
    let days = st.cfg.identifier_days;
    if days <= 0 {
        return;
    }
    let before = time::iso(time::now_ms() - days * 86_400_000);
    let n = st.db.lock().map(|db| db::scrub_report_identifiers(&db, &before).unwrap_or(0)).unwrap_or(0);
    if n > 0 {
        eprintln!("[reports] Forgot the sender of {n} report(s) older than {days} days");
    }
}
