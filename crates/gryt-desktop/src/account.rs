use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::account_cert::{self, Certificate};
use gryt_core::identity::Identity;
use gryt_core::oidc::{self, Tokens};
use serde_json::Value;

use crate::Shared;

#[derive(Clone)]
pub struct Stored {
    pub tokens: Tokens,
    key: String,
    pub certificate: Certificate,
}

impl Stored {
    fn to_json(&self) -> Value {
        serde_json::json!({ "tokens": serde_json::to_value(&self.tokens).ok(), "key": self.key, "certificate": serde_json::to_value(&self.certificate).ok() })
    }

    fn from_json(v: &Value) -> Option<Stored> {
        Some(Stored {
            tokens: serde_json::from_value(v["tokens"].clone()).ok()?,
            key: v["key"].as_str()?.to_string(),
            certificate: serde_json::from_value(v["certificate"].clone()).ok()?,
        })
    }
}

static ACCOUNT: Mutex<Option<Option<Stored>>> = Mutex::new(None);
static UNREADABLE: Mutex<Option<String>> = Mutex::new(None);
const WAIT: Duration = Duration::from_secs(10 * 60);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok())).collect()
}

fn now_secs() -> i64 {
    crate::now_ms() / 1000
}

#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;
const ITEM: &str = "account";
const PENDING_ITEM: &str = "account-pending";

#[cfg(test)]
fn dev_path(item: &str) -> Option<std::path::PathBuf> {
    Some(std::env::temp_dir().join(format!("gryt-account-{}", std::process::id())).join(format!("seed.{item}")))
}

#[cfg(not(test))]
fn dev_path(item: &str) -> Option<std::path::PathBuf> {
    crate::seed_store::dev_seed_file().map(|p| std::path::PathBuf::from(format!("{}.{item}", p.to_string_lossy())))
}

#[cfg(not(target_os = "macos"))]
fn file_path(item: &str) -> Option<std::path::PathBuf> {
    crate::local_store::config_base().map(|b| b.join("gryt-rs").join(item))
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.write_all(bytes)
}

fn read_raw(item: &str) -> Result<Option<Vec<u8>>, String> {
    if let Some(p) = dev_path(item) {
        return Ok(std::fs::read(p).ok());
    }
    #[cfg(target_os = "macos")]
    return match security_framework::passwords::get_generic_password(&crate::accounts::service(), item) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(e.to_string()),
    };
    #[cfg(target_os = "linux")]
    return crate::secret_service::load(item, &file_path(item).ok_or("no folder for it")?);
    #[cfg(windows)]
    return crate::dpapi::load(&file_path(item).ok_or("no folder for it")?);
}

fn write_raw(item: &str, bytes: Option<&[u8]>) -> Result<(), String> {
    let fail = |e: String| trf!("Couldn't save your sign-in: {why}", why = e);
    if let Some(p) = dev_path(item) {
        return match bytes {
            Some(b) => write_private(&p, b).map_err(|e| fail(e.to_string())),
            None => std::fs::remove_file(p).or(Ok(())),
        };
    }
    #[cfg(target_os = "macos")]
    return match bytes {
        Some(b) => security_framework::passwords::set_generic_password(&crate::accounts::service(), item, b).map_err(|e| fail(e.to_string())),
        None => security_framework::passwords::delete_generic_password(&crate::accounts::service(), item).or(Ok(())),
    };
    #[cfg(target_os = "linux")]
    return crate::secret_service::save(item, &file_path(item).ok_or_else(|| fail("no folder for it".into()))?, bytes, true).map_err(fail);
    #[cfg(windows)]
    return crate::dpapi::save(&file_path(item).ok_or_else(|| fail("no folder for it".into()))?, bytes, true).map_err(fail);
}

pub fn stored() -> Option<Stored> {
    read_stored().ok()?
}

// Skips the cache, which belongs to the account in use, so it can look at another one.
pub fn saved_here() -> bool {
    read_raw(ITEM).ok().flatten().is_some()
}

// A read error is kept until the next sign-in saves: stored() is polled every second, and each retry can pop a keychain prompt.
fn read_stored() -> Result<Option<Stored>, String> {
    if let Some(s) = ACCOUNT.lock().unwrap().clone() {
        return Ok(s);
    }
    if let Some(e) = UNREADABLE.lock().unwrap().clone() {
        return Err(e);
    }
    let raw = read_raw(ITEM).inspect_err(|e| {
        eprintln!("account  {e}");
        *UNREADABLE.lock().unwrap() = Some(e.clone());
    })?;
    let s = raw.and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| Stored::from_json(&v));
    Ok(ACCOUNT.lock().unwrap().get_or_insert(s).clone())
}

