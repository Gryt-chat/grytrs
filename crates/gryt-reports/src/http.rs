//! `index.ts` and `http.ts`: the listener, CORS, and the public routes. Headers are read the way
//! Node hands them over: latin1, duplicates joined with ", " except the ones Node keeps first.

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{HeaderMap, Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rand_core::{OsRng, RngCore};
use rusqlite::Connection;

use crate::config::Config;
use crate::json::{self, Obj, Value};
use crate::limits::{self, Submitter};
use crate::{admin, auth, db, report, time, unknown_apps};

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

/// The request ends with no answer: `req.destroy()` takes the socket before the 413 is written (GRYT-2339).
pub struct Reset;

impl std::fmt::Debug for Reset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("connection reset")
    }
}

impl std::fmt::Display for Reset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("connection reset")
    }
}

impl std::error::Error for Reset {}

pub struct State {
    pub cfg: Config,
    pub db: Mutex<Connection>,
    pub oidc: crate::oidc::Runtime,
    pub dashboard: Option<crate::dashboard::Dashboard>,
    pub model: crate::models::Model,
    pub mailer: Option<crate::mail::Mailer>,
    pub triaging: std::sync::atomic::AtomicBool,
    named_proxies: Mutex<Vec<String>>,
    pub(crate) unknown_recent: Mutex<unknown_apps::Recent>,
}

const KEPT_FIRST: [&str; 18] = [
    "age", "authorization", "content-length", "content-type", "etag", "expires", "from", "host", "if-modified-since", "if-unmodified-since",
    "last-modified", "location", "max-forwards", "proxy-authorization", "referer", "retry-after", "server", "user-agent",
];

fn latin1(v: &HeaderValue) -> String {
    v.as_bytes().iter().map(|&b| char::from(b)).collect()
}

/// `req.headers[name]`.
pub(crate) fn raw_header(h: &HeaderMap, name: &str) -> Option<String> {
    let mut all = h.get_all(name).iter().map(latin1);
    let first = all.next()?;
    if KEPT_FIRST.contains(&name) {
        return Some(first);
    }
    let glue = if name == "cookie" { "; " } else { ", " };
    Some(all.fold(first, |acc, v| format!("{acc}{glue}{v}")))
}

