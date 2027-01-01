// The React Native app's ts-mls group state, read only far enough to open application messages in its own epoch.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes128Gcm, Aes256Gcm};
use ed25519_dalek::{Signature, VerifyingKey};
use hkdf::Hkdf;
use serde_json::{json, Value};
use sha2::Sha256;
pub use zeroize::Zeroizing;

use crate::device_certificate;
use crate::old_archive::unhex;

const STATE_FORMAT: u8 = 1;
const SUITE_1: u16 = 1;
const MLS10: u16 = 1;
const PRIVATE_MESSAGE: u16 = 2;
const APPLICATION: u8 = 1;
const MEMBER: u8 = 1;
const LEAF: u8 = 1;
const PARENT: u8 = 2;
const MAX_STEPS: u32 = 200;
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

    fn done(&self) -> bool {
        self.at == self.b.len()
    }
}

fn put_vec(out: &mut Vec<u8>, data: &[u8]) {
    match data.len() {
        n if n < 1 << 6 => out.push(n as u8),
        n if n < 1 << 14 => out.extend_from_slice(&(0x4000 | n as u16).to_be_bytes()),
        n => out.extend_from_slice(&(0x8000_0000 | n as u32).to_be_bytes()),
    }
    out.extend_from_slice(data);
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

struct Ratchet {
    secret: Secret,
    generation: u32,
    unused: Vec<(u32, Secret)>,
}

impl Ratchet {
    fn read(r: &mut Tls) -> Option<Self> {
        let secret = Zeroizing::new(r.vec()?.to_vec());
        let generation = r.u32()?;
        let mut list = Tls::new(r.vec()?);
        let mut unused = Vec::new();
        while !list.done() {
            unused.push((list.u32()?, Zeroizing::new(list.vec()?.to_vec())));
        }
        Some(Ratchet { secret, generation, unused })
    }

    fn secret_for(&self, generation: u32) -> Option<Secret> {
        if generation < self.generation {
            return self.unused.iter().find(|(g, _)| *g == generation).map(|(_, s)| s.clone());
        }
        if generation - self.generation > MAX_STEPS {
            return None;
        }
        let mut secret = self.secret.clone();
        for g in self.generation..generation {
            secret = tree_secret(&secret, "secret", g, 32)?;
        }
        Some(secret)
    }

    fn used(&mut self, generation: u32) {
        if generation < self.generation {
            self.unused.retain(|(g, _)| *g != generation);
            return;
        }
        let mut secret = self.secret.clone();
        for g in self.generation..=generation {
            let Some(next) = tree_secret(&secret, "secret", g, 32) else { return };
            if g < generation {
                self.unused.push((g, secret));
            }
            secret = next;
        }
        self.unused.sort_by_key(|(g, _)| *g);
        let extra = self.unused.len().saturating_sub(KEEP_GENERATIONS);
        self.unused.drain(..extra);
        self.secret = secret;
        self.generation = generation + 1;
    }
}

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

struct Epoch {
    context: Vec<u8>,
    group_id: Vec<u8>,
    epoch: u64,
    sender_data_secret: Secret,
    application: Vec<Option<Ratchet>>,
    leaves: Vec<Option<Leaf>>,
}

impl Epoch {
    fn read(state: &[u8]) -> Option<Self> {
        let (&format, body) = state.split_first()?;
        if format != STATE_FORMAT {
            return None;
        }
        let mut r = Tls::new(body);
        let start = r.at;
        if r.u16()? != MLS10 || r.u16()? != SUITE_1 {
            return None;
        }
        let group_id = r.vec()?.to_vec();
        let epoch = r.u64()?;
        for _ in 0..3 {
            r.vec()?;
        }
        let context = body[start..r.at].to_vec();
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
        while !nodes.done() {
            Ratchet::read(&mut nodes)?;
            application.push(Some(Ratchet::read(&mut nodes)?));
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
}

pub struct OldGroup {
    pub conversation_id: String,
    pub group_id: String,
    pub cursor: u64,
    state: Secret,
    pending: Option<(Vec<u8>, Secret)>,
}

fn record_bytes(v: &Value) -> Option<Vec<u8>> {
    crate::server_pins::base64url_decode(v["$bytes"].as_str()?)
}

// Its `mls` table's group row (scope, id, and hex of the iv and ciphertext), sealed as SqliteMlsStateStore wrote it.
pub fn open_mls_group(key: &[u8; 32], [scope, id, iv, ct]: &[String; 4]) -> Option<OldGroup> {
    let nonce: [u8; 12] = unhex(iv)?.try_into().ok()?;
    let aad = format!("gryt-archive-v1:mls:{}", json!([scope, "group", id]));
    let plain = Zeroizing::new(Aes256Gcm::new(key.into()).decrypt(&nonce.into(), Payload { msg: &unhex(ct)?, aad: aad.as_bytes() }).ok()?);
    let record: Value = serde_json::from_slice(&plain).ok()?;
    let conversation_id = record["conversationId"].as_str().filter(|c| c == id)?.to_string();
    let pending = match &record["pending"] {
        Value::Null => None,
        p => Some((record_bytes(&p["commit"])?, Zeroizing::new(record_bytes(&p["state"])?))),
    };
    Some(OldGroup {
        conversation_id,
        group_id: record["groupId"].as_str()?.to_ascii_lowercase(),
        cursor: record["cursor"].as_u64()?,
        state: Zeroizing::new(record_bytes(&record["state"])?),
        pending,
    })
}

impl OldGroup {
    fn to_json(&self) -> Value {
        let b64 = crate::identity::b64url;
        let mut v = json!({ "conversationId": self.conversation_id, "groupId": self.group_id, "cursor": self.cursor, "state": b64(&self.state) });
        if let Some((commit, state)) = &self.pending {
            v["pending"] = json!({ "commit": b64(commit), "state": b64(state) });
        }
        v
    }

    fn from_json(v: &Value) -> Option<Self> {
        let bytes = |k: &Value| crate::server_pins::base64url_decode(k.as_str()?);
        let pending = match &v["pending"] {
            Value::Null => None,
            p => Some((bytes(&p["commit"])?, Zeroizing::new(bytes(&p["state"])?))),
        };
        Some(OldGroup {
            conversation_id: v["conversationId"].as_str()?.into(),
            group_id: v["groupId"].as_str()?.into(),
            cursor: v["cursor"].as_u64()?,
            state: Zeroizing::new(bytes(&v["state"])?),
            pending,
        })
    }
}

pub fn encode_stash(at_ms: i64, groups: &[OldGroup]) -> Zeroizing<Vec<u8>> {
    let v = json!({ "at": at_ms, "groups": groups.iter().map(OldGroup::to_json).collect::<Vec<_>>() });
    Zeroizing::new(serde_json::to_vec(&v).expect("stash serialises"))
}

pub fn decode_stash(bytes: &[u8]) -> Option<(i64, Vec<OldGroup>)> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    Some((v["at"].as_i64()?, v["groups"].as_array()?.iter().filter_map(OldGroup::from_json).collect()))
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

pub struct Who<'a> {
    pub scope: &'a str,
    pub me: &'a str,
    pub my_person_key: [u8; 32],
    pub peer: &'a str,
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

fn open(e: &mut Epoch, m: &Message, who: &Who, persons: &Persons, entry: &Entry) -> Option<Opened> {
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
    let sender_id = if person == who.my_person_key { who.me } else { who.peer };
    if sender_id != entry.sender_server_user_id {
        return None;
    }
    let ratchet = e.application.get(2 * leaf_index as usize)?.as_ref()?;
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
    e.application[2 * leaf_index as usize].as_mut()?.used(generation);
    Some(Opened { seq: entry.seq, epoch: e.epoch, sender_id: sender_id.into(), sender_device_id: cert.device_id, plaintext: application_data.to_vec(), created_at: entry.created_at.clone() })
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

// Application messages after the cursor in the group's own epoch, or in the one its unanswered commit made; anything else is skipped.
pub fn read_pending(group: &OldGroup, who: &Who, entries: &[Entry]) -> Vec<Opened> {
    let Some(mut current) = Epoch::read(&group.state) else { return Vec::new() };
    let Some(current_persons) = persons(&current, who) else { return Vec::new() };
    let mut next: Option<(Epoch, Persons)> = None;
    let mut out = Vec::new();
    let mut last = group.cursor;
    for entry in entries {
        if entry.seq <= last {
            continue;
        }
        last = entry.seq;
        if entry.kind == "commit" {
            if next.is_none()
                && entry.epoch == current.epoch
                && let Some((commit, state)) = &group.pending
                && *commit == entry.data
            {
                let after = Epoch::read(state).filter(|e| e.group_id == current.group_id && e.epoch == current.epoch + 1);
                next = after.and_then(|e| Some((persons(&e, who)?, e))).map(|(p, e)| (e, p));
            }
            continue;
        }
        if entry.kind != "application" || entry.data.len() > MAX_MESSAGE_BYTES {
            continue;
        }
        let Some(m) = read_message(&entry.data) else { continue };
        let opened = if m.epoch == current.epoch {
            open(&mut current, &m, who, &current_persons, entry)
        } else if let Some((e, p)) = next.as_mut().filter(|(e, _)| e.epoch == m.epoch) {
            open(e, &m, who, p, entry)
        } else {
            None
        };
        out.extend(opened);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(Epoch::read(&[2, 0, 1, 0, 1]).is_none());
        assert!(Epoch::read(&[1, 0, 1, 0, 2]).is_none());
        assert!(Epoch::read(&[]).is_none());
    }
}
