//! `@gryt/core`'s `mls/dmDriver.ts`: this device and its KeyPackages on the server,
//! Welcomes, each group's log, and sending, which opens the group and keeps its devices in
//! step with the server's list. One driver per server, run from one task, so the calls for a
//! conversation never overlap. Saved after every step.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use openmls::prelude::MlsGroup;
use openmls_traits::OpenMlsProvider as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::device_certificate::DeviceCertificate;
use crate::mls::{Commit, Mls, MlsDevice, Processed};
use crate::socketio::{bytes_of, placeholder};
use crate::transport::Request;
use crate::{mls_store, person_key};

/// No ack in this long and the request counts as `timeout`, as the TS transport answers.
pub const WIRE_TIMEOUT: Duration = Duration::from_secs(15);
/// socket.io drops a packet with more than 10 binary parts (GRYT-1522).
const LOG_PAGE: u64 = 10;
const PUBLISH_BATCH: usize = 9;
/// The server keeps Welcomes 30 days; a last-resort package is replaced with a week to go.
const WELCOME_KEEP_S: u64 = 30 * 86_400;
const RENEW_BEFORE_S: u64 = 7 * 86_400;
/// Last-resort packages made before this didn't list their extension in the leaf, so they
/// don't validate; the next top-up replaces one that old.
const LAST_RESORT_FIXED_MS: i64 = 1_795_449_600_000;
/// Devices per person per server. Must match the server's MLS_MAX_DEVICES.
const MAX_DEVICES_PER_PERSON: usize = 100;
const COMMIT_ATTEMPTS: usize = 5;
const MAX_ATTACHMENT_IDS: usize = 10;
const WELCOME_WAIT: Duration = Duration::from_secs(10);
/// How often a device out of a group asks to be added, unless the person asks.
const ASK_AGAIN: Duration = Duration::from_secs(60);
/// A send with no answer goes again after this, as the same bytes, until the give-up.
const RESEND_AFTER: Duration = Duration::from_secs(2);
const SEND_GIVE_UP: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub error: String,
    pub message: String,
    pub body: Value,
}

impl Refusal {
    fn new(error: &str, message: &str) -> Self {
        Self { error: error.into(), message: message.into(), body: json!({ "ok": false, "error": error, "message": message }) }
    }

    /// The server couldn't be reached, which says nothing about the request.
    pub fn unreachable(&self) -> bool {
        self.error == "offline" || self.error == "timeout"
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.error, self.message)
    }
}

/// An ok ack. Placeholders in `body` name `binary`.
pub struct Answer {
    pub body: Value,
    pub binary: Vec<Vec<u8>>,
}

/// The `mls:*` requests, over `transport::run_with_mls`.
#[derive(Clone)]
pub struct Wire {
    tx: UnboundedSender<Request>,
}

impl Wire {
    pub fn new(tx: UnboundedSender<Request>) -> Self {
        Self { tx }
    }

    pub async fn call(&self, name: &str, payload: Value, attachments: Vec<Vec<u8>>) -> Result<Answer, Refusal> {
        let (reply, rx) = oneshot::channel();
        let request = Request { name: name.into(), payload, attachments, reply };
        if self.tx.send(request).is_err() {
            return Err(Refusal::new("offline", "Not connected."));
        }
        let reply = match tokio::time::timeout(WIRE_TIMEOUT, rx).await {
            Err(_) => return Err(Refusal::new("timeout", "The server didn't answer in time.")),
            Ok(Err(_)) => return Err(Refusal::new("offline", "The connection closed.")),
            Ok(Ok(r)) => r,
        };
        let body = reply.data.into_iter().next().unwrap_or(Value::Null);
        if body["ok"] == true {
            return Ok(Answer { body, binary: reply.binary });
        }
        let text = |k: &str| body[k].as_str().unwrap_or_default().to_string();
        Err(Refusal { error: text("error"), message: text("message"), body })
    }
}

/// The person-key pins, which the app keeps. The driver only asks.
pub trait MlsPins: Send + Sync {
    /// Which member of this conversation holds this person key by pin, you included.
    fn person_of(&self, conversation_id: &str, person_public_key: &[u8; 32]) -> Option<String>;
    /// Decision 4: once a peer is seen on MLS, never seal to them with version 1 again.
    fn seen_on_mls(&self, server_user_id: &str) -> bool;
    fn mark_seen_on_mls(&self, server_user_id: &str);
}

#[derive(Debug, Clone, PartialEq)]
pub struct Decrypted {
    pub conversation_id: String,
    pub seq: u64,
    pub epoch: u64,
    pub sender_server_user_id: String,
    pub sender_device_id: String,
    pub plaintext: Vec<u8>,
    pub created_at: String,
}

/// `on_message` has to have stored the message when it returns: the key is gone once the
/// cursor moves. It may see the same seq twice after a crash.
pub trait MlsEvents: Send {
    fn on_message(&mut self, message: Decrypted);
    fn on_undecryptable(&mut self, _conversation_id: &str, _seq: u64, _reason: &str) {}
    /// "removed", "out_of_sync", "gap" or "not_added".
    fn on_group_lost(&mut self, _conversation_id: &str, _reason: &str) {}
    fn on_joined(&mut self, _conversation_id: &str, _group_id: &str) {}
    /// The server says this device was removed here. Wipe this server's MLS state.
    fn on_device_removed(&mut self) {}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupRecord {
    group_id: String,
    cursor: u64,
    /// Entries from before this epoch were never meant for this device.
    joined_epoch: u64,
    /// A commit sent and not yet seen accepted, hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyPackageRecord {
    reference: String,
    last_resort: bool,
    created_at_ms: i64,
    expires_at: u64,
}

/// What the driver keeps beside OpenMLS's storage, in the same snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Records {
    groups: BTreeMap<String, GroupRecord>,
    key_packages: Vec<KeyPackageRecord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub conversation_id: String,
    pub group_id: String,
    pub seq: u64,
    /// "commit", "proposal" or "application".
    pub kind: String,
    pub epoch: u64,
    pub sender_server_user_id: String,
    pub sender_device_id: String,
    pub data: Vec<u8>,
    pub created_at: String,
}

