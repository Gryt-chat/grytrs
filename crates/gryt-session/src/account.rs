use gryt_core::trf;
use gryt_core::lang::{Msg, msg, tr};
use gryt_core::account_cert::{self, Certificate};
use gryt_core::http::{self, Body};
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::oidc::{self, Pkce, RefreshFailure, Tokens};
use gryt_core::pairing_relay::now_ms;
use gryt_core::seed::SEED_BYTES;
use serde_json::{json, Value};

use crate::storage::Storage;

pub const KEY: &str = "account";
// The servers the React Native app joined with its account, until this app is signed in too.
pub const WAITING_KEY: &str = "accountServers";
// The servers it joined as a guest. It stayed that guest there after signing in, as it kept those servers' own tokens.
pub const GUEST_KEY: &str = "guestServers";
// That app's own sign-in, until this app has one from it.
const OLD_KEY: &str = "oldSignIn";
pub const REDIRECT: &str = "gryt://auth/callback";
pub const APPROVAL: Msg = msg("Approve this device from one that's already signed in, then try again.");

#[derive(Clone, Debug)]
pub struct Account {
    pub tokens: Tokens,
    key: [u8; 32],
    pub certificate: Certificate,
    pub at: Where,
}

#[derive(Clone, Debug)]
pub struct Where {
    pub issuer: String,
    pub identity_service: String,
    pub device: String,
    pub device_type: String,
}

impl Where {
    pub fn new(device: &str, device_type: &str) -> Self {
        Where { issuer: oidc::DEFAULT_ISSUER.into(), identity_service: oidc::IDENTITY_SERVICE.into(), device: device.into(), device_type: device_type.into() }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    let bytes: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok())).collect();
    bytes?.try_into().ok()
}

pub fn load(store: &dyn Storage) -> Option<Account> {
    parse(&store.get(KEY).ok()??)
}

fn parse(bytes: &[u8]) -> Option<Account> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    Some(Account {
        tokens: serde_json::from_value(v["tokens"].clone()).ok()?,
        key: unhex(v["key"].as_str()?)?,
        certificate: serde_json::from_value(v["certificate"].clone()).ok()?,
        at: Where {
            issuer: v["issuer"].as_str()?.into(),
            identity_service: v["identity_service"].as_str()?.into(),
            device: v["device"].as_str()?.into(),
            device_type: v["device_type"].as_str()?.into(),
        },
    })
}

static WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn writes() -> std::sync::MutexGuard<'static, ()> {
    WRITES.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn save(store: &dyn Storage, account: Option<&Account>) -> Result<(), String> {
    let _held = writes();
    write(store, account)?;
    if account.is_some() { store.delete(WAITING_KEY).and(store.delete(OLD_KEY)) } else { Ok(()) }
}

// Written only while the stored sign-in is still the one `started` from, so a sign-out or new sign-in during a request stands.
fn save_if_current(store: &dyn Storage, started: &str, account: Option<&Account>) -> bool {
    let _held = writes();
    load(store).is_some_and(|a| a.tokens.refresh_token == started) && write(store, account).is_ok()
}

fn write(store: &dyn Storage, account: Option<&Account>) -> Result<(), String> {
    let Some(a) = account else { return store.delete(KEY) };
    let v = json!({ "tokens": a.tokens, "key": hex(&a.key), "certificate": a.certificate, "issuer": a.at.issuer, "identity_service": a.at.identity_service, "device": a.at.device, "device_type": a.at.device_type });
    store.put(KEY, v.to_string().as_bytes())
}

// Err when the store can't be read (a locked keychain), so a join fails instead of going in as a guest; damaged data reads as signed out, as on the web.
pub fn for_session(store: &dyn Storage) -> Result<Option<(Identity, String, String)>, String> {
    let Some(bytes) = store.get(KEY)? else { return Ok(None) };
    Ok(parse(&bytes).and_then(|a| Some((Identity::from_secret(&a.key, SELF_ISSUER).ok()?, a.certificate.token, a.certificate.sub))))
}

pub fn remember_old(store: &dyn Storage, refresh_token: &str, at: &Where) -> Result<(), String> {
    let v = json!({ "refresh_token": refresh_token, "issuer": at.issuer, "identity_service": at.identity_service, "device": at.device, "device_type": at.device_type });
    store.put(OLD_KEY, v.to_string().as_bytes())
}

pub fn has_old(store: &dyn Storage) -> bool {
    load(store).is_none() && store.get(OLD_KEY).is_ok_and(|v| v.is_some())
}

