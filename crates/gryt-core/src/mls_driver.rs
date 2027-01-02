use crate::lang::tr;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{stream, StreamExt};
use openmls::prelude::MlsGroup;
use openmls_traits::OpenMlsProvider as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::device_certificate::DeviceCertificate;
use crate::mls::{Commit, Mls, MlsDevice, Processed, GROUP_HELD, OLD_WELCOME};
use crate::socketio::{bytes_of, placeholder};
use crate::transport::Request;
use crate::dm_archive::{self, Content};
use crate::dm_preview::{self, DmPreview};
use crate::identity::b64url;
use crate::server_pins::base64url_decode;
use crate::{mls_store, person_key};

pub const WIRE_TIMEOUT: Duration = Duration::from_secs(15);
const LOG_PAGE: u64 = 10;
const PUBLISH_BATCH: usize = 9;
const WELCOME_KEEP_S: u64 = 30 * 86_400;
const RENEW_BEFORE_S: u64 = 7 * 86_400;
const LAST_RESORT_FIXED_MS: i64 = 1_795_449_600_000;
const MAX_DEVICES_PER_PERSON: usize = 100;
const COMMIT_ATTEMPTS: usize = 5;
const OWN_DEVICE_ADDS_AT_ONCE: usize = 20;
const MAX_ATTACHMENT_IDS: usize = 10;
const HELD_PER_CONVERSATION: usize = 50;
const HELD_BYTES: usize = 2 * 1024 * 1024;
const SENT_KEPT: usize = 256;
const WELCOME_WAIT: Duration = Duration::from_secs(10);
const ASK_AGAIN: Duration = Duration::from_secs(60);
const JOIN_AGAIN: Duration = Duration::from_secs(5);
const NOT_ADDED_GRACE: Duration = Duration::from_secs(3);
const RESEND_AFTER: Duration = Duration::from_secs(2);
const SEND_GIVE_UP: Duration = Duration::from_secs(5 * 60);
const MAX_PREVIEW_PHONES: usize = 20;
const RATE_LIMIT_RETRIES: usize = 4;
const RATE_LIMIT_MAX_WAIT_MS: f64 = 15_000.0;
// A send fails at once on rate_limited, so a later message can't overtake one that's waiting.
const WAITS_OUT_RATE_LIMIT: [&str; 7] = ["mls:keypackages:publish", "mls:keypackages:claim", "mls:commit", "mls:log:fetch", "mls:sync", "mls:welcome:ack", "mls:groupinfo:put"];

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

    pub fn unreachable(&self) -> bool {
        self.error == "offline" || self.error == "timeout"
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.error, self.message)
    }
}

pub struct Answer {
    pub body: Value,
    pub binary: Vec<Vec<u8>>,
}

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
            return Err(Refusal::new("offline", tr("Not connected.")));
        }
        let reply = match tokio::time::timeout(WIRE_TIMEOUT, rx).await {
            Err(_) => return Err(Refusal::new("timeout", tr("The server didn't answer in time."))),
            Ok(Err(_)) => return Err(Refusal::new("offline", tr("The connection closed."))),
            Ok(Ok(r)) => r,
        };
        let body = reply.data.into_iter().next().unwrap_or(Value::Null);
        if body["ok"] == true {
            return Ok(Answer { body, binary: reply.binary });
        }
        let text = |k: &str| body[k].as_str().unwrap_or_default().to_string();
        Err(Refusal { error: text("error"), message: crate::lang::server(&text("message")), body })
    }
}

fn sent_ref(message: &[u8]) -> String {
    use sha2::Digest as _;
    b64url(&sha2::Sha256::digest(message))
}

pub trait MlsPins: Send + Sync {
    fn person_of(&self, conversation_id: &str, person_public_key: &[u8; 32]) -> Option<String>;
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

pub trait MlsEvents: Send {
    fn on_message(&mut self, message: Decrypted);
    fn on_undecryptable(&mut self, _conversation_id: &str, _seq: u64, _reason: &str) {}
    fn on_group_lost(&mut self, _conversation_id: &str, _reason: &str) {}
    fn on_joined(&mut self, _conversation_id: &str, _group_id: &str) {}
    fn on_device_removed(&mut self) {}
    fn on_held(&mut self, _conversation_id: &str, _count: usize) {}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupRecord {
    group_id: String,
    cursor: u64,
    joined_epoch: u64,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Records {
    groups: BTreeMap<String, GroupRecord>,
    key_packages: Vec<KeyPackageRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unattributed: Vec<Unattributed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sent: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    left_epochs: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Unattributed {
    conversation_id: String,
    seq: u64,
    epoch: u64,
    sender_server_user_id: String,
    sender_device_id: String,
    person_public_key: String,
    device_id: String,
    plaintext: String,
    created_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub conversation_id: String,
    pub group_id: String,
    pub seq: u64,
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
    lanes: HashMap<String, Arc<Lane>>,
    unjoinable: HashSet<String>,
    left: HashSet<String>,
    not_added: HashMap<String, std::time::Instant>,
    seen: HashSet<String>,
    reconciled: HashSet<String>,
    asked: HashMap<String, std::time::Instant>,
    failed_join_for_ask: HashMap<String, std::time::Instant>,
    retired: HashSet<String>,
    desynced: HashSet<String>,
    checked: HashSet<String>,
    joins: HashMap<String, HashMap<String, Join>>,
    logs_kept: HashSet<String>,
}

#[derive(Default)]
struct Lane {
    turn: tokio::sync::Mutex<()>,
    queued: AtomicUsize,
}

struct Queued<'a>(&'a Lane);

impl<'a> Queued<'a> {
    fn join(lane: &'a Lane) -> Self {
        lane.queued.fetch_add(1, SeqCst);
        Self(lane)
    }
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.0.queued.fetch_sub(1, SeqCst);
    }
}

type Shared<'a> = Mutex<&'a mut Driver>;

#[derive(Clone, Copy)]
struct Join {
    seq: u64,
    epoch: u64,
    by_this_device: bool,
}

impl Driver {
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
            lanes: HashMap::new(),
            unjoinable: HashSet::new(),
            left: HashSet::new(),
            not_added: HashMap::new(),
            seen: HashSet::new(),
            reconciled: HashSet::new(),
            asked: HashMap::new(),
            failed_join_for_ask: HashMap::new(),
            retired: HashSet::new(),
            desynced: HashSet::new(),
            checked: HashSet::new(),
            joins: HashMap::new(),
            logs_kept: HashSet::new(),
        };
        if sealed.is_none() {
            d.persist();
        }
        Ok(d)
    }

    pub fn device_id(&self) -> &str {
        &self.mls.device.device_id
    }

    pub fn set_predecessors(&mut self, keys: &[[u8; 32]]) {
        self.mls.set_predecessors(keys);
    }

    pub fn predecessor_count(&self) -> usize {
        self.mls.predecessor_count()
    }

    // False only once the old devices are off the server and out of every group, no group is out of sync, and no GroupInfo outside a group needs the key.
    pub async fn predecessors_needed(&mut self, conversations: &[String], old_devices: &[String]) -> bool {
        if self.mls.predecessor_count() == 0 {
            return false;
        }
        if conversations.is_empty() || old_devices.is_empty() || !self.desynced.is_empty() {
            return true;
        }
        // Out of sync is only known in memory, so each group is caught up once per session before it counts as in sync.
        for c in self.records.groups.keys().filter(|c| !self.checked.contains(*c)).cloned().collect::<Vec<_>>() {
            let Some(mut group) = self.load(&c) else { return true };
            if !matches!(self.catch_up(&c, &mut group).await, Ok(true)) {
                return true;
            }
            self.checked.insert(c);
        }
        let mut left = Vec::new();
        for c in self.records.groups.keys().cloned().collect::<Vec<_>>() {
            if let Some(group) = self.load(&c) {
                left.extend(self.mls.predecessors_in(&group));
            }
        }
        for id in &left {
            self.retire(id).await;
        }
        if !left.is_empty() {
            return true;
        }
        let Ok(listed) = self.call("mls:devices", json!({}), vec![]).await else { return true };
        if listed.body["devices"].as_array().into_iter().flatten().any(|d| d["serverUserId"] == self.me.as_str() && d["deviceId"].as_str().is_some_and(|id| old_devices.iter().any(|o| o == id))) {
            return true;
        }
        for c in conversations {
            if self.group_record(c).is_some() {
                continue;
            }
            match self.call("mls:groupinfo:get", json!({ "conversationId": c, "deviceId": self.device_id() }), vec![]).await {
                Ok(got) if bytes_of(&got.body["groupInfo"], &got.binary).is_some_and(|info| self.mls.needs_a_predecessor(info)) => return true,
                Ok(_) => {}
                Err(r) if r.error == "not_supported" || r.error == "no_group" => {}
                Err(_) => return true,
            }
        }
        false
    }

    pub fn retired(&self) -> impl Iterator<Item = &String> {
        self.retired.iter()
    }

    pub fn sign_key(&self) -> [u8; 32] {
        self.mls.device.sign_key()
    }

    fn persist(&mut self) {
        let app = serde_json::to_vec(&self.records).expect("records serialise");
        let sealed = mls_store::seal(&self.seed, &self.scope, &self.mls.snapshot(&app));
        (self.save)(sealed);
    }

    async fn call(&mut self, name: &str, payload: Value, attachments: Vec<Vec<u8>>) -> Result<Answer, Refusal> {
        Self::call_in(&Mutex::new(self), name, payload, attachments).await
    }

    async fn call_in(d: &Shared<'_>, name: &str, payload: Value, attachments: Vec<Vec<u8>>) -> Result<Answer, Refusal> {
        if !WAITS_OUT_RATE_LIMIT.contains(&name) {
            return Self::once(d, name, payload, attachments).await;
        }
        let lane = d.lock().expect("mls driver").lanes.entry(name.to_string()).or_default().clone();
        if lane.queued.load(SeqCst) > 0 {
            return Self::in_turn(d, &lane, name, payload, attachments, None).await;
        }
        let r = Self::once(d, name, payload.clone(), attachments.clone()).await;
        match r {
            Err(e) if e.error == "rate_limited" => Self::in_turn(d, &lane, name, payload, attachments, Some(e)).await,
            r => r,
        }
    }

    // Once refused, calls go one at a time until the queue empties: retried in parallel, they take each other's turn.
    async fn in_turn(d: &Shared<'_>, lane: &Lane, name: &str, payload: Value, attachments: Vec<Vec<u8>>, refusal: Option<Refusal>) -> Result<Answer, Refusal> {
        let _queued = Queued::join(lane);
        let _turn = lane.turn.lock().await;
        
        let mut r = match refusal {
            Some(e) => Err(e),
            None => Self::once(d, name, payload.clone(), attachments.clone()).await,
        };
        for tries in 0..RATE_LIMIT_RETRIES {
            let Err(e) = &r else { break };
            let Some(wait) = rate_limit_wait(name, e, tries) else { break };
            tokio::time::sleep(wait).await;
            r = Self::once(d, name, payload.clone(), attachments.clone()).await;
        }
        r
    }

