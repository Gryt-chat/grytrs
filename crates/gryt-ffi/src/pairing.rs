use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use gryt_core::pairing_approver::{self as pa, Approval, Claim};
use gryt_core::pairing_envelope::{self as pe, Envelope, Server};
use gryt_core::pairing_new_device::{self as pn, DeviceInfo, ServerDevice, Tokens};
use gryt_core::pairing_relay::{b64, unb64, Relay};
use gryt_session::mls_dm::Input;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, watch};

use crate::{push, Events};

const COMMIT_WAIT: Duration = Duration::from_secs(60);

static DRIVERS: Mutex<Option<HashMap<String, UnboundedSender<Input>>>> = Mutex::new(None);

pub fn register(host: &str, mls: &UnboundedSender<Input>) {
    DRIVERS.lock().expect("drivers").get_or_insert_default().insert(host.into(), mls.clone());
}

pub fn unregister(host: &str, mls: &UnboundedSender<Input>) {
    if let Some(drivers) = DRIVERS.lock().expect("drivers").as_mut()
        && drivers.get(host).is_some_and(|d| d.same_channel(mls))
    {
        drivers.remove(host);
    }
}

fn driver(host: &str) -> Option<UnboundedSender<Input>> {
    DRIVERS.lock().expect("drivers").as_ref()?.get(host).cloned()
}

struct NewDevice {
    stop: watch::Sender<Option<&'static str>>,
    ready: Option<oneshot::Sender<Vec<ServerDevice>>>,
    committed: mpsc::Sender<Result<(), String>>,
}

struct Approving {
    stop: watch::Sender<Option<&'static str>>,
    approve: Option<oneshot::Sender<Approval>>,
}

#[derive(Default)]
pub struct Runs {
    link: Option<NewDevice>,
    approving: Option<Approving>,
}

impl Drop for Runs {
    fn drop(&mut self) {
        stop_link(self, "cancelled");
        stop_approving(self, "cancelled");
    }
}

fn stop_link(runs: &mut Runs, reason: &'static str) {
    if let Some(l) = runs.link.take() {
        let _ = l.stop.send(Some(reason));
    }
}

fn stop_approving(runs: &mut Runs, reason: &'static str) {
    if let Some(a) = runs.approving.take() {
        let _ = a.stop.send(Some(reason));
    }
}

fn reason(command: &Value) -> &'static str {
    if command["reason"] == "mismatch" { "mismatch" } else { "cancelled" }
}

fn error(message: &str) -> Option<Value> {
    Some(json!({ "type": "error", "message": message }))
}

fn emoji(e: &[(&str, &str); 4]) -> Value {
    e.iter().map(|(g, n)| json!({ "emoji": g, "name": n })).collect()
}

fn servers(list: &[Server]) -> Value {
    list.iter().map(|s| json!({ "host": s.host, "name": s.name, "scope": s.scope, "nickname": s.nickname, "scheme": s.scheme })).collect()
}

fn link_json(s: &pn::State) -> Value {
    use pn::State as S;
    let mut v = match s {
        S::Opening => json!({ "phase": "opening" }),
        S::Showing { qr, code, expires_at, renewed } => json!({ "phase": "showing", "qr": qr, "code": code, "expires_at": expires_at, "renewed": renewed }),
        S::Comparing { emoji: e, deadline_ms } => json!({ "phase": "comparing", "emoji": emoji(e), "deadline": deadline_ms }),
        S::SigningIn { username, from } => json!({ "phase": "signing_in", "username": username, "from": from }),
        S::Joining { servers: list, from } => json!({ "phase": "joining", "servers": servers(list), "from": from }),
        S::Linked { from } => json!({ "phase": "linked", "from": from }),
        S::Done { from } => json!({ "phase": "done", "from": from }),
        S::Ended { reason } => json!({ "phase": "ended", "reason": reason }),
    };
    v["type"] = json!("link");
    v
}

fn device_json(d: &DeviceInfo) -> Value {
    json!({ "name": d.name, "app": d.app, "platform": d.platform })
}

