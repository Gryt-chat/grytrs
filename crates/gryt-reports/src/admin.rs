//! `admin.ts`, the JSON API and the actions behind it, with the static admin token. Sign-in
//! through OIDC, the dashboard and the HTML pages, task filing and the digest come later.

use hyper::HeaderMap;
use hyper::Method;
use hyper::body::Incoming;
use rand_core::{OsRng, RngCore};
use rusqlite::types::Value as Sql;

use crate::http::{HttpError, Reset, State, header, obj, read_body};
use crate::json::{self, Obj, Value};
use crate::{db, oidc, pages, time};

const COOKIE: &str = "gryt_reports_admin";
const SESSION_COOKIE: &str = "gryt_reports_session";
const LOGIN_COOKIE: &str = "gryt_reports_login";
const PAGE_SIZE: i64 = 50;
const STATUSES: [&str; 5] = ["new", "open", "resolved", "wont_do", "duplicate"];
const BAN_KINDS: [&str; 4] = ["ip", "install", "subject", "app"];

pub enum Out {
    Json(u16, Value),
    Redirect(u16, String, Vec<String>),
    Html(u16, String, Vec<String>),
    Raw(u16, Vec<(&'static str, String)>, Vec<u8>),
}

type Answer = Result<Out, HttpError>;

fn err(status: u16, code: &'static str, message: &str) -> HttpError {
    HttpError::new(status, code, message)
}

fn internal<E>(_: E) -> HttpError {
    HttpError::internal()
}

fn token_matches(given: &str, expected: &str) -> bool {
    given.len() == expected.len() && given.bytes().zip(expected.bytes()).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// `decodeURIComponent`: a bad escape or invalid UTF-8 throws, which is a 500.
fn decode_uri_component(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    let hex = |i: usize| -> Option<u8> {
        let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
        if !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        u8::from_str_radix(h, 16).ok()
    };
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let first = hex(i)?;
        i += 3;
        let n = match first {
            0..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return None,
        };
        let mut seq = vec![first];
        for _ in 1..n {
            if b.get(i) != Some(&b'%') {
                return None;
            }
            seq.push(hex(i)?);
            i += 3;
        }
        std::str::from_utf8(&seq).ok()?;
        out.extend(seq);
    }
    String::from_utf8(out).ok()
}

fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// `cookie()`: the first pair with this name, decoded.
fn cookie(h: &HeaderMap, want: &str) -> Result<Option<String>, HttpError> {
    let all = header(h, "cookie").unwrap_or_default();
    for pair in all.split(';') {
        let t = json::utf8(json::trim(&json::u(pair)));
        let mut parts = t.split('=');
        if parts.next() == Some(want) {
            let rest = parts.collect::<Vec<_>>().join("=");
            return decode_uri_component(&rest).map(Some).ok_or_else(HttpError::internal);
        }
    }
    Ok(None)
}

/// Who is asking: a person signed in with their account, or a script holding the static token.
pub enum Actor {
    Token,
    Person(String),
}

impl Actor {
    fn by(&self) -> &str {
        match self {
            Actor::Token => "the admin token",
            Actor::Person(name) => name,
        }
    }
}

/// `authorise`: the bearer token, else the session when sign-in is on, else the token's cookie.
fn authorise(st: &State, h: &HeaderMap) -> Result<Option<Actor>, HttpError> {
    let token = st.cfg.admin_token.as_deref();
    if let (Some(token), Some(auth)) = (token, header(h, "authorization").filter(|a| a.starts_with("Bearer "))) {
        return Ok(token_matches(json::utf8(json::trim(&json::u(&auth[7..]))).as_str(), token).then_some(Actor::Token));
    }
    if let Some(oidc) = &st.cfg.oidc {
        let Some(raw) = cookie(h, SESSION_COOKIE)? else { return Ok(None) };
        let Some(session) = oidc::read_session(oidc, &raw, time::now_ms()) else { return Ok(None) };
        let found = db::find_admin(&lock(st), &session.subject, &session.name, None).map_err(internal)?;
        return Ok(found.map(|_| Actor::Person(session.name)));
    }
    Ok(match (cookie(h, COOKIE)?, token) {
        (Some(raw), Some(token)) if token_matches(&raw, token) => Some(Actor::Token),
        _ => None,
    })
}

fn query<'a>(q: &'a [(String, String)], key: &str) -> Option<&'a str> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn filter_from(q: &[(String, String)]) -> db::ListFilter {
    let pick = |key: &str, allowed: &[&str]| query(q, key).filter(|v| allowed.contains(v)).map(str::to_string);
    db::ListFilter {
        ty: pick("type", &["bug", "feedback"]),
        verdict: query(q, "verdict").filter(|v| !v.is_empty()).map(str::to_string),
        status: pick("status", &STATUSES),
        triage: pick("triage", &["pending", "done", "error"]),
        shelf: if matches!(query(q, "shelf"), Some("closed" | "all")) { query(q, "shelf").unwrap_or_default().into() } else { "open".into() },
        unread_only: query(q, "unread") == Some("1"),
        search: query(q, "q").filter(|v| !v.is_empty()).map(str::to_string),
    }
}