    async fn once(d: &Shared<'_>, name: &str, payload: Value, attachments: Vec<Vec<u8>>) -> Result<Answer, Refusal> {
        let (wire, other_device) = {
            let d = d.lock().expect("mls driver");
            if d.removed {
                return Err(Refusal::new("device_removed", tr("This device was removed from encrypted messages on this server.")));
            }
            (d.wire.clone(), name == "mls:device:remove" && payload["deviceId"].as_str() != Some(d.device_id()))
        };
        let r = wire.call(name, payload, attachments).await;
        if let Err(e) = &r {
            // Removing another device names that one, so its device_removed says nothing about this one.
            if e.error == "device_removed" && !other_device {
                let mut d = d.lock().expect("mls driver");
                if !d.removed {
                    d.removed = true;
                    d.events.on_device_removed();
                }
            }
        }
        r
    }

    // Trust is set per conversation and shared by every group in flight, so each step sets it again.
    fn on<R>(d: &Shared<'_>, conversation_id: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut d = d.lock().expect("mls driver");
        d.trust(conversation_id);
        f(&mut d)
    }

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

    fn device_ids(&self, group: &MlsGroup) -> HashSet<String> {
        self.mls.members(group).unwrap_or_default().into_iter().map(|(_, c)| c.device_id).collect()
    }

    fn note_joins(&mut self, conversation_id: &str, had: &HashSet<String>, group: &MlsGroup, seq: u64, by_this_device: bool) {
        let join = Join { seq, epoch: group.epoch().as_u64(), by_this_device };
        for device in self.device_ids(group).into_iter().filter(|d| !had.contains(d)) {
            self.joins.entry(conversation_id.to_string()).or_default().insert(device, join);
        }
    }

    fn load(&mut self, conversation_id: &str) -> Option<MlsGroup> {
        let id = unhex(&self.records.groups.get(conversation_id)?.group_id)?;
        self.trust(conversation_id);
        self.mls.load_group(&id).ok().flatten()
    }

    fn drop_group(&mut self, conversation_id: &str, group: Option<&mut MlsGroup>) {
        if let Some(g) = group {
            let seen = self.records.left_epochs.entry(hex(g.group_id().as_slice())).or_default();
            *seen = (*seen).max(g.epoch().as_u64());
            let _ = g.delete(self.mls.provider.storage());
        }
        self.records.groups.remove(conversation_id);
        self.persist();
    }