fn save(s: Option<Stored>) -> Result<(), String> {
    write_raw(ITEM, s.as_ref().map(|s| s.to_json().to_string().into_bytes()).as_deref())?;
    if s.is_some() && pending().is_some() {
        set_pending(None);
    }
    *ACCOUNT.lock().unwrap() = Some(s);
    Ok(())
}

// Err when the keychain can't be read, so a join fails instead of going in as a guest (GRYT-10).
pub fn for_session() -> Result<Option<(Identity, String, String)>, String> {
    let Some(s) = read_stored()? else { return Ok(None) };
    let key = unhex(&s.key).and_then(|k| Identity::from_secret(&k, gryt_core::identity::SELF_ISSUER).ok());
    Ok(key.map(|key| (key, s.certificate.token.clone(), s.certificate.sub.clone())))
}

pub struct Profile {
    pub sub: String,
    pub email: Option<String>,
    pub created_at: Option<i64>,
}

pub fn profile() -> Option<Profile> {
    let s = stored()?;
    let id = oidc::claims(&s.tokens.id_token);
    let access = oidc::claims(&s.tokens.access_token);
    let email = id.as_ref().and_then(|c| c["email"].as_str().map(str::to_string));
    let created_at = [id, access].into_iter().flatten().find_map(|c| c["created_at"].as_i64());
    Some(Profile { sub: s.certificate.sub, email, created_at })
}

pub const CUSTOM_AUTH_KEY: &str = "gryt_custom_auth";
pub const CUSTOM_IDENTITY_KEY: &str = "gryt_custom_identity";

pub fn issuer() -> String {
    crate::local_store::get_item(CUSTOM_AUTH_KEY).filter(|s| !s.is_empty()).unwrap_or_else(|| oidc::DEFAULT_ISSUER.to_string())
}

pub fn identity_service() -> String {
    crate::local_store::get_item(CUSTOM_IDENTITY_KEY).filter(|s| !s.is_empty()).unwrap_or_else(|| oidc::IDENTITY_SERVICE.to_string())
}

#[track_caller]
fn toast(shared: &Arc<Mutex<Shared>>, text: String) {
    let mut st = shared.lock().expect("ui state");
    crate::toasts::push(&mut st, crate::toasts::line("account", text, crate::toasts::Tone::Bad, crate::now_ms()));
    drop(st);
    crate::wake();
}

pub(crate) fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime").block_on(f)
}

fn reason(answer: &Value) -> String {
    let said = ["error_description", "message", "error"].iter().find_map(|k| answer[*k].as_str().filter(|s| !s.trim().is_empty()));
    said.map(|s| format!(" {}", s.chars().take(200).collect::<String>())).unwrap_or_default()
}

fn post_form(url: &str, body: &str) -> Result<(u16, Value), String> {
    let body = gryt_core::http::Body { content_type: "application/x-www-form-urlencoded", bytes: body.as_bytes() };
    let r = block_on(gryt_core::http::send("POST", url, 256 * 1024, None, Some(&body))).map_err(|e| e.0)?;
    Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null)))
}

type Pending = (Tokens, Option<i64>);
static PENDING: Mutex<Option<Option<Pending>>> = Mutex::new(None);
const APPROVAL: Msg = msg("This sign-in needs approving from one of your devices.");

pub fn pending() -> Option<Pending> {
    let read = || {
        let v: Value = serde_json::from_slice(&read_raw(PENDING_ITEM).ok()??).ok()?;
        Some((serde_json::from_value(v["tokens"].clone()).ok()?, v["resetAt"].as_i64()))
    };
    PENDING.lock().unwrap().get_or_insert_with(read).clone()
}

fn set_pending(p: Option<Pending>) {
    let bytes = p.as_ref().map(|(tokens, at)| serde_json::json!({ "tokens": tokens, "resetAt": at }).to_string().into_bytes());
    let _ = write_raw(PENDING_ITEM, bytes.as_deref());
    *PENDING.lock().unwrap() = Some(p);
}

