use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gryt_core::dm_archive::{self, Archive, Archived, Content};
use gryt_core::member_keys::{self, PinnedPeople};
use gryt_core::mls_driver::{Decrypted, Driver, Flight, LogEntry, MlsEvents, WelcomeDelivery, Wire};
use gryt_core::push_client::{self, Registration, Relay};
use gryt_core::session::{Command, Event};
use gryt_core::transport::Push;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::storage::{install_id, load_push, save_push, Storage};

pub const PEER_PINS_KEY: &str = "peer-pins";

pub enum Input {
    Ready { scope: String, me: String },
    Session(Event),
    Send { conversation_id: String, id: String, text: String },
    History { conversation_id: String },
    PushRegister(PushRequest),
}

pub struct PushRequest {
    pub host: String,
    pub relay_url: String,
    pub token: String,
    pub android: bool,
    pub sandbox: bool,
    pub muted: Vec<String>,
    pub loud: Vec<String>,
    pub everyone: bool,
    pub dm_text: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DmEvent {
    Ready { device_id: String },
    Removed,
    History { conversation_id: String, messages: Vec<Archived> },
    PushRegistered { dm_preview: bool },
    Message { conversation_id: String, seq: u64, sender: String, id: String, text: String },
    Sent { conversation_id: String, id: String, seq: u64 },
    Failed { conversation_id: String, id: String, error: String },
    Error(String),
}

enum Inbound {
    Message(Decrypted),
    DeviceRemoved,
}

struct Inbox(UnboundedSender<Inbound>);

impl MlsEvents for Inbox {
    fn on_message(&mut self, m: Decrypted) {
        let _ = self.0.send(Inbound::Message(m));
    }
    fn on_device_removed(&mut self) {
        let _ = self.0.send(Inbound::DeviceRemoved);
    }
}

struct Running {
    driver: Driver,
    people: Arc<PinnedPeople>,
    held: Vec<WelcomeDelivery>,
    archive: Archive,
    archive_damaged: bool,
    removed: Arc<AtomicBool>,
}

fn key(scope: &str, kind: &str) -> String {
    let safe: String = scope.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("mls/{safe}.{kind}")
}

impl Running {
    fn apply(&mut self, store: &dyn Storage, seed: &[u8; 32], conversation_id: &str, sender: &str, device: &str, content: Content, at: i64) {
        self.archive.apply(conversation_id, sender, Some(device), content, at);
        if !self.archive_damaged && !self.removed.load(Ordering::SeqCst) {
            let _ = store.put(&key(&self.people.scope, "archive"), &self.archive.seal(seed, &self.people.scope));
        }
    }