/// `offsetFrom`, as the JS number it is.
fn offset_from(q: &[(String, String)]) -> f64 {
    let raw = query(q, "page").filter(|v| !v.is_empty()).unwrap_or("1");
    let page = json::to_number(&json::u(raw));
    if page.is_finite() && page > 1.0 { (page.floor() - 1.0) * PAGE_SIZE as f64 } else { 0.0 }
}

/// `/admin{variant}{mid}{id}/{tail}`, with the id made of word characters and the tail one of `tails`.
fn route<'a>(path: &'a str, variants: &[&'static str], mid: &str, tails: &[&str]) -> Option<(&'static str, &'a str, &'a str)> {
    for v in variants {
        let Some(rest) = path.strip_prefix(&format!("/admin{v}{mid}")) else { continue };
        let (id, tail) = rest.split_once('/').unwrap_or((rest, ""));
        if word(id) && tails.contains(&tail) {
            return Some((v, id, tail));
        }
    }
    None
}

fn word(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn js_trim_slice(v: &str, max: usize) -> Vec<u16> {
    let u = json::u(v);
    let t = json::trim(&u);
    t[..t.len().min(max)].to_vec()
}

fn base36(mut n: u64) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn new_id(prefix: &str) -> String {
    let mut b = [0u8; 6];
    OsRng.fill_bytes(&mut b);
    let rand: String = b.iter().map(|x| char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[(*x % 36) as usize])).collect();
    format!("{prefix}_{}{rand}", base36(time::now_ms() as u64))
}

/// `value.toString()` for what JSON can hold; an object with its own `toString` key throws.
pub(crate) fn js_to_string(v: &Value) -> Result<String, HttpError> {
    Ok(match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => json::number(*n),
        Value::Str(s) => json::utf8(s),
        Value::Arr(a) => a.iter().map(js_to_string).collect::<Result<Vec<_>, _>>()?.join(","),
        Value::Obj(o) if o.get("toString").is_some() => return Err(HttpError::internal()),
        Value::Obj(_) => "[object Object]".into(),
    })
}

pub(crate) fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A value as node:sqlite binds it: numbers are REAL, booleans 0/1, objects throw.
fn bind(v: &Value) -> Result<Sql, HttpError> {
    Ok(match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Num(n) => Sql::Real(*n),
        Value::Str(s) => Sql::Text(json::utf8(s)),
        _ => return Err(HttpError::internal()),
    })
}

/// A request body read as JSON or as a form, by its content type.
enum Fields {
    Json(Value),
    Form(Vec<(String, String)>),
}