pub fn fresh_pending() -> Result<Tokens, String> {
    let (tokens, at) = pending().ok_or(tr(EXPIRED))?;
    if !oidc::needs_refresh(&tokens, crate::now_ms()) {
        return Ok(tokens);
    }
    match block_on(refresh(&tokens, &oidc::token_url(&issuer()))) {
        Ok(fresh) => {
            set_pending(Some((fresh.clone(), at)));
            Ok(fresh)
        }
        Err(oidc::RefreshFailure::Rejected) => {
            set_pending(None);
            Err(tr(EXPIRED).into())
        }
        Err(oidc::RefreshFailure::Unavailable) => Err(tr(gryt_core::pairing::TRY_AGAIN).into()),
    }
}

pub fn finish_pending(seed: &[u8; 32]) -> Result<(), String> {
    if pending().is_none() {
        return Ok(());
    }
    let tokens = fresh_pending()?;
    let (key, certificate) = certify(&tokens, seed)?;
    save(Some(Stored { tokens, key, certificate }))?;
    crate::mls_desktop::note_account_sign_in();
    Ok(())
}

fn certify(tokens: &Tokens, seed: &[u8; 32]) -> Result<(String, Certificate), String> {
    let proof_key = gryt_core::seed::local_identity(seed, account_cert::PROOF_SCOPE)?;
    let sub = oidc::claims(&tokens.access_token).and_then(|c| c["sub"].as_str().map(str::to_string)).ok_or(tr("The sign-in gave no account id."))?;
    let key = Identity::generate();
    let proof = account_cert::proof(&proof_key, &sub, key.public_jwk(), now_secs());
    let body = account_cert::request_body(key.public_jwk(), &proof, &crate::account_key::sealed_name(seed), &crate::pairing_run::this_device().name).to_string();
    let url = account_cert::certificate_url(&identity_service());
    let r = block_on(gryt_core::http::send("POST", &url, 64 * 1024, Some(&tokens.access_token), Some(&gryt_core::http::Body::json(body.as_bytes())))).map_err(|e| e.0)?;
    let answer: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if r.status == 403 && answer["error"] == "approval_required" {
        set_pending(Some((tokens.clone(), answer["resetAt"].as_i64())));
        crate::approve_ask::set_ticket(answer["ticket"].as_str().map(str::to_string));
        return Err(tr(APPROVAL).into());
    }
    if !(200..300).contains(&r.status) {
        return Err(trf!("The identity service said no ({status}).", status = r.status) + &reason(&answer));
    }
    let certificate = Certificate::from_response(&answer)?;
    if certificate.sub != sub {
        return Err(tr("The certificate named another account.").into());
    }
    Ok((hex(&key.secret_bytes()), certificate))
}

