use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gryt_core::dm_archive::{self, Archive, Archived, Content, Outboxed};
use gryt_core::member_keys::{self, PinnedPeople};
use gryt_core::history_ask::{self, Asks};
use gryt_core::history_chunks::Record;
use gryt_core::peer_pins::{codes_match, codes_match_text, Decision, Pins};
use gryt_core::mls_driver::{Decrypted, Driver, Flight, GroupPosition, LogEntry, MlsEvents, OwnDevice, OwnDeviceAdd, SealingMode, WelcomeDelivery, Wire};
use gryt_core::pairing_history::{self, Noted};
use gryt_core::refile::Uploads;
use gryt_core::push_client::{self, Registration, Relay};
use gryt_core::seed::{hkdf_sha256, SEED_BYTES};
use gryt_core::session::{Command, Event};
use gryt_core::transport::Push;
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::storage::{install_id, load_peer_pins, load_push, save_peer_pin_changes, save_push, Storage, BACKUP_UNREACHABLE};

// Which part of a history somebody wants: the newest, from a message they have, further back, or far enough to hold one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub from: Option<String>,
    pub older: bool,
    pub through: Option<String>,
    pub pictures: bool,
}

// What was uploaded for a group message: ids as they are, or ids with the keys that open them.
pub enum GroupFiles {
    Plain(Vec<String>),
    Sealed(BTreeMap<String, serde_json::Value>),
}

pub enum Input {
    Ready { scope: String, me: String, mls: bool },
    Session(Event),
    Send { conversation_id: String, content: Content, local: BTreeMap<String, String> },
    Import { conversation_id: String, content: Content, attachment_ids: Vec<String>, done: std::sync::mpsc::Sender<Result<(), String>> },
    Imported { conversation_id: String, sender: String, id: String, entries: Vec<dm_archive::ImportEntry>, at: i64 },
    Ids { conversation_id: String, done: std::sync::mpsc::Sender<HashSet<String>> },
    // Answers whether the files have to be sealed; a refused send answers with its own event and closes `sealed`.
    GroupGate { conversation_id: String, id: String, plaintext_ok: bool, sealed: std::sync::mpsc::Sender<bool> },
    GroupSend { conversation_id: String, id: String, text: String, reply_to: Option<String>, plaintext_ok: bool, files: Option<GroupFiles> },
    Mode { conversation_id: String, peer: String },
    History { conversation_id: String, page: Page },
    // Drops this device's copy of a message request that was deleted.
    Forget { conversation_id: String },
    // The last message of every conversation, and every message with these words in it.
    Latest,
    Find { query: String },
    PushRegister(PushRequest),
    PushUnregister { host: String, relay_url: String },
    AddOwnDevice { device_id: String, done: tokio::sync::oneshot::Sender<Result<Vec<OwnDeviceAdd>, &'static str>> },
    OwnDevices,
    RemoveOwnDevice { device_id: String },
    Diagnose { conversation_id: String },
    RequestAdd { conversation_id: String },
    AskCopy { conversation_id: String, name: String },
    Codes { peer: String },
    CodesMatch { peer: String, name: String, code: String },
    SignDmPreview { key: [u8; 32] },
    GroupPositions { done: tokio::sync::oneshot::Sender<Vec<GroupPosition>> },
    HistoryRecords { done: tokio::sync::oneshot::Sender<Vec<Record>> },
    HistoryPut { records: Vec<Record>, done: tokio::sync::oneshot::Sender<Result<(), String>> },
    // While a link this device approves runs: every message it archives, for the history's tail.
    NoteArchived { host: String, to: Option<std::sync::mpsc::Sender<Noted>> },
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

const FOUND_MAX: usize = 50;

#[derive(Debug, Clone, PartialEq)]
pub enum DmEvent {
    Ready { device_id: String },
    OtherIdentity { registered: bool },
    Removed,
    History { conversation_id: String, messages: Vec<Archived>, pending: Vec<Outboxed>, page: Page },
    Latest { messages: Vec<(String, Archived)> },
    Found { query: String, messages: Vec<(String, Archived)> },
    PushRegistered { dm_preview: bool },
    // Something from somebody who isn't let in yet: kept, and nobody is told.
    Requested,
    // `live` when it came as a push rather than in a catch-up, so only those notify.
    Message { conversation_id: String, seq: u64, sender: String, device: String, at: i64, content: Content, live: bool },
    Mode { conversation_id: String, peer: String, mode: &'static str, reason: Option<&'static str> },
    Sent { conversation_id: String, id: String, seq: u64, at: i64, content: Content },
    Waiting { conversation_id: String, id: String },
    Failed { conversation_id: String, id: String, error: String },
    GroupSent { conversation_id: String, id: String, sealed: bool },
    GroupPlaintext { conversation_id: String, id: String, blocked: Vec<(String, &'static str)> },
    Undecryptable { conversation_id: String, seq: u64, reason: String },
    Lost { conversation_id: String, reason: String },
    Joined { conversation_id: String },
    Imported { conversation_id: String },
    // Failures carry the driver's code and its message for the person.
    OwnDevices(Result<Vec<OwnDevice>, (String, String)>),
    OwnDeviceRemoved { device_id: String, error: Option<(String, String)> },
    OwnDevicesChanged,
    Diagnosis { conversation_id: String, details: serde_json::Value },
    DmPreviewSigned { key: [u8; 32], signed: Result<(String, String), String> },
    // Whether the server refused this device for the account's device limit, on each start.
    DeviceLimit(bool),
    Told(String),
    Keys(BTreeMap<String, member_keys::MemberKeyState>),
    Codes { peer: String, code: Option<String>, compared_at: Option<i64>, note: Option<String> },
    Error(String),
}

impl DmEvent {
    fn codes(peer: String, code: Option<(String, Option<i64>)>, note: Option<String>) -> DmEvent {
        let (code, compared_at) = code.map_or((None, None), |(code, at)| (Some(code), at));
        DmEvent::Codes { peer, code, compared_at, note }
    }
}

enum Inbound {
    Message(Decrypted, Option<String>),
    OldSettled(String, String),
    OldReleased(String, String),
    OldKept(String, Vec<String>),
    DeviceRemoved,
    Problem(DmEvent),
    Asked(String, bool),
}

struct Inbox(UnboundedSender<Inbound>);

impl MlsEvents for Inbox {
    fn on_message(&mut self, m: Decrypted) {
        let _ = self.0.send(Inbound::Message(m, None));
    }
    fn on_device_removed(&mut self) {
        let _ = self.0.send(Inbound::DeviceRemoved);
    }
    fn on_undecryptable(&mut self, conversation_id: &str, seq: u64, reason: &str) {
        let _ = self.0.send(Inbound::Problem(DmEvent::Undecryptable { conversation_id: conversation_id.into(), seq, reason: reason.into() }));
    }
    fn on_group_lost(&mut self, conversation_id: &str, reason: &str) {
        let _ = self.0.send(Inbound::Problem(DmEvent::Lost { conversation_id: conversation_id.into(), reason: reason.into() }));
    }
    fn on_joined(&mut self, conversation_id: &str, _group_id: &str) {
        let _ = self.0.send(Inbound::Problem(DmEvent::Joined { conversation_id: conversation_id.into() }));
    }
}

struct Running {
    publish_refused: Option<String>,
    driver: Driver,
    people: Arc<PinnedPeople>,
    held: Vec<WelcomeDelivery>,
    archive: Archive,
    archive_damaged: bool,
    removed: Arc<AtomicBool>,
    started: bool,
    server_has_mls: bool,
    waiting: Vec<(Flight, Outboxed, Content)>,
    unjoined: Vec<(Flight, Outboxed, Content)>,
    resume: Vec<Outboxed>,
    // Some when the account's key here isn't this seed's; true if this device registered before that rule.
    other_identity: Option<bool>,
    keys_pending: Option<std::time::Duration>,
    pushed: std::collections::HashSet<(String, u64)>,
    host: String,
    key_states: BTreeMap<String, member_keys::MemberKeyState>,
    listed: Vec<gryt_core::protocol::Member>,
    own_key: (String, String),
    plaintext_ok: HashSet<String>,
    noting: Option<(String, std::sync::mpsc::Sender<Noted>)>,
    asks: Asks,
    sharing: VecDeque<(String, String, Content)>,
    old_task: Option<tokio::task::JoinHandle<()>>,
    predecessors_checked: Option<std::time::Instant>,
    predecessor_sealed: Option<Vec<u8>>,
    lists_seen: u8,
}

pub const OWN_IDS_KEY: &str = "mls/own-ids.json";

pub fn note_account_sign_in(store: &dyn Storage, now: i64) -> Result<(), String> {
    let mut ids: member_keys::OwnIds = store.get(OWN_IDS_KEY).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    member_keys::note_account_sign_in(&mut ids, now);
    store.put(OWN_IDS_KEY, &serde_json::to_vec(&ids).map_err(|e| e.to_string())?)
}

pub fn key(scope: &str, kind: &str) -> String {
    let safe: String = scope.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("mls/{safe}.{kind}")
}

pub const PREDECESSOR: &str = "gryt-rs-mls-predecessor-v1";

pub(crate) fn predecessors(store: &dyn Storage, seed: &[u8; 32], scope: &str) -> Vec<[u8; 32]> {
    let sealed = store.get(&key(scope, "predecessor")).ok().flatten();
    let plain = sealed.and_then(|s| gryt_core::mls_store::open_as(PREDECESSOR, seed, scope, &s).ok()).unwrap_or_default();
    plain.chunks_exact(32).map(|k| k.try_into().unwrap()).collect()
}

pub fn forget(store: &dyn Storage, scope: &str) -> Result<(), String> {
    let mut first = Ok(());
    crate::old_pending::drop_logs(store, scope);
    for kind in ["state", "archive", "seen", "removed", "asks", "predecessor", "old_groups", "old_log", "old_devices", "old_devices_gone"] {
        if let Err(e) = store.delete(&key(scope, kind)) {
            first = first.and(Err(e));
        }
    }
    first
}

pub const RESET: &str = "mls/reset-pending";

fn tag(seed: &[u8; SEED_BYTES]) -> String {
    hkdf_sha256(seed, b"", b"gryt mls reset", 16).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn change_seed(store: &dyn Storage, seed: &[u8; SEED_BYTES], scopes: &[String]) -> Result<(), String> {
    let kept = match store.seed() {
        Err(e) if e == tr(BACKUP_UNREACHABLE) => None,
        read => read?,
    };
    if kept.as_ref() == Some(seed) {
        store.put_seed(seed)?;
        for scope in scopes {
            let _ = store.delete(&key(scope, "removed"));
        }
        return Ok(());
    }
    store.put(RESET, json!({ "seed": tag(seed), "scopes": scopes }).to_string().as_bytes())?;
    if let Err(e) = store.put_seed(seed) {
        let _ = store.delete(RESET);
        return Err(e);
    }
    Ok(())
}

pub fn finish_reset(store: &dyn Storage) {
    let Ok(Some(bytes)) = store.get(RESET) else { return };
    let marker: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let Ok(stored) = store.seed() else { return };
    if stored.map(|s| tag(&s)).as_deref() == marker["seed"].as_str() {
        let scopes = marker["scopes"].as_array().into_iter().flatten().filter_map(Value::as_str);
        if !scopes.map(|scope| forget(store, scope)).fold(true, |ok, r| ok & r.is_ok()) {
            return;
        }
    }
    let _ = store.delete(RESET);
}

const CHECK_PREDECESSORS_AGAIN: std::time::Duration = std::time::Duration::from_secs(600);
const BOTH_LISTS: u8 = 3;

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(t) = &self.old_task {
            t.abort();
        }
    }
}

impl Running {
    // The old phone's leaf stays in every group until its device is off the server's list.
    async fn retire_old(&mut self, store: &dyn Storage, seed: &[u8; 32]) {
        let scope = self.people.scope.clone();
        if !self.started || !crate::old_pending::stashed(store, seed, &scope).is_empty() {
            return;
        }
        let (mut left, mut gone) = (Vec::new(), crate::old_pending::gone_devices(store, &scope));
        for old in crate::old_pending::old_devices(store, &scope) {
            if old == self.driver.device_id() {
                continue;
            }
            match self.driver.remove_own_device(&old).await {
                Ok(()) => gone.push(old),
                Err(e) if e.refusal.as_ref().is_some_and(|r| r.error == "unknown_device" || r.error == "device_removed") => gone.push(old),
                Err(_) => left.push(old),
            }
        }
        let _ = crate::old_pending::keep_old_devices(store, &scope, &left);
        let _ = crate::old_pending::keep_gone_devices(store, &scope, &gone);
    }

    async fn drop_predecessor_if_done(&mut self, store: &dyn Storage) {
        if !self.started || self.lists_seen != BOTH_LISTS || self.driver.predecessor_count() == 0 || self.predecessors_checked.is_some_and(|t| t.elapsed() < CHECK_PREDECESSORS_AGAIN) {
            return;
        }
        self.predecessors_checked = Some(std::time::Instant::now());
        let scope = self.people.scope.clone();
        let mut gone = crate::old_pending::gone_devices(store, &scope);
        gone.extend(self.driver.retired().filter(|d| !gone.contains(d)).cloned().collect::<Vec<_>>());
        if !crate::old_pending::old_devices(store, &scope).is_empty() || gone.is_empty() {
            return;
        }
        let _ = crate::old_pending::keep_gone_devices(store, &scope, &gone);
        let conversations: Vec<String> = self.people.members.lock().unwrap().keys().cloned().collect();
        let at = key(&scope, "predecessor");
        // An import can write a new one while this runs; only the one this session loaded goes.
        if !self.driver.predecessors_needed(&conversations, &gone).await && store.get(&at).ok().flatten() == self.predecessor_sealed {
            let _ = store.delete(&at);
            self.driver.set_predecessors(&[]);
        }
    }

    fn judge_keys<T>(&mut self, store: &dyn Storage, change: impl FnOnce(&mut Pins) -> T) -> Result<T, String> {
        let p = &self.people;
        let mut pins = p.pins.lock().unwrap();
        let before = pins.clone();
        let mut next = before.clone();
        let done = change(&mut next);
        let states = member_keys::evaluate(&mut next, &p.scope, None, None, &self.listed, Some(&p.me), now_ms());
        if next != before {
            *pins = save_peer_pin_changes(store, &before, &next)?;
        }
        drop(pins);
        crate::let_in::store().set_keys(&self.host, &states);
        self.key_states = states;
        Ok(done)
    }

    fn code_with(&self, peer: &str) -> Option<(String, Option<i64>)> {
        gryt_core::comparison_code::code_with((&self.own_key.0, &self.own_key.1), &self.key_states.get(peer)?.decision)
    }

    fn codes_match(&mut self, store: &dyn Storage, peer: &str, name: &str, code: &str) -> Result<(bool, String), String> {
        let decision = self.key_states.get(peer).map(|k| k.decision.clone());
        let shown = decision.as_ref().filter(|_| self.code_with(peer).is_some_and(|(now, _)| now == code)).and_then(Decision::shown_key).unwrap_or_default();
        let scope = self.people.scope.clone();
        let done = self.judge_keys(store, |pins| codes_match(pins, &scope, peer, decision.as_ref(), (&shown.0, &shown.1), now_ms()))?;
        self.driver.retry_unattributed();
        Ok((done.0 || done.1, codes_match_text(name, done)))
    }

    fn note(&self, conversation_id: &str, id: &str, seq: u64, epoch: i64) {
        let Some((host, to)) = &self.noting else { return };
        let Some(m) = self.archive.messages(conversation_id).iter().find(|m| m.message_id == id) else { return };
        let record = pairing_history::to_record(&self.people.scope, conversation_id, m);
        let _ = to.send(Noted { host: host.clone(), conversation_id: conversation_id.into(), seq, epoch, record });
    }

    fn apply(&mut self, store: &dyn Storage, seed: &[u8; 32], conversation_id: &str, sender: &str, device: &str, content: Content, at: i64) {
        self.archive.apply(conversation_id, sender, Some(device), content, at);
        self.save(store, seed);
    }

    fn save(&self, store: &dyn Storage, seed: &[u8; 32]) {
        if !self.archive_damaged && !self.removed.load(Ordering::SeqCst) {
            let _ = store.put(&key(&self.people.scope, "archive"), &self.archive.seal(seed, &self.people.scope));
        }
    }

    fn sync_outbox(&mut self, store: &dyn Storage, seed: &[u8; 32]) {
        let held = self.waiting.iter().chain(&self.unjoined).map(|(_, o, _)| o.clone());
        let outbox: Vec<Outboxed> = held.chain(self.resume.iter().cloned()).collect();
        if self.archive.outbox != outbox {
            self.archive.outbox = outbox;
            self.save(store, seed);
        }
    }

    async fn deliver(&mut self, store: &dyn Storage, seed: &[u8; 32], mut flight: Flight, o: Outboxed, content: Content, out: &mut impl FnMut(DmEvent)) {
        match self.driver.fly(&mut flight).await {
            Ok(seq) => {
                let (me, device, at) = (self.people.me.clone(), self.driver.device_id().to_string(), now_ms());
                self.apply(store, seed, &o.conversation_id, &me, &device, content.clone(), at);
                self.note(&o.conversation_id, &o.id, seq, -1);
                crate::let_in::store().wrote(&self.host, &o.conversation_id);
                out(DmEvent::Sent { conversation_id: o.conversation_id, id: o.id, seq, at, content });
            }
            Err(e) if e.code == "offline" => {
                out(DmEvent::Waiting { conversation_id: o.conversation_id.clone(), id: o.id.clone() });
                self.waiting.push((flight, o, content));
            }
            Err(e) if e.not_let_in() => {
                out(DmEvent::Waiting { conversation_id: o.conversation_id.clone(), id: o.id.clone() });
                self.unjoined.push((flight, o, content));
            }
            Err(e) => out(DmEvent::Failed { conversation_id: o.conversation_id, id: o.id, error: e.code.into() }),
        }
    }

    async fn flush(&mut self, store: &dyn Storage, seed: &[u8; 32], sender_name: &str, uploads: Option<&dyn Uploads>, out: &mut impl FnMut(DmEvent)) {
        if !self.started {
            return;
        }
        for (flight, o, content) in std::mem::take(&mut self.waiting) {
            self.send(store, seed, flight, o, content, out).await;
        }
        let members = self.people.members.lock().unwrap().clone();
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.resume).into_iter().partition(|o| members.contains_key(&o.conversation_id));
        self.resume = rest;
        for o in due {
            let mut content = o.content();
            let sent = matches!(content, Content::Message { .. }) && self.archive.messages(&o.conversation_id).iter().any(|m| m.message_id == o.id);
            let Some(peer) = members[&o.conversation_id].iter().find(|m| **m != self.people.me).cloned() else { continue };
            if !sent {
                let mut flight = Flight::for_content(&o.conversation_id, &peer, &content, Some(sender_name), &o.files).with_local(o.local.clone());
                let o = if self.holds(&o.conversation_id) { o } else { refiled(uploads, &mut flight, &mut content, o).await };
                self.send(store, seed, flight, o, content, out).await;
            }
        }
        self.sync_outbox(store, seed);
    }

    fn holds(&self, conversation_id: &str) -> bool {
        self.unjoined.iter().any(|(_, o, _)| o.conversation_id == conversation_id)
    }

    // Behind whatever of this conversation is still held, so it keeps its place and costs no welcome wait.
    async fn send(&mut self, store: &dyn Storage, seed: &[u8; 32], flight: Flight, o: Outboxed, content: Content, out: &mut impl FnMut(DmEvent)) {
        if self.holds(&o.conversation_id) {
            out(DmEvent::Waiting { conversation_id: o.conversation_id.clone(), id: o.id.clone() });
            self.unjoined.push((flight, o, content));
        } else {
            self.deliver(store, seed, flight, o, content, out).await;
        }
    }

    // A delete of a message that never went takes it back here, so the friend sees neither.
    fn take_back(&mut self, conversation_id: &str, content: &Content) -> bool {
        let Content::Delete { id } = content else { return false };
        let this = |o: &Outboxed| o.conversation_id == conversation_id && o.id == *id;
        let unsent = self.waiting.iter().chain(&self.unjoined).any(|(_, o, c)| this(o) && matches!(c, Content::Message { .. })) || self.resume.iter().any(|o| this(o) && o.is_message());
        if unsent {
            self.waiting.retain(|(_, o, _)| !this(o));
            self.unjoined.retain(|(_, o, _)| !this(o));
            self.resume.retain(|o| !this(o));
        }
        unsent
    }

    fn drop_held(&mut self, gone: impl Fn(&str) -> bool) {
        self.waiting.retain(|(_, o, _)| !gone(&o.conversation_id));
        self.unjoined.retain(|(_, o, _)| !gone(&o.conversation_id));
        self.resume.retain(|o| !gone(&o.conversation_id));
    }

    // Oldest first; once one is still not let in, the rest stay behind it without asking again.
    async fn send_held(&mut self, store: &dyn Storage, seed: &[u8; 32], conversation_id: &str, uploads: Option<&dyn Uploads>, out: &mut impl FnMut(DmEvent)) {
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.unjoined).into_iter().partition(|(_, o, _)| o.conversation_id == conversation_id);
        self.unjoined = rest;
        let mut due = due.into_iter();
        while let Some((mut flight, o, mut content)) = due.next() {
            flight.renew();
            let o = refiled(uploads, &mut flight, &mut content, o).await;
            self.deliver(store, seed, flight, o, content, out).await;
            if self.holds(conversation_id) {
                self.unjoined.extend(due);
                break;
            }
        }
        self.sync_outbox(store, seed);
    }

    fn give_up(&mut self, store: &dyn Storage, seed: &[u8; 32], out: &mut impl FnMut(DmEvent)) {
        let now = std::time::Instant::now();
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting).into_iter().partition(|(f, _, _)| f.give_up <= now);
        self.waiting = kept;
        for (_, o, _) in gone {
            out(DmEvent::Failed { conversation_id: o.conversation_id, id: o.id, error: "gave_up".into() });
        }
        self.sync_outbox(store, seed);
    }