impl Fields {
    fn read(h: &HeaderMap, raw: &[u8], json_only: bool) -> Result<Fields, HttpError> {
        let text = String::from_utf8_lossy(raw).into_owned();
        if json_only || header(h, "content-type").is_some_and(|c| c.contains("application/json")) {
            let text = if text.is_empty() { "{}".to_string() } else { text };
            return json::parse(&json::u(&text)).map(Fields::Json).ok_or_else(HttpError::internal);
        }
        Ok(Fields::Form(url::form_urlencoded::parse(text.as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned())).collect()))
    }

    fn get(&self, key: &str) -> Result<Option<Value>, HttpError> {
        match self {
            Fields::Json(Value::Null) => Err(HttpError::internal()),
            Fields::Json(Value::Obj(o)) => Ok(o.get(key).cloned()),
            Fields::Json(_) => Ok(None),
            Fields::Form(f) => Ok(f.iter().rev().find(|(k, _)| k == key).map(|(_, v)| json::s(v))),
        }
    }

    /// `fields[key]?.toString().trim().slice(0, max) || null`, as the JS string it is.
    fn note(&self, key: &str, max: usize) -> Result<Option<Vec<u16>>, HttpError> {
        Ok(match self.get(key)? {
            None | Some(Value::Null) => None,
            Some(v) => Some(js_trim_slice(&js_to_string(&v)?, max)).filter(|s| !s.is_empty()),
        })
    }
}

fn lock(st: &State) -> std::sync::MutexGuard<'_, rusqlite::Connection> {
    st.db.lock().unwrap_or_else(|e| e.into_inner())
}

fn rows(list: Vec<Obj>) -> Value {
    Value::Arr(list.into_iter().map(Value::Obj).collect())
}

fn spread(base: Obj, extra: &[(&str, Value)]) -> Value {
    let mut o = base;
    for (k, v) in extra {
        o.set(json::u(k), v.clone());
    }
    Value::Obj(o)
}

/// `signOutCookies`: every one is cleared every time, with the attributes it was set with.
fn sign_out_cookies(secure: bool) -> Vec<String> {
    let flag = if secure { " Secure;" } else { "" };
    vec![
        format!("{SESSION_COOKIE}=; HttpOnly;{flag} SameSite=Lax; Path=/admin; Max-Age=0"),
        format!("{COOKIE}=; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=0"),
        clear_login(),
    ]
}

fn clear_login() -> String {
    format!("{LOGIN_COOKIE}=; HttpOnly; SameSite=Lax; Path=/admin; Max-Age=0")
}

/// `esc`: the five characters that matter in HTML.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// What somebody sees when their account is not on the list.
fn denied_page(name: &str) -> String {
    include_str!("denied.html").replace("${esc(name)}", &esc(name))
}

/// `handleAdmin`, for a path that starts with `/admin`.
pub async fn handle(st: &State, h: &HeaderMap, method: &Method, pathname: &str, q: &[(String, String)], body: Incoming) -> Result<Answer, Reset> {
    let cfg = &st.cfg;
    let oidc = cfg.oidc.as_ref();
    if cfg.admin_token.is_none() && oidc.is_none() {
        return Ok(Err(err(404, "not_found", "Nothing configured to guard the inbox")));
    }
    let trimmed = pathname.trim_end_matches('/');
    let path = if trimmed.is_empty() { "/admin" } else { trimmed };

    if path == "/admin/logout" {
        let away = match oidc {
            Some(o) => st.oidc.end_session(o).await,
            None => None,
        };
        let to = away.unwrap_or_else(|| if oidc.is_some() { "/admin/login" } else { "/admin" }.into());
        return Ok(Ok(Out::Redirect(303, to, sign_out_cookies(oidc.is_some_and(|o| o.secure())))));
    }

    if let Some(o) = oidc {
        if path == "/admin/login" {
            return Ok(send_to_realm(st, o).await);
        }
        if path == "/admin/callback" {
            return Ok(return_from_realm(st, o, h, q).await);
        }
    }

    if let (Some(given), Some(token), None) = (query(q, "token").filter(|t| !t.is_empty()), cfg.admin_token.as_deref(), oidc) {
        if !token_matches(given, token) {
            return Ok(Err(err(401, "unauthorised", "Wrong token")));
        }
        let cookie = format!("{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=2592000", encode_uri_component(given));
        return Ok(Ok(Out::Redirect(302, path.into(), vec![cookie])));
    }

    let actor = match authorise(st, h) {
        Ok(Some(actor)) => actor,
        Ok(None) => {
            if oidc.is_some() && *method == Method::GET && !path.starts_with("/admin/api") && !path.starts_with("/admin/assets") {
                return Ok(Ok(Out::Redirect(302, "/admin/login".into(), vec![])));
            }
            return Ok(Err(err(401, "unauthorised", "Sign in, or send the admin token")));
        }
        Err(e) => return Ok(Err(e)),
    };
    if *method == Method::POST {
        return post(st, h, path, actor.by(), body).await;
    }
    if *method != Method::GET {
        return Ok(Err(err(405, "method_not_allowed", "GET or POST")));
    }
    Ok(get(st, path, pathname, q, &actor))
}

