use crate::lang::{Msg, msg, tr};
use crate::trf;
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
    Claimed { held_by: String },
    Conflict { conflict_with: String, verified: Verified },
    First(Verified),
    Known { verified: Verified, pin: PeerPin },
    Changed { verified: Verified, pin: PeerPin, changed_identity: bool, changed_key: bool },
}

impl Decision {
    pub fn shown_key(&self) -> Option<(String, String)> {
        match self {
            Decision::Known { pin, .. } => Some((pin.thumbprint.clone(), pin.dm_public_key.clone())),
            Decision::Changed { verified, .. } => Some((verified.identity_thumbprint.clone(), b64url(&verified.dm_public_key))),
            _ => None,
        }
    }
}

pub fn codes_match(pins: &mut Pins, scope: &str, peer: &str, decision: Option<&Decision>, shown: (&str, &str), now: i64) -> (bool, bool) {
    if decision.and_then(Decision::shown_key).is_none_or(|(t, d)| (t.as_str(), d.as_str()) != shown) {
        return (false, false);
    }
    let changed = if let Some(Decision::Changed { verified, .. }) = decision {
        pin_peer_key(pins, scope, peer, verified, now);
        true
    } else {
        false
    };
    let marked = get(pins, scope, peer).cloned().is_some_and(|pin| mark_compared(pins, scope, peer, &pin.thumbprint, &pin.dm_public_key, pin.person_public_key.as_deref(), now));
    (changed, marked)
}