fn wait_for_callback(listener: TcpListener, flow: u64) -> Result<String, String> {
    let until = Instant::now() + WAIT;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    while Instant::now() < until {
        if FLOW.load(std::sync::atomic::Ordering::Relaxed) != flow {
            return Err(String::new());
        }
        let (mut stream, _) = match listener.accept() {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = vec![0u8; 16 * 1024];
        let n = stream.read(&mut buf).unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        let target = request.split_whitespace().nth(1).unwrap_or_default().to_string();
        let Some(query) = target.strip_prefix(oidc::CALLBACK_PATH).and_then(|q| q.strip_prefix('?')) else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let reply = if issuer() == oidc::DEFAULT_ISSUER {
            "HTTP/1.1 302 Found\r\nLocation: https://gryt.chat/auth/callback?signed_in=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        } else {
            let page = format!("<!doctype html><meta charset=utf-8><title>Gryt</title><body style=\"font-family:system-ui;background:#0f1117;color:#e0e0e6;display:grid;place-items:center;height:100vh;margin:0\"><p>{}</p>", tr("You can close this tab and go back to Gryt."));
            format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len())
        };
        let _ = stream.write_all(reply.as_bytes());
        return Ok(query.to_string());
    }
    Err(tr("The sign-in took too long. Try again.").into())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Flow {
    SignIn { another_account: bool },
    // Into an account of its own next to this one.
    Add { register: bool },
    Action(&'static str),
}

// Each start replaces the one before, so a tab closed halfway never blocks the next try.
static FLOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WAITING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn busy() -> bool {
    WAITING.load(std::sync::atomic::Ordering::Relaxed) != 0
}

pub fn sign_in(shared: Arc<Mutex<Shared>>, another_account: bool, cx: &mut gpui::App) {
    if another_account && !busy() {
        if let Some(s) = stored() {
            std::thread::spawn(move || log_out(&s.tokens.refresh_token));
        }
        if let Err(e) = forget() {
            return toast(&shared, e);
        }
    }
    start(shared, Flow::SignIn { another_account }, cx);
}

fn exchange(query: &str, state: &str, redirect: &str, verifier: &str, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let code = oidc::callback_code(query, state)?;
    let (status, body) = post_form(&oidc::token_url(&issuer()), &oidc::code_body(&code, redirect, verifier))?;
    if !(200..300).contains(&status) {
        return Err(trf!("Signing in failed ({status}).", status) + &reason(&body));
    }
    oidc::tokens_from(&body, crate::now_ms(), old_refresh)
}

pub fn start(shared: Arc<Mutex<Shared>>, flow: Flow, cx: &mut gpui::App) {
    let id = FLOW.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    WAITING.store(id, std::sync::atomic::Ordering::Relaxed);
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(e) => {
            let _ = WAITING.compare_exchange(id, 0, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
            return toast(&shared, trf!("Couldn't start signing in: {why}", why = e));
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or_default();
    let redirect = format!("http://127.0.0.1:{port}{}", oidc::CALLBACK_PATH);
    let pkce = oidc::Pkce::new();
    let (another_account, action) = match flow {
        Flow::SignIn { another_account } => (another_account, None),
        Flow::Add { register } => (!register, None),
        Flow::Action(a) => (false, Some(a)),
    };
    cx.open_url(&oidc::authorize_url(&issuer(), &redirect, &pkce, flow == Flow::Add { register: true }, another_account, action));
    std::thread::spawn(move || {
        let done = (|| -> Result<bool, String> {
            let query = wait_for_callback(listener, id)?;
            match (action, oidc::action_callback(&query, &pkce.state)?.as_deref()) {
                (Some(_), Some("cancelled")) => Ok(false),
                (Some("delete_account"), Some("success")) => {
                    crate::guest_claim::clear_decisions();
                    save(None).map(|()| true)
                }
                (Some("delete_account"), _) => Err(tr("The account wasn't deleted.").into()),
                (Some(a), _) => {
                    let old = stored().ok_or(tr("You're not signed in any more."))?;
                    let tokens = exchange(&query, &pkce.state, &redirect, &pkce.verifier, Some(&old.tokens.refresh_token))?;
                    save(Some(Stored { tokens, ..old }))?;
                    if a == gryt_core::passkeys::ADD_ACTION {
                        crate::passkeys::added(&shared);
                    }
                    Ok(false)
                }
                (None, _) if matches!(flow, Flow::Add { .. }) => add_account(exchange(&query, &pkce.state, &redirect, &pkce.verifier, None)?),
                (None, _) => {
                    let tokens = exchange(&query, &pkce.state, &redirect, &pkce.verifier, None)?;
                    let (key, certificate) = certify(&tokens, &crate::seed_store::seed()?)?;
                    save(Some(Stored { tokens, key, certificate }))?;
                    crate::mls_desktop::note_account_sign_in();
                    Ok(true)
                }
            }
        })();
        let _ = WAITING.compare_exchange(id, 0, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
        match done {
            Ok(true) => crate::crash::relaunch(),
            Ok(false) => crate::wake(),
            Err(e) if e.is_empty() => {}
            Err(e) => approval_or_toast(&shared, e),
        }
    });
}

// Kept as a sign-in that still needs its certificate: the new account asks for that itself, with its own identity.
fn add_account(tokens: Tokens) -> Result<bool, String> {
    let mail = oidc::claims(&tokens.id_token).and_then(|c| c["email"].as_str().map(str::to_string));
    if let Some(known) = crate::accounts::all().into_iter().find(|e| e.mail.is_some() && e.mail == mail) {
        log_out(&tokens.refresh_token);
        return Err(trf!("{name} is already here.", name = known.name));
    }
    let (id, name) = crate::accounts::make()?;
    let waiting = serde_json::json!({ "tokens": tokens, "resetAt": null }).to_string();
    crate::accounts::with(&id, || write_raw(PENDING_ITEM, Some(waiting.as_bytes())))?;
    crate::accounts::add(crate::accounts::Entry { id: id.clone(), name, mail, signed_out: false })?;
    crate::accounts::switch(&id, None).map(|()| false)
}

pub fn cancel() {
    FLOW.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    WAITING.store(0, std::sync::atomic::Ordering::Relaxed);
}

fn log_out(refresh_token: &str) {
    let _ = post_form(&oidc::logout_url(&issuer()), &oidc::logout_body(refresh_token));
}

fn forget() -> Result<(), String> {
    crate::guest_claim::clear_decisions();
    crate::mls_desktop::forget_own_ids();
    set_pending(None);
    save(None)
}

// Past the caches, for the account `accounts::with` points at.
pub fn sign_out_raw() -> Result<(), String> {
    let raw = read_raw(ITEM)?;
    if let Some(s) = raw.and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| Stored::from_json(&v)) {
        let url = oidc::logout_url(&issuer());
        std::thread::spawn(move || drop(post_form(&url, &oidc::logout_body(&s.tokens.refresh_token))));
    }
    crate::guest_claim::clear_decisions();
    crate::mls_desktop::forget_own_ids();
    write_raw(PENDING_ITEM, None)?;
    write_raw(ITEM, None)
}

pub fn sign_out(shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        if let Some(s) = stored() {
            log_out(&s.tokens.refresh_token);
        }
        match forget() {
            Ok(()) => crate::crash::relaunch(),
            Err(e) => toast(&shared, e),
        }
    });
}

pub fn adopt(tokens: &gryt_core::pairing_new_device::Tokens) -> Result<(), String> {
    let refresh_token = tokens.refresh_token.clone().ok_or(tr("The sign-in gave no refresh token."))?;
    let expires_at_ms = crate::now_ms() + (tokens.expires_in.unwrap_or(300.0) * 1000.0) as i64;
    let tokens = Tokens { access_token: tokens.access_token.clone(), refresh_token, id_token: tokens.id_token.clone(), expires_at_ms };
    let (key, certificate) = certify(&tokens, &crate::seed_store::seed()?)?;
    save(Some(Stored { tokens, key, certificate }))?;
    crate::mls_desktop::note_account_sign_in();
    Ok(())
}

static UI: std::sync::OnceLock<Arc<Mutex<Shared>>> = std::sync::OnceLock::new();
const EXPIRED: Msg = msg("Your session has expired. Sign in again on the Account page.");

async fn refresh(tokens: &Tokens, token_url: &str) -> Result<Tokens, oidc::RefreshFailure> {
    let body = oidc::refresh_body(&tokens.refresh_token);
    let sent = gryt_core::http::Body { content_type: "application/x-www-form-urlencoded", bytes: body.as_bytes() };
    let r = gryt_core::http::send("POST", token_url, 256 * 1024, None, Some(&sent)).await.map_err(|_| oidc::RefreshFailure::Unavailable)?;
    let answer: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if !(200..300).contains(&r.status) {
        return Err(oidc::refresh_failure(r.status, &answer));
    }
    oidc::tokens_from(&answer, crate::now_ms(), Some(&tokens.refresh_token)).map_err(|_| oidc::RefreshFailure::Unavailable)
}

async fn refresh_stored(s: &Stored, token_url: &str) -> Result<Tokens, oidc::RefreshFailure> {
    let fresh = refresh(&s.tokens, token_url).await;
    let current = stored().filter(|c| c.tokens.refresh_token == s.tokens.refresh_token);
    match (&fresh, current) {
        (Ok(tokens), Some(c)) => {
            let _ = save(Some(Stored { tokens: tokens.clone(), ..c }));
        }
        (Err(oidc::RefreshFailure::Rejected), Some(_)) => {
            let _ = save(None);
            if let Some(shared) = UI.get() {
                toast(shared, tr(EXPIRED).into());
            }
        }
        _ => {}
    }
    fresh
}

pub async fn fresh_tokens() -> Option<Tokens> {
    fresh_tokens_from(&oidc::token_url(&issuer())).await
}

async fn fresh_tokens_from(token_url: &str) -> Option<Tokens> {
    let s = stored()?;
    if !oidc::needs_refresh(&s.tokens, crate::now_ms()) {
        return Some(s.tokens);
    }
    refresh_stored(&s, token_url).await.ok()
}

pub async fn fresh_access_token() -> Option<String> {
    fresh_tokens().await.map(|t| t.access_token)
}

// Approving a new device takes a token at most a minute old, so this always asks for a new one.
pub async fn new_access_token() -> Option<String> {
    refresh_stored(&stored()?, &oidc::token_url(&issuer())).await.ok().map(|t| t.access_token)
}

fn keep_fresh() {
    std::thread::spawn(|| {
        let mut failures = 0;
        loop {
            let Some(s) = stored() else { return };
            let wait = if failures > 0 { oidc::retry_secs(failures) } else { oidc::refresh_wait_secs(&s.tokens, crate::now_ms()) };
            std::thread::sleep(Duration::from_secs_f64(wait));
            if stored().map(|now| now.tokens) != Some(s.tokens.clone()) {
                failures = 0;
                continue;
            }
            match block_on(refresh_stored(&s, &oidc::token_url(&issuer()))) {
                Ok(_) => failures = 0,
                Err(oidc::RefreshFailure::Rejected) => return,
                Err(oidc::RefreshFailure::Unavailable) => failures += 1,
            }
        }
    });
}

pub fn resume_pending(shared: Arc<Mutex<Shared>>) {
    if pending().is_none() {
        return;
    }
    std::thread::spawn(move || {
        let certified = fresh_pending().and_then(|tokens| certify(&tokens, &crate::seed_store::seed()?).map(|(key, certificate)| Stored { tokens, key, certificate }));
        match certified.and_then(|s| save(Some(s))) {
            Ok(()) => crate::crash::relaunch(),
            Err(e) if e == tr(EXPIRED) => toast(&shared, e),
            Err(_) => approval_or_toast(&shared, tr(APPROVAL).into()),
        }
    });
}

pub fn renew(shared: Arc<Mutex<Shared>>) {
    let _ = UI.set(shared.clone());
    let Some(s) = stored() else { return resume_pending(shared) };
    keep_fresh();
    crate::account_key::at_launch(shared.clone());
    let Ok(Some((key, _, _))) = for_session() else { return };
    if s.certificate.usable(&s.certificate.sub, key.public_jwk(), now_secs()) {
        return;
    }
    std::thread::spawn(move || {
        let Some(tokens) = block_on(fresh_tokens()) else { return };
        match crate::seed_store::seed().and_then(|seed| certify(&tokens, &seed)) {
            Ok((key, certificate)) => {
                let _ = save(Some(Stored { tokens, key, certificate }));
            }
            Err(e) => approval_or_toast(&shared, e),
        }
    });
}

pub fn recertify(shared: &Arc<Mutex<Shared>>) {
    let Some(tokens) = block_on(fresh_tokens()) else { return };
    match crate::seed_store::seed().and_then(|seed| certify(&tokens, &seed)) {
        Ok((key, certificate)) => {
            let _ = save(Some(Stored { tokens, key, certificate }));
        }
        Err(e) if e == tr(APPROVAL) => {
            let _ = save(None);
            approval_or_toast(shared, e);
        }
        Err(e) => println!("account  couldn't renew the certificate: {e}"),
    }
}

fn approval_or_toast(shared: &Arc<Mutex<Shared>>, e: String) {
    if e != tr(APPROVAL) {
        return toast(shared, e);
    }
    shared.lock().expect("ui state").pairing.sign_in = Some(pending().and_then(|(_, at)| at));
    crate::wake();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request_complete(seen: &[u8]) -> bool {
        let text = String::from_utf8_lossy(seen);
        let Some((head, body)) = text.split_once("\r\n\r\n") else { return false };
        let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()));
        body.len() >= length.unwrap_or(0)
    }

    fn fake_issuer(answers: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/token", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let mut n = 0;
            listener.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while n < answers.len() && Instant::now() < until {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                // Headers and body can arrive in separate reads, which Windows does often.
                let (mut seen, mut buf) = (Vec::new(), [0u8; 8192]);
                while !request_complete(&seen) {
                    let read = stream.read(&mut buf).unwrap();
                    assert!(read > 0, "closed before the body");
                    seen.extend_from_slice(&buf[..read]);
                }
                assert!(String::from_utf8_lossy(&seen).contains("grant_type=refresh_token"));
                let (status, body) = answers[n];
                let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
                n += 1;
            }
            n
        });
        (url, served)
    }

    fn signed_in(expires_at_ms: i64) {
        assert!(dev_path(ITEM).is_some(), "never the Keychain from a test");
        let tokens = Tokens { access_token: "old".into(), refresh_token: "r1".into(), id_token: String::new(), expires_at_ms };
        let certificate = Certificate { token: "c".into(), sub: "u1".into(), exp: 0, x: String::new(), y: String::new() };
        save(Some(Stored { tokens, key: "00".into(), certificate })).unwrap();
    }

    #[test]
    fn an_expired_token_is_refreshed_and_a_rejected_refresh_signs_out() {
        let dir = std::env::temp_dir().join(format!("gryt-account-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let (url, served) = fake_issuer(vec![(200, r#"{"access_token":"new","refresh_token":"r2","expires_in":300}"#), (400, r#"{"error":"invalid_grant"}"#)]);
        signed_in(crate::now_ms() + 120_000);
        assert_eq!(block_on(fresh_tokens_from(&url)).unwrap().access_token, "old", "still good: no refresh");
        signed_in(crate::now_ms() - 1_000);
        assert_eq!(block_on(fresh_tokens_from(&url)).unwrap().access_token, "new");
        let kept = stored().unwrap();
        assert_eq!((kept.tokens.refresh_token.as_str(), kept.certificate.sub.as_str()), ("r2", "u1"));
        assert!(!oidc::needs_refresh(&kept.tokens, crate::now_ms()));
        signed_in(crate::now_ms() - 1_000);
        assert!(block_on(fresh_tokens_from(&url)).is_none());
        assert!(stored().is_none(), "a rejected grant ends the session");
        assert_eq!(served.join().unwrap(), 2);

        let tokens = Tokens { access_token: "a".into(), refresh_token: "r".into(), id_token: String::new(), expires_at_ms: 1 };
        set_pending(Some((tokens.clone(), Some(7))));
        *PENDING.lock().unwrap() = None;
        assert_eq!(pending(), Some((tokens, Some(7))), "a quit doesn't lose it");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dev_path(PENDING_ITEM).unwrap()).unwrap().permissions()) & 0o777, 0o600);
        signed_in(1);
        assert!(pending().is_none() && dev_path(PENDING_ITEM).is_some_and(|p| !p.exists()), "an account replaces it");
    }

    #[test]
    fn hex_round_trips() {
        let b = [0u8, 1, 0xab, 0xff];
        assert_eq!(super::unhex(&super::hex(&b)).unwrap(), b);
        assert!(super::unhex("zz").is_none());
    }
}

