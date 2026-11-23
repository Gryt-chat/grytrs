//! DMs sealed before MLS: `@gryt/crypto`'s `message-keys.ts` and
//! `conversation-encryption.ts`. One random content key per message under AES-256-GCM,
//! wrapped for each recipient with the DM shared secret. Old conversations still open with it.

use std::collections::BTreeMap;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identity::b64url;
use crate::peer_pins::Decision;
use crate::seed::{dm_shared_secret, DmKeyPair};
use crate::server_pins::base64url_decode;

pub const SEALED_MESSAGE_TYPE: &str = "gryt-sealed-message";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrappedKey {
    pub iv: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SealedFileKey {
    pub iv: String,
    pub meta: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SealedMessage {
    #[serde(rename = "type")]
    pub kind: String,
    pub version: u32,
    pub sender: String,
    pub iv: String,
    pub body: String,
    pub keys: BTreeMap<String, WrappedKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<BTreeMap<String, SealedFileKey>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub text: String,
    /// `SealedAttachmentKey`s, as the sender wrote them, until attachments are ported.
    pub attachments: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct Recipient {
    pub member_id: String,
    pub public_key: [u8; 32],
}

fn context(conversation: &str, sender: &str, rest: &str) -> Vec<u8> {
    format!("{SEALED_MESSAGE_TYPE}/v1/{conversation}/{sender}{rest}").into_bytes()
}

fn random<const N: usize>() -> [u8; N] {
    use rand_core::RngCore as _;
    let mut out = [0u8; N];
    rand_core::OsRng.fill_bytes(&mut out);
    out
}

fn gcm_key(key: &[u8]) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("a 32-byte key"))
}

fn encrypt(key: &[u8], iv: &[u8; 12], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut buf = plain.to_vec();
    gcm_key(key).seal_in_place_append_tag(Nonce::assume_unique_for_key(*iv), Aad::from(aad), &mut buf).expect("AES-GCM seals");
    buf
}

const NO_OPEN: &str = "That sealed message doesn't open with this key.";

fn decrypt(key: &[u8], iv: &str, aad: &[u8], sealed: &str) -> Result<Vec<u8>, String> {
    let iv: [u8; 12] = base64url_decode(iv).and_then(|v| v.try_into().ok()).ok_or(NO_OPEN)?;
    let mut buf = base64url_decode(sealed).ok_or(NO_OPEN)?;
    let key = UnboundKey::new(&AES_256_GCM, key).map_err(|_| NO_OPEN)?;
    let plain = LessSafeKey::new(key).open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(aad), &mut buf).map_err(|_| NO_OPEN)?;
    Ok(plain.to_vec())
}

pub fn seal(
    plaintext: &str,
    conversation: &str,
    sender_keys: &DmKeyPair,
    recipients: &[Recipient],
    attachments: &BTreeMap<String, Value>,
) -> Result<SealedMessage, String> {
    if recipients.is_empty() {
        return Err("A message with no recipients cannot be read by anybody.".into());
    }
    let mut seen = std::collections::HashSet::new();
    for r in recipients {
        if !seen.insert(&r.member_id) {
            return Err(format!("Member {} is in the recipient list twice.", r.member_id));
        }
    }
    let sender = b64url(&sender_keys.public_key);
    if !recipients.iter().any(|r| r.public_key == sender_keys.public_key) {
        return Err("The sender is not among the recipients, so they could not read this back.".into());
    }
    let content_key: [u8; 32] = random();
    let iv: [u8; 12] = random();
    let body = encrypt(&content_key, &iv, &context(conversation, &sender, ""), plaintext.as_bytes());
    let keys = recipients
        .iter()
        .map(|r| {
            let secret = dm_shared_secret(&sender_keys.private_key, &r.public_key, conversation);
            let wrap_iv: [u8; 12] = random();
            let wrapped = encrypt(&secret, &wrap_iv, &context(conversation, &sender, &format!("/{}", r.member_id)), &content_key);
            (r.member_id.clone(), WrappedKey { iv: b64url(&wrap_iv), key: b64url(&wrapped) })
        })
        .collect();
    let files: BTreeMap<String, SealedFileKey> = attachments
        .iter()
        .map(|(id, meta)| {
            let file_iv: [u8; 12] = random();
            let sealed = encrypt(&content_key, &file_iv, &context(conversation, &sender, &format!("/file/{id}")), meta.to_string().as_bytes());
            (id.clone(), SealedFileKey { iv: b64url(&file_iv), meta: b64url(&sealed) })
        })
        .collect();
    Ok(SealedMessage {
        kind: SEALED_MESSAGE_TYPE.into(),
        version: 1,
        sender,
        iv: b64url(&iv),
        body: b64url(&body),
        keys,
        files: (!files.is_empty()).then_some(files),
    })
}

