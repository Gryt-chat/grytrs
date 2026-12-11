use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::device_certificate::DeviceCertificate;
use crate::dm_binding::{self, Verified};
use crate::person_key;
use crate::identity::b64url;

pub type Pins = BTreeMap<String, PeerPin>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerPin {
    pub thumbprint: String,
    pub dm_public_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_public_key: Option<String>,
    #[serde(default)]
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compared_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dm_proven_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_proven_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    None,
    Unusable(String),
    First(Verified),
    Known { verified: Verified, pin: PeerPin },
    Changed { verified: Verified, pin: PeerPin, changed_identity: bool, changed_key: bool },
}

fn key(scope: &str, member: &str) -> String {
    format!("{scope} {member}")
}

pub fn get<'a>(pins: &'a Pins, scope: &str, member: &str) -> Option<&'a PeerPin> {
    pins.get(&key(scope, member))
}

pub fn pin_peer_key(pins: &mut Pins, scope: &str, member: &str, verified: &Verified, now: i64) -> PeerPin {
    let existing = pins.get(&key(scope, member));
    let dm = b64url(&verified.dm_public_key);
    let same = existing.is_some_and(|e| e.thumbprint == verified.identity_thumbprint && e.dm_public_key == dm);
    let pin = PeerPin {
        thumbprint: verified.identity_thumbprint.clone(),
        dm_public_key: dm,
        person_public_key: existing.filter(|_| same).and_then(|e| e.person_public_key.clone()),
        first_seen_at: existing.map_or(now, |e| e.first_seen_at),
        last_seen_at: now,
        compared_at: existing.filter(|_| same).and_then(|e| e.compared_at),
        dm_proven_at: existing.filter(|_| same).and_then(|e| e.dm_proven_at).or(verified.proven.then_some(now)),
        person_proven_at: existing.filter(|_| same).and_then(|e| e.person_proven_at),
    };
    pins.insert(key(scope, member), pin.clone());
    pin
}

pub fn mark_compared(pins: &mut Pins, scope: &str, member: &str, thumbprint: &str, dm_public_key: &str, person_public_key: Option<&str>, now: i64) -> bool {
    match pins.get_mut(&key(scope, member)) {
        Some(p) if p.thumbprint == thumbprint && p.dm_public_key == dm_public_key && p.person_public_key.as_deref() == person_public_key => {
            p.compared_at = Some(now);
            true
        }
        _ => false,
    }
}

pub fn forget(pins: &mut Pins, scope: &str, member: &str) {
    pins.remove(&key(scope, member));
}

pub fn forget_scope(pins: &mut Pins, scope: &str) {
    let prefix = format!("{scope} ");
    pins.retain(|k, _| !k.starts_with(&prefix));
}

pub const KEY_CONFLICT: &str = "Another member here has proved this key as theirs.";

fn refusal(pins: &Pins, scope: &str, member: &str, proven: bool, proven_here: bool, held: impl Fn(&PeerPin) -> bool) -> Option<String> {
    if !proven && proven_here {
        return Some("This member proved this key before, and this binding doesn't.".into());
    }
    let (own, prefix) = (key(scope, member), format!("{scope} "));
    // Only a holder pinned at least as long blocks, by this device's clock; 0 is an old pin with no time.
    let since = pins.get(&own).map_or(i64::MAX, |p| if p.first_seen_at > 0 { p.first_seen_at } else { i64::MAX });
    pins.iter().any(|(k, p)| *k != own && k.starts_with(&prefix) && held(p) && p.first_seen_at > 0 && p.first_seen_at <= since).then(|| KEY_CONFLICT.into())
}

pub fn moved_from(pins: &Pins, scope: &str, member: &str, verified: &Verified) -> Option<String> {
    let prev = verified.prev.as_deref().filter(|p| verified.proven && *p != member && get(pins, scope, member).is_none())?;
    get(pins, scope, prev).filter(|p| p.thumbprint == verified.identity_thumbprint && p.dm_public_key == b64url(&verified.dm_public_key)).map(|_| prev.to_string())
}

pub fn move_pin(pins: &mut Pins, scope: &str, from: &str, to: &str) {
    if let Some(pin) = pins.remove(&key(scope, from)) {
        pins.insert(key(scope, to), pin);
    }
}