/// `header()`: trimmed, and empty is absent.
pub(crate) fn header(h: &HeaderMap, name: &str) -> Option<String> {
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

pub(crate) fn obj(fields: &[(&str, Value)]) -> Value {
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

fn normalise_ip(a: &str) -> &str {
    a.strip_prefix("::ffff:").unwrap_or(a)
}

/// `clientIp`. Forwarding headers are believed only when REPORTS_TRUST_PROXY says something in
/// front sets them, and only from a pinned proxy when there is one.
pub(crate) fn client_ip(st: &State, h: &HeaderMap, peer: &str, announce: bool) -> String {
    let (trust, pinned) = (st.cfg.trust_proxy, &st.cfg.trusted_proxies);
    if !trust || !(pinned.is_empty() || pinned.iter().any(|p| p == normalise_ip(peer))) {
        return peer.into();
    }
    let (cf, real, fwd) = (header(h, "cf-connecting-ip"), header(h, "x-real-ip"), header(h, "x-forwarded-for"));
    if announce && pinned.is_empty() && (cf.is_some() || real.is_some() || fwd.is_some()) {
        name_the_proxy(st, normalise_ip(peer));
    }
    if let Some(ip) = cf.or(real) {
        return ip;
    }
    fwd.and_then(|f| f.split(',').map(|s| json::utf8(json::trim(&json::u(s)))).rfind(|s| !s.is_empty())).unwrap_or(peer.into())
}

fn name_the_proxy(st: &State, peer: &str) {
    let mut named = st.named_proxies.lock().unwrap_or_else(|e| e.into_inner());
    if named.iter().any(|p| p == peer) {
        return;
    }
    named.push(peer.into());
    eprintln!("[reports] Believed a forwarding header from {peer}. If that is the proxy, set REPORTS_TRUSTED_PROXIES={peer} and it will stop being believed from anywhere else.");
}

/// `readBody`: bytes as they arrive, not Content-Length, held to `max`.
pub(crate) async fn read_body(body: Incoming, max: usize) -> Result<Vec<u8>, Reset> {
    let mut out = Vec::new();
    let mut body = body;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { return Err(Reset) };
        if let Ok(data) = frame.into_data() {
            if out.len() + data.len() > max {
                return Err(Reset);
            }
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}

async fn handle(st: Arc<State>, req: Request<Incoming>, peer: String) -> Result<Res, Reset> {
    let (parts, body) = req.into_parts();
    let h = &parts.headers;
    // `new URL(req.url, "http://" + host)` throws before CORS is applied, so a bad Host is a 500.
    let host = raw_header(h, "host").unwrap_or("localhost".into());
    let target = parts.uri.to_string();
    let Some(url) = url::Url::parse(&format!("http://{host}")).ok().and_then(|base| base.join(&target).ok()) else {
        return Ok(error_res(&HttpError::internal(), &[]));
    };
    let path = url.path().to_string();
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
    let result = if path == "/v1/reports" && parts.method == Method::POST {
        ingest(&st, h, body, &peer).await?
    } else if path == "/v1/unknown-apps" && parts.method == Method::POST {
        take_unknown_apps(&st, h, body, &peer).await?
    } else if path == "/v1/unknown-apps" && parts.method == Method::GET {
        give_unknown_apps(&st, h)
    } else if path == "/v1/waitlist" && parts.method == Method::POST {
        crate::waitlist::join(&st, h, body, &peer).await?
    } else if path == "/v1/waitlist/leave" && (parts.method == Method::GET || parts.method == Method::POST) {
        let token = url.query_pairs().find(|(k, _)| k == "t").map(|(_, v)| v.into_owned()).unwrap_or_default();
        match crate::waitlist::leave(&st, parts.method == Method::POST, &token) {
            Ok(html) => return Ok(raw_res(200, &[("content-type", "text/html; charset=utf-8".into()), ("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'".into()), ("referrer-policy", "no-referrer".into()), ("x-content-type-options", "nosniff".into())], html.into_bytes(), &cors)),
            Err(e) => Err(e),
        }
    } else if path.starts_with("/admin") {
        let q: Vec<(String, String)> = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
        match admin::handle(&st, h, &parts.method, &path, &q, body).await? {
            Ok(admin::Out::Json(status, v)) => Ok((status, v)),
            Ok(admin::Out::Redirect(status, location, cookies)) => return Ok(redirect(status, &location, &cookies, &cors)),
            Ok(admin::Out::Html(status, html, cookies)) => return Ok(html_res(status, html, &cookies, &cors)),
            Ok(admin::Out::Raw(status, headers, body)) => return Ok(raw_res(status, &headers, body, &cors)),
            Err(e) => Err(e),
        }
    } else {
        Err(HttpError::new(404, "not_found", "No such endpoint"))
    };
    Ok(match result {
        Ok((status, v)) => json_res(status, &v, &[], &cors),
        Err(e) => error_res(&e, &cors),
    })
}

fn raw_res(status: u16, headers: &[(&'static str, String)], body: Vec<u8>, cors: &[(&'static str, String)]) -> Res {
    let len = body.len().to_string();
    let mut res = Response::new(Full::new(Bytes::from(body)));
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    for (k, v) in cors.iter().chain(headers).chain([("content-length", len)].iter()) {
        if let Ok(v) = HeaderValue::from_bytes(v.as_bytes()) {
            res.headers_mut().insert(*k, v);
        }
    }
    res
}

fn html_res(status: u16, html: String, cookies: &[String], cors: &[(&'static str, String)]) -> Res {
    let mut res = redirect(status, "", cookies, cors);
    res.headers_mut().remove("location");
    res.headers_mut().insert("content-type", HeaderValue::from_static("text/html; charset=utf-8"));
    // Node sends this one page without a length.
    res.headers_mut().insert("transfer-encoding", HeaderValue::from_static("chunked"));
    *res.body_mut() = Full::new(Bytes::from(html));
    res
}

fn redirect(status: u16, location: &str, cookies: &[String], cors: &[(&'static str, String)]) -> Res {
    let mut res = Response::new(Full::new(Bytes::new()));
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let hs = res.headers_mut();
    for (k, v) in cors {
        if let Ok(v) = HeaderValue::from_bytes(v.as_bytes()) {
            hs.insert(*k, v);
        }
    }
    for c in cookies {
        if let Ok(v) = HeaderValue::from_bytes(c.as_bytes()) {
            hs.append("set-cookie", v);
        }
    }
    if let Ok(v) = HeaderValue::from_bytes(location.as_bytes()) {
        hs.insert("location", v);
    }
    res
}

fn random_hex() -> String {
    let mut b = [0u8; 4];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `ingest`. What the request claims is checked before anything is parsed, and a report that
/// fails validation uses up nobody's allowance.
async fn ingest(st: &Arc<State>, h: &HeaderMap, body: Incoming, peer: &str) -> Result<Result<(u16, Value), HttpError>, Reset> {
    let cfg = &st.cfg;
    if header(h, "origin").is_some_and(|o| !is_allowed_origin(&o, &cfg.cors_origins)) {
        return Ok(Err(HttpError::new(403, "origin_not_allowed", "Not a place reports come from")));
    }
    let raw = read_body(body, cfg.max_body_bytes).await?;
    Ok((|| {
        let app_id = auth::check_app_key(header(h, "x-gryt-app").as_deref(), header(h, "x-gryt-app-key").as_deref(), &cfg.app_keys, cfg.allow_unkeyed)?;
        let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
        let mut subject = None;
        if let Some(assertion) = header(h, "x-gryt-identity") {
            let now = time::now_ms();
            let v = auth::verify_identity(&assertion, &raw, now)?;
            if !db::claim_assertion(&db, &v.jti, v.expires_at_ms, now).map_err(|_| HttpError::internal())? {
                return Err(HttpError::new(401, "replayed_assertion", "This assertion has been used"));
            }
            subject = Some(v.subject);
        } else if cfg.require_signature {
            return Err(HttpError::new(401, "signature_required", "X-Gryt-Identity is required"));
        }

        let text: Vec<u16> = String::from_utf8_lossy(&raw).encode_utf16().collect();
        let Some(parsed) = json::parse(&text) else { return Err(HttpError::new(400, "invalid_json", "Body is not valid JSON")) };
        let r = report::normalise(&parsed, &app_id, &cfg.report)?;

        let now = time::now_ms();
        let now_iso = time::iso(now);
        let who = Submitter { ip: client_ip(st, h, peer, true), app_id: app_id.clone(), install_id: r.field(&["app", "installId"]), subject };
        let id = report::new_id(now, &random_hex());
        let ty = r.field(&["type"]).unwrap_or_default();
        let accepted = obj(&[("id", json::s(&id)), ("receivedAt", json::s(&now_iso))]);
        let internal = |_| HttpError::internal();

        if let Some((ban, kind)) = limits::ban_for(&db, &who, &now_iso).map_err(internal)? {
            limits::record_blocked(&db, &who, &ban, now).map_err(internal)?;
            eprintln!("[reports] {kind} ban {ban} swallowed a {ty}");
            return Ok((202, accepted));
        }
        limits::assert_within(&db, &who, &cfg.limits, now)?;

        let header_ua = header(h, "user-agent");
        let new = db::NewReport {
            id: &id,
            received_at: &now_iso,
            ty: &ty,
            title: r.field(&["title"]),
            message: r.field(&["message"]).unwrap_or_default(),
            contact: r.field(&["contact"]),
            app_id: &app_id,
            app_version: r.field(&["app", "version"]),
            app_build: r.field(&["app", "build"]),
            app_channel: r.field(&["app", "channel"]),
            app_commit: r.field(&["app", "commit"]),
            install_id: who.install_id.clone(),
            platform: r.field(&["device", "platform"]),
            os_version: r.field(&["device", "osVersion"]),
            device_model: r.field(&["device", "model"]),
            identity_subject: who.subject.as_deref(),
            ip: Some(&who.ip),
            user_agent: r.field(&["runtime", "userAgent"]).or(header_ua),
            payload: json::stringify(&r.payload),
        };
        db::insert_report(&db, &new).map_err(internal)?;
        limits::record_submission(&db, &who, now).map_err(internal)?;
        // The version isn't cleaned, so control characters in it reach this line (GRYT-2341).
        eprintln!("[reports] {id} {ty} from {app_id} {}", new.app_version.as_deref().unwrap_or("?"));
        let stored = (cfg.notify_on == "receive").then(|| db::get_report(&db, &id).ok().flatten()).flatten();
        let st = st.clone();
        tokio::spawn(async move {
            if let Some(stored) = stored {
                crate::notify::notify(&st, &stored).await;
            }
            crate::triage::tick(st).await;
        });
        Ok((202, accepted))
    })())
}

/// `takeUnknownApps`: the limit is charged before the body is read.
async fn take_unknown_apps(st: &State, h: &HeaderMap, body: Incoming, peer: &str) -> Result<Result<(u16, Value), HttpError>, Reset> {
    let cfg = &st.cfg;
    if let Err(e) = auth::check_app_key(header(h, "x-gryt-app").as_deref(), header(h, "x-gryt-app-key").as_deref(), &cfg.app_keys, cfg.allow_unkeyed) {
        return Ok(Err(e));
    }
    let ip = client_ip(st, h, peer, false);
    if !st.unknown_recent.lock().unwrap_or_else(|e| e.into_inner()).within_limit(&ip, time::now_ms(), unknown_apps::PER_HOUR) {
        let mut e = HttpError::new(429, "rate_limited", "Too many");
        e.retry_after = Some(3600);
        return Ok(Err(e));
    }
    let raw = read_body(body, 4096).await?;
    Ok((|| {
        let text: Vec<u16> = String::from_utf8_lossy(&raw).encode_utf16().collect();
        let Some(parsed) = json::parse(&text) else { return Err(HttpError::new(400, "invalid_json", "Body is not valid JSON")) };
        let ids = unknown_apps::clean_ids(&parsed)?;
        if !ids.is_empty() {
            let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
            db::record_unknown_apps(&db, &ids, &time::iso_now()).map_err(|_| HttpError::internal())?;
        }
        Ok((202, obj(&[("accepted", Value::Num(ids.len() as f64))])))
    })())
}

/// `giveUnknownApps`: 404 for anyone without the token, so the route isn't there to find.
fn give_unknown_apps(st: &State, h: &HeaderMap) -> Result<(u16, Value), HttpError> {
    if !unknown_apps::may_read(header(h, "authorization").as_deref(), st.cfg.unknown_apps_token.as_deref()) {
        return Err(HttpError::new(404, "not_found", "No such endpoint"));
    }
    let since = time::iso(time::now_ms() - unknown_apps::LISTED_FOR_MS);
    let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
    let ids = db::prune_unknown_apps(&db, &since).and_then(|_| db::list_unknown_apps(&db, &since, unknown_apps::MAX_LISTED)).map_err(|_| HttpError::internal())?;
    Ok((200, obj(&[("ids", Value::Arr(ids.iter().map(|i| json::s(i)).collect()))])))
}

pub async fn run(cfg: Config) -> std::io::Result<()> {
    let db = db::open(&cfg.data_dir).map_err(std::io::Error::other)?;
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    eprintln!("[reports] {} on {}:{} — reports in, inbox at /admin", cfg.version, cfg.host, cfg.port);
    eprintln!("[reports] {} app key(s), signature {}", cfg.app_keys.len(), if cfg.require_signature { "required" } else { "optional" });
    if cfg.trust_proxy && cfg.trusted_proxies.is_empty() {
        eprintln!("[reports] Forwarding headers are believed from any peer. Anything that can reach this port directly can name its own address and opt out of every rate limit and ban. Set REPORTS_TRUSTED_PROXIES.");
    }
    eprintln!("{}", cfg.oidc.as_ref().map_or("[reports] admin token only".to_string(), |o| format!("[reports] sign in through {}", o.issuer)));
    let dashboard = crate::dashboard::Dashboard::open(&cfg.ui_dir);
    let model = crate::models::Model::new(&cfg.triage);
    let mailer = (!cfg.digest.smtp.host.is_empty()).then(|| crate::mail::Mailer::new(&cfg.digest.smtp).map_err(|e| eprintln!("[mail] {e}")).ok()).flatten();
    let st = Arc::new(State { cfg, dashboard, model, mailer, triaging: Default::default(), db: Mutex::new(db), oidc: Default::default(), named_proxies: Mutex::new(Vec::new()), unknown_recent: Default::default() });
    crate::triage::start(&st);
    crate::digest::start(&st);
    crate::testflight::start(&st);
    scrub(&st);
    let hourly = st.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + std::time::Duration::from_secs(3600), std::time::Duration::from_secs(3600));
        loop {
            every.tick().await;
            let _ = limits::prune_old_events(&hourly.db.lock().unwrap_or_else(|e| e.into_inner()), time::now_ms());
            scrub(&hourly);
        }
    });
    loop {
        let Ok((stream, addr)) = listener.accept().await else { continue };
        let st = st.clone();
        let peer = addr.ip().to_string();
        tokio::spawn(async move {
            let svc = service_fn(move |req| handle(st.clone(), req, peer.clone()));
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
