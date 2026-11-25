//! `approver.ts` from `@gryt/core`: the side that already has the identity. It claims the
//! session by QR or code, shows the new device and the emoji, and on Approve seals the envelope,
//! approves the new device's sign-in, and hands its devices to the app to add to each DM.
//! History chunks come in a later change.

use std::future::Future;
use std::pin::Pin;

use serde_json::{json, Value};
use tokio::sync::{oneshot, watch};

use crate::pairing_crypto::{self as pc, PairingKey, Session};
use crate::pairing::HistoryProgress;
use crate::pairing_envelope::{self as pe, Envelope};
use crate::pairing_history::{Sender, ServerStore};
use crate::pairing_new_device::{DeviceInfo, ServerDevice};
use crate::pairing_relay::{b64, ended, now_ms, open_json, reason_for, unb64, ClaimBy, Mailbox, Relay, Stop};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Claiming,
    Waiting,
    Confirming { device: DeviceInfo, location: Option<String>, your_location: Option<String>, emoji: [(&'static str, &'static str); 4], deadline_ms: i64 },
    SigningIn { device: DeviceInfo },
    /// No extension on this Keycloak: the app opens Keycloak's own device page for the same code.
    Browser { device: DeviceInfo, url: String },
    WaitingReady { device: DeviceInfo },
    /// The new device is on each server; the app adds it to every DM there.
    Adding { device: DeviceInfo, devices: Vec<ServerDevice> },
    /// N is in every DM; the older messages are still going.
    Sending { device: DeviceInfo },
    Done { device: DeviceInfo },
    Ended { reason: String },
}

pub enum Claim {
    Qr(String),
    Code(String),
}

pub struct Approval {
    pub envelope: Envelope,
    /// A fresh access token for the extension, which refuses one over 60 seconds old.
    pub access_token: Option<Box<dyn FnOnce() -> BoxFuture<Option<String>> + Send>>,
}

/// This device's archive, for the history a new device gets.
pub struct HistorySource {
    /// Every DM message on the servers here, as records under each server's scope.
    pub records: Box<dyn FnOnce() -> BoxFuture<Vec<crate::history_chunks::Record>> + Send>,
    /// `chooseHistoryServer`: a server both devices are on that holds it, and its store.
    pub choose: Box<dyn FnOnce(Vec<crate::pairing_envelope::Server>) -> BoxFuture<Option<(String, ServerStore)>> + Send>,
    pub on_progress: Box<dyn Fn(&HistoryProgress) + Send + Sync>,
    /// Starts noting every MLS message archived here, then reads where each group is. Noting
    /// starts first, so nothing lands between the two unseen.
    pub positions: Box<dyn FnOnce() -> BoxFuture<crate::pairing_history::Snap> + Send>,
    /// What's been noted since the last call.
    pub noted: Box<dyn Fn() -> Vec<crate::pairing_history::Noted> + Send + Sync>,
}

/// `HISTORY_LATE_WINDOW_MS`: how long after the adds old-epoch messages are still collected.
const LATE_WINDOW_MS: u64 = 60_000;

pub struct Options {
    pub relay: Relay,
    /// A's own relay origin. A QR naming any other is refused.
    pub relay_origin: String,
    pub claim: Claim,
    pub approval_ms: i64,
    pub on_state: Box<dyn Fn(&State) + Send + Sync>,
    /// Set to "cancelled" (Deny, Cancel) or "mismatch" to stop.
    pub stop: watch::Receiver<Option<&'static str>>,
    pub approve: oneshot::Receiver<Approval>,
    /// Adds N's device on each server to every DM there, and says where it went into each.
    pub add: Box<dyn FnOnce(Vec<ServerDevice>) -> BoxFuture<crate::pairing_history::Added> + Send>,
    /// Without it, no history goes across.
    pub history: Option<HistorySource>,
}

/// auth#46's codes that get a named reason; anything else is `approve:<code>`.
fn approve_reason(code: &str) -> String {
    match code {
        "code_used" => "code_used",
        "unknown_code" | "expired_code" | "code_not_pending" => "code_expired",
        "required_actions" => "required_actions",
        "stale_token" => "stale_token",
        "rate_limited" => "rate_limited",
        other => return format!("approve:{other}"),
    }
    .into()
}

