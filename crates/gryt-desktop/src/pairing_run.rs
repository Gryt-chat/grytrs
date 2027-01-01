use gryt_core::lang::{Msg, tr};
use gryt_core::trf;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gryt_core::identity_backup;
use gryt_core::pairing_approver::{self as pa, Approval, Claim, State};
use gryt_core::pairing_envelope::{Account, Envelope, Server};
use gryt_core::pairing_relay::Relay;
use gryt_core::pairing_steps::Step;
use tokio::sync::{oneshot, watch};

use crate::linking::{Approver, Device};
use crate::Client;

struct Running {
    stop: watch::Sender<Option<&'static str>>,
    approve: Option<oneshot::Sender<Approval>>,
}

static APPROVING: Mutex<Option<Running>> = Mutex::new(None);

pub fn this_device() -> gryt_core::pairing_new_device::DeviceInfo {
    let (name, platform) = match std::env::consts::OS {
        "macos" => ("Mac", "macOS"),
        "windows" => ("Windows PC", "Windows"),
        "linux" => ("Linux PC", "Linux"),
        _ => ("Computer", "an unknown system"),
    };
    gryt_core::pairing_new_device::DeviceInfo { name: name.into(), app: "Gryt desktop".into(), platform: platform.into() }
}

pub fn relay_origin() -> String {
    std::env::var("GRYT_RS_PAIRING_RELAY").unwrap_or_else(|_| crate::account::identity_service())
}