impl LogEntry {
    pub fn read(v: &Value, binary: &[Vec<u8>]) -> Option<Self> {
        let s = |k: &str| v[k].as_str().map(String::from);
        Some(Self {
            conversation_id: s("conversationId")?,
            group_id: s("groupId")?,
            seq: v["seq"].as_u64()?,
            kind: s("kind")?,
            epoch: v["epoch"].as_u64()?,
            sender_server_user_id: s("senderServerUserId")?,
            sender_device_id: s("senderDeviceId")?,
            data: bytes_of(&v["data"], binary)?.to_vec(),
            created_at: s("createdAt").unwrap_or_default(),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WelcomeDelivery {
    pub welcome_id: String,
    pub conversation_id: Option<String>,
    pub group_id: String,
    pub device_id: String,
    pub data: Vec<u8>,
}

impl WelcomeDelivery {
    pub fn read(v: &Value, binary: &[Vec<u8>]) -> Option<Self> {
        let s = |k: &str| v[k].as_str().map(String::from);
        Some(Self {
            welcome_id: s("welcomeId")?,
            conversation_id: s("conversationId"),
            group_id: s("groupId")?,
            device_id: s("deviceId")?,
            data: bytes_of(&v["data"], binary)?.to_vec(),
        })
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()).flatten()
}

fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

enum Joined {
    Joined { last_resort: bool },
    NotOurs,
    Retry,
}

pub struct Driver {
    wire: Wire,
    mls: Mls,
    seed: [u8; 32],
    scope: String,
    device_name: String,
    me: String,
    pins: Arc<dyn MlsPins>,
    events: Box<dyn MlsEvents>,
    save: Box<dyn FnMut(Vec<u8>) + Send>,
    records: Records,
    registered: bool,
    removed: bool,
    unjoinable: HashSet<String>,
    left: HashSet<String>,
    seen: HashSet<String>,
    /// Conversations whose device list was checked since the last `mls:devices:changed`.
    reconciled: HashSet<String>,
    asked: HashMap<String, std::time::Instant>,
}

impl Driver {
    /// From this server's sealed state if there is one, else a new device named `device_name`.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        sealed: Option<&[u8]>,
        seed: [u8; 32],
        scope: &str,
        device_name: &str,
        me: &str,
        wire: Wire,
        pins: Arc<dyn MlsPins>,
        events: Box<dyn MlsEvents>,
        save: Box<dyn FnMut(Vec<u8>) + Send>,
    ) -> Result<Self, String> {
        let (mls, records) = match sealed {
            Some(sealed) => {
                let (mls, app) = Mls::restore(&mls_store::open(&seed, scope, sealed)?, scope, |_| false)?;
                (mls, serde_json::from_slice(&app).map_err(|_| "That MLS state is damaged.")?)
            }
            None => (Mls::new(MlsDevice::create(&seed, scope, device_name, now_s())?, scope, |_| false), Records::default()),
        };
        let mut d = Self {
            wire,
            mls,
            seed,
            scope: scope.into(),
            device_name: device_name.into(),
            me: me.into(),
            pins,
            events,
            save,
            records,
            registered: false,
            removed: false,
            unjoinable: HashSet::new(),
            left: HashSet::new(),
            seen: HashSet::new(),
            reconciled: HashSet::new(),
            asked: HashMap::new(),
        };
        if sealed.is_none() {
            d.persist();
        }
        Ok(d)
    }

    pub fn device_id(&self) -> &str {
        &self.mls.device.device_id
    }

    fn persist(&mut self) {
        let app = serde_json::to_vec(&self.records).expect("records serialise");
        let sealed = mls_store::seal(&self.seed, &self.scope, &self.mls.snapshot(&app));
        (self.save)(sealed);
    }

    /// Once the server says `device_removed`, nothing goes to it again from this driver.
    async fn call(&mut self, name: &str, payload: Value, attachments: Vec<Vec<u8>>) -> Result<Answer, Refusal> {
        if self.removed {
            return Err(Refusal::new("device_removed", "This device was removed from encrypted messages on this server."));
        }
        let r = self.wire.call(name, payload, attachments).await;
        if let Err(e) = &r {
            if e.error == "device_removed" {
                self.removed = true;
                self.events.on_device_removed();
            }
        }
        r
    }

    /// What the engine asks about every leaf: is it somebody in this conversation, by pin.
    fn trust(&mut self, conversation_id: &str) {
        let (pins, conversation) = (self.pins.clone(), conversation_id.to_string());
        self.mls.set_trust(move |c: &DeviceCertificate| pins.person_of(&conversation, &c.person_public_key).is_some());
    }

    fn mark_seen(&mut self, who: &str) {
        if who != self.me && self.seen.insert(who.to_string()) {
            self.pins.mark_seen_on_mls(who);
        }
    }

    fn people_in(&self, conversation_id: &str, group: &MlsGroup) -> Vec<Option<String>> {
        self.mls
            .members(group)
            .map(|ms| ms.iter().map(|(_, c)| self.pins.person_of(conversation_id, &c.person_public_key)).collect())
            .unwrap_or_default()
    }

    fn note_people(&mut self, conversation_id: &str, group: &MlsGroup) {
        for p in self.people_in(conversation_id, group).into_iter().flatten() {
            self.mark_seen(&p);
        }
    }

    fn load(&mut self, conversation_id: &str) -> Option<MlsGroup> {
        let id = unhex(&self.records.groups.get(conversation_id)?.group_id)?;
        self.trust(conversation_id);
        self.mls.load_group(&id).ok().flatten()
    }

    fn drop_group(&mut self, conversation_id: &str, group: Option<&mut MlsGroup>) {
        if let Some(g) = group {
            let _ = g.delete(self.mls.provider.storage());
        }
        self.records.groups.remove(conversation_id);
        self.persist();
    }

    // ── KeyPackages ─────────────────────────────────────────────────

    async fn top_up(&mut self, counts: &Value, force_last_resort: bool) -> Result<(), Refusal> {
        let now = now_s();
        let before = self.records.key_packages.len();
        self.records.key_packages.retain(|k| k.expires_at + WELCOME_KEEP_S >= now);
        if self.records.key_packages.len() != before {
            self.persist();
        }
        let newest_last = self.records.key_packages.iter().filter(|k| k.last_resort).max_by_key(|k| k.created_at_ms);
        let running_out = newest_last.is_some_and(|k| k.expires_at.saturating_sub(now) < RENEW_BEFORE_S || k.created_at_ms < LAST_RESORT_FIXED_MS);
        let (unclaimed, target) = (counts["unclaimed"].as_u64().unwrap_or(0), counts["target"].as_u64().unwrap_or(0));
        let wanted = if !self.registered || unclaimed < target / 2 { target.saturating_sub(unclaimed) } else { 0 };
        let need_last = counts["lastResort"] != true || force_last_resort || running_out;
        if wanted == 0 && !need_last && self.registered {
            return Ok(());
        }

        let mut fresh = Vec::new();
        for i in 0..wanted as usize + usize::from(need_last) {
            let last_resort = need_last && i == wanted as usize;
            let k = self.mls.new_key_package(now, last_resort).map_err(|e| Refusal::new("failed", &e))?;
            let created_at_ms = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())) as i64;
            self.records.key_packages.push(KeyPackageRecord { reference: k.reference, last_resort, created_at_ms, expires_at: k.expires_at });
            fresh.push(k.bytes);
        }
        // The private halves are saved first, so a Welcome can never name one this device lost.
        self.persist();
        let last = need_last.then(|| fresh.pop()).flatten();
        let mut i = 0;
        loop {
            let batch: Vec<Vec<u8>> = fresh[i.min(fresh.len())..(i + PUBLISH_BATCH).min(fresh.len())].to_vec();
            let is_final = i + PUBLISH_BATCH >= fresh.len();
            let mut attachments = batch;
            let mut payload = json!({
                "deviceId": self.device_id(),
                "keyPackages": (0..attachments.len()).map(placeholder).collect::<Vec<_>>(),
            });
            if let (true, Some(l)) = (is_final, &last) {
                payload["lastResort"] = placeholder(attachments.len());
                attachments.push(l.clone());
            }
            self.call("mls:keypackages:publish", payload, attachments).await?;
            self.registered = true;
            i += PUBLISH_BATCH;
            if is_final {
                return Ok(());
            }
        }
    }

    async fn sync_and_top_up(&mut self, force_last_resort: bool) -> Result<Vec<WelcomeDelivery>, Refusal> {
        let r = self.call("mls:sync", json!({ "deviceId": self.device_id() }), vec![]).await?;
        self.registered = r.body["registered"] == true;
        self.top_up(&r.body["keyPackages"].clone(), force_last_resort).await?;
        Ok(r.body["welcomes"].as_array().into_iter().flatten().filter_map(|w| WelcomeDelivery::read(w, &r.binary)).collect())
    }

    // ── The log ─────────────────────────────────────────────────────

    /// False once the group can't go on from here.
    fn apply_entry(&mut self, conversation_id: &str, group: &mut MlsGroup, e: &LogEntry) -> bool {
        let Some(rec) = self.records.groups.get(conversation_id).cloned() else { return false };
        if e.seq <= rec.cursor {
            return true;
        }
        let current = group.epoch().as_u64();
        match e.kind.as_str() {
            "commit" => {
                if rec.pending_commit.as_deref() == Some(hex(&e.data).as_str()) {
                    if self.mls.merge(group).is_err() {
                        self.events.on_group_lost(conversation_id, "out_of_sync");
                        return false;
                    }
                } else if e.epoch < current {
                    // Already in this state: our own commit, or one from before this device joined.
                } else if e.epoch > current {
                    self.events.on_group_lost(conversation_id, "out_of_sync");
                    return false;
                } else {
                    match self.mls.process(group, &e.data) {
                        Ok(Processed::Handshake { removed: true }) => {
                            self.drop_group(conversation_id, Some(group));
                            self.left.insert(conversation_id.into());
                            self.events.on_group_lost(conversation_id, "removed");
                            return false;
                        }
                        Ok(_) => {}
                        Err(_) => {
                            self.events.on_group_lost(conversation_id, "out_of_sync");
                            return false;
                        }
                    }
                }
                if let Some(r) = self.records.groups.get_mut(conversation_id) {
                    r.pending_commit = None;
                }
                self.note_people(conversation_id, group);
            }
            "proposal" => {
                if e.epoch == current && self.mls.process(group, &e.data).is_err() {
                    self.events.on_undecryptable(conversation_id, e.seq, "bad_proposal");
                }
            }
            _ if e.sender_server_user_id == self.me && e.sender_device_id == self.device_id() => {}
            _ if e.epoch >= rec.joined_epoch => match self.mls.process(group, &e.data) {
                Ok(Processed::Application(plaintext)) => {
                    self.events.on_message(Decrypted {
                        conversation_id: conversation_id.into(),
                        seq: e.seq,
                        epoch: e.epoch,
                        sender_server_user_id: e.sender_server_user_id.clone(),
                        sender_device_id: e.sender_device_id.clone(),
                        plaintext,
                        created_at: e.created_at.clone(),
                    });
                    self.mark_seen(&e.sender_server_user_id);
                }
                _ => self.events.on_undecryptable(conversation_id, e.seq, "undecryptable"),
            },
            _ => {}
        }
        if let Some(r) = self.records.groups.get_mut(conversation_id) {
            r.cursor = e.seq;
        }
        self.persist();
        true
    }

    /// Everything after the cursor, a page at a time. False when the group stopped.
    async fn catch_up(&mut self, conversation_id: &str, group: &mut MlsGroup) -> Result<bool, Refusal> {
        loop {
            let Some(rec) = self.records.groups.get(conversation_id).cloned() else { return Ok(false) };
            let payload = json!({ "conversationId": conversation_id, "after": rec.cursor, "limit": LOG_PAGE });
            let r = self.call("mls:log:fetch", payload, vec![]).await?;
            if r.body["group"]["groupId"].as_str().is_some_and(|g| g != rec.group_id) {
                self.events.on_group_lost(conversation_id, "out_of_sync");
                return Ok(false);
            }
            if r.body["gap"] == true && rec.cursor > 0 {
                self.events.on_undecryptable(conversation_id, rec.cursor + 1, "gap");
            }
            for v in r.body["entries"].as_array().into_iter().flatten() {
                let Some(e) = LogEntry::read(v, &r.binary) else { continue };
                if !self.apply_entry(conversation_id, group, &e) {
                    return Ok(false);
                }
            }
            let next = r.body["nextCursor"].as_u64().unwrap_or(0);
            if let Some(g) = self.records.groups.get_mut(conversation_id) {
                if next > g.cursor {
                    g.cursor = next;
                    self.persist();
                }
            }
            if r.body["hasMore"] != true {
                return Ok(true);
            }
        }
    }

    // ── Welcomes ────────────────────────────────────────────────────

    fn join_from(&mut self, w: &WelcomeDelivery) -> Joined {
        let Some(conversation_id) = w.conversation_id.clone() else { return Joined::NotOurs };
        let Ok(refs) = self.mls.welcome_refs(&w.data) else { return Joined::NotOurs };
        let Some(kp) = self.records.key_packages.iter().find(|k| refs.contains(&k.reference)).cloned() else { return Joined::NotOurs };
        if self.records.groups.get(&conversation_id).is_some_and(|g| g.group_id == w.group_id) {
            return Joined::NotOurs;
        }
        self.trust(&conversation_id);
        let Ok(mut group) = self.mls.join(&w.data) else { return Joined::Retry };
        let people: HashSet<Option<String>> = self.people_in(&conversation_id, &group).into_iter().collect();
        if hex(group.group_id().as_slice()) != w.group_id || people.contains(&None) || people.len() > 2 || !people.contains(&Some(self.me.clone())) {
            let _ = group.delete(self.mls.provider.storage());
            return Joined::NotOurs;
        }
        let epoch = group.epoch().as_u64();
        self.records.groups.insert(conversation_id.clone(), GroupRecord { group_id: w.group_id.clone(), cursor: 0, joined_epoch: epoch, pending_commit: None });
        if !kp.last_resort {
            self.records.key_packages.retain(|k| k.reference != kp.reference);
        }
        self.note_people(&conversation_id, &group);
        self.persist();
        Joined::Joined { last_resort: kp.last_resort }
    }

    /// None when it's kept for later, else whether it used a last-resort package.
    async fn take_welcome(&mut self, w: &WelcomeDelivery) -> Result<Option<bool>, Refusal> {
        let Some(conversation_id) = w.conversation_id.clone().filter(|_| w.device_id == self.device_id()) else { return Ok(None) };
        let joined = self.join_from(w);
        if let Joined::Retry = joined {
            self.unjoinable.insert(conversation_id);
            return Ok(None);
        }
        self.call("mls:welcome:ack", json!({ "deviceId": self.device_id(), "welcomeIds": [w.welcome_id] }), vec![]).await?;
        let Joined::Joined { last_resort } = joined else { return Ok(Some(false)) };
        self.unjoinable.remove(&conversation_id);
        self.left.remove(&conversation_id);
        self.events.on_joined(&conversation_id, &w.group_id);
        if let Some(mut group) = self.load(&conversation_id) {
            self.catch_up(&conversation_id, &mut group).await?;
        }
        Ok(Some(last_resort))
    }

    /// Syncs until nothing waiting can be acted on: each Welcome taken is acked, so the next
    /// sync brings the rest (GRYT-1528).
    async fn take_waiting_welcomes(&mut self) -> Result<(), Refusal> {
        let mut last_resort_used = false;
        for _ in 0..20 {
            let welcomes = self.sync_and_top_up(last_resort_used).await?;
            last_resort_used = false;
            let mut taken = 0;
            for w in &welcomes {
                if let Some(used) = self.take_welcome(w).await? {
                    taken += 1;
                    last_resort_used |= used;
                }
            }
            if taken == 0 {
                return Ok(());
            }
        }
        Ok(())
    }

    // ── What the app calls ──────────────────────────────────────────

    /// On connect: replace a device the seed no longer certifies, register, top up
    /// KeyPackages, take waiting Welcomes, catch up every group.
    pub async fn start(&mut self) -> Result<(), Refusal> {
        self.replace_if_other_person().await?;
        self.take_waiting_welcomes().await?;
        let conversations: Vec<String> = self.records.groups.keys().cloned().collect();
        for c in conversations {
            if let Some(mut group) = self.load(&c) {
                self.catch_up(&c, &mut group).await?;
            }
        }
        Ok(())
    }

    /// Linking swaps the seed, so a device made before it is certified by a person nobody
    /// pins. A leaf can't be re-certified: the old device leaves for a new one.
    async fn replace_if_other_person(&mut self) -> Result<(), Refusal> {
        let own = person_key::derive(&self.seed, &self.scope).map_err(|e| Refusal::new("failed", &e))?.public_key;
        let stored = crate::device_certificate::read(&self.mls.device.certificate, &self.scope).map(|c| c.person_public_key);
        if stored == Ok(own) {
            return Ok(());
        }
        // Straight to the wire, so the old device's removal isn't taken for this one's.
        if let Err(r) = self.wire.call("mls:device:remove", json!({ "deviceId": self.device_id() }), vec![]).await {
            if r.error != "unknown_device" && r.error != "device_removed" {
                return Err(r);
            }
        }
        let device = MlsDevice::create(&self.seed, &self.scope, &self.device_name, now_s()).map_err(|e| Refusal::new("failed", &e))?;
        self.mls = Mls::new(device, &self.scope, |_| false);
        self.records = Records::default();
        self.persist();
        Ok(())
    }

    /// `mls:message`.
    pub async fn handle_message(&mut self, entry: LogEntry) -> Result<(), Refusal> {
        let c = entry.conversation_id.clone();
        let Some(mut group) = self.load(&c) else { return Ok(()) };
        let rec = self.records.groups[&c].clone();
        if entry.seq <= rec.cursor {
            return Ok(());
        }
        if entry.seq == rec.cursor + 1 && entry.group_id == rec.group_id {
            self.apply_entry(&c, &mut group, &entry);
        } else {
            self.catch_up(&c, &mut group).await?;
        }
        Ok(())
    }

    /// `mls:welcome`. One package was used up, and a used last-resort one gets replaced.
    pub async fn handle_welcome(&mut self, w: WelcomeDelivery) -> Result<(), Refusal> {
        if let Some(used_last_resort) = self.take_welcome(&w).await? {
            self.sync_and_top_up(used_last_resort).await?;
        }
        Ok(())
    }
}

/// Why a send or a membership change didn't go through. `code` is `MlsDriverErrorCode`.
/// Where a group stands, for a link's history snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupPosition {
    pub conversation_id: String,
    pub group_id: String,
    pub seq: u64,
    pub epoch: u64,
}