async fn or_stop<T>(stop: &mut watch::Receiver<Option<&'static str>>, f: impl Future<Output = Result<T, Stop>>) -> Result<T, Stop> {
    if let Some(r) = *stop.borrow() {
        return Err(ended(r));
    }
    tokio::select! {
        r = f => r,
        r = stop.wait_for(Option::is_some) => Err(ended(r.ok().and_then(|r| *r).unwrap_or("cancelled"))),
    }
}

/// The extension's approve call: true when it took the code, false when there's no extension.
async fn approve_extension(issuer: &str, user_code: &str, binding: &str, token: &str) -> Result<bool, Stop> {
    let url = format!("{}/gryt-pairing/approve", issuer.trim_end_matches('/'));
    let body = json!({ "user_code": user_code, "binding": binding }).to_string().into_bytes();
    let r = crate::http::send("POST", &url, 64 * 1024, Some(token), Some(&crate::http::Body::json(&body))).await.map_err(|_| ended("approve:network"))?;
    match r.status {
        204 => Ok(true),
        404 => Ok(false),
        status => {
            let code = serde_json::from_slice::<Value>(&r.body).ok().and_then(|v| v["error"].as_str().map(str::to_string)).unwrap_or(status.to_string());
            Err(Stop::Ended(approve_reason(&code)))
        }
    }
}

struct Live {
    mailbox: Mailbox,
    session: Option<Session>,
    /// History went across: N closes the session once it has every chunk.
    sent_history: bool,
}

pub async fn run(mut o: Options) -> State {
    let mut live: Option<Live> = None;
    let outcome = run_inner(&mut o, &mut live).await;
    let last = match outcome {
        Ok(device) => State::Done { device },
        Err(stop) => State::Ended { reason: reason_for(&stop) },
    };
    if let Some(l) = live.as_mut() {
        if let Some(s) = l.session.as_mut() {
            s.close();
        }
        if !(l.sent_history && matches!(last, State::Done { .. })) {
            let _ = o.relay.close(&l.mailbox.id, &l.mailbox.token).await;
        }
    }
    (o.on_state)(&last);
    last
}