/// `openForConversation`: `None` when the message wasn't sealed for this member.
pub fn open(sealed: &str, conversation: &str, member: &str, keys: &DmKeyPair) -> Result<Option<Opened>, String> {
    let value: Value = serde_json::from_str(sealed).map_err(|_| "That message is not a sealed envelope.".to_string())?;
    if value.get("type").and_then(Value::as_str) != Some(SEALED_MESSAGE_TYPE) || value.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("That is not a sealed message this version can read.".into());
    }
    let envelope: SealedMessage = serde_json::from_value(value).map_err(|_| NO_OPEN.to_string())?;
    let Some(mine) = envelope.keys.get(member) else { return Ok(None) };
    let sender: [u8; 32] = base64url_decode(&envelope.sender).and_then(|v| v.try_into().ok()).ok_or(NO_OPEN)?;
    let secret = dm_shared_secret(&keys.private_key, &sender, conversation);
    let content_key = decrypt(&secret, &mine.iv, &context(conversation, &envelope.sender, &format!("/{member}")), &mine.key)?;
    let plain = decrypt(&content_key, &envelope.iv, &context(conversation, &envelope.sender, ""), &envelope.body)?;
    let mut attachments = BTreeMap::new();
    for (id, entry) in envelope.files.iter().flatten() {
        let meta = decrypt(&content_key, &entry.iv, &context(conversation, &envelope.sender, &format!("/file/{id}")), &entry.meta)?;
        attachments.insert(id.clone(), serde_json::from_slice(&meta).map_err(|_| NO_OPEN)?);
    }
    Ok(Some(Opened { text: String::from_utf8_lossy(&plain).into_owned(), attachments }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    NoKey,
    Changed,
    Unusable,
}

impl Blocked {
    pub fn as_str(self) -> &'static str {
        match self {
            Blocked::NoKey => "no-key",
            Blocked::Changed => "changed",
            Blocked::Unusable => "unusable",
        }
    }
}

#[derive(Debug, Clone)]
pub enum SealDecision {
    Seal(Vec<Recipient>),
    Plaintext(Vec<(String, Blocked)>),
}

/// `decideSealing`: sealed for everyone with a pinned key, or plain if anyone can't be.
pub fn decide_sealing(members: &[(String, Option<&Decision>)], me: Option<&Recipient>) -> SealDecision {
    let Some(me) = me else { return SealDecision::Plaintext(Vec::new()) };
    let mut recipients = vec![me.clone()];
    let mut blocked = Vec::new();
    for (member, decision) in members {
        match decision {
            None | Some(Decision::None) => blocked.push((member.clone(), Blocked::NoKey)),
            Some(Decision::Unusable(_)) => blocked.push((member.clone(), Blocked::Unusable)),
            Some(Decision::Changed { .. }) => blocked.push((member.clone(), Blocked::Changed)),
            Some(Decision::First(v) | Decision::Known { verified: v, .. }) => {
                recipients.push(Recipient { member_id: member.clone(), public_key: v.dm_public_key })
            }
        }
    }
    if blocked.is_empty() {
        SealDecision::Seal(recipients)
    } else {
        SealDecision::Plaintext(blocked)
    }
}