/// `sendToKeycloak`: Lax rather than Strict, because the cookie has to survive the trip back.
async fn send_to_realm(st: &State, o: &oidc::OidcConfig) -> Answer {
    let start = st.oidc.start_login(o).await?;
    let cookie = format!("{LOGIN_COOKIE}={}; HttpOnly; SameSite=Lax; Path=/admin; Max-Age=600", encode_uri_component(&format!("{}.{}", start.state, start.verifier)));
    Ok(Out::Redirect(302, start.url, vec![cookie]))
}

/// `returnFromKeycloak`.
async fn return_from_realm(st: &State, o: &oidc::OidcConfig, h: &HeaderMap, q: &[(String, String)]) -> Answer {
    let bad = || err(400, "bad_login", "That sign-in did not come from here");
    let (code, state, pending) = (query(q, "code").filter(|v| !v.is_empty()), query(q, "state").filter(|v| !v.is_empty()), cookie(h, LOGIN_COOKIE)?.filter(|v| !v.is_empty()));
    let (Some(code), Some(state), Some(pending)) = (code, state, pending) else { return Err(bad()) };
    let mut parts = pending.split('.');
    let expected = parts.next().filter(|s| !s.is_empty());
    if expected != Some(state) {
        return Err(bad());
    }
    // A cookie without a dot sends the verifier as "undefined", as TS does (GRYT-2420).
    let person = st.oidc.complete_login(o, code, parts.next().unwrap_or("undefined")).await?;
    let entry = admit(st, o, &person)?;
    let Some(entry) = entry else {
        return Ok(Out::Html(403, denied_page(&person.name), vec![clear_login()]));
    };
    db::touch_admin(&lock(st), &entry, &person.subject, &person.name, &time::iso_now(), person.email.as_deref()).map_err(internal)?;
    let secure = if o.secure() { " Secure;" } else { "" };
    let session = format!("{SESSION_COOKIE}={}; HttpOnly;{secure} SameSite=Lax; Path=/admin; Max-Age={}", encode_uri_component(&oidc::sign_session(o, &person, time::now_ms())), o.session_max_age_sec);
    Ok(Out::Redirect(303, "/admin".into(), vec![clear_login(), session]))
}

/// `admit`: the list decides, with one exception while it is empty.
fn admit(st: &State, o: &oidc::OidcConfig, person: &oidc::Person) -> Result<Option<String>, HttpError> {
    let db = lock(st);
    if let Some(id) = db::find_admin(&db, &person.subject, &person.name, person.email.as_deref()).map_err(internal)? {
        return Ok(Some(id));
    }
    let Some(wanted) = &o.bootstrap else { return Ok(None) };
    if db::count_admins(&db).map_err(internal)? > 0 {
        return Ok(None);
    }
    let lower = |s: &str| json::utf8(&json::lower(&json::u(s)));
    let wanted = lower(wanted);
    if ![person.subject.as_str(), person.name.as_str(), person.email.as_deref().unwrap_or("")].iter().any(|c| lower(c) == wanted) {
        return Ok(None);
    }
    db::add_admin(&db, &new_id("adm"), &person.subject, Some("first in, from REPORTS_BOOTSTRAP_ADMIN"), &time::iso_now(), None).map_err(internal)?;
    db::find_admin(&db, &person.subject, &person.name, person.email.as_deref()).map_err(internal)
}

fn plain_base(path: &str) -> &'static str {
    if path.starts_with("/admin/plain") { "/admin/plain" } else { "/admin" }
}

/// `sendHtml`.
fn page(html: String) -> Out {
    page_csp(html, "default-src 'none'; style-src 'unsafe-inline'")
}

