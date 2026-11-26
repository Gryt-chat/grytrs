//! `services/mlsWire.ts`: the few MLS fields the delivery service reads. Decoding only:
//! nothing here holds a key or opens a ciphertext. OpenMLS does the strict decode and the
//! KeyPackage signatures; it keeps a commit's body private, so a short TLS walk reads that.

use openmls::prelude::tls_codec::Deserialize as _;
use openmls::prelude::*;
use openmls::treesync::errors::LifetimeError;
use openmls_rust_crypto::RustCrypto;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const MLS_CIPHERSUITE: &str = "MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519";
/// In seconds. @gryt/crypto writes exactly this, starting an hour back.
pub const KEY_PACKAGE_LIFETIME: u64 = 30 * 24 * 60 * 60;
/// ts-mls's default lifetime, which @gryt/crypto 0.6.0 and older write: kept 30 days from upload.
const LEGACY_NOT_AFTER: u64 = 9_223_372_036_854_775_807;

#[derive(Debug, PartialEq)]
pub struct Refusal {
    pub error: &'static str,
    pub message: String,
    /// With a lifetime refusal, so a device with a fast clock can retry.
    pub server_time: Option<u64>,
}

impl Refusal {
    fn new(error: &'static str, message: impl Into<String>) -> Self {
        Self { error, message: message.into(), server_time: None }
    }

    /// The ack TS sends: `serverTime` first when there is one.
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "ok": false });
        if let Some(t) = self.server_time {
            v["serverTime"] = t.into();
        }
        v["error"] = self.error.into();
        v["message"] = self.message.clone().into();
        v
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The whole input or nothing: trailing bytes would be stored and fanned out unread.
fn decode_whole(bytes: &[u8]) -> Option<MlsMessageBodyIn> {
    MlsMessageIn::tls_deserialize_exact(bytes).ok().map(MlsMessageIn::extract)
}

/// RFC 9420's opaque<V> reader, over bytes OpenMLS has already decoded whole.
struct Tls<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Tls<'a> {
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

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }

    fn varint(&mut self) -> Option<usize> {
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
        Some(n)
    }

    fn vec(&mut self) -> Option<&'a [u8]> {
        let n = self.varint()?;
        self.take(n)
    }

    /// A LeafNode: its signature key, credential and lifetime (when it has one).
    fn leaf_node(&mut self) -> Option<Leaf<'a>> {
        self.vec()?;
        let signature_key = self.vec()?;
        let credential_type = self.u16()?;
        let identity = self.vec()?;
        for _ in 0..5 {
            self.vec()?;
        }
        let lifetime = match self.u8()? {
            1 => Some((self.u64()?, self.u64()?)),
            3 => {
                self.vec()?;
                None
            }
            _ => None,
        };
        self.vec()?;
        self.vec()?;
        Some(Leaf { signature_key, basic: (credential_type == 1).then_some(identity), lifetime })
    }

    /// A KeyPackage, and its bytes for the reference.
    fn key_package(&mut self) -> Option<(&'a [u8], Leaf<'a>)> {
        let start = self.at;
        self.u16()?;
        self.u16()?;
        self.vec()?;
        let leaf = self.leaf_node()?;
        self.vec()?;
        self.vec()?;
        Some((&self.b[start..self.at], leaf))
    }

    /// A Proposal: its type, and the KeyPackage an Add brings.
    fn proposal(&mut self) -> Option<(u16, Option<&'a [u8]>)> {
        let kind = self.u16()?;
        let mut added = None;
        match kind {
            1 => added = Some(self.key_package()?.0),
            2 => {
                self.leaf_node()?;
            }
            3 => {
                self.take(4)?;
            }
            4 => {
                match self.u8()? {
                    1 => {
                        self.vec()?;
                    }
                    _ => {
                        self.u8()?;
                        self.vec()?;
                        self.u64()?;
                    }
                }
                self.vec()?;
            }
            5 => {
                self.vec()?;
                self.u16()?;
                self.u16()?;
                self.vec()?;
            }
            _ => {
                self.vec()?;
            }
        }
        Some((kind, added))
    }
}

