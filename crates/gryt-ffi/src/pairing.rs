use gryt_core::lang::{Msg, tr};
use gryt_core::trf;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use gryt_core::pairing_approver::{self as pa, Approval, Claim};
use gryt_core::pairing_envelope::{self as pe, Envelope, Server};
use gryt_core::pairing_new_device::{self as pn, DeviceInfo, ServerDevice, Tokens};
use gryt_core::history_chunks::Record;
use gryt_core::identity_backup;
use gryt_core::pairing::HistoryProgress;
use gryt_core::pairing_history as ph;
use gryt_core::pairing_relay::{b64, unb64, Relay};
use gryt_core::pairing_steps::{Linking, Step};
use gryt_session::mls_dm::Input;
use gryt_session::storage::{imported_keys, load_peer_pins, try_load_pins, put_imported_keys, save_peer_pin_changes, seed_or_create, Storage};
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, watch};

use crate::{push, Events};

const COMMIT_WAIT: Duration = Duration::from_secs(60);

struct Joined {
    mls: UnboundedSender<Input>,
    base: Option<String>,
    token: Option<String>,
}

static DRIVERS: PerAccount<Mutex<Option<HashMap<String, Joined>>>> = PerAccount::new();

pub fn register(host: &str, mls: &UnboundedSender<Input>) {
    DRIVERS.get().lock().expect("drivers").get_or_insert_default().insert(host.into(), Joined { mls: mls.clone(), base: None, token: None });
}

pub fn unregister(host: &str, mls: &UnboundedSender<Input>) {
    if let Some(drivers) = DRIVERS.get().lock().expect("drivers").as_mut()
        && drivers.get(host).is_some_and(|d| d.mls.same_channel(mls))
    {
        drivers.remove(host);
    }
}

pub fn signed_in(host: &str, secure: bool, token: Option<&str>) {
    if let Some(j) = DRIVERS.get().lock().expect("drivers").as_mut().and_then(|d| d.get_mut(host))
        && (j.token.as_deref() != token || j.base.is_none())
    {
        j.base = Some(format!("{}://{host}", if secure { "https" } else { "http" }));
        j.token = token.map(String::from);
    }
}

fn driver(host: &str) -> Option<UnboundedSender<Input>> {
    DRIVERS.get().lock().expect("drivers").as_ref()?.get(host).map(|j| j.mls.clone())
}

fn joined() -> Vec<(String, UnboundedSender<Input>)> {
    DRIVERS.get().lock().expect("drivers").as_ref().map(|d| d.iter().map(|(h, j)| (h.clone(), j.mls.clone())).collect()).unwrap_or_default()
}

fn token_for(host: &str) -> ph::TokenFor {
    let host = host.to_string();
    Arc::new(move || DRIVERS.get().lock().expect("drivers").as_ref()?.get(&host)?.token.clone())
}

async fn ask<T: Default>(tx: &UnboundedSender<Input>, input: impl FnOnce(oneshot::Sender<T>) -> Input) -> T {
    let (done, answer) = oneshot::channel();
    if tx.send(input(done)).is_err() {
        return T::default();
    }
    answer.await.unwrap_or_default()
}

fn progress_json(kind: &str, p: &HistoryProgress) -> Value {
    json!({ "type": kind, "messages": p.messages, "total": p.total, "complete": p.complete, "oldest": p.oldest, "truncated": p.truncated, "missing": p.missing, "refused": p.refused })
}

// Where the link has come, sent to the app as a finished list whenever it moves.
#[derive(Clone)]
struct Steps {
    events: Events,
    receiving: bool,
    held: Arc<Mutex<Option<Linking>>>,
}

impl Steps {
    fn new(events: &Events, receiving: bool) -> Self {
        Steps { events: events.clone(), receiving, held: Arc::default() }
    }

