//! `useApproveDevice`: Core's approver on a thread of its own, its states drawn by `linking.rs`.
//! The envelope comes from this app's seed, account, servers and pins.

use std::collections::BTreeMap;
use std::sync::Mutex;

use gryt_core::pairing_approver::{self as pa, Approval, Claim, State};
use gryt_core::pairing_envelope::{Account, Envelope, Server};
use gryt_core::pairing_relay::Relay;
use tokio::sync::{oneshot, watch};

use crate::linking::{Approver, Device};
use crate::Client;

struct Running {
    stop: watch::Sender<Option<&'static str>>,
    approve: Option<oneshot::Sender<Approval>>,
}

static APPROVING: Mutex<Option<Running>> = Mutex::new(None);

/// What this computer calls itself on the other device, as `describeThisDevice` does for the desktop.
pub fn this_device() -> gryt_core::pairing_new_device::DeviceInfo {
    let (name, platform) = match std::env::consts::OS {
        "macos" => ("Mac", "macOS"),
        "windows" => ("Windows PC", "Windows"),
        "linux" => ("Linux PC", "Linux"),
        _ => ("Computer", "an unknown system"),
    };
    gryt_core::pairing_new_device::DeviceInfo { name: name.into(), app: "Gryt desktop".into(), platform: platform.into() }
}

/// The relay is the identity service's; `GRYT_RS_PAIRING_RELAY` points a test at a stand-in.
pub fn relay_origin() -> String {
    std::env::var("GRYT_RS_PAIRING_RELAY").unwrap_or_else(|_| crate::account::identity_service())
}

fn emoji(e: &[(&'static str, &'static str); 4]) -> crate::linking::Emoji {
    e.iter().map(|(g, n)| (g.to_string(), n.to_string())).collect()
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
        State::Done { device } => Approver::Done { name: device.name.clone(), failed: 0 },
        State::Ended { reason } => Approver::Ended(reason.clone()),
    }
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/c", "start", "", url]).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Claims the code or QR and runs until done or ended.
pub fn start(c: &Client, claim: Claim) {
    stop("cancelled");
    let (stop_tx, stop_rx) = watch::channel(None);
    let (approve_tx, approve_rx) = oneshot::channel();
    *APPROVING.lock().unwrap() = Some(Running { stop: stop_tx, approve: Some(approve_tx) });
    let shared = c.shared.clone();
    let origin = relay_origin();
    std::thread::Builder::new()
        .name("approve-device".into())
        .spawn(move || {
            let set = {
                let shared = shared.clone();
                move |s: &State| {
                    println!("pairing  approver {s:?}");
                    if let State::Browser { url, .. } = s {
                        open_in_browser(url);
                    }
                    shared.lock().expect("ui state").linking.approve = Some(shown(s));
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
                // shortcut: the new device asks each DM to add it, as before; adding it from here is the MLS half (GRYT-2256).
                add: Box::new(|_| Box::pin(async {})),
            };
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(pa::run(o));
        })
        .ok();
}

/// Deny, "They don't match" and Cancel.
pub fn stop(reason: &'static str) {
    if let Some(r) = APPROVING.lock().unwrap().take() {
        let _ = r.stop.send(Some(reason));
    }
}

/// Approve: the envelope goes to the new device, with a fresh token for an account.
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
        envelope.account.as_ref().map(|_| Box::new(|| Box::pin(async { crate::account::fresh_access_token().await }) as pa::BoxFuture<Option<String>>) as _);
    let _ = tx.send(Approval { envelope, access_token });
}

/// `buildEnvelope`: the seed, the account, every server with the scope its keys are under, and the pins.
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
    Ok(Envelope { seed, keys: Vec::new(), account, servers, pins, history: None, from: this_device().name })
}

/* ── This device, being linked ──────────────────────────────────────── */

use gryt_core::pairing_new_device::{self as pn, ServerDevice};

static LINKING: Mutex<Option<watch::Sender<Option<&'static str>>>> = Mutex::new(None);

fn shown_link(state: &pn::State) -> crate::linking::NewDevice {
    use crate::linking::NewDevice as N;
    match state {
        pn::State::Opening => N::Opening,
        pn::State::Showing { qr, code, renewed, .. } => N::Showing { qr: qr.clone(), code: code.clone(), renewed: renewed.is_some() },
        pn::State::Comparing { emoji: e, deadline_ms } => N::Comparing { emoji: emoji(e), deadline: *deadline_ms },
        pn::State::SigningIn { username, .. } => N::SigningIn(username.clone()),
        pn::State::Joining { servers, .. } => N::Joining(servers.len()),
        pn::State::Linked { from } => N::Linked { from: from.clone(), done: false },
        pn::State::Done { from } => N::Linked { from: from.clone(), done: true },
        pn::State::Ended { reason } => N::Ended(reason.clone()),
    }
}

/// `commit`: the seed, the account, the servers and the pins, all before anything is said back.
fn keep(envelope: &Envelope, tokens: Option<&pn::Tokens>) -> Result<(), String> {
    crate::seed_store::replace(&envelope.seed)?;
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
    if let (Some(account), Some(tokens)) = (&envelope.account, tokens) {
        // An account on its own auth server signs in there from now on, as Advanced sets it.
        if account.issuer != gryt_core::oidc::DEFAULT_ISSUER {
            crate::local_store::set_item(crate::account::CUSTOM_AUTH_KEY, account.issuer.clone());
            crate::local_store::set_item(crate::account::CUSTOM_IDENTITY_KEY, account.identity_url.clone());
        }
        crate::account::adopt(tokens)?;
    }
    Ok(())
}

/// Link this device: shows the code, and on approval stores everything and says ready. The
/// servers are joined on the restart, so no MLS device goes back yet.
pub fn start_link(c: &Client) {
    stop_link("cancelled");
    let (stop_tx, stop_rx) = watch::channel(None);
    *LINKING.lock().unwrap() = Some(stop_tx);
    let shared = c.shared.clone();
    shared.lock().expect("ui state").linking.replaces = 1;
    let origin = relay_origin();
    let custom = crate::local_store::get_item(crate::account::CUSTOM_IDENTITY_KEY).filter(|s| !s.is_empty()).map(|_| origin.clone());
    std::thread::Builder::new()
        .name("link-device".into())
        .spawn(move || {
            let (ready_tx, ready_rx) = oneshot::channel::<Vec<ServerDevice>>();
            let ready_tx = Mutex::new(Some(ready_tx));
            let set = move |s: &pn::State| {
                println!("pairing  new device {s:?}");
                if matches!(s, pn::State::Joining { .. }) {
                    if let Some(tx) = ready_tx.lock().unwrap().take() {
                        let _ = tx.send(Vec::new());
                    }
                }
                shared.lock().expect("ui state").linking.link = Some(shown_link(s));
                crate::wake();
            };
            let o = pn::Options {
                relay: Relay::new(&origin),
                device: this_device(),
                relay_origin: custom,
                approval_ms: pn::APPROVAL_MS,
                commit: Box::new(keep),
                on_state: Box::new(set),
                stop: stop_rx,
                ready: ready_rx,
            };
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(pn::run(o));
        })
        .ok();
}

/// "They don't match", Cancel and closing the dialog.
pub fn stop_link(reason: &'static str) {
    if let Some(tx) = LINKING.lock().unwrap().take() {
        let _ = tx.send(Some(reason));
    }
}
