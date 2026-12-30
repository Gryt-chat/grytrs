use crate::lang::{Msg, msg, tr};
use std::collections::BTreeMap;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identity::b64url;
use crate::peer_pins::Decision;
use crate::protocol::{Attachment, Message};
use crate::sealed_attachment::SealedAttachmentKey;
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
    pub attachments: BTreeMap<String, Value>,
    pub sender: [u8; 32],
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

const NO_OPEN: Msg = msg("That sealed message doesn't open with this key.");

fn decrypt(key: &[u8], iv: &str, aad: &[u8], sealed: &str) -> Result<Vec<u8>, String> {
    let iv: [u8; 12] = base64url_decode(iv).and_then(|v| v.try_into().ok()).ok_or(tr(NO_OPEN))?;
    let mut buf = base64url_decode(sealed).ok_or(tr(NO_OPEN))?;
    let key = UnboundKey::new(&AES_256_GCM, key).map_err(|_| tr(NO_OPEN))?;
    let plain = LessSafeKey::new(key).open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(aad), &mut buf).map_err(|_| tr(NO_OPEN))?;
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
        return Err(tr("A message with no recipients cannot be read by anybody.").into());
    }
    let mut seen = std::collections::HashSet::new();
    for r in recipients {
        if !seen.insert(&r.member_id) {
            return Err(format!("Member {} is in the recipient list twice.", r.member_id));
        }
    }
    let sender = b64url(&sender_keys.public_key);
    if !recipients.iter().any(|r| r.public_key == sender_keys.public_key) {
        return Err(tr("The sender is not among the recipients, so they could not read this back.").into());
    }
    let content_key: [u8; 32] = random();
    let iv: [u8; 12] = random();
    let body = encrypt(&content_key, &iv, &context(conversation, &sender, ""), plaintext.as_bytes());
    let keys = recipients
        .iter()
        .map(|r| {
            let secret = dm_shared_secret(&sender_keys.private_key, &r.public_key, conversation)?;
            let wrap_iv: [u8; 12] = random();
            let wrapped = encrypt(&secret, &wrap_iv, &context(conversation, &sender, &format!("/{}", r.member_id)), &content_key);
            Ok((r.member_id.clone(), WrappedKey { iv: b64url(&wrap_iv), key: b64url(&wrapped) }))
        })
        .collect::<Result<_, String>>()?;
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

