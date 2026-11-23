//! `@gryt/core`'s `mls/dmDriver.ts`, the half that takes things in: this device and its
//! KeyPackages on the server, Welcomes, and each group's log. One driver per server, run
//! from one task, so the calls for a conversation never overlap. Saved after every step.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use openmls::prelude::MlsGroup;
use openmls_traits::OpenMlsProvider as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::device_certificate::DeviceCertificate;
use crate::mls::{Mls, MlsDevice, Processed};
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
        let running_out = newest_last.is_some_and(|k| k.expires_at.saturating_sub(now) < RENEW_BEFORE_S);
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