fn emoji(e: &[(&'static str, Msg); 4]) -> crate::linking::Emoji {
    e.iter().map(|(g, n)| (g.to_string(), tr(*n).to_string())).collect()
}

fn device(d: &gryt_core::pairing_new_device::DeviceInfo) -> Device {
    Device { name: d.name.clone(), app: Some(d.app.clone()).filter(|s| !s.is_empty()), platform: Some(d.platform.clone()).filter(|s| !s.is_empty()) }
}

fn shown(state: &State) -> Approver {
    match state {
        State::Claiming => Approver::Claiming,
        State::Waiting => Approver::Waiting,
        State::Confirming { device: d, location, your_location, emoji: e, deadline_ms } => {
            Approver::Confirming { device: device(d), emoji: emoji(e), deadline: *deadline_ms, location: location.clone(), yours: your_location.clone(), full: Vec::new() }
        }
        State::SigningIn { device } => Approver::SigningIn(device.name.clone()),
        State::Browser { device, .. } => Approver::Browser(device.name.clone()),
        State::WaitingReady { device } => Approver::WaitingReady(device.name.clone()),
        State::Adding { device, devices } => Approver::Adding { name: device.name.clone(), done: 0, total: devices.len() as u32 },
        State::Sending { device } => Approver::Sending(device.name.clone()),
        State::Done { device } => Approver::Done { name: device.name.clone(), failed: 0 },
        State::Ended { reason } => Approver::Ended(reason.clone()),
    }
}

fn open_in_browser(url: &str) {
    if !gryt_core::links::safe_href(url) {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

// States can carry the pairing code, so the log only gets the name.
use crate::log_capture::variant;

pub fn start(c: &Client, claim: Claim) {
    stop("cancelled");
    let (stop_tx, stop_rx) = watch::channel(None);
    let (approve_tx, approve_rx) = oneshot::channel();
    *APPROVING.lock().unwrap() = Some(Running { stop: stop_tx, approve: Some(approve_tx) });
    let shared = Window(c.target.clone());
    let origin = relay_origin();
    let drivers: Vec<(String, Driver)> = c.servers.iter().filter_map(|s| Some((s.host.clone(), s.shared.lock().expect("ui state").mls.clone()?))).collect();
    let failed = Arc::new(AtomicUsize::new(0));
    let add = adder(drivers.clone(), shared.clone(), failed.clone());
    let servers: Vec<(String, Arc<Mutex<crate::Shared>>)> = c.servers.iter().map(|s| (s.host.clone(), s.shared.clone())).collect();
    let history = Some(history_source(drivers.clone(), servers, shared.clone()));
    let held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    std::thread::Builder::new()
        .name("approve-device".into())
        .spawn(move || {
            let set = {
                let shared = shared.clone();
                move |s: &State| {
                    println!("pairing  approver {}", variant(s));
                    let in_flight = matches!(s, State::SigningIn { .. } | State::Browser { .. } | State::WaitingReady { .. } | State::Adding { .. } | State::Sending { .. });
                    let over = matches!(s, State::Done { .. } | State::Ended { .. });
                    if in_flight && !held.swap(true, Ordering::Relaxed) {
                        crate::linked_devices::HELD.fetch_add(1, Ordering::Relaxed);
                    }
                    if over && held.swap(false, Ordering::Relaxed) && crate::linked_devices::HELD.fetch_sub(1, Ordering::Relaxed) == 1 {
                        for (_, tx) in &drivers {
                            let _ = tx.send(crate::mls_desktop::Job::CheckOwnDevices);
                        }
                    }
                    if let State::Browser { url, .. } = s {
                        open_in_browser(url);
                    }
                    let mut shown = shown(s);
                    if let Approver::Done { failed: f, .. } = &mut shown {
                        *f = failed.load(Ordering::Relaxed);
                    }
                    let on = shared.now();
                    let mut st = on.lock().expect("ui state");
                    match s {
                        State::SigningIn { .. } | State::Browser { .. } => st.linking.reach(Step::SigningIn, |_| {}),
                        State::WaitingReady { .. } => st.linking.reach(Step::Joining, |_| {}),
                        State::Adding { .. } => st.linking.reach(Step::Chats, |_| {}),
                        State::Sending { .. } => st.linking.reach(Step::Messages, |_| {}),
                        State::Done { .. } => st.linking.reach(Step::Done, |_| {}),
                        State::Ended { .. } => crate::linking::over(),
                        _ => st.linking.steps = None,
                    }
                    if !(matches!(s, State::Adding { .. }) && matches!(st.linking.approve, Some(Approver::Adding { total, .. }) if total > 0)) {
                        st.linking.approve = Some(shown);
                    }
                    drop(st);
                    crate::wake();
                }
            };
            let o = pa::Options {
                relay: Relay::new(&origin),
                relay_origin: origin,
                claim,
                approval_ms: gryt_core::pairing_new_device::APPROVAL_MS,
                on_state: Box::new(set),
                stop: stop_rx,
                approve: approve_rx,
                add,
                history,
            };
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(pa::run(o));
            *NOTED.lock().unwrap() = None;
        })
        .ok();
}

type Driver = tokio::sync::mpsc::UnboundedSender<crate::mls_desktop::Job>;

static NOTED: Mutex<Option<Vec<gryt_core::pairing_history::Noted>>> = Mutex::new(None);

pub fn noting() -> bool {
    NOTED.lock().unwrap().is_some()
}

pub fn note(m: gryt_core::pairing_history::Noted) {
    if let Some(noted) = NOTED.lock().unwrap().as_mut() {
        noted.push(m);
    }
}

#[derive(Clone)]
struct Window(Arc<Mutex<crate::ActiveTarget>>);

impl Window {
    fn now(&self) -> Arc<Mutex<crate::Shared>> {
        self.0.lock().expect("active target").shared.clone()
    }
}

type Counts = Arc<Mutex<BTreeMap<String, (usize, usize)>>>;

fn show(counts: &Counts, shared: &Window) {
    let (done, total) = counts.lock().unwrap().values().fold((0, 0), |(d, t), &(a, b)| (d + a, t + b));
    let on = shared.now();
    if let Some(Approver::Adding { done: d, total: t, .. }) = &mut on.lock().expect("ui state").linking.approve {
        (*d, *t) = (done as u32, total as u32);
    }
    on.lock().expect("ui state").linking.reach(Step::Chats, |l| l.chats = Some((done as u32, total as u32)));
    crate::wake();
}

fn adder(drivers: Vec<(String, Driver)>, shared: Window, failed: Arc<AtomicUsize>) -> Box<dyn FnOnce(Vec<ServerDevice>) -> pa::BoxFuture<Result<gryt_core::pairing_history::Added, String>> + Send> {
    Box::new(move |devices| {
        Box::pin(async move {
            let counts: Counts = Default::default();
            let mine: Vec<(ServerDevice, Driver)> = devices.into_iter().filter_map(|dev| Some((dev.clone(), drivers.iter().find(|(h, _)| *h == dev.host)?.1.clone()))).collect();
            // Every server's DM count first, so the summed total never jumps as servers start.
            for (dev, tx) in &mine {
                let (done, groups) = oneshot::channel();
                if tx.send(crate::mls_desktop::Job::GroupPositions { done }).is_ok() && let Ok(g) = groups.await {
                    counts.lock().unwrap().insert(dev.host.clone(), (0, g.len()));
                }
            }
            show(&counts, &shared);
            let runs: Vec<_> = mine.into_iter().map(|(dev, tx)| tokio::spawn(add_on(dev, tx, counts.clone(), shared.clone(), failed.clone()))).collect();
            let mut added = gryt_core::pairing_history::Added::new();
            for run in runs {
                if let Ok(Some((host, adds))) = run.await {
                    added.entry(host).or_default().extend(adds);
                }
            }
            Ok(added)
        })
    })
}

async fn add_on(dev: ServerDevice, tx: Driver, counts: Counts, shared: Window, failed: Arc<AtomicUsize>) -> Option<(String, Vec<(String, (u64, u64))>)> {
    let order: Vec<String> = crate::dm_feeds::store().all().into_iter().filter(|e| e.host == dev.host).map(|e| e.conversation.conversation_id).collect();
    for tries in 0.. {
        let (reply, answer) = oneshot::channel();
        let (c, s, host) = (counts.clone(), shared.clone(), dev.host.clone());
        let progress = Box::new(move |done, total| {
            c.lock().unwrap().insert(host.clone(), (done, total));
            show(&c, &s);
        });
        tx.send(crate::mls_desktop::Job::AddOwnDevice { device_id: dev.device_id.clone(), order: order.clone(), progress, done: reply }).ok()?;
        match answer.await {
            Ok(Ok(adds)) => {
                let bad = adds.iter().filter(|a| a.error.is_some()).count();
                failed.fetch_add(bad, Ordering::Relaxed);
                println!("pairing  added {} to {} of {} DMs on {}", dev.device_id, adds.len() - bad, adds.len(), dev.host);
                return Some((dev.host, adds.iter().filter_map(|a| Some((a.conversation_id.clone(), a.add?))).collect()));
            }
            Ok(Err("not_own_device")) if tries < 5 => tokio::time::sleep(std::time::Duration::from_secs(2)).await,
            other => {
                eprintln!("pairing  couldn't add {} on {}: {other:?}", dev.device_id, dev.host);
                return None;
            }
        }
    }
    None
}

fn history_source(drivers: Vec<(String, Driver)>, servers: Vec<(String, Arc<Mutex<crate::Shared>>)>, window: Window) -> pa::HistorySource {
    use gryt_core::pairing_history as ph;
    let at = drivers.clone();
    let positions = Box::new(move || {
        Box::pin(async move {
            *NOTED.lock().unwrap() = Some(Vec::new());
            let mut snap = ph::Snap::new();
            for (host, tx) in &at {
                let (done, answer) = oneshot::channel();
                if tx.send(crate::mls_desktop::Job::GroupPositions { done }).is_ok() {
                    snap.insert(host.clone(), answer.await.unwrap_or_default().into_iter().map(|p| (p.conversation_id, p.seq)).collect());
                }
            }
            snap
        }) as pa::BoxFuture<ph::Snap>
    });
    let noted = Box::new(|| NOTED.lock().unwrap().as_mut().map(std::mem::take).unwrap_or_default());
    let records = Box::new(move || {
        Box::pin(async move {
            let mut all = Vec::new();
            for (_, tx) in &drivers {
                let (done, answer) = oneshot::channel();
                if tx.send(crate::mls_desktop::Job::HistoryRecords { done }).is_ok() {
                    all.extend(answer.await.unwrap_or_default());
                }
            }
            all
        }) as pa::BoxFuture<Vec<gryt_core::history_chunks::Record>>
    });
    let choose = Box::new(move |wanted: Vec<Server>| {
        Box::pin(async move {
            for w in wanted {
                let Some((_, shared)) = servers.iter().find(|(h, _)| *h == w.host) else { continue };
                let (base, signed_in) = {
                    let st = shared.lock().expect("ui state");
                    (st.http_base(), !st.token.is_empty())
                };
                if !signed_in || !ph::takes_link_history(&base).await {
                    println!("pairing  history can't go through {} (signed in {signed_in})", w.host);
                    continue;
                }
                let shared = shared.clone();
                let token: ph::TokenFor = Arc::new(move || Some(shared.lock().expect("ui state").token.clone()).filter(|t| !t.is_empty()));
                return Some((w.host, ph::ServerStore { base, transfer: ph::new_transfer(), token }));
            }
            None
        }) as pa::BoxFuture<Option<(String, ph::ServerStore)>>
    });
    let on_progress = Box::new(move |p: &gryt_core::pairing::HistoryProgress| {
        println!("pairing  history {} of {:?} messages, complete {}, missing {}, refused {}", p.messages, p.total, p.complete, p.missing, p.refused);
        let on = window.now();
        let mut st = on.lock().expect("ui state");
        st.linking.history = Some(p.clone());
        st.linking.reach(Step::SigningIn, |l| l.history = Some(p.clone()));
        drop(st);
        crate::wake();
    });
    pa::HistorySource { records, choose, on_progress, positions, noted }
}

pub fn stop(reason: &'static str) {
    crate::linking::over();
    if let Some(r) = APPROVING.lock().unwrap().take() {
        let _ = r.stop.send(Some(reason));
    }
}

pub fn approve(c: &Client) {
    let Some(tx) = APPROVING.lock().unwrap().as_mut().and_then(|r| r.approve.take()) else { return };
    let envelope = match envelope(c) {
        Ok(e) => e,
        Err(e) => {
            c.shared.lock().expect("ui state").linking.approve = Some(Approver::Failure(e));
            return stop("cancelled");
        }
    };
    let access_token: Option<Box<dyn FnOnce() -> pa::BoxFuture<Option<String>> + Send>> =
        envelope.account.as_ref().map(|_| Box::new(|| Box::pin(async { crate::account::new_access_token().await }) as pa::BoxFuture<Option<String>>) as _);
    let _ = tx.send(Approval { envelope, access_token });
}

fn envelope(c: &Client) -> Result<Envelope, String> {
    let seed = crate::seed_store::seed()?;
    let account = crate::account::stored().and_then(|s| {
        let claims = gryt_core::oidc::claims(&s.tokens.id_token).or_else(|| gryt_core::oidc::claims(&s.tokens.access_token))?;
        let username = claims["preferred_username"].as_str().unwrap_or_default().to_string();
        Some(Account { issuer: crate::account::issuer(), client_id: gryt_core::oidc::CLIENT_ID.into(), identity_url: crate::account::identity_service(), sub: s.certificate.sub, username })
    });
    let servers = c
        .servers
        .iter()
        .map(|s| {
            let st = s.shared.lock().expect("ui state");
            let origin = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).origin_key_id(&s.host);
            Server {
                host: s.host.clone(),
                name: st.server.clone(),
                scope: gryt_core::seed::identity_scope_for(&s.host, origin.as_deref()),
                nickname: None,
                scheme: Some(if st.secure { "https" } else { "http" }.into()),
            }
        })
        .collect();
    let mut pins: BTreeMap<String, BTreeMap<String, serde_json::Value>> = BTreeMap::new();
    for (key, pin) in crate::mls_desktop::peer_pins() {
        if let (Some((scope, member)), Ok(value)) = (key.rsplit_once(' '), serde_json::to_value(&pin)) {
            pins.entry(scope.to_string()).or_default().insert(member.to_string(), value);
        }
    }
    crate::let_in::mark_for_link(&*crate::mls_desktop::files(), &seed, &mut pins);
    let keys = identity_backup::parse(&identity_backup::export(None, &crate::seed_store::imported_keys()?, 0)).map_or_else(|_| Vec::new(), |p| p.identities);
    Ok(Envelope { seed, keys, account, servers, pins, history: None, from: this_device().name })
}

use gryt_core::pairing_new_device::{self as pn, ServerDevice};

static LINKING: Mutex<Option<watch::Sender<Option<&'static str>>>> = Mutex::new(None);
// Bumped on cancel, so a closed or replaced run's last states can't reopen its dialog.
static LINK_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MATCHED: Mutex<Option<tokio::sync::mpsc::UnboundedSender<()>>> = Mutex::new(None);

pub fn link_matched(c: &mut Client) {
    let sent = MATCHED.lock().unwrap().as_ref().is_some_and(|tx| tx.send(()).is_ok());
    if let (true, Some(crate::linking::NewDevice::Comparing { matched, .. })) = (sent, &mut c.shared.lock().expect("ui state").linking.link) {
        *matched = true;
    }
}
// Straight to the steps, so the dialog can't be closed while the link is being kept.
pub fn link_anyway(c: &mut Client) {
    let sent = MATCHED.lock().unwrap().as_ref().is_some_and(|tx| tx.send(()).is_ok());
    let mut st = c.shared.lock().expect("ui state");
    if sent && matches!(st.linking.link, Some(crate::linking::NewDevice::OtherIdentity { .. })) {
        st.linking.link = Some(crate::linking::NewDevice::SigningIn);
    }
}

static TO_JOIN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static JOINED: Mutex<BTreeMap<String, Arc<Mutex<crate::Shared>>>> = Mutex::new(BTreeMap::new());
static SCOPES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
static DEVICES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn note_device(host: &str, device_id: &str) {
    DEVICES.lock().unwrap().insert(host.into(), device_id.into());
}

pub fn join_pending(c: &mut Client) {
    let hosts = std::mem::take(&mut *TO_JOIN.lock().unwrap());
    if hosts.is_empty() {
        return;
    }
    let was_empty = c.servers.is_empty();
    for host in hosts {
        let ix = c.add_server_quietly(&host, None);
        JOINED.lock().unwrap().insert(host, c.servers[ix].shared.clone());
    }
    if was_empty && !c.servers.is_empty() {
        let linking = std::mem::take(&mut c.shared.lock().expect("ui state").linking);
        c.switch_to(0);
        c.shared.lock().expect("ui state").linking = linking;
    }
}

fn shown_link(state: &pn::State) -> crate::linking::NewDevice {
    use crate::linking::NewDevice as N;
    match state {
        pn::State::Opening => N::Opening,
        pn::State::Showing { qr, code, renewed, .. } => N::Showing { qr: qr.clone(), code: code.clone(), renewed: renewed.is_some() },
        pn::State::Comparing { emoji: e, deadline_ms } => N::Comparing { emoji: emoji(e), deadline: *deadline_ms, matched: false },
        pn::State::SigningIn { .. } => N::SigningIn,
        pn::State::OtherIdentity { deadline_ms, .. } => N::OtherIdentity { deadline: *deadline_ms },
        pn::State::Joining { .. } => N::Joining,
        pn::State::Linked { .. } => N::Linked { done: false },
        pn::State::Done { .. } => N::Linked { done: true },
        pn::State::Ended { reason } => N::Ended(reason.clone()),
    }
}

// Keys this account already had stay and win a scope both have, so a failed write can't lose them.
pub(crate) fn union(mut kept: Vec<identity_backup::Key>, theirs: Vec<identity_backup::Key>) -> Vec<identity_backup::Key> {
    let known: std::collections::BTreeSet<String> = kept.iter().map(|k| k.scope.clone()).collect();
    kept.extend(theirs.into_iter().filter(|k| !known.contains(&k.scope)));
    kept
}

pub(crate) fn keep(envelope: &Envelope, tokens: Option<&pn::Tokens>, kept: Vec<identity_backup::Key>) -> Result<(), String> {
    let keys = identity_backup::restore(&serde_json::json!({ "type": identity_backup::BACKUP_TYPE, "version": 2, "identities": envelope.keys }).to_string())?.keys;
    crate::mls_desktop::new_seed(&envelope.seed, envelope.servers.iter().map(|s| s.scope.clone()))?;
    crate::seed_store::put_imported_keys(&union(kept, keys))?;
    *SCOPES.lock().unwrap() = envelope.servers.iter().map(|s| (s.scope.clone(), s.host.clone())).collect();
    use gryt_core::server_scheme as ss;
    for s in &envelope.servers {
        crate::user_store_file::save_server(&s.host, &s.name);
        if let Some(scheme) = &s.scheme {
            let stored = crate::local_store::get_item(ss::KEY);
            crate::local_store::set_item(ss::KEY, ss::remember(stored.as_deref(), &s.host, scheme == "https"));
        }
    }
    let mut pins = gryt_core::peer_pins::Pins::new();
    for (scope, members) in &envelope.pins {
        for (member, pin) in members {
            if let Ok(pin) = serde_json::from_value(pin.clone()) {
                pins.insert(format!("{scope} {member}"), pin);
            }
        }
    }
    crate::mls_desktop::merge_peer_pins(pins);
    crate::let_in::from_link(&*crate::mls_desktop::files(), &envelope.seed, envelope.servers.iter().map(|s| s.scope.as_str()), &envelope.pins);
    if let (Some(account), Some(tokens)) = (&envelope.account, tokens) {
        if account.issuer != gryt_core::oidc::DEFAULT_ISSUER {
            crate::local_store::set_item(crate::account::CUSTOM_AUTH_KEY, account.issuer.clone());
            crate::local_store::set_item(crate::account::CUSTOM_IDENTITY_KEY, account.identity_url.clone());
        }
        crate::account::adopt(tokens)?;
    }
    Ok(())
}

// A device with no servers joins in this run. One that had servers joins nothing until the restart it's offered, which does the reset.
fn keep_linked(envelope: &Envelope, tokens: Option<&pn::Tokens>, fresh: bool, other_identity: bool) -> Result<(), String> {
    // The user was asked first. The phone reads iCloud's seed, so another one stays on this Mac.
    if other_identity {
        crate::seed_store::off_icloud(|| keep(envelope, tokens, Vec::new()))?;
    } else {
        keep(envelope, tokens, Vec::new())?;
    }
    if fresh {
        crate::mls_desktop::reset_now().map_err(|e| {
            eprintln!("pairing  {e}");
            tr("Linking failed.").to_string()
        })?;
    }
    Ok(())
}

pub fn start_link(c: &Client) {
    stop_link("cancelled");
    let (stop_tx, stop_rx) = watch::channel(None);
    *LINKING.lock().unwrap() = Some(stop_tx);
    let run = LINK_RUN.load(std::sync::atomic::Ordering::SeqCst);
    let (match_tx, matched) = tokio::sync::mpsc::unbounded_channel();
    *MATCHED.lock().unwrap() = Some(match_tx);
    let window = Window(c.target.clone());
    let window2 = window.clone();
    let fresh = c.servers.is_empty();
    let mut st = c.shared.lock().expect("ui state");
    st.linking.replaces = usize::from(!fresh);
    st.linking.inline = false;
    drop(st);
    let origin = relay_origin();
    let custom = crate::local_store::get_item(crate::account::CUSTOM_IDENTITY_KEY).filter(|s| !s.is_empty()).map(|_| origin.clone());
    std::thread::Builder::new()
        .name("link-device".into())
        .spawn(move || {
            let (ready_tx, ready_rx) = oneshot::channel::<Vec<ServerDevice>>();
            let asking = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let asked = asking.clone();
            let ready_tx = Mutex::new(Some(ready_tx));
            let set = move |s: &pn::State| {
                println!("pairing  new device {}", variant(s));
                if let pn::State::Joining { servers, .. } = s {
                    if let Some(tx) = ready_tx.lock().unwrap().take() {
                        let window = window.clone();
                        let hosts: Vec<String> = servers.iter().map(|s| s.host.clone()).collect();
                        std::thread::spawn(move || {
                            let _ = tx.send(if fresh { joined(hosts, &window) } else { Vec::new() });
                        });
                    }
                }
                let shared = window.now();
                let mut st = shared.lock().expect("ui state");
                if LINK_RUN.load(std::sync::atomic::Ordering::SeqCst) == run {
                    st.linking.link = Some(shown_link(s));
                    match s {
                        pn::State::SigningIn { username, .. } => st.linking.reach(Step::SigningIn, |l| l.account = Some(username.clone())),
                        pn::State::Joining { servers, .. } => st.linking.reach(Step::Joining, |l| l.servers = Some((0, if fresh { servers.len() as u32 } else { 0 }))),
                        pn::State::Linked { .. } => st.linking.reach(Step::Chats, |_| {}),
                        pn::State::Done { .. } => st.linking.reach(Step::Done, |_| {}),
                        pn::State::Ended { .. } => crate::linking::over(),
                        pn::State::OtherIdentity { .. } => {}
                        _ => st.linking.steps = None,
                    }
                }
                drop(st);
                crate::wake();
            };
            let o = pn::Options {
                relay: Relay::new(&origin),
                device: this_device(),
                relay_origin: custom,
                approval_ms: pn::APPROVAL_MS,
                // keep() signs in with block_on, which panics inside this thread's runtime.
                commit: Box::new(move |e, t| {
                    let other = asked.load(std::sync::atomic::Ordering::SeqCst);
                    std::thread::scope(|s| s.spawn(|| keep_linked(e, t, fresh, other)).join().unwrap_or_else(|_| Err(tr("Linking failed.").into())))
                }),
                other_identity: Some(Box::new(move |e| {
                    let other = crate::seed_store::other_than_icloud(&e.seed);
                    asking.store(other, std::sync::atomic::Ordering::SeqCst);
                    other
                })),
                on_state: Box::new(set),
                stop: stop_rx,
                ready: ready_rx,
                history: fresh.then(|| history_needs(window2)),
                matched,
            };
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(pn::run(o));
        })
        .ok();
}

fn joined(hosts: Vec<String>, window: &Window) -> Vec<ServerDevice> {
    TO_JOIN.lock().unwrap().extend(hosts.iter().cloned());
    crate::wake();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let found: Vec<ServerDevice> = {
            let devices = DEVICES.lock().unwrap();
            hosts.iter().filter_map(|h| Some(ServerDevice { host: h.clone(), device_id: devices.get(h)?.clone() })).collect()
        };
        if let Some(l) = &mut window.now().lock().expect("ui state").linking.steps {
            l.servers = Some((found.len() as u32, hosts.len() as u32));
        }
        crate::wake();
        if found.len() == hosts.len() || std::time::Instant::now() > until {
            return found;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

fn history_needs(window: Window) -> pn::HistoryNeeds {
    use gryt_core::pairing_history as ph;
    let store_for = Box::new(|host: &str, transfer: &str| {
        let stored = crate::local_store::get_item(gryt_core::server_scheme::KEY);
        let secure = gryt_core::server_scheme::remembered(stored.as_deref(), host).unwrap_or(!gryt_core::server_scheme::plain_first(host));
        let host_owned = host.to_string();
        let token: ph::TokenFor = Arc::new(move || {
            let shared = JOINED.lock().unwrap().get(&host_owned).cloned()?;
            Some(shared.lock().expect("ui state").token.clone()).filter(|t| !t.is_empty())
        });
        ph::ServerStore { base: format!("{}://{host}", if secure { "https" } else { "http" }), transfer: transfer.into(), token }
    });
    let sink = Box::new(|records: Vec<gryt_core::history_chunks::Record>| {
        let mut by_host: BTreeMap<String, Vec<gryt_core::history_chunks::Record>> = BTreeMap::new();
        let scopes = SCOPES.lock().unwrap().clone();
        for r in records {
            if let Some(host) = scopes.get(&r.scope) {
                by_host.entry(host.clone()).or_default().push(r);
            }
        }
        for (host, records) in by_host {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let tx = loop {
                let tx = JOINED.lock().unwrap().get(&host).and_then(|s| s.lock().expect("ui state").mls.clone());
                match tx {
                    Some(tx) if DEVICES.lock().unwrap().contains_key(&host) => break tx,
                    _ if std::time::Instant::now() > until => return Err(trf!("{host} didn't open its message archive.", host)),
                    _ => std::thread::sleep(std::time::Duration::from_millis(250)),
                }
            };
            let (done, answer) = std::sync::mpsc::channel();
            tx.send(crate::mls_desktop::Job::HistoryPut { records, done }).map_err(|e| e.to_string())?;
            answer.recv().map_err(|e| e.to_string())??;
        }
        Ok(())
    });
    let on_progress = Box::new(move |p: &gryt_core::pairing::HistoryProgress| {
        println!("pairing  history {} of {:?} messages, complete {}, missing {}, refused {}", p.messages, p.total, p.complete, p.missing, p.refused);
        let on = window.now();
        let mut st = on.lock().expect("ui state");
        st.linking.history = Some(p.clone());
        st.linking.reach(Step::SigningIn, |l| l.history = Some(p.clone()));
        drop(st);
        crate::wake();
    });
    pn::HistoryNeeds { store_for, sink, on_progress }
}

pub fn stop_link(reason: &'static str) {
    crate::linking::over();
    if let Some(tx) = LINKING.lock().unwrap().take() {
        if reason == "cancelled" {
            LINK_RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let _ = tx.send(Some(reason));
    }
}

#[cfg(test)]
mod tests {
    #[derive(Debug)]
    #[allow(dead_code)]
    enum S {
        Showing { code: String },
        Waiting,
        Joined(u8),
    }

    #[test]
    fn what_a_fresh_device_joins_while_linking_survives_the_next_start() {
        let f: serde_json::Value = serde_json::from_str(include_str!("../../gryt-core/tests/pairing_envelope_fixtures.json")).unwrap();
        let mut e: serde_json::Value = serde_json::from_str(f["good"].as_str().unwrap()).unwrap();
        e.as_object_mut().unwrap().remove("history");
        e["keys"] = serde_json::json!([]);
        let line = serde_json::json!({ "t": "envelope", "envelope": e, "global": {}, "user": {} }).to_string();
        let Ok(gryt_core::handover::FromElectron::Envelope { envelope, .. }) = gryt_core::handover::read(&line) else { panic!("not an envelope") };
        super::keep_linked(&envelope, None, true, false).unwrap();
        let dir = crate::local_store::config_base().unwrap().join("gryt-rs");
        let archive = dir.join(gryt_session::mls_dm::key(&envelope.servers[0].scope, "archive"));
        std::fs::write(&archive, b"joined while linking").unwrap();
        crate::mls_desktop::finish_reset();
        assert!(archive.exists());
        for s in &envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn the_log_gets_only_the_state_name() {
        assert_eq!(super::variant(&S::Showing { code: "123456".into() }), "Showing");
        assert_eq!(super::variant(&S::Waiting), "Waiting");
        assert_eq!(super::variant(&S::Joined(3)), "Joined");
    }
}