    fn reach(&self, at: Step, change: impl FnOnce(&mut Linking)) {
        let mut held = self.held.lock().expect("steps");
        let l = held.get_or_insert_with(|| Linking::new(at, self.receiving));
        l.at = l.at.max(at);
        change(l);
        push(&self.events, json!({ "type": "link_steps", "rows": l.rows() }));
    }

    fn on_link(&self, s: &pn::State) {
        match s {
            pn::State::SigningIn { username, .. } => self.reach(Step::SigningIn, |l| l.account = Some(username.clone())),
            pn::State::Joining { servers, .. } => self.reach(Step::Joining, |l| l.servers = Some((0, servers.len() as u32))),
            pn::State::Linked { .. } => self.reach(Step::Chats, |_| {}),
            pn::State::Done { .. } => self.reach(Step::Done, |_| {}),
            _ => {}
        }
    }

    fn on_approve(&self, s: &pa::State) {
        match s {
            pa::State::SigningIn { .. } | pa::State::Browser { .. } => self.reach(Step::SigningIn, |_| {}),
            pa::State::WaitingReady { .. } => self.reach(Step::Joining, |_| {}),
            pa::State::Adding { .. } => self.reach(Step::Chats, |_| {}),
            pa::State::Sending { .. } => self.reach(Step::Messages, |_| {}),
            pa::State::Done { .. } => self.reach(Step::Done, |_| {}),
            _ => {}
        }
    }
}

fn note_archived(to: Option<&std::sync::mpsc::Sender<ph::Noted>>) {
    for (host, tx) in joined() {
        let _ = tx.send(Input::NoteArchived { host, to: to.cloned() });
    }
}

fn history_source(events: Events, steps: Steps) -> pa::HistorySource {
    let noted = Arc::new(Mutex::new(None::<std::sync::mpsc::Receiver<ph::Noted>>));
    let (started, taken) = (noted.clone(), noted);
    let positions = Box::new(move || {
        Box::pin(async move {
            let (to, from) = std::sync::mpsc::channel();
            *started.lock().expect("noted") = Some(from);
            note_archived(Some(&to));
            let mut snap = ph::Snap::new();
            for (host, tx) in joined() {
                let at: Vec<_> = ask(&tx, |done| Input::GroupPositions { done }).await;
                snap.insert(host, at.into_iter().map(|p| (p.conversation_id, p.seq)).collect());
            }
            snap
        }) as pa::BoxFuture<ph::Snap>
    });
    let noted = Box::new(move || taken.lock().expect("noted").as_ref().map(|r| r.try_iter().collect()).unwrap_or_default());
    let records = Box::new(|| {
        Box::pin(async move {
            let mut all = Vec::new();
            for (_, tx) in joined() {
                all.extend(ask(&tx, |done| Input::HistoryRecords { done }).await);
            }
            all
        }) as pa::BoxFuture<Vec<Record>>
    });
    let choose = Box::new(|wanted: Vec<Server>| {
        Box::pin(async move {
            for w in wanted {
                let base = DRIVERS.get().lock().expect("drivers").as_ref().and_then(|d| d.get(&w.host)).filter(|j| j.token.is_some()).and_then(|j| j.base.clone());
                let Some(base) = base else { continue };
                if ph::takes_link_history(&base).await {
                    let token = token_for(&w.host);
                    return Some((w.host, ph::ServerStore { base, transfer: ph::new_transfer(), token }));
                }
            }
            None
        }) as pa::BoxFuture<Option<(String, ph::ServerStore)>>
    });
    let on_progress = Box::new(move |p: &HistoryProgress| {
        steps.reach(Step::SigningIn, |l| l.history = Some(p.clone()));
        push(&events, progress_json("approve_history", p));
    });
    pa::HistorySource { records, choose, on_progress, positions, noted }
}