fn approve_json(s: &pa::State) -> Value {
    use pa::State as S;
    let mut v = match s {
        S::Claiming => json!({ "phase": "claiming" }),
        S::Waiting => json!({ "phase": "waiting" }),
        S::Confirming { device, location, your_location, emoji: e, deadline_ms } => {
            json!({ "phase": "confirming", "device": device_json(device), "location": location, "your_location": your_location, "emoji": emoji(e), "deadline": deadline_ms })
        }
        S::SigningIn { device } => json!({ "phase": "signing_in", "device": device_json(device) }),
        S::Browser { device, url } => json!({ "phase": "browser", "device": device_json(device), "url": url }),
        S::WaitingReady { device } => json!({ "phase": "waiting_ready", "device": device_json(device) }),
        S::Adding { device, .. } => json!({ "phase": "adding", "device": device_json(device), "done": 0, "total": 0 }),
        S::Sending { device } => json!({ "phase": "sending", "device": device_json(device) }),
        S::Done { device } => json!({ "phase": "done", "device": device_json(device) }),
        S::Ended { reason } => json!({ "phase": "ended", "reason": reason }),
    };
    v["type"] = json!("approve");
    v
}

fn text(command: &Value, key: &str) -> Option<String> {
    command.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

fn spawn(name: &str, run: impl std::future::Future<Output = ()> + Send + 'static) {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                rt.block_on(run);
            }
        })
        .expect("pairing thread");
}

fn commit_json(envelope: &Envelope, tokens: Option<&Tokens>) -> Result<Value, String> {
    let tokens = tokens.map(|t| json!({ "id_token": t.id_token, "access_token": t.access_token, "refresh_token": t.refresh_token, "expires_in": t.expires_in }));
    Ok(json!({ "type": "link_commit", "envelope": b64(&pe::encode(envelope)?), "tokens": tokens }))
}