    fn wipe(&mut self, store: &dyn Storage) {
        self.removed.store(true, Ordering::SeqCst);
        let scope = &self.people.scope;
        let _ = store.put(&key(scope, "removed"), now_ms().to_string().as_bytes());
        crate::old_pending::drop_logs(store, scope);
        for kind in ["archive", "state", "asks", "predecessor", "old_groups", "old_log", "old_devices", "old_devices_gone"] {
            let _ = store.delete(&key(scope, kind));
        }
        self.archive = Archive::default();
        self.asks = Asks::default();
    }

    fn save_asks(&self, store: &dyn Storage) {
        if let Ok(b) = serde_json::to_vec(&self.asks) {
            let _ = store.put(&key(&self.people.scope, "asks"), &b);
        }
    }

    fn peer_in(&self, conversation_id: &str) -> Option<String> {
        self.people.members.lock().unwrap().get(conversation_id).and_then(|ms| ms.iter().find(|m| **m != self.people.me).cloned())
    }

    // A device that joins a chat it already has messages from may have missed some.
    fn joined(&mut self, store: &dyn Storage, wire: &Wire, inbox: &UnboundedSender<Inbound>, conversation_id: &str) {
        let Some(peer) = self.peer_in(conversation_id).filter(|_| !self.archive.messages(conversation_id).is_empty()) else { return };
        self.asks.want(conversation_id, &peer, now_ms());
        self.save_asks(store);
        self.ask_due(store, wire, inbox);
    }

    fn ask_due(&mut self, store: &dyn Storage, wire: &Wire, inbox: &UnboundedSender<Inbound>) {
        let listed = &self.listed;
        let due = self.asks.due(now_ms(), |id| listed.iter().any(|m| m.server_user_id == id && m.status != "offline"));
        if due.is_empty() {
            return;
        }
        self.save_asks(store);
        for conversation_id in due {
            let (wire, inbox) = (wire.clone(), inbox.clone());
            tokio::spawn(async move {
                let heard = wire.call("dm:history:ask", json!({ "conversationId": conversation_id }), vec![]).await.is_ok();
                let _ = inbox.send(Inbound::Asked(conversation_id, heard));
            });
        }
    }

    fn copy_for(&mut self, conversation_id: &str, from: &str, waiting: bool, now: i64) -> Option<(String, Vec<Content>)> {
        if waiting {
            return None;
        }
        let members = self.people.members.lock().unwrap().get(conversation_id).cloned().unwrap_or_default();
        let known = matches!(self.key_states.get(from).map(|k| &k.decision), Some(Decision::Known { .. }));
        let peer = self.asks.limits.copy_to(conversation_id, &members, &self.people.me, from, known, now)?;
        Some((peer, history_ask::share(self.archive.history(conversation_id))))
    }

    fn answer_ask(&mut self, store: &dyn Storage, conversation_id: &str, from: &str) {
        // Our copy goes out as a message from us, which would answer a request that's still waiting.
        let waiting = crate::dm_feeds::store().requests().iter().any(|e| e.conversation.conversation_id == conversation_id);
        let Some((peer, batches)) = self.copy_for(conversation_id, from, waiting, now_ms()) else { return };
        self.save_asks(store);
        self.sharing.extend(batches.into_iter().map(|b| (conversation_id.to_string(), peer.clone(), b)));
    }

    async fn share_next(&mut self) {
        let Some((conversation_id, peer, batch)) = self.sharing.pop_front() else { return };
        if self.driver.send(&conversation_id, &peer, &dm_archive::encode(&batch), &[]).await.is_err() {
            self.sharing.retain(|(c, ..)| *c != conversation_id);
        }
    }

    fn admit(&mut self, store: &dyn Storage, conversation_id: &str, content: Content) -> Content {
        if !matches!(content, Content::History { .. }) {
            return content;
        }
        self.asks.answered(conversation_id);
        let members = self.people.members.lock().unwrap().get(conversation_id).cloned().unwrap_or_default();
        let archive = &self.archive;
        let content = self.asks.limits.admit(conversation_id, &members, |id| archive.messages(conversation_id).iter().any(|m| m.message_id == id), content, now_ms());
        self.save_asks(store);
        content
    }
}

async fn refiled(uploads: Option<&dyn Uploads>, flight: &mut Flight, content: &mut Content, o: Outboxed) -> Outboxed {
    match uploads {
        Some(u) if flight.refile(u, content).await => Outboxed { local: flight.local().clone(), ..Outboxed::new(&o.conversation_id, content, flight.attachment_ids(), o.at) },
        _ => o,
    }
}

const LIST_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
const PUBLISH_AGAIN_MS: u64 = 30_000;
const PUBLISH_AGAIN_MIN_MS: u64 = 1_000;
const PUBLISH_AGAIN_MAX_MS: u64 = 60_000;
const PUBLISH_BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(5 * 60);

// trap: the server drops a dm:key:publish over its rate limit without an answer, so a timeout means the same.
pub(crate) fn publish_again_after(e: &gryt_core::mls_driver::Refusal) -> Option<std::time::Duration> {
    let ms = match e.error.as_str() {
        "rate_limited" => e.body["retryAfterMs"].as_f64().filter(|ms| ms.is_finite() && *ms >= 0.0).map_or(PUBLISH_AGAIN_MS, |ms| ms.ceil() as u64),
        "timeout" => PUBLISH_AGAIN_MS,
        _ => return None,
    };
    Some(std::time::Duration::from_millis(ms.clamp(PUBLISH_AGAIN_MIN_MS, PUBLISH_AGAIN_MAX_MS)))
}

pub(crate) fn backed_off(wait: std::time::Duration, last: Option<std::time::Duration>) -> std::time::Duration {
    last.map_or(wait, |last| wait.max(last * 2)).min(PUBLISH_BACKOFF_MAX)
}

fn hold_keys(wait: std::time::Duration, scope: &str, me: &str, mls: bool, last_wait: &mut Option<(String, String, std::time::Duration)>, out: &mut impl FnMut(DmEvent)) -> (tokio::time::Instant, String, String, bool) {
    if last_wait.is_none() {
        out(DmEvent::Error(tr("This server didn't take your encryption keys yet, so messages wait. Trying again.").into()));
    }
    let wait = backed_off(wait, last_wait.as_ref().map(|w| w.2));
    *last_wait = Some((scope.into(), me.into(), wait));
    (tokio::time::Instant::now() + wait, scope.into(), me.into(), mls)
}

async fn next(later: &mut VecDeque<Input>, inputs: &mut UnboundedReceiver<Input>) -> Option<Input> {
    match later.pop_front() {
        Some(i) => Some(i),
        None => inputs.recv().await,
    }
}

#[allow(clippy::too_many_arguments)]
fn take(running: &mut Option<Running>, store: &dyn Storage, seed: &[u8; 32], m: Decrypted, old: Option<String>, out: &mut impl FnMut(DmEvent)) {
    if old.as_ref().is_some_and(|scope| running.as_ref().is_none_or(|r| r.people.scope != *scope)) {
        return;
    }
    let old = old.is_some();
    // A batch can be handed over again after a restart or a failed settle; its seq is saved with whatever it changed.
    if old && let Some(r) = running.as_mut() {
        if r.archive.old_read.get(&m.conversation_id).is_some_and(|s| *s >= m.seq) {
            return;
        }
        r.archive.old_read.insert(m.conversation_id.clone(), m.seq);
    }
    let live = !old && running.as_mut().is_some_and(|r| r.pushed.remove(&(m.conversation_id.clone(), m.seq)));
    let content = match dm_archive::read(&m.plaintext) {
        dm_archive::Read::Content(c) => c,
        dm_archive::Read::Newer => return,
        dm_archive::Read::Junk => {
            out(DmEvent::Undecryptable { conversation_id: m.conversation_id, seq: m.seq, reason: "unreadable".into() });
            return;
        }
    };
    let at = gryt_core::protocol::iso_to_ms(&m.created_at).unwrap_or_else(now_ms);
    if let Some(r) = running.as_mut().filter(|r| !crate::let_in::store().message(&r.host, &m.conversation_id, &m.sender_server_user_id, now_ms())) {
        if gryt_core::message_requests::kept(&content) {
            r.apply(&*store, &seed, &m.conversation_id, &m.sender_server_user_id, &m.sender_device_id, content, at);
            out(DmEvent::Requested);
        }
        return;
    }
    let content = match running.as_mut() {
        Some(r) => r.admit(&*store, &m.conversation_id, content),
        None => content,
    };
    if let Some(r) = running.as_mut() {
        // Only your own devices hold the key this was signed with.
        if m.sender_server_user_id == r.people.me && gryt_core::message_requests::kept(&content) {
            crate::let_in::store().wrote(&r.host, &m.conversation_id);
        }
        r.apply(&*store, &seed, &m.conversation_id, &m.sender_server_user_id, &m.sender_device_id, content.clone(), at);
        r.note(&m.conversation_id, content.id(), m.seq, m.epoch as i64);
    }
    out(DmEvent::Message { conversation_id: m.conversation_id, seq: m.seq, sender: m.sender_server_user_id, device: m.sender_device_id, at, content, live });
}

