// The React Native app's ts-mls group state, read only far enough to open application messages in its own epoch.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes128Gcm, Aes256Gcm};
use ed25519_dalek::{Signature, VerifyingKey};
use hkdf::Hkdf;
use serde_json::{json, Value};
use sha2::Sha256;
use zeroize::Zeroize;
pub use zeroize::Zeroizing;

use crate::device_certificate;
use crate::mls_driver::MlsPins;
use crate::old_archive::unhex;

const STATE_FORMAT: u8 = 1;
const TRIMMED_FORMAT: u8 = 0x71;
const STASH_FORMAT: u8 = 0x72;
const SUITE_1: u16 = 1;
const MLS10: u16 = 1;
const PRIVATE_MESSAGE: u16 = 2;
const APPLICATION: u8 = 1;
const MEMBER: u8 = 1;
const LEAF: u8 = 1;
const PARENT: u8 = 2;
const MAX_STEPS: u64 = 200;
const KEEP_GENERATIONS: usize = 10;
const MAX_MESSAGE_BYTES: usize = 1 << 20;

type Secret = Zeroizing<Vec<u8>>;

struct Tls<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Tls<'a> {
    fn new(b: &'a [u8]) -> Self {
        Tls { b, at: 0 }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(out)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }

    fn vec(&mut self) -> Option<&'a [u8]> {
        let first = self.u8()?;
        let mut n = usize::from(first & 0x3f);
        let extra = match first >> 6 {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => return None,
        };
        for _ in 0..extra {
            n = (n << 8) | usize::from(self.u8()?);
        }
        self.take(n)
    }

    fn present(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn done(&self) -> bool {
        self.at == self.b.len()
    }
}

trait Sink {
    fn bytes(&mut self, b: &[u8]);
}

impl Sink for Vec<u8> {
    fn bytes(&mut self, b: &[u8]) {
        self.extend_from_slice(b);
    }
}

fn sink_vec(out: &mut impl Sink, data: &[u8]) {
    match data.len() {
        n if n < 1 << 6 => out.bytes(&[n as u8]),
        n if n < 1 << 14 => out.bytes(&(0x4000 | n as u16).to_be_bytes()),
        n => out.bytes(&(0x8000_0000 | n as u32).to_be_bytes()),
    }
    out.bytes(data);
}

fn put_vec(out: &mut Vec<u8>, data: &[u8]) {
    sink_vec(out, data);
}

// Sized first so the buffer holding secrets never reallocates and leaves a copy behind.
fn written(write: impl Fn(&mut dyn FnMut(&[u8]))) -> Secret {
    let mut n = 0;
    write(&mut |b| n += b.len());
    let mut out = Zeroizing::new(Vec::with_capacity(n));
    write(&mut |b| out.extend_from_slice(b));
    out
}

struct Writer<'a>(&'a mut dyn FnMut(&[u8]));

impl Sink for Writer<'_> {
    fn bytes(&mut self, b: &[u8]) {
        (self.0)(b);
    }
}

fn expand_with_label(secret: &[u8], label: &str, context: &[u8], len: usize) -> Option<Secret> {
    let mut info = (len as u16).to_be_bytes().to_vec();
    put_vec(&mut info, format!("MLS 1.0 {label}").as_bytes());
    put_vec(&mut info, context);
    let mut out = Zeroizing::new(vec![0u8; len]);
    Hkdf::<Sha256>::from_prk(secret).ok()?.expand(&info, &mut out).ok()?;
    Some(out)
}

fn tree_secret(secret: &[u8], label: &str, generation: u32, len: usize) -> Option<Secret> {
    expand_with_label(secret, label, &generation.to_be_bytes(), len)
}

#[derive(Clone)]
struct Ratchet {
    secret: Secret,
    generation: u64,
    unused: Vec<(u32, Secret)>,
}

impl Ratchet {
    fn read_ts_mls(r: &mut Tls) -> Option<Self> {
        let secret = Zeroizing::new(r.vec()?.to_vec());
        let generation = u64::from(r.u32()?);
        let mut list = Tls::new(r.vec()?);
        let mut unused = Vec::new();
        while !list.done() {
            unused.push((list.u32()?, Zeroizing::new(list.vec()?.to_vec())));
        }
        Some(Ratchet { secret, generation, unused })
    }

    fn read(r: &mut Tls) -> Option<Self> {
        let secret = Zeroizing::new(r.vec()?.to_vec());
        let generation = r.u64()?;
        let mut unused = Vec::new();
        for _ in 0..r.u32()? {
            unused.push((r.u32()?, Zeroizing::new(r.vec()?.to_vec())));
        }
        Some(Ratchet { secret, generation, unused })
    }

    fn write(&self, out: &mut impl Sink) {
        sink_vec(out, &self.secret);
        out.bytes(&self.generation.to_be_bytes());
        out.bytes(&(self.unused.len() as u32).to_be_bytes());
        for (g, s) in &self.unused {
            out.bytes(&g.to_be_bytes());
            sink_vec(out, s);
        }
    }

    fn secret_for(&self, generation: u32) -> Option<Secret> {
        if u64::from(generation) < self.generation {
            return self.unused.iter().find(|(g, _)| *g == generation).map(|(_, s)| s.clone());
        }
        if u64::from(generation) - self.generation > MAX_STEPS {
            return None;
        }
        let mut secret = self.secret.clone();
        for g in self.generation..u64::from(generation) {
            secret = tree_secret(&secret, "secret", g as u32, 32)?;
        }
        Some(secret)
    }

