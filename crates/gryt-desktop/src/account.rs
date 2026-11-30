//! Signing in to a Gryt account, as `electron-auth.ts` and `identity-certificate.ts` do: the browser
//! signs in, a listener on 127.0.0.1 takes the code, and the identity service certifies this device's key.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::account_cert::{self, Certificate};
use gryt_core::identity::Identity;
use gryt_core::oidc::{self, Tokens};
use serde_json::Value;

use crate::Shared;

/// What signing in leaves on this device, kept as one Keychain item.
#[derive(Clone)]
pub struct Stored {
    pub tokens: Tokens,
    /// The account key's private scalar, as hex. Random per device; only its certificate names the account.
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
/// How long the browser gets before the listener gives up.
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
const SERVICE: &str = "gryt-rs";
#[cfg(target_os = "macos")]
const ITEM: &str = "account";

/// Dev runs keep it beside their seed file, as the seed store does, so no Keychain prompt comes up.
fn dev_path() -> Option<std::path::PathBuf> {
    std::env::var_os("GRYT_RS_SEED_FILE").map(|p| std::path::PathBuf::from(format!("{}.account", p.to_string_lossy())))
}

// shortcut: a plain file outside macOS, as the seed is there, until DPAPI lands (GRYT-2232).
#[cfg(not(target_os = "macos"))]
fn file_path() -> Option<std::path::PathBuf> {
    crate::local_store::config_base().map(|b| b.join("gryt-rs").join("account"))
}

fn read_raw() -> Option<Vec<u8>> {
    if let Some(p) = dev_path() {
        return std::fs::read(p).ok();
    }
    #[cfg(target_os = "macos")]
    return security_framework::passwords::get_generic_password(SERVICE, ITEM).ok();
    #[cfg(not(target_os = "macos"))]
    return std::fs::read(file_path()?).ok();
}

fn write_raw(bytes: Option<&[u8]>) -> Result<(), String> {
    let fail = |e: String| format!("Couldn't save your sign-in: {e}");
    if let Some(p) = dev_path() {
        return match bytes {
            Some(b) => std::fs::write(p, b).map_err(|e| fail(e.to_string())),
            None => std::fs::remove_file(p).or(Ok(())),
        };
    }
    #[cfg(target_os = "macos")]
    return match bytes {
        Some(b) => security_framework::passwords::set_generic_password(SERVICE, ITEM, b).map_err(|e| fail(e.to_string())),
        None => security_framework::passwords::delete_generic_password(SERVICE, ITEM).or(Ok(())),
    };
    #[cfg(not(target_os = "macos"))]
    {
        let path = file_path().ok_or_else(|| fail("no folder for it".into()))?;
        match bytes {
            Some(b) => {
                std::fs::create_dir_all(path.parent().expect("has a parent")).map_err(|e| fail(e.to_string()))?;
                std::fs::write(path, b).map_err(|e| fail(e.to_string()))
            }
            None => std::fs::remove_file(path).or(Ok(())),
        }
    }
}

/// The stored sign-in, read once.
pub fn stored() -> Option<Stored> {
    let mut slot = ACCOUNT.lock().unwrap();
    slot.get_or_insert_with(|| read_raw().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| Stored::from_json(&v))).clone()
}

fn save(s: Option<Stored>) -> Result<(), String> {
    write_raw(s.as_ref().map(|s| s.to_json().to_string().into_bytes()).as_deref())?;
    *ACCOUNT.lock().unwrap() = Some(s);
    Ok(())
}

/// The account key, its certificate and the account id, for a session to answer challenges with.
pub fn for_session() -> Option<(Identity, String, String)> {
    let s = stored()?;
    let key = Identity::from_secret(&unhex(&s.key)?, gryt_core::identity::SELF_ISSUER).ok()?;
    Some((key, s.certificate.token.clone(), s.certificate.sub.clone()))
}