// Signs in with what the old app left. Kept for the next try unless the account service says no to it.
async fn take_over(store: &dyn Storage, seed: &[u8; SEED_BYTES]) -> Option<Account> {
    // trap: every server connects at once, and a refresh token may only work the first time.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    if let Some(a) = load(store) {
        return Some(a);
    }
    let old: Value = serde_json::from_slice(&store.get(OLD_KEY).ok()??).ok()?;
    let text = |k: &str| old[k].as_str().map(String::from);
    let at = Where { issuer: text("issuer")?, identity_service: text("identity_service")?, device: text("device")?, device_type: text("device_type")? };
    let held = Tokens { access_token: String::new(), refresh_token: text("refresh_token")?, id_token: String::new(), expires_at_ms: 0 };
    let tokens = match refresh(&held, &oidc::token_url(&at.issuer)).await {
        Ok(tokens) => tokens,
        Err(RefreshFailure::Rejected) => {
            let _ = store.delete(OLD_KEY);
            return None;
        }
        Err(RefreshFailure::Unavailable) => return None,
    };
    remember_old(store, &tokens.refresh_token, &at).ok()?;
    let account = certify(at, tokens, seed).await.ok()?;
    if let Some(newer) = load(store) {
        return Some(newer);
    }
    save(store, Some(&account)).ok()?;
    let _ = crate::mls_dm::note_account_sign_in(store, now_ms());
    Some(account)
}

// For a connection's retries, so a first try made offline isn't the only one. Its own thread, as the caller is already inside a runtime.
pub fn take_over_blocking(store: std::sync::Arc<dyn Storage>, seed: [u8; SEED_BYTES]) -> Option<Account> {
    if !has_old(&*store) {
        return None;
    }
    std::thread::spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?.block_on(take_over(&*store, &seed))).join().ok().flatten()
}

// Joining one of these as a guest would make them somebody new there.
pub fn waits_for_sign_in(store: &dyn Storage, host: &str) -> bool {
    listed(store, WAITING_KEY, host)
}

// Joining one of these with the account would make them somebody new there.
pub fn stays_guest(store: &dyn Storage, host: &str) -> bool {
    listed(store, GUEST_KEY, host)
}

fn listed(store: &dyn Storage, key: &str, host: &str) -> bool {
    let hosts: Vec<String> = store.get(key).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    hosts.iter().any(|h| h == host)
}

pub fn for_link(store: &dyn Storage) -> Option<gryt_core::pairing_envelope::Account> {
    let a = load(store)?;
    let id = oidc::claims(&a.tokens.id_token).or_else(|| oidc::claims(&a.tokens.access_token)).unwrap_or(Value::Null);
    let username = id["preferred_username"].as_str().unwrap_or_default().into();
    Some(gryt_core::pairing_envelope::Account { issuer: a.at.issuer, client_id: oidc::CLIENT_ID.into(), identity_url: a.at.identity_service, sub: a.certificate.sub, username })
}

pub fn status(store: &dyn Storage) -> Value {
    let Some(a) = load(store) else { return json!({ "type": "account", "signed_in": false }) };
    let id = oidc::claims(&a.tokens.id_token).or_else(|| oidc::claims(&a.tokens.access_token)).unwrap_or(Value::Null);
    json!({ "type": "account", "signed_in": true, "sub": a.certificate.sub, "email": id["email"], "username": id["preferred_username"] })
}

// `another` asks for a login even where the browser still has one from another account.
pub fn sign_in_url(at: &Where, register: bool, another: bool) -> (String, Pkce) {
    let pkce = Pkce::new();
    (oidc::authorize_url(&at.issuer, REDIRECT, &pkce, register, another, None), pkce)
}

async fn post_form(url: &str, form: &str) -> Result<(u16, Value), String> {
    let body = Body { content_type: "application/x-www-form-urlencoded", bytes: form.as_bytes() };
    let r = http::send("POST", url, 256 * 1024, None, Some(&body)).await.map_err(|e| e.0)?;
    Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null)))
}

pub async fn exchange(at: &Where, query: &str, pkce: &Pkce) -> Result<Tokens, String> {
    let code = oidc::callback_code(query, &pkce.state)?;
    let (status, body) = post_form(&oidc::token_url(&at.issuer), &oidc::code_body(&code, REDIRECT, &pkce.verifier)).await?;
    if !(200..300).contains(&status) {
        return Err(trf!("Signing in failed ({status}).", status));
    }
    oidc::tokens_from(&body, now_ms(), None)
}

