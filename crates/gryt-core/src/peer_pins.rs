//! `@gryt/crypto`'s `peer-keys.ts`: each member's identity and DM key, pinned on first
//! sight per server, so a key that changes later is noticed. Their MLS person key is
//! added to the same pin once the pinned identity has signed it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::device_certificate::DeviceCertificate;
use crate::dm_binding::{self, Verified};
use crate::person_key;
use crate::identity::b64url;

/// What Gryt keeps under `peerDmKeyPins`, keyed `"<scope> <member id>"`.
pub type Pins = BTreeMap<String, PeerPin>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerPin {
    pub thumbprint: String,
    pub dm_public_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_public_key: Option<String>,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compared_at: Option<i64>,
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

/// A comparison only survives while both keys stay the same.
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

pub fn evaluate(pins: &Pins, scope: &str, member: &str, binding: Option<&str>) -> Decision {
    let Some(binding) = binding.filter(|b| !b.is_empty()) else { return Decision::None };
    let verified = match dm_binding::verify(binding, scope) {
        Ok(v) => v,
        Err(reason) => return Decision::Unusable(reason),
    };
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
    /// No pin for this member yet, so nothing to check the signer against. Pin the DM key first.
    Unpinned(person_key::Verified),
    First { verified: person_key::Verified, pin: PeerPin },
    Known { verified: person_key::Verified, pin: PeerPin },
    Changed { verified: person_key::Verified, pin: PeerPin, changed_identity: bool, changed_key: bool },
}

pub fn evaluate_person(pins: &Pins, scope: &str, member: &str, binding: Option<&str>) -> PersonDecision {
    let Some(binding) = binding.filter(|b| !b.is_empty()) else { return PersonDecision::None };
    let verified = match person_key::verify_binding(binding, scope) {
        Ok(v) => v,
        Err(reason) => return PersonDecision::Unusable(reason),
    };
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

/// Records a person key on an existing pin, only if the pinned identity signed it and no other
/// person key is there. Accepting a change is `forget` and pinning from scratch.
pub fn pin_person_key(pins: &mut Pins, scope: &str, member: &str, verified: &person_key::Verified, now: i64) -> Option<PeerPin> {
    let person = b64url(&verified.person_public_key);
    let existing = pins.get_mut(&key(scope, member))?;
    if verified.scope != scope || existing.thumbprint != verified.identity_thumbprint {
        return None;
    }
    if existing.person_public_key.as_ref().is_some_and(|k| *k != person) {
        return None;
    }
    existing.person_public_key = Some(person);
    existing.last_seen_at = now;
    Some(existing.clone())
}

/// `trustPinnedPersonKeys` for one conversation: your own person key, or one pinned for one of
/// `members`. Pass the pins as they are now, so a key pinned later counts from then.
pub fn trusts_person_key(pins: &Pins, scope: &str, members: &[String], own: &[u8; 32], certificate: &DeviceCertificate) -> bool {
    if certificate.scope != scope {
        return false;
    }
    if certificate.person_public_key == *own {
        return true;
    }
    let presented = b64url(&certificate.person_public_key);
    members.iter().any(|m| get(pins, scope, m).and_then(|p| p.person_public_key.as_ref()) == Some(&presented))
}