pub async fn run(host: String, seed: [u8; 32], device_name: String, wire: Wire, store: Arc<dyn Storage>, commands: UnboundedSender<Command>, mut inputs: UnboundedReceiver<Input>, mut pushes: UnboundedReceiver<Push>, uploads: Option<Arc<dyn Uploads>>, mut out: impl FnMut(DmEvent)) {
    let (inbox_tx, mut inbox) = unbounded_channel();
    let mut running: Option<Running> = None;
    let mut later: VecDeque<Input> = VecDeque::new();
    let mut members: Option<Event> = None;
    let mut publish_again: Option<(tokio::time::Instant, String, String, bool)> = None;
    let mut last_wait: Option<(String, String, std::time::Duration)> = None;
    let _ = store.delete(crate::storage::SEED_SIGNS_DM_KEY);
    loop {
        let give_up = running.as_ref().and_then(|r| r.waiting.iter().map(|(f, _, _)| f.give_up).min());
        let not_added = running.as_ref().and_then(|r| r.driver.next_due());
        let ask_at = running.as_ref().and_then(|r| r.asks.next_due()).map(|at| tokio::time::Instant::now() + std::time::Duration::from_millis(at.saturating_sub(now_ms()).max(0) as u64));
        tokio::select! {
            // trap: the server lists the requests before their messages, so its events are read before those.
            biased;
            _ = tokio::time::sleep_until(give_up.unwrap_or_else(std::time::Instant::now).into()), if give_up.is_some() => {
                if let Some(r) = running.as_mut() {
                    r.give_up(&*store, &seed, &mut out);
                }
            }
            _ = tokio::time::sleep_until(not_added.unwrap_or_else(std::time::Instant::now).into()), if not_added.is_some() => {
                if let Some(r) = running.as_mut() {
                    r.driver.run_due().await;
                }
            }
            _ = tokio::time::sleep_until(ask_at.unwrap_or_else(tokio::time::Instant::now)), if ask_at.is_some() => {
                if let Some(r) = running.as_mut() {
                    r.ask_due(&*store, &wire, &inbox_tx);
                }
            }
            input = next(&mut later, &mut inputs) => match input {
                None => return,
                Some(Input::Ready { scope, me, mls }) => {
                    if store.get(&key(&scope, "removed")).ok().flatten().is_some() {
                        crate::old_pending::drop_logs(&*store, &scope);
                        for kind in ["archive", "state", "asks", "predecessor", "old_groups", "old_log", "old_devices", "old_devices_gone"] {
                            let _ = store.delete(&key(&scope, kind));
                        }
                        (publish_again, last_wait, running) = (None, None, None);
                        out(DmEvent::Removed);
                        continue;
                    }
                    let held = publish_again.as_ref().is_some_and(|p| p.1 == scope && p.2 == me);
                    let same = running.as_ref().is_some_and(|r| r.people.me == me && r.people.scope == scope);
                    if let Some(waiting) = publish_again.as_mut().filter(|_| held) {
                        waiting.3 = mls;
                        if !same {
                            continue;
                        }
                    } else {
                        publish_again = None;
                    }
                    if last_wait.as_ref().is_some_and(|w| w.0 != scope || w.1 != me) {
                        last_wait = None;
                    }
                    if !same {
                        match open(&host, &seed, &device_name, &scope, &me, &wire, &store, inbox_tx.clone()).await {
                            Ok(Err(wait)) => {
                                publish_again = Some(hold_keys(wait, &scope, &me, mls, &mut last_wait, &mut out));
                                running = None;
                                continue;
                            }
                            Ok(Ok(r)) => {
                                match r.keys_pending {
                                    Some(wait) => publish_again = Some(hold_keys(wait, &scope, &me, mls, &mut last_wait, &mut out)),
                                    None => last_wait = None,
                                }
                                if r.archive_damaged {
                                    out(DmEvent::Error(tr("The saved messages couldn't be opened, so new ones aren't saved.").into()));
                                }
                                if let Some(e) = &r.publish_refused {
                                    out(DmEvent::Error(e.clone()));
                                }
                                running = Some(r);
                            }
                            Err(e) => { out(DmEvent::Error(e)); continue; }
                        }
                    }
                    let r = running.as_mut().expect("opened above");
                    r.server_has_mls = mls;
                    let _ = commands.send(Command::ListDirectMessages);
                    if let Some(registered) = r.other_identity {
                        out(DmEvent::OtherIdentity { registered });
                        if !registered {
                            continue;
                        }
                    }
                    // A Welcome is used up once it's read, so whose it is has to be known before the driver starts.
                    if let Some(e) = members.take() && let Err(error) = session_event(r, &*store, e).await {
                        out(DmEvent::Error(error));
                    }
                    let until = tokio::time::Instant::now() + LIST_WAIT;
                    while let Ok(Some(input)) = tokio::time::timeout_at(until, inputs.recv()).await {
                        let Input::Session(e) = input else { later.push_back(input); continue };
                        let listed = matches!(e, Event::DirectMessages { .. });
                        if let Err(error) = session_event(r, &*store, e).await {
                            out(DmEvent::Error(error));
                        }
                        if listed {
                            break;
                        }
                    }
                    let groups = crate::old_pending::stashed(&*store, &seed, &scope);
                    if let Some(t) = r.old_task.take() {
                        t.abort();
                    }
                    if !groups.is_empty() {
                        r.driver.keep_logs(groups.iter().map(|g| g.conversation_id.clone()));
                        let (tx, at) = (inbox_tx.clone(), scope.clone());
                        r.old_task = Some(tokio::spawn(crate::old_pending::recover(wire.clone(), store.clone(), seed, r.people.clone(), move |found| {
                            let _ = tx.send(match found {
                                crate::old_pending::Found::Message(m) => Inbound::Message(m, Some(at.clone())),
                                crate::old_pending::Found::Settled(c) => Inbound::OldSettled(at.clone(), c),
                                crate::old_pending::Found::Released(c) => Inbound::OldReleased(at.clone(), c),
                                crate::old_pending::Found::Kept(c) => Inbound::OldKept(at.clone(), c),
                            });
                        })));
                    }
                    match r.driver.start().await {
                        Ok(()) => {
                            r.started = true;
                            out(DmEvent::DeviceLimit(false));
                            out(DmEvent::Ready { device_id: r.driver.device_id().into() });
                            r.flush(&*store, &seed, &device_name, uploads.as_deref(), &mut out).await;
                            r.retire_old(&*store, &seed).await;
                            r.drop_predecessor_if_done(&*store).await;
                        }
                        Err(e) => {
                            out(DmEvent::DeviceLimit(e.error == "too_many_devices"));
                            out(DmEvent::Error(e.to_string()));
                        }
                    }
                }
                Some(Input::Session(e)) => if let Some(r) = running.as_mut() {
                    let listed = matches!(e, Event::DirectMessages { .. } | Event::DirectOpened(_));
                    let a_list = matches!(e, Event::DirectMessages { .. } | Event::MessageRequests(_));
                    let who_is_on = matches!(e, Event::Members(_));
                    let requests = crate::dm_feeds::store().requests().len();
                    if let Err(error) = session_event(r, &*store, e).await {
                        out(DmEvent::Error(error));
                    }
                    if who_is_on {
                        r.ask_due(&*store, &wire, &inbox_tx);
                    }
                    // Somebody's key changed, so their chat may have to be answered again.
                    if requests != crate::dm_feeds::store().requests().len() {
                        out(DmEvent::Requested);
                    }
                    out(DmEvent::Keys(r.key_states.clone()));
                    if listed {
                        r.flush(&*store, &seed, &device_name, uploads.as_deref(), &mut out).await;
                    }
                    if a_list {
                        r.drop_predecessor_if_done(&*store).await;
                    }
                } else if matches!(e, Event::Members(_)) {
                    members = Some(e);
                },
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
                Some(Input::PushUnregister { host, relay_url }) => {
                    let mut state = load_push(&*store);
                    let Ok(install_id) = install_id(&*store) else { continue };
                    if let Some(payload) = push_client::unregister(&mut state, &relay_url, &host, "", &install_id).await {
                        let _ = save_push(&*store, &state);
                        let _ = commands.send(Command::PushUnregister(payload));
                    }
                }
                Some(Input::AddOwnDevice { device_id, done }) => {
                    let r = match running.as_mut() {
                        Some(r) => r.driver.add_own_device(&device_id, &[], |_, _| {}).await.map_err(|e| e.code),
                        None => Err("not_ready"),
                    };
                    let _ = done.send(r);
                }
                Some(Input::GroupPositions { done }) => {
                    let _ = done.send(running.as_mut().map(|r| r.driver.group_positions()).unwrap_or_default());
                }
                Some(Input::HistoryRecords { done }) => {
                    let records = running.as_ref().map(|r| {
                        r.archive.conversations.iter().flat_map(|(c, ms)| ms.iter().map(|m| pairing_history::to_record(&r.people.scope, c, m))).collect()
                    });
                    let _ = done.send(records.unwrap_or_default());
                }
                Some(Input::HistoryPut { records, done }) => {
                    let Some(r) = running.as_mut() else { let _ = done.send(Err("not_ready".into())); continue };
                    if r.archive_damaged {
                        let _ = done.send(Err(tr("This device's message archive isn't open.").into()));
                        continue;
                    }
                    for rec in records.iter().filter(|rec| rec.scope == r.people.scope) {
                        if let Some(m) = pairing_history::from_record(rec) {
                            r.archive.adopt(&rec.conversation_id, m);
                        }
                    }
                    r.save(&*store, &seed);
                    crate::let_in::store().wrote_all(&r.host, &r.archive);
                    out(DmEvent::Requested);
                    let _ = done.send(Ok(()));
                }
                Some(Input::NoteArchived { host, to }) => {
                    if let Some(r) = running.as_mut() {
                        r.noting = to.map(|to| (host, to));
                    }
                }
                Some(Input::History { conversation_id, page }) => {
                    let (messages, pending) = running.as_ref().map_or_else(Default::default, |r| {
                        let pending = r.archive.outbox.iter().filter(|o| o.conversation_id == conversation_id && o.is_message()).cloned().collect();
                        (r.archive.messages(&conversation_id).to_vec(), pending)
                    });
                    out(DmEvent::History { conversation_id, messages, pending, page });
                }
                Some(Input::Forget { conversation_id }) => if let Some(r) = running.as_mut() {
                    r.archive.conversations.remove(&conversation_id);
                    r.drop_held(|c| c == conversation_id);
                    r.sync_outbox(&*store, &seed);
                    r.save(&*store, &seed);
                },
                Some(Input::Latest) => {
                    let last = |r: &Running| r.archive.conversations.iter().filter_map(|(c, ms)| Some((c.clone(), ms.last()?.clone()))).collect();
                    out(DmEvent::Latest { messages: running.as_ref().map(last).unwrap_or_default() });
                }
                Some(Input::Find { query }) => {
                    let messages = running.as_ref().map(|r| r.archive.find(&query, FOUND_MAX)).unwrap_or_default();
                    out(DmEvent::Found { query, messages });
                }
                Some(Input::Send { conversation_id, content, local }) => {
                    let failed = |error: &str| DmEvent::Failed { conversation_id: conversation_id.clone(), id: content.id().into(), error: error.into() };
                    let Some(r) = running.as_mut() else { out(failed("not_ready")); continue };
                    if r.take_back(&conversation_id, &content) {
                        r.sync_outbox(&*store, &seed);
                        out(DmEvent::Sent { id: content.id().into(), conversation_id, seq: 0, at: now_ms(), content });
                        continue;
                    }
                    let peer = r.people.members.lock().unwrap().get(&conversation_id).and_then(|ms| ms.iter().find(|m| **m != r.people.me).cloned());
                    let Some(peer) = peer else { out(failed("unknown_conversation")); continue };
                    if r.other_identity == Some(false) {
                        out(failed("other_identity"));
                        continue;
                    }
                    let files: Vec<String> = match &content {
                        Content::Message { attachments: Some(a), .. } => a.keys().cloned().collect(),
                        _ => Vec::new(),
                    };
                    let o = Outboxed { local: local.clone(), ..Outboxed::new(&conversation_id, &content, &files, now_ms()) };
                    let flight = Flight::for_content(&o.conversation_id, &peer, &content, Some(&device_name), &files).with_local(local);
                    if r.holds(&o.conversation_id) {
                        r.send_held(&*store, &seed, &o.conversation_id, uploads.as_deref(), &mut out).await;
                    }
                    r.send(&*store, &seed, flight, o, content, &mut out).await;
                    r.sync_outbox(&*store, &seed);
                }
                Some(Input::Import { conversation_id, content, attachment_ids, done }) => {
                    let Some(r) = running.as_mut().filter(|r| r.started) else { let _ = done.send(Err(tr("Encrypted messages aren't ready on this server yet.").into())); continue };
                    let peer = r.people.members.lock().unwrap().get(&conversation_id).and_then(|ms| ms.iter().find(|m| **m != r.people.me).cloned());
                    let Some(peer) = peer else { let _ = done.send(Err(tr("This conversation isn't ready to send to.").into())); continue };
                    let mut flight = Flight::for_content(&conversation_id, &peer, &content, None, &attachment_ids);
                    let sent = match r.driver.fly(&mut flight).await {
                        Ok(_) => {
                            let (me, device) = (r.people.me.clone(), r.driver.device_id().to_string());
                            r.apply(&*store, &seed, &conversation_id, &me, &device, content, now_ms());
                            out(DmEvent::Imported { conversation_id });
                            Ok(())
                        }
                        Err(e) => Err(gryt_core::mls_notice::import_failure(e.code)),
                    };
                    let _ = done.send(sent);
                }
                Some(Input::Imported { conversation_id, sender, id, entries, at }) => if let Some(r) = running.as_mut() {
                    r.archive.apply(&conversation_id, &sender, None, Content::Import { id, entries }, at);
                    r.save(&*store, &seed);
                    out(DmEvent::Imported { conversation_id });
                },
                Some(Input::Ids { conversation_id, done }) => {
                    let _ = done.send(running.as_ref().map(|r| r.archive.messages(&conversation_id).iter().map(|m| m.message_id.clone()).collect()).unwrap_or_default());
                }
                Some(Input::GroupGate { conversation_id, id, plaintext_ok, sealed }) => {
                    let Some(r) = running.as_mut() else { out(DmEvent::Failed { conversation_id, id, error: "not_ready".into() }); continue };
                    match group_gate(r, &seed, &conversation_id, &id, plaintext_ok) {
                        Ok((decision, _)) => drop(sealed.send(matches!(decision, gryt_core::sealed_message::SealDecision::Seal(_)))),
                        Err(event) => out(event),
                    }
                }
                Some(Input::GroupSend { conversation_id, id, text, reply_to, plaintext_ok, files }) => {
                    let Some(r) = running.as_mut() else { out(DmEvent::Failed { conversation_id, id, error: "not_ready".into() }); continue };
                    let sent = group_gate(r, &seed, &conversation_id, &id, plaintext_ok).and_then(|(decision, keys)| {
                        let (command, sealed) = group_command(&decision, &keys, &conversation_id, &text, reply_to, files).map_err(|error| DmEvent::Failed { conversation_id: conversation_id.clone(), id: id.clone(), error: error.into() })?;
                        let _ = commands.send(command);
                        Ok(DmEvent::GroupSent { conversation_id, id, sealed })
                    });
                    out(sent.unwrap_or_else(|event| event));
                }
                Some(Input::OwnDevices) => {
                    let Some(r) = running.as_mut() else { out(DmEvent::OwnDevices(Err(not_ready()))); continue };
                    out(DmEvent::OwnDevices(r.driver.own_devices().await.map_err(|e| (e.code.into(), e.message))));
                }
                Some(Input::RemoveOwnDevice { device_id }) => {
                    let error = match running.as_mut() {
                        Some(r) => r.driver.remove_own_device(&device_id).await.err().map(|e| (e.code.to_string(), e.message)),
                        None => Some(not_ready()),
                    };
                    out(DmEvent::OwnDeviceRemoved { device_id, error });
                }
                Some(Input::Diagnose { conversation_id }) => {
                    let details = match running.as_mut() {
                        Some(r) => r.driver.diagnose(&conversation_id).await,
                        None => serde_json::Value::Null,
                    };
                    out(DmEvent::Diagnosis { conversation_id, details });
                }
                Some(Input::RequestAdd { conversation_id }) => if let Some(r) = running.as_mut() {
                    if let Err(e) = r.driver.request_add(&conversation_id).await {
                        out(DmEvent::Told(trf!("Couldn't ask to be added: {why}", why = e.message)));
                    }
                },
                Some(Input::AskCopy { conversation_id, name }) => {
                    let asked = wire.call("dm:history:ask", json!({ "conversationId": conversation_id }), vec![]).await;
                    if let Some(r) = running.as_mut() && let Some(peer) = r.peer_in(&conversation_id) {
                        r.asks.again(&conversation_id, &peer, now_ms());
                        r.asks.sent(&conversation_id, asked.is_ok(), now_ms());
                        r.save_asks(&*store);
                    }
                    let text = match asked {
                        Ok(_) => gryt_core::mls_notice::asked_text(&name),
                        Err(e) => trf!("Couldn't ask: {why}", why = e.message),
                    };
                    out(DmEvent::Told(text));
                }
                Some(Input::Codes { peer }) => {
                    let code = running.as_ref().and_then(|r| r.code_with(&peer));
                    out(DmEvent::codes(peer, code, None));
                }
                Some(Input::CodesMatch { peer, name, code }) => if let Some(r) = running.as_mut() {
                    let note = match r.codes_match(&*store, &peer, &name, &code) {
                        Ok((true, text)) => { out(DmEvent::Told(text)); None }
                        Ok((false, text)) | Err(text) => Some(text),
                    };
                    out(DmEvent::Keys(r.key_states.clone()));
                    let code = r.code_with(&peer);
                    out(DmEvent::codes(peer, code, note));
                },
                Some(Input::SignDmPreview { key }) => {
                    let signed = running.as_ref().filter(|r| r.started).map(|r| {
                        let (device_id, sign_key) = (r.driver.device_id().to_string(), r.driver.sign_key());
                        let sig = gryt_core::dm_preview::sign_key(&sign_key, &device_id, &key);
                        (device_id, sig)
                    });
                    out(DmEvent::DmPreviewSigned { key, signed: signed.ok_or_else(|| "not_ready".to_string()) });
                }
                Some(Input::Mode { conversation_id, peer }) => {
                    let Some(r) = running.as_mut() else { out(DmEvent::Mode { conversation_id, peer, mode: "refused", reason: Some("not_ready") }); continue };
                    let (mode, reason) = match r.driver.mode_for(&conversation_id, &peer, r.server_has_mls).await {
                        Ok(SealingMode::Mls) => ("mls", None),
                        Ok(SealingMode::SealedV1(why)) => ("sealed_v1", Some(why)),
                        Ok(SealingMode::Refused(why)) => ("refused", Some(why)),
                        Err(e) => ("refused", Some(e.code)),
                    };
                    out(DmEvent::Mode { conversation_id, peer, mode, reason });
                }
            },
            _ = tokio::time::sleep_until(publish_again.as_ref().map_or_else(tokio::time::Instant::now, |p| p.0)), if publish_again.is_some() => {
                if let Some((_, scope, me, mls)) = publish_again.take() {
                    let removed = store.get(&key(&scope, "removed")).ok().flatten().is_some();
                    match running.as_mut().filter(|r| r.people.scope == scope && r.people.me == me && r.keys_pending.is_some() && !removed && !r.removed.load(Ordering::SeqCst)) {
                        Some(r) => {
                            r.keys_pending = match publish_keys(&seed, &device_name, &scope, &me, &wire, &store).await {
                                Ok(KeysPublished { again: Some(wait), .. }) => Some(wait),
                                Ok(KeysPublished { refused: Some(e), .. }) | Err(e) => { out(DmEvent::Error(e)); None }
                                Ok(p) => {
                                    if !p.unlinked {
                                        r.other_identity = None;
                                    }
                                    if let Some(signer) = &p.identity {
                                        r.own_key.0 = signer.public_jwk().thumbprint();
                                    }
                                    last_wait = None;
                                    None
                                }
                            };
                            if let Some(wait) = r.keys_pending {
                                publish_again = Some(hold_keys(wait, &scope, &me, mls, &mut last_wait, &mut out));
                            }
                        }
                        None => later.push_back(Input::Ready { scope, me, mls }),
                    }
                }
            }
            Some(p) = pushes.recv() => if let Some(r) = running.as_mut() {
                let mine = p.name == "mls:devices:changed" && p.data.first().is_some_and(|v| v["serverUserId"] == r.people.me.as_str());
                if let Err(e) = push(r, &*store, p, &commands).await {
                    out(DmEvent::Error(e));
                }
                if mine {
                    out(DmEvent::OwnDevicesChanged);
                }
            },
            Some(inbound) = inbox.recv() => match inbound {
                Inbound::Problem(e) => {
                    let joined = match &e { DmEvent::Joined { conversation_id } => Some(conversation_id.clone()), _ => None };
                    if let (Some(c), Some(r)) = (&joined, running.as_mut()) {
                        r.joined(&*store, &wire, &inbox_tx, c);
                    }
                    out(e);
                    if let (Some(c), Some(r)) = (joined, running.as_mut()) {
                        r.send_held(&*store, &seed, &c, uploads.as_deref(), &mut out).await;
                    }
                }
                Inbound::Asked(conversation_id, heard) => if let Some(r) = running.as_mut() {
                    r.asks.sent(&conversation_id, heard, now_ms());
                    r.save_asks(&*store);
                },
                Inbound::OldSettled(scope, c) => if let Some(r) = running.as_mut().filter(|r| r.people.scope == scope) {
                    if !r.archive_damaged && !r.removed.load(Ordering::SeqCst) && store.put(&key(&scope, "archive"), &r.archive.seal(&seed, &scope)).is_ok() {
                        if crate::old_pending::settle(&*store, &seed, &scope, &c).is_ok() {
                            r.driver.release_log(&c);
                        }
                        r.retire_old(&*store, &seed).await;
                    }
                },
                Inbound::OldReleased(scope, c) => if let Some(r) = running.as_mut().filter(|r| r.people.scope == scope) {
                    if crate::old_pending::settle(&*store, &seed, &scope, &c).is_ok() {
                        r.driver.release_log(&c);
                        r.retire_old(&*store, &seed).await;
                    }
                },
                Inbound::OldKept(scope, c) => if let Some(r) = running.as_mut().filter(|r| r.people.scope == scope) {
                    r.driver.keep_logs(c);
                },
                Inbound::DeviceRemoved => if let Some(r) = running.as_mut() {
                    r.wipe(&*store);
                    (publish_again, last_wait, running) = (None, None, None);
                    out(DmEvent::Removed);
                },
                Inbound::Message(m, old) => {
                    take(&mut running, &*store, &seed, m, old, &mut out);
                }
            },
            _ = std::future::ready(()), if running.as_ref().is_some_and(|r| !r.sharing.is_empty()) => {
                if let Some(r) = running.as_mut() {
                    r.share_next().await;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn group_gate(r: &mut Running, seed: &[u8; 32], conversation_id: &str, id: &str, plaintext_ok: bool) -> Result<(gryt_core::sealed_message::SealDecision, gryt_core::seed::DmKeyPair), DmEvent> {
    use gryt_core::sealed_message::{self as sm, SealDecision};
    let failed = |error: &str| DmEvent::Failed { conversation_id: conversation_id.into(), id: id.into(), error: error.into() };
    let members = r.people.members.lock().unwrap().get(conversation_id).cloned().ok_or_else(|| failed("unknown_conversation"))?;
    let keys = gryt_core::seed::dm_key_pair(seed, &r.people.scope).map_err(|_| failed("no_key"))?;
    let decision = sm::decide_for_members(members.iter().map(String::as_str), &r.key_states, Some((&r.people.me, keys.public_key)));
    if let SealDecision::Plaintext(blocked) = &decision {
        let mut who: Vec<String> = blocked.iter().map(|(m, b)| format!("{m}:{}", b.as_str())).collect();
        who.sort();
        let gate = format!("{conversation_id}::{}", who.join("|"));
        if plaintext_ok {
            r.plaintext_ok.insert(gate);
        } else if !blocked.is_empty() && !r.plaintext_ok.contains(&gate) {
            let blocked = blocked.iter().map(|(m, b)| (m.clone(), b.as_str())).collect();
            return Err(DmEvent::GroupPlaintext { conversation_id: conversation_id.into(), id: id.into(), blocked });
        }
    }
    Ok((decision, keys))
}

// Files uploaded one way never go out the other, even if a member's key changed meanwhile.
fn group_command(decision: &gryt_core::sealed_message::SealDecision, keys: &gryt_core::seed::DmKeyPair, conversation_id: &str, text: &str, reply_to: Option<String>, files: Option<GroupFiles>) -> Result<(Command, bool), &'static str> {
    use gryt_core::sealed_message::{self as sm, SealDecision};
    let conversation = conversation_id.to_string();
    let (plain, keyed) = match (decision, files) {
        (_, None) => Default::default(),
        (SealDecision::Plaintext(_), Some(GroupFiles::Plain(ids))) => (ids, BTreeMap::new()),
        (SealDecision::Seal(_), Some(GroupFiles::Sealed(keyed))) => (Vec::new(), keyed),
        _ => return Err("keys_changed"),
    };
    if let SealDecision::Plaintext(_) = decision {
        return Ok((Command::Send { thread_id: None, conversation_id: conversation, text: text.into(), reply_to, attachments: plain }, false));
    }
    let sealed = sm::seal_for_conversation(text, conversation_id, keys, decision, &keyed).ok().flatten().ok_or("seal_failed")?;
    Ok((Command::SendSealed { conversation_id: conversation, sealed, reply_to, attachments: keyed.into_keys().collect() }, true))
}

async fn push_register(store: &dyn Storage, p: &PushRequest, device: Option<(&str, &[u8; 32])>) -> Result<serde_json::Value, String> {
    let install_id = install_id(store)?;
    let mut state = load_push(store);
    let relay = Relay { url: &p.relay_url, android: p.android, sandbox: p.sandbox };
    // trap: Session::emit fills in the real access token.
    let r = Registration { access_token: "", install_id: &install_id, muted: &p.muted, loud: &p.loud, everyone: p.everyone, dm_text: p.dm_text, device };
    let payload = push_client::register(&mut state, &relay, &p.host, &p.token, now_ms(), &r, &mut rand_core::OsRng).await.ok_or(tr("The push relay didn't give this phone a capability."))?;
    save_push(store, &state)?;
    Ok(payload)
}

struct KeysPublished {
    identity: Option<gryt_core::identity::Identity>,
    unlinked: bool,
    refused: Option<String>,
    again: Option<std::time::Duration>,
}

async fn publish_keys(seed: &[u8; 32], device_name: &str, scope: &str, me: &str, wire: &Wire, store: &Arc<dyn Storage>) -> Result<KeysPublished, String> {
    let imported = crate::storage::imported_keys(&**store, seed)?.into_iter().find(|k| k.scope == scope).map(|k| k.identity);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut ids: member_keys::OwnIds = store.get(OWN_IDS_KEY).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let p = match member_keys::publish_own(wire, seed, scope, me, imported, &mut ids, device_name, now).await {
        Err(e) => return Ok(KeysPublished { identity: Some(gryt_core::seed::local_identity(seed, scope)?), unlinked: false, refused: Some(e), again: None }),
        Ok(p) => p,
    };
    store.put(OWN_IDS_KEY, &serde_json::to_vec(&ids).map_err(|e| e.to_string())?)?;
    let again = p.result.as_ref().err().and_then(publish_again_after);
    match p.result {
        Err(e) if again.is_none() && !p.unlinked => Err(e.to_string()),
        // An unlinked device with its own key here registers nothing new, as the app does (GRYT-1868).
        _ => Ok(KeysPublished { identity: p.identity, unlinked: p.unlinked, refused: None, again }),
    }
}

async fn open(host: &str, seed: &[u8; 32], device_name: &str, scope: &str, me: &str, wire: &Wire, store: &Arc<dyn Storage>, inbox: UnboundedSender<Inbound>) -> Result<Result<Running, std::time::Duration>, String> {
    let sealed = store.get(&key(scope, "state"))?;
    let published = publish_keys(seed, device_name, scope, me, wire, store).await?;
    let registered = sealed.is_some();
    // A device registered before the other key was bound keeps working while the account fallback waits.
    let keys_pending = published.again.filter(|_| published.unlinked && registered);
    if let Some(wait) = published.again.filter(|_| keys_pending.is_none()) {
        return Ok(Err(wait));
    }
    let (other_identity, publish_refused) = (published.unlinked.then_some(registered), published.refused);
    let signer = published.identity.map_or_else(|| gryt_core::seed::local_identity(seed, scope), Ok)?;
    let own_key = (signer.public_jwk().thumbprint(), gryt_core::identity::b64url(&gryt_core::seed::dm_key_pair(seed, scope)?.public_key));
    let (archive, archive_damaged) = match store.get(&key(scope, "archive")) {
        Ok(None) => (Archive::default(), false),
        Ok(Some(b)) => Archive::open(seed, scope, &b).map_or_else(|_| (Archive::default(), true), |a| (a, false)),
        Err(_) => (Archive::default(), true),
    };
    let seen_key = key(scope, "seen");
    let seen_store = store.clone();
    let people = Arc::new(PinnedPeople {
        pins: Arc::new(Mutex::new(load_peer_pins(&**store)?)),
        scope: scope.into(),
        me: me.into(),
        own_person_key: gryt_core::person_key::derive(seed, scope)?.public_key,
        require_proof: false,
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
    let mut driver = Driver::open(sealed.as_deref(), *seed, scope, device_name, me, wire.clone(), people.clone(), Box::new(Inbox(inbox)), save)?;
    driver.set_predecessors(&predecessors(&**store, seed, scope));
    let predecessor_sealed = store.get(&key(scope, "predecessor")).ok().flatten();
    let resume = archive.outbox.clone();
    let asks = store.get(&key(scope, "asks")).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    Ok(Ok(Running { driver, people, held: Vec::new(), archive, archive_damaged, removed, started: false, server_has_mls: false, waiting: Vec::new(), unjoined: Vec::new(), resume, other_identity, keys_pending, publish_refused, pushed: Default::default(), host: host.into(), key_states: BTreeMap::new(), listed: Vec::new(), own_key, plaintext_ok: HashSet::new(), noting: None, asks, sharing: VecDeque::new(), old_task: None, predecessors_checked: None, predecessor_sealed, lists_seen: 0 }))
}

async fn session_event(r: &mut Running, store: &dyn Storage, e: Event) -> Result<(), String> {
    let p = &r.people;
    match e {
        Event::Members(list) => {
            r.listed = list;
            r.judge_keys(store, |_| ())?;
        }
        Event::DirectMessages { conversations, .. } => {
            r.lists_seen |= 1;
            for c in conversations {
                p.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
            }
            take_held(r).await;
        }
        Event::MessageRequests(list) => {
            r.lists_seen |= 2;
            for c in list {
                p.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
            }
            take_held(r).await;
        }
        Event::DirectOpened(c) => {
            p.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
            take_held(r).await;
        }
        _ => return Ok(()),
    }
    // Messages that came before their sender's key was known have been waiting for this.
    r.driver.retry_unattributed();
    Ok(())
}

async fn take_held(r: &mut Running) {
    let members = r.people.members.lock().unwrap().keys().cloned().collect::<std::collections::HashSet<_>>();
    let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut r.held).into_iter().partition(|w| w.conversation_id.as_ref().is_some_and(|c| members.contains(c)));
    r.held = waiting;
    for w in ready {
        let _ = r.driver.handle_welcome(w).await;
    }
}

async fn push(r: &mut Running, store: &dyn Storage, p: Push, commands: &UnboundedSender<Command>) -> Result<(), String> {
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
            Some(e) => {
                if e.kind == "application" {
                    r.pushed.insert((e.conversation_id.clone(), e.seq));
                }
                r.driver.handle_message(e).await.map_err(|e| e.to_string())
            }
            None => Ok(()),
        },
        "mls:devices:changed" => r.driver.handle_devices_changed(v["serverUserId"].as_str().unwrap_or_default()).await.map_err(|e| e.message),
        "mls:add:requested" => {
            let s = |k: &str| v[k].as_str().unwrap_or_default();
            r.driver.handle_add_request(s("conversationId"), s("serverUserId"), s("deviceId")).await.map_err(|e| e.message)
        }
        "dm:history:asked" => {
            let s = |k: &str| v[k].as_str().unwrap_or_default();
            r.answer_ask(store, s("conversationId"), s("from"));
            Ok(())
        }
        _ => Ok(()),
    }
}

fn not_ready() -> (String, String) {
    ("not_ready".into(), tr("Encrypted messages aren't set up on this server yet.").into())
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);
    impl Storage for Memory {
        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().insert(key.into(), value.to_vec());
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

    // The keys publish, then every other call gets `answer`; the peer is listed on MLS.
    async fn mode_after_ready(answer: fn(&str) -> Value, ready: bool) -> DmEvent {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let body = match r.name.as_str() {
                    "dm:key:publish" | "mls:person:publish" => json!({ "ok": true }),
                    name => answer(name),
                };
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let (inputs, input_rx) = unbounded_channel();
        let (commands, _keep) = unbounded_channel();
        let (_pushes_tx, pushes) = unbounded_channel();
        let (events, mut event_rx) = unbounded_channel();
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 9);
        tokio::spawn(run("mode.test".into(), seed, "phone".into(), Wire::new(tx), Arc::new(Memory::default()), commands, input_rx, pushes, None, move |e| {
            let _ = events.send(e);
        }));
        if ready {
            inputs.send(Input::Ready { scope: "srv:mode".into(), me: "me".into(), mls: true }).unwrap();
        }
        inputs.send(Input::Mode { conversation_id: "c1".into(), peer: "them".into() }).unwrap();
        loop {
            let e = tokio::time::timeout(std::time::Duration::from_secs(10), event_rx.recv()).await.expect("an answer").expect("open");
            if matches!(e, DmEvent::Mode { .. }) {
                return e;
            }
        }
    }

    fn refused(error: &str) -> Value {
        json!({ "ok": false, "error": error, "message": "No." })
    }

    fn mode(mode: &'static str, reason: &'static str) -> DmEvent {
        DmEvent::Mode { conversation_id: "c1".into(), peer: "them".into(), mode, reason: Some(reason) }
    }

    #[tokio::test]
    async fn before_start_the_answer_is_not_ready() {
        assert_eq!(mode_after_ready(|_| refused("offline"), false).await, mode("refused", "not_ready"));
    }

    #[tokio::test]
    async fn a_start_that_failed_offline_never_says_the_server_has_no_mls() {
        assert_eq!(mode_after_ready(|_| refused("offline"), true).await, mode("refused", "offline"));
    }

    type Kept = (UnboundedSender<Input>, UnboundedReceiver<Command>, UnboundedSender<Push>);

    fn start_with(store: Arc<dyn Storage>, seed: [u8; 32], scope: &str, mut answer: impl FnMut(&str, &Value) -> Value + Send + 'static) -> (UnboundedReceiver<DmEvent>, Kept) {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let body = answer(&r.name, &r.payload);
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let (inputs, input_rx) = unbounded_channel();
        let (commands, commands_rx) = unbounded_channel();
        let (pushes_tx, pushes) = unbounded_channel();
        let (events, event_rx) = unbounded_channel();
        tokio::spawn(run("keys.test".into(), seed, "phone".into(), Wire::new(tx), store, commands, input_rx, pushes, None, move |e| {
            let _ = events.send(e);
        }));
        inputs.send(Input::Ready { scope: scope.into(), me: "me".into(), mls: true }).unwrap();
        (event_rx, (inputs, commands_rx, pushes_tx))
    }

    #[test]
    fn a_publish_is_tried_again_no_sooner_than_a_second_and_no_later_than_a_minute() {
        let refused = |error: &str, body: Value| gryt_core::mls_driver::Refusal { error: error.into(), message: String::new(), body };
        let after = |ms: u64| Some(std::time::Duration::from_millis(ms));
        assert_eq!(publish_again_after(&refused("rate_limited", json!({ "retryAfterMs": 0 }))), after(1_000));
        assert_eq!(publish_again_after(&refused("rate_limited", json!({ "retryAfterMs": 2_500 }))), after(2_500));
        assert_eq!(publish_again_after(&refused("rate_limited", json!({ "retryAfterMs": 1_500.2 }))), after(1_501));
        assert_eq!(publish_again_after(&refused("rate_limited", json!({ "retryAfterMs": -5 }))), after(30_000));
        assert_eq!(publish_again_after(&refused("rate_limited", json!({ "retryAfterMs": 600_000 }))), after(60_000));
        assert_eq!(publish_again_after(&refused("timeout", Value::Null)), after(30_000));
        assert_eq!(publish_again_after(&refused("wrong_member", Value::Null)), None);
    }

    #[test]
    fn each_retry_waits_twice_as_long_up_to_five_minutes() {
        let s = std::time::Duration::from_secs;
        assert_eq!(backed_off(s(30), None), s(30));
        assert_eq!(backed_off(s(30), Some(s(30))), s(60));
        assert_eq!(backed_off(s(1), Some(s(60))), s(120));
        assert_eq!(backed_off(s(60), Some(s(240))), s(300));
    }

    #[tokio::test]
    async fn a_start_while_the_keys_wait_keeps_the_wait_and_says_why() {
        let publishes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = publishes.clone();
        let answer = move |name: &str, _: &Value| match name {
            "dm:key:publish" => {
                counted.fetch_add(1, Ordering::SeqCst);
                json!({ "ok": false, "error": "rate_limited", "message": "Slow down.", "retryAfterMs": 60_000 })
            }
            _ => json!({ "ok": true }),
        };
        let (mut events, kept) = start_with(Arc::new(Memory::default()), std::array::from_fn(|i| i as u8 + 45), "srv:wait", answer);
        let first = tokio::time::timeout(std::time::Duration::from_secs(10), events.recv()).await.expect("told").expect("open");
        assert!(matches!(first, DmEvent::Error(_)), "{first:?}");
        kept.0.send(Input::Ready { scope: "srv:wait".into(), me: "me".into(), mls: true }).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(publishes.load(Ordering::SeqCst), 1);
        assert!(events.try_recv().is_err(), "told once");
    }

    #[tokio::test]
    async fn publishing_the_keys_is_tried_again_after_a_rate_limit() {
        let mut tries = 0;
        let answer = move |name: &str, _: &Value| {
            tries += usize::from(name == "dm:key:publish");
            match name {
                "dm:key:publish" if tries == 1 => json!({ "ok": false, "error": "rate_limited", "message": "Slow down.", "retryAfterMs": 10 }),
                "dm:key:publish" | "mls:person:publish" => json!({ "ok": true }),
                _ => refused("too_many_devices"),
            }
        };
        let (mut events, _kept) = start_with(Arc::new(Memory::default()), std::array::from_fn(|i| i as u8 + 21), "srv:again", answer);
        while !matches!(tokio::time::timeout(std::time::Duration::from_secs(15), events.recv()).await.expect("a start").expect("open"), DmEvent::DeviceLimit(_)) {}
    }

    fn slow_down(ms: u64) -> Value {
        json!({ "ok": false, "error": "rate_limited", "message": "Slow down.", "retryAfterMs": ms })
    }

    async fn soon<T>(rx: &mut UnboundedReceiver<T>) -> T {
        tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv()).await.expect("in time").expect("open")
    }

    fn notices(events: &mut UnboundedReceiver<DmEvent>) -> usize {
        std::iter::from_fn(|| events.try_recv().ok()).filter(|e| matches!(e, DmEvent::Error(_))).count()
    }

    #[tokio::test]
    async fn each_failed_publish_waits_twice_as_long_and_says_so_once() {
        let (tried, mut tries) = unbounded_channel::<std::time::Instant>();
        let answer = move |name: &str, _: &Value| match name {
            "dm:key:publish" => {
                let _ = tried.send(std::time::Instant::now());
                slow_down(1_000)
            }
            _ => json!({ "ok": true }),
        };
        let (mut events, _kept) = start_with(Arc::new(Memory::default()), std::array::from_fn(|i| i as u8 + 57), "srv:backoff", answer);
        let (_, second, third) = (soon(&mut tries).await, soon(&mut tries).await, soon(&mut tries).await);
        assert!(third - second >= std::time::Duration::from_millis(1_900), "{:?}", third - second);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(notices(&mut events), 1);
    }

    #[tokio::test]
    async fn a_start_somewhere_else_starts_the_wait_over() {
        let (tried, mut tries) = unbounded_channel::<std::time::Instant>();
        let answer = move |name: &str, _: &Value| match name {
            "dm:key:publish" => {
                let _ = tried.send(std::time::Instant::now());
                slow_down(1_000)
            }
            _ => json!({ "ok": true }),
        };
        let (mut events, kept) = start_with(Arc::new(Memory::default()), std::array::from_fn(|i| i as u8 + 61), "srv:one", answer);
        soon(&mut tries).await;
        assert!(matches!(soon(&mut events).await, DmEvent::Error(_)));
        kept.0.send(Input::Ready { scope: "srv:two".into(), me: "me".into(), mls: true }).unwrap();
        let (moved, again) = (soon(&mut tries).await, soon(&mut tries).await);
        assert!(again - moved < std::time::Duration::from_millis(1_700), "{:?}", again - moved);
        assert_eq!(notices(&mut events), 1);
    }

    #[tokio::test]
    async fn a_removal_isnt_held_back_by_a_key_wait() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let answer = |name: &str, _: &Value| if name == "dm:key:publish" { slow_down(60_000) } else { json!({ "ok": true }) };
        let (mut events, kept) = start_with(store.clone(), std::array::from_fn(|i| i as u8 + 65), "srv:gone", answer);
        assert!(matches!(soon(&mut events).await, DmEvent::Error(_)));
        store.put(&key("srv:gone", "removed"), b"1").unwrap();
        store.put(&key("srv:gone", "asks"), b"{}").unwrap();
        kept.0.send(Input::Ready { scope: "srv:gone".into(), me: "me".into(), mls: true }).unwrap();
        let e = tokio::time::timeout(std::time::Duration::from_secs(2), events.recv()).await.expect("not held back").expect("open");
        assert_eq!(e, DmEvent::Removed);
        assert!(store.get(&key("srv:gone", "asks")).unwrap().is_none());
    }

    fn keep_predecessor(store: &dyn Storage, seed: &[u8; 32], scope: &str) {
        store.put(&key(scope, "predecessor"), &gryt_core::mls_store::seal_as(PREDECESSOR, seed, scope, &[7; 32])).unwrap();
    }

    #[test]
    fn forgetting_a_server_drops_the_old_devices_key() {
        let store = Memory::default();
        keep_predecessor(&store, &[3; 32], "srv:old");
        forget(&store, "srv:old").unwrap();
        assert_eq!(store.get(&key("srv:old", "predecessor")).unwrap(), None);
    }

    #[tokio::test]
    async fn a_removal_drops_the_old_devices_key() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 89);
        keep_predecessor(&*store, &seed, "srv:old");
        store.put(&key("srv:old", "removed"), b"1").unwrap();
        let (mut events, _kept) = start_with(store.clone(), seed, "srv:old", |_: &str, _: &Value| json!({ "ok": true }));
        while soon(&mut events).await != DmEvent::Removed {}
        assert_eq!(store.get(&key("srv:old", "predecessor")).unwrap(), None);
    }

    #[tokio::test]
    async fn opening_a_server_loads_the_old_devices_key() {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![json!({ "ok": true })], binary: vec![] });
            }
        });
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 93);
        let (inbox, _inbox_rx) = unbounded_channel();
        let opened = |store: Arc<dyn Storage>| {
            let (wire, inbox) = (Wire::new(tx.clone()), inbox.clone());
            async move { open("keys.test", &seed, "phone", "srv:old", "me", &wire, &store, inbox).await.unwrap().unwrap().driver.predecessor_count() }
        };
        assert_eq!(opened(store.clone()).await, 0);
        keep_predecessor(&*store, &seed, "srv:old");
        assert_eq!(opened(store.clone()).await, 1);
        keep_predecessor(&*store, &[1; 32], "srv:old");
        assert_eq!(opened(store).await, 0);
    }

    #[tokio::test]
    async fn a_batch_from_the_old_groups_handed_over_again_changes_nothing() {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![json!({ "ok": true })], binary: vec![] });
            }
        });
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 111);
        let (inbox, _inbox_rx) = unbounded_channel();
        let Ok(Ok(r)) = open("replay.test", &seed, "phone", "srv:replay", "me", &Wire::new(tx), &store, inbox).await else { panic!("not opened") };
        let mut running = Some(r);
        let mut out = |_: DmEvent| {};
        let msg = |seq: u64, c: Content| Decrypted { conversation_id: "c".into(), seq, epoch: 1, sender_server_user_id: "peer".into(), sender_device_id: "d".into(), plaintext: dm_archive::encode(&c), created_at: format!("2026-11-20T12:{seq:02}:00.000Z") };
        let batch = || {
            vec![
                msg(1, Content::Message { id: "m1".into(), text: "hi".into(), reply_to: None, attachments: None }),
                msg(2, Content::Message { id: "m2".into(), text: "two".into(), reply_to: None, attachments: None }),
                msg(3, Content::Edit { id: "m1".into(), text: "hi, edited on the old phone".into(), attachments: None }),
                msg(4, Content::Delete { id: "m2".into() }),
            ]
        };
        for m in batch() {
            take(&mut running, &*store, &seed, m, Some("srv:replay".into()), &mut out);
        }
        take(&mut running, &*store, &seed, msg(10, Content::Edit { id: "m1".into(), text: "newest".into(), attachments: None }), None, &mut out);
        let before = running.as_ref().unwrap().archive.messages("c").to_vec();
        assert_eq!(before.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(), ["newest"]);
        for m in batch() {
            take(&mut running, &*store, &seed, m, Some("srv:replay".into()), &mut out);
        }
        assert_eq!(running.as_ref().unwrap().archive.messages("c"), before.as_slice());
        let saved = Archive::open(&seed, "srv:replay", &store.get(&key("srv:replay", "archive")).unwrap().unwrap()).unwrap();
        assert_eq!(saved.old_read.get("c"), Some(&4));
    }

    #[tokio::test]
    async fn the_old_phone_comes_off_the_server_once_started_and_a_failed_removal_is_tried_next_time() {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        let removed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = removed.clone();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let body = match (r.name.as_str(), r.payload["deviceId"].as_str()) {
                    ("mls:device:remove", Some(d)) => {
                        seen.lock().unwrap().push(d.to_string());
                        match d {
                            "gone" => refused("unknown_device"),
                            "removed" => refused("device_removed"),
                            "offline" => refused("failed"),
                            _ => json!({ "ok": true }),
                        }
                    }
                    _ => json!({ "ok": true }),
                };
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 71);
        let (inbox, _inbox_rx) = unbounded_channel();
        let Ok(Ok(mut r)) = open("retire.test", &seed, "phone", "srv:retire", "me", &Wire::new(tx), &store, inbox).await else { panic!("not opened") };
        let this = r.driver.device_id().to_string();
        crate::old_pending::keep_old_devices(&*store, "srv:retire", &["old".into(), "gone".into(), "removed".into(), "offline".into(), this]).unwrap();
        r.retire_old(&*store, &seed).await;
        assert!(removed.lock().unwrap().is_empty(), "not before the driver started");
        r.started = true;
        r.retire_old(&*store, &seed).await;
        assert_eq!(*removed.lock().unwrap(), ["old", "gone", "removed", "offline"]);
        assert_eq!(crate::old_pending::old_devices(&*store, "srv:retire"), ["offline"]);
    }

    fn listing(kept: &Kept) {
        let conversations = vec![gryt_core::dm::Conversation { conversation_id: "c1".into(), ..Default::default() }];
        kept.0.send(Input::Session(Event::DirectMessages { conversations, allow_dms: None })).unwrap();
        kept.0.send(Input::Session(Event::MessageRequests(Vec::new()))).unwrap();
    }

    #[tokio::test]
    async fn the_old_devices_key_goes_once_the_old_device_is_gone_and_no_groupinfo_needs_it() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 103);
        keep_predecessor(&*store, &seed, "srv:old");
        crate::old_pending::keep_gone_devices(&*store, "srv:old", &["old".into()]).unwrap();
        let (_events, kept) = start_with(store.clone(), seed, "srv:old", |name: &str, _: &Value| match name {
            "mls:groupinfo:get" => json!({ "ok": false, "error": "no_group", "message": "None." }),
            "mls:devices" => json!({ "ok": true, "devices": [] }),
            _ => json!({ "ok": true }),
        });
        listing(&kept);
        for _ in 0..100 {
            if store.get(&key("srv:old", "predecessor")).unwrap().is_none() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the old device's key is still kept");
    }

    #[tokio::test]
    async fn the_old_devices_key_stays_while_no_group_shows_which_device_was_the_old_one() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 97);
        keep_predecessor(&*store, &seed, "srv:old");
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        let (_events, kept) = start_with(store.clone(), seed, "srv:old", move |name: &str, _: &Value| {
            log.lock().unwrap().push(name.to_string());
            json!({ "ok": true })
        });
        listing(&kept);
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert!(store.get(&key("srv:old", "predecessor")).unwrap().is_some());
        assert!(!asked.lock().unwrap().iter().any(|n| n == "mls:groupinfo:get"));
    }

    async fn register(store: &Arc<dyn Storage>, seed: [u8; 32], scope: &str) {
        let (_, first) = start_with(store.clone(), seed, scope, |_: &str, _: &Value| json!({ "ok": true }));
        for _ in 0..100 {
            if store.get(&key(scope, "state")).unwrap().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(store.get(&key(scope, "state")).unwrap().is_some(), "registered");
        drop(first);
    }

    async fn listed(commands: &mut UnboundedReceiver<Command>) {
        while !matches!(soon(commands).await, Command::ListDirectMessages) {}
    }

    #[tokio::test]
    async fn a_device_registered_before_keeps_working_while_the_account_fallback_waits() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 69);
        register(&store, seed, "srv:before").await;
        let answer = |name: &str, payload: &Value| match name {
            "dm:key:publish" if payload["replace"] == true => slow_down(60_000),
            "dm:key:publish" => json!({ "ok": false, "error": "other_identity", "message": "Another key." }),
            _ => json!({ "ok": true }),
        };
        let (mut events, _kept) = start_with(store, seed, "srv:before", answer);
        loop {
            match soon(&mut events).await {
                DmEvent::OtherIdentity { registered } => break assert!(registered),
                _ => {}
            }
        }
    }

    #[tokio::test]
    async fn a_fallback_that_goes_through_later_clears_the_other_key_and_a_start_meanwhile_doesnt_hurry_it() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 73);
        register(&store, seed, "srv:later").await;
        let publishes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (counted, mut replaced) = (publishes.clone(), 0);
        let answer = move |name: &str, payload: &Value| match name {
            "dm:key:publish" => {
                counted.fetch_add(1, Ordering::SeqCst);
                match payload["replace"] == true {
                    true => {
                        replaced += 1;
                        if replaced == 1 { slow_down(1_000) } else { json!({ "ok": true }) }
                    }
                    false => json!({ "ok": false, "error": "other_identity", "message": "Another key." }),
                }
            }
            _ => json!({ "ok": true }),
        };
        let (mut events, mut kept) = start_with(store, seed, "srv:later", answer);
        listed(&mut kept.1).await;
        kept.0.send(Input::Ready { scope: "srv:later".into(), me: "me".into(), mls: true }).unwrap();
        listed(&mut kept.1).await;
        assert_eq!(publishes.load(Ordering::SeqCst), 2, "a start doesn't retry before the wait");
        for _ in 0..150 {
            if publishes.load(Ordering::SeqCst) >= 4 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(publishes.load(Ordering::SeqCst), 4, "tried again after the wait");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        while events.try_recv().is_ok() {}
        kept.0.send(Input::Ready { scope: "srv:later".into(), me: "me".into(), mls: true }).unwrap();
        listed(&mut kept.1).await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!std::iter::from_fn(|| events.try_recv().ok()).any(|e| matches!(e, DmEvent::OtherIdentity { .. })));
        assert_eq!(publishes.load(Ordering::SeqCst), 4);
    }

    fn counting(publishes: &Arc<std::sync::atomic::AtomicUsize>, refusals: usize) -> impl FnMut(&str, &Value) -> Value + Send + 'static {
        let (counted, mut replaced) = (publishes.clone(), 0);
        move |name: &str, payload: &Value| match name {
            "dm:key:publish" => {
                counted.fetch_add(1, Ordering::SeqCst);
                match payload["replace"] == true {
                    true => {
                        replaced += 1;
                        if replaced <= refusals { slow_down(1_000) } else { json!({ "ok": true }) }
                    }
                    false => json!({ "ok": false, "error": "other_identity", "message": "Another key." }),
                }
            }
            _ => json!({ "ok": true }),
        }
    }

    async fn reaches(publishes: &std::sync::atomic::AtomicUsize, n: usize) -> usize {
        for _ in 0..200 {
            if publishes.load(Ordering::SeqCst) >= n {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        publishes.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn a_fallback_refused_again_is_tried_again_later() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 81);
        register(&store, seed, "srv:twice").await;
        let publishes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (_events, _kept) = start_with(store, seed, "srv:twice", counting(&publishes, 2));
        assert_eq!(reaches(&publishes, 6).await, 6);
    }

    #[tokio::test]
    async fn a_removal_during_a_fallback_wait_stops_the_publishing() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 85);
        register(&store, seed, "srv:wiped").await;
        let publishes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (mut events, mut kept) = start_with(store.clone(), seed, "srv:wiped", counting(&publishes, 1));
        listed(&mut kept.1).await;
        store.put(&key("srv:wiped", "removed"), b"1").unwrap();
        while soon(&mut events).await != DmEvent::Removed {}
        assert_eq!(publishes.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_device_removed_by_the_server_drops_the_key_wait() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 105);
        register(&store, seed, "srv:dropped").await;
        let publishes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = publishes.clone();
        let answer = move |name: &str, payload: &Value| match name {
            "dm:key:publish" => {
                counted.fetch_add(1, Ordering::SeqCst);
                if payload["replace"] == true { slow_down(5_000) } else { json!({ "ok": false, "error": "other_identity", "message": "Another key." }) }
            }
            _ => refused("device_removed"),
        };
        let (mut events, _kept) = start_with(store, seed, "srv:dropped", answer);
        while soon(&mut events).await != DmEvent::Removed {}
        tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        assert!(!std::iter::from_fn(|| events.try_recv().ok()).any(|e| e == DmEvent::Removed), "nothing comes back after the wait");
        assert_eq!(publishes.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_timer_retry_taken_with_the_imported_key_compares_codes_with_it() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let (seed, scope) = (std::array::from_fn::<u8, 32, _>(|i| i as u8 + 109), "srv:retook");
        register(&store, seed, scope).await;
        let imported = gryt_core::seed::local_identity(&std::array::from_fn::<u8, 32, _>(|i| i as u8 + 113), scope).unwrap();
        let held = imported.public_jwk().thumbprint();
        crate::storage::put_imported_keys(&*store, &seed, &[gryt_core::identity_backup::Key { scope: scope.into(), host: None, identity: imported }]).unwrap();
        let publishes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (counted, expect, mut replaced) = (publishes.clone(), held.clone(), false);
        let answer = move |name: &str, payload: &Value| match name {
            "dm:key:publish" => {
                counted.fetch_add(1, Ordering::SeqCst);
                let by = gryt_core::dm_binding::verify(payload["binding"].as_str().unwrap_or_default(), scope, None).map(|v| v.identity_thumbprint).unwrap_or_default();
                match (payload["replace"] == true, replaced && by == expect) {
                    (true, _) => {
                        replaced = true;
                        slow_down(1_000)
                    }
                    (false, true) => json!({ "ok": true }),
                    (false, false) => json!({ "ok": false, "error": "other_identity", "message": "Another key." }),
                }
            }
            _ => json!({ "ok": true }),
        };
        let (mut events, kept) = start_with(store, seed, scope, answer);
        assert_eq!(reaches(&publishes, 5).await, 5, "the timer tried the seed's key, then the imported one");
        let them_seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 117);
        let them = gryt_core::seed::local_identity(&them_seed, scope).unwrap();
        let them_dm = gryt_core::seed::dm_key_pair(&them_seed, scope).unwrap().public_key;
        let mut member: gryt_core::protocol::Member = serde_json::from_value(json!({ "serverUserId": "them" })).unwrap();
        member.dm_key_binding = Some(gryt_core::dm_binding::sign(&them, &them_dm, scope, 1));
        for _ in 0..2 {
            kept.0.send(Input::Session(Event::Members(vec![member.clone()]))).unwrap();
        }
        kept.0.send(Input::Codes { peer: "them".into() }).unwrap();
        let code = loop {
            if let DmEvent::Codes { code, .. } = soon(&mut events).await {
                break code;
            }
        };
        let own_dm = gryt_core::identity::b64url(&gryt_core::seed::dm_key_pair(&seed, scope).unwrap().public_key);
        let (them_print, them_dm) = (them.public_jwk().thumbprint(), gryt_core::identity::b64url(&them_dm));
        use gryt_core::comparison_code::{comparison_code, Side};
        let mine = Side { thumbprint: &held, dm_public_key: &own_dm, person_public_key: None };
        let theirs = Side { thumbprint: &them_print, dm_public_key: &them_dm, person_public_key: None };
        assert_eq!(code, Some(comparison_code(&mine, &theirs)));
    }

    #[tokio::test]
    async fn a_start_during_a_wait_passes_on_its_mls_answer() {
        let mut tries = 0;
        let answer = move |name: &str, _: &Value| {
            tries += usize::from(name == "dm:key:publish");
            match name {
                "dm:key:publish" if tries == 1 => slow_down(1_000),
                _ => json!({ "ok": true }),
            }
        };
        let (mut events, mut kept) = start_with(Arc::new(Memory::default()), std::array::from_fn(|i| i as u8 + 89), "srv:fresh", answer);
        assert!(matches!(soon(&mut events).await, DmEvent::Error(_)));
        kept.0.send(Input::Ready { scope: "srv:fresh".into(), me: "me".into(), mls: false }).unwrap();
        listed(&mut kept.1).await;
        kept.0.send(Input::Mode { conversation_id: "c1".into(), peer: "them".into() }).unwrap();
        loop {
            if let DmEvent::Mode { reason, .. } = soon(&mut events).await {
                break assert_eq!(reason, Some("server_without_mls"));
            }
        }
    }

    #[tokio::test]
    async fn the_comparison_code_uses_the_key_the_server_took() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let (seed, scope) = (std::array::from_fn::<u8, 32, _>(|i| i as u8 + 93), "srv:took");
        let desktop_seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 97);
        let imported = gryt_core::seed::local_identity(&desktop_seed, scope).unwrap();
        let held = imported.public_jwk().thumbprint();
        crate::storage::put_imported_keys(&*store, &seed, &[gryt_core::identity_backup::Key { scope: scope.into(), host: None, identity: imported }]).unwrap();
        let expect = held.clone();
        let answer = move |name: &str, payload: &Value| match name {
            "dm:key:publish" => match gryt_core::dm_binding::verify(payload["binding"].as_str().unwrap_or_default(), scope, None).map(|v| v.identity_thumbprint) {
                Ok(by) if by == expect => json!({ "ok": true }),
                _ => json!({ "ok": false, "error": "other_identity", "message": "Another key." }),
            },
            _ => json!({ "ok": true }),
        };
        let (mut events, mut kept) = start_with(store, seed, scope, answer);
        listed(&mut kept.1).await;
        let them_seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 101);
        let them = gryt_core::seed::local_identity(&them_seed, scope).unwrap();
        let them_dm = gryt_core::seed::dm_key_pair(&them_seed, scope).unwrap().public_key;
        let mut member: gryt_core::protocol::Member = serde_json::from_value(json!({ "serverUserId": "them" })).unwrap();
        member.dm_key_binding = Some(gryt_core::dm_binding::sign(&them, &them_dm, scope, 1));
        // Pinned on first sight; a code is only shown for a key already pinned.
        for _ in 0..2 {
            kept.0.send(Input::Session(Event::Members(vec![member.clone()]))).unwrap();
        }
        kept.0.send(Input::Codes { peer: "them".into() }).unwrap();
        let code = loop {
            if let DmEvent::Codes { code, .. } = soon(&mut events).await {
                break code;
            }
        };
        let own_dm = gryt_core::identity::b64url(&gryt_core::seed::dm_key_pair(&seed, scope).unwrap().public_key);
        let (them_print, them_dm) = (them.public_jwk().thumbprint(), gryt_core::identity::b64url(&them_dm));
        use gryt_core::comparison_code::{comparison_code, Side};
        let mine = Side { thumbprint: &held, dm_public_key: &own_dm, person_public_key: None };
        let theirs = Side { thumbprint: &them_print, dm_public_key: &them_dm, person_public_key: None };
        assert_eq!(code, Some(comparison_code(&mine, &theirs)));
    }

    #[tokio::test]
    async fn the_note_an_earlier_build_left_is_deleted() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        store.put(crate::storage::SEED_SIGNS_DM_KEY, b"{}").unwrap();
        let (_events, mut kept) = start_with(store.clone(), std::array::from_fn(|i| i as u8 + 77), "srv:note", |_: &str, _: &Value| json!({ "ok": true }));
        listed(&mut kept.1).await;
        assert!(store.get(crate::storage::SEED_SIGNS_DM_KEY).unwrap().is_none());
    }

    #[tokio::test]
    async fn an_old_app_guest_signs_its_dm_key_with_the_key_the_old_app_signed_it_with() {
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 33);
        let store = crate::storage::tests::Memory::default();
        let pins = json!({ "a.example": { "keyId": "k1", "jwk": { "kty": "EC" }, "pinnedAt": 1, "originKeyId": "k1" } });
        let values: serde_json::Map<String, Value> = [("serverPins", pins), ("servers", json!([{ "host": "a.example" }]))].into_iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
        crate::old_app::carry_over(&store, &seed, &crate::old_app::OldApp { values: &values, imported_keys: None }).unwrap();
        let (bindings, mut signed) = unbounded_channel::<String>();
        let answer = move |name: &str, payload: &Value| {
            if name == "dm:key:publish" {
                let _ = bindings.send(payload["binding"].as_str().unwrap_or_default().to_string());
            }
            json!({ "ok": true })
        };
        let _running = start_with(Arc::new(store), seed, "srv:k1", answer);
        let binding = tokio::time::timeout(std::time::Duration::from_secs(10), signed.recv()).await.expect("a publish").expect("open");
        let by = gryt_core::dm_binding::verify(&binding, "srv:k1", Some("me")).unwrap().identity_thumbprint;
        assert_eq!(by, gryt_core::seed::local_identity(&seed, "srv:k1").unwrap().public_jwk().thumbprint());
    }

    #[tokio::test]
    async fn a_message_in_a_group_this_device_isnt_in_makes_it_ask_to_be_added() {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        let (called, mut calls) = unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let body = match r.name.as_str() {
                    "dm:key:publish" | "mls:person:publish" | "mls:add:request" => json!({ "ok": true }),
                    _ => refused("too_many_devices"),
                };
                let _ = called.send(r.name.clone());
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let (inputs, input_rx) = unbounded_channel();
        let (commands, _keep) = unbounded_channel();
        let (pushes_tx, pushes) = unbounded_channel();
        let (events, mut event_rx) = unbounded_channel();
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 21);
        tokio::spawn(run("added.test".into(), seed, "phone".into(), Wire::new(tx), Arc::new(Memory::default()), commands, input_rx, pushes, None, move |e| {
            let _ = events.send(e);
        }));
        inputs.send(Input::Ready { scope: "srv:added".into(), me: "me".into(), mls: true }).unwrap();
        while !matches!(tokio::time::timeout(std::time::Duration::from_secs(10), event_rx.recv()).await.expect("a start").expect("open"), DmEvent::DeviceLimit(_)) {}
        let entry = json!({ "conversationId": "c1", "groupId": "aa", "seq": 1, "kind": "application", "epoch": 1, "senderServerUserId": "them", "senderDeviceId": "d1", "data": gryt_core::socketio::placeholder(0) });
        pushes_tx.send(Push { name: "mls:message".into(), data: vec![entry], binary: vec![vec![1]] }).unwrap();
        while tokio::time::timeout(std::time::Duration::from_secs(10), calls.recv()).await.expect("asked to be added").expect("open") != "mls:add:request" {}
    }

    #[tokio::test]
    async fn a_start_refused_for_too_many_devices_asks_the_server_about_the_peer() {
        let answer = |name: &str| match name {
            "mls:sync" => json!({ "ok": true, "registered": false, "keyPackages": { "count": 0, "lastResort": false }, "welcomes": [] }),
            "mls:devices" => json!({ "ok": true, "devices": [{ "serverUserId": "them", "deviceId": "d1" }] }),
            _ => refused("too_many_devices"),
        };
        assert_eq!(mode_after_ready(answer, true).await, mode("refused", "no_own_device"));
    }

    const FRIEND_CHAT: &str = "dm_2f3186226ca901b71ff36a6b9cd6baa0";

    async fn opened(store: Arc<dyn Storage>) -> Running {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let body = if matches!(r.name.as_str(), "dm:key:publish" | "mls:person:publish") { json!({ "ok": true }) } else { refused("too_many_devices") };
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let (inbox, _) = unbounded_channel();
        match open("copy.test", &std::array::from_fn(|i| i as u8 + 70), "phone", "srv:copy", "me", &Wire::new(tx), &store, inbox).await {
            Ok(Ok(r)) => r,
            _ => panic!("not opened"),
        }
    }

    fn pinned(known: bool) -> member_keys::MemberKeyState {
        let verified = gryt_core::dm_binding::Verified { dm_public_key: [1; 32], identity_thumbprint: "t".into(), scope: "srv:copy".into(), signed_at: 0.0, proven: true, prev: None };
        let pin = gryt_core::peer_pins::PeerPin { thumbprint: "t".into(), dm_public_key: "k".into(), person_public_key: None, first_seen_at: 0, last_seen_at: 0, compared_at: None, dm_proven_at: None, person_proven_at: None };
        let decision = if known { Decision::Known { verified, pin } } else { Decision::First(verified) };
        member_keys::MemberKeyState { decision, is_self: false, own_key_rewritten: None, person_key: gryt_core::peer_pins::PersonDecision::None, own_person_key_rewritten: None }
    }

    async fn talked() -> Running {
        let mut r = opened(Arc::new(Memory::default())).await;
        r.people.members.lock().unwrap().insert(FRIEND_CHAT.into(), vec!["me".into(), "friend".into()]);
        for (i, who) in ["me", "friend"].into_iter().enumerate() {
            r.archive.apply(FRIEND_CHAT, who, None, Content::Message { id: format!("m{i}"), text: format!("line {i}"), reply_to: None, attachments: None }, i as i64 + 1);
        }
        r
    }

    fn lines(copy: &[Content]) -> Vec<String> {
        copy.iter().flat_map(|c| if let Content::History { entries, .. } = c { entries.iter().map(|e| e.id.clone()).collect() } else { Vec::new() }).collect()
    }

    #[tokio::test]
    async fn the_phone_copies_a_chat_to_a_pinned_friend_who_asks() {
        let mut r = talked().await;
        r.key_states.insert("friend".into(), pinned(true));
        let (peer, copy) = r.copy_for(FRIEND_CHAT, "friend", false, 0).expect("a copy");
        assert_eq!((peer.as_str(), lines(&copy)), ("friend", vec!["m0".to_string(), "m1".to_string()]));
        assert!(r.copy_for(FRIEND_CHAT, "friend", false, 1).is_none(), "the next one waits");
    }

    #[tokio::test]
    async fn the_phone_keeps_its_answer_limits_across_a_relaunch() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let mut r = opened(store.clone()).await;
        r.people.members.lock().unwrap().insert(FRIEND_CHAT.into(), vec!["me".into(), "friend".into()]);
        r.archive.apply(FRIEND_CHAT, "friend", None, Content::Message { id: "m0".into(), text: "hi".into(), reply_to: None, attachments: None }, 1);
        r.answer_ask(&*store, FRIEND_CHAT, "me");
        assert!(!r.sharing.is_empty());
        let mut again = opened(store).await;
        again.people.members.lock().unwrap().insert(FRIEND_CHAT.into(), vec!["me".into(), "friend".into()]);
        assert!(again.copy_for(FRIEND_CHAT, "me", false, now_ms()).is_none());
    }

    #[tokio::test]
    async fn the_phone_copies_nothing_while_a_request_waits_or_to_a_key_only_seen_once() {
        let mut r = talked().await;
        r.key_states.insert("friend".into(), pinned(false));
        assert!(r.copy_for(FRIEND_CHAT, "friend", false, 0).is_none(), "first seen isn't known");
        r.key_states.insert("friend".into(), pinned(true));
        assert!(r.copy_for(FRIEND_CHAT, "friend", true, 0).is_none(), "a request still waiting");
        assert!(r.copy_for(FRIEND_CHAT, "friend", false, 0).is_some(), "and neither refusal used up the answer");
    }

    #[tokio::test]
    async fn the_phone_copies_nothing_when_the_server_relists_the_chat_with_someone_else() {
        let mut r = talked().await;
        r.people.members.lock().unwrap().insert(FRIEND_CHAT.into(), vec!["me".into(), "mallory".into()]);
        r.key_states.insert("mallory".into(), pinned(true));
        assert!(r.copy_for(FRIEND_CHAT, "mallory", false, 0).is_none());
        assert!(r.copy_for(FRIEND_CHAT, "me", false, 0).is_none(), "nor to my own device through her");
    }

    #[tokio::test]
    async fn a_removed_phone_forgets_its_asks() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let mut r = opened(store.clone()).await;
        r.asks.want(FRIEND_CHAT, "friend", 0);
        r.save_asks(&*store);
        r.wipe(&*store);
        assert!(r.asks.is_empty());
        assert!(store.get(&key("srv:copy", "asks")).unwrap().is_none());
    }

    fn unheard_ask(store: &Arc<dyn Storage>, scope: &str) {
        let mut asks = Asks::default();
        let then = now_ms() - 2 * 60_000;
        asks.want("dm_c", "friend", then);
        asks.due(then, |_| false);
        asks.sent("dm_c", false, then);
        store.put(&key(scope, "asks"), &serde_json::to_vec(&asks).unwrap()).unwrap();
    }

    fn chat_with_friend() -> Input {
        let who = |id: &str| gryt_core::dm::Participant { server_user_id: id.into(), ..Default::default() };
        let chat = gryt_core::dm::Conversation { conversation_id: "dm_c".into(), members: vec![who("me"), who("friend")], ..Default::default() };
        Input::Session(Event::DirectMessages { conversations: vec![chat], allow_dms: None })
    }

    fn friend_is(status: &str) -> Input {
        Input::Session(Event::Members(vec![serde_json::from_value(json!({ "serverUserId": "friend", "status": status })).unwrap()]))
    }

    fn asking(store: Arc<dyn Storage>, answers: bool) -> (UnboundedSender<Input>, UnboundedReceiver<DmEvent>, UnboundedReceiver<String>) {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        let (called, calls) = unbounded_channel::<String>();
        tokio::spawn(async move {
            let mut never = Vec::new();
            while let Some(r) = rx.recv().await {
                let _ = called.send(r.name.clone());
                let body = match (r.name.as_str(), answers) {
                    ("dm:history:ask", false) => {
                        never.push(r.reply);
                        continue;
                    }
                    ("dm:history:ask" | "dm:key:publish" | "mls:person:publish", _) => json!({ "ok": true }),
                    _ => refused("too_many_devices"),
                };
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let (inputs, input_rx) = unbounded_channel();
        let (commands, _) = unbounded_channel();
        let (_pushes, pushes) = unbounded_channel();
        let (events, event_rx) = unbounded_channel();
        tokio::spawn(run("ask.test".into(), std::array::from_fn(|i| i as u8 + 90), "phone".into(), Wire::new(tx), store, commands, input_rx, pushes, None, move |e| {
            let _ = events.send(e);
        }));
        inputs.send(Input::Ready { scope: "srv:ask".into(), me: "me".into(), mls: true }).unwrap();
        (inputs, event_rx, calls)
    }

    async fn asked_within(calls: &mut UnboundedReceiver<String>, ms: u64) -> bool {
        let until = tokio::time::Instant::now() + std::time::Duration::from_millis(ms);
        while let Ok(Some(name)) = tokio::time::timeout_at(until, calls.recv()).await {
            if name == "dm:history:ask" {
                return true;
            }
        }
        false
    }

    #[tokio::test]
    async fn an_ask_nobody_heard_goes_again_when_the_friend_comes_online_and_never_holds_up_a_send() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        unheard_ask(&store, "srv:ask");
        let (inputs, mut events, mut calls) = asking(store, false);
        while !matches!(soon(&mut events).await, DmEvent::DeviceLimit(_)) {}
        inputs.send(chat_with_friend()).unwrap();
        inputs.send(friend_is("offline")).unwrap();
        assert!(!asked_within(&mut calls, 500).await, "not while they're away");
        inputs.send(friend_is("online")).unwrap();
        assert!(asked_within(&mut calls, 5_000).await);
        inputs.send(Input::Send { conversation_id: "dm_c".into(), content: Content::Message { id: "m1".into(), text: "hi".into(), reply_to: None, attachments: None }, local: Default::default() }).unwrap();
        loop {
            match soon(&mut events).await {
                DmEvent::Sent { id, .. } | DmEvent::Waiting { id, .. } | DmEvent::Failed { id, .. } if id == "m1" => break,
                _ => {}
            }
        }
    }

    const C1: &str = "dm_fd60a157a464884446eb4fbb84592e65";

    #[derive(Default)]
    struct Lobby {
        device: String,
        key_packages: Vec<Vec<u8>>,
        welcome: Option<(Value, Vec<u8>)>,
        sends: usize,
        acked: bool,
        offline: bool,
        open: Option<Box<dyn FnMut(&[u8]) -> Option<Vec<u8>> + Send>>,
        heard: Vec<(Content, Vec<String>)>,
    }

    fn friend_seed() -> [u8; 32] {
        std::array::from_fn(|i| i as u8 * 3 + 7)
    }

    fn lobby_wire(lobby: Arc<Mutex<Lobby>>) -> Wire {
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let mut l = lobby.lock().unwrap();
                let (body, binary) = match r.name.as_str() {
                    "mls:keypackages:publish" => {
                        l.device = r.payload["deviceId"].as_str().unwrap_or_default().into();
                        l.key_packages.extend(r.attachments);
                        (json!({ "ok": true }), vec![])
                    }
                    "mls:sync" => {
                        let full = !l.key_packages.is_empty();
                        let counts = json!({ "unclaimed": if full { 2 } else { 0 }, "target": 2, "lastResort": full });
                        let (welcomes, binary) = l.welcome.clone().map_or((vec![], vec![]), |(w, b)| (vec![w], vec![b]));
                        (json!({ "ok": true, "registered": full, "keyPackages": counts, "welcomes": welcomes }), binary)
                    }
                    "mls:group:create" => (refused("group_exists"), vec![]),
                    "mls:groupinfo:get" => (refused("no_group_info"), vec![]),
                    "mls:devices" => (json!({ "ok": true, "devices": [] }), vec![]),
                    "mls:log:fetch" => (json!({ "ok": true, "entries": [] }), vec![]),
                    "mls:welcome:ack" => {
                        l.acked = true;
                        (json!({ "ok": true }), vec![])
                    }
                    "mls:send" if l.offline => (refused("offline"), vec![]),
                    "mls:send" => {
                        l.sends += 1;
                        let files = r.payload["attachmentIds"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                        let plain = r.attachments.first().and_then(|m| l.open.as_mut().and_then(|open| open(m)));
                        if let Some(dm_archive::Read::Content(c)) = plain.map(|p| dm_archive::read(&p)) {
                            l.heard.push((c, files));
                        }
                        (json!({ "ok": true, "seq": 1 }), vec![])
                    }
                    _ => (json!({ "ok": true }), vec![]),
                };
                drop(l);
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary });
            }
        });
        Wire::new(tx)
    }

    fn friend_adds(lobby: &Mutex<Lobby>, scope: &str) -> (Value, Vec<u8>) {
        let now = (now_ms() / 1000) as u64;
        let friend = gryt_core::mls::Mls::new(gryt_core::mls::MlsDevice::create(&friend_seed(), scope, "friend", now).unwrap(), scope, |_| true);
        let mut group = friend.create_group(None).unwrap();
        let mut l = lobby.lock().unwrap();
        let data = friend.add(&mut group, &l.key_packages[..1], now).unwrap().welcome.unwrap();
        friend.merge(&mut group).unwrap();
        let group_id: String = group.group_id().as_slice().iter().map(|b| format!("{b:02x}")).collect();
        let w = json!({ "welcomeId": "w1", "conversationId": C1, "groupId": group_id, "deviceId": l.device, "data": gryt_core::socketio::placeholder(0) });
        l.welcome = Some((w.clone(), data.clone()));
        l.open = Some(Box::new(move |m| match friend.process(&mut group, m) {
            Ok(gryt_core::mls::Processed::Application(plain, _)) => Some(plain),
            _ => None,
        }));
        (w, data)
    }

    fn start_in_lobby(store: Arc<dyn Storage>, seed: [u8; 32], scope: &str, lobby: Arc<Mutex<Lobby>>, uploads: Option<Arc<dyn Uploads>>) -> (UnboundedReceiver<DmEvent>, Kept) {
        let friend = gryt_core::identity::b64url(&gryt_core::person_key::derive(&friend_seed(), scope).unwrap().public_key);
        let pin = json!({ format!("{scope} them"): { "thumbprint": "t", "dmPublicKey": "k", "personPublicKey": friend, "lastSeenAt": 0 } });
        store.put(crate::storage::PEER_PINS_KEY, pin.to_string().as_bytes()).unwrap();
        let (inputs, input_rx) = unbounded_channel();
        let (commands, commands_rx) = unbounded_channel();
        let (pushes_tx, pushes) = unbounded_channel();
        let (events, event_rx) = unbounded_channel();
        tokio::spawn(run("lobby.test".into(), seed, "phone".into(), lobby_wire(lobby), store, commands, input_rx, pushes, uploads, move |e| {
            let _ = events.send(e);
        }));
        let c1 = serde_json::from_value(json!({ "conversation_id": C1, "members": [{ "server_user_id": "me", "nickname": "Me" }, { "server_user_id": "them", "nickname": "Them" }] })).unwrap();
        inputs.send(Input::Ready { scope: scope.into(), me: "me".into(), mls: true }).unwrap();
        inputs.send(Input::Session(Event::DirectMessages { conversations: vec![c1], allow_dms: None })).unwrap();
        (event_rx, (inputs, commands_rx, pushes_tx))
    }

    async fn until(events: &mut UnboundedReceiver<DmEvent>, want: impl Fn(&DmEvent) -> bool) {
        loop {
            let e = tokio::time::timeout(std::time::Duration::from_secs(40), events.recv()).await.expect("in time").expect("open");
            assert!(!matches!(e, DmEvent::Failed { .. }), "{e:?}");
            if want(&e) {
                return;
            }
        }
    }

    #[tokio::test]
    async fn a_heard_ask_is_a_try_and_is_kept_for_the_next_start() {
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        unheard_ask(&store, "srv:ask");
        let (inputs, mut events, mut calls) = asking(store.clone(), true);
        while !matches!(soon(&mut events).await, DmEvent::DeviceLimit(_)) {}
        inputs.send(chat_with_friend()).unwrap();
        inputs.send(friend_is("online")).unwrap();
        assert!(asked_within(&mut calls, 5_000).await);
        let saved = || store.get(&key("srv:ask", "asks")).unwrap().and_then(|b| serde_json::from_slice::<Asks>(&b).ok());
        let mut tries = 0;
        for _ in 0..50 {
            tries = saved().and_then(|a| a.get("dm_c").map(|a| a.tries)).unwrap_or(0);
            if tries == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(tries, 1);
        inputs.send(friend_is("online")).unwrap();
        assert!(!asked_within(&mut calls, 500).await, "asked once, then it waits");
    }

    fn write(id: &str) -> Input {
        Input::Send { conversation_id: C1.into(), content: Content::Message { id: id.into(), text: "hei".into(), reply_to: None, attachments: None }, local: BTreeMap::new() }
    }

    #[tokio::test]
    async fn a_message_waiting_to_be_let_in_goes_once_the_welcome_comes() {
        let (seed, lobby) = (std::array::from_fn(|i| i as u8 + 81), Arc::new(Mutex::new(Lobby::default())));
        let (mut events, kept) = start_in_lobby(Arc::new(Memory::default()), seed, "srv:letin", lobby.clone(), None);
        until(&mut events, |e| matches!(e, DmEvent::Ready { .. })).await;
        kept.0.send(write("m1")).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Waiting { id, .. } if id == "m1")).await;
        let (w, data) = friend_adds(&lobby, "srv:letin");
        kept.2.send(Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Sent { id, .. } if id == "m1")).await;
    }

    #[tokio::test]
    async fn a_message_waiting_to_be_let_in_is_kept_over_a_restart_and_goes_once_let_in() {
        let (seed, lobby) = (std::array::from_fn(|i| i as u8 + 85), Arc::new(Mutex::new(Lobby::default())));
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let (mut events, kept) = start_in_lobby(store.clone(), seed, "srv:kept", lobby.clone(), None);
        until(&mut events, |e| matches!(e, DmEvent::Ready { .. })).await;
        kept.0.send(write("m2")).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Waiting { id, .. } if id == "m2")).await;
        drop(kept);
        let saved = Archive::open(&seed, "srv:kept", &store.get(&key("srv:kept", "archive")).unwrap().expect("saved")).unwrap();
        assert_eq!(saved.outbox.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["m2"]);
        friend_adds(&lobby, "srv:kept");
        let (mut events, _kept) = start_in_lobby(store, seed, "srv:kept", lobby, None);
        until(&mut events, |e| matches!(e, DmEvent::Sent { id, .. } if id == "m2")).await;
    }

    #[tokio::test]
    async fn a_held_message_goes_before_a_later_one() {
        let (seed, lobby) = (std::array::from_fn(|i| i as u8 + 121), Arc::new(Mutex::new(Lobby::default())));
        let (mut events, kept) = start_in_lobby(Arc::new(Memory::default()), seed, "srv:order", lobby.clone(), None);
        until(&mut events, |e| matches!(e, DmEvent::Ready { .. })).await;
        kept.0.send(write("m1")).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Waiting { id, .. } if id == "m1")).await;
        friend_adds(&lobby, "srv:order");
        kept.0.send(write("m2")).unwrap();
        let mut sent = Vec::new();
        while sent.len() < 2 {
            let e = tokio::time::timeout(std::time::Duration::from_secs(40), events.recv()).await.expect("in time").expect("open");
            assert!(!matches!(e, DmEvent::Failed { .. }), "{e:?}");
            if let DmEvent::Sent { id, .. } = e {
                sent.push(id);
            }
        }
        assert_eq!(sent, ["m1", "m2"], "order");
    }

    #[tokio::test]
    async fn held_messages_after_a_restart_wait_for_one_welcome_between_them() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 125), "srv:stall", Arc::new(Mutex::new(Lobby::default())));
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let mut archive = Archive::default();
        archive.outbox = ["m1", "m2", "m3"].map(|id| Outboxed { conversation_id: C1.into(), id: id.into(), text: "hei".into(), at: 1, ..Default::default() }).to_vec();
        store.put(&key(scope, "archive"), &archive.seal(&seed, scope)).unwrap();
        let started = std::time::Instant::now();
        let (mut events, _kept) = start_in_lobby(store, seed, scope, lobby, None);
        for id in ["m1", "m2", "m3"] {
            until(&mut events, |e| matches!(e, DmEvent::Waiting { id: w, .. } if w == id)).await;
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(18), "{:?}", started.elapsed());
    }

    #[tokio::test]
    async fn deleting_a_held_message_takes_it_back_and_sends_nothing() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 129), "srv:unsend", Arc::new(Mutex::new(Lobby::default())));
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let (mut events, kept) = start_in_lobby(store.clone(), seed, scope, lobby.clone(), None);
        until(&mut events, |e| matches!(e, DmEvent::Ready { .. })).await;
        kept.0.send(write("m1")).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Waiting { id, .. } if id == "m1")).await;
        kept.0.send(Input::Send { conversation_id: C1.into(), content: Content::Delete { id: "m1".into() }, local: Default::default() }).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Sent { id, seq: 0, content: Content::Delete { .. }, .. } if id == "m1")).await;
        let saved = Archive::open(&seed, scope, &store.get(&key(scope, "archive")).unwrap().expect("saved")).unwrap();
        assert!(saved.outbox.is_empty());
        let (w, data) = friend_adds(&lobby, scope);
        kept.2.send(Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Joined { .. })).await;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert_eq!(lobby.lock().unwrap().sends, 0);
    }

    fn every_kind(files: serde_json::Map<String, Value>) -> [Content; 4] {
        [
            Content::Message { id: "m3".into(), text: "look".into(), reply_to: None, attachments: Some(files) },
            Content::Edit { id: "m3".into(), text: "look again".into(), attachments: None },
            Content::Reaction { id: "m3".into(), emoji: "👍".into(), add: true },
            Content::Delete { id: "m0".into() },
        ]
    }

    fn a_file(id: &str) -> serde_json::Map<String, Value> {
        let key = json!({ "id": "a1", "key": gryt_core::pairing_relay::b64(&[1; 32]), "iv": gryt_core::pairing_relay::b64(&[2; 12]), "mime": "image/png" });
        serde_json::Map::from_iter([(id.to_string(), key)])
    }

    #[tokio::test]
    async fn every_kind_of_send_held_offline_is_kept_over_a_restart_and_sent_whole() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 89), "srv:kinds", Arc::new(Mutex::new(Lobby::default())));
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let (mut events, kept) = start_in_lobby(store.clone(), seed, scope, lobby.clone(), None);
        until(&mut events, |e| matches!(e, DmEvent::Ready { .. })).await;
        let (w, data) = friend_adds(&lobby, scope);
        kept.2.send(Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Joined { .. })).await;
        lobby.lock().unwrap().offline = true;
        let sends = every_kind(a_file("f1"));
        for content in sends.clone() {
            kept.0.send(Input::Send { conversation_id: C1.into(), content, local: BTreeMap::new() }).unwrap();
            until(&mut events, |e| matches!(e, DmEvent::Waiting { .. })).await;
        }
        drop(kept);
        let saved = Archive::open(&seed, scope, &store.get(&key(scope, "archive")).unwrap().expect("saved")).unwrap();
        assert_eq!(saved.outbox.iter().map(|o| o.content()).collect::<Vec<_>>(), sends);
        lobby.lock().unwrap().offline = false;
        let (_events, _kept) = start_in_lobby(store, seed, scope, lobby.clone(), None);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while lobby.lock().unwrap().heard.len() < 4 && std::time::Instant::now() < until {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let files = |n: usize| if n == 0 { vec!["f1".to_string()] } else { vec![] };
        let want: Vec<(Content, Vec<String>)> = sends.into_iter().enumerate().map(|(n, c)| (c, files(n))).collect();
        assert_eq!(lobby.lock().unwrap().heard, want);
    }

    #[derive(Default)]
    struct Swept(Mutex<Vec<Vec<u8>>>);

    impl Uploads for Swept {
        fn gone<'a>(&'a self, id: &'a str) -> gryt_core::refile::Later<'a, bool> {
            Box::pin(async move { id == "f1" })
        }
        fn upload(&self, sealed: Vec<u8>) -> gryt_core::refile::Later<'_, Result<String, String>> {
            self.0.lock().unwrap().push(sealed);
            Box::pin(async { Ok("f2".to_string()) })
        }
    }

    #[tokio::test]
    async fn a_held_file_the_server_swept_is_uploaded_again_from_this_device_after_a_restart() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 93), "srv:swept", Arc::new(Mutex::new(Lobby::default())));
        let path = std::env::temp_dir().join(format!("gryt-swept-{}.png", std::process::id()));
        std::fs::write(&path, b"a picture").unwrap();
        let store: Arc<dyn Storage> = Arc::new(Memory::default());
        let (mut events, kept) = start_in_lobby(store.clone(), seed, scope, lobby.clone(), None);
        until(&mut events, |e| matches!(e, DmEvent::Ready { .. })).await;
        let (w, data) = friend_adds(&lobby, scope);
        kept.2.send(Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Joined { .. })).await;
        lobby.lock().unwrap().offline = true;
        let local = BTreeMap::from([("f1".to_string(), path.to_string_lossy().into_owned())]);
        let content = Content::Message { id: "m4".into(), text: "look".into(), reply_to: None, attachments: Some(a_file("f1")) };
        kept.0.send(Input::Send { conversation_id: C1.into(), content, local: local.clone() }).unwrap();
        until(&mut events, |e| matches!(e, DmEvent::Waiting { .. })).await;
        drop(kept);
        let saved = Archive::open(&seed, scope, &store.get(&key(scope, "archive")).unwrap().expect("saved")).unwrap();
        assert_eq!(saved.outbox[0].local, local);
        lobby.lock().unwrap().offline = false;
        let server = Arc::new(Swept::default());
        let (_events, _kept) = start_in_lobby(store, seed, scope, lobby.clone(), Some(server.clone() as Arc<dyn Uploads>));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while lobby.lock().unwrap().heard.is_empty() && std::time::Instant::now() < until {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let (content, ids) = lobby.lock().unwrap().heard[0].clone();
        let Content::Message { attachments: Some(files), .. } = content else { panic!("{content:?}") };
        assert_eq!((files.keys().map(String::as_str).collect::<Vec<_>>(), ids), (vec!["f2"], vec!["f2".to_string()]));
        let key: gryt_core::sealed_attachment::SealedAttachmentKey = serde_json::from_value(files["f2"].clone()).unwrap();
        assert_eq!(key.mime.as_deref(), Some("image/png"));
        assert_eq!(gryt_core::sealed_attachment::open(&server.0.lock().unwrap()[0], C1, &key).unwrap(), b"a picture");
        std::fs::remove_file(&path).unwrap();
    }
}