fn legacy_copy(body: &[u8]) -> Option<bool> {
    let account: Value = serde_json::from_slice(body).ok()?;
    let attrs = account.get("attributes")?.as_object()?;
    let values = attrs.get("grytMessageVault")?.as_array()?;
    if values.iter().any(|v| !v.is_string()) { return None; }
    Some(values.iter().any(|v| v.as_str().is_some_and(|s| !s.is_empty())))
}

pub fn check_legacy_copy(shared: Arc<Mutex<Shared>>) {
    let Some(profile) = profile() else { return };
    let realm = issuer();
    std::thread::spawn(move || {
        let status = block_on(async {
            let token = fresh_access_token().await?;
            let claims = oidc::claims(&token)?;
            let origin = realm.trim_end_matches('/');
            if !origin.starts_with("https://") || claims["iss"].as_str()? != origin || claims["sub"].as_str()? != profile.sub {
                return None;
            }
            let url = format!("{}/", oidc::account_url(origin));
            let result = gryt_core::http::send_with_headers("GET", &url, 256 * 1024, Some(&token), None, &[("Accept", "application/json")]).await.ok()?;
            if result.status != 200 { return None; }
            legacy_copy(&result.body)
        });
        if issuer() != realm || !stored().is_some_and(|s| s.certificate.sub == profile.sub) { return; }
        let message = match status {
            Some(true) => tr("An older message key backup is on your account. Keep it until you verify that your recovery words restore the same key."),
            Some(false) => tr("The account reports an empty legacy backup."),
            None => tr("Could not confirm backup status. Your account may hide the legacy field."),
        };
        let mut st = shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("legacy-backup", message, crate::toasts::Tone::Plain, crate::now_ms()));
        drop(st);
        crate::wake();
    });
}

#[test]
fn legacy_copy_distinguishes_missing_and_malformed_data_from_an_empty_backup() {
    assert_eq!(legacy_copy(br#"{"attributes":{"grytMessageVault":["synthetic"]}}"#), Some(true));
    assert_eq!(legacy_copy(br#"{"attributes":{"grytMessageVault":[]}}"#), Some(false));
    assert_eq!(legacy_copy(br#"{"attributes":{"grytMessageVault":[42]}}"#), None);
    assert_eq!(legacy_copy(br#"{"attributes":{}}"#), None);
    assert_eq!(legacy_copy(b"truncated"), None);
}