struct Leaf<'a> {
    signature_key: &'a [u8],
    basic: Option<&'a [u8]>,
    lifetime: Option<(u64, u64)>,
}

/// `keyPackageRef`: RefHash("MLS 1.0 KeyPackage Reference", KeyPackage).
fn key_package_ref(kp: &[u8]) -> String {
    let opaque = |b: &[u8]| -> Vec<u8> {
        let n = b.len();
        let mut len = if n < 64 { vec![n as u8] } else if n < 16384 { vec![0x40 | (n >> 8) as u8, n as u8] } else { vec![0x80 | (n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8] };
        len.extend_from_slice(b);
        len
    };
    hex(&Sha256::digest([opaque(b"MLS 1.0 KeyPackage Reference"), opaque(kp)].concat()))
}

pub struct Certificate {
    pub device_id: String,
    pub person_public_key: [u8; 32],
    pub leaf_signature_key: [u8; 32],
}

/// `readDeviceCertificate`: checked under the scope it names, since the server can't know it.
/// Whose person key it is, and which server it names, are the client's to check.
pub fn read_certificate(bytes: &[u8]) -> Option<Certificate> {
    let len = usize::from(u16::from_be_bytes([*bytes.get(1)?, *bytes.get(2)?]));
    let scope = std::str::from_utf8(bytes.get(3..3 + len).filter(|_| len > 0)?).ok()?;
    let c = gryt_core::device_certificate::read(bytes, scope).ok()?;
    Some(Certificate { device_id: c.device_id, person_public_key: c.person_public_key, leaf_signature_key: c.leaf_signature_key })
}

/// `checkKeyPackageLifetime`: against this server's clock, which claims are checked against too.
fn check_lifetime(not_before: u64, not_after: u64, now: u64) -> Result<(u64, u64), Refusal> {
    let clock = |error, message: &str| Err(Refusal { error, message: message.into(), server_time: Some(now) });
    if not_before == 0 && not_after == LEGACY_NOT_AFTER {
        return Ok((now, now + KEY_PACKAGE_LIFETIME));
    }
    if not_after < not_before || not_after - not_before > KEY_PACKAGE_LIFETIME {
        return clock("key_package_lifetime", "A KeyPackage can last 30 days at most.");
    }
    if not_after < now {
        return clock("key_package_expired", "That KeyPackage has expired.");
    }
    if not_before > now {
        return clock("key_package_not_yet_valid", "That KeyPackage isn't valid yet by this server's clock.");
    }
    Ok((not_before, not_after))
}

#[derive(Debug, PartialEq)]
pub struct KeyPackageInfo {
    pub reference: String,
    pub device_id: String,
    pub not_before: u64,
    pub not_after: u64,
}

/// `parseKeyPackage`: suite 1, a lifetime of 30 days, signed by its leaf, and a device
/// certificate for that same leaf key. In TS's order, so a bad clock hears about its clock.
pub fn parse_key_package(bytes: &[u8], now: u64) -> Result<KeyPackageInfo, Refusal> {
    let not_kp = || Refusal::new("invalid_key_package", "That isn't an MLS KeyPackage.");
    let Some(MlsMessageBodyIn::KeyPackage(kp)) = decode_whole(bytes) else { return Err(not_kp()) };
    let (span, leaf) = Tls { b: bytes, at: 4 }.key_package().ok_or_else(not_kp)?;
    if bytes.get(6..8) != Some(&[0, 1][..]) {
        return Err(Refusal::new("unsupported_ciphersuite", format!("Only {MLS_CIPHERSUITE} is accepted here.")));
    }
    let (nb, na) = leaf.lifetime.ok_or_else(not_kp)?;
    let (not_before, not_after) = check_lifetime(nb, na, now)?;
    // OpenMLS checks the lifetime last, against the system clock, so that error means both signatures held.
    match kp.validate(&RustCrypto::default(), ProtocolVersion::Mls10) {
        Ok(_) | Err(KeyPackageVerifyError::LifetimeError(LifetimeError::Expired { .. } | LifetimeError::NotValidYet { .. })) => {}
        Err(_) => return Err(Refusal::new("invalid_key_package", "That KeyPackage isn't signed by its own leaf key.")),
    }
    let Some(certificate) = leaf.basic.and_then(read_certificate) else {
        return Err(Refusal::new("invalid_device_certificate", "That KeyPackage doesn't carry a device certificate that checks out."));
    };
    if certificate.leaf_signature_key[..] != *leaf.signature_key {
        return Err(Refusal::new("invalid_device_certificate", "That KeyPackage's device certificate is for another leaf key."));
    }
    Ok(KeyPackageInfo { reference: key_package_ref(span), device_id: certificate.device_id, not_before, not_after })
}

#[derive(Debug, PartialEq)]
pub struct Handshake {
    pub kind: &'static str,
    pub group_id: String,
    pub epoch: u64,
    /// Refs of the KeyPackages a commit or proposal adds by value.
    pub added_refs: Vec<String>,
    /// Proposals a commit names by reference; their Adds were checked on arrival.
    pub referenced_proposals: usize,
    /// An external commit's joining device and person key, from the certificate in its path.
    pub joiner: Option<(String, String)>,
}

/// `parseGroupMessage`: commits and proposals as PublicMessage, so their Adds can be checked;
/// application messages as PrivateMessage, so nothing about them is readable.
pub fn parse_group_message(bytes: &[u8]) -> Result<Handshake, Refusal> {
    let Some(msg) = decode_whole(bytes) else {
        // A GroupInfo from a TS client is a whole message to ts-mls, just not this kind.
        let message = if group_info_parts(bytes).is_some() { "That isn't a group message." } else { "That isn't an MLS message." };
        return Err(Refusal::new("invalid_message", message));
    };
    match msg {
        MlsMessageBodyIn::PrivateMessage(pm) => {
            if pm.content_type() != ContentType::Application {
                return Err(Refusal::new("must_be_public", "Commits and proposals have to be sent as PublicMessage."));
            }
            return Ok(Handshake { kind: "application", group_id: hex(pm.group_id().as_slice()), epoch: pm.epoch().as_u64(), added_refs: Vec::new(), referenced_proposals: 0, joiner: None });
        }
        MlsMessageBodyIn::PublicMessage(_) => {}
        _ => return Err(Refusal::new("invalid_message", "That isn't a group message.")),
    }
    let unreadable = || Refusal::new("invalid_message", "That isn't an MLS message.");
    let mut t = Tls { b: bytes, at: 4 };
    let group_id = hex(t.vec().ok_or_else(unreadable)?);
    let epoch = t.u64().ok_or_else(unreadable)?;
    let sender = t.u8().ok_or_else(unreadable)?;
    if matches!(sender, 1 | 2) {
        t.take(4).ok_or_else(unreadable)?;
    }
    t.vec().ok_or_else(unreadable)?;
    let content_type = t.u8().ok_or_else(unreadable)?;
    let external = sender == 4;
    if sender != 1 && !(external && content_type == 3) {
        return Err(Refusal::new("unsupported_sender", "Only a member of the group, or a device joining by itself, can send a commit here."));
    }
    let base = |kind, added_refs, referenced_proposals| Handshake { kind, group_id: group_id.clone(), epoch, added_refs, referenced_proposals, joiner: None };
    match content_type {
        2 => {
            let (_, added) = t.proposal().ok_or_else(unreadable)?;
            Ok(base("proposal", added.map(key_package_ref).into_iter().collect(), 0))
        }
        3 => {
            let (mut added, mut referenced) = (Vec::new(), 0);
            let list = t.vec().ok_or_else(unreadable)?;
            let mut p = Tls { b: list, at: 0 };
            while p.at < list.len() {
                match p.u8().ok_or_else(unreadable)? {
                    1 => {
                        if let (_, Some(kp)) = p.proposal().ok_or_else(unreadable)? {
                            added.push(key_package_ref(kp));
                        }
                    }
                    _ => {
                        p.vec().ok_or_else(unreadable)?;
                        referenced += 1;
                    }
                }
            }
            if !external {
                return Ok(base("commit", added, referenced));
            }
            // A device joining by itself brings only itself: its certificate says which device that is.
            let leaf = match t.u8().ok_or_else(unreadable)? {
                1 => t.leaf_node(),
                _ => None,
            };
            let certificate = leaf.as_ref().and_then(|l| l.basic).and_then(read_certificate);
            let (Some(leaf), Some(certificate)) = (leaf, certificate) else {
                return Err(Refusal::new("invalid_external_commit", "A device joining by itself has to bring its own certified leaf and nothing else."));
            };
            if !added.is_empty() || referenced > 0 {
                return Err(Refusal::new("invalid_external_commit", "A device joining by itself has to bring its own certified leaf and nothing else."));
            }
            if certificate.leaf_signature_key[..] != *leaf.signature_key {
                return Err(Refusal::new("invalid_device_certificate", "That joining device's certificate is for another leaf key."));
            }
            let mut h = base("commit", added, referenced);
            h.joiner = Some((certificate.device_id, hex(&certificate.person_public_key)));
            Ok(h)
        }
        _ => Err(Refusal::new("must_be_private", "Application messages have to be sent as PrivateMessage.")),
    }
}

/// A GroupInfo, read by hand: ts-mls writes `external_pub` without the HPKEPublicKey length
/// RFC 9420 gives it, so OpenMLS can't read what TS clients upload (GRYT-2305). Taken as TS takes it.
struct GroupInfoParts<'a> {
    group_id: &'a [u8],
    epoch: u64,
    /// The `ratchet_tree` extension's data, when there is one.
    tree: Option<&'a [u8]>,
}