    async fn top_up(&mut self, counts: &Value, force_last_resort: bool) -> Result<(), Refusal> {
        let now = now_s();
        let (expired, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.records.key_packages).into_iter().partition(|k| k.expires_at + WELCOME_KEEP_S < now);
        self.records.key_packages = kept;
        for k in &expired {
            self.mls.forget_key_package(&k.reference);
        }
        if !expired.is_empty() {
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

    fn apply_entry(&mut self, conversation_id: &str, group: &mut MlsGroup, e: &LogEntry) -> bool {
        let Some(rec) = self.records.groups.get(conversation_id).cloned() else { return false };
        if e.seq <= rec.cursor {
            return true;
        }
        let current = group.epoch().as_u64();
        match e.kind.as_str() {
            "commit" => {
                let had = self.device_ids(group);
                let ours = rec.pending_commit.as_deref() == Some(hex(&e.data).as_str());
                if ours {
                    if self.mls.merge(group).is_err() {
                        self.desynced.insert(conversation_id.into());
                        self.events.on_group_lost(conversation_id, "out_of_sync");
                        return false;
                    }
                } else if e.epoch < current {
                } else if e.epoch > current {
                    self.desynced.insert(conversation_id.into());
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
                            self.desynced.insert(conversation_id.into());
                            self.events.on_group_lost(conversation_id, "out_of_sync");
                            return false;
                        }
                    }
                }
                if let Some(r) = self.records.groups.get_mut(conversation_id) {
                    r.pending_commit = None;
                }
                self.note_joins(conversation_id, &had, group, e.seq, ours);
                self.note_people(conversation_id, group);
            }
            "proposal" => {
                if e.epoch == current && self.mls.process(group, &e.data).is_err() {
                    self.events.on_undecryptable(conversation_id, e.seq, "bad_proposal");
                }
            }
            _ if self.records.sent.contains(&sent_ref(&e.data)) => {}
            _ if e.epoch >= rec.joined_epoch => match self.mls.process(group, &e.data) {
                Ok(Processed::Own) => {}
                Ok(Processed::Application(plaintext, sender)) => {
                    let u = Unattributed {
                        conversation_id: conversation_id.into(),
                        seq: e.seq,
                        epoch: e.epoch,
                        sender_server_user_id: e.sender_server_user_id.clone(),
                        sender_device_id: e.sender_device_id.clone(),
                        person_public_key: b64url(&sender.person_public_key),
                        device_id: sender.device_id,
                        plaintext: b64url(&plaintext),
                        created_at: e.created_at.clone(),
                    };
                    if let Some(u) = self.attribute(u) {
                        self.hold_unattributed(u);
                    }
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

    fn attribute(&mut self, u: Unattributed) -> Option<Unattributed> {
        let key: Option<[u8; 32]> = base64url_decode(&u.person_public_key).and_then(|k| k.try_into().ok());
        let plaintext = base64url_decode(&u.plaintext);
        let (Some(key), Some(plaintext)) = (key, plaintext) else {
            self.events.on_undecryptable(&u.conversation_id, u.seq, "undecryptable");
            return None;
        };
        let Some(person) = self.pins.person_of(&u.conversation_id, &key) else { return Some(u) };
        if person != u.sender_server_user_id || u.device_id != u.sender_device_id {
            self.events.on_undecryptable(&u.conversation_id, u.seq, "undecryptable");
            return None;
        }
        self.events.on_message(Decrypted {
            conversation_id: u.conversation_id,
            seq: u.seq,
            epoch: u.epoch,
            sender_server_user_id: person.clone(),
            sender_device_id: u.device_id,
            plaintext,
            created_at: u.created_at,
        });
        self.mark_seen(&person);
        None
    }

    fn hold_unattributed(&mut self, u: Unattributed) {
        let mut touched = HashSet::from([u.conversation_id.clone()]);
        let c = u.conversation_id.clone();
        self.records.unattributed.push(u);
        let held = |d: &Self, c: &str| d.records.unattributed.iter().filter(|x| x.conversation_id == c).count();
        loop {
            let mut bytes: HashMap<&str, usize> = HashMap::new();
            for x in &self.records.unattributed {
                *bytes.entry(&x.conversation_id).or_default() += x.plaintext.len();
            }
            let from = if held(self, &c) > HELD_PER_CONVERSATION {
                c.clone()
            } else if bytes.values().sum::<usize>() > HELD_BYTES {
                bytes.into_iter().max_by_key(|(_, n)| *n).map(|(k, _)| k.to_string()).expect("over the cap")
            } else {
                break;
            };
            let oldest = self.records.unattributed.iter().position(|x| x.conversation_id == from).expect("counted above");
            let oldest = self.records.unattributed.remove(oldest);
            self.events.on_undecryptable(&oldest.conversation_id, oldest.seq, "undecryptable");
            touched.insert(from);
        }
        for t in touched {
            let n = held(self, &t);
            self.events.on_held(&t, n);
        }
    }

    pub fn retry_unattributed(&mut self) {
        if self.records.unattributed.is_empty() {
            return;
        }
        let held = std::mem::take(&mut self.records.unattributed);
        let (before, conversations): (usize, HashSet<String>) = (held.len(), held.iter().map(|u| u.conversation_id.clone()).collect());
        self.records.unattributed = held.into_iter().filter_map(|u| self.attribute(u)).collect();
        if self.records.unattributed.len() == before {
            return;
        }
        for c in conversations {
            let n = self.records.unattributed.iter().filter(|u| u.conversation_id == c).count();
            self.events.on_held(&c, n);
        }
        self.persist();
    }

    pub fn note_held(&mut self) {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for u in &self.records.unattributed {
            *counts.entry(u.conversation_id.clone()).or_default() += 1;
        }
        for (c, n) in counts {
            self.events.on_held(&c, n);
        }
    }

    async fn catch_up(&mut self, conversation_id: &str, group: &mut MlsGroup) -> Result<bool, Refusal> {
        Self::catch_up_in(&Mutex::new(self), conversation_id, group).await
    }

    async fn catch_up_in(d: &Shared<'_>, conversation_id: &str, group: &mut MlsGroup) -> Result<bool, Refusal> {
        loop {
            let Some(rec) = Self::on(d, conversation_id, |d| d.records.groups.get(conversation_id).cloned()) else { return Ok(false) };
            let payload = json!({ "conversationId": conversation_id, "after": rec.cursor, "limit": LOG_PAGE });
            let r = Self::call_in(d, "mls:log:fetch", payload, vec![]).await?;
            let done = Self::on(d, conversation_id, |d| {
                if r.body["group"]["groupId"].as_str().is_some_and(|g| g != rec.group_id) {
                    d.desynced.insert(conversation_id.into());
                    d.events.on_group_lost(conversation_id, "out_of_sync");
                    return Some(false);
                }
                if r.body["gap"] == true && rec.cursor > 0 {
                    d.events.on_undecryptable(conversation_id, rec.cursor + 1, "gap");
                }
                for v in r.body["entries"].as_array().into_iter().flatten() {
                    let Some(e) = LogEntry::read(v, &r.binary) else { continue };
                    if !d.apply_entry(conversation_id, group, &e) {
                        return Some(false);
                    }
                }
                let next = r.body["nextCursor"].as_u64().unwrap_or(0);
                if let Some(g) = d.records.groups.get_mut(conversation_id) {
                    if next > g.cursor {
                        g.cursor = next;
                        d.persist();
                    }
                }
                (r.body["hasMore"] != true).then_some(true)
            });
            if let Some(done) = done {
                return Ok(done);
            }
        }
    }

    fn join_from(&mut self, w: &WelcomeDelivery) -> Joined {
        let Some(conversation_id) = w.conversation_id.clone() else { return Joined::NotOurs };
        let Ok(refs) = self.mls.welcome_refs(&w.data) else { return Joined::NotOurs };
        let Some(kp) = self.records.key_packages.iter().find(|k| refs.contains(&k.reference)).cloned() else { return Joined::NotOurs };
        if self.records.groups.get(&conversation_id).is_some_and(|g| g.group_id == w.group_id) {
            return Joined::NotOurs;
        }
        self.trust(&conversation_id);
        let mut group = match self.mls.join_newer(&w.data, |id| self.records.left_epochs.get(&hex(id)).copied()) {
            Ok(group) => group,
            Err(e) if e == OLD_WELCOME || e == GROUP_HELD => return Joined::NotOurs,
            Err(e) => {
                eprintln!("mls      couldn't join {conversation_id}: {e}");
                return Joined::Retry;
            }
        };
        let people: HashSet<Option<String>> = self.people_in(&conversation_id, &group).into_iter().collect();
        if hex(group.group_id().as_slice()) != w.group_id || people.contains(&None) || people.len() > 2 || !people.contains(&Some(self.me.clone())) {
            let _ = group.delete(self.mls.provider.storage());
            return Joined::NotOurs;
        }
        let epoch = group.epoch().as_u64();
        self.records.groups.insert(conversation_id.clone(), GroupRecord { group_id: w.group_id.clone(), cursor: 0, joined_epoch: epoch, pending_commit: None });
        self.desynced.remove(&conversation_id);
        if !kp.last_resort {
            self.records.key_packages.retain(|k| k.reference != kp.reference);
        }
        self.note_people(&conversation_id, &group);
        self.persist();
        Joined::Joined { last_resort: kp.last_resort }
    }

    async fn take_welcome(&mut self, w: &WelcomeDelivery) -> Result<Option<bool>, Refusal> {
        let Some(conversation_id) = w.conversation_id.clone().filter(|_| w.device_id == self.device_id()) else { return Ok(None) };
        let joined = self.join_from(w);
        if let Joined::Retry = joined {
            // Opening a Welcome uses up its key even when the join is refused, so the same one never works later.
            if !self.join_by_itself(&conversation_id).await {
                self.unjoinable.insert(conversation_id);
                return Ok(None);
            }
            self.unjoinable.remove(&conversation_id);
        }
        self.call("mls:welcome:ack", json!({ "deviceId": self.device_id(), "welcomeIds": [w.welcome_id] }), vec![]).await?;
        let Joined::Joined { last_resort } = joined else { return Ok(Some(false)) };
        self.reconciled.remove(&conversation_id);
        self.unjoinable.remove(&conversation_id);
        self.left.remove(&conversation_id);
        self.events.on_joined(&conversation_id, &w.group_id);
        if let Some(mut group) = self.load(&conversation_id) {
            self.catch_up(&conversation_id, &mut group).await?;
        }
        Ok(Some(last_resort))
    }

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

    async fn replace_if_other_person(&mut self) -> Result<(), Refusal> {
        let own = person_key::derive(&self.seed, &self.scope).map_err(|e| Refusal::new("failed", &e))?.public_key;
        let stored = crate::device_certificate::read(&self.mls.device.certificate, &self.scope).map(|c| c.person_public_key);
        if stored == Ok(own) {
            return Ok(());
        }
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

    pub async fn handle_message(&mut self, entry: LogEntry) -> Result<(), Refusal> {
        let c = entry.conversation_id.clone();
        let Some(mut group) = self.load(&c) else {
            // A commit can be a member getting in, with a GroupInfo this device may join from where the last one failed.
            if (entry.kind == "application" || self.asked.contains_key(&c)) && entry.sender_device_id != self.device_id() {
                self.not_added.entry(c).or_insert_with(|| std::time::Instant::now() + NOT_ADDED_GRACE);
            }
            return Ok(());
        };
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

    pub fn next_due(&self) -> Option<std::time::Instant> {
        self.not_added.values().min().copied()
    }

    pub async fn run_due(&mut self) {
        let now = std::time::Instant::now();
        let due: Vec<String> = self.not_added.iter().filter(|(_, at)| **at <= now).map(|(c, _)| c.clone()).collect();
        for c in due {
            self.not_added.remove(&c);
            if self.left.contains(&c) || self.unjoinable.contains(&c) || self.group_record(&c).is_some() {
                continue;
            }
            if !self.join_by_itself(&c).await {
                let _ = self.ask_to_be_added(&c, false).await;
            }
        }
    }

    pub async fn handle_welcome(&mut self, w: WelcomeDelivery) -> Result<(), Refusal> {
        if let Some(used_last_resort) = self.take_welcome(&w).await? {
            self.sync_and_top_up(used_last_resort).await?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupPosition {
    pub conversation_id: String,
    pub group_id: String,
    pub seq: u64,
    pub epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnDeviceOutcome {
    Added,
    AddedByOther,
    Failed,
}

fn rate_limit_wait(name: &str, e: &Refusal, tries: usize) -> Option<Duration> {
    if e.error != "rate_limited" || tries >= RATE_LIMIT_RETRIES || !WAITS_OUT_RATE_LIMIT.contains(&name) {
        return None;
    }
    let ms = match &e.body["retryAfterMs"] {
        Value::Null => 1_000.0,
        v => v.as_f64()?,
    };
    (0.0..=RATE_LIMIT_MAX_WAIT_MS).contains(&ms).then(|| Duration::from_millis(ms as u64))
}

fn first_in(order: &[String], mut ids: Vec<String>) -> Vec<String> {
    ids.sort_by_key(|id| order.iter().position(|o| o == id).unwrap_or(order.len()));
    ids
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnDeviceAdd {
    pub conversation_id: String,
    pub group_id: String,
    pub outcome: OwnDeviceOutcome,
    pub error: Option<&'static str>,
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

    pub fn not_let_in(&self) -> bool {
        self.code == "waiting_for_welcome"
    }
}

impl From<Refusal> for DriverError {
    fn from(r: Refusal) -> Self {
        let code = match r.error.as_str() {
            "offline" => "offline",
            "timeout" => "timeout",
            "device_removed" => "device_removed",
            "request_waiting" => "request_waiting",
            "request_text_only" => "request_text_only",
            "request_too_long" => "request_too_long",
            "too_many_requests" => "too_many_requests",
            _ => "refused",
        };
        Self { code, message: r.to_string(), refusal: Some(r) }
    }
}

pub struct Flight {
    pub conversation_id: String,
    peer: String,
    plaintext: Vec<u8>,
    attachment_ids: Vec<String>,
    placeholder: bool,
    preview: Option<DmPreview>,
    message: Option<Vec<u8>>,
    previews: Option<Value>,
    local: BTreeMap<String, String>,
    pub give_up: std::time::Instant,
}

impl Flight {
    pub fn new(conversation_id: &str, peer: &str, plaintext: &[u8], attachment_ids: &[String]) -> Self {
        Self {
            conversation_id: conversation_id.into(),
            peer: peer.into(),
            plaintext: plaintext.into(),
            attachment_ids: attachment_ids.into(),
            placeholder: true,
            preview: None,
            message: None,
            previews: None,
            local: BTreeMap::new(),
            give_up: std::time::Instant::now() + SEND_GIVE_UP,
        }
    }

    pub fn for_content(conversation_id: &str, peer: &str, content: &Content, sender_name: Option<&str>, attachment_ids: &[String]) -> Self {
        let mut f = Self::new(conversation_id, peer, &dm_archive::encode(content), attachment_ids);
        f.placeholder = matches!(content, Content::Message { .. });
        f.preview = dm_archive::notification_line(content).zip(sender_name.filter(|n| !n.is_empty())).map(|(b, t)| DmPreview {
            t: t.into(),
            b,
            o: Some(conversation_id.into()),
            m: Some(content.id().into()),
        });
        f
    }

    pub fn attachment_ids(&self) -> &[String] {
        &self.attachment_ids
    }

    pub fn renew(&mut self) {
        self.give_up = std::time::Instant::now() + SEND_GIVE_UP;
    }

    pub fn with_local(mut self, local: BTreeMap<String, String>) -> Self {
        self.local = local;
        self
    }

    pub fn local(&self) -> &BTreeMap<String, String> {
        &self.local
    }

    pub async fn refile(&mut self, uploads: &dyn crate::refile::Uploads, content: &mut Content) -> bool {
        let (mut ids, mut local) = (self.attachment_ids.clone(), self.local.clone());
        if !crate::refile::refile(uploads, &self.conversation_id, content, &mut ids, &mut local).await {
            return false;
        }
        let name = self.preview.as_ref().map(|p| p.t.clone());
        let fresh = Self::for_content(&self.conversation_id, &self.peer, content, name.as_deref(), &ids).with_local(local);
        *self = Self { give_up: self.give_up, ..fresh };
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnDevice {
    pub device_id: String,
    pub name: Option<String>,
    pub added_at: Option<String>,
    pub last_seen_at: Option<String>,
    pub this_device: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SealingMode {
    Mls,
    SealedV1(&'static str),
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

    fn peer_in(&self, conversation_id: &str, group: &MlsGroup, pushed_by: &str) -> Option<String> {
        self.people_in(conversation_id, group)
            .into_iter()
            .flatten()
            .find(|p| *p != self.me)
            .or_else(|| (pushed_by != self.me).then(|| pushed_by.to_string()))
    }

    async fn commit_with_retry(
        &mut self,
        conversation_id: &str,
        group: &mut MlsGroup,
        build: impl FnMut(&mut Self, &mut MlsGroup) -> Option<Commit>,
    ) -> Result<(), DriverError> {
        Self::commit_with_retry_in(&Mutex::new(self), conversation_id, group, build).await
    }

    async fn commit_with_retry_in(
        d: &Shared<'_>,
        conversation_id: &str,
        group: &mut MlsGroup,
        mut build: impl FnMut(&mut Self, &mut MlsGroup) -> Option<Commit>,
    ) -> Result<(), DriverError> {
        for _ in 0..COMMIT_ATTEMPTS {
            let prepared = Self::on(d, conversation_id, |d| {
                let c = build(d, group)?;
                if let Some(r) = d.records.groups.get_mut(conversation_id) {
                    r.pending_commit = Some(hex(&c.commit));
                }
                d.persist();
                let mut payload = json!({ "conversationId": conversation_id, "deviceId": d.device_id(), "commit": placeholder(0) });
                let mut attachments = vec![c.commit];
                if let Some(w) = c.welcome {
                    payload["welcome"] = placeholder(1);
                    attachments.push(w);
                }
                Some((payload, attachments, d.device_ids(group)))
            });
            let Some((payload, attachments, had)) = prepared else { return Ok(()) };
            let r = Self::call_in(d, "mls:commit", payload, attachments).await;
            Self::on(d, conversation_id, |d| {
                if let Ok(answer) = &r {
                    d.mls.merge(group).map_err(|e| DriverError::new("not_in_group", &e))?;
                    d.note_joins(conversation_id, &had, group, answer.body["seq"].as_u64().unwrap_or(0), true);
                } else {
                    let _ = d.mls.clear_pending(group);
                }
                if let Some(rec) = d.records.groups.get_mut(conversation_id) {
                    rec.pending_commit = None;
                }
                d.persist();
                Ok::<_, DriverError>(())
            })?;
            match r {
                Ok(_) => {
                    Self::on(d, conversation_id, |d| d.note_people(conversation_id, group));
                    Self::publish_group_info_in(d, conversation_id, group).await;
                    return Ok(());
                }
                Err(e) if e.error == "stale_epoch" => {
                    if !Self::catch_up_in(d, conversation_id, group).await? {
                        return Err(DriverError::new("not_in_group", "This device lost its place in the group."));
                    }
                }
                Err(e) if e.error == "no_group" => {
                    let group_id = Self::on(d, conversation_id, |d| d.group_record(conversation_id).map(|g| g.group_id.clone()).unwrap_or_default());
                    if let Err(e) = Self::call_in(d, "mls:group:create", json!({ "conversationId": conversation_id, "groupId": group_id }), vec![]).await {
                        // A copy that has read the log was registered, so the server's word alone doesn't remove it.
                        Self::on(d, conversation_id, |d| {
                            if d.group_record(conversation_id).is_some_and(|g| g.cursor == 0) {
                                d.drop_group(conversation_id, Some(group));
                            }
                        });
                        return Err(e.into());
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(DriverError::new("commit_retries", "Other commits kept getting there first."))
    }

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

    async fn open_group(&mut self, conversation_id: &str) -> Result<bool, DriverError> {
        if self.group_record(conversation_id).is_some() {
            return Ok(true);
        }
        self.trust(conversation_id);
        let group = self.mls.create_group(None).map_err(|e| DriverError::new("refused", &e))?;
        let group_id = hex(group.group_id().as_slice());
        // Saved before the server hears of it, so a crash can't leave a group nobody holds.
        self.records.groups.insert(conversation_id.into(), GroupRecord { group_id: group_id.clone(), cursor: 0, joined_epoch: 0, pending_commit: None });
        self.desynced.remove(conversation_id);
        self.persist();
        match self.call("mls:group:create", json!({ "conversationId": conversation_id, "groupId": group_id }), vec![]).await {
            Ok(_) => {
                self.events.on_joined(conversation_id, &group_id);
                Ok(true)
            }
            Err(e) => {
                let mut group = group;
                self.drop_group(conversation_id, Some(&mut group));
                if e.error == "group_exists" { Ok(false) } else { Err(e.into()) }
            }
        }
    }

    async fn publish_group_info(&mut self, conversation_id: &str, group: &MlsGroup) {
        Self::publish_group_info_in(&Mutex::new(self), conversation_id, group).await
    }

    async fn publish_group_info_in(d: &Shared<'_>, conversation_id: &str, group: &MlsGroup) {
        let prepared = Self::on(d, conversation_id, |d| {
            let info = d.mls.group_info_for_joining(group).ok()?;
            Some((json!({ "conversationId": conversation_id, "deviceId": d.device_id(), "groupInfo": placeholder(0) }), info))
        });
        let Some((payload, info)) = prepared else { return };
        let _ = Self::call_in(d, "mls:groupinfo:put", payload, vec![info]).await;
    }

    async fn join_by_itself(&mut self, conversation_id: &str) -> bool {
        let Ok(got) = self.call("mls:groupinfo:get", json!({ "conversationId": conversation_id, "deviceId": self.device_id() }), vec![]).await else { return false };
        if self.group_record(conversation_id).is_some() {
            return true;
        }
        let Some(info) = bytes_of(&got.body["groupInfo"], &got.binary).map(<[u8]>::to_vec) else { return false };
        self.trust(conversation_id);
        let newer = self.mls.join_external_newer(&info, |id| self.records.left_epochs.get(&hex(id)).copied());
        let Ok((mut group, commit)) = newer else { return false };
        let payload = json!({ "conversationId": conversation_id, "deviceId": self.device_id(), "commit": placeholder(0) });
        let Ok(r) = self.call("mls:commit", payload, vec![commit]).await else {
            let _ = group.delete(self.mls.provider.storage());
            return false;
        };
        let group_id = hex(group.group_id().as_slice());
        let rec = GroupRecord { group_id: group_id.clone(), cursor: r.body["seq"].as_u64().unwrap_or(0), joined_epoch: group.epoch().as_u64(), pending_commit: None };
        self.records.groups.insert(conversation_id.into(), rec);
        self.desynced.remove(conversation_id);
        self.persist();
        self.note_people(conversation_id, &group);
        self.reconciled.remove(conversation_id);
        self.left.remove(conversation_id);
        self.events.on_joined(conversation_id, &group_id);
        self.publish_group_info(conversation_id, &group).await;
        for old in self.mls.predecessors_in(&group) {
            self.retire(&old).await;
        }
        true
    }

    // mls:group:replace deletes the log, which the old phone app's messages are still waiting in.
    pub fn keep_logs(&mut self, conversations: impl IntoIterator<Item = String>) {
        self.logs_kept = conversations.into_iter().collect();
    }

    pub fn release_log(&mut self, conversation_id: &str) {
        self.logs_kept.remove(conversation_id);
    }

    async fn retire(&mut self, old: &str) {
        if self.retired.contains(old) {
            return;
        }
        match self.call("mls:device:remove", json!({ "deviceId": old }), vec![]).await {
            Ok(_) => {
                self.retired.insert(old.into());
                let me = self.me.clone();
                let _ = self.handle_devices_changed(&me).await;
            }
            Err(r) if r.error == "device_removed" || r.error == "unknown_device" => {
                self.retired.insert(old.into());
            }
            Err(_) => {}
        }
    }

    pub async fn join_if_outside(&mut self, conversation_id: &str) -> bool {
        self.group_record(conversation_id).is_some() || (!self.left.contains(conversation_id) && self.join_by_itself(conversation_id).await)
    }

    async fn rebuild(&mut self, conversation_id: &str) -> bool {
        let mine = self.device_id().to_string();
        // With no GroupInfo (a group from before there was one) the server decides from dates.
        let got = self.call("mls:groupinfo:get", json!({ "conversationId": conversation_id, "deviceId": mine }), vec![]).await.ok();
        let Ok(listed) = self.call("mls:devices", json!({ "conversationId": conversation_id }), vec![]).await else { return false };
        let Ok(log) = self.call("mls:log:fetch", json!({ "conversationId": conversation_id, "after": 0, "limit": 1 }), vec![]).await else { return false };
        let Some(old_group_id) = log.body["group"]["groupId"].as_str().map(String::from) else { return false };
        let info = got.as_ref().and_then(|g| bytes_of(&g.body["groupInfo"], &g.binary));
        let in_group = info.map(|info| self.mls.group_info_device_ids(info).unwrap_or_default()).unwrap_or_default();
        let listed_ids: Vec<&str> = listed.body["devices"].as_array().into_iter().flatten().filter_map(|d| d["deviceId"].as_str()).collect();
        if in_group.iter().any(|id| listed_ids.contains(&id.as_str())) || self.group_record(conversation_id).is_some() {
            return self.group_record(conversation_id).is_some();
        }
        self.trust(conversation_id);
        let Ok(mut group) = self.mls.create_group(None) else { return false };
        let group_id = hex(group.group_id().as_slice());
        self.records.groups.insert(conversation_id.into(), GroupRecord { group_id: group_id.clone(), cursor: 0, joined_epoch: 0, pending_commit: None });
        self.desynced.remove(conversation_id);
        self.persist();
        let payload = json!({ "conversationId": conversation_id, "deviceId": mine, "oldGroupId": old_group_id, "groupId": group_id });
        if self.call("mls:group:replace", payload, vec![]).await.is_err() {
            self.drop_group(conversation_id, Some(&mut group));
            return false;
        }
        self.events.on_joined(conversation_id, &group_id);
        self.publish_group_info(conversation_id, &group).await;
        true
    }

    async fn ask_to_be_added(&mut self, conversation_id: &str, force: bool) -> Result<(), DriverError> {
        self.events.on_group_lost(conversation_id, "not_added");
        if !force && self.asked.get(conversation_id).is_some_and(|t| t.elapsed() < ASK_AGAIN) {
            return Ok(());
        }
        self.asked.insert(conversation_id.into(), std::time::Instant::now());
        self.call("mls:add:request", json!({ "conversationId": conversation_id, "deviceId": self.device_id() }), vec![]).await?;
        Ok(())
    }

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
        if self.join_by_itself(conversation_id).await || (!self.logs_kept.contains(conversation_id) && self.rebuild(conversation_id).await) {
            return Ok(());
        }
        let _ = self.ask_to_be_added(conversation_id, false).await;
        self.wait_for_welcome(conversation_id).await
    }

    pub async fn send(&mut self, conversation_id: &str, peer: &str, plaintext: &[u8], attachment_ids: &[String]) -> Result<u64, DriverError> {
        self.fly(&mut Flight::new(conversation_id, peer, plaintext, attachment_ids)).await
    }

    pub async fn fly(&mut self, f: &mut Flight) -> Result<u64, DriverError> {
        if f.attachment_ids.len() > MAX_ATTACHMENT_IDS {
            return Err(DriverError::new("too_many_attachments", tr("At most 10 files go with one message.")));
        }
        if self.removed {
            return Err(DriverError::new("device_removed", tr("This device was removed from encrypted messages on this server.")));
        }
        if !self.registered {
            return Err(DriverError::new("no_device", "This device isn't registered for MLS here. Call start() first."));
        }
        let mut rejoined = false;
        loop {
            if std::time::Instant::now() >= f.give_up {
                return Err(DriverError::new("gave_up", tr("The server didn't answer in time, so the message wasn't sent.")));
            }
            match self.send_once(f).await {
                Ok(seq) => return Ok(seq),
                Err(e) if e.code == "not_in_group" && !rejoined && !self.left.contains(f.conversation_id.as_str()) => rejoined = true,
                Err(e) if e.code == "timeout" => tokio::time::sleep(RESEND_AFTER).await,
                Err(e) => return Err(e),
            }
        }
    }

    async fn send_once(&mut self, f: &mut Flight) -> Result<u64, DriverError> {
        let Flight { conversation_id, peer, plaintext, attachment_ids, message, .. } = f;
        let (conversation_id, peer) = (conversation_id.as_str(), peer.as_str());
        if message.is_none() {
            self.ensure_open(conversation_id).await?;
        }
        let mut group = self.load(conversation_id);
        let caught_up = match group.as_mut() {
            Some(g) => self.catch_up(conversation_id, g).await?,
            None => false,
        };
        let Some(mut group) = group.filter(|_| caught_up) else {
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
            if self.records.sent.len() >= SENT_KEPT {
                self.records.sent.remove(0);
            }
            self.records.sent.push(sent_ref(&out));
            // The generation is used up whether or not the send arrives, so the state is saved first.
            self.persist();
            *message = Some(out);
            if let Some(preview) = &f.preview {
                f.previews = self.seal_previews(conversation_id, &group, preview).await;
            }
        }
        let mut payload = json!({ "conversationId": conversation_id, "deviceId": self.device_id(), "message": placeholder(0) });
        if !attachment_ids.is_empty() {
            payload["attachmentIds"] = json!(attachment_ids);
        }
        if !f.placeholder {
            payload["placeholder"] = false.into();
        }
        if let Some(previews) = &f.previews {
            payload["previews"] = previews.clone();
        }
        let r = self.call("mls:send", payload, vec![f.message.clone().unwrap_or_default()]).await?;
        Ok(r.body["seq"].as_u64().unwrap_or(0))
    }

    async fn seal_previews(&mut self, conversation_id: &str, group: &MlsGroup, preview: &DmPreview) -> Option<Value> {
        let listed = self.call("mls:devices", json!({ "conversationId": conversation_id }), vec![]).await.ok()?;
        let leaves: HashMap<String, [u8; 32]> = self.mls.members(group).ok()?.into_iter().map(|(_, c)| (c.device_id, c.leaf_signature_key)).collect();
        let mut out = Vec::new();
        for d in listed.body["devices"].as_array().into_iter().flatten() {
            let (Some(id), Some(key), Some(sig)) = (d["deviceId"].as_str(), d["dmPreviewKey"].as_str(), d["dmPreviewSig"].as_str()) else { continue };
            let Some(leaf) = leaves.get(id).filter(|_| id != self.device_id() && out.len() < MAX_PREVIEW_PHONES) else { continue };
            let Some(key) = base64url_decode(key) else { continue };
            if let Ok(key) = <[u8; 32]>::try_from(key.as_slice()) && dm_preview::verify_key(leaf, id, &key, sig) && let Some(blob) = dm_preview::seal(&key, id, preview) {
                out.push(json!({ "deviceId": id, "blob": blob }));
            }
        }
        (!out.is_empty()).then(|| Value::Array(out))
    }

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
                if let Ok(info) = self.mls.read_key_package(kp, now) && info.certificate.device_id == id && Some(info.certificate.person_public_key) == mine {
                    names.insert(id.clone(), info.certificate.device_name);
                }
            }
            let text = |k: &str| d[k].as_str().map(String::from);
            out.push(OwnDevice { name: names.get(&id).cloned(), this_device: id == self.device_id(), added_at: text("createdAt"), last_seen_at: text("lastSeenAt"), device_id: id });
        }
        Ok(out)
    }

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

    pub async fn remove_own_device(&mut self, device_id: &str) -> Result<(), DriverError> {
        match self.call("mls:device:remove", json!({ "deviceId": device_id }), vec![]).await {
            Err(e) if device_id != self.device_id() && (e.error == "device_removed" || e.error == "unknown_device") => {}
            r => {
                r?;
            }
        }
        let me = self.me.clone();
        self.handle_devices_changed(&me).await
    }

    pub async fn handle_devices_changed(&mut self, server_user_id: &str) -> Result<(), DriverError> {
        self.reconciled.clear();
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

    pub async fn handle_add_request(&mut self, conversation_id: &str, server_user_id: &str, device_id: &str) -> Result<(), DriverError> {
        if device_id == self.device_id() {
            return Ok(());
        }
        // A device that hasn't sent since an update isn't in yet, and may be the only one left able to get in.
        if self.load(conversation_id).is_none() {
            if self.failed_join_for_ask.get(conversation_id).is_some_and(|t| t.elapsed() < JOIN_AGAIN) {
                return Ok(());
            }
            if !self.join_if_outside(conversation_id).await {
                self.failed_join_for_ask.insert(conversation_id.into(), std::time::Instant::now());
                return Ok(());
            }
            self.failed_join_for_ask.remove(conversation_id);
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

    async fn claim_own(d: &Shared<'_>, conversation_id: &str, device_id: &str, own: &[u8; 32]) -> Result<Option<Vec<u8>>, DriverError> {
        for _ in 0..2 {
            let (me, payload) = Self::on(d, conversation_id, |d| {
                let devices = json!([{ "serverUserId": d.me, "deviceId": device_id }]);
                (d.me.clone(), json!({ "conversationId": conversation_id, "deviceId": d.device_id(), "devices": devices }))
            });
            let claim = Self::call_in(d, "mls:keypackages:claim", payload, vec![]).await?;
            let found = claim.body["keyPackages"].as_array().into_iter().flatten().find(|k| k["serverUserId"] == me.as_str() && k["deviceId"] == device_id);
            let Some(bytes) = found.and_then(|k| bytes_of(&k["keyPackage"], &claim.binary)) else { return Ok(None) };
            let Ok(info) = Self::on(d, conversation_id, |d| d.mls.read_key_package(bytes, now_s())) else { continue };
            if info.certificate.device_id != device_id || &info.certificate.person_public_key != own {
                return Err(DriverError::new("not_own_device", "That device's certificate isn't signed by your person key."));
            }
            return Ok(Some(bytes.to_vec()));
        }
        Ok(None)
    }

    async fn add_own_device_to(d: &Shared<'_>, conversation_id: &str, device_id: &str, own: &[u8; 32]) -> Result<OwnDeviceAdd, DriverError> {
        let group_id = Self::on(d, conversation_id, |d| d.group_record(conversation_id).map(|g| g.group_id.clone()).unwrap_or_default());
        let result = |d: &Self, outcome: OwnDeviceOutcome, error: Option<&'static str>| {
            let join = d.joins.get(conversation_id).and_then(|j| j.get(device_id)).copied();
            let outcome = match (outcome, join) {
                (OwnDeviceOutcome::Failed, _) => OwnDeviceOutcome::Failed,
                (_, Some(j)) if j.by_this_device => OwnDeviceOutcome::Added,
                _ => OwnDeviceOutcome::AddedByOther,
            };
            let add = join.filter(|_| outcome != OwnDeviceOutcome::Failed).map(|j| (j.seq, j.epoch));
            OwnDeviceAdd { conversation_id: conversation_id.into(), group_id: group_id.clone(), outcome, error, add }
        };
        let failed = |error| Self::on(d, conversation_id, |d| result(d, OwnDeviceOutcome::Failed, Some(error)));
        let Some(mut group) = Self::on(d, conversation_id, |d| d.load(conversation_id)) else { return Ok(failed("not_in_group")) };
        if !Self::catch_up_in(d, conversation_id, &mut group).await? {
            return Ok(failed("not_in_group"));
        }
        let in_tree = |d: &Self, g: &MlsGroup| d.device_ids(g).contains(device_id);
        let mut full = false;
        for _ in 0..2 {
            if Self::on(d, conversation_id, |d| in_tree(d, &group)) {
                break;
            }
            let Some(key_package) = Self::claim_own(d, conversation_id, device_id, own).await? else {
                return Ok(failed("no_key_package"));
            };
            let mut stale = false;
            Self::commit_with_retry_in(d, conversation_id, &mut group, |d, g| {
                if in_tree(d, g) {
                    return None;
                }
                let mine = d.mls.members(g).ok()?.iter().filter(|(_, c)| &c.person_public_key == own).count();
                full = mine >= MAX_DEVICES_PER_PERSON;
                if full {
                    return None;
                }
                d.mls.add(g, std::slice::from_ref(&key_package), now_s()).map_err(|_| stale = true).ok()
            })
            .await?;
            if !stale {
                break;
            }
        }
        if Self::on(d, conversation_id, |d| in_tree(d, &group)) {
            return Ok(Self::on(d, conversation_id, |d| result(d, OwnDeviceOutcome::Added, None)));
        }
        Ok(failed(if full { "too_many_devices" } else { "no_key_package" }))
    }

    pub async fn add_own_device(&mut self, device_id: &str, order: &[String], mut on_progress: impl FnMut(usize, usize)) -> Result<Vec<OwnDeviceAdd>, DriverError> {
        let r = self.call("mls:devices", json!({}), vec![]).await?;
        let listed = r.body["devices"].as_array().into_iter().flatten().any(|d| d["serverUserId"] == self.me.as_str() && d["deviceId"] == device_id);
        if device_id == self.device_id() || !listed {
            return Err(DriverError::new("not_own_device", "The server doesn't list that device as one of yours."));
        }
        let own = person_key::derive(&self.seed, &self.scope).map_err(|e| DriverError::new("error", &e))?.public_key;
        let ids = first_in(order, self.records.groups.keys().cloned().collect());
        let total = ids.len();
        let shared = Mutex::new(self);
        let (d, own) = (&shared, &own);
        let mut adds = stream::iter(ids.into_iter().enumerate())
            .map(|(i, c)| async move {
                let add = match Self::add_own_device_to(d, &c, device_id, own).await {
                    Err(e) if e.code == "not_own_device" => Err(e),
                    Err(e) => {
                        let group_id = Self::on(d, &c, |d| d.group_record(&c).map(|g| g.group_id.clone()).unwrap_or_default());
                        Ok(OwnDeviceAdd { conversation_id: c, group_id, outcome: OwnDeviceOutcome::Failed, error: Some(e.code), add: None })
                    }
                    Ok(add) => Ok(add),
                };
                (i, add)
            })
            .buffer_unordered(OWN_DEVICE_ADDS_AT_ONCE);
        let (mut out, mut refused) = (Vec::with_capacity(total), None);
        // A refusal still waits for the groups in flight, so none is dropped with its commit half sent.
        while let Some((i, add)) = adds.next().await {
            match add {
                Ok(add) => {
                    out.push((i, add));
                    on_progress(out.len(), total);
                }
                Err(e) => refused = refused.or(Some(e)),
            }
        }
        if let Some(e) = refused {
            return Err(e);
        }
        out.sort_by_key(|(i, _)| *i);
        Ok(out.into_iter().map(|(_, add)| add).collect())
    }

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

#[cfg(test)]
mod own_device_order {
    #[test]
    fn listed_groups_go_first_in_that_order_and_the_rest_keep_theirs() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(super::first_in(&s(&["c", "gone", "a"]), s(&["a", "b", "c", "d"])), s(&["c", "a", "b", "d"]));
        assert_eq!(super::first_in(&[], s(&["b", "a"])), s(&["b", "a"]));
    }
}

#[cfg(test)]
mod flight_renew {
    #[test]
    fn a_renewed_flight_gets_the_whole_wait_again() {
        let mut f = super::Flight::new("c1", "them", b"hi", &[]);
        f.give_up = std::time::Instant::now() - std::time::Duration::from_secs(1);
        f.renew();
        assert!(f.give_up > std::time::Instant::now() + super::SEND_GIVE_UP - std::time::Duration::from_secs(5));
    }
}

#[cfg(test)]
mod rate_limit_wait {
    use super::*;

    #[test]
    fn the_link_path_waits_what_the_server_says_up_to_four_times_and_a_send_never_waits() {
        let limited = |extra: Value| {
            let mut body = json!({ "ok": false, "error": "rate_limited", "message": "Too fast." });
            body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            Refusal { error: "rate_limited".into(), message: "Too fast.".into(), body }
        };
        let wait = |name, e: &Refusal, tries| super::rate_limit_wait(name, e, tries);
        assert_eq!(wait("mls:keypackages:claim", &limited(json!({ "retryAfterMs": 2500 })), 0), Some(Duration::from_millis(2500)));
        assert_eq!(wait("mls:commit", &limited(json!({ "retryAfterMs": null })), 3), Some(Duration::from_secs(1)));
        assert_eq!(wait("mls:sync", &limited(json!({})), 0), Some(Duration::from_secs(1)));
        assert_eq!(wait("mls:commit", &limited(json!({ "retryAfterMs": 15_000 })), 0), Some(Duration::from_secs(15)));
        assert_eq!(wait("mls:commit", &limited(json!({ "retryAfterMs": 15_001 })), 0), None);
        assert_eq!(wait("mls:commit", &limited(json!({ "retryAfterMs": -1 })), 0), None);
        assert_eq!(wait("mls:commit", &limited(json!({ "retryAfterMs": "soon" })), 0), None);
        assert_eq!(wait("mls:commit", &limited(json!({})), 4), None);
        assert_eq!(wait("mls:send", &limited(json!({})), 0), None);
        assert_eq!(wait("mls:commit", &Refusal::new("timeout", "x"), 0), None);
    }
}

#[cfg(test)]
mod takes_turns {
    use super::*;
    use std::time::Instant;

    struct NoPins;
    impl MlsPins for NoPins {
        fn person_of(&self, _: &str, _: &[u8; 32]) -> Option<String> {
            None
        }
        fn seen_on_mls(&self, _: &str) -> bool {
            false
        }
        fn mark_seen_on_mls(&self, _: &str) {}
    }
    struct NoEvents;
    impl MlsEvents for NoEvents {
        fn on_message(&mut self, _: Decrypted) {}
    }

    #[tokio::test]
    async fn removing_a_device_that_is_already_gone_leaves_this_one_alone() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let body = if r.name == "mls:device:remove" {
                    json!({ "ok": false, "error": "device_removed", "message": "That device was removed." })
                } else {
                    json!({ "ok": true, "devices": [] })
                };
                let _ = r.reply.send(crate::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let mut d = Driver::open(None, std::array::from_fn(|i| i as u8 + 1), "srv:gone", "laptop", "me", Wire::new(tx), Arc::new(NoPins), Box::new(NoEvents), Box::new(|_| {})).unwrap();
        assert!(d.remove_own_device("old-phone").await.is_ok());
        assert!(!d.removed, "another device being gone already is not this one being removed");
        let own = d.device_id().to_string();
        assert!(d.remove_own_device(&own).await.is_err());
        assert!(d.removed);
    }

    #[tokio::test]
    async fn once_refused_calls_go_one_at_a_time_so_all_of_them_get_through() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let (free, refusals) = (Arc::new(Mutex::new(Instant::now())), Arc::new(AtomicUsize::new(0)));
        let seen = (free.clone(), refusals.clone());
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let now = Instant::now();
                let mut free = seen.0.lock().unwrap();
                let body = if now < *free {
                    seen.1.fetch_add(1, SeqCst);
                    json!({ "ok": false, "error": "rate_limited", "message": "Too fast.", "retryAfterMs": (*free - now).as_millis() as u64 + 1 })
                } else {
                    *free = now + Duration::from_millis(30);
                    json!({ "ok": true })
                };
                let _ = r.reply.send(crate::transport::Reply { data: vec![body], binary: vec![] });
            }
        });
        let mut d = Driver::open(None, std::array::from_fn(|i| i as u8 + 1), "srv:turns", "laptop", "me", Wire::new(tx), Arc::new(NoPins), Box::new(NoEvents), Box::new(|_| {})).unwrap();
        let shared = Mutex::new(&mut d);
        let calls = (0..8).map(|_| Driver::call_in(&shared, "mls:keypackages:claim", json!({}), vec![]));
        let results = futures_util::future::join_all(calls).await;
        assert!(refusals.load(SeqCst) > 0);
        let failed: Vec<_> = results.iter().filter_map(|r| r.as_ref().err()).collect();
        assert!(failed.is_empty(), "{failed:?}");
    }

    #[tokio::test]
    async fn a_cancelled_call_frees_its_place_so_later_calls_run_in_parallel_again() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Request>();
        tokio::spawn(async move {
            let mut first = true;
            while let Some(r) = rx.recv().await {
                let body = if std::mem::take(&mut first) {
                    json!({ "ok": false, "error": "rate_limited", "message": "Too fast.", "retryAfterMs": 5000 })
                } else {
                    json!({ "ok": true })
                };
                tokio::spawn(async move {
                    if body["ok"] == true {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    let _ = r.reply.send(crate::transport::Reply { data: vec![body], binary: vec![] });
                });
            }
        });
        let mut d = Driver::open(None, std::array::from_fn(|i| i as u8 + 1), "srv:cancel", "laptop", "me", Wire::new(tx), Arc::new(NoPins), Box::new(NoEvents), Box::new(|_| {})).unwrap();
        let shared = Mutex::new(&mut d);
        let waiting = Driver::call_in(&shared, "mls:keypackages:claim", json!({}), vec![]);
        assert!(tokio::time::timeout(Duration::from_millis(50), waiting).await.is_err());
        let started = Instant::now();
        let calls = (0..3).map(|_| Driver::call_in(&shared, "mls:keypackages:claim", json!({}), vec![]));
        assert!(futures_util::future::join_all(calls).await.iter().all(|r| r.is_ok()));
        assert!(started.elapsed() < Duration::from_millis(250), "{:?}", started.elapsed());
    }
}

#[cfg(test)]
mod sender_from_leaf {
    use super::*;
    use ed25519_dalek::SigningKey;
    use rand_core::OsRng;

    const SCOPE: &str = "srv:leaf";

    struct Pins(Mutex<HashMap<[u8; 32], String>>);
    impl MlsPins for Pins {
        fn person_of(&self, _: &str, key: &[u8; 32]) -> Option<String> {
            self.0.lock().unwrap().get(key).cloned()
        }
        fn seen_on_mls(&self, _: &str) -> bool {
            false
        }
        fn mark_seen_on_mls(&self, _: &str) {}
    }

    #[derive(Clone, Default)]
    struct Seen(Arc<Mutex<Vec<String>>>);
    impl MlsEvents for Seen {
        fn on_message(&mut self, m: Decrypted) {
            self.0.lock().unwrap().push(format!("{} {} {}", m.sender_server_user_id, m.sender_device_id, String::from_utf8(m.plaintext).unwrap()));
        }
        fn on_undecryptable(&mut self, _: &str, seq: u64, reason: &str) {
            self.0.lock().unwrap().push(format!("{seq} {reason}"));
        }
    }

    struct Pair {
        d: Driver,
        group: MlsGroup,
        bob: Mls,
        bobs: MlsGroup,
        pins: Arc<Pins>,
        bob_key: [u8; 32],
        seen: Seen,
        mine: String,
        seq: u64,
    }

    impl Pair {
        fn new() -> Self {
            let (alice_seed, bob_seed): ([u8; 32], [u8; 32]) = (std::array::from_fn(|i| i as u8 + 1), std::array::from_fn(|i| i as u8 + 2));
            let person = |seed: &[u8; 32]| person_key::derive(seed, SCOPE).unwrap().public_key;
            let bob_key = person(&bob_seed);
            let pins = Arc::new(Pins(Mutex::new(HashMap::from([(person(&alice_seed), "alice".to_string()), (bob_key, "bob".to_string())]))));
            let seen = Seen::default();
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            let mut d = Driver::open(None, alice_seed, SCOPE, "laptop", "alice", Wire::new(tx), pins.clone(), Box::new(seen.clone()), Box::new(|_| {})).unwrap();
            let mine = d.device_id().to_string();
            let bob = Mls::new(MlsDevice::from_parts(&bob_seed, SCOPE, "phone", &mine, SigningKey::generate(&mut OsRng), now_s()).unwrap(), SCOPE, |_| true);
            d.trust("c");
            let mut group = d.mls.create_group(None).unwrap();
            let welcome = d.mls.add(&mut group, &[bob.key_package(now_s()).unwrap().0], now_s()).unwrap().welcome.unwrap();
            d.mls.merge(&mut group).unwrap();
            let record = GroupRecord { group_id: hex(group.group_id().as_slice()), cursor: 0, joined_epoch: group.epoch().as_u64(), pending_commit: None };
            d.records.groups.insert("c".into(), record);
            let bobs = bob.join(&welcome).unwrap();
            Self { d, group, bob, bobs, pins, bob_key, seen, mine, seq: 0 }
        }

        fn from_bob(&mut self, text: &str, who: &str, device: &str) {
            let data = self.bob.encrypt(&mut self.bobs, text.as_bytes()).unwrap();
            self.apply(data, who, device);
        }

        fn apply(&mut self, data: Vec<u8>, who: &str, device: &str) {
            let epoch = self.group.epoch().as_u64();
            self.apply_at(data, who, device, epoch);
        }

        fn apply_at(&mut self, data: Vec<u8>, who: &str, device: &str, epoch: u64) {
            self.seq += 1;
            let e = LogEntry { conversation_id: "c".into(), group_id: String::new(), seq: self.seq, kind: "message".into(), epoch, sender_server_user_id: who.into(), sender_device_id: device.into(), data, created_at: String::new() };
            assert!(self.d.apply_entry("c", &mut self.group, &e));
        }

        fn seen(&self) -> Vec<String> {
            self.seen.0.lock().unwrap().clone()
        }
    }

    #[test]
    fn the_sender_is_the_leaf_and_the_log_labels_must_match_it() {
        let mut p = Pair::new();
        let mine = p.mine.clone();
        p.from_bob("relabelled", "carol", &mine);
        p.from_bob("posing as this device", "alice", &mine);
        p.from_bob("wrong device", "bob", "other");
        p.from_bob("hei", "bob", &mine);
        let own = p.d.mls.encrypt(&mut p.group, b"own").unwrap();
        p.apply(own, "bob", &mine);
        p.from_bob("igjen", "bob", &mine);

        let expected = ["1 undecryptable".to_string(), "2 undecryptable".into(), "3 undecryptable".into(), format!("bob {mine} hei"), format!("bob {mine} igjen")];
        assert_eq!(p.seen(), expected);
    }

    #[test]
    fn a_sender_nobody_is_mapped_to_yet_waits_and_is_delivered_once_they_are() {
        let mut p = Pair::new();
        let mine = p.mine.clone();
        p.pins.0.lock().unwrap().remove(&p.bob_key);
        p.from_bob("while offline", "bob", &mine);
        p.from_bob("relabelled while offline", "carol", &mine);
        assert!(p.seen().is_empty());
        assert_eq!(p.d.records.unattributed.len(), 2);

        p.d.retry_unattributed();
        assert!(p.seen().is_empty());
        p.pins.0.lock().unwrap().insert(p.bob_key, "bob".into());
        p.d.retry_unattributed();
        p.from_bob("after", "bob", &mine);
        assert_eq!(p.seen(), [format!("bob {mine} while offline"), "2 undecryptable".into(), format!("bob {mine} after")]);
        assert!(p.d.records.unattributed.is_empty());
    }

    #[test]
    fn over_the_size_cap_the_biggest_conversation_lets_go_first() {
        let mut p = Pair::new();
        let held = |c: &str, seq: u64, n: usize| Unattributed {
            conversation_id: c.into(), seq, epoch: 0, sender_server_user_id: "bob".into(), sender_device_id: "d".into(),
            person_public_key: b64url(&p.bob_key), device_id: "d".into(), plaintext: "x".repeat(n), created_at: String::new(),
        };
        let (a, b) = (held("a", 1, HELD_BYTES / 2), held("a", 2, HELD_BYTES / 2));
        let newcomer = held("b", 3, 1000);
        p.d.hold_unattributed(a);
        p.d.hold_unattributed(b);
        p.d.hold_unattributed(newcomer);
        let left: Vec<(String, u64)> = p.d.records.unattributed.iter().map(|u| (u.conversation_id.clone(), u.seq)).collect();
        assert_eq!(left, [("a".to_string(), 2), ("b".to_string(), 3)]);
        assert_eq!(p.seen(), ["1 undecryptable".to_string()]);
    }

    #[test]
    fn a_conversation_holds_at_most_fifty_and_lets_go_of_its_oldest() {
        let mut p = Pair::new();
        let mine = p.mine.clone();
        p.pins.0.lock().unwrap().remove(&p.bob_key);
        for i in 0..52 {
            p.from_bob(&format!("{i}"), "bob", &mine);
        }
        assert_eq!(p.seen(), ["1 undecryptable".to_string(), "2 undecryptable".into()]);
        assert_eq!(p.d.records.unattributed.len(), 50);
    }

    #[test]
    fn an_own_send_from_an_epoch_already_gone_is_skipped_quietly() {
        let mut p = Pair::new();
        let epoch = p.group.epoch().as_u64();
        let sent = p.d.mls.encrypt(&mut p.group, b"mine").unwrap();
        p.d.records.sent.push(sent_ref(&sent));
        let unrecorded = p.d.mls.encrypt(&mut p.group, b"also mine").unwrap();
        for _ in 0..6 {
            p.d.mls.update(&mut p.group).unwrap();
            p.d.mls.merge(&mut p.group).unwrap();
        }
        p.apply_at(sent, "carol", "other", epoch);
        p.apply_at(unrecorded, "carol", "other", epoch);
        assert_eq!(p.seen(), ["2 undecryptable".to_string()]);
    }

    #[test]
    fn a_welcome_replayed_after_leaving_does_not_rejoin_the_old_epoch() {
        let mut p = Pair::new();
        let kp = p.d.mls.new_key_package(now_s(), true).unwrap();
        p.d.records.key_packages.push(KeyPackageRecord { reference: kp.reference, last_resort: true, created_at_ms: 0, expires_at: kp.expires_at });
        let mut theirs = p.bob.create_group(None).unwrap();
        let data = p.bob.add(&mut theirs, &[kp.bytes], now_s()).unwrap().welcome.unwrap();
        let group_id = hex(theirs.group_id().as_slice());
        let w = WelcomeDelivery { welcome_id: "w".into(), conversation_id: Some("d".into()), group_id, device_id: p.mine.clone(), data };
        assert!(matches!(p.d.join_from(&w), Joined::Joined { last_resort: true }));

        let mut group = p.d.load("d").unwrap();
        p.d.drop_group("d", Some(&mut group));
        assert!(matches!(p.d.join_from(&w), Joined::NotOurs));
        assert!(p.d.records.groups.get("d").is_none());
    }
}

#[cfg(test)]
mod lost_groups {
    use super::*;

    const SCOPE: &str = "srv:lost";

    struct Everyone;
    impl MlsPins for Everyone {
        fn person_of(&self, _: &str, _: &[u8; 32]) -> Option<String> {
            Some("someone".into())
        }
        fn seen_on_mls(&self, _: &str) -> bool {
            false
        }
        fn mark_seen_on_mls(&self, _: &str) {}
    }
    struct NoEvents;
    impl MlsEvents for NoEvents {
        fn on_message(&mut self, _: Decrypted) {}
    }

    // Answers each call by name and keeps the names it was asked, in order.
    fn driver(answer: fn(&str) -> Value) -> (Driver, Arc<Mutex<Vec<String>>>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                log.lock().unwrap().push(r.name.clone());
                let _ = r.reply.send(crate::transport::Reply { data: vec![answer(&r.name)], binary: vec![] });
            }
        });
        let d = Driver::open(None, std::array::from_fn(|i| i as u8 + 3), SCOPE, "laptop", "me", Wire::new(tx), Arc::new(Everyone), Box::new(NoEvents), Box::new(|_| {})).unwrap();
        (d, asked)
    }

    fn gryt1_scope() -> String {
        let f: Value = serde_json::from_str(include_str!("../tests/tsmls_groupinfo_gryt1_fixture.json")).unwrap();
        f["scope"].as_str().unwrap().into()
    }

    fn gryt1(key: &str) -> Vec<u8> {
        let f: Value = serde_json::from_str(include_str!("../tests/tsmls_groupinfo_gryt1_fixture.json")).unwrap();
        unhex(f[key].as_str().unwrap()).unwrap()
    }

    // Serves whatever GroupInfo is in `info` and takes every commit.
    fn serving(seed: &str, predecessor: bool) -> (Driver, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<u8>>>) {
        let (d, asked, info, _) = serving_listed(seed, predecessor);
        (d, asked, info)
    }

    fn serving_listed(seed: &str, predecessor: bool) -> (Driver, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<u8>>>, Arc<Mutex<Value>>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let (asked, info, devices) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(gryt1("groupInfo"))), Arc::new(Mutex::new(json!([]))));
        let (log, served, listing) = (asked.clone(), info.clone(), devices.clone());
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                log.lock().unwrap().push(r.name.clone());
                let (data, binary) = match r.name.as_str() {
                    "mls:groupinfo:get" => match r.payload["conversationId"].as_str() {
                        Some("group") => (json!({ "ok": false, "error": "not_supported", "message": "No." }), vec![]),
                        Some("plain") => (json!({ "ok": false, "error": "no_group", "message": "No." }), vec![]),
                        Some("offline") => (json!({ "ok": false, "error": "offline", "message": "No." }), vec![]),
                        Some("noinfo") => (json!({ "ok": false, "error": "no_group_info", "message": "No." }), vec![]),
                        _ => (json!({ "ok": true, "groupInfo": placeholder(0) }), vec![served.lock().unwrap().clone()]),
                    },
                    "mls:commit" => (json!({ "ok": true, "seq": 2 }), vec![]),
                    "mls:devices" => (json!({ "ok": true, "devices": listing.lock().unwrap().clone() }), vec![]),
                    "mls:log:fetch" if served.lock().unwrap().is_empty() => (json!({ "ok": false, "error": "offline", "message": "No." }), vec![]),
                    _ => (json!({ "ok": true }), vec![]),
                };
                let _ = r.reply.send(crate::transport::Reply { data: vec![data], binary });
            }
        });
        let mut d = Driver::open(None, gryt1(seed).try_into().unwrap(), &gryt1_scope(), "new", "me", Wire::new(tx), Arc::new(Everyone), Box::new(NoEvents), Box::new(|_| {})).unwrap();
        if predecessor {
            d.set_predecessors(&[gryt1("phoneSignKey").try_into().unwrap()]);
        }
        (d, asked, info, devices)
    }

    #[tokio::test]
    async fn the_phone_gets_in_with_its_old_key_leaves_a_groupinfo_and_retires_the_old_device() {
        let (mut d, asked, _) = serving("phoneSeed", true);
        assert!(d.join_if_outside("c").await);
        let asked = asked.lock().unwrap();
        assert!(asked.contains(&"mls:groupinfo:put".to_string()));
        assert!(asked.contains(&"mls:device:remove".to_string()));
    }

    async fn old_and_friend() -> (Vec<String>, String) {
        let (mut probe, _, _) = serving("phoneSeed", true);
        assert!(probe.join_if_outside("c").await);
        let group = probe.load("c").unwrap();
        let old = probe.mls.predecessors_in(&group);
        let f: Value = serde_json::from_str(include_str!("../tests/tsmls_groupinfo_gryt1_fixture.json")).unwrap();
        let friend = f["devices"].as_array().unwrap().iter().filter_map(Value::as_str).find(|d| !old.iter().any(|o| o == d)).unwrap().to_string();
        (old, friend)
    }

    fn this_and(d: &Driver, friend: &str) -> Value {
        json!([{ "serverUserId": "me", "deviceId": d.device_id() }, { "serverUserId": "someone", "deviceId": friend }])
    }

    #[tokio::test]
    async fn the_old_key_is_needed_until_the_phone_is_in_every_group_it_opens() {
        let (old, friend) = old_and_friend().await;
        let (mut d, _, _, devices) = serving_listed("phoneSeed", true);
        *devices.lock().unwrap() = this_and(&d, &friend);
        assert!(d.predecessors_needed(&["c".into()], &old).await);
        assert!(d.join_if_outside("c").await);
        assert!(d.predecessors_needed(&[], &old).await, "an empty list is a list that hasn't come yet");
        assert!(d.predecessors_needed(&["c".into()], &[]).await, "no old device known yet");
        assert!(!d.predecessors_needed(&["c".into()], &old).await);
        assert!(d.predecessors_needed(&["c".into(), "noinfo".into()], &old).await, "the old device may still publish one");
        d.desynced.insert("c".into());
        assert!(d.predecessors_needed(&["c".into()], &old).await, "its GroupInfo on the server may still hold the old leaf");
        let (mut friend, _, _) = serving("friendSeed", false);
        assert!(!friend.predecessors_needed(&["c".into()], &old).await);
    }

    #[tokio::test]
    async fn the_old_key_stays_while_the_server_still_lists_the_old_device() {
        let (old, friend) = old_and_friend().await;
        let (mut d, _, _, devices) = serving_listed("phoneSeed", true);
        *devices.lock().unwrap() = this_and(&d, &friend);
        assert!(d.join_if_outside("c").await);
        let mut listed = this_and(&d, &friend);
        listed.as_array_mut().unwrap().push(json!({ "serverUserId": "me", "deviceId": old[0] }));
        *devices.lock().unwrap() = listed;
        assert!(d.predecessors_needed(&["c".into()], &old).await);
        *devices.lock().unwrap() = this_and(&d, &friend);
        assert!(!d.predecessors_needed(&["c".into()], &old).await);
    }

    #[tokio::test]
    async fn the_old_key_goes_once_a_real_join_has_taken_the_old_leaf_out() {
        let (old, friend) = old_and_friend().await;
        let (mut d, _, info, devices) = serving_listed("phoneSeed", true);
        *devices.lock().unwrap() = this_and(&d, &friend);
        assert!(d.join_if_outside("c").await);
        let group = d.load("c").unwrap();
        assert!(d.mls.predecessors_in(&group).is_empty(), "reconcile took the old leaf out");
        let retired: Vec<String> = d.retired().cloned().collect();
        assert_eq!(retired, old);
        let saved = std::mem::take(&mut *info.lock().unwrap());
        assert!(d.predecessors_needed(&["c".into()], &retired).await, "a group not caught up this session may be out of sync");
        *info.lock().unwrap() = saved;
        assert!(!d.predecessors_needed(&["c".into(), "group".into(), "plain".into()], &retired).await);
        assert!(d.predecessors_needed(&["c".into(), "offline".into()], &retired).await);

        let (mut stuck, _, _) = serving("phoneSeed", true);
        assert!(stuck.join_if_outside("c").await);
        assert!(stuck.predecessors_needed(&["c".into()], &old).await, "the old leaf is still in the group");
    }
    #[tokio::test]
    async fn the_old_device_is_retired_once() {
        let (mut d, asked, _) = serving("phoneSeed", true);
        d.retire("old").await;
        d.retire("old").await;
        assert_eq!(asked.lock().unwrap().iter().filter(|n| *n == "mls:device:remove").count(), 1);
    }

    #[tokio::test]
    async fn a_failed_join_for_an_ask_is_tried_again_after_a_few_seconds() {
        let (mut d, asked, _) = serving("friendSeed", false);
        d.handle_add_request("c", "someone", "their-device").await.unwrap();
        let earlier = std::time::Instant::now().checked_sub(JOIN_AGAIN + Duration::from_millis(1)).unwrap();
        d.failed_join_for_ask.insert("c".into(), earlier);
        d.handle_add_request("c", "someone", "their-device").await.unwrap();
        assert_eq!(asked.lock().unwrap().iter().filter(|n| *n == "mls:groupinfo:get").count(), 2);
    }

    #[tokio::test]
    async fn a_device_that_asked_joins_once_a_member_got_in_and_left_a_groupinfo() {
        let (mut d, asked, info) = serving("friendSeed", false);
        let scope = gryt1_scope();
        assert!(!d.join_if_outside("c").await);
        let mut phone = Mls::new(MlsDevice::create(&gryt1("phoneSeed"), &scope, "phone", now_s()).unwrap(), &scope, |_| true);
        phone.set_predecessors(&[gryt1("phoneSignKey").try_into().unwrap()]);
        let (group, commit) = phone.join_external(&gryt1("groupInfo")).unwrap();
        let entry = LogEntry { conversation_id: "c".into(), group_id: hex(group.group_id().as_slice()), seq: 2, kind: "commit".into(), epoch: 1, sender_server_user_id: "me".into(), sender_device_id: phone.device.device_id.clone(), data: commit, created_at: String::new() };
        d.handle_message(entry.clone()).await.unwrap();
        assert!(d.next_due().is_none(), "a device that never asked leaves commits alone");
        d.ask_to_be_added("c", false).await.unwrap();
        *info.lock().unwrap() = phone.group_info_for_joining(&group).unwrap();
        d.handle_message(entry).await.unwrap();
        assert!(d.next_due().is_some());
        tokio::time::sleep(NOT_ADDED_GRACE + Duration::from_millis(100)).await;
        d.run_due().await;
        assert!(d.group_record("c").is_some());
        assert!(asked.lock().unwrap().contains(&"mls:groupinfo:put".to_string()));
    }

    #[tokio::test]
    async fn a_stream_of_asks_tries_one_join() {
        let (mut d, asked, _) = serving("friendSeed", false);
        for _ in 0..3 {
            d.handle_add_request("c", "someone", "their-device").await.unwrap();
        }
        assert_eq!(asked.lock().unwrap().iter().filter(|n| *n == "mls:groupinfo:get").count(), 1);
        assert!(d.group_record("c").is_none());
    }

    #[derive(Default)]
    struct Server {
        info: Vec<u8>,
        key_package: Vec<u8>,
        welcome: Vec<u8>,
        devices: Vec<(String, String)>,
        seq: u64,
    }

    fn served_by(server: Arc<Mutex<Server>>, seed: &str, me: &str) -> Driver {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let mut s = server.lock().unwrap();
                let (data, binary) = match r.name.as_str() {
                    "mls:groupinfo:get" => (json!({ "ok": true, "groupInfo": placeholder(0) }), vec![s.info.clone()]),
                    "mls:groupinfo:put" => {
                        s.info = r.attachments[0].clone();
                        (json!({ "ok": true }), vec![])
                    }
                    "mls:commit" => {
                        if let Some(w) = r.attachments.get(1) {
                            s.welcome = w.clone();
                        }
                        s.seq += 1;
                        (json!({ "ok": true, "seq": s.seq }), vec![])
                    }
                    "mls:keypackages:publish" if s.key_package.is_empty() => {
                        s.key_package = r.attachments[0].clone();
                        (json!({ "ok": true }), vec![])
                    }
                    "mls:devices" => (json!({ "ok": true, "devices": s.devices.iter().map(|(u, d)| json!({ "serverUserId": u, "deviceId": d })).collect::<Vec<_>>() }), vec![]),
                    "mls:keypackages:claim" => {
                        let (u, d) = s.devices.last().cloned().unwrap();
                        (json!({ "ok": true, "keyPackages": [{ "serverUserId": u, "deviceId": d, "keyPackage": placeholder(0) }] }), vec![s.key_package.clone()])
                    }
                    "mls:log:fetch" => (json!({ "ok": true, "entries": [] }), vec![]),
                    _ => (json!({ "ok": true }), vec![]),
                };
                let _ = r.reply.send(crate::transport::Reply { data: vec![data], binary });
            }
        });
        Driver::open(None, gryt1(seed).try_into().unwrap(), &gryt1_scope(), "new", me, Wire::new(tx), Arc::new(Everyone), Box::new(NoEvents), Box::new(|_| {})).unwrap()
    }

    #[tokio::test]
    async fn a_phone_that_never_sent_gets_in_when_a_keyless_friend_asks_and_adds_them() {
        let f: Value = serde_json::from_str(include_str!("../tests/tsmls_groupinfo_gryt1_fixture.json")).unwrap();
        let old_friend = f["devices"][1].as_str().unwrap().to_string();
        let server = Arc::new(Mutex::new(Server { info: gryt1("groupInfo"), ..Default::default() }));
        let mut phone = served_by(server.clone(), "phoneSeed", "me");
        phone.set_predecessors(&[gryt1("phoneSignKey").try_into().unwrap()]);
        let mut friend = served_by(server.clone(), "friendSeed", "someone");
        server.lock().unwrap().devices = vec![("me".into(), phone.device_id().into()), ("someone".into(), old_friend), ("someone".into(), friend.device_id().into())];
        friend.top_up(&json!({ "unclaimed": 0, "target": 1, "lastResort": true }), false).await.unwrap();
        assert!(!friend.join_if_outside("c").await);

        phone.handle_add_request("c", "someone", friend.device_id()).await.unwrap();
        let mut group = phone.load("c").expect("the phone got in by itself");
        let welcome = server.lock().unwrap().welcome.clone();
        assert!(!welcome.is_empty(), "and added the friend");
        let (group_id, friend_id) = (hex(group.group_id().as_slice()), friend.device_id().to_string());
        friend.handle_welcome(WelcomeDelivery { welcome_id: "w1".into(), conversation_id: Some("c".into()), group_id, device_id: friend_id, data: welcome }).await.unwrap();

        let hello = phone.mls.encrypt(&mut group, b"hello").unwrap();
        let mut theirs = friend.load("c").expect("the friend got in from the Welcome");
        assert!(matches!(friend.mls.process(&mut theirs, &hello), Ok(Processed::Application(m, _)) if m == b"hello"));
    }

    #[tokio::test]
    async fn a_group_from_before_groupinfo_is_rebuilt_when_the_server_has_none() {
        let (mut d, asked) = driver(|name| match name {
            "mls:groupinfo:get" => json!({ "ok": false, "error": "no_group_info", "message": "None." }),
            "mls:devices" => json!({ "ok": true, "devices": [] }),
            "mls:log:fetch" => json!({ "ok": true, "group": { "groupId": "aa" }, "entries": [] }),
            _ => json!({ "ok": true }),
        });
        assert!(d.rebuild("c").await);
        assert!(d.group_record("c").is_some());
        assert!(asked.lock().unwrap().contains(&"mls:group:replace".to_string()));
    }

    #[tokio::test]
    async fn a_group_the_old_phone_apps_messages_wait_in_is_never_rebuilt() {
        let (mut d, asked) = driver(|name| match name {
            "mls:groupinfo:get" => json!({ "ok": false, "error": "no_group_info", "message": "None." }),
            "mls:devices" => json!({ "ok": true, "devices": [] }),
            "mls:log:fetch" => json!({ "ok": true, "group": { "groupId": "aa" }, "entries": [] }),
            "mls:group:create" => json!({ "ok": false, "error": "group_exists", "message": "There." }),
            _ => json!({ "ok": true }),
        });
        d.keep_logs(["c".to_string()]);
        assert!(d.ensure_open("c").await.is_err());
        assert!(!asked.lock().unwrap().contains(&"mls:group:replace".to_string()));
        d.release_log("c");
        assert!(d.ensure_open("c").await.is_ok());
        assert!(asked.lock().unwrap().contains(&"mls:group:replace".to_string()));
    }

    #[tokio::test]
    async fn no_group_from_the_server_keeps_a_copy_that_has_read_the_log() {
        let (mut d, _) = driver(|name| match name {
            "mls:commit" => json!({ "ok": false, "error": "no_group", "message": "None." }),
            _ => json!({ "ok": false, "error": "group_exists", "message": "Taken." }),
        });
        d.trust("c");
        let mut group = d.mls.create_group(None).unwrap();
        d.records.groups.insert("c".into(), GroupRecord { group_id: hex(group.group_id().as_slice()), cursor: 5, joined_epoch: 0, pending_commit: None });
        let other = Mls::new(MlsDevice::create(&std::array::from_fn::<u8, 32, _>(|i| i as u8 + 4), SCOPE, "phone", now_s()).unwrap(), SCOPE, |_| true);
        let kp = other.key_package(now_s()).unwrap().0;
        let r = d.commit_with_retry("c", &mut group, |d, g| d.mls.add(g, std::slice::from_ref(&kp), now_s()).ok()).await;
        assert!(r.is_err());
        assert!(d.group_record("c").is_some());
    }
}