pub fn handle(runs: &Mutex<Runs>, events: &Events, command: &Value) -> Option<Value> {
    let mut runs = runs.lock().expect("pairing runs");
    match command["type"].as_str() {
        Some("link_start") => {
            let Some(origin) = text(command, "relay") else { return error("link_start needs a relay") };
            stop_link(&mut runs, "cancelled");
            let (stop, stop_rx) = watch::channel(None);
            let (ready, ready_rx) = oneshot::channel();
            let (committed, answer) = mpsc::channel();
            runs.link = Some(NewDevice { stop, ready: Some(ready), committed });
            let device = DeviceInfo { name: text(command, "name").unwrap_or_else(|| "Phone".into()), app: text(command, "app").unwrap_or_default(), platform: text(command, "platform").unwrap_or_default() };
            let in_qr = command["qr_relay"].as_bool().unwrap_or(false).then(|| origin.clone());
            let (on_state, on_commit) = (events.clone(), events.clone());
            let o = pn::Options {
                relay: Relay::new(&origin),
                device,
                relay_origin: in_qr,
                approval_ms: pn::APPROVAL_MS,
                commit: Box::new(move |envelope, tokens| {
                    push(&on_commit, commit_json(envelope, tokens)?);
                    answer.recv_timeout(COMMIT_WAIT).map_err(|_| "the app didn't keep the link".to_string())?
                }),
                on_state: Box::new(move |s| push(&on_state, link_json(s))),
                stop: stop_rx,
                ready: ready_rx,
                history: None,
            };
            spawn("link-device", async move {
                pn::run(o).await;
            });
            None
        }
        Some("link_ready") => {
            let Some(ready) = runs.link.as_mut().and_then(|l| l.ready.take()) else { return error("no link is waiting to join") };
            let devices = command["devices"].as_array().into_iter().flatten();
            let _ = ready.send(devices.filter_map(|d| Some(ServerDevice { host: d["host"].as_str()?.into(), device_id: d["device_id"].as_str()?.into() })).collect());
            None
        }
        Some("link_committed") => {
            let Some(l) = runs.link.as_ref() else { return error("no link is running") };
            let ok = command["ok"].as_bool().unwrap_or(false);
            let _ = l.committed.send(if ok { Ok(()) } else { Err(text(command, "message").unwrap_or_default()) });
            None
        }
        Some("link_stop") => {
            stop_link(&mut runs, reason(command));
            None
        }
        Some("approve_start") => {
            let Some(origin) = text(command, "relay") else { return error("approve_start needs a relay") };
            let claim = match (text(command, "qr"), text(command, "code")) {
                (Some(qr), _) => Claim::Qr(qr),
                (None, Some(code)) => Claim::Code(code),
                _ => return error("approve_start needs a qr or a code"),
            };
            stop_approving(&mut runs, "cancelled");
            let (stop, stop_rx) = watch::channel(None);
            let (approve, approve_rx) = oneshot::channel();
            runs.approving = Some(Approving { stop, approve: Some(approve) });
            let device = Arc::new(Mutex::new(Value::Null));
            let (on_state, seen) = (events.clone(), device.clone());
            let o = pa::Options {
                relay: Relay::new(&origin),
                relay_origin: origin,
                claim,
                approval_ms: pn::APPROVAL_MS,
                on_state: Box::new(move |s| {
                    let v = approve_json(s);
                    if !v["device"].is_null() {
                        *seen.lock().expect("device") = v["device"].clone();
                    }
                    push(&on_state, v);
                }),
                stop: stop_rx,
                approve: approve_rx,
                add: adder(events.clone(), device),
                history: None,
            };
            spawn("approve-device", async move {
                pa::run(o).await;
            });
            None
        }
        Some("approve") => {
            let Some(envelope) = text(command, "envelope").and_then(|e| unb64(&e)) else { return error("approve needs an envelope in base64url") };
            let envelope = match pe::decode(&envelope) {
                Ok(e) => e,
                Err(message) => return error(&message),
            };
            let Some(tx) = runs.approving.as_mut().and_then(|a| a.approve.take()) else { return error("nothing is waiting for approval") };
            let access_token = text(command, "access_token").map(|t| Box::new(move || Box::pin(async move { Some(t) }) as pa::BoxFuture<Option<String>>) as _);
            let _ = tx.send(Approval { envelope, access_token });
            None
        }
        Some("approve_stop") => {
            stop_approving(&mut runs, reason(command));
            None
        }
        _ => None,
    }
}

fn adder(events: Events, device: Arc<Mutex<Value>>) -> Box<dyn FnOnce(Vec<ServerDevice>) -> pa::BoxFuture<Result<gryt_core::pairing_history::Added, String>> + Send> {
    Box::new(move |devices| {
        Box::pin(async move {
            let (mut done, mut total) = (0usize, 0usize);
            let mut added = gryt_core::pairing_history::Added::new();
            for dev in devices {
                let Some(tx) = driver(&dev.host) else { continue };
                let adding = |done: usize, total: usize| {
                    let device = device.lock().expect("device").clone();
                    push(&events, json!({ "type": "approve", "phase": "adding", "device": device, "host": dev.host, "device_id": dev.device_id, "done": done, "total": total }));
                };
                // Said before adding, so the app marks it as linked here before your devices change.
                adding(done, total);
                // The server lists the new device once its KeyPackages are in, which can trail its "ready".
                for tries in 0.. {
                    let (reply, answer) = oneshot::channel();
                    tx.send(Input::AddOwnDevice { device_id: dev.device_id.clone(), done: reply }).map_err(|_| "closed".to_string())?;
                    match answer.await.map_err(|_| "closed".to_string())? {
                        Ok(adds) => {
                            total += adds.len();
                            done += adds.iter().filter(|a| a.error.is_none()).count();
                            added.entry(dev.host.clone()).or_default().extend(adds.iter().filter_map(|a| Some((a.conversation_id.clone(), a.add?))));
                            adding(done, total);
                            break;
                        }
                        Err("not_own_device") if tries < 5 => tokio::time::sleep(Duration::from_secs(2)).await,
                        Err(code) => return Err(code.to_string()),
                    }
                }
            }
            Ok(added)
        })
    })
}