fn group_info_parts(bytes: &[u8]) -> Option<GroupInfoParts<'_>> {
    let mut t = Tls { b: bytes, at: 0 };
    if t.u16()? != 1 || t.u16()? != 4 || t.u16()? != 1 {
        return None;
    }
    t.u16()?;
    let group_id = t.vec()?;
    let epoch = t.u64()?;
    t.vec()?;
    t.vec()?;
    t.vec()?;
    let extensions = t.vec()?;
    t.vec()?;
    t.take(4)?;
    t.vec()?;
    if t.at != bytes.len() {
        return None;
    }
    let mut e = Tls { b: extensions, at: 0 };
    let mut tree = None;
    while e.at < extensions.len() {
        let kind = e.u16()?;
        let data = e.vec()?;
        if kind == 2 {
            tree = Some(data);
        }
    }
    Some(GroupInfoParts { group_id, epoch, tree })
}

/// `parseGroupInfo`: the group and epoch. The signature is the joining client's to check.
pub fn parse_group_info(bytes: &[u8]) -> Result<(String, u64), Refusal> {
    group_info_parts(bytes).map(|g| (hex(g.group_id), g.epoch)).ok_or_else(|| Refusal::new("invalid_group_info", "That isn't an MLS GroupInfo."))
}

pub struct People {
    pub epoch: u64,
    pub people: std::collections::BTreeSet<String>,
    pub devices: std::collections::BTreeSet<String>,
}