fn history_needs(events: Events, steps: Steps, schemes: Arc<Mutex<HashMap<String, String>>>, kept: mpsc::Receiver<Result<(), String>>) -> pn::HistoryNeeds {
    let store_for = Box::new(move |host: &str, transfer: &str| {
        let scheme = schemes.lock().expect("schemes").get(host).cloned().unwrap_or_else(|| "https".into());
        ph::ServerStore { base: format!("{scheme}://{host}"), transfer: transfer.into(), token: token_for(host) }
    });
    let to_app = events.clone();
    let sink = Box::new(move |records: Vec<Record>| {
        for (_, tx) in joined() {
            let (done, _) = oneshot::channel();
            let _ = tx.send(Input::HistoryPut { records: records.clone(), done });
        }
        push(&to_app, json!({ "type": "link_history", "records": records }));
        kept.recv_timeout(COMMIT_WAIT).map_err(|_| "the app didn't keep the history".to_string())?
    });
    let on_progress = Box::new(move |p: &HistoryProgress| {
        steps.reach(Step::SigningIn, |l| l.history = Some(p.clone()));
        push(&events, progress_json("link_history_progress", p));
    });
    pn::HistoryNeeds { store_for, sink, on_progress }
}

struct NewDevice {
    stop: watch::Sender<Option<&'static str>>,
    ready: Option<oneshot::Sender<Vec<ServerDevice>>>,
    committed: mpsc::Sender<Result<(), String>>,
    kept: mpsc::Sender<Result<(), String>>,
    matched: tokio::sync::mpsc::UnboundedSender<()>,
    steps: Steps,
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

fn emoji(e: &[(&str, Msg); 4]) -> Value {
    e.iter().map(|(g, n)| json!({ "emoji": g, "name": tr(*n) })).collect()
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
        S::OtherIdentity { from, deadline_ms } => json!({ "phase": "other_identity", "from": from, "deadline": deadline_ms }),
        S::Joining { servers: list, from } => json!({ "phase": "joining", "servers": servers(list), "from": from }),
        S::Linked { from } => json!({ "phase": "linked", "from": from }),
        S::Done { from } => json!({ "phase": "done", "from": from }),
        S::Ended { reason } => json!({ "phase": "ended", "reason": reason, "text": gryt_core::pairing::new_device_end_text(reason) }),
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
            json!({ "phase": "confirming", "device": device_json(device), "location": location, "your_location": your_location, "near": gryt_core::pairing::near(location.as_deref(), your_location.as_deref()), "emoji": emoji(e), "deadline": deadline_ms })
        }
        S::SigningIn { device } => json!({ "phase": "signing_in", "device": device_json(device) }),
        S::Browser { device, url } => json!({ "phase": "browser", "device": device_json(device), "url": url }),
        S::WaitingReady { device } => json!({ "phase": "waiting_ready", "device": device_json(device) }),
        S::Adding { device, .. } => json!({ "phase": "adding", "device": device_json(device), "done": 0, "total": 0 }),
        S::Sending { device } => json!({ "phase": "sending", "device": device_json(device) }),
        S::Done { device } => json!({ "phase": "done", "device": device_json(device) }),
        S::Ended { reason } => json!({ "phase": "ended", "reason": reason, "text": gryt_core::pairing::approver_end_text(reason) }),
    };
    v["type"] = json!("approve");
    v
}

fn text(command: &Value, key: &str) -> Option<String> {
    command.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

fn spawn(name: &str, run: impl std::future::Future<Output = ()> + Send + 'static) {
    let turn = turn::current();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                turn::during(turn, || rt.block_on(run));
            }
        })
        .expect("pairing thread");
}

fn commit_json(envelope: &Envelope, tokens: Option<&Tokens>) -> Result<Value, String> {
    let tokens = tokens.map(|t| json!({ "id_token": t.id_token, "access_token": t.access_token, "refresh_token": t.refresh_token, "expires_in": t.expires_in }));
    Ok(json!({ "type": "link_commit", "envelope": b64(&pe::encode(envelope)?), "tokens": tokens, "servers": servers(&envelope.servers) }))
}