    fn used(&mut self, generation: u32) {
        if u64::from(generation) < self.generation {
            self.unused.retain(|(g, _)| *g != generation);
            return;
        }
        let mut secret = self.secret.clone();
        for g in self.generation..=u64::from(generation) {
            let Some(next) = tree_secret(&secret, "secret", g as u32, 32) else { return };
            if g < u64::from(generation) {
                self.unused.push((g as u32, secret));
            }
            secret = next;
        }
        self.unused.sort_by_key(|(g, _)| *g);
        let extra = self.unused.len().saturating_sub(KEEP_GENERATIONS);
        self.unused.drain(..extra);
        self.secret = secret;
        self.generation = u64::from(generation) + 1;
    }
}

#[derive(Clone)]
struct Leaf {
    signature_key: Vec<u8>,
    identity: Vec<u8>,
}

fn read_leaf(r: &mut Tls) -> Option<Leaf> {
    r.vec()?;
    let signature_key = r.vec()?.to_vec();
    r.u16()?;
    let identity = r.vec()?.to_vec();
    for _ in 0..5 {
        r.vec()?;
    }
    match r.u8()? {
        1 => {
            r.take(16)?;
        }
        2 => {}
        3 => {
            r.vec()?;
        }
        _ => return None,
    }
    r.vec()?;
    r.vec()?;
    Some(Leaf { signature_key, identity })
}

fn context_ids(context: &[u8]) -> Option<(Vec<u8>, u64)> {
    let mut r = Tls::new(context);
    if r.u16()? != MLS10 || r.u16()? != SUITE_1 {
        return None;
    }
    Some((r.vec()?.to_vec(), r.u64()?))
}

#[derive(Clone)]
struct Epoch {
    context: Vec<u8>,
    group_id: Vec<u8>,
    epoch: u64,
    sender_data_secret: Secret,
    application: Vec<Option<Ratchet>>,
    leaves: Vec<Option<Leaf>>,
}

impl Epoch {
    fn read_ts_mls(state: &[u8]) -> Option<Self> {
        let (&format, body) = state.split_first()?;
        if format != STATE_FORMAT {
            return None;
        }
        let mut r = Tls::new(body);
        r.u16()?;
        r.u16()?;
        r.vec()?;
        r.u64()?;
        for _ in 0..3 {
            r.vec()?;
        }
        let context = body[..r.at].to_vec();
        let (group_id, epoch) = context_ids(&context)?;
        let mut sender_data_secret = None;
        for i in 0..10 {
            let v = r.vec()?;
            if i == 1 {
                sender_data_secret = Some(Zeroizing::new(v.to_vec()));
            }
        }
        let sender_data_secret = sender_data_secret.filter(|s| s.len() == 32)?;
        let mut nodes = Tls::new(r.vec()?);
        let mut application = Vec::new();
        let mut index = 0usize;
        while !nodes.done() {
            Ratchet::read_ts_mls(&mut nodes)?;
            let ratchet = Ratchet::read_ts_mls(&mut nodes)?;
            if index % 2 == 0 {
                application.push(Some(ratchet));
            }
            index += 1;
        }
        let mut tree = Tls::new(r.vec()?);
        let mut leaves = Vec::new();
        let mut index = 0usize;
        while !tree.done() {
            let node = match tree.u8()? {
                0 => None,
                1 => Some(tree.u8()?),
                _ => return None,
            };
            let leaf = match node {
                Some(LEAF) if index % 2 == 0 => Some(read_leaf(&mut tree)?),
                Some(PARENT) if index % 2 == 1 => {
                    tree.vec()?;
                    tree.vec()?;
                    tree.vec()?;
                    None
                }
                None => None,
                _ => return None,
            };
            if index % 2 == 0 {
                leaves.push(leaf);
            }
            index += 1;
        }
        Some(Epoch { context, group_id, epoch, sender_data_secret, application, leaves })
    }

    fn read(trimmed: &[u8]) -> Option<Self> {
        let (&format, body) = trimmed.split_first()?;
        if format != TRIMMED_FORMAT {
            return None;
        }
        let mut r = Tls::new(body);
        let context = r.vec()?.to_vec();
        let (group_id, epoch) = context_ids(&context)?;
        let sender_data_secret = Some(Zeroizing::new(r.vec()?.to_vec())).filter(|s| s.len() == 32)?;
        let mut application = Vec::new();
        for _ in 0..r.u32()? {
            application.push(if r.present()? { Some(Ratchet::read(&mut r)?) } else { None });
        }
        let mut leaves = Vec::new();
        for _ in 0..r.u32()? {
            leaves.push(if r.present()? { Some(Leaf { signature_key: r.vec()?.to_vec(), identity: r.vec()?.to_vec() }) } else { None });
        }
        r.done().then_some(Epoch { context, group_id, epoch, sender_data_secret, application, leaves })
    }

    fn write(&self, out: &mut impl Sink) {
        out.bytes(&[TRIMMED_FORMAT]);
        sink_vec(out, &self.context);
        sink_vec(out, &self.sender_data_secret);
        out.bytes(&(self.application.len() as u32).to_be_bytes());
        for ratchet in &self.application {
            out.bytes(&[ratchet.is_some() as u8]);
            if let Some(ratchet) = ratchet {
                ratchet.write(out);
            }
        }
        out.bytes(&(self.leaves.len() as u32).to_be_bytes());
        for leaf in &self.leaves {
            out.bytes(&[leaf.is_some() as u8]);
            if let Some(leaf) = leaf {
                sink_vec(out, &leaf.signature_key);
                sink_vec(out, &leaf.identity);
            }
        }
    }

    fn trimmed(&self) -> Secret {
        written(|f| self.write(&mut Writer(f)))
    }
}

pub struct OldGroup {
    pub conversation_id: String,
    pub group_id: String,
    pub cursor: u64,
    state: Secret,
    pending: Option<(Vec<u8>, Secret)>,
}