/// `getAccountProfile`'s first half: who's signed in, from the id token.
pub struct Profile {
    pub sub: String,
    pub email: Option<String>,
    /// `created_at`, in seconds, which Gryt's realm puts in the token.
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

/// `getCustomAuthIssuer` and `getCustomIdentityUrl`: Advanced's own auth server, or Gryt's.
pub const CUSTOM_AUTH_KEY: &str = "gryt_custom_auth";
pub const CUSTOM_IDENTITY_KEY: &str = "gryt_custom_identity";

pub fn issuer() -> String {
    crate::local_store::get_item(CUSTOM_AUTH_KEY).filter(|s| !s.is_empty()).unwrap_or_else(|| oidc::DEFAULT_ISSUER.to_string())
}

pub fn identity_service() -> String {
    crate::local_store::get_item(CUSTOM_IDENTITY_KEY).filter(|s| !s.is_empty()).unwrap_or_else(|| oidc::IDENTITY_SERVICE.to_string())
}

fn toast(shared: &Arc<Mutex<Shared>>, text: String) {
    let mut st = shared.lock().expect("ui state");
    crate::toasts::push(&mut st, crate::toasts::line("account", text, crate::toasts::Tone::Bad, crate::now_ms()));
    drop(st);
    crate::wake();
}

pub(crate) fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime").block_on(f)
}

fn post_form(url: &str, body: &str) -> Result<(u16, Value), String> {
    let body = gryt_core::http::Body { content_type: "application/x-www-form-urlencoded", bytes: body.as_bytes() };
    let r = block_on(gryt_core::http::send("POST", url, 256 * 1024, None, Some(&body))).map_err(|e| e.0)?;
    Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null)))
}

/// A sign-in the identity service wants approved first, with its reset date if one is under way.
static PENDING: Mutex<Option<(Tokens, Option<i64>)>> = Mutex::new(None);
const APPROVAL: &str = "This sign-in needs approving from one of your devices.";

pub fn pending() -> Option<(Tokens, Option<i64>)> {
    PENDING.lock().unwrap().clone()
}

/// The waiting sign-in, certified under the seed the 24 words just gave. None waiting is fine.
pub fn finish_pending(seed: &[u8; 32]) -> Result<(), String> {
    let Some((tokens, _)) = pending() else { return Ok(()) };
    let (key, certificate) = certify(&tokens, seed)?;
    save(Some(Stored { tokens, key, certificate }))
}

/// The identity service's certificate for a fresh account key, proved with the seed's key.
fn certify(tokens: &Tokens, seed: &[u8; 32]) -> Result<(String, Certificate), String> {
    let proof_key = gryt_core::seed::local_identity(seed, account_cert::PROOF_SCOPE)?;
    let sub = oidc::claims(&tokens.access_token).and_then(|c| c["sub"].as_str().map(str::to_string)).ok_or("The sign-in gave no account id.")?;
    let key = Identity::generate();
    let proof = account_cert::proof(&proof_key, &sub, key.public_jwk(), now_secs());
    let body = account_cert::request_body(key.public_jwk(), &proof, &crate::account_key::sealed_name(seed), "Mac").to_string();
    let url = account_cert::certificate_url(&identity_service());
    let r = block_on(gryt_core::http::send("POST", &url, 64 * 1024, Some(&tokens.access_token), Some(&gryt_core::http::Body::json(body.as_bytes())))).map_err(|e| e.0)?;
    let answer: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if r.status == 403 && answer["error"] == "approval_required" {
        *PENDING.lock().unwrap() = Some((tokens.clone(), answer["resetAt"].as_i64()));
        return Err(APPROVAL.into());
    }
    if !(200..300).contains(&r.status) {
        return Err(format!("The identity service said no ({}).", r.status));
    }
    let certificate = Certificate::from_response(&answer)?;
    if certificate.sub != sub {
        return Err("The certificate named another account.".into());
    }
    Ok((hex(&key.secret_bytes()), certificate))
}

/// The browser's one request: answered with a page saying where to go next, and its query kept.
fn wait_for_callback(listener: TcpListener) -> Result<String, String> {
    let until = Instant::now() + WAIT;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    while Instant::now() < until {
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
        let page = "<!doctype html><meta charset=utf-8><title>Gryt</title><body style=\"font-family:system-ui;background:#0f1117;color:#e0e0e6;display:grid;place-items:center;height:100vh;margin:0\"><p>You can close this tab and go back to Gryt.</p>";
        let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
        return Ok(query.to_string());
    }
    Err("The sign-in took too long. Try again.".into())
}