pub async fn certify(at: Where, tokens: Tokens, seed: &[u8; SEED_BYTES]) -> Result<Account, String> {
    certify_or_ticket(at, tokens, seed).await.map_err(|(e, _)| e)
}

// A refusal for approval carries the identity service's ticket, for `device:approve:ask`.
pub async fn certify_or_ticket(at: Where, tokens: Tokens, seed: &[u8; SEED_BYTES]) -> Result<Account, (String, Option<String>)> {
    let message = |e: String| (e, None);
    let proof_key = gryt_core::seed::local_identity(seed, account_cert::PROOF_SCOPE).map_err(message)?;
    let sub = oidc::claims(&tokens.access_token).and_then(|c| c["sub"].as_str().map(str::to_string)).ok_or_else(|| message(tr("The sign-in gave no account id.").into()))?;
    let key = Identity::generate();
    let proof = account_cert::proof(&proof_key, &sub, key.public_jwk(), now_ms() / 1000);
    let sealed = gryt_core::device_name::seal(seed, &at.device);
    let body = account_cert::request_body(key.public_jwk(), &proof, &sealed, &at.device_type).to_string();
    let url = account_cert::certificate_url(&at.identity_service);
    let r = http::send("POST", &url, 64 * 1024, Some(&tokens.access_token), Some(&Body::json(body.as_bytes()))).await.map_err(|e| message(e.0))?;
    let answer: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if r.status == 403 && answer["error"] == "approval_required" {
        return Err((tr(APPROVAL).into(), answer["ticket"].as_str().map(str::to_string)));
    }
    if !(200..300).contains(&r.status) {
        return Err(message(trf!("The identity service said no ({status}).", status = r.status)));
    }
    let certificate = Certificate::from_response(&answer).map_err(message)?;
    if certificate.sub != sub {
        return Err(message(tr("The certificate named another account.").into()));
    }
    if (certificate.x.as_str(), certificate.y.as_str()) != (key.public_jwk().x.as_str(), key.public_jwk().y.as_str()) {
        return Err(message(tr("The certificate is for a different key.").into()));
    }
    Ok(Account { tokens, key: key.secret_bytes(), certificate, at })
}

async fn refresh(tokens: &Tokens, token_url: &str) -> Result<Tokens, RefreshFailure> {
    let (status, body) = post_form(token_url, &oidc::refresh_body(&tokens.refresh_token)).await.map_err(|_| RefreshFailure::Unavailable)?;
    if !(200..300).contains(&status) {
        return Err(oidc::refresh_failure(status, &body));
    }
    oidc::tokens_from(&body, now_ms(), Some(&tokens.refresh_token)).map_err(|_| RefreshFailure::Unavailable)
}

pub async fn fresh(store: &dyn Storage, seed: &[u8; SEED_BYTES]) -> Option<Account> {
    if has_old(store) {
        return take_over(store, seed).await;
    }
    let now = load(store)?;
    renewed(store, seed, oidc::needs_refresh(&now.tokens, now_ms())).await
}

// Approving a new device takes a token at most a minute old, so this always asks for a new one.
pub async fn just_refreshed(store: &dyn Storage, seed: &[u8; SEED_BYTES]) -> Option<Account> {
    renewed(store, seed, true).await
}

async fn renewed(store: &dyn Storage, seed: &[u8; SEED_BYTES], refresh_tokens: bool) -> Option<Account> {
    let mut a = load(store)?;
    if refresh_tokens {
        let started = a.tokens.refresh_token.clone();
        match refresh(&a.tokens, &oidc::token_url(&a.at.issuer)).await {
            Ok(tokens) => a.tokens = tokens,
            Err(RefreshFailure::Rejected) => return if save_if_current(store, &started, None) { None } else { load(store) },
            Err(RefreshFailure::Unavailable) => return Some(a),
        }
        if !save_if_current(store, &started, Some(&a)) {
            return load(store);
        }
    }
    let held = Identity::from_secret(&a.key, SELF_ISSUER).ok()?;
    if !a.certificate.usable(&a.certificate.sub, held.public_jwk(), now_ms() / 1000) {
        if let Ok(renewed) = certify(a.at.clone(), a.tokens.clone(), seed).await {
            if !save_if_current(store, &a.tokens.refresh_token, Some(&renewed)) {
                return load(store);
            }
            a = renewed;
        }
    }
    Some(a)
}

