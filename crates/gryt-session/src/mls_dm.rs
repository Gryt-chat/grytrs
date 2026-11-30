use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gryt_core::dm_archive::{self, Content};
use gryt_core::member_keys::{self, PinnedPeople};
use gryt_core::mls_driver::{Decrypted, Driver, LogEntry, MlsEvents, WelcomeDelivery, Wire};
use gryt_core::session::{Command, Event};
use gryt_core::transport::Push;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

pub enum Input {
    Ready { scope: String, me: String },
    Session(Event),
    Send { conversation_id: String, id: String, text: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum DmEvent {
    Ready,
    Message { conversation_id: String, seq: u64, sender: String, id: String, text: String },
    Sent { conversation_id: String, id: String, seq: u64 },
    Failed { conversation_id: String, id: String, error: String },
    Error(String),
}

struct Inbox(UnboundedSender<Decrypted>);

impl MlsEvents for Inbox {
    fn on_message(&mut self, m: Decrypted) {
        let _ = self.0.send(m);
    }
}

struct Running {
    driver: Driver,
    people: Arc<PinnedPeople>,
    held: Vec<WelcomeDelivery>,
}

pub async fn run(seed: [u8; 32], device_name: String, wire: Wire, commands: UnboundedSender<Command>, mut inputs: UnboundedReceiver<Input>, mut pushes: UnboundedReceiver<Push>, mut out: impl FnMut(DmEvent)) {
    let (inbox_tx, mut inbox) = unbounded_channel();
    let mut running: Option<Running> = None;
    loop {
        tokio::select! {
            input = inputs.recv() => match input {
                None => return,
                Some(Input::Ready { scope, me }) => {
                    if running.as_ref().is_none_or(|r| r.people.me != me || r.people.scope != scope) {
                        match open(&seed, &device_name, &scope, &me, &wire, inbox_tx.clone()).await {
                            Ok(r) => running = Some(r),
                            Err(e) => { out(DmEvent::Error(e)); continue; }
                        }
                    }
                    let r = running.as_mut().expect("opened above");
                    let _ = commands.send(Command::ListDirectMessages);
                    match r.driver.start().await {
                        Ok(()) => out(DmEvent::Ready),
                        Err(e) => out(DmEvent::Error(e.to_string())),
                    }
                }
                Some(Input::Session(e)) => if let Some(r) = running.as_mut() { session_event(r, e).await },
                Some(Input::Send { conversation_id, id, text }) => {
                    let failed = |error: &str| DmEvent::Failed { conversation_id: conversation_id.clone(), id: id.clone(), error: error.into() };
                    let Some(r) = running.as_mut() else { out(failed("not_ready")); continue };
                    let peer = r.people.members.lock().unwrap().get(&conversation_id).and_then(|ms| ms.iter().find(|m| **m != r.people.me).cloned());
                    let Some(peer) = peer else { out(failed("unknown_conversation")); continue };
                    let content = Content::Message { id: id.clone(), text, reply_to: None, attachments: None };
                    match r.driver.send(&conversation_id, &peer, &dm_archive::encode(&content), &[]).await {
                        Ok(seq) => out(DmEvent::Sent { conversation_id, id, seq }),
                        Err(e) => out(failed(e.code)),
                    }
                }
            },
            Some(p) = pushes.recv() => if let Some(r) = running.as_mut() && let Err(e) = push(r, p, &commands).await { out(DmEvent::Error(e)) },
            Some(m) = inbox.recv() => {
                if let dm_archive::Read::Content(Content::Message { id, text, .. }) = dm_archive::read(&m.plaintext) {
                    out(DmEvent::Message { conversation_id: m.conversation_id, seq: m.seq, sender: m.sender_server_user_id, id, text });
                }
            }
        }
    }
}

async fn open(seed: &[u8; 32], device_name: &str, scope: &str, me: &str, wire: &Wire, inbox: UnboundedSender<Decrypted>) -> Result<Running, String> {
    let identity = gryt_core::seed::local_identity(seed, scope).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    member_keys::publish(wire, &identity, seed, scope, device_name, now).await.map_err(|e| e.to_string())?;
    let people = Arc::new(PinnedPeople {
        pins: Arc::new(Mutex::new(gryt_core::peer_pins::Pins::new())),
        scope: scope.into(),
        me: me.into(),
        own_person_key: gryt_core::person_key::derive(seed, scope)?.public_key,
        members: Mutex::new(HashMap::new()),
        seen: Mutex::new(Default::default()),
        save_seen: None,
    });
    let driver = Driver::open(None, *seed, scope, device_name, me, wire.clone(), people.clone(), Box::new(Inbox(inbox)), Box::new(|_| {}))?;
    Ok(Running { driver, people, held: Vec::new() })
}

async fn session_event(r: &mut Running, e: Event) {
    let p = &r.people;
    match e {
        Event::Members(list) => {
            member_keys::evaluate(&mut p.pins.lock().unwrap(), &p.scope, None, None, &list, Some(&p.me), now_ms());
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