fn keep(store: &dyn Storage, envelope: &Envelope, own_hosts: &[String]) -> Result<(), String> {
    let keys = identity_backup::restore(&json!({ "type": identity_backup::BACKUP_TYPE, "version": 2, "identities": envelope.keys }).to_string())?.keys;
    crate::identity::new_seed(store, &envelope.seed, envelope.servers.iter().map(|s| s.host.clone()).chain(own_hosts.iter().cloned()))?;
    put_imported_keys(store, &envelope.seed, &keys)?;
    if let Some(name) = envelope.servers.iter().find_map(|s| s.nickname.as_deref().filter(|n| !n.trim().is_empty())) {
        gryt_session::storage::set_nickname(store, name)?;
    }
    let before = load_peer_pins(store)?;
    let mut after = before.clone();
    for (scope, members) in &envelope.pins {
        for (member, pin) in members {
            if let Ok(pin) = serde_json::from_value(pin.clone()) {
                after.entry(format!("{scope} {member}")).or_insert(pin);
            }
        }
    }
    save_peer_pin_changes(store, &before, &after)?;
    gryt_session::let_in::from_link(store, &envelope.seed, envelope.servers.iter().map(|s| s.scope.as_str()), &envelope.pins);
    Ok(())
}

fn envelope_from(store: &dyn Storage, command: &Value) -> Result<Envelope, String> {
    let seed = seed_or_create(store)?.bytes;
    let pins = try_load_pins(store)?;
    let servers = command["servers"].as_array().into_iter().flatten().filter_map(|s| {
        let host = s["host"].as_str()?.to_string();
        let scope = gryt_core::seed::identity_scope_for(&host, pins.origin_key_id(&host).as_deref());
        let scheme = s["secure"].as_bool().map(|secure| if secure { "https" } else { "http" }.to_string());
        Some(Server { name: s["name"].as_str().unwrap_or(&host).to_string(), host, scope, nickname: s["nickname"].as_str().map(Into::into), scheme })
    });
    let mut peer = std::collections::BTreeMap::<String, std::collections::BTreeMap<String, Value>>::new();
    for (key, pin) in load_peer_pins(store)? {
        if let (Some((scope, member)), Ok(value)) = (key.rsplit_once(' '), serde_json::to_value(&pin)) {
            peer.entry(scope.to_string()).or_default().insert(member.to_string(), value);
        }
    }
    gryt_session::let_in::mark_for_link(store, &seed, &mut peer);
    let keys = identity_backup::parse(&identity_backup::export(None, &imported_keys(store, &seed)?, 0))?.identities;
    Ok(Envelope { seed, keys, account: gryt_session::account::for_link(store), servers: servers.collect(), pins: peer, history: None, from: text(command, "name").unwrap_or_else(|| "Phone".into()) })
}