fn page_csp(html: String, csp: &str) -> Out {
    let csp = csp.to_string();
    Out::Raw(200, vec![("content-type", "text/html; charset=utf-8".into()), ("content-security-policy", csp), ("referrer-policy", "no-referrer".into()), ("x-content-type-options", "nosniff".into())], html.into_bytes())
}

fn get(st: &State, path: &str, pathname: &str, q: &[(String, String)], actor: &Actor) -> Answer {
    if let Some(dash) = &st.dashboard {
        if path.starts_with("/admin/assets/") {
            let Some((headers, body)) = dash.asset(pathname)? else { return Err(err(404, "not_found", "No such asset")) };
            return Ok(Out::Raw(200, headers, body));
        }
        if !path.starts_with("/admin/plain") && !path.starts_with("/admin/api") && (path == "/admin" || path == "/admin/people" || route(path, &[""], "/reports/", &[""]).is_some()) {
            if let Some((_, id, _)) = route(path, &[""], "/reports/", &[""]) {
                let db = lock(st);
                if matches!(db::get_report(&db, id), Ok(Some(_))) {
                    db::mark_read(&db, id, &time::iso_now()).map_err(internal)?;
                }
            }
            let (headers, body) = dash.shell()?;
            return Ok(Out::Raw(200, headers, body));
        }
    }
    let db = lock(st);
    match path {
        "/admin/api/stats" => {
            let mut o = Obj::default();
            for (k, v) in db::stats(&db).map_err(internal)? {
                o.set(json::u(k), v);
            }
            let up = ((time::now_ms() - st.cfg.started_at) as f64 / 1000.0).round();
            Ok(Out::Json(200, spread(o, &[("service", json::s("gryt-reports")), ("version", json::s(&st.cfg.version)), ("uptimeSec", Value::Num(up))])))
        }
        // What this week's digest would say, rendered rather than described.
        "/admin/digest/mark.png" => Ok(Out::Raw(200, vec![("content-type", "image/png".into()), ("cache-control", "no-store".into())], crate::mail::MARK.to_vec())),
        "/admin/digest/preview" => {
            let now = time::now_ms();
            let week = if q.iter().any(|(k, v)| k == "live" && v == "1") { crate::digest::week_for(&db, now).map_err(internal)? } else { crate::digest::sample_week(now) };
            let html = crate::digest_mail::render(&week, st.cfg.public_url.as_deref()).html;
            // `cid:` resolves inside a mail client and nowhere else, so the mark goes in as a data URI.
            let inline = format!("data:image/png;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, crate::mail::MARK));
            let html = html.replacen(&format!("cid:{}", crate::digest_mail::MARK_CID), &inline, 1);
            Ok(page_csp(html, "default-src 'none'; img-src data:; style-src 'unsafe-inline' https://fonts.googleapis.com; font-src https://fonts.gstatic.com"))
        }
        "/admin/api/bans" => {
            let now = time::now_ms();
            let bans = db::list_bans(&db).map_err(internal)?;
            let mut out = Vec::new();
            for ban in bans {
                let id = match ban.get("id") {
                    Some(Value::Str(s)) => json::utf8(s),
                    _ => String::new(),
                };
                let n = db::count_rate_events(&db, &format!("blocked:{id}"), now - 86_400_000).map_err(internal)?;
                out.push(spread(ban, &[("blocked", Value::Num(n as f64))]));
            }
            Ok(Out::Json(200, obj(&[("bans", Value::Arr(out))])))
        }
        "/admin/api/people" => Ok(Out::Json(200, obj(&[("people", rows(db::list_admins(&db).map_err(internal)?))]))),
        "/admin/api/reports" => {
            let f = filter_from(q);
            let total = db::count_reports(&db, &f).map_err(internal)?;
            let list = db::list_reports(&db, &f, PAGE_SIZE, offset_from(q)).map_err(internal)?;
            Ok(Out::Json(200, obj(&[("total", Value::Num(total as f64)), ("reports", rows(list))])))
        }
        "/admin/people" | "/admin/plain/people" => Ok(page(pages::people(&db::list_admins(&db).map_err(internal)?, actor, st.cfg.oidc.is_some()))),
        "/admin" | "/admin/plain" => {
            let f = filter_from(q);
            let offset = offset_from(q);
            let rows = db::list_reports(&db, &f, PAGE_SIZE, offset).map_err(internal)?;
            let total = db::count_reports(&db, &f).map_err(internal)?;
            let stats = db::stats(&db).map_err(internal)?;
            Ok(page(pages::list(&rows, total, pathname, q, offset, actor, plain_base(path), &stats)?))
        }
        _ => {
            if let Some((variant, id, _)) = route(path, &["", "/plain"], "/reports/", &[""]) {
                let Some(report) = db::get_report(&db, id).map_err(internal)? else { return Err(err(404, "not_found", "No such report")) };
                db::mark_read(&db, id, &time::iso_now()).map_err(internal)?;
                return Ok(page(pages::detail(&report, actor, plain_base(&format!("/admin{variant}")))?));
            }
            let Some((_, id, _)) = route(path, &["/api"], "/reports/", &[""]) else { return Err(err(404, "not_found", "No such page")) };
            let Some(report) = db::get_report(&db, id).map_err(internal)? else { return Err(err(404, "not_found", "No such report")) };
            let payload = match report.get("payload") {
                Some(Value::Str(s)) => json::parse(s).ok_or_else(HttpError::internal)?,
                _ => return Err(HttpError::internal()),
            };
            Ok(Out::Json(200, spread(report, &[("payload", payload)])))
        }
    }
}

async fn post(st: &State, h: &HeaderMap, path: &str, by: &str, body: Incoming) -> Result<Answer, Reset> {
    let at = time::iso_now();
    let all: [&'static str; 3] = ["", "/api", "/plain"];
    let api = path.starts_with("/admin/api/");

    if let Some((_, id, verb)) = route(path, &all, "/reports/", &["read", "retriage"]) {
        let db = lock(st);
        if !matches!(db::get_report(&db, id), Ok(Some(_))) {
            return Ok(Err(err(404, "not_found", "No such report")));
        }
        let done = if verb == "read" { db::mark_read(&db, id, &at) } else { db::reset_triage(&db, id) };
        if done.is_err() {
            return Ok(Err(HttpError::internal()));
        }
        let (k, v) = (verb, Value::Bool(true));
        return Ok(Ok(if api { Out::Json(200, obj(&[("id", json::s(id)), (k, v)])) } else { Out::Redirect(303, format!("/admin/reports/{id}"), vec![]) }));
    }

    // Send this week's digest now, to everybody who would get it on the day.
    if path == "/admin/api/digest/send" {
        return Ok(match crate::digest::send_now(st, time::now_ms()).await {
            Ok((sent, skipped)) => Ok(Out::Json(200, obj(&[("sent", Value::Num(sent as f64)), ("skipped", Value::Num(skipped as f64))]))),
            Err(_) => Err(HttpError::internal()),
        });
    }

    if let Some((_, id, _)) = route(path, &["/api"], "/reports/", &["task/draft"]) {
        let report = match db::get_report(&lock(st), id) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(Err(err(404, "not_found", "No such report"))),
            Err(_) => return Ok(Err(HttpError::internal())),
        };
        return Ok(crate::task::draft(st, &report).await.map(|v| Out::Json(200, v)));
    }

    // The body is whatever the person edited it into, not the draft.
    if let Some((_, id, _)) = route(path, &["/api"], "/reports/", &["task"]) {
        let report = match db::get_report(&lock(st), id) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(Err(err(404, "not_found", "No such report"))),
            Err(_) => return Ok(Err(HttpError::internal())),
        };
        if matches!(report.get("task_id"), Some(Value::Num(n)) if *n != 0.0) {
            return Ok(Err(err(409, "already_filed", "This report is already a task")));
        }
        let raw = read_body(body, 32 * 1024).await?;
        let text = String::from_utf8_lossy(&raw);
        let parsed = if text.is_empty() { Some(Value::Obj(Obj::default())) } else { json::parse(&json::u(&text)) };
        let field = |k: &str| match &parsed {
            Some(Value::Obj(o)) => Some(json::trim(&crate::task::js_string(o.get(k))).to_vec()),
            Some(Value::Null) | None => None,
            Some(_) => Some(Vec::new()),
        };
        let (Some(title), Some(description)) = (field("title"), field("description")) else { return Ok(Err(HttpError::internal())) };
        if title.is_empty() || description.is_empty() {
            return Ok(Err(err(400, "empty_task", "A task needs a title and a description")));
        }
        return Ok(async {
            let (task_id, url) = crate::task::create(st, &report, &title, &description).await?;
            let Value::Num(n) = task_id else { return Err(HttpError::internal()) };
            let db = lock(st);
            db::set_task(&db, id, n, &url).map_err(internal)?;
            // Filed is done: leaving it open means reading it again to find it was dealt with.
            db::set_status(&db, id, "resolved", Some(&format!("Filed as {url}")), &at).map_err(internal)?;
            Ok(Out::Json(201, obj(&[("id", task_id), ("url", json::s(&url))])))
        }.await);
    }

    if let Some((variant, id, _)) = route(path, &all, "/reports/", &["delete"]) {
        let raw = read_body(body, 16 * 1024).await?;
        return Ok((|| {
            let fields = Fields::read(h, &raw, false)?;
            if !matches!(fields.get("confirm")?, Some(Value::Str(ref s)) if json::utf8(&s) == id) {
                return Err(err(400, "confirm_required", "Send confirm with the report id to delete it"));
            }
            let reason = fields.note("reason", 500)?.map(|r| json::utf8(&r));
            let Some((deleted_at, task_url)) = db::delete_report(&lock(st), id, by, reason.as_deref(), &at).map_err(internal)? else {
                return Err(err(404, "not_found", "No such report"));
            };
            if variant == "/api" {
                return Ok(Out::Json(200, obj(&[("id", json::s(id)), ("deleted_at", deleted_at), ("task_url", task_url)])));
            }
            Ok(Out::Redirect(303, if variant == "/plain" { "/admin/plain" } else { "/admin" }.into(), vec![]))
        })());
    }

    if let Some((variant, id, _)) = route(path, &all, "/reports/", &["status"]) {
        if !matches!(db::get_report(&lock(st), id), Ok(Some(_))) {
            return Ok(Err(err(404, "not_found", "No such report")));
        }
        let raw = read_body(body, 16 * 1024).await?;
        return Ok((|| {
            let fields = Fields::read(h, &raw, false)?;
            let status = match fields.get("status")? {
                Some(Value::Str(ref s)) if STATUSES.contains(&json::utf8(&s).as_str()) => json::utf8(&s),
                _ => return Err(err(400, "invalid_status", &format!("status must be one of {}", STATUSES.join(", ")))),
            };
            let note = fields.note("note", 500)?;
            db::set_status(&lock(st), id, &status, note.as_ref().map(|n| json::utf8(n)).as_deref(), &at).map_err(internal)?;
            if variant == "/api" {
                return Ok(Out::Json(200, obj(&[("id", json::s(id)), ("status", json::s(&status)), ("note", note.map_or(Value::Null, Value::Str))])));
            }
            Ok(Out::Redirect(303, format!("/admin{variant}/reports/{id}"), vec![]))
        })());
    }

    if path == "/admin/people" || path == "/admin/api/people" {
        let raw = read_body(body, 16 * 1024).await?;
        return Ok((|| {
            let fields = Fields::read(h, &raw, false)?;
            let identifier = match fields.get("identifier")? {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Str(ref s)) => json::trim(&s).iter().copied().take(200).collect(),
                Some(_) => return Err(HttpError::internal()),
            };
            if identifier.is_empty() {
                return Err(err(400, "invalid_person", "identifier is required: a Keycloak user id, username or email"));
            }
            let note = match fields.get("note")? {
                None | Some(Value::Null) => None,
                Some(Value::Str(ref s)) => Some(json::trim(&s).iter().copied().take(200).collect::<Vec<u16>>()).filter(|n| !n.is_empty()),
                Some(_) => return Err(HttpError::internal()),
            };
            let identifier = json::utf8(&identifier);
            db::add_admin(&lock(st), &new_id("adm"), &identifier, note.as_deref().map(json::utf8).as_deref(), &at, Some(by)).map_err(internal)?;
            Ok(if api { Out::Json(201, obj(&[("identifier", json::s(&identifier))])) } else { Out::Redirect(303, "/admin/people".into(), vec![]) })
        })());
    }

    if let Some(rest) = path.strip_prefix("/admin/api/people/").or_else(|| path.strip_prefix("/admin/people/")) {
        if let Some((id, "remove" | "delete")) = rest.split_once('/') {
            if word(id) {
                let db = lock(st);
                match db::count_admins(&db) {
                    Ok(n) if n <= 1 => return Ok(Err(err(409, "last_admin", "That is the only person with access. Add somebody else first."))),
                    Ok(_) => {}
                    Err(_) => return Ok(Err(HttpError::internal())),
                }
                if db::remove_admin(&db, id).is_err() {
                    return Ok(Err(HttpError::internal()));
                }
                return Ok(Ok(if api { Out::Json(200, obj(&[("ok", Value::Bool(true))])) } else { Out::Redirect(303, "/admin/people".into(), vec![]) }));
            }
        }
    }

    if path == "/admin/api/bans" {
        let raw = read_body(body, 16 * 1024).await?;
        return Ok((|| {
            let b = Fields::read(h, &raw, true)?;
            let (kind, value) = (b.get("kind")?, b.get("value")?);
            let kind_ok = matches!(&kind, Some(Value::Str(s)) if BAN_KINDS.contains(&json::utf8(s).as_str()));
            if !kind_ok || !truthy(value.as_ref()) {
                return Err(err(400, "invalid_ban", &format!("kind must be one of {}", BAN_KINDS.join(", "))));
            }
            let (kind, value) = (kind.unwrap_or(Value::Null), value.unwrap_or(Value::Null));
            let nullish = |v: Option<Value>| v.filter(|v| *v != Value::Null).unwrap_or(Value::Null);
            let (reason, expires) = (nullish(b.get("reason")?), nullish(b.get("expiresAt")?));
            let id = new_id("ban");
            let args = [Sql::Text(id.clone()), bind(&kind)?, bind(&value)?, bind(&reason)?, Sql::Text(at.clone()), bind(&expires)?];
            db::add_ban(&lock(st), &args).map_err(internal)?;
            let ban = obj(&[("id", json::s(&id)), ("kind", kind), ("value", value), ("reason", reason), ("created_at", json::s(&at)), ("expires_at", expires)]);
            Ok(Out::Json(201, ban))
        })());
    }

    if let Some(id) = path.strip_prefix("/admin/api/bans/").and_then(|r| r.strip_suffix("/delete")) {
        if word(id) {
            if db::remove_ban(&lock(st), id).is_err() {
                return Ok(Err(HttpError::internal()));
            }
            return Ok(Ok(Out::Json(200, obj(&[("ok", Value::Bool(true))]))));
        }
    }

    Ok(Err(err(404, "not_found", "No such action")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_like_decode_uri_component() {
        assert_eq!(decode_uri_component("a%20b%2Dc").as_deref(), Some("a b-c"));
        assert_eq!(decode_uri_component("%E2%82%AC").as_deref(), Some("\u{20ac}"));
        for bad in ["%", "%4", "%zz", "%FF", "%E2%82", "%C0%80", "%ED%A0%80"] {
            assert_eq!(decode_uri_component(bad), None, "{bad}");
        }
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode_uri_component("a b-c!~*'()é"), "a%20b-c!~*'()%C3%A9");
    }

    #[test]
    fn routes_need_a_word_id() {
        let all = ["", "/api", "/plain"];
        assert_eq!(route("/admin/api/reports/rep_a-1/read", &all, "/reports/", &["read"]), Some(("/api", "rep_a-1", "read")));
        assert_eq!(route("/admin/reports/x/read", &all, "/reports/", &["read"]).map(|r| r.0), Some(""));
        for bad in ["/admin/api/reports/a.b/read", "/admin/api/reports//read", "/admin/api/reports/x/read/y", "/admin/api/reports/x/nope"] {
            assert_eq!(route(bad, &all, "/reports/", &["read"]), None, "{bad}");
        }
    }
}