pub fn open(sealed: &str, conversation: &str, member: &str, keys: &DmKeyPair) -> Result<Option<Opened>, String> {
    let mut value: Value = serde_json::from_str(sealed).map_err(|_| "That message is not a sealed envelope.".to_string())?;
    if value.get("type").and_then(Value::as_str) != Some(SEALED_MESSAGE_TYPE) || value.get("version").and_then(Value::as_f64) != Some(1.0) {
        return Err(tr("That is not a sealed message this version can read.").into());
    }
    match value.get("keys") {
        None | Some(Value::Null) => return Err(tr(NO_OPEN).into()),
        Some(k) if !k.get(member).is_some_and(crate::js::truthy) => return Ok(None),
        _ => {}
    }
    value["version"] = 1.into();
    let envelope: SealedMessage = serde_json::from_value(value).map_err(|_| tr(NO_OPEN).to_string())?;
    let Some(mine) = envelope.keys.get(member) else { return Ok(None) };
    let sender: [u8; 32] = base64url_decode(&envelope.sender).and_then(|v| v.try_into().ok()).ok_or(tr(NO_OPEN))?;
    let secret = dm_shared_secret(&keys.private_key, &sender, conversation)?;
    let content_key = decrypt(&secret, &mine.iv, &context(conversation, &envelope.sender, &format!("/{member}")), &mine.key)?;
    let plain = decrypt(&content_key, &envelope.iv, &context(conversation, &envelope.sender, ""), &envelope.body)?;
    let mut attachments = BTreeMap::new();
    for (id, entry) in envelope.files.iter().flatten() {
        let meta = decrypt(&content_key, &entry.iv, &context(conversation, &envelope.sender, &format!("/file/{id}")), &entry.meta)?;
        attachments.insert(id.clone(), serde_json::from_str(&crate::js::text_decode(&meta)).map_err(|_| tr(NO_OPEN))?);
    }
    Ok(Some(Opened { text: crate::js::text_decode(&plain), attachments, sender }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    NoKey,
    Changed,
    Unusable,
    OwnKey,
    Conflict,
    Claimed,
}

impl Blocked {
    pub fn as_str(self) -> &'static str {
        match self {
            Blocked::NoKey => "no-key",
            Blocked::Changed => "changed",
            Blocked::Unusable => "unusable",
            Blocked::OwnKey => "own-key",
            Blocked::Conflict => "conflict",
            Blocked::Claimed => "claimed",
        }
    }
}

#[derive(Debug, Clone)]
pub enum SealDecision {
    Seal(Vec<Recipient>),
    Plaintext(Vec<(String, Blocked)>),
}

pub fn decide_sealing(members: &[(String, Option<&Decision>)], me: Option<&Recipient>) -> SealDecision {
    let Some(me) = me else { return SealDecision::Plaintext(vec![(String::new(), Blocked::OwnKey)]) };
    let mut recipients = vec![me.clone()];
    let mut blocked = Vec::new();
    for (member, decision) in members {
        match decision {
            None | Some(Decision::None) => blocked.push((member.clone(), Blocked::NoKey)),
            Some(Decision::Unusable(_)) => blocked.push((member.clone(), Blocked::Unusable)),
            Some(Decision::Claimed { .. }) => blocked.push((member.clone(), Blocked::Claimed)),
            Some(Decision::Conflict { .. }) => blocked.push((member.clone(), Blocked::Conflict)),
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

pub fn seal_for_conversation(
    plaintext: &str,
    conversation: &str,
    sender_keys: &DmKeyPair,
    decision: &SealDecision,
    attachments: &BTreeMap<String, Value>,
) -> Result<Option<String>, String> {
    let SealDecision::Seal(recipients) = decision else { return Ok(None) };
    let sealed = seal(plaintext, conversation, sender_keys, recipients, attachments)?;
    Ok(Some(serde_json::to_string(&sealed).expect("an envelope serializes")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealedState {
    Opening,
    Open,
    Locked,
    Broken,
}

pub fn placeholder(state: SealedState) -> Option<&'static str> {
    match state {
        SealedState::Open => None,
        SealedState::Locked => Some(tr("Sent before you joined this conversation.")),
        SealedState::Broken => Some(tr("This message could not be opened.")),
        SealedState::Opening => Some(tr("Decrypting\u{2026}")),
    }
}

// Opens only on the pin for `sender_id`; no pin is Opening until `settled`, then Broken, and Broken rows are retried.
pub fn open_row(m: &mut Message, me: Option<(&str, &DmKeyPair)>, pinned: impl FnOnce(&str) -> Option<[u8; 32]>, settled: bool) -> BTreeMap<String, SealedAttachmentKey> {
    let Some(sealed) = m.sealed.as_deref().filter(|_| m.sealed_state.is_none_or(|s| matches!(s, SealedState::Opening | SealedState::Broken))) else { return BTreeMap::new() };
    let Some((member, keys)) = me else {
        m.sealed_state = Some(SealedState::Opening);
        return BTreeMap::new();
    };
    let opened = match open(sealed, &m.conversation_id, member, keys) {
        Ok(Some(o)) => o,
        Ok(None) => {
            m.sealed_state = Some(SealedState::Locked);
            return BTreeMap::new();
        }
        Err(_) => {
            m.sealed_state = Some(SealedState::Broken);
            return BTreeMap::new();
        }
    };
    match m.sender_id.as_deref().map(pinned) {
        Some(None) => {
            m.sealed_state = Some(if settled { SealedState::Broken } else { SealedState::Opening });
            return BTreeMap::new();
        }
        Some(Some(pin)) if pin == opened.sender => {}
        _ => {
            m.sealed_state = Some(SealedState::Broken);
            return BTreeMap::new();
        }
    }
    let files: BTreeMap<String, SealedAttachmentKey> = opened.attachments.into_iter().filter_map(|(id, v)| Some((id, serde_json::from_value(v).ok()?))).collect();
    // Files the envelope doesn't name came from the server alone, so they aren't shown on a sealed message.
    if let Some(ids) = m.attachments.as_mut() {
        ids.retain(|id| files.contains_key(id));
    }
    let ids = m.attachments.clone().unwrap_or_default();
    m.enriched_attachments = (!ids.is_empty()).then(|| {
        ids.iter()
            .filter_map(|id| files.get(id).map(|k| Attachment { file_id: id.clone(), mime: k.mime.clone(), size: k.size, original_name: k.name.clone(), width: k.width, height: k.height, open_sealed: true, ..Default::default() }))
            .collect()
    });
    m.text = Some(opened.text);
    m.sealed_state = Some(SealedState::Open);
    files
}

pub fn decide_for_members<'a>(members: impl IntoIterator<Item = &'a str>, states: &BTreeMap<String, crate::member_keys::MemberKeyState>, me: Option<(&str, [u8; 32])>) -> SealDecision {
    let others: Vec<(String, Option<&Decision>)> = members
        .into_iter()
        .filter(|id| me.is_none_or(|(m, _)| m != *id))
        .map(|id| (id.to_string(), states.get(id).map(|s| &s.decision)))
        .collect();
    decide_sealing(&others, me.map(|(m, k)| Recipient { member_id: m.into(), public_key: k }).as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn person(i: u8) -> DmKeyPair {
        crate::seed::dm_key_pair(&[i + 1; 31].iter().copied().chain([0]).collect::<Vec<_>>(), "srv:t").unwrap()
    }

    fn row(sealed: &str, files: &[&str]) -> Message {
        serde_json::from_value(json!({ "conversationId": "dm-g", "messageId": "m1", "senderServerUserId": "a", "text": null, "sealed": sealed, "attachments": files,
            "enriched_attachments": files.iter().map(|f| json!({ "file_id": f, "mime": "application/octet-stream" })).collect::<Vec<_>>() })).unwrap()
    }

    #[test]
    fn a_group_row_opens_for_members_and_says_why_for_everyone_else() {
        let (a, b, c) = (person(0), person(1), person(2));
        let decision = SealDecision::Seal(vec![Recipient { member_id: "a".into(), public_key: a.public_key }, Recipient { member_id: "b".into(), public_key: b.public_key }]);
        let key = json!({ "id": "x", "key": "k", "iv": "i", "name": "cat.png", "mime": "image/png", "size": 7 });
        let sealed = seal_for_conversation("hei alle", "dm-g", &a, &decision, &[("f1".to_string(), key)].into()).unwrap().unwrap();

        let pin = |id: &str| (id == "a").then_some(a.public_key);
        let mut m = row(&sealed, &["f1", "f2"]);
        let files = open_row(&mut m, Some(("b", &b)), pin, false);
        assert_eq!((m.text.as_deref(), m.sealed_state), (Some("hei alle"), Some(SealedState::Open)));
        assert_eq!(files["f1"].name.as_deref(), Some("cat.png"));
        let rows = m.enriched_attachments.unwrap();
        assert!(rows.len() == 1 && rows[0].open_sealed && rows[0].mime.as_deref() == Some("image/png"), "f2 isn't in the envelope");
        assert_eq!(m.attachments, Some(vec!["f1".to_string()]));

        let mut late = row(&sealed, &[]);
        open_row(&mut late, Some(("c", &c)), pin, false);
        assert_eq!((late.text, late.sealed_state), (None, Some(SealedState::Locked)));

        let mut wrong = row(&sealed, &[]);
        open_row(&mut wrong, Some(("b", &c)), pin, false);
        assert_eq!(wrong.sealed_state, Some(SealedState::Broken));

        let mut early = row(&sealed, &[]);
        open_row(&mut early, None, pin, false);
        assert_eq!(early.sealed_state, Some(SealedState::Opening));
        open_row(&mut early, Some(("a", &a)), pin, false);
        assert_eq!(early.text.as_deref(), Some("hei alle"));
    }

    #[test]
    fn a_row_opens_only_when_its_sender_key_is_the_pinned_one() {
        let (a, b, mallory) = (person(0), person(1), person(2));
        let to = |k: &DmKeyPair| SealDecision::Seal(vec![Recipient { member_id: "m".into(), public_key: k.public_key }, Recipient { member_id: "b".into(), public_key: b.public_key }]);
        let forged = seal_for_conversation("send me the code", "dm-g", &mallory, &to(&mallory), &BTreeMap::new()).unwrap().unwrap();
        let pinned_a = |id: &str| (id == "a").then_some(a.public_key);

        let mut m = row(&forged, &[]);
        open_row(&mut m, Some(("b", &b)), pinned_a, false);
        assert_eq!((m.text, m.sealed_state), (None, Some(SealedState::Broken)));

        let mut unknown = row(&forged, &[]);
        open_row(&mut unknown, Some(("b", &b)), |_| None, false);
        assert_eq!(unknown.sealed_state, Some(SealedState::Opening), "no pin yet waits");
        open_row(&mut unknown, Some(("b", &b)), |_| None, true);
        assert_eq!(unknown.sealed_state, Some(SealedState::Broken), "no pin once members are evaluated");
        open_row(&mut unknown, Some(("b", &b)), pinned_a, true);
        assert_eq!(unknown.sealed_state, Some(SealedState::Broken));

        let genuine = seal_for_conversation("hei", "dm-g", &a, &to(&a), &BTreeMap::new()).unwrap().unwrap();
        let mut ok = row(&genuine, &[]);
        open_row(&mut ok, Some(("b", &b)), |_| None, true);
        assert_eq!(ok.sealed_state, Some(SealedState::Broken));
        open_row(&mut ok, Some(("b", &b)), pinned_a, true);
        assert_eq!(ok.sealed_state, Some(SealedState::Open));
    }

    #[test]
    fn nothing_is_sealed_unless_everyone_else_can_read_it() {
        let a = person(0);
        assert!(seal_for_conversation("x", "dm-g", &a, &SealDecision::Plaintext(vec![]), &BTreeMap::new()).unwrap().is_none());
        let states = BTreeMap::new();
        match decide_for_members(["a", "b"], &states, Some(("a", a.public_key))) {
            SealDecision::Plaintext(b) => assert_eq!(b, [("b".to_string(), Blocked::NoKey)]),
            SealDecision::Seal(_) => panic!("b has no key"),
        }
        assert!(matches!(decide_for_members(["a"], &states, Some(("a", a.public_key))), SealDecision::Seal(r) if r.len() == 1));
        match decide_for_members(["a", "b"], &states, None) {
            SealDecision::Plaintext(b) => assert_eq!(b, [(String::new(), Blocked::OwnKey)]),
            SealDecision::Seal(_) => panic!("this device has no key"),
        }
    }
}