pub async fn log_out(at: &Where, tokens: &Tokens) {
    let _ = post_form(&oidc::logout_url(&at.issuer), &oidc::logout_body(&tokens.refresh_token)).await;
}

pub async fn sign_out(store: &dyn Storage) -> Result<(), String> {
    if let Some(a) = load(store) {
        log_out(&a.at, &a.tokens).await;
    }
    store.delete(crate::mls_dm::OWN_IDS_KEY)?;
    save(store, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);

    impl Storage for Memory {
        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().insert(key.into(), value.into());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
        fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
            Ok(None)
        }
        fn put_seed(&self, _: &[u8; SEED_BYTES]) -> Result<(), String> {
            Ok(())
        }
    }

    struct Locked;

    impl Storage for Locked {
        fn get(&self, _: &str) -> Result<Option<Vec<u8>>, String> {
            Err("locked".into())
        }
        fn put(&self, _: &str, _: &[u8]) -> Result<(), String> {
            Err("locked".into())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Err("locked".into())
        }
        fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
            Err("locked".into())
        }
        fn put_seed(&self, _: &[u8; SEED_BYTES]) -> Result<(), String> {
            Err("locked".into())
        }
    }

    #[test]
    fn an_unreadable_store_is_an_error_and_damaged_data_is_signed_out() {
        assert!(for_session(&Locked).is_err());
        let store = Memory::default();
        assert!(matches!(for_session(&store), Ok(None)));
        store.put(KEY, b"{not json").unwrap();
        assert!(matches!(for_session(&store), Ok(None)));
    }

    fn jwt(claims: Value) -> String {
        format!("e30.{}.sig", gryt_core::identity::b64url(claims.to_string().as_bytes()))
    }

    fn serve(answer: impl FnOnce(&str) -> (u16, String) + Send + 'static) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = vec![0u8; 64 * 1024];
            let mut request = String::new();
            while request.split_once("\r\n\r\n").is_none_or(|(_, body)| body.is_empty()) {
                let n = stream.read(&mut buf).unwrap();
                request.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            let (status, body) = answer(&request);
            let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            request
        });
        (origin, served)
    }

    fn certificate_for(request: &str) -> (u16, String) {
        let sent: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        (200, json!({ "certificate": jwt(json!({ "sub": "u1", "exp": now_ms() / 1000 + 86_400, "jwk": sent["jwk"] })) }).to_string())
    }

    #[tokio::test]
    async fn a_certificate_for_another_key_is_refused() {
        let seed: [u8; SEED_BYTES] = std::array::from_fn(|i| i as u8);
        let tokens = Tokens { access_token: jwt(json!({ "sub": "u1" })), refresh_token: "r1".into(), id_token: String::new(), expires_at_ms: now_ms() + 600_000 };
        let k = Identity::generate();
        let other = json!({ "kty": "EC", "crv": "P-256", "x": k.public_jwk().x, "y": k.public_jwk().y });
        let (origin, served) = serve(move |_| (200, json!({ "certificate": jwt(json!({ "sub": "u1", "exp": now_ms() / 1000 + 86_400, "jwk": other })) }).to_string()));
        let at = Where { issuer: origin.clone(), identity_service: origin, ..Where::new("phone", "iPhone") };
        assert_eq!(certify(at, tokens, &seed).await.unwrap_err(), "The certificate is for a different key.");
        served.join().unwrap();
    }

    #[tokio::test]
    async fn signing_in_keeps_a_certificate_and_a_refused_refresh_signs_out() {
        let store = Memory::default();
        let seed: [u8; SEED_BYTES] = std::array::from_fn(|i| i as u8);
        let access = jwt(json!({ "sub": "u1" }));
        let tokens = Tokens { access_token: access.clone(), refresh_token: "r1".into(), id_token: jwt(json!({ "email": "a@example.com" })), expires_at_ms: now_ms() + 600_000 };

        let (origin, served) = serve(|_| (403, json!({ "error": "approval_required", "ticket": "t.k.s" }).to_string()));
        let at = |origin: String| Where { issuer: origin.clone(), identity_service: origin, ..Where::new("Ada's phone", "iPhone") };
        assert_eq!(certify_or_ticket(at(origin), tokens.clone(), &seed).await.unwrap_err(), (tr(APPROVAL).into(), Some("t.k.s".into())));
        served.join().unwrap();

        let (origin, served) = serve(certificate_for);
        let account = certify(at(origin), tokens, &seed).await.unwrap();
        let request = served.join().unwrap();
        assert!(request.starts_with("POST /api/v1/certificate") && request.contains(&format!("Bearer {access}")), "{request}");
        assert!(!request.contains("Ada's phone"), "the device name goes sealed");
        save(&store, Some(&account)).unwrap();

        let (key, certificate, sub) = for_session(&store).unwrap().unwrap();
        assert_eq!((certificate.as_str(), sub.as_str()), (account.certificate.token.as_str(), "u1"));
        assert_eq!(key.public_jwk().x, account.certificate.x);
        assert_eq!(status(&store)["email"], "a@example.com");

        let mut stale = load(&store).unwrap();
        stale.tokens.expires_at_ms = now_ms() - 1;
        let (origin, served) = serve(|r| {
            assert!(r.contains("grant_type=refresh_token"));
            (400, json!({ "error": "invalid_grant" }).to_string())
        });
        stale.at.issuer = origin;
        save(&store, Some(&stale)).unwrap();
        assert!(fresh(&store, &seed).await.is_none());
        served.join().unwrap();
        assert_eq!(status(&store)["signed_in"], false);
    }

    #[tokio::test]
    async fn approving_a_device_never_reuses_the_saved_token() {
        let seed: [u8; SEED_BYTES] = std::array::from_fn(|i| i as u8);
        let tokens = Tokens { access_token: jwt(json!({ "sub": "u1" })), refresh_token: "r1".into(), id_token: String::new(), expires_at_ms: now_ms() + 600_000 };
        let (origin, served) = serve(|r| {
            let sent: Value = serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap();
            (200, json!({ "certificate": jwt(json!({ "sub": "u1", "exp": now_ms() / 1000 + 864_000, "jwk": sent["jwk"] })) }).to_string())
        });
        let at = Where { issuer: origin.clone(), identity_service: origin, ..Where::new("Phone", "iPhone") };
        let mut account = certify(at, tokens, &seed).await.unwrap();
        served.join().unwrap();
        let new = jwt(json!({ "sub": "u1", "iat": 2 }));
        let (origin, served) = serve({
            let new = new.clone();
            move |_| (200, json!({ "access_token": new, "refresh_token": "r2", "expires_in": 300 }).to_string())
        });
        account.at.issuer = origin;
        let store = Memory::default();
        save(&store, Some(&account)).unwrap();
        assert_eq!(fresh(&store, &seed).await.unwrap().tokens.refresh_token, "r1", "still good");
        assert_eq!(just_refreshed(&store, &seed).await.unwrap().tokens.access_token, new);
        served.join().unwrap();
        assert_eq!(load(&store).unwrap().tokens.refresh_token, "r2");
    }

    #[tokio::test]
    async fn the_old_apps_sign_in_is_taken_over_without_asking() {
        let seed: [u8; SEED_BYTES] = std::array::from_fn(|i| i as u8);
        let store = Memory::default();
        store.put(WAITING_KEY, br#"["a.example"]"#).unwrap();
        let at = |issuer: &str, service: &str| Where { issuer: issuer.into(), identity_service: service.into(), ..Where::new("Phone", "iPhone") };
        remember_old(&store, "old", &at("http://127.0.0.1:1", "http://127.0.0.1:1")).unwrap();
        assert!(fresh(&store, &seed).await.is_none() && has_old(&store) && waits_for_sign_in(&store, "a.example"), "tried again later");

        let (issuer, refreshed) = serve(|r| {
            assert!(r.contains("grant_type=refresh_token") && r.contains("refresh_token=old"), "{r}");
            (200, json!({ "access_token": jwt(json!({ "sub": "u1" })), "refresh_token": "r2", "expires_in": 300 }).to_string())
        });
        let (service, certified) = serve(|r| {
            let sent: Value = serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap();
            (200, json!({ "certificate": jwt(json!({ "sub": "u1", "exp": now_ms() / 1000 + 864_000, "jwk": sent["jwk"] })) }).to_string())
        });
        remember_old(&store, "old", &at(&issuer, &service)).unwrap();
        assert_eq!(fresh(&store, &seed).await.unwrap().certificate.sub, "u1");
        refreshed.join().unwrap();
        certified.join().unwrap();
        assert_eq!(load(&store).unwrap().tokens.refresh_token, "r2");
        assert!(!has_old(&store) && !waits_for_sign_in(&store, "a.example"));
    }

    #[test]
    fn an_old_sign_in_tried_while_offline_is_tried_again_by_the_next_connection_attempt() {
        let seed: [u8; SEED_BYTES] = std::array::from_fn(|i| i as u8);
        let store = std::sync::Arc::new(Memory::default());
        let at = |issuer: &str, service: &str| Where { issuer: issuer.into(), identity_service: service.into(), ..Where::new("Phone", "iPhone") };
        remember_old(&*store, "old", &at("http://127.0.0.1:1", "http://127.0.0.1:1")).unwrap();
        assert!(take_over_blocking(store.clone(), seed).is_none() && has_old(&*store));

        let (issuer, refreshed) = serve(|_| (200, json!({ "access_token": jwt(json!({ "sub": "u1" })), "refresh_token": "r2", "expires_in": 300 }).to_string()));
        let (service, certified) = serve(|r| {
            let sent: Value = serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap();
            (200, json!({ "certificate": jwt(json!({ "sub": "u1", "exp": now_ms() / 1000 + 864_000, "jwk": sent["jwk"] })) }).to_string())
        });
        remember_old(&*store, "old", &at(&issuer, &service)).unwrap();
        assert_eq!(take_over_blocking(store.clone(), seed).unwrap().certificate.sub, "u1");
        refreshed.join().unwrap();
        certified.join().unwrap();
        assert!(!has_old(&*store) && take_over_blocking(store, seed).is_none(), "nothing left to take over");
    }

    #[tokio::test]
    async fn an_old_sign_in_that_is_no_good_any_more_asks_for_a_new_one() {
        let store = Memory::default();
        store.put(WAITING_KEY, br#"["a.example"]"#).unwrap();
        let (issuer, served) = serve(|_| (400, json!({ "error": "invalid_grant" }).to_string()));
        remember_old(&store, "old", &Where { issuer: issuer.clone(), identity_service: issuer, ..Where::new("Phone", "iPhone") }).unwrap();
        assert!(fresh(&store, &std::array::from_fn(|i| i as u8)).await.is_none());
        served.join().unwrap();
        assert!(!has_old(&store) && waits_for_sign_in(&store, "a.example"), "it waits rather than going in as a guest");
    }

    #[tokio::test]
    async fn a_sign_out_or_new_sign_in_during_a_refresh_stands() {
        let seed: [u8; SEED_BYTES] = std::array::from_fn(|i| i as u8);
        let tokens = Tokens { access_token: jwt(json!({ "sub": "u1" })), refresh_token: "r1".into(), id_token: String::new(), expires_at_ms: now_ms() - 1 };
        let (origin, served) = serve(|r| {
            let sent: Value = serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap();
            (200, json!({ "certificate": jwt(json!({ "sub": "u1", "exp": now_ms() / 1000 + 864_000, "jwk": sent["jwk"] })) }).to_string())
        });
        let at = Where { issuer: origin.clone(), identity_service: origin, ..Where::new("Phone", "iPhone") };
        let account = certify(at, tokens, &seed).await.unwrap();
        served.join().unwrap();

        let store = std::sync::Arc::new(Memory::default());
        save(&*store, Some(&account)).unwrap();
        let (origin, served) = serve({
            let store = store.clone();
            move |_| {
                save(&*store, None).unwrap();
                (200, json!({ "access_token": jwt(json!({ "sub": "u1" })), "refresh_token": "r2", "expires_in": 300 }).to_string())
            }
        });
        let mut stale = account.clone();
        stale.at.issuer = origin;
        save(&*store, Some(&stale)).unwrap();
        assert!(fresh(&*store, &seed).await.is_none());
        served.join().unwrap();
        assert!(load(&*store).is_none(), "signed out stays signed out");

        let (origin, served) = serve({
            let store = store.clone();
            let mut newer = account.clone();
            newer.tokens.refresh_token = "r9".into();
            newer.tokens.expires_at_ms = now_ms() + 600_000;
            move |_| {
                save(&*store, Some(&newer)).unwrap();
                (400, json!({ "error": "invalid_grant" }).to_string())
            }
        });
        stale.at.issuer = origin;
        save(&*store, Some(&stale)).unwrap();
        assert_eq!(fresh(&*store, &seed).await.unwrap().tokens.refresh_token, "r9");
        served.join().unwrap();
        assert_eq!(load(&*store).unwrap().tokens.refresh_token, "r9", "the new sign-in stays");
    }
}