pub fn codes_match_text(name: &str, done: (bool, bool)) -> String {
    match done {
        (true, _) => trf!("Trusted {name}\u{2019}s new key", name),
        (false, true) => tr("Codes compared").into(),
        (false, false) => tr("Their key changed while you were checking. Compare the new code.").into(),
    }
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

pub const KEY_CONFLICT: Msg = msg("Another member here has proved this key as theirs.");
pub const SAME_TIME: Msg = msg("Another member here proved this same key at the same time, so it's used for neither.");
pub const SEEN_FIRST: Msg = msg("Another member here proved this key first, so it stays theirs.");

#[derive(Clone, Copy)]
pub enum Field {
    Dm,
    Person,
}

impl Field {
    fn held(self, p: &PeerPin) -> (Option<&str>, bool) {
        match self {
            Field::Dm => (Some(&p.dm_public_key), p.dm_proven_at.is_some()),
            Field::Person => (p.person_public_key.as_deref(), p.person_proven_at.is_some()),
        }
    }
}

// 0 is a pin from before first_seen_at was kept; it never counts as a holder.
fn others<'a>(pins: &'a Pins, scope: &'a str, member: &str, field: Field, presented: &'a str) -> impl Iterator<Item = (&'a str, i64)> + 'a {
    let (own, prefix) = (key(scope, member), format!("{scope} "));
    pins.iter()
        .filter(move |(k, p)| **k != own && k.starts_with(&prefix) && p.first_seen_at > 0 && field.held(p) == (Some(presented), true))
        .map(move |(k, p)| (&k[scope.len() + 1..], p.first_seen_at))
}

pub fn proven_for_another(pins: &Pins, scope: &str, member: &str, field: Field, presented: &str) -> Option<String> {
    let mine = get(pins, scope, member).filter(|p| field.held(p) == (Some(presented), true)).map_or(i64::MAX, |p| p.first_seen_at);
    others(pins, scope, member, field, presented).find(|(_, at)| *at <= mine).map(|(id, _)| id.to_string())
}

fn legacy_refusal(pins: &Pins, scope: &str, member: &str, field: Field, presented: &str) -> Option<String> {
    if get(pins, scope, member).is_some_and(|p| field.held(p).1) {
        return Some(tr("This member proved this key before, and this binding doesn't.").into());
    }
    proven_for_another(pins, scope, member, field, presented).map(|_| tr(KEY_CONFLICT).into())
}

enum Against {
    Claimed(String),
    Conflict(String),
}

// The longest holder wins and a newer claim is refused; rows first seen in the same pass (`now`) are a conflict.
fn against_others(pins: &Pins, scope: &str, member: &str, field: Field, presented: &str, now: i64) -> Option<Against> {
    let mine = get(pins, scope, member).filter(|p| field.held(p).0 == Some(presented) && p.first_seen_at > 0).map_or(now, |p| p.first_seen_at);
    let (id, at) = others(pins, scope, member, field, presented).fold(None::<(&str, i64)>, |best, o| match best {
        Some(b) if b.1 <= o.1 => Some(b),
        _ => Some(o),
    })?;
    match mine.cmp(&at) {
        std::cmp::Ordering::Less => None,
        std::cmp::Ordering::Greater => Some(Against::Claimed(id.into())),
        std::cmp::Ordering::Equal => Some(Against::Conflict(id.into())),
    }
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

pub fn evaluate(pins: &Pins, scope: &str, member: &str, binding: Option<&str>, now: i64) -> Decision {
    let Some(binding) = binding.filter(|b| !b.is_empty()) else { return Decision::None };
    let verified = match dm_binding::verify(binding, scope, Some(member)) {
        Ok(v) => v,
        Err(reason) => return Decision::Unusable(reason),
    };
    let dm = b64url(&verified.dm_public_key);
    if !verified.proven
        && let Some(reason) = legacy_refusal(pins, scope, member, Field::Dm, &dm)
    {
        return Decision::Unusable(reason);
    }
    if moved_from(pins, scope, member, &verified).is_some() {
        return Decision::First(verified);
    }
    match verified.proven.then(|| against_others(pins, scope, member, Field::Dm, &dm, now)).flatten() {
        Some(Against::Claimed(held_by)) => return Decision::Claimed { held_by },
        Some(Against::Conflict(conflict_with)) => return Decision::Conflict { conflict_with, verified },
        None => {}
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
    Claimed { held_by: String },
    Conflict { conflict_with: String, verified: person_key::Verified },
    Unpinned(person_key::Verified),
    First { verified: person_key::Verified, pin: PeerPin },
    Known { verified: person_key::Verified, pin: PeerPin },
    Changed { verified: person_key::Verified, pin: PeerPin, changed_identity: bool, changed_key: bool },
}

pub fn evaluate_person(pins: &Pins, scope: &str, member: &str, binding: Option<&str>, now: i64) -> PersonDecision {
    let Some(binding) = binding.filter(|b| !b.is_empty()) else { return PersonDecision::None };
    let verified = match person_key::verify_binding(binding, scope, Some(member)) {
        Ok(v) => v,
        Err(reason) => return PersonDecision::Unusable(reason),
    };
    let person = b64url(&verified.person_public_key);
    if !verified.proven
        && let Some(reason) = legacy_refusal(pins, scope, member, Field::Person, &person)
    {
        return PersonDecision::Unusable(reason);
    }
    match verified.proven.then(|| against_others(pins, scope, member, Field::Person, &person, now)).flatten() {
        Some(Against::Claimed(held_by)) => return PersonDecision::Claimed { held_by },
        Some(Against::Conflict(conflict_with)) => return PersonDecision::Conflict { conflict_with, verified },
        None => {}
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
    let holders = members
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|m| holds_person_key(get(pins, scope, m), &presented, require_proof) && proven_for_another(pins, scope, m, Field::Person, &presented).is_none())
        .count();
    holders + usize::from(certificate.person_public_key == *own) == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_match_pins_only_the_key_that_was_shown() {
        let v = |k: u8| Verified { dm_public_key: [k; 32], identity_thumbprint: format!("t{k}"), scope: "s".into(), signed_at: 0.0, proven: false, prev: None };
        let mut pins = Pins::new();
        let pin = pin_peer_key(&mut pins, "s", "u2", &v(1), 1);
        let old = Decision::Known { verified: v(1), pin: pin.clone() }.shown_key().unwrap();
        let now = Decision::Changed { verified: v(2), pin, changed_identity: true, changed_key: true };
        assert_eq!(codes_match(&mut pins, "s", "u2", Some(&now), (&old.0, &old.1), 2), (false, false));
        assert_eq!(get(&pins, "s", "u2").map(|p| (p.thumbprint.as_str(), p.compared_at)), Some(("t1", None)));
        let new = now.shown_key().unwrap();
        assert_eq!(codes_match(&mut pins, "s", "u2", Some(&now), (&new.0, &new.1), 3), (true, true));
        assert_eq!(get(&pins, "s", "u2").map(|p| (p.thumbprint.as_str(), p.compared_at)), Some(("t2", Some(3))));
    }
}