pub fn handle(runs: &Mutex<Runs>, events: &Events, storage: Option<Arc<dyn Storage>>, command: &Value) -> Option<Value> {
    let mut runs = runs.lock().expect("pairing runs");
    match command["type"].as_str() {
        Some("link_start") => {
            let Some(origin) = text(command, "relay") else { return error("link_start needs a relay") };
            if command["anyway"] != true && storage.as_ref().is_some_and(|s| !matches!(s.seed(), Ok(None))) {
                return Some(json!({ "type": "link", "phase": "warn", "text": tr(gryt_core::pairing::LINK_WARN) }));
            }
            stop_link(&mut runs, "cancelled");
            let (stop, stop_rx) = watch::channel(None);
            let (ready, ready_rx) = oneshot::channel();
            let (committed, answer) = mpsc::channel();
            let (kept, kept_rx) = mpsc::channel();
            let (matched, matched_rx) = tokio::sync::mpsc::unbounded_channel();
            let steps = Steps::new(events, true);
            runs.link = Some(NewDevice { stop, ready: Some(ready), committed, kept, matched, steps: steps.clone() });
            let schemes = Arc::new(Mutex::new(HashMap::new()));
            let named = schemes.clone();
            let own_hosts: Vec<String> = command["hosts"].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(str::to_string)).collect();
            let device = DeviceInfo { name: text(command, "name").unwrap_or_else(|| "Phone".into()), app: text(command, "app").unwrap_or_default(), platform: text(command, "platform").unwrap_or_default() };
            let (device_name, platform) = (device.name.clone(), device.platform.clone());
            let in_qr = command["qr_relay"].as_bool().unwrap_or(false).then(|| origin.clone());
            let (on_state, on_commit, on_step) = (events.clone(), events.clone(), steps.clone());
            let o = pn::Options {
                relay: Relay::new(&origin),
                device,
                relay_origin: in_qr,
                approval_ms: pn::APPROVAL_MS,
                commit: Box::new(move |envelope, tokens| {
                    named.lock().expect("schemes").extend(envelope.servers.iter().filter_map(|s| Some((s.host.clone(), s.scheme.clone()?))));
                    push(&on_commit, json!({ "type": "link_committing" }));
                    if let Some(store) = &storage {
                        keep(&**store, envelope, &own_hosts)?;
                        // The link still counts without the account; signing in again from You fixes it.
                        if let Some(Err(message)) = tokens.map(|t| crate::account::adopt(&**store, t, envelope.account.as_ref(), &device_name, &platform)) {
                            push(&on_commit, json!({ "type": "error", "message": trf!("Linked, but this phone isn't signed in to your Gryt account: {message}", message) }));
                        }
                    }
                    push(&on_commit, commit_json(envelope, tokens)?);
                    answer.recv_timeout(COMMIT_WAIT).map_err(|_| "the app didn't keep the link".to_string())?
                }),
                other_identity: None,
                on_state: Box::new(move |s| {
                    push(&on_state, link_json(s));
                    on_step.on_link(s);
                }),
                stop: stop_rx,
                ready: ready_rx,
                history: Some(history_needs(events.clone(), steps, schemes, kept_rx)),
                matched: matched_rx,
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
        // How many of the linked servers the app is in so far.
        Some("link_joined") => {
            let Some(l) = runs.link.as_ref() else { return error("no link is running") };
            let done = command["count"].as_u64().unwrap_or(0) as u32;
            l.steps.reach(Step::Joining, |l| l.servers = l.servers.map(|(_, total)| (done.min(total), total)));
            None
        }
        Some("link_history_kept") => {
            let Some(l) = runs.link.as_ref() else { return error("no link is running") };
            let ok = command["ok"].as_bool().unwrap_or(false);
            let _ = l.kept.send(if ok { Ok(()) } else { Err(text(command, "message").unwrap_or_default()) });
            None
        }
        Some("link_committed") => {
            let Some(l) = runs.link.as_ref() else { return error("no link is running") };
            let ok = command["ok"].as_bool().unwrap_or(false);
            let _ = l.committed.send(if ok { Ok(()) } else { Err(text(command, "message").unwrap_or_default()) });
            None
        }
        Some("link_match") => {
            let Some(l) = runs.link.as_ref() else { return error("no link is running") };
            let _ = l.matched.send(());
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
            let steps = Steps::new(events, false);
            let (on_state, seen, on_step) = (events.clone(), device.clone(), steps.clone());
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
                    on_step.on_approve(s);
                }),
                stop: stop_rx,
                approve: approve_rx,
                add: adder(events.clone(), device, steps.clone()),
                history: Some(history_source(events.clone(), steps)),
            };
            spawn("approve-device", async move {
                pa::run(o).await;
                note_archived(None);
            });
            None
        }
        Some("approve") => {
            let envelope = match (text(command, "envelope"), storage.as_deref()) {
                (Some(e), _) => unb64(&e).ok_or_else(|| "approve needs an envelope in base64url".to_string()).and_then(|e| pe::decode(&e)),
                (None, Some(store)) => envelope_from(store, command),
                (None, None) => Err("approve needs an envelope, or servers on a session with storage".to_string()),
            };
            let envelope = match envelope {
                Ok(e) => e,
                Err(message) => return error(&message),
            };
            let Some(tx) = runs.approving.as_mut().and_then(|a| a.approve.take()) else { return error("nothing is waiting for approval") };
            let access_token: Option<Box<dyn FnOnce() -> pa::BoxFuture<Option<String>> + Send>> = match (text(command, "access_token"), storage.clone()) {
                (Some(t), _) => Some(Box::new(move || Box::pin(async move { Some(t) }))),
                (None, Some(store)) if envelope.account.is_some() => Some(Box::new(move || {
                    Box::pin(async move {
                        let seed = seed_or_create(&*store).ok()?.bytes;
                        Some(gryt_session::account::just_refreshed(&*store, &seed).await?.tokens.access_token)
                    })
                })),
                _ => None,
            };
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

fn adder(events: Events, device: Arc<Mutex<Value>>, steps: Steps) -> Box<dyn FnOnce(Vec<ServerDevice>) -> pa::BoxFuture<Result<gryt_core::pairing_history::Added, String>> + Send> {
    Box::new(move |devices| {
        Box::pin(async move {
            let (mut done, mut total) = (0usize, 0usize);
            let mut added = gryt_core::pairing_history::Added::new();
            for dev in devices {
                let Some(tx) = driver(&dev.host) else { continue };
                let adding = |done: usize, total: usize| {
                    let device = device.lock().expect("device").clone();
                    push(&events, json!({ "type": "approve", "phase": "adding", "device": device, "host": dev.host, "device_id": dev.device_id, "done": done, "total": total }));
                    if total > 0 {
                        steps.reach(Step::Chats, |l| l.chats = Some((done as u32, total as u32)));
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;
    use gryt_core::peer_pins::PeerPin;

    #[test]
    fn the_approvers_store_becomes_the_new_devices() {
        let approver = Memory::default();
        let imported = gryt_core::identity::Identity::generate();
        let subject = imported.subject().to_string();
        let key = gryt_core::identity_backup::Key { scope: "srv:abc".into(), host: Some("chat.example".into()), identity: imported };
        put_imported_keys(&approver, &seed_or_create(&approver).unwrap().bytes, &[key]).unwrap();
        let pin = PeerPin { thumbprint: "t".into(), dm_public_key: b64(&[7u8; 32]), person_public_key: None, first_seen_at: 1, last_seen_at: 2, compared_at: None, dm_proven_at: None, person_proven_at: None };
        save_peer_pin_changes(&approver, &Default::default(), &[("chat.example u1".to_string(), pin.clone())].into()).unwrap();
        let servers = json!([{ "host": "chat.example", "name": "Chat", "secure": true }, { "host": "lan.example:5000", "secure": false, "nickname": "Kari" }]);
        let envelope = envelope_from(&approver, &json!({ "servers": servers, "name": "Kari's phone" })).unwrap();
        assert_eq!(envelope.from, "Kari's phone");
        assert_eq!(envelope.keys.len(), 1);
        assert_eq!(envelope.servers[0].scope, gryt_core::seed::identity_scope_for("chat.example", None));
        assert_eq!((envelope.servers[1].name.as_str(), envelope.servers[1].scheme.as_deref()), ("lan.example:5000", Some("http")));
        let sent = pe::decode(&pe::encode(&envelope).unwrap()).unwrap();
        let phone = Memory::default();
        let mine = PeerPin { thumbprint: "mine".into(), ..pin.clone() };
        save_peer_pin_changes(&phone, &Default::default(), &[("chat.example u1".to_string(), mine.clone())].into()).unwrap();
        let old_state = gryt_session::mls_dm::key(&envelope.servers[0].scope, "state");
        phone.put(&old_state, b"sealed by the old seed").unwrap();
        let mut more = sent.clone();
        more.pins.get_mut("chat.example").unwrap().insert("u2".into(), serde_json::to_value(&pin).unwrap());
        let own_state = gryt_session::mls_dm::key("own.example", "state");
        phone.put(&own_state, b"sealed by the old seed").unwrap();
        keep(&phone, &more, &["own.example".to_string()]).unwrap();
        assert!(phone.get(&own_state).unwrap().is_none(), "the phone's own servers reset too");
        assert_eq!(gryt_session::storage::nickname(&phone).unwrap(), "Kari", "the name you have on your servers came along");
        assert_eq!(*phone.seed.lock().unwrap(), *approver.seed.lock().unwrap());
        let seed = phone.seed.lock().unwrap().unwrap();
        assert_eq!(gryt_session::storage::identity_for(&phone, &seed, "srv:abc").unwrap().subject(), subject, "the approver's imported key came along");
        assert!(phone.get(&old_state).unwrap().is_none());
        assert_eq!(load_peer_pins(&phone).unwrap().get("chat.example u1"), Some(&mine), "a pin the phone has stays");
        assert_eq!(load_peer_pins(&phone).unwrap().get("chat.example u2"), Some(&pin));
        assert_eq!(commit_json(&sent, None).unwrap()["servers"][1]["host"], "lan.example:5000");
        assert_eq!(link_json(&pn::State::Ended { reason: "expired".into() })["text"], gryt_core::pairing::new_device_end_text("expired"));
        assert_eq!(approve_json(&pa::State::Ended { reason: "unknown_code".into() })["text"], gryt_core::pairing::approver_end_text("unknown_code"));
    }

    #[test]
    fn a_phone_that_has_a_seed_is_warned_before_it_links() {
        let runs = Mutex::new(Runs::default());
        let events = Events::default();
        let phone = Arc::new(Memory::default());
        let start = json!({ "type": "link_start", "relay": "http://127.0.0.1:9" });
        assert_eq!(handle(&runs, &events, Some(phone.clone()), &start), None);
        stop_link(&mut runs.lock().unwrap(), "cancelled");
        seed_or_create(&*phone).unwrap();
        let warned = handle(&runs, &events, Some(phone.clone()), &start).unwrap();
        assert_eq!((warned["phase"].as_str(), warned["text"].as_str()), (Some("warn"), Some(tr(gryt_core::pairing::LINK_WARN))));
        assert!(runs.lock().unwrap().link.is_none());
        let anyway = json!({ "type": "link_start", "relay": "http://127.0.0.1:9", "anyway": true });
        assert_eq!(handle(&runs, &events, Some(phone), &anyway), None);
        assert!(runs.lock().unwrap().link.is_some());
    }

    #[test]
    fn history_reaches_the_app_and_waits_for_it_to_be_kept() {
        let events = Events::default();
        let (kept, kept_rx) = mpsc::channel();
        let schemes = Arc::new(Mutex::new(HashMap::from([("lan.example".to_string(), "http".to_string())])));
        let mut needs = history_needs(events.clone(), Steps::new(&events, true), schemes, kept_rx);
        assert_eq!((needs.store_for)("lan.example", "t1").base, "http://lan.example");
        assert_eq!((needs.store_for)("chat.example", "t1").base, "https://chat.example");
        let record = Record { scope: "s".into(), conversation_id: "dm_1".into(), message_id: "m1".into(), sent_at: 1, message: json!({ "senderId": "u", "text": "old", "attachments": {} }) };
        kept.send(Err("full".into())).unwrap();
        assert_eq!((needs.sink)(vec![record.clone()]), Err("full".into()));
        let sent = events.lock().unwrap().queue.pop_front().unwrap();
        assert_eq!(sent, json!({ "type": "link_history", "records": [{ "scope": "s", "conversationId": "dm_1", "messageId": "m1", "sentAt": 1, "message": record.message }] }));
    }
}