impl OldGroup {
    pub fn certificates(&self, scope: &str) -> Vec<device_certificate::DeviceCertificate> {
        let Some(e) = Epoch::read(&self.state) else { return Vec::new() };
        e.leaves.iter().flatten().filter_map(|l| device_certificate::read(&l.identity, scope).ok().filter(|c| c.leaf_signature_key.as_slice() == l.signature_key.as_slice())).collect()
    }

    pub fn own_devices_signing_with(&self, scope: &str, my_person_key: &[u8; 32], signing_keys: &[[u8; 32]]) -> Vec<String> {
        let keys: Vec<[u8; 32]> = signing_keys.iter().map(|k| ed25519_dalek::SigningKey::from_bytes(k).verifying_key().to_bytes()).collect();
        self.certificates(scope).into_iter().filter(|c| c.person_public_key == *my_person_key && keys.contains(&c.leaf_signature_key)).map(|c| c.device_id).collect()
    }
}

struct Record {
    conversation_id: String,
    group_id: String,
    cursor: u64,
    state: Secret,
    pending: Option<(Vec<u8>, Secret)>,
}

fn record_bytes(v: &Value) -> Option<Secret> {
    crate::server_pins::base64url_decode(v["$bytes"].as_str()?).map(Zeroizing::new)
}

fn wipe(v: &mut Value) {
    match v {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(wipe),
        Value::Object(o) => o.values_mut().for_each(wipe),
        _ => {}
    }
}

fn open_record(key: &[u8; 32], [scope, id, iv, ct]: &[String; 4]) -> Option<Record> {
    let nonce: [u8; 12] = unhex(iv)?.try_into().ok()?;
    let aad = format!("gryt-archive-v1:mls:{}", json!([scope, "group", id]));
    let plain = Zeroizing::new(Aes256Gcm::new(key.into()).decrypt(&nonce.into(), Payload { msg: &unhex(ct)?, aad: aad.as_bytes() }).ok()?);
    let mut record: Value = serde_json::from_slice(&plain).ok()?;
    let read = |record: &Value| {
        let pending = match &record["pending"] {
            Value::Null => None,
            p => Some((record_bytes(&p["commit"])?.to_vec(), record_bytes(&p["state"])?)),
        };
        Some(Record {
            conversation_id: record["conversationId"].as_str().filter(|c| c == id)?.to_string(),
            group_id: record["groupId"].as_str()?.to_ascii_lowercase(),
            cursor: record["cursor"].as_u64()?,
            state: record_bytes(&record["state"])?,
            pending,
        })
    };
    let out = read(&record);
    wipe(&mut record);
    out
}

// Its `mls` table's group row (scope, id, and hex of the iv and ciphertext), sealed as SqliteMlsStateStore wrote it.
pub fn open_mls_group(key: &[u8; 32], row: &[String; 4]) -> Option<OldGroup> {
    let r = open_record(key, row)?;
    let state = Epoch::read_ts_mls(&r.state)?.trimmed();
    let pending = r.pending.and_then(|(commit, s)| Some((commit, Epoch::read_ts_mls(&s)?.trimmed())));
    Some(OldGroup { conversation_id: r.conversation_id, group_id: r.group_id, cursor: r.cursor, state, pending })
}

pub fn encode_stash(at_ms: i64, groups: &[OldGroup]) -> Zeroizing<Vec<u8>> {
    written(|f| {
        let out = &mut Writer(f);
        out.bytes(&[STASH_FORMAT]);
        out.bytes(&at_ms.to_be_bytes());
        out.bytes(&(groups.len() as u32).to_be_bytes());
        for g in groups {
            sink_vec(out, g.conversation_id.as_bytes());
            sink_vec(out, g.group_id.as_bytes());
            out.bytes(&g.cursor.to_be_bytes());
            sink_vec(out, &g.state);
            out.bytes(&[g.pending.is_some() as u8]);
            if let Some((commit, state)) = &g.pending {
                sink_vec(out, commit);
                sink_vec(out, state);
            }
        }
    })
}

pub fn decode_stash(bytes: &[u8]) -> Option<(i64, Vec<OldGroup>)> {
    let mut r = Tls::new(bytes);
    if r.u8()? != STASH_FORMAT {
        return None;
    }
    let at = r.u64()? as i64;
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).ok();
    let mut groups = Vec::new();
    for _ in 0..r.u32()? {
        groups.push(OldGroup {
            conversation_id: text(r.vec()?)?,
            group_id: text(r.vec()?)?,
            cursor: r.u64()?,
            state: Zeroizing::new(r.vec()?.to_vec()),
            pending: if r.present()? { Some((r.vec()?.to_vec(), Zeroizing::new(r.vec()?.to_vec()))) } else { None },
        });
    }
    r.done().then_some((at, groups))
}

#[derive(Clone)]
pub struct Entry {
    pub seq: u64,
    pub kind: String,
    pub epoch: u64,
    pub sender_server_user_id: String,
    pub sender_device_id: String,
    pub data: Vec<u8>,
    pub created_at: String,
}

#[derive(Debug, PartialEq)]
pub struct Opened {
    pub seq: u64,
    pub epoch: u64,
    pub sender_id: String,
    pub sender_device_id: String,
    pub plaintext: Vec<u8>,
    pub created_at: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Recovered {
    pub opened: Vec<Opened>,
    pub unattributed: usize,
}

pub struct Who<'a> {
    pub scope: &'a str,
    pub my_person_key: [u8; 32],
    pub pins: &'a dyn MlsPins,
}

struct Message<'a> {
    group_id: &'a [u8],
    epoch: u64,
    authenticated_data: &'a [u8],
    encrypted_sender_data: &'a [u8],
    ciphertext: &'a [u8],
}