    fn wipe(&mut self, store: &dyn Storage) {
        self.removed.store(true, Ordering::SeqCst);
        let scope = &self.people.scope;
        let _ = store.put(&key(scope, "removed"), now_ms().to_string().as_bytes());
        for kind in ["archive", "state"] {
            let _ = store.delete(&key(scope, kind));
        }
        self.archive = Archive::default();
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run(seed: [u8; 32], device_name: String, wire: Wire, store: Arc<dyn Storage>, commands: UnboundedSender<Command>, mut inputs: UnboundedReceiver<Input>, mut pushes: UnboundedReceiver<Push>, mut out: impl FnMut(DmEvent)) {
    let (inbox_tx, mut inbox) = unbounded_channel();
    let mut running: Option<Running> = None;
    loop {
        tokio::select! {
            input = inputs.recv() => match input {
                None => return,
                Some(Input::Ready { scope, me }) => {
                    if store.get(&key(&scope, "removed")).ok().flatten().is_some() {
                        for kind in ["archive", "state"] {
                            let _ = store.delete(&key(&scope, kind));
                        }
                        running = None;
                        out(DmEvent::Removed);
                        continue;
                    }
                    if running.as_ref().is_none_or(|r| r.people.me != me || r.people.scope != scope) {
                        match open(&seed, &device_name, &scope, &me, &wire, &store, inbox_tx.clone()).await {
                            Ok(r) => {
                                if r.archive_damaged {
                                    out(DmEvent::Error("The saved messages couldn't be opened, so new ones aren't saved.".into()));
                                }
                                running = Some(r);
                            }
                            Err(e) => { out(DmEvent::Error(e)); continue; }
                        }
                    }
                    let r = running.as_mut().expect("opened above");
                    let _ = commands.send(Command::ListDirectMessages);
                    match r.driver.start().await {
                        Ok(()) => out(DmEvent::Ready { device_id: r.driver.device_id().into() }),
                        Err(e) => out(DmEvent::Error(e.to_string())),
                    }
                }
                Some(Input::Session(e)) => if let Some(r) = running.as_mut() { session_event(r, &*store, e).await },
                Some(Input::PushRegister(p)) => {
                    let device = running.as_ref().filter(|_| p.dm_text).map(|r| (r.driver.device_id().to_string(), r.driver.sign_key()));
                    match push_register(&*store, &p, device.as_ref().map(|(id, key)| (id.as_str(), key))).await {
                        Ok(payload) => {
                            let dm_preview = payload.get("dmPreviewKey").is_some();
                            let _ = commands.send(Command::PushRegister(payload));
                            out(DmEvent::PushRegistered { dm_preview });
                        }
                        Err(e) => out(DmEvent::Error(e)),
                    }
                }
                Some(Input::History { conversation_id }) => {
                    let messages = running.as_ref().map(|r| r.archive.messages(&conversation_id).to_vec()).unwrap_or_default();
                    out(DmEvent::History { conversation_id, messages });
                }
                Some(Input::Send { conversation_id, id, text }) => {
                    let failed = |error: &str| DmEvent::Failed { conversation_id: conversation_id.clone(), id: id.clone(), error: error.into() };
                    let Some(r) = running.as_mut() else { out(failed("not_ready")); continue };
                    let peer = r.people.members.lock().unwrap().get(&conversation_id).and_then(|ms| ms.iter().find(|m| **m != r.people.me).cloned());
                    let Some(peer) = peer else { out(failed("unknown_conversation")); continue };
                    let content = Content::Message { id: id.clone(), text, reply_to: None, attachments: None };
                    match r.driver.fly(&mut Flight::for_content(&conversation_id, &peer, &content, Some(&device_name), &[])).await {
                        Ok(seq) => {
                            let (me, device) = (r.people.me.clone(), r.driver.device_id().to_string());
                            r.apply(&*store, &seed, &conversation_id, &me, &device, content, now_ms());
                            out(DmEvent::Sent { conversation_id, id, seq })
                        }
                        Err(e) => out(failed(e.code)),
                    }
                }
            },
            Some(p) = pushes.recv() => if let Some(r) = running.as_mut() && let Err(e) = push(r, p, &commands).await { out(DmEvent::Error(e)) },
            Some(inbound) = inbox.recv() => match inbound {
                Inbound::DeviceRemoved => if let Some(r) = running.as_mut() {
                    r.wipe(&*store);
                    running = None;
                    out(DmEvent::Removed);
                },
                Inbound::Message(m) => {
                    let dm_archive::Read::Content(content) = dm_archive::read(&m.plaintext) else { continue };
                    if let Some(r) = running.as_mut() {
                        let at = gryt_core::protocol::iso_to_ms(&m.created_at).unwrap_or_else(now_ms);
                        r.apply(&*store, &seed, &m.conversation_id, &m.sender_server_user_id, &m.sender_device_id, content.clone(), at);
                    }
                    if let Content::Message { id, text, .. } = content {
                        out(DmEvent::Message { conversation_id: m.conversation_id, seq: m.seq, sender: m.sender_server_user_id, id, text });
                    }
                }
            }
        }
    }
}

async fn push_register(store: &dyn Storage, p: &PushRequest, device: Option<(&str, &[u8; 32])>) -> Result<serde_json::Value, String> {
    let install_id = install_id(store)?;
    let mut state = load_push(store);
    let relay = Relay { url: &p.relay_url, android: p.android, sandbox: p.sandbox };
    // trap: Session::emit fills in the real access token.
    let r = Registration { access_token: "", install_id: &install_id, muted: &p.muted, loud: &p.loud, everyone: p.everyone, dm_text: p.dm_text, device };
    let payload = push_client::register(&mut state, &relay, &p.host, &p.token, now_ms(), &r, &mut rand_core::OsRng).await.ok_or("The push relay didn't give this phone a capability.")?;
    save_push(store, &state)?;
    Ok(payload)
}

async fn open(seed: &[u8; 32], device_name: &str, scope: &str, me: &str, wire: &Wire, store: &Arc<dyn Storage>, inbox: UnboundedSender<Inbound>) -> Result<Running, String> {
    let sealed = store.get(&key(scope, "state"))?;
    let (archive, archive_damaged) = match store.get(&key(scope, "archive")) {
        Ok(None) => (Archive::default(), false),
        Ok(Some(b)) => Archive::open(seed, scope, &b).map_or_else(|_| (Archive::default(), true), |a| (a, false)),
        Err(_) => (Archive::default(), true),
    };
    let identity = gryt_core::seed::local_identity(seed, scope).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    member_keys::publish(wire, &identity, seed, scope, device_name, now).await.map_err(|e| e.to_string())?;
    let seen_key = key(scope, "seen");
    let seen_store = store.clone();
    let people = Arc::new(PinnedPeople {
        pins: Arc::new(Mutex::new(store.get(PEER_PINS_KEY).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())),
        scope: scope.into(),
        me: me.into(),
        own_person_key: gryt_core::person_key::derive(seed, scope)?.public_key,
        members: Mutex::new(HashMap::new()),
        seen: Mutex::new(store.get(&seen_key).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()),
        save_seen: Some(Box::new(move |seen| {
            if let Ok(b) = serde_json::to_vec(seen) {
                let _ = seen_store.put(&seen_key, &b);
            }
        })),
    });
    let removed = Arc::new(AtomicBool::new(false));
    let (state_key, state_store, gone) = (key(scope, "state"), store.clone(), removed.clone());
    let save = Box::new(move |b: Vec<u8>| {
        if !gone.load(Ordering::SeqCst) {
            let _ = state_store.put(&state_key, &b);
        }
    });
    let driver = Driver::open(sealed.as_deref(), *seed, scope, device_name, me, wire.clone(), people.clone(), Box::new(Inbox(inbox)), save)?;
    Ok(Running { driver, people, held: Vec::new(), archive, archive_damaged, removed })
}

async fn session_event(r: &mut Running, store: &dyn Storage, e: Event) {
    let p = &r.people;
    match e {
        Event::Members(list) => {
            let mut pins = p.pins.lock().unwrap();
            member_keys::evaluate(&mut pins, &p.scope, None, None, &list, Some(&p.me), now_ms());
            if let Ok(b) = serde_json::to_vec(&*pins) {
                let _ = store.put(PEER_PINS_KEY, &b);
            }
        }
        Event::DirectMessages { conversations, .. } => {
            for c in conversations {
                p.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
            }
            take_held(r).await;
        }
        Event::DirectOpened(c) => {
            p.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
            take_held(r).await;
        }
        _ => {}
    }
}

async fn take_held(r: &mut Running) {
    let members = r.people.members.lock().unwrap().keys().cloned().collect::<std::collections::HashSet<_>>();
    let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut r.held).into_iter().partition(|w| w.conversation_id.as_ref().is_some_and(|c| members.contains(c)));
    r.held = waiting;
    for w in ready {
        let _ = r.driver.handle_welcome(w).await;
    }
}

async fn push(r: &mut Running, p: Push, commands: &UnboundedSender<Command>) -> Result<(), String> {
    let v = p.data.first().cloned().unwrap_or_default();
    match p.name.as_str() {
        "mls:welcome" => {
            let Some(w) = WelcomeDelivery::read(&v, &p.binary) else { return Ok(()) };
            if w.conversation_id.as_ref().is_some_and(|c| !r.people.members.lock().unwrap().contains_key(c)) {
                r.held.push(w);
                let _ = commands.send(Command::ListDirectMessages);
                return Ok(());
            }
            r.driver.handle_welcome(w).await.map_err(|e| e.to_string())
        }
        "mls:message" => match LogEntry::read(&v, &p.binary) {
            Some(e) => r.driver.handle_message(e).await.map_err(|e| e.to_string()),
            None => Ok(()),
        },
        "mls:devices:changed" => r.driver.handle_devices_changed(v["serverUserId"].as_str().unwrap_or_default()).await.map_err(|e| e.message),
        _ => Ok(()),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