#[cfg(test)]
mod group_file_tests {
    use super::*;
    use gryt_core::sealed_message::{Recipient, SealDecision};

    #[test]
    fn files_in_a_group_go_out_only_the_way_they_were_uploaded() {
        let keys = gryt_core::seed::dm_key_pair(&std::array::from_fn::<u8, 32, _>(|i| i as u8), "scope").unwrap();
        let seal = SealDecision::Seal(vec![Recipient { member_id: "me".into(), public_key: keys.public_key }]);
        let plain = SealDecision::Plaintext(Vec::new());
        let send = |decision: &SealDecision, files| group_command(decision, &keys, "c", "look", None, files);
        let sealed = || Some(GroupFiles::Sealed(BTreeMap::from([("f1".to_string(), json!({ "key": "k" }))])));
        let open = || Some(GroupFiles::Plain(vec!["f1".into()]));
        assert!(matches!(send(&seal, sealed()), Ok((Command::SendSealed { attachments, sealed, .. }, true)) if attachments == ["f1"] && !sealed.contains("look")));
        assert!(matches!(send(&plain, open()), Ok((Command::Send { attachments, .. }, false)) if attachments == ["f1"]));
        assert!(matches!(send(&seal, None), Ok((Command::SendSealed { .. }, true))));
        assert!(send(&seal, open()).is_err() && send(&plain, sealed()).is_err());
    }
}