/// `groupInfoPeople`: the people (hex person keys) and devices with a leaf in a GroupInfo's
/// tree. None if the tree can't be read.
pub fn group_info_people(bytes: &[u8]) -> Option<People> {
    let g = group_info_parts(bytes)?;
    let mut out = People { epoch: g.epoch, people: Default::default(), devices: Default::default() };
    let Some(data) = g.tree else { return Some(out) };
    let mut t = Tls { b: data, at: 0 };
    let nodes = t.vec()?;
    if t.at != data.len() {
        return None;
    }
    let mut n = Tls { b: nodes, at: 0 };
    while n.at < nodes.len() {
        if n.u8()? == 0 {
            continue;
        }
        match n.u8()? {
            1 => {
                let leaf = n.leaf_node()?;
                if let Some(c) = leaf.basic.and_then(read_certificate) {
                    out.people.insert(hex(&c.person_public_key));
                    out.devices.insert(c.device_id);
                }
            }
            2 => {
                n.vec()?;
                n.vec()?;
                n.vec()?;
            }
            _ => return None,
        }
    }
    Some(out)
}

/// `parseWelcome`: who a Welcome is for, as KeyPackage refs.
pub fn parse_welcome(bytes: &[u8]) -> Result<Vec<String>, Refusal> {
    let Some(MlsMessageBodyIn::Welcome(w)) = decode_whole(bytes) else { return Err(Refusal::new("invalid_welcome", "That isn't an MLS Welcome.")) };
    if w.ciphersuite() != Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519 {
        return Err(Refusal::new("unsupported_ciphersuite", format!("Only {MLS_CIPHERSUITE} is accepted here.")));
    }
    Ok(w.secrets().iter().map(|s| hex(s.new_member().as_slice())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(h: &str) -> Vec<u8> {
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
    }

    fn refusal(r: &Refusal) -> Value {
        r.to_json()
    }

    #[test]
    fn reads_mls_as_ts_mls_does() {
        let c: Value = serde_json::from_str(include_str!("mls_corpus.json")).unwrap();
        let now = c["now"].as_u64().unwrap();
        for k in c["keyPackages"].as_array().unwrap() {
            let got = match parse_key_package(&unhex(k["bytes"].as_str().unwrap()), now) {
                Ok(i) => json!({ "ok": true, "ref": i.reference, "deviceId": i.device_id, "notBefore": i.not_before, "notAfter": i.not_after }),
                Err(r) => refusal(&r),
            };
            assert_eq!(got, k["result"], "key package {}", k["name"]);
        }
        for m in c["messages"].as_array().unwrap() {
            let got = match parse_group_message(&unhex(m["bytes"].as_str().unwrap())) {
                Ok(h) => {
                    let mut v = json!({ "ok": true, "kind": h.kind, "groupId": h.group_id, "epoch": h.epoch, "addedRefs": h.added_refs, "referencedProposals": h.referenced_proposals });
                    if let Some((d, p)) = h.joiner {
                        v["joinerDeviceId"] = d.into();
                        v["joinerPersonKey"] = p.into();
                    }
                    v
                }
                Err(r) => refusal(&r),
            };
            assert_eq!(got, m["result"], "message {}", m["name"]);
        }
        for w in c["welcomes"].as_array().unwrap() {
            let got = match parse_welcome(&unhex(w["bytes"].as_str().unwrap())) {
                Ok(r) => json!({ "ok": true, "recipients": r }),
                Err(r) => refusal(&r),
            };
            assert_eq!(got, w["result"], "welcome {}", w["name"]);
        }
        for g in c["groupInfos"].as_array().unwrap() {
            let bytes = unhex(g["bytes"].as_str().unwrap());
            let got = match parse_group_info(&bytes) {
                Ok((id, epoch)) => json!({ "ok": true, "groupId": id, "epoch": epoch }),
                Err(r) => refusal(&r),
            };
            assert_eq!(got, g["result"], "group info {}", g["name"]);
            let people = group_info_people(&bytes).map(|p| json!({ "epoch": p.epoch, "people": p.people, "devices": p.devices }));
            assert_eq!(people.unwrap_or(Value::Null), g["people"], "group info people {}", g["name"]);
        }
    }
}