/// One group's answer to `add_own_device`: added, or why not.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnDeviceAdd {
    pub conversation_id: String,
    pub error: Option<&'static str>,
    /// The group's seq and epoch once the device was in. At or after its real add, so a history
    /// tail cut there carries a few messages too many rather than missing one.
    pub add: Option<(u64, u64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DriverError {
    pub code: &'static str,
    pub message: String,
    pub refusal: Option<Refusal>,
}

impl DriverError {
    fn new(code: &'static str, message: &str) -> Self {
        Self { code, message: message.into(), refusal: None }
    }
}

impl From<Refusal> for DriverError {
    fn from(r: Refusal) -> Self {
        let code = match r.error.as_str() {
            "offline" => "offline",
            "timeout" => "timeout",
            "device_removed" => "device_removed",
            _ => "refused",
        };
        Self { code, message: r.to_string(), refusal: Some(r) }
    }
}

/// One send, kept between attempts: encrypted at most once, then the same bytes each time.
pub struct Flight {
    pub conversation_id: String,
    peer: String,
    plaintext: Vec<u8>,
    attachment_ids: Vec<String>,
    message: Option<Vec<u8>>,
    pub give_up: std::time::Instant,
}

impl Flight {
    pub fn new(conversation_id: &str, peer: &str, plaintext: &[u8], attachment_ids: &[String]) -> Self {
        Self {
            conversation_id: conversation_id.into(),
            peer: peer.into(),
            plaintext: plaintext.into(),
            attachment_ids: attachment_ids.into(),
            message: None,
            give_up: std::time::Instant::now() + SEND_GIVE_UP,
        }
    }
}

/// `MlsOwnDevice`: one of your devices on this server. The times are the server's text.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnDevice {
    pub device_id: String,
    pub name: Option<String>,
    pub added_at: Option<String>,
    pub last_seen_at: Option<String>,
    pub this_device: bool,
}