pub fn evaluate(pins: &Pins, scope: &str, member: &str, binding: Option<&str>) -> Decision {
    let Some(binding) = binding.filter(|b| !b.is_empty()) else { return Decision::None };
    let verified = match dm_binding::verify(binding, scope, Some(member)) {
        Ok(v) => v,
        Err(reason) => return Decision::Unusable(reason),
    };
    if moved_from(pins, scope, member, &verified).is_some() {
        return Decision::First(verified);
    }
    let dm = b64url(&verified.dm_public_key);
    let proven_here = get(pins, scope, member).is_some_and(|p| p.dm_proven_at.is_some());
    if let Some(reason) = refusal(pins, scope, member, verified.proven, proven_here, |p| p.dm_proven_at.is_some() && p.dm_public_key == dm) {
        return Decision::Unusable(reason);
    }
    let Some(pin) = get(pins, scope, member).cloned() else { return Decision::First(verified) };
    let changed_identity = pin.thumbprint != verified.identity_thumbprint;
    let changed_key = pin.dm_public_key != b64url(&verified.dm_public_key);
    if changed_identity || changed_key {
        Decision::Changed { verified, pin, changed_identity, changed_key }
    } else {
        Decision::Known { verified, pin }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PersonDecision {
    None,
    Unusable(String),
    Unpinned(person_key::Verified),
    First { verified: person_key::Verified, pin: PeerPin },
    Known { verified: person_key::Verified, pin: PeerPin },
    Changed { verified: person_key::Verified, pin: PeerPin, changed_identity: bool, changed_key: bool },
}

pub fn evaluate_person(pins: &Pins, scope: &str, member: &str, binding: Option<&str>) -> PersonDecision {
    let Some(binding) = binding.filter(|b| !b.is_empty()) else { return PersonDecision::None };
    let verified = match person_key::verify_binding(binding, scope, Some(member)) {
        Ok(v) => v,
        Err(reason) => return PersonDecision::Unusable(reason),
    };
    let person = b64url(&verified.person_public_key);
    let proven_here = get(pins, scope, member).is_some_and(|p| p.person_proven_at.is_some());
    let held = |p: &PeerPin| p.person_proven_at.is_some() && p.person_public_key.as_ref() == Some(&person);
    if let Some(reason) = refusal(pins, scope, member, verified.proven, proven_here, held) {
        return PersonDecision::Unusable(reason);
    }
    let Some(pin) = get(pins, scope, member).cloned() else { return PersonDecision::Unpinned(verified) };
    let changed_identity = pin.thumbprint != verified.identity_thumbprint;
    let changed_key = pin.person_public_key.as_ref().is_some_and(|k| *k != b64url(&verified.person_public_key));
    if changed_identity || changed_key {
        PersonDecision::Changed { verified, pin, changed_identity, changed_key }
    } else if pin.person_public_key.is_none() {
        PersonDecision::First { verified, pin }
    } else {
        PersonDecision::Known { verified, pin }
    }
}

pub fn pin_person_key(pins: &mut Pins, scope: &str, member: &str, verified: &person_key::Verified, now: i64) -> Option<PeerPin> {
    let person = b64url(&verified.person_public_key);
    let existing = pins.get_mut(&key(scope, member))?;
    if verified.scope != scope || existing.thumbprint != verified.identity_thumbprint {
        return None;
    }
    if existing.person_public_key.as_ref().is_some_and(|k| *k != person) || (existing.person_proven_at.is_some() && !verified.proven) {
        return None;
    }
    existing.person_public_key = Some(person);
    existing.person_proven_at = existing.person_proven_at.or(verified.proven.then_some(now));
    existing.last_seen_at = now;
    Some(existing.clone())
}

pub fn holds_person_key(pin: Option<&PeerPin>, presented: &str, require_proof: bool) -> bool {
    pin.is_some_and(|p| p.person_public_key.as_deref() == Some(presented) && (!require_proof || p.person_proven_at.is_some()))
}

pub fn person_key_proven_in(pins: &Pins, scope: &str, presented: &str) -> bool {
    let prefix = format!("{scope} ");
    pins.iter().any(|(k, p)| k.starts_with(&prefix) && p.person_proven_at.is_some() && p.person_public_key.as_deref() == Some(presented))
}

pub fn trusts_person_key(pins: &Pins, scope: &str, members: &[String], own: &[u8; 32], certificate: &DeviceCertificate, require_proof: bool) -> bool {
    if certificate.scope != scope {
        return false;
    }
    let presented = b64url(&certificate.person_public_key);
    let require_proof = require_proof || person_key_proven_in(pins, scope, &presented);
    let holders = members.iter().collect::<std::collections::BTreeSet<_>>().into_iter().filter(|m| holds_person_key(get(pins, scope, m), &presented, require_proof)).count();
    holders + usize::from(certificate.person_public_key == *own) == 1
}