fn read_message(bytes: &[u8]) -> Option<Message<'_>> {
    let mut r = Tls::new(bytes);
    if r.u16()? != MLS10 || r.u16()? != PRIVATE_MESSAGE {
        return None;
    }
    let group_id = r.vec()?;
    let epoch = r.u64()?;
    if r.u8()? != APPLICATION {
        return None;
    }
    let m = Message { group_id, epoch, authenticated_data: r.vec()?, encrypted_sender_data: r.vec()?, ciphertext: r.vec()? };
    r.done().then_some(m)
}

enum Outcome {
    Opened(Opened),
    Unpinned,
}

fn open(e: &mut Epoch, m: &Message, who: &Who, conversation_id: &str, persons: &Persons, entry: &Entry) -> Option<Outcome> {
    if m.group_id != e.group_id.as_slice() || m.epoch != e.epoch || entry.epoch != e.epoch {
        return None;
    }
    let sample = &m.ciphertext[..m.ciphertext.len().min(32)];
    let key = expand_with_label(&e.sender_data_secret, "key", sample, 16)?;
    let nonce = expand_with_label(&e.sender_data_secret, "nonce", sample, 12)?;
    let mut aad = Vec::new();
    put_vec(&mut aad, m.group_id);
    aad.extend_from_slice(&m.epoch.to_be_bytes());
    aad.push(APPLICATION);
    let sender = Zeroizing::new(Aes128Gcm::new_from_slice(&key).ok()?.decrypt(nonce.as_slice().into(), Payload { msg: m.encrypted_sender_data, aad: &aad }).ok()?);
    let mut s = Tls::new(&sender);
    let (leaf_index, generation, reuse_guard) = (s.u32()?, s.u32()?, s.take(4)?);
    if !s.done() {
        return None;
    }
    let leaf = e.leaves.get(leaf_index as usize)?.as_ref()?;
    let person = persons.of(leaf_index)?;
    let cert = device_certificate::read(&leaf.identity, who.scope).ok()?;
    if cert.device_id != entry.sender_device_id {
        return None;
    }
    let ratchet = e.application.get(leaf_index as usize)?.as_ref()?;
    let secret = ratchet.secret_for(generation)?;
    let key = tree_secret(&secret, "key", generation, 16)?;
    let mut nonce = tree_secret(&secret, "nonce", generation, 12)?;
    for (n, g) in nonce.iter_mut().zip(reuse_guard) {
        *n ^= g;
    }
    let mut content_aad = Vec::new();
    put_vec(&mut content_aad, m.group_id);
    content_aad.extend_from_slice(&m.epoch.to_be_bytes());
    content_aad.push(APPLICATION);
    put_vec(&mut content_aad, m.authenticated_data);
    let plain = Zeroizing::new(Aes128Gcm::new_from_slice(&key).ok()?.decrypt(nonce.as_slice().into(), Payload { msg: m.ciphertext, aad: &content_aad }).ok()?);
    let mut p = Tls::new(&plain);
    let application_data = p.vec()?;
    let signature = p.vec()?;
    if !p.b[p.at..].iter().all(|b| *b == 0) {
        return None;
    }
    let mut tbs = Vec::new();
    tbs.extend_from_slice(&MLS10.to_be_bytes());
    tbs.extend_from_slice(&PRIVATE_MESSAGE.to_be_bytes());
    put_vec(&mut tbs, m.group_id);
    tbs.extend_from_slice(&m.epoch.to_be_bytes());
    tbs.push(MEMBER);
    tbs.extend_from_slice(&leaf_index.to_be_bytes());
    put_vec(&mut tbs, m.authenticated_data);
    tbs.push(APPLICATION);
    put_vec(&mut tbs, application_data);
    tbs.extend_from_slice(&e.context);
    let mut signed = Vec::new();
    put_vec(&mut signed, b"MLS 1.0 FramedContentTBS");
    put_vec(&mut signed, &tbs);
    let key: [u8; 32] = leaf.signature_key.as_slice().try_into().ok()?;
    VerifyingKey::from_bytes(&key).ok()?.verify_strict(&signed, &Signature::from_slice(signature).ok()?).ok()?;
    e.application[leaf_index as usize].as_mut()?.used(generation);
    match who.pins.person_of(conversation_id, &person) {
        None => Some(Outcome::Unpinned),
        Some(sender_id) if sender_id == entry.sender_server_user_id => {
            Some(Outcome::Opened(Opened { seq: entry.seq, epoch: e.epoch, sender_id, sender_device_id: cert.device_id, plaintext: application_data.to_vec(), created_at: entry.created_at.clone() }))
        }
        Some(_) => None,
    }
}

struct Persons(Vec<Option<[u8; 32]>>);

impl Persons {
    fn of(&self, leaf: u32) -> Option<[u8; 32]> {
        *self.0.get(leaf as usize)?
    }
}

// Every leaf has to be a Gryt device of you or of the one other person, or the group is left alone.
fn persons(e: &Epoch, who: &Who) -> Option<Persons> {
    let mut others = Vec::new();
    let mut out = Vec::new();
    for leaf in &e.leaves {
        let Some(leaf) = leaf else {
            out.push(None);
            continue;
        };
        let cert = device_certificate::read(&leaf.identity, who.scope).ok()?;
        if cert.leaf_signature_key.as_slice() != leaf.signature_key.as_slice() {
            return None;
        }
        if cert.person_public_key != who.my_person_key && !others.contains(&cert.person_public_key) {
            others.push(cert.person_public_key);
        }
        out.push(Some(cert.person_public_key));
    }
    (others.len() <= 1).then_some(Persons(out))
}