/// Decision 4, per DM.
#[derive(Debug, Clone, PartialEq)]
pub enum SealingMode {
    Mls,
    /// "server_without_mls" or "peer_without_mls".
    SealedV1(&'static str),
    /// "peer_left_mls", "server_dropped_mls" or "no_own_device". Never falls back to version 1.
    Refused(&'static str),
}

enum Vouch {
    Ok,
    Unreadable,
    Refused,
}

impl Driver {
    fn group_record(&self, conversation_id: &str) -> Option<&GroupRecord> {
        self.records.groups.get(conversation_id)
    }

    /// The other person by their leaves, else whoever the push names.
    fn peer_in(&self, conversation_id: &str, group: &MlsGroup, pushed_by: &str) -> Option<String> {
        self.people_in(conversation_id, group)
            .into_iter()
            .flatten()
            .find(|p| *p != self.me)
            .or_else(|| (pushed_by != self.me).then(|| pushed_by.to_string()))
    }

    // ── Commits ─────────────────────────────────────────────────────

    /// Builds on the latest state, and on stale_epoch catches up and builds again.
    async fn commit_with_retry(
        &mut self,
        conversation_id: &str,
        group: &mut MlsGroup,
        mut build: impl FnMut(&mut Self, &mut MlsGroup) -> Option<Commit>,
    ) -> Result<(), DriverError> {
        for _ in 0..COMMIT_ATTEMPTS {
            let Some(c) = build(self, group) else { return Ok(()) };
            if let Some(r) = self.records.groups.get_mut(conversation_id) {
                r.pending_commit = Some(hex(&c.commit));
            }
            self.persist();
            let mut payload = json!({ "conversationId": conversation_id, "deviceId": self.device_id(), "commit": placeholder(0) });
            let mut attachments = vec![c.commit];
            if let Some(w) = c.welcome {
                payload["welcome"] = placeholder(1);
                attachments.push(w);
            }
            let r = self.call("mls:commit", payload, attachments).await;
            if r.is_ok() {
                self.mls.merge(group).map_err(|e| DriverError::new("not_in_group", &e))?;
            } else {
                let _ = self.mls.clear_pending(group);
            }
            if let Some(rec) = self.records.groups.get_mut(conversation_id) {
                rec.pending_commit = None;
            }
            self.persist();
            match r {
                Ok(_) => {
                    self.note_people(conversation_id, group);
                    self.publish_group_info(conversation_id, group).await;
                    return Ok(());
                }
                Err(e) if e.error == "stale_epoch" => {
                    if !self.catch_up(conversation_id, group).await? {
                        return Err(DriverError::new("not_in_group", "This device lost its place in the group."));
                    }
                }
                Err(e) if e.error == "no_group" => {
                    // Saved locally but never registered, from a crash in between.
                    let group_id = self.group_record(conversation_id).map(|g| g.group_id.clone()).unwrap_or_default();
                    if let Err(e) = self.call("mls:group:create", json!({ "conversationId": conversation_id, "groupId": group_id }), vec![]).await {
                        self.drop_group(conversation_id, Some(group));
                        return Err(e.into());
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(DriverError::new("commit_retries", "Other commits kept getting there first."))
    }

    /// The certificate names the device the server said, under the person key pinned for that member.
    fn vouch(&self, conversation_id: &str, kp: &Value, bytes: &[u8], peer: &str) -> Vouch {
        let owner = kp["serverUserId"].as_str().unwrap_or_default();
        if owner != self.me && owner != peer {
            return Vouch::Refused;
        }
        let Ok(info) = self.mls.read_key_package(bytes, now_s()) else { return Vouch::Unreadable };
        if Some(info.certificate.device_id.as_str()) != kp["deviceId"].as_str() {
            return Vouch::Refused;
        }
        if self.pins.person_of(conversation_id, &info.certificate.person_public_key).as_deref() == Some(owner) {
            Vouch::Ok
        } else {
            Vouch::Refused
        }
    }

    /// Removes leaves for devices the server no longer lists, and with `adds` adds new ones.
    async fn reconcile(&mut self, conversation_id: &str, group: &mut MlsGroup, peer: &str, adds: bool) -> Result<(), DriverError> {
        let r = self.call("mls:devices", json!({ "conversationId": conversation_id }), vec![]).await?;
        let listed: Vec<(String, String)> = r.body["devices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| Some((d["serverUserId"].as_str()?.to_string(), d["deviceId"].as_str()?.to_string())))
            .filter(|(u, _)| *u == self.me || u == peer)
            .collect();
        let mine = self.device_id().to_string();
        if !listed.iter().any(|(u, d)| *u == self.me && *d == mine) {
            return Ok(());
        }
        let owner_of = |listed: &[(String, String)], id: &str| listed.iter().find(|(_, d)| d == id).map(|(u, _)| u.clone());
        let conversation = conversation_id.to_string();
        // An old device of `whose`: listed under them, on a key that isn't theirs.
        let remove_stale = |whose: Vec<String>, listed: Vec<(String, String)>, mine: String, conversation: String| {
            move |d: &mut Driver, g: &mut MlsGroup| -> Option<Commit> {
                let members = d.mls.members(g).ok()?;
                let gone: Vec<String> = members
                    .iter()
                    .filter(|(_, c)| c.device_id != mine)
                    .filter(|(_, c)| match owner_of(&listed, &c.device_id) {
                        None => true,
                        Some(owner) => whose.contains(&owner) && d.pins.person_of(&conversation, &c.person_public_key).as_deref() != Some(owner.as_str()),
                    })
                    .map(|(_, c)| c.device_id.clone())
                    .collect();
                if gone.is_empty() { None } else { d.mls.remove(g, &gone).ok() }
            }
        };
        self.commit_with_retry(conversation_id, group, remove_stale(vec![self.me.clone()], listed.clone(), mine.clone(), conversation.clone())).await?;
        if !adds {
            return Ok(());
        }

        let in_tree: HashSet<String> = self.mls.members(group).unwrap_or_default().into_iter().map(|(_, c)| c.device_id).collect();
        let mut asking: Vec<(String, String)> = listed.iter().filter(|(_, d)| !in_tree.contains(d) && *d != mine).cloned().collect();
        let mut added_peer = false;
        // A package out of date gets one fresh claim for that device.
        for _ in 0..2 {
            if asking.is_empty() {
                break;
            }
            let devices: Vec<Value> = asking.iter().map(|(u, d)| json!({ "serverUserId": u, "deviceId": d })).collect();
            let claim = self.call("mls:keypackages:claim", json!({ "conversationId": conversation_id, "deviceId": mine, "devices": devices }), vec![]).await?;
            asking.clear();
            let mut verified: Vec<(String, String, Vec<u8>)> = Vec::new();
            for kp in claim.body["keyPackages"].as_array().into_iter().flatten() {
                let Some(bytes) = bytes_of(&kp["keyPackage"], &claim.binary) else { continue };
                let (owner, device) = (kp["serverUserId"].as_str().unwrap_or_default().to_string(), kp["deviceId"].as_str().unwrap_or_default().to_string());
                match self.vouch(conversation_id, kp, bytes, peer) {
                    Vouch::Ok => verified.push((owner, device, bytes.to_vec())),
                    Vouch::Unreadable => asking.push((owner, device)),
                    Vouch::Refused => {}
                }
            }
            if verified.iter().any(|(u, _, _)| u == peer) {
                let whose = vec![self.me.clone(), peer.to_string()];
                self.commit_with_retry(conversation_id, group, remove_stale(whose, listed.clone(), mine.clone(), conversation.clone())).await?;
            }
            let mut failed: Vec<(String, String)> = Vec::new();
            let peer_owned = peer.to_string();
            self.commit_with_retry(conversation_id, group, |d, g| {
                let tree: HashSet<String> = d.mls.members(g).ok()?.into_iter().map(|(_, c)| c.device_id).collect();
                let mut counts: HashMap<String, usize> = HashMap::new();
                for p in d.people_in(&conversation, g).into_iter().flatten() {
                    *counts.entry(p).or_default() += 1;
                }
                let mut add = Vec::new();
                for (owner, device, bytes) in &verified {
                    let n = counts.entry(owner.clone()).or_default();
                    if tree.contains(device) || *n >= MAX_DEVICES_PER_PERSON {
                        continue;
                    }
                    *n += 1;
                    add.push((owner.clone(), device.clone(), bytes.clone()));
                }
                if add.is_empty() {
                    return None;
                }
                match d.mls.add(g, &add.iter().map(|(_, _, b)| b.clone()).collect::<Vec<_>>(), now_s()) {
                    Ok(c) => {
                        added_peer |= add.iter().any(|(u, _, _)| *u == peer_owned);
                        Some(c)
                    }
                    Err(_) => {
                        failed.extend(add.into_iter().map(|(u, d, _)| (u, d)));
                        None
                    }
                }
            })
            .await?;
            asking.extend(failed);
        }
        if added_peer {
            self.mark_seen(peer);
        }
        Ok(())
    }

    // ── Opening and joining ─────────────────────────────────────────

    /// True when this device has the group, false when somebody else made it first.
    async fn open_group(&mut self, conversation_id: &str) -> Result<bool, DriverError> {
        if self.group_record(conversation_id).is_some() {
            return Ok(true);
        }
        self.trust(conversation_id);
        let group = self.mls.create_group(None).map_err(|e| DriverError::new("refused", &e))?;
        let group_id = hex(group.group_id().as_slice());
        // Saved before the server hears of it, so a crash can't leave a group nobody holds.
        self.records.groups.insert(conversation_id.into(), GroupRecord { group_id: group_id.clone(), cursor: 0, joined_epoch: 0, pending_commit: None });
        self.persist();
        match self.call("mls:group:create", json!({ "conversationId": conversation_id, "groupId": group_id }), vec![]).await {
            Ok(_) => Ok(true),
            Err(e) => {
                let mut group = group;
                self.drop_group(conversation_id, Some(&mut group));
                if e.error == "group_exists" { Ok(false) } else { Err(e.into()) }
            }
        }
    }

    /// For the next device of either person to join by itself. An old server has nowhere to keep it.
    async fn publish_group_info(&mut self, conversation_id: &str, group: &MlsGroup) {
        let Ok(info) = self.mls.group_info_for_joining(group) else { return };
        let payload = json!({ "conversationId": conversation_id, "deviceId": self.device_id(), "groupInfo": placeholder(0) });
        // A stale epoch or an old server: the next commit uploads one again.
        let _ = self.call("mls:groupinfo:put", payload, vec![info]).await;
    }

    /// Joins from the GroupInfo a member left (GRYT-1859). False when there's none, it's
    /// behind, or this server can't: then the device asks to be added.
    async fn join_by_itself(&mut self, conversation_id: &str) -> bool {
        let Ok(got) = self.call("mls:groupinfo:get", json!({ "conversationId": conversation_id, "deviceId": self.device_id() }), vec![]).await else { return false };
        if self.group_record(conversation_id).is_some() {
            return true;
        }
        let Some(info) = bytes_of(&got.body["groupInfo"], &got.binary).map(<[u8]>::to_vec) else { return false };
        self.trust(conversation_id);
        let Ok((mut group, commit)) = self.mls.join_external(&info) else { return false };
        let payload = json!({ "conversationId": conversation_id, "deviceId": self.device_id(), "commit": placeholder(0) });
        let Ok(r) = self.call("mls:commit", payload, vec![commit]).await else {
            let _ = group.delete(self.mls.provider.storage());
            return false;
        };
        let group_id = hex(group.group_id().as_slice());
        let rec = GroupRecord { group_id: group_id.clone(), cursor: r.body["seq"].as_u64().unwrap_or(0), joined_epoch: group.epoch().as_u64(), pending_commit: None };
        self.records.groups.insert(conversation_id.into(), rec);
        self.persist();
        self.note_people(conversation_id, &group);
        self.reconciled.remove(conversation_id);
        self.left.remove(conversation_id);
        self.events.on_joined(conversation_id, &group_id);
        self.publish_group_info(conversation_id, &group).await;
        true
    }

    /// Every device in the group is gone, so nobody can add anyone and nobody can join by
    /// itself: this device starts a new group in its place (GRYT-1862).
    async fn rebuild(&mut self, conversation_id: &str) -> bool {
        let mine = self.device_id().to_string();
        let Ok(got) = self.call("mls:groupinfo:get", json!({ "conversationId": conversation_id, "deviceId": mine }), vec![]).await else { return false };
        let Ok(listed) = self.call("mls:devices", json!({ "conversationId": conversation_id }), vec![]).await else { return false };
        let Ok(log) = self.call("mls:log:fetch", json!({ "conversationId": conversation_id, "after": 0, "limit": 1 }), vec![]).await else { return false };
        let Some(old_group_id) = log.body["group"]["groupId"].as_str().map(String::from) else { return false };
        let Some(info) = bytes_of(&got.body["groupInfo"], &got.binary) else { return false };
        let in_group = self.mls.group_info_device_ids(info).unwrap_or_default();
        let listed_ids: Vec<&str> = listed.body["devices"].as_array().into_iter().flatten().filter_map(|d| d["deviceId"].as_str()).collect();
        if in_group.iter().any(|id| listed_ids.contains(&id.as_str())) || self.group_record(conversation_id).is_some() {
            return self.group_record(conversation_id).is_some();
        }
        self.trust(conversation_id);
        let Ok(mut group) = self.mls.create_group(None) else { return false };
        let group_id = hex(group.group_id().as_slice());
        self.records.groups.insert(conversation_id.into(), GroupRecord { group_id: group_id.clone(), cursor: 0, joined_epoch: 0, pending_commit: None });
        self.persist();
        let payload = json!({ "conversationId": conversation_id, "deviceId": mine, "oldGroupId": old_group_id, "groupId": group_id });
        if self.call("mls:group:replace", payload, vec![]).await.is_err() {
            self.drop_group(conversation_id, Some(&mut group));
            return false;
        }
        self.publish_group_info(conversation_id, &group).await;
        true
    }

    /// Only a member can add a device, so one that's out asks the members' apps to.
    async fn ask_to_be_added(&mut self, conversation_id: &str, force: bool) -> Result<(), DriverError> {
        self.events.on_group_lost(conversation_id, "not_added");
        if !force && self.asked.get(conversation_id).is_some_and(|t| t.elapsed() < ASK_AGAIN) {
            return Ok(());
        }
        self.asked.insert(conversation_id.into(), std::time::Instant::now());
        self.call("mls:add:request", json!({ "conversationId": conversation_id, "deviceId": self.device_id() }), vec![]).await?;
        Ok(())
    }

    /// The Welcome a push would bring, by syncing until it shows or the wait is up.
    async fn wait_for_welcome(&mut self, conversation_id: &str) -> Result<(), DriverError> {
        let until = std::time::Instant::now() + WELCOME_WAIT;
        while std::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_secs(1)).await;
            self.take_waiting_welcomes().await?;
            if self.group_record(conversation_id).is_some() {
                return Ok(());
            }
        }
        Err(DriverError::new("waiting_for_welcome", "The group exists and this device hasn't been added yet."))
    }

    async fn ensure_open(&mut self, conversation_id: &str) -> Result<(), DriverError> {
        if self.open_group(conversation_id).await? {
            return Ok(());
        }
        self.take_waiting_welcomes().await?;
        if self.group_record(conversation_id).is_some() {
            return Ok(());
        }
        if self.unjoinable.contains(conversation_id) {
            return Err(DriverError::new("peer_unverified", "This device was added, and a member's key isn't pinned here to join with."));
        }
        if self.join_by_itself(conversation_id).await || self.rebuild(conversation_id).await {
            return Ok(());
        }
        let _ = self.ask_to_be_added(conversation_id, false).await;
        self.wait_for_welcome(conversation_id).await
    }

    // ── Sending ─────────────────────────────────────────────────────

    /// Opens the group if need be, adds or removes devices that changed, then sends. Encrypted
    /// at most once: a send with no answer goes again as the same bytes, which the server
    /// takes as a repeat. Offline, it fails at once and the app keeps the text.
    pub async fn send(&mut self, conversation_id: &str, peer: &str, plaintext: &[u8], attachment_ids: &[String]) -> Result<u64, DriverError> {
        self.fly(&mut Flight::new(conversation_id, peer, plaintext, attachment_ids)).await
    }

    /// Sends a flight. On `offline` it comes back unsent and can fly again after the next
    /// `start()`, carrying the same bytes once encrypted, until `give_up`.
    pub async fn fly(&mut self, f: &mut Flight) -> Result<u64, DriverError> {
        if f.attachment_ids.len() > MAX_ATTACHMENT_IDS {
            return Err(DriverError::new("too_many_attachments", "At most 10 files go with one message."));
        }
        if self.removed {
            return Err(DriverError::new("device_removed", "This device was removed from encrypted messages on this server."));
        }
        if !self.registered {
            return Err(DriverError::new("no_device", "This device isn't registered for MLS here. Call start() first."));
        }
        let mut rejoined = false;
        loop {
            if std::time::Instant::now() >= f.give_up {
                return Err(DriverError::new("gave_up", "The server didn't answer in time, so the message wasn't sent."));
            }
            let Flight { conversation_id, peer, plaintext, attachment_ids, message, .. } = f;
            match self.send_once(conversation_id, peer, plaintext, attachment_ids, message).await {
                Ok(seq) => return Ok(seq),
                Err(e) if e.code == "not_in_group" && !rejoined && !self.left.contains(f.conversation_id.as_str()) => rejoined = true,
                Err(e) if e.code == "timeout" => tokio::time::sleep(RESEND_AFTER).await,
                Err(e) => return Err(e),
            }
        }
    }

    async fn send_once(&mut self, conversation_id: &str, peer: &str, plaintext: &[u8], attachment_ids: &[String], message: &mut Option<Vec<u8>>) -> Result<u64, DriverError> {
        if message.is_none() {
            self.ensure_open(conversation_id).await?;
        }
        let mut group = self.load(conversation_id);
        let caught_up = match group.as_mut() {
            Some(g) => self.catch_up(conversation_id, g).await?,
            None => false,
        };
        let Some(mut group) = group.filter(|_| caught_up) else {
            // A copy that can't follow the log is dead weight: drop it, so the retry joins again.
            if self.group_record(conversation_id).is_some() && !self.left.contains(conversation_id) && message.is_none() {
                let mut g = self.load(conversation_id);
                self.drop_group(conversation_id, g.as_mut());
            }
            return Err(DriverError::new("not_in_group", "This device isn't in that group."));
        };
        if message.is_none() {
            if !self.reconciled.contains(conversation_id) {
                self.reconcile(conversation_id, &mut group, peer, true).await?;
            }
            let people = self.people_in(conversation_id, &group);
            if people.iter().any(|p| p.as_deref() != Some(self.me.as_str()) && p.as_deref() != Some(peer)) {
                return Err(DriverError::new("unexpected_member", "Somebody other than the two of you is in this group."));
            }
            if !people.iter().any(|p| p.as_deref() == Some(peer)) {
                return Err(DriverError::new("peer_unverified", "None of their devices could be added. Is their person key pinned?"));
            }
            self.reconciled.insert(conversation_id.into());
            let out = self.mls.encrypt(&mut group, plaintext).map_err(|e| DriverError::new("not_in_group", &e))?;
            // The generation is used up whether or not the send arrives, so the state is saved first.
            self.persist();
            *message = Some(out);
        }
        let mut payload = json!({ "conversationId": conversation_id, "deviceId": self.device_id(), "message": placeholder(0) });
        if !attachment_ids.is_empty() {
            payload["attachmentIds"] = json!(attachment_ids);
        }
        let r = self.call("mls:send", payload, vec![message.clone().unwrap_or_default()]).await?;
        Ok(r.body["seq"].as_u64().unwrap_or(0))
    }

    /// Decision 4: MLS once the peer is on it here, sealed version 1 only for those never seen on MLS.
    pub async fn mode_for(&mut self, conversation_id: &str, peer: &str, server_has_mls: bool) -> Result<SealingMode, DriverError> {
        let was_seen = self.seen.contains(peer) || self.pins.seen_on_mls(peer);
        if was_seen {
            self.seen.insert(peer.into());
        }
        if !server_has_mls {
            return Ok(if was_seen { SealingMode::Refused("server_dropped_mls") } else { SealingMode::SealedV1("server_without_mls") });
        }
        let mut peer_on_mls = self.group_record(conversation_id).is_some();
        if !peer_on_mls {
            let r = self.call("mls:devices", json!({ "conversationId": conversation_id }), vec![]).await?;
            peer_on_mls = r.body["devices"].as_array().into_iter().flatten().any(|d| d["serverUserId"] == peer);
        }
        if !peer_on_mls {
            return Ok(if was_seen { SealingMode::Refused("peer_left_mls") } else { SealingMode::SealedV1("peer_without_mls") });
        }
        self.mark_seen(peer);
        Ok(if self.registered { SealingMode::Mls } else { SealingMode::Refused("no_own_device") })
    }

    /// `ownDevices`: yours on this server, each named only by a certificate signed under your
    /// person key, from a group you share or from its last-resort KeyPackage.
    pub async fn own_devices(&mut self) -> Result<Vec<OwnDevice>, DriverError> {
        let r = self.call("mls:devices", json!({}), vec![]).await?;
        let mine = crate::device_certificate::read(&self.mls.device.certificate, &self.scope).map(|c| c.person_public_key).ok();
        let mut names: HashMap<String, String> = HashMap::from([(self.device_id().to_string(), self.device_name.clone())]);
        let ids: Vec<String> = self.records.groups.keys().cloned().collect();
        for c in ids {
            let Some(group) = self.load(&c) else { continue };
            for (_, cert) in self.mls.members(&group).unwrap_or_default() {
                if Some(cert.person_public_key) == mine {
                    names.entry(cert.device_id).or_insert(cert.device_name);
                }
            }
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut out = Vec::new();
        for d in r.body["devices"].as_array().into_iter().flatten().filter(|d| d["serverUserId"] == self.me.as_str()) {
            let id = d["deviceId"].as_str().unwrap_or_default().to_string();
            if !names.contains_key(&id) && let Some(kp) = bytes_of(&d["lastResortKeyPackage"], &r.binary) {
                // Checked, not trusted: one that doesn't verify or isn't yours names nothing.
                if let Ok(info) = self.mls.read_key_package(kp, now) && info.certificate.device_id == id && Some(info.certificate.person_public_key) == mine {
                    names.insert(id.clone(), info.certificate.device_name);
                }
            }
            let text = |k: &str| d[k].as_str().map(String::from);
            out.push(OwnDevice { name: names.get(&id).cloned(), this_device: id == self.device_id(), added_at: text("createdAt"), last_seen_at: text("lastSeenAt"), device_id: id });
        }
        Ok(out)
    }

    /// `diagnose`: one DM as this driver sees it, for support, in `MlsDmDiagnostics`' shape.
    pub async fn diagnose(&mut self, conversation_id: &str) -> Value {
        let group = self.load(conversation_id);
        let in_group = group.as_ref().and_then(|g| self.mls.members(g).ok()).map(|ms| {
            ms.into_iter().map(|(_, c)| json!({ "deviceId": c.device_id, "name": c.device_name, "thisDevice": c.device_id == self.device_id() })).collect::<Vec<_>>()
        });
        let record = self.group_record(conversation_id).map(|r| {
            json!({ "groupId": r.group_id, "epoch": group.as_ref().map_or(-1, |g| g.epoch().as_u64() as i64), "cursor": r.cursor, "joinedEpoch": r.joined_epoch })
        });
        let listed = self.call("mls:devices", json!({ "conversationId": conversation_id }), vec![]).await.ok().map(|r| r.body["devices"].clone());
        json!({
            "deviceId": self.device_id(),
            "registered": self.registered,
            "group": record,
            "inGroup": in_group,
            "listed": listed,
            "left": self.left.contains(conversation_id),
            "unjoinable": self.unjoinable.contains(conversation_id),
            "askedSecondsAgo": self.asked.get(conversation_id).map(|t| t.elapsed().as_secs()),
        })
    }

    /// `removeOwnDevice`: the server refuses that device from now on, and its groups drop it.
    pub async fn remove_own_device(&mut self, device_id: &str) -> Result<(), DriverError> {
        self.call("mls:device:remove", json!({ "deviceId": device_id }), vec![]).await?;
        let me = self.me.clone();
        self.handle_devices_changed(&me).await
    }

    /// `mls:devices:changed`. Adds wait for the next send; a device that's gone is removed now.
    pub async fn handle_devices_changed(&mut self, server_user_id: &str) -> Result<(), DriverError> {
        self.reconciled.clear();
        // One of yours changed, and it may be this one: a sync is how the server says so.
        if server_user_id == self.me && self.registered {
            self.call("mls:sync", json!({ "deviceId": self.device_id() }), vec![]).await?;
        }
        let conversations: Vec<String> = self.records.groups.keys().cloned().collect();
        for c in conversations {
            let Some(mut group) = self.load(&c) else { continue };
            let Some(peer) = self.peer_in(&c, &group, server_user_id) else { continue };
            if server_user_id != self.me && server_user_id != peer {
                continue;
            }
            if self.catch_up(&c, &mut group).await? {
                self.reconcile(&c, &mut group, &peer, false).await?;
            }
        }
        Ok(())
    }

    /// `mls:add:requested`: adds whatever is missing, as a send would.
    pub async fn handle_add_request(&mut self, conversation_id: &str, server_user_id: &str, device_id: &str) -> Result<(), DriverError> {
        if device_id == self.device_id() {
            return Ok(());
        }
        let Some(mut group) = self.load(conversation_id) else { return Ok(()) };
        if !self.catch_up(conversation_id, &mut group).await? {
            return Ok(());
        }
        let Some(peer) = self.peer_in(conversation_id, &group, server_user_id) else { return Ok(()) };
        if server_user_id != self.me && server_user_id != peer {
            return Ok(());
        }
        self.reconcile(conversation_id, &mut group, &peer, true).await
    }

    /// Pairing: each group's cursor now, which is what a history snapshot covers.
    pub fn group_positions(&mut self) -> Vec<GroupPosition> {
        let ids: Vec<String> = self.records.groups.keys().cloned().collect();
        ids.into_iter()
            .filter_map(|c| {
                let epoch = self.load(&c)?.epoch().as_u64();
                let r = self.group_record(&c)?;
                Some(GroupPosition { group_id: r.group_id.clone(), seq: r.cursor, epoch, conversation_id: c })
            })
            .collect()
    }

    /// Pairing: one of your own new devices added to every group now, as `addOwnDevice` does.
    /// `not_own_device` when the server doesn't list it as yours, which can trail its KeyPackages.
    pub async fn add_own_device(&mut self, device_id: &str) -> Result<Vec<OwnDeviceAdd>, DriverError> {
        let r = self.call("mls:devices", json!({}), vec![]).await?;
        let listed = r.body["devices"].as_array().into_iter().flatten().any(|d| d["serverUserId"] == self.me.as_str() && d["deviceId"] == device_id);
        if device_id == self.device_id() || !listed {
            return Err(DriverError::new("not_own_device", "The server doesn't list that device as one of yours."));
        }
        let me = self.me.clone();
        let ids: Vec<String> = self.records.groups.keys().cloned().collect();
        let mut out = Vec::new();
        for c in ids {
            let outcome = match self.load(&c) {
                None => Err("not_in_group"),
                Some(mut group) => match self.catch_up(&c, &mut group).await {
                    Ok(true) => match self.peer_in(&c, &group, &me) {
                        // The person key check is `vouch`'s, inside the reconcile, as a send's adds are.
                        Some(peer) => match self.reconcile(&c, &mut group, &peer, true).await {
                            Ok(()) if self.mls.members(&group).unwrap_or_default().iter().any(|(_, cert)| cert.device_id == device_id) => Ok(()),
                            Ok(()) => Err("no_key_package"),
                            Err(e) => Err(e.code),
                        },
                        None => Err("not_in_group"),
                    },
                    Ok(false) => Err("not_in_group"),
                    Err(e) => Err(DriverError::from(e).code),
                },
            };
            let add = outcome.is_ok().then(|| Some((self.group_record(&c)?.cursor, self.load(&c)?.epoch().as_u64()))).flatten();
            out.push(OwnDeviceAdd { conversation_id: c, error: outcome.err(), add });
        }
        Ok(out)
    }

    /// Rejoins: drops a copy that can't follow the log and joins again, or asks to be added.
    pub async fn request_add(&mut self, conversation_id: &str) -> Result<(), DriverError> {
        let mut stale = false;
        if let Some(mut group) = self.load(conversation_id) {
            if !self.left.contains(conversation_id) && !self.catch_up(conversation_id, &mut group).await? {
                self.drop_group(conversation_id, Some(&mut group));
                stale = true;
            }
        }
        if stale && self.join_by_itself(conversation_id).await {
            return Ok(());
        }
        self.ask_to_be_added(conversation_id, true).await
    }
}
