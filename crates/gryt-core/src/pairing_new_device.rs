use crate::lang::{Msg, tr};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot, watch};

use crate::pairing_crypto::{self as pc, PairingKey, Session};
use crate::pairing_envelope::{self as pe, Account, Envelope, Server};
use crate::pairing_relay::{b64, ended, now_ms, open_json, reason_for, seal_json, unb64, Mailbox, Message, Relay, RelayError, Stop};

pub const APPROVAL_MS: i64 = 60_000;
const OIDC_SCOPE: &str = "openid profile email offline_access";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    pub app: String,
    pub platform: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Opening,
    Showing { qr: String, code: String, expires_at: String, renewed: Option<&'static str> },
    Comparing { emoji: [(&'static str, Msg); 4], deadline_ms: i64 },
    SigningIn { username: String, from: String },
    OtherIdentity { from: String, deadline_ms: i64 },
    Joining { servers: Vec<Server>, from: String },
    Linked { from: String },
    Done { from: String },
    Ended { reason: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    pub id_token: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerDevice {
    pub host: String,
    pub device_id: String,
}

pub struct HistoryNeeds {
    pub store_for: Box<dyn Fn(&str, &str) -> crate::pairing_history::ServerStore + Send + Sync>,
    pub sink: Box<dyn FnMut(Vec<crate::history_chunks::Record>) -> Result<(), String> + Send>,
    pub on_progress: Box<dyn Fn(&crate::pairing::HistoryProgress) + Send + Sync>,
}

pub struct Options {
    pub relay: Relay,
    pub device: DeviceInfo,
    pub relay_origin: Option<String>,
    pub approval_ms: i64,
    pub commit: Box<dyn FnOnce(&Envelope, Option<&Tokens>) -> Result<(), String> + Send>,
    pub other_identity: Option<Box<dyn Fn(&Envelope) -> bool + Send>>,
    pub on_state: Box<dyn Fn(&State) + Send + Sync>,
    pub stop: watch::Receiver<Option<&'static str>>,
    pub ready: oneshot::Receiver<Vec<ServerDevice>>,
    pub history: Option<HistoryNeeds>,
    pub matched: mpsc::UnboundedReceiver<()>,
}

struct Current {
    mailbox: Mailbox,
    session: Option<Session>,
}

enum Attempt {
    Renew(&'static str),
    Opened(Box<Envelope>),
}

async fn or_stop<T>(stop: &mut watch::Receiver<Option<&'static str>>, f: impl std::future::Future<Output = Result<T, Stop>>) -> Result<T, Stop> {
    if let Some(r) = *stop.borrow() {
        return Err(ended(r));
    }
    tokio::select! {
        r = f => r,
        r = stop.wait_for(Option::is_some) => Err(ended(r.ok().and_then(|r| *r).unwrap_or("cancelled"))),
    }
}

// Anything from the other device while this device's user decides means it gave up or was tampered with.
async fn answer(matched: &mut mpsc::UnboundedReceiver<()>, heard: impl std::future::Future<Output = Result<Option<Message>, RelayError>>) -> Result<(), Stop> {
    tokio::select! {
        m = matched.recv() => m.ok_or_else(|| ended("cancelled")),
        m = heard => Err(match m {
            Ok(Some(_)) => ended("tampered"),
            Ok(None) => ended("not_answered"),
            Err(e) => Stop::from(e),
        }),
    }
}

async fn attempt(o: &mut Options, current: &mut Option<Current>, renewed: Option<&'static str>) -> Result<Attempt, Stop> {
    (o.on_state)(&State::Opening);
    let mut key = PairingKey::new();
    let created = or_stop(&mut o.stop, async { Ok(o.relay.create(&b64(&pc::commitment(&key.public))).await?) }).await?;
    let session_id = pc::crockford_decode(&created.id, pc::SESSION_ID_BYTES).ok_or_else(|| ended("relay_error"))?;
    let cur = current.insert(Current { mailbox: Mailbox::new(&created.id, &created.token), session: None });
    let qr = pc::format_qr(&pc::Qr { session_id: session_id.clone(), public_key: key.public.to_vec(), relay_origin: o.relay_origin.clone() }).map_err(|_| ended("relay_error"))?;
    let code = pc::format_code(&created.code).unwrap_or(created.code.clone());
    (o.on_state)(&State::Showing { qr, code, expires_at: created.expires_at.clone(), renewed });

    let claim = match or_stop(&mut o.stop, async { Ok(cur.mailbox.next(&o.relay, None).await?) }).await {
        Err(e) if reason_for(&e) == "expired" => return Ok(Attempt::Renew("expired")),
        other => other?,
    };
    let Some(claim) = claim else { return Ok(Attempt::Renew("expired")) };
    let pk_a: [u8; 32] = match (claim.kind.as_str(), claim.pk_a.as_deref().and_then(unb64)) {
        ("claim", Some(pk)) => pk.try_into().map_err(|_| ended("tampered"))?,
        _ => return Err(ended("tampered")),
    };
    let session = cur.session.insert(pc::start_new_device(&mut key, &session_id, &pk_a).map_err(|_| ended("tampered"))?);

    o.relay.post(&created.id, &created.token, json!({ "type": "reveal", "pkN": b64(&key.public) })).await?;
    let deadline_ms = now_ms() + o.approval_ms;
    let hello = json!({ "t": "hello", "name": o.device.name, "app": o.device.app, "platform": o.device.platform, "deadline": deadline_ms });
    o.relay.post(&created.id, &created.token, json!({ "type": "sealed", "body": seal_json(session, &hello)? })).await?;
    while o.matched.try_recv().is_ok() {}
    (o.on_state)(&State::Comparing { emoji: session.emoji, deadline_ms });

    let sealed = or_stop(&mut o.stop, async { Ok(cur.mailbox.next(&o.relay, Some(deadline_ms)).await?) }).await?;
    let Some(sealed) = sealed.filter(|_| now_ms() <= deadline_ms) else {
        session.close();
        let _ = o.relay.close(&created.id, &created.token).await;
        return Ok(Attempt::Renew("timed_out"));
    };
    let opened = (sealed.kind == "sealed").then_some(()).and(sealed.body.as_deref().and_then(unb64)).ok_or_else(|| ended("tampered"))?;
    let plain = session.open(&opened).map_err(|_| ended("tampered"))?;
    match pe::decode(&plain) {
        Ok(e) => Ok(Attempt::Opened(Box::new(e))),
        Err(e) if e == tr(pe::NEWER) => Err(ended("newer_version")),
        Err(_) => Err(ended("tampered")),
    }
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    pairs.iter().map(|(k, v)| format!("{}={}", crate::js::form_encode(k), crate::js::form_encode(v))).collect::<Vec<_>>().join("&").into_bytes()
}

async fn post_form(url: &str, pairs: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let bytes = form(pairs);
    let body = crate::http::Body { content_type: "application/x-www-form-urlencoded", bytes: &bytes };
    let r = crate::http::send("POST", url, 1024 * 1024, None, Some(&body)).await.map_err(|e| e.0)?;
    Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(json!({}))))
}

fn endpoint(issuer: &str, path: &str) -> String {
    format!("{}/protocol/openid-connect/{path}", issuer.trim_end_matches('/'))
}

async fn sign_in(o: &mut Options, cur: &mut Current, account: &Account, from: &str) -> Result<Tokens, Stop> {
    let session = cur.session.as_mut().ok_or_else(|| ended("tampered"))?;
    (o.on_state)(&State::SigningIn { username: account.username.clone(), from: from.into() });
    let mut raw = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut raw);
    let verifier = b64(&raw);
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let nonce = session.keycloak_nonce.clone();
    let (status, auth) = post_form(&endpoint(&account.issuer, "auth/device"), &[
        ("client_id", &account.client_id), ("scope", OIDC_SCOPE), ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("nonce", &nonce),
    ]).await.map_err(|_| ended("sign_in_failed"))?;
    let text = |k: &str| auth.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let secs = |k: &str| auth.get(k).and_then(Value::as_f64).filter(|v| *v > 0.0);
    let (device_code, user_code) = (text("device_code"), text("user_code"));
    if status != 200 || device_code.is_empty() || user_code.is_empty() {
        return Err(ended("sign_in_failed"));
    }
    let body = seal_json(session, &json!({ "t": "user_code", "userCode": user_code }))?;
    o.relay.post(&cur.mailbox.id, &cur.mailbox.token, json!({ "type": "sealed", "body": body })).await?;

    let mut interval = secs("interval").unwrap_or(5.0) * 1000.0;
    let until = now_ms() + (secs("expires_in").unwrap_or(300.0) * 1000.0) as i64;
    while now_ms() < until {
        let wait = std::time::Duration::from_millis(interval as u64);
        let mailbox = &mut cur.mailbox;
        let relay = &o.relay;
        let heard = or_stop(&mut o.stop, async {
            tokio::select! {
                m = mailbox.next(relay, None) => Some(m.map(|_| ()).map_err(Stop::from).and(Err(ended("tampered")))),
                _ = tokio::time::sleep(wait) => None,
            }
            .unwrap_or(Ok(()))
        })
        .await;
        heard?;
        let polled = post_form(&endpoint(&account.issuer, "token"), &[
            ("grant_type", DEVICE_GRANT), ("client_id", &account.client_id), ("device_code", &device_code), ("code_verifier", &verifier),
        ]).await;
        let Ok((status, reply)) = polled else { continue };
        let t = |k: &str| reply.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        if status == 200 {
            let (Some(id_token), Some(access_token)) = (t("id_token"), t("access_token")) else { return Err(ended("access_denied")) };
            let tokens = Tokens { id_token, access_token, refresh_token: t("refresh_token"), expires_in: reply.get("expires_in").and_then(Value::as_f64) };
            return check_id_token(tokens, account, &nonce);
        }
        match reply.get("error").and_then(Value::as_str) {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += 5000.0,
            Some("expired_token") => return Err(ended("expired_token")),
            _ if status >= 500 => {}
            _ => return Err(ended("access_denied")),
        }
    }
    Err(ended("sign_in_failed"))
}

// The Electron handover's sign-in: the same device grant, approved over a pipe instead of a relay.
pub async fn device_sign_in(account: &Account, on_code: impl FnOnce(&str, &str)) -> Result<Tokens, String> {
    let mut raw = [0u8; 48];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut raw);
    let (verifier, nonce) = (b64(&raw[..32]), b64(&raw[32..]));
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let failed = |_| "sign_in_failed".to_string();
    let (status, auth) = post_form(&endpoint(&account.issuer, "auth/device"), &[
        ("client_id", &account.client_id), ("scope", OIDC_SCOPE), ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("nonce", &nonce),
    ]).await.map_err(failed)?;
    let text = |k: &str| auth.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let secs = |k: &str| auth.get(k).and_then(Value::as_f64).filter(|v| *v > 0.0);
    let (device_code, user_code) = (text("device_code"), text("user_code"));
    if status != 200 || device_code.is_empty() || user_code.is_empty() {
        return Err("sign_in_failed".into());
    }
    on_code(&user_code, &nonce);
    let mut interval = secs("interval").unwrap_or(5.0) * 1000.0;
    let until = now_ms() + (secs("expires_in").unwrap_or(300.0) * 1000.0) as i64;
    while now_ms() < until {
        tokio::time::sleep(std::time::Duration::from_millis(interval as u64)).await;
        let polled = post_form(&endpoint(&account.issuer, "token"), &[
            ("grant_type", DEVICE_GRANT), ("client_id", &account.client_id), ("device_code", &device_code), ("code_verifier", &verifier),
        ]).await;
        let Ok((status, reply)) = polled else { continue };
        let t = |k: &str| reply.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        if status == 200 {
            let (Some(id_token), Some(access_token)) = (t("id_token"), t("access_token")) else { return Err("sign_in_failed".into()) };
            let tokens = Tokens { id_token, access_token, refresh_token: t("refresh_token"), expires_in: reply.get("expires_in").and_then(Value::as_f64) };
            return check_id_token(tokens, account, &nonce).map_err(|_| "sign_in_failed".into());
        }
        match reply.get("error").and_then(Value::as_str) {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += 5000.0,
            _ if status >= 500 => {}
            _ => return Err("sign_in_failed".into()),
        }
    }
    Err("timeout".into())
}

fn check_id_token(tokens: Tokens, account: &Account, nonce: &str) -> Result<Tokens, Stop> {
    let claims = crate::oidc::claims(&tokens.id_token).ok_or_else(|| ended("sign_in_failed"))?;
    let aud_has = match &claims["aud"] {
        Value::Array(a) => a.iter().any(|v| v.as_str() == Some(&account.client_id)),
        v => v.as_str() == Some(&account.client_id),
    };
    if claims["nonce"].as_str() != Some(nonce) || claims["iss"].as_str() != Some(&account.issuer) || !aud_has {
        return Err(ended("tampered"));
    }
    if claims["sub"].as_str() != Some(&account.sub) {
        return Err(ended("wrong_account"));
    }
    Ok(tokens)
}

pub async fn run(mut o: Options) -> State {
    let mut current: Option<Current> = None;
    let outcome = run_inner(&mut o, &mut current).await;
    let last = match outcome {
        Ok(from) => State::Done { from },
        Err(stop) => State::Ended { reason: reason_for(&stop) },
    };
    if let Some(cur) = current.as_mut() {
        if let Some(s) = cur.session.as_mut() {
            s.close();
        }
        let _ = o.relay.close(&cur.mailbox.id, &cur.mailbox.token).await;
    }
    (o.on_state)(&last);
    last
}

async fn run_inner(o: &mut Options, current: &mut Option<Current>) -> Result<String, Stop> {
    let mut outcome = attempt(o, current, None).await?;
    let envelope = loop {
        match outcome {
            Attempt::Opened(e) => break e,
            Attempt::Renew(why) => outcome = attempt(o, current, Some(why)).await?,
        }
    };
    // Nothing from the envelope is kept until this device's user has matched the pictures too.
    let matched = &mut o.matched;
    or_stop(&mut o.stop, async { matched.recv().await.ok_or_else(|| ended("cancelled")) }).await?;
    let cur = current.as_mut().ok_or_else(|| ended("relay_error"))?;
    let tokens = match &envelope.account {
        Some(account) => Some(sign_in(o, cur, account, &envelope.from).await?),
        None => None,
    };
    // Asked after the sign-in, which the other device waits only a minute for. The tokens are used at commit, so the question waits less than half their life.
    if o.other_identity.as_ref().is_some_and(|other| other(&envelope)) {
        while o.matched.try_recv().is_ok() {}
        let life_ms = tokens.as_ref().and_then(|t| t.expires_in).map_or(o.approval_ms, |s| (s * 500.0) as i64);
        let deadline_ms = now_ms() + o.approval_ms.min(life_ms);
        (o.on_state)(&State::OtherIdentity { from: envelope.from.clone(), deadline_ms });
        or_stop(&mut o.stop, answer(&mut o.matched, cur.mailbox.next(&o.relay, Some(deadline_ms)))).await?;
    }
    let commit = std::mem::replace(&mut o.commit, Box::new(|_, _| Ok(())));
    commit(&envelope, tokens.as_ref()).map_err(|_| ended("tampered"))?;
    let mut needs = o.history.take();
    let mut receiver = match (&needs, &envelope.history) {
        (Some(n), Some(pe::History { key, manifest, host: Some(host), transfer: Some(transfer) })) => {
            let mut r = crate::pairing_history::Receiver::new((n.store_for)(host, transfer), key.clone());
            r.list_manifest(manifest).map_err(|_| ended("tampered"))?;
            Some(r)
        }
        _ => None,
    };
    (o.on_state)(&State::Joining { servers: envelope.servers.clone(), from: envelope.from.clone() });

    let (_, ready) = tokio::sync::oneshot::channel();
    let ready_rx = std::mem::replace(&mut o.ready, ready);
    let devices = or_stop(&mut o.stop, async { ready_rx.await.map_err(|_| ended("cancelled")) }).await?;
    let session = cur.session.as_mut().ok_or_else(|| ended("tampered"))?;
    let list: Vec<Value> = devices.iter().map(|d| json!({ "host": d.host, "deviceId": d.device_id })).collect();
    let body = seal_json(session, &json!({ "t": "ready", "devices": list }))?;
    o.relay.post(&cur.mailbox.id, &cur.mailbox.token, json!({ "type": "sealed", "body": body })).await?;
    (o.on_state)(&State::Linked { from: envelope.from.clone() });

    loop {
        if let (Some(r), Some(n)) = (receiver.as_mut(), needs.as_mut()) {
            if !r.idle() {
                r.fetch_one(&mut *n.sink).await.map_err(|_| ended("history_failed"))?;
                (n.on_progress)(&r.progress);
                continue;
            }
            if r.final_seen {
                r.progress.complete = true;
                (n.on_progress)(&r.progress);
                return Ok(envelope.from.clone());
            }
        }
        let next = or_stop(&mut o.stop, async { Ok(cur.mailbox.next(&o.relay, None).await?) }).await;
        match next {
            Ok(message) => {
                let session = cur.session.as_mut().ok_or_else(|| ended("tampered"))?;
                let body = open_json(session, message.as_ref(), Some("history"))?;
                match receiver.as_mut() {
                    Some(r) => r.list(&body).map_err(|_| ended("tampered"))?,
                    None if body["final"] == json!(true) => return Ok(envelope.from.clone()),
                    None => {}
                }
            }
            Err(e) if matches!(reason_for(&e).as_str(), "cancelled_by_other" | "expired") => {
                if let (Some(r), Some(n)) = (receiver.as_mut(), needs.as_ref()) {
                    r.abandon();
                    (n.on_progress)(&r.progress);
                }
                return Ok(envelope.from.clone());
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(claims: Value) -> String {
        format!("h.{}.s", b64(claims.to_string().as_bytes()))
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore]
    async fn links_through_a_relay() {
        let origin = std::env::var("RELAY").unwrap();
        let code_file = std::env::var("CODE_FILE").unwrap();
        let (ready_tx, ready) = oneshot::channel();
        let ready_tx = std::sync::Mutex::new(Some(ready_tx));
        let (_stop_tx, stop) = watch::channel(None);
        let (match_tx, matched) = mpsc::unbounded_channel();
        let o = Options {
            relay: Relay::new(&origin),
            device: DeviceInfo { name: "Mac".into(), app: "Gryt desktop".into(), platform: "macOS".into() },
            relay_origin: None,
            approval_ms: APPROVAL_MS,
            commit: Box::new(|e, t| {
                println!("N commit from={} servers={:?} tokens={}", e.from, e.servers.iter().map(|s| &s.host).collect::<Vec<_>>(), t.is_some());
                Ok(())
            }),
            other_identity: None,
            on_state: Box::new(move |s| {
                println!("N {s:?}");
                match s {
                    State::Showing { code, .. } => std::fs::write(&code_file, code).unwrap(),
                    State::Comparing { .. } => match_tx.send(()).unwrap(),
                    State::Joining { .. } => {
                        let devices = vec![ServerDevice { host: "127.0.0.1:5013".into(), device_id: "dev-n".into() }];
                        let _ = ready_tx.lock().unwrap().take().unwrap().send(devices);
                    }
                    _ => {}
                }
            }),
            stop,
            ready,
            history: None,
            matched,
        };
        assert!(matches!(run(o).await, State::Done { .. }));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_other_identity_question_ends_on_cancel_silence_a_message_or_a_closed_relay() {
        let (tx, mut matched) = mpsc::unbounded_channel();
        let never = || std::future::pending::<Result<Option<Message>, RelayError>>();
        let (stop_tx, mut stop) = watch::channel(None);
        stop_tx.send(Some("cancelled")).unwrap();
        assert_eq!(or_stop(&mut stop, answer(&mut matched, never())).await.map_err(|e| reason_for(&e)), Err("cancelled".into()));
        assert_eq!(answer(&mut matched, async { Ok(None) }).await.map_err(|e| reason_for(&e)), Err("not_answered".into()));
        let closed = RelayError { status: 410, code: "expired".into() };
        assert_eq!(answer(&mut matched, async { Err(closed) }).await.map_err(|e| reason_for(&e)), Err("expired".into()));
        let message = Message { seq: 1, kind: "sealed".into(), pk_a: None, pk_n: None, body: None };
        assert_eq!(answer(&mut matched, async { Ok(Some(message)) }).await.map_err(|e| reason_for(&e)), Err("tampered".into()));
        tx.send(()).unwrap();
        assert!(answer(&mut matched, never()).await.is_ok());
        drop(tx);
        assert_eq!(answer(&mut matched, never()).await.map_err(|e| reason_for(&e)), Err("cancelled".into()));
    }

    #[test]
    fn the_id_token_has_to_be_for_this_link_and_account() {
        let account = Account { issuer: "https://auth.example/realms/gryt".into(), client_id: "gryt-web".into(), identity_url: "https://id.example".into(), sub: "u1".into(), username: "wren".into() };
        let tokens = |c: Value| Tokens { id_token: token(c), access_token: "a".into(), refresh_token: None, expires_in: None };
        let good = json!({ "nonce": "n", "iss": account.issuer, "aud": ["x", "gryt-web"], "sub": "u1" });
        assert!(check_id_token(tokens(good.clone()), &account, "n").is_ok());
        assert_eq!(check_id_token(tokens(good.clone()), &account, "other"), Err(ended("tampered")));
        let mut other = good.clone();
        other["sub"] = json!("u2");
        assert_eq!(check_id_token(tokens(other), &account, "n"), Err(ended("wrong_account")));
        let mut aud = good;
        aud["aud"] = json!("someone-else");
        assert_eq!(check_id_token(tokens(aud), &account, "n"), Err(ended("tampered")));
    }
}