/// `startLogin`: the browser opens on Gryt's sign-in, and once it's done the app starts again signed in.
/// What the browser goes to Keycloak for.
#[derive(Clone, Copy, PartialEq)]
pub enum Flow {
    SignIn { another_account: bool },
    /// `startRequiredAction`: one `kc_action` on the account, and back.
    Action(&'static str),
}

/// A browser sign-in or action is waiting to come back.
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn busy() -> bool {
    BUSY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn sign_in(shared: Arc<Mutex<Shared>>, another_account: bool, cx: &mut gpui::App) {
    start(shared, Flow::SignIn { another_account }, cx);
}

/// The new tokens from the code the browser brought back.
fn exchange(query: &str, state: &str, redirect: &str, verifier: &str, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let code = oidc::callback_code(query, state)?;
    let (status, body) = post_form(&oidc::token_url(&issuer()), &oidc::code_body(&code, redirect, verifier))?;
    if !(200..300).contains(&status) {
        return Err(format!("Signing in failed ({status})."));
    }
    oidc::tokens_from(&body, crate::now_ms(), old_refresh)
}

pub fn start(shared: Arc<Mutex<Shared>>, flow: Flow, cx: &mut gpui::App) {
    if BUSY.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return toast(&shared, "Finish in your browser first, or close that tab and wait a moment.".into());
    }
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(e) => {
            BUSY.store(false, std::sync::atomic::Ordering::Relaxed);
            return toast(&shared, format!("Couldn't start signing in: {e}"));
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or_default();
    let redirect = format!("http://127.0.0.1:{port}{}", oidc::CALLBACK_PATH);
    let pkce = oidc::Pkce::new();
    let (another_account, action) = match flow {
        Flow::SignIn { another_account } => (another_account, None),
        Flow::Action(a) => (false, Some(a)),
    };
    cx.open_url(&oidc::authorize_url(&issuer(), &redirect, &pkce, false, another_account, action));
    std::thread::spawn(move || {
        // Ok(true): start the app again, since who's signed in changed.
        let done = (|| -> Result<bool, String> {
            let query = wait_for_callback(listener)?;
            match (action, oidc::action_status(&query).as_deref()) {
                (Some(_), Some("cancelled")) => Ok(false),
                // The account is gone, and with it the session: this device signs out too.
                (Some("delete_account"), Some("success")) => save(None).map(|()| true),
                (Some("delete_account"), _) => Err("The account wasn't deleted.".into()),
                (Some(_), _) => {
                    let old = stored().ok_or("You're not signed in any more.")?;
                    let tokens = exchange(&query, &pkce.state, &redirect, &pkce.verifier, Some(&old.tokens.refresh_token))?;
                    save(Some(Stored { tokens, ..old })).map(|()| false)
                }
                (None, _) => {
                    let tokens = exchange(&query, &pkce.state, &redirect, &pkce.verifier, None)?;
                    let (key, certificate) = certify(&tokens, &crate::seed_store::seed()?)?;
                    save(Some(Stored { tokens, key, certificate })).map(|()| true)
                }
            }
        })();
        BUSY.store(false, std::sync::atomic::Ordering::Relaxed);
        match done {
            Ok(true) => crate::crash::relaunch(),
            Ok(false) => crate::wake(),
            Err(e) => approval_or_toast(&shared, e),
        }
    });
}

/// `logout`: Keycloak ends the session, best effort, and the app starts again as a guest.
pub fn sign_out(shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        if let Some(s) = stored() {
            let _ = post_form(&oidc::logout_url(&issuer()), &oidc::logout_body(&s.tokens.refresh_token));
        }
        crate::guest_claim::clear_decisions();
        match save(None) {
            Ok(()) => crate::crash::relaunch(),
            Err(e) => toast(&shared, e),
        }
    });
}