async fn run_inner(o: &mut Options, live: &mut Option<Live>) -> Result<DeviceInfo, Stop> {
    let (by, scanned) = match &o.claim {
        Claim::Qr(text) => {
            let qr = pc::parse_qr(text).map_err(|r| ended(if r == pc::QrRefusal::NewerVersion { "newer_version" } else { "not_pairing" }))?;
            let ours = o.relay_origin.to_lowercase().trim_end_matches('/').to_string();
            if qr.relay_origin.as_ref().is_some_and(|r| *r != ours) {
                return Err(ended("wrong_relay"));
            }
            (pc::crockford_encode(&qr.session_id), Some(qr.public_key))
        }
        Claim::Code(text) => (pc::parse_code(text).ok_or_else(|| ended("unknown_code"))?, None),
    };
    let by_id = matches!(o.claim, Claim::Qr(_));
    (o.on_state)(&State::Claiming);
    let mut key = PairingKey::new();
    let pk_a = b64(&key.public);
    let relay = &o.relay;
    let claimed = or_stop(&mut o.stop, async { Ok(relay.claim(if by_id { ClaimBy::Id(&by) } else { ClaimBy::Code(&by) }, &pk_a).await?) }).await?;
    let l = live.insert(Live { mailbox: Mailbox::new(&claimed.id, &claimed.token), session: None, sent_history: false });
    let session_id = pc::crockford_decode(&claimed.id, pc::SESSION_ID_BYTES);
    (o.on_state)(&State::Waiting);

    let reveal = or_stop(&mut o.stop, async { Ok(l.mailbox.next(relay, Some(now_ms() + o.approval_ms)).await?) }).await?.ok_or_else(|| ended("timed_out"))?;
    let (Some(session_id), "reveal", Some(pk_n)) = (session_id, reveal.kind.as_str(), reveal.pk_n.as_deref().and_then(unb64)) else { return Err(ended("tampered")) };
    let pk_n: [u8; 32] = pk_n.try_into().map_err(|_| ended("tampered"))?;
    let commit = unb64(&claimed.commit).ok_or_else(|| ended("tampered"))?;
    let session = l.session.insert(pc::start_approver(&mut key, &session_id, &commit, &pk_n, scanned.as_deref()).map_err(|_| ended("tampered"))?);

    let hello = or_stop(&mut o.stop, async { Ok(l.mailbox.next(relay, Some(now_ms() + o.approval_ms)).await?) }).await?;
    let hello = open_json(session, hello.as_ref(), Some("hello"))?;
    let text = |k: &str| hello[k].as_str().map(|s| s.chars().take(100).collect()).unwrap_or_default();
    let device = DeviceInfo { name: text("name"), app: text("app"), platform: text("platform") };
    let deadline_ms = now_ms() + o.approval_ms;
    (o.on_state)(&State::Confirming { device: device.clone(), location: claimed.location.clone(), your_location: claimed.your_location.clone(), emoji: session.emoji, deadline_ms });

    // N sends nothing more until A approves, so a message or a close here means something's off.
    let (_, gone) = oneshot::channel();
    let approve_rx = std::mem::replace(&mut o.approve, gone);
    let mailbox = &mut l.mailbox;
    let approval = or_stop(&mut o.stop, async {
        tokio::select! {
            a = approve_rx => a.map_err(|_| ended("cancelled")),
            m = mailbox.next(relay, Some(deadline_ms)) => match m {
                Ok(Some(_)) => Err(ended("tampered")),
                Ok(None) => Err(ended("timed_out")),
                // N's clock started a moment before ours, so its timeout close can land just before ours fires.
                Err(e) => {
                    let stop = Stop::Relay(e);
                    Err(if reason_for(&stop) == "cancelled_by_other" && now_ms() >= deadline_ms - 5000 { ended("timed_out") } else { stop })
                }
            },
        }
    })
    .await?;
    if now_ms() > deadline_ms {
        return Err(ended("timed_out"));
    }

    let Approval { mut envelope, access_token } = approval;
    if envelope.account.is_some() && access_token.is_none() {
        return Err(ended("cancelled"));
    }
    (o.on_state)(&if envelope.account.is_some() { State::SigningIn { device: device.clone() } } else { State::WaitingReady { device: device.clone() } });
    // History up to the envelope's budget goes in it; the rest is listed after N is ready.
    let mut history: Option<(Sender, Box<dyn Fn(&HistoryProgress) + Send + Sync>, _, crate::pairing_history::Snap)> = None;
    if let Some(h) = o.history.take() {
        if let Some((host, store)) = (h.choose)(envelope.servers.clone()).await {
            let snap = (h.positions)().await;
            let records = (h.records)().await;
            if let Ok(mut sender) = Sender::new(store, &records) {
                let budget = std::time::Instant::now() + std::time::Duration::from_millis(5_000.min((deadline_ms - now_ms() - 10_000).max(0)) as u64);
                if let Ok(manifest) = sender.for_envelope(budget).await {
                    (h.on_progress)(&sender.progress);
                    envelope.history = Some(pe::History { key: sender.key.to_vec(), manifest, host: Some(host), transfer: Some(sender.store.transfer.clone()) });
                    history = Some((sender, h.on_progress, h.noted, snap));
                }
            }
        }
    }
    let sealed = session.seal(&pe::encode(&envelope).map_err(|_| ended("tampered"))?).map_err(|_| ended("tampered"))?;
    relay.post(&l.mailbox.id, &l.mailbox.token, json!({ "type": "sealed", "body": b64(&sealed) })).await?;

    if let (Some(account), Some(token)) = (&envelope.account, access_token) {
        let message = or_stop(&mut o.stop, async { Ok(l.mailbox.next(relay, Some(now_ms() + o.approval_ms)).await?) }).await?.ok_or_else(|| ended("timed_out"))?;
        let user_code = open_json(session, Some(&message), Some("user_code"))?["userCode"].as_str().unwrap_or_default().to_string();
        let token = token().await.ok_or_else(|| ended("stale_token"))?;
        if !approve_extension(&account.issuer, &user_code, &session.keycloak_nonce, &token).await? {
            let url = format!("{}/device?user_code={}", account.issuer.trim_end_matches('/'), crate::js::form_encode(&user_code));
            (o.on_state)(&State::Browser { device: device.clone(), url });
        } else {
            (o.on_state)(&State::WaitingReady { device: device.clone() });
        }
    }

    let ready = or_stop(&mut o.stop, async { Ok(l.mailbox.next(relay, None).await?) }).await?;
    let ready = open_json(session, ready.as_ref(), Some("ready"))?;
    let devices: Vec<ServerDevice> = ready["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| Some(ServerDevice { host: d["host"].as_str()?.into(), device_id: d["deviceId"].as_str()?.into() }))
        .collect();
    (o.on_state)(&State::Adding { device: device.clone(), devices: devices.clone() });
    let add = std::mem::replace(&mut o.add, Box::new(|_| Box::pin(async { Default::default() })));
    let added = add(devices).await;
    if let Some((mut sender, on_progress, noted, snap)) = history {
        (o.on_state)(&State::Sending { device: device.clone() });
        let mut finished = false;
        // The tail so far, then after the late window the last of it, which ends the transfer.
        for last in [false, true] {
            if last && added.values().any(|g| !g.is_empty()) {
                or_stop(&mut o.stop, async {
                    tokio::time::sleep(std::time::Duration::from_millis(LATE_WINDOW_MS)).await;
                    Ok(())
                })
                .await?;
            }
            sender.add_tail(&crate::pairing_history::tail(noted(), &snap, &added)).map_err(|_| ended("approve:history_tail"))?;
            sender.hold = !last;
            while let Some(message) = sender.next_message(&mut finished).await.map_err(|e| Stop::Ended(format!("approve:history_{e:?}")))? {
                let body = crate::pairing_relay::seal_json(session, &message)?;
                relay.post(&l.mailbox.id, &l.mailbox.token, json!({ "type": "sealed", "body": body })).await?;
                on_progress(&sender.progress);
            }
        }
        l.sent_history = true;
    }
    Ok(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pairing_new_device::APPROVAL_MS;

    #[test]
    fn approve_errors_read_as_grytss_do() {
        assert_eq!(approve_reason("unknown_code"), "code_expired");
        assert_eq!(approve_reason("code_not_pending"), "code_expired");
        assert_eq!(approve_reason("stale_token"), "stale_token");
        assert_eq!(approve_reason("weird"), "approve:weird");
    }

    /// Against a running relay and Gryt's new device: `RELAY=… CODE_FILE=… cargo test -- --ignored`.
    #[tokio::test(flavor = "current_thread")]
    #[ignore]
    async fn approves_through_a_relay() {
        let origin = std::env::var("RELAY").unwrap();
        let code_file = std::env::var("CODE_FILE").unwrap();
        let code = loop {
            if let Ok(c) = std::fs::read_to_string(&code_file) {
                break c;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        };
        let (approve_tx, approve) = oneshot::channel();
        let approve_tx = std::sync::Mutex::new(Some(approve_tx));
        let (_stop_tx, stop) = watch::channel(None);
        let envelope = pe::decode(br#"{"v":1,"seed":"AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA","keys":[],"servers":[{"host":"127.0.0.1:5013","name":"Test","scope":"s1"}],"pins":{},"from":"Rust A"}"#).unwrap();
        let envelope = std::sync::Mutex::new(Some(envelope));
        let o = Options {
            relay: Relay::new(&origin),
            relay_origin: origin.clone(),
            claim: Claim::Code(code.trim().into()),
            approval_ms: APPROVAL_MS,
            on_state: Box::new(move |s| {
                println!("A {s:?}");
                if matches!(s, State::Confirming { .. }) {
                    let envelope = envelope.lock().unwrap().take().unwrap();
                    let _ = approve_tx.lock().unwrap().take().unwrap().send(Approval { envelope, access_token: None });
                }
            }),
            stop,
            approve,
            add: Box::new(|devices| {
                Box::pin(async move {
                    println!("A add {devices:?}");
                    Default::default()
                })
            }),
            history: None,
        };
        assert!(matches!(run(o).await, State::Done { .. }));
    }
}