// Application messages after the cursor, in the stored epoch or the next one if the first commit at this epoch is the phone's own.
pub fn read_pending(group: &OldGroup, who: &Who, entries: &[Entry]) -> Recovered {
    let mut out = Recovered::default();
    let Some(mut current) = Epoch::read(&group.state) else { return out };
    let Some(current_persons) = persons(&current, who) else { return out };
    let mut next: Option<(Epoch, Persons)> = None;
    let mut committed = false;
    let mut last = group.cursor;
    for entry in entries {
        if entry.seq <= last {
            continue;
        }
        last = entry.seq;
        if entry.kind == "commit" {
            if !committed && entry.epoch == current.epoch {
                committed = true;
                if let Some((commit, state)) = &group.pending
                    && *commit == entry.data
                {
                    let after = Epoch::read(state).filter(|e| e.group_id == current.group_id && e.epoch == current.epoch + 1);
                    next = after.and_then(|e| Some((persons(&e, who)?, e))).map(|(p, e)| (e, p));
                }
            }
            continue;
        }
        if entry.kind != "application" || entry.data.len() > MAX_MESSAGE_BYTES {
            continue;
        }
        let Some(m) = read_message(&entry.data) else { continue };
        let outcome = if m.epoch == current.epoch {
            open(&mut current, &m, who, &group.conversation_id, &current_persons, entry)
        } else if let Some((e, p)) = next.as_mut().filter(|(e, _)| e.epoch == m.epoch) {
            open(e, &m, who, &group.conversation_id, p, entry)
        } else {
            None
        };
        match outcome {
            Some(Outcome::Opened(o)) => out.opened.push(o),
            Some(Outcome::Unpinned) => out.unattributed += 1,
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::Digest;
    use std::collections::HashMap;

    struct Fixed(HashMap<[u8; 32], String>);

    impl MlsPins for Fixed {
        fn person_of(&self, _: &str, key: &[u8; 32]) -> Option<String> {
            self.0.get(key).cloned()
        }

        fn seen_on_mls(&self, _: &str) -> bool {
            false
        }

        fn mark_seen_on_mls(&self, _: &str) {}
    }

    struct Fx {
        f: Value,
        scope: String,
        me: crate::person_key::PersonKeyPair,
        friend: [u8; 32],
        pins: Fixed,
    }

    fn fx() -> Fx {
        let f: Value = serde_json::from_str(include_str!("../tests/tsmls_pending_fixture.json")).unwrap();
        let scope = f["scope"].as_str().unwrap().to_string();
        let me = crate::person_key::derive(&unhex(f["mySeed"].as_str().unwrap()).unwrap(), &scope).unwrap();
        let friend = crate::person_key::derive(&Sha256::digest(b"gryt-tsmls-pending-friend"), &scope).unwrap().public_key;
        let pins = Fixed(HashMap::from([(me.public_key, "u1".to_string()), (friend, "u2".to_string())]));
        Fx { f, scope, me, friend, pins }
    }

    impl Fx {
        fn who(&self) -> Who<'_> {
            Who { scope: &self.scope, my_person_key: self.me.public_key, pins: &self.pins }
        }

        fn key(&self) -> [u8; 32] {
            unhex(self.f["archiveKey"].as_str().unwrap()).unwrap().try_into().unwrap()
        }

        fn row(&self, i: usize) -> [String; 4] {
            serde_json::from_value(self.f["groups"][i].clone()).unwrap()
        }

        fn group(&self, i: usize) -> OldGroup {
            open_mls_group(&self.key(), &self.row(i)).unwrap()
        }

        fn log(&self, conversation: &str) -> Vec<Entry> {
            self.f["logs"][conversation]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| Entry {
                    seq: e["seq"].as_u64().unwrap(),
                    kind: e["kind"].as_str().unwrap().into(),
                    epoch: e["epoch"].as_u64().unwrap(),
                    sender_server_user_id: e["senderServerUserId"].as_str().unwrap().into(),
                    sender_device_id: e["senderDeviceId"].as_str().unwrap().into(),
                    data: unhex(e["data"].as_str().unwrap()).unwrap(),
                    created_at: e["createdAt"].as_str().unwrap().into(),
                })
                .collect()
        }

        fn seqs(&self, g: &OldGroup, log: &[Entry]) -> Vec<u64> {
            read_pending(g, &self.who(), log).opened.iter().map(|o| o.seq).collect()
        }

        fn device(&self, name: &str) -> String {
            self.f["devices"][name].as_str().unwrap().into()
        }
    }

    fn with(g: &OldGroup, e: &Epoch, pending: Option<(Vec<u8>, Secret)>) -> OldGroup {
        OldGroup { conversation_id: g.conversation_id.clone(), group_id: g.group_id.clone(), cursor: g.cursor, state: e.trimmed(), pending }
    }

    fn leaf_of(x: &Fx, e: &Epoch, device: &str) -> u32 {
        e.leaves.iter().position(|l| l.as_ref().is_some_and(|l| device_certificate::read(&l.identity, &x.scope).unwrap().device_id == device)).unwrap() as u32
    }

    fn in_group(e: &Epoch, id: &[u8]) -> Epoch {
        let mut e = e.clone();
        e.context[5..5 + id.len()].copy_from_slice(id);
        e.group_id = id.to_vec();
        e
    }

    fn at_epoch(e: &Epoch, n: u64) -> Epoch {
        let mut e = e.clone();
        let mut r = Tls::new(&e.context);
        r.u16();
        r.u16();
        r.vec();
        let at = r.at;
        e.context[at..at + 8].copy_from_slice(&n.to_be_bytes());
        e.epoch = n;
        e
    }

    // Your desktop's leaf, re-certified under your own person key with a signing key the test holds.
    struct Rig {
        group: OldGroup,
        epoch: Epoch,
        leaf: u32,
        key: SigningKey,
        device: String,
    }

    fn rig(x: &Fx) -> Rig {
        let g = x.group(0);
        let mut epoch = Epoch::read(&g.state).unwrap();
        let device = x.device("desktop");
        let leaf = leaf_of(x, &epoch, &device);
        let key = SigningKey::from_bytes(&[5; 32]);
        let public = key.verifying_key().to_bytes();
        let identity = device_certificate::sign(&x.me.private_key, &x.scope, &public, &device, "Desktop", 1).unwrap();
        epoch.leaves[leaf as usize] = Some(Leaf { signature_key: public.to_vec(), identity });
        Rig { group: with(&g, &epoch, None), epoch, leaf, key, device }
    }

    struct Forged<'a> {
        wire: u16,
        content_type: u8,
        group_id: Vec<u8>,
        epoch: u64,
        leaf: u32,
        generation: u32,
        text: &'a [u8],
        padding: Vec<u8>,
        sender_extra: Vec<u8>,
        key: &'a SigningKey,
    }

    impl Rig {
        fn forged<'a>(&'a self, text: &'a [u8]) -> Forged<'a> {
            let generation = self.epoch.application[self.leaf as usize].as_ref().unwrap().generation as u32;
            Forged { wire: PRIVATE_MESSAGE, content_type: APPLICATION, group_id: self.epoch.group_id.clone(), epoch: self.epoch.epoch, leaf: self.leaf, generation, text, padding: Vec::new(), sender_extra: Vec::new(), key: &self.key }
        }

        fn entry(&self, seq: u64, epoch: u64, data: Vec<u8>) -> Entry {
            Entry { seq, kind: "application".into(), epoch, sender_server_user_id: "u1".into(), sender_device_id: self.device.clone(), data, created_at: "t".into() }
        }
    }

    fn forge(e: &Epoch, m: &Forged) -> Vec<u8> {
        let ratchet = e.application[m.leaf as usize].as_ref().unwrap();
        let mut secret = ratchet.secret.clone();
        for g in ratchet.generation..u64::from(m.generation) {
            secret = tree_secret(&secret, "secret", g as u32, 32).unwrap();
        }
        let guard = [1u8, 2, 3, 4];
        let key = tree_secret(&secret, "key", m.generation, 16).unwrap();
        let mut nonce = tree_secret(&secret, "nonce", m.generation, 12).unwrap();
        for (n, g) in nonce.iter_mut().zip(guard) {
            *n ^= g;
        }
        let mut tbs = Vec::new();
        tbs.extend_from_slice(&MLS10.to_be_bytes());
        tbs.extend_from_slice(&PRIVATE_MESSAGE.to_be_bytes());
        put_vec(&mut tbs, &m.group_id);
        tbs.extend_from_slice(&m.epoch.to_be_bytes());
        tbs.push(MEMBER);
        tbs.extend_from_slice(&m.leaf.to_be_bytes());
        put_vec(&mut tbs, &[]);
        tbs.push(APPLICATION);
        put_vec(&mut tbs, m.text);
        tbs.extend_from_slice(&e.context);
        let mut signed = Vec::new();
        put_vec(&mut signed, b"MLS 1.0 FramedContentTBS");
        put_vec(&mut signed, &tbs);
        let mut plain = Vec::new();
        put_vec(&mut plain, m.text);
        put_vec(&mut plain, &m.key.sign(&signed).to_bytes());
        plain.extend_from_slice(&m.padding);
        let mut aad = Vec::new();
        put_vec(&mut aad, &m.group_id);
        aad.extend_from_slice(&m.epoch.to_be_bytes());
        aad.push(APPLICATION);
        let mut content_aad = aad.clone();
        put_vec(&mut content_aad, &[]);
        let ct = Aes128Gcm::new_from_slice(&key).unwrap().encrypt(nonce.as_slice().into(), Payload { msg: &plain, aad: &content_aad }).unwrap();
        let sd_key = expand_with_label(&e.sender_data_secret, "key", &ct[..32], 16).unwrap();
        let sd_nonce = expand_with_label(&e.sender_data_secret, "nonce", &ct[..32], 12).unwrap();
        let mut sender = m.leaf.to_be_bytes().to_vec();
        sender.extend_from_slice(&m.generation.to_be_bytes());
        sender.extend_from_slice(&guard);
        sender.extend_from_slice(&m.sender_extra);
        let esd = Aes128Gcm::new_from_slice(&sd_key).unwrap().encrypt(sd_nonce.as_slice().into(), Payload { msg: &sender, aad: &aad }).unwrap();
        let mut out = MLS10.to_be_bytes().to_vec();
        out.extend_from_slice(&m.wire.to_be_bytes());
        put_vec(&mut out, &m.group_id);
        out.extend_from_slice(&m.epoch.to_be_bytes());
        out.push(m.content_type);
        put_vec(&mut out, &[]);
        put_vec(&mut out, &esd);
        put_vec(&mut out, &ct);
        out
    }

    fn opens(x: &Fx, r: &Rig, data: Vec<u8>) -> bool {
        x.seqs(&r.group, &[r.entry(100, r.epoch.epoch, data)]) == [100]
    }

    #[test]
    fn expand_with_label_matches_rfc_9420_kdf_label_layout() {
        let secret = [1u8; 32];
        let got = expand_with_label(&secret, "key", b"ctx", 16).unwrap();
        let mut info = vec![0, 16, 11];
        info.extend_from_slice(b"MLS 1.0 key");
        info.extend_from_slice(&[3]);
        info.extend_from_slice(b"ctx");
        let mut want = [0u8; 16];
        Hkdf::<Sha256>::from_prk(&secret).unwrap().expand(&info, &mut want).unwrap();
        assert_eq!(got.as_slice(), want);
    }

    #[test]
    fn a_state_in_another_format_or_suite_is_not_read() {
        assert!(Epoch::read_ts_mls(&[2, 0, 1, 0, 1]).is_none());
        assert!(Epoch::read_ts_mls(&[1, 0, 1, 0, 2]).is_none());
        assert!(Epoch::read_ts_mls(&[]).is_none());
        assert!(Epoch::read(&[STATE_FORMAT, 0, 1, 0, 1]).is_none());
    }

    #[test]
    fn the_trimmed_state_round_trips_and_is_smaller_than_the_old_apps() {
        let x = fx();
        for i in [0, 1] {
            let raw = open_record(&x.key(), &x.row(i)).unwrap();
            let g = x.group(i);
            let e = Epoch::read(&g.state).unwrap();
            assert_eq!(e.trimmed().as_slice(), g.state.as_slice());
            assert!(e.application.len() >= e.leaves.len());
            assert!(g.state.len() < raw.state.len());
            let mut longer = g.state.to_vec();
            longer.push(0);
            assert!(Epoch::read(&longer).is_none());
        }
        let mut stash = encode_stash(1, &[x.group(0)]).to_vec();
        assert!(decode_stash(&stash).is_some());
        stash.push(0);
        assert!(decode_stash(&stash).is_none());
    }

    #[test]
    fn the_certificates_name_every_device_in_the_tree() {
        let x = fx();
        let mut devices: Vec<(String, bool)> = x.group(0).certificates(&x.scope).into_iter().map(|c| (c.device_id, c.person_public_key == x.me.public_key)).collect();
        devices.sort();
        let mut want = vec![(x.device("phone"), true), (x.device("desktop"), true), (x.device("friend"), false)];
        want.sort();
        assert_eq!(devices, want);
        assert!(x.group(0).certificates("srv:elsewhere").is_empty());
        let rigged = rig(&x);
        assert_eq!(rigged.group.own_devices_signing_with(&x.scope, &x.me.public_key, &[[9; 32], [5; 32]]), [x.device("desktop")]);
        assert!(rigged.group.own_devices_signing_with(&x.scope, &x.friend, &[[5; 32]]).is_empty());
    }

    #[test]
    fn a_message_forged_by_the_rigged_desktop_opens_as_yours() {
        let x = fx();
        let r = rig(&x);
        let got = read_pending(&r.group, &x.who(), &[r.entry(100, r.epoch.epoch, forge(&r.epoch, &r.forged(b"hi")))]);
        assert_eq!(got.opened.len(), 1);
        assert_eq!((got.opened[0].sender_id.as_str(), got.opened[0].plaintext.as_slice()), ("u1", b"hi".as_slice()));
    }

    // Any member holds every leaf's ratchet, so only the signature stops one member writing as another.
    #[test]
    fn a_message_resealed_by_a_member_with_a_wrong_signature_is_refused() {
        let x = fx();
        let r = rig(&x);
        let friend_leaf = leaf_of(&x, &r.epoch, &x.device("friend"));
        let generation = r.epoch.application[friend_leaf as usize].as_ref().unwrap().generation as u32;
        let data = forge(&r.epoch, &Forged { leaf: friend_leaf, generation, ..r.forged(b"forged") });
        let entry = Entry { sender_server_user_id: "u2".into(), sender_device_id: x.device("friend"), ..r.entry(100, r.epoch.epoch, data) };
        assert!(x.seqs(&r.group, &[entry]).is_empty());
        assert!(opens(&x, &r, forge(&r.epoch, &r.forged(b"forged"))));
    }

    #[test]
    fn the_header_has_to_say_private_message_application_in_this_group() {
        let x = fx();
        let r = rig(&x);
        assert!(!opens(&x, &r, forge(&r.epoch, &Forged { wire: 1, ..r.forged(b"hi") })));
        assert!(!opens(&x, &r, forge(&r.epoch, &Forged { content_type: 2, ..r.forged(b"hi") })));
        assert!(!opens(&x, &r, forge(&r.epoch, &Forged { group_id: vec![7; 16], ..r.forged(b"hi") })));
    }

    #[test]
    fn padding_has_to_be_zeros_and_nothing_may_follow() {
        let x = fx();
        let r = rig(&x);
        assert!(opens(&x, &r, forge(&r.epoch, &Forged { padding: vec![0; 3], ..r.forged(b"hi") })));
        assert!(!opens(&x, &r, forge(&r.epoch, &Forged { padding: vec![0, 1], ..r.forged(b"hi") })));
        assert!(!opens(&x, &r, forge(&r.epoch, &Forged { sender_extra: vec![0], ..r.forged(b"hi") })));
        let mut longer = forge(&r.epoch, &r.forged(b"hi"));
        longer.push(0);
        assert!(!opens(&x, &r, longer));
    }

    #[test]
    fn a_leaf_whose_certificate_names_another_signing_key_closes_the_group() {
        let x = fx();
        let r = rig(&x);
        let original = Epoch::read(&x.group(0).state).unwrap();
        let mut epoch = r.epoch.clone();
        epoch.leaves[r.leaf as usize].as_mut().unwrap().identity = original.leaves[r.leaf as usize].as_ref().unwrap().identity.clone();
        let g = with(&r.group, &epoch, None);
        assert!(x.seqs(&g, &[r.entry(100, epoch.epoch, forge(&epoch, &r.forged(b"hi")))]).is_empty());
        assert!(x.seqs(&with(&x.group(0), &epoch, None), &x.log("dm_a")).is_empty());
    }

    #[test]
    fn the_ratchet_steps_at_most_two_hundred_generations_ahead() {
        let x = fx();
        let r = rig(&x);
        let now = r.forged(b"").generation;
        assert!(opens(&x, &r, forge(&r.epoch, &Forged { generation: now + 200, ..r.forged(b"hi") })));
        assert!(!opens(&x, &r, forge(&r.epoch, &Forged { generation: now + 201, ..r.forged(b"hi") })));
    }

    #[test]
    fn a_pending_state_has_to_be_the_next_epoch_of_the_same_group() {
        let x = fx();
        let r = rig(&x);
        let commit = b"the phone's commit".to_vec();
        let read = |n: u64, group: &[u8]| {
            let next = in_group(&at_epoch(&r.epoch, n), group);
            let g = with(&r.group, &r.epoch, Some((commit.clone(), next.trimmed())));
            let log = [Entry { kind: "commit".into(), data: commit.clone(), ..r.entry(50, r.epoch.epoch, Vec::new()) }, r.entry(51, n, forge(&next, &Forged { epoch: n, group_id: group.to_vec(), ..r.forged(b"hi") }))];
            x.seqs(&g, &log)
        };
        let id = r.epoch.group_id.clone();
        assert_eq!(read(r.epoch.epoch + 1, &id), [51]);
        assert!(read(r.epoch.epoch + 2, &id).is_empty());
        assert!(read(r.epoch.epoch + 1, &[7; 16]).is_empty());
    }

    #[test]
    fn only_the_phones_own_commit_at_its_own_epoch_opens_the_next_one() {
        let x = fx();
        let g = x.group(1);
        let log = x.log("dm_b");
        assert_eq!(x.seqs(&g, &log), [3]);
        let mut other = log.clone();
        other[1].data[10] ^= 1;
        assert!(x.seqs(&g, &other).is_empty());
        let mut later = log.clone();
        later[1].epoch += 1;
        assert!(x.seqs(&g, &later).is_empty());
        let mut first = log.clone();
        first.insert(1, Entry { seq: 2, data: b"someone else's commit".to_vec(), ..log[1].clone() });
        first[2].seq = 3;
        first[3].seq = 4;
        assert!(x.seqs(&g, &first).is_empty());
    }

    #[test]
    fn nothing_at_or_before_the_cursor_or_the_last_seq_seen_is_read() {
        let x = fx();
        let log = x.log("dm_a");
        let at = |s: u64| log.iter().find(|e| e.seq == s).unwrap().clone();
        assert_eq!(x.seqs(&x.group(0), &[at(5), at(3)]), [5]);
        let mut g = x.group(0);
        g.cursor = 3;
        assert_eq!(x.seqs(&g, &[at(3), at(5)]), [5]);
    }

    #[test]
    fn a_person_key_nobody_is_pinned_to_is_held_back_and_a_wrong_pin_is_refused() {
        let mut x = fx();
        x.pins.0.remove(&x.friend);
        let got = read_pending(&x.group(0), &x.who(), &x.log("dm_a"));
        assert_eq!((got.opened.iter().map(|o| o.seq).collect::<Vec<_>>(), got.unattributed), (vec![4], 3));
        x.pins.0.insert(x.friend, "u3".into());
        let got = read_pending(&x.group(0), &x.who(), &x.log("dm_a"));
        assert_eq!((got.opened.len(), got.unattributed), (1, 0));
    }

    #[test]
    fn extreme_generation_in_state_does_not_panic() {
        let mut r = Ratchet { secret: Zeroizing::new(vec![1u8; 32]), generation: u64::from(u32::MAX), unused: Vec::new() };
        assert!(r.secret_for(u32::MAX).is_some());
        r.used(u32::MAX);
        assert!(r.secret_for(u32::MAX).is_none());
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn mutated_inputs_never_panic() {
        let x = fx();
        let who = x.who();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for (i, conversation) in [(0usize, "dm_a"), (1, "dm_b")] {
            let g = x.group(i);
            let log = x.log(conversation);
            let clean = read_pending(&g, &who, &log).opened.len();
            assert!(clean > 0);
            let raw = open_record(&x.key(), &x.row(i)).unwrap().state.to_vec();
            for at in 0..raw.len() {
                for v in [0x00u8, 0x01, 0x3f, 0x40, 0x7f, 0x80, 0xbf, 0xc0, 0xff] {
                    let mut m = raw.clone();
                    m[at] = v;
                    let _ = Epoch::read_ts_mls(&m);
                }
                let _ = Epoch::read_ts_mls(&raw[..at]);
            }
            let trimmed = g.state.to_vec();
            for at in 0..trimmed.len() {
                let _ = Epoch::read(&trimmed[..at]);
            }
            for _ in 0..1500 {
                let mut m = trimmed.clone();
                for _ in 0..(1 + rng.next() % 4) {
                    let at = (rng.next() as usize) % m.len();
                    m[at] = rng.next() as u8;
                }
                let g = OldGroup { state: Zeroizing::new(m), pending: g.pending.clone(), conversation_id: g.conversation_id.clone(), group_id: g.group_id.clone(), cursor: g.cursor };
                let _ = read_pending(&g, &who, &log);
            }
            for (ei, e) in log.iter().enumerate() {
                for at in 0..e.data.len() {
                    for v in [0x01u8, 0x80, 0xff] {
                        let mut l = log.clone();
                        l[ei].data[at] ^= v;
                        assert!(read_pending(&g, &who, &l).opened.len() <= clean, "entry {ei} byte {at}");
                    }
                    let mut l = log.clone();
                    l[ei].data.truncate(at);
                    let _ = read_pending(&g, &who, &l);
                }
            }
        }
        let stash = encode_stash(1, &[x.group(0), x.group(1)]);
        for at in 0..stash.len() {
            let _ = decode_stash(&stash[..at]);
            let mut m = stash.to_vec();
            m[at] ^= 0xff;
            let _ = decode_stash(&m);
        }
    }
}