/// A link's sign-in: the device grant's tokens, certified under the seed the link just stored.
pub fn adopt(tokens: &gryt_core::pairing_new_device::Tokens) -> Result<(), String> {
    let refresh_token = tokens.refresh_token.clone().ok_or("The sign-in gave no refresh token.")?;
    let expires_at_ms = crate::now_ms() + (tokens.expires_in.unwrap_or(300.0) * 1000.0) as i64;
    let tokens = Tokens { access_token: tokens.access_token.clone(), refresh_token, id_token: tokens.id_token.clone(), expires_at_ms };
    let (key, certificate) = certify(&tokens, &crate::seed_store::seed()?)?;
    save(Some(Stored { tokens, key, certificate }))
}

/// An access token minted just now, kept with the account: the pairing extension refuses one
/// over 60 seconds old.
pub async fn fresh_access_token() -> Option<String> {
    let s = stored()?;
    let body = oidc::refresh_body(&s.tokens.refresh_token);
    let sent = gryt_core::http::Body { content_type: "application/x-www-form-urlencoded", bytes: body.as_bytes() };
    let r = gryt_core::http::send("POST", &oidc::token_url(&issuer()), 256 * 1024, None, Some(&sent)).await.ok()?;
    let answer: Value = serde_json::from_slice(&r.body).ok()?;
    let tokens = oidc::tokens_from(&answer, crate::now_ms(), Some(&s.tokens.refresh_token)).ok().filter(|_| (200..300).contains(&r.status))?;
    let access = tokens.access_token.clone();
    let _ = save(Some(Stored { tokens, ..s }));
    Some(access)
}

/// At launch: a certificate within a day of running out is renewed with fresh tokens. A refresh the
/// provider refuses ends the sign-in; one it can't answer keeps it until next time.
pub fn renew(shared: Arc<Mutex<Shared>>) {
    let Some(s) = stored() else { return };
    crate::account_key::at_launch(shared.clone(), s.tokens.clone());
    let Some((key, _, _)) = for_session() else { return };
    if s.certificate.usable(&s.certificate.sub, key.public_jwk(), now_secs()) {
        return;
    }
    std::thread::spawn(move || {
        let refreshed = post_form(&oidc::token_url(&issuer()), &oidc::refresh_body(&s.tokens.refresh_token));
        let tokens = match refreshed {
            Ok((status, body)) if (200..300).contains(&status) => oidc::tokens_from(&body, crate::now_ms(), Some(&s.tokens.refresh_token)),
            Ok((status, body)) if oidc::refresh_failure(status, &body) == oidc::RefreshFailure::Rejected => {
                let _ = save(None);
                return toast(&shared, "Your session has expired. Sign in again on the Account page.".into());
            }
            _ => return,
        };
        match tokens.and_then(|t| certify(&t, &crate::seed_store::seed()?).map(|(key, certificate)| Stored { tokens: t, key, certificate })) {
            Ok(fresh) => {
                let _ = save(Some(fresh));
            }
            Err(e) => approval_or_toast(&shared, e),
        }
    });
}

/// `clearIdentityCertificate` then `getValidCertificate`, for a key the identity service no longer
/// knows. Held for approval, the sign-in waits as a new one does, so the old certificate isn't used.
pub fn recertify(shared: &Arc<Mutex<Shared>>) {
    let Some(s) = stored() else { return };
    match crate::seed_store::seed().and_then(|seed| certify(&s.tokens, &seed)) {
        Ok((key, certificate)) => {
            let _ = save(Some(Stored { tokens: s.tokens, key, certificate }));
        }
        Err(e) if e == APPROVAL => {
            let _ = save(None);
            approval_or_toast(shared, e);
        }
        Err(e) => println!("account  couldn't renew the certificate: {e}"),
    }
}

/// `gryt:sign-in-approval`: the dialog that links, restores or resets, or the error as a toast.
fn approval_or_toast(shared: &Arc<Mutex<Shared>>, e: String) {
    if e != APPROVAL {
        return toast(shared, e);
    }
    shared.lock().expect("ui state").pairing.sign_in = Some(pending().and_then(|(_, at)| at));
    crate::wake();
}

#[cfg(test)]
mod tests {
    #[test]
    fn hex_round_trips() {
        let b = [0u8, 1, 0xab, 0xff];
        assert_eq!(super::unhex(&super::hex(&b)).unwrap(), b);
        assert!(super::unhex("zz").is_none());
    }
}
