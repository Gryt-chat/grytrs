use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::identity::{b64url, Identity};
use crate::mls_driver::{MlsPins, Refusal, Wire};
use crate::peer_pins::{self, Decision, PersonDecision, Pins};
use crate::protocol::Member;
use crate::{dm_binding, person_key, seed};

#[derive(Debug, Clone, PartialEq)]
pub struct MemberKeyState {
    pub decision: Decision,
    pub is_self: bool,
    pub own_key_rewritten: Option<bool>,
    pub person_key: PersonDecision,
    pub own_person_key_rewritten: Option<bool>,
}

pub fn evaluate(pins: &mut Pins, scope: &str, own_key: Option<[u8; 32]>, own_person_key: Option<[u8; 32]>, members: &[Member], me: Option<&str>, now: i64) -> BTreeMap<String, MemberKeyState> {
    let me_known = me.is_some_and(|m| !m.is_empty());
    let mine = own_key.filter(|_| me_known).map(|k| b64url(&k));
    let mine_person = own_person_key.filter(|_| me_known).map(|k| b64url(&k));
    let mut states = BTreeMap::new();
    for m in members {
        let is_self = Some(m.server_user_id.as_str()) == me;
        let decision = peer_pins::evaluate(pins, scope, &m.server_user_id, m.dm_key_binding.as_deref());
        if let (Decision::First(v), false) = (&decision, is_self) {
            peer_pins::pin_peer_key(pins, scope, &m.server_user_id, v, now);
        }
        let person = peer_pins::evaluate_person(pins, scope, &m.server_user_id, m.person_key_binding.as_deref());
        if let (PersonDecision::First { verified, .. }, false, Decision::First(_) | Decision::Known { .. }) = (&person, is_self, &decision) {
            peer_pins::pin_person_key(pins, scope, &m.server_user_id, verified, now);
        }
        let own_key_rewritten = match (&decision, is_self, &mine) {
            (Decision::None, ..) | (_, false, _) | (_, _, None) => None,
            (Decision::Unusable(_), ..) => Some(true),
            (Decision::First(v) | Decision::Known { verified: v, .. } | Decision::Changed { verified: v, .. }, _, Some(k)) => Some(b64url(&v.dm_public_key) != *k),
        };
        let own_person_key_rewritten = match (&person, is_self, &mine_person) {
            (PersonDecision::None, ..) | (_, false, _) | (_, _, None) => None,
            (PersonDecision::Unusable(_), ..) => Some(true),
            (
                PersonDecision::Unpinned(v) | PersonDecision::First { verified: v, .. } | PersonDecision::Known { verified: v, .. } | PersonDecision::Changed { verified: v, .. },
                _,
                Some(k),
            ) => Some(b64url(&v.person_public_key) != *k),
        };
        states.insert(m.server_user_id.clone(), MemberKeyState { decision, is_self, own_key_rewritten, person_key: person, own_person_key_rewritten });
    }
    states
}

pub async fn publish(wire: &Wire, identity: &Identity, seed: &[u8], scope: &str, device_name: &str, now: i64) -> Result<(), Refusal> {
    publish_with(wire, identity, seed, scope, device_name, now, None).await
}

pub async fn publish_as_account(wire: &Wire, identity: &Identity, seed: &[u8], scope: &str, device_name: &str, now: i64) -> Result<(), Refusal> {
    let account = seed::local_identity(seed, crate::account_cert::PROOF_SCOPE).map_err(|e| Refusal { error: "failed".into(), message: e, body: json!(null) })?;
    publish_with(wire, identity, seed, scope, device_name, now, Some(&account)).await
}

async fn publish_with(wire: &Wire, identity: &Identity, seed: &[u8], scope: &str, device_name: &str, now: i64, account: Option<&Identity>) -> Result<(), Refusal> {
    let dm = seed::dm_key_pair(seed, scope).map_err(|e| Refusal { error: "failed".into(), message: e, body: json!(null) })?;
    let binding = dm_binding::sign(identity, &dm.public_key, scope, now);
    let mut payload = json!({ "binding": binding, "deviceName": device_name });
    if let Some(account) = account {
        payload["replace"] = json!(true);
        payload["account"] = json!(crate::account_cert::account_key_proof(account, &binding, now));
    }
    wire.call("dm:key:publish", payload, vec![]).await?;
    let person = person_key::derive(seed, scope).map_err(|e| Refusal { error: "failed".into(), message: e, body: json!(null) })?;
    let binding = person_key::sign_binding(identity, &person.public_key, scope, now);
    match wire.call("mls:person:publish", json!({ "binding": binding }), vec![]).await {
        Err(e) if e.error == "no_dm_key" => {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            wire.call("mls:person:publish", json!({ "binding": binding }), vec![]).await.map(|_| ())
        }
        r => r.map(|_| ()),
    }
}

pub struct PinnedPeople {
    pub pins: Arc<Mutex<Pins>>,
    pub scope: String,
    pub me: String,
    pub own_person_key: [u8; 32],
    pub members: Mutex<HashMap<String, Vec<String>>>,
    pub seen: Mutex<HashSet<String>>,
    pub save_seen: Option<Box<dyn Fn(&HashSet<String>) + Send + Sync>>,
}

impl MlsPins for PinnedPeople {
    fn person_of(&self, conversation_id: &str, key: &[u8; 32]) -> Option<String> {
        if *key == self.own_person_key {
            return Some(self.me.clone());
        }
        let presented = b64url(key);
        let pins = self.pins.lock().unwrap_or_else(|e| e.into_inner());
        let members = self.members.lock().unwrap_or_else(|e| e.into_inner());
        let mut matching = members.get(conversation_id)?.iter().filter(|m| *m != &self.me && peer_pins::get(&pins, &self.scope, m).and_then(|p| p.person_public_key.as_ref()) == Some(&presented));
        let first = matching.next()?;
        matching.next().is_none().then(|| first.clone())
    }

    fn seen_on_mls(&self, who: &str) -> bool {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).contains(who)
    }

    fn mark_seen_on_mls(&self, who: &str) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.insert(who.into()) && let Some(save) = &self.save_seen {
            save(&seen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCOPE: &str = "srv:keys";

    struct Person {
        id: String,
        identity: Identity,
        seed: [u8; 32],
    }

    fn person(n: u8) -> Person {
        let seed: [u8; 32] = std::array::from_fn(|i| n ^ i as u8);
        Person { id: format!("u{n}"), identity: seed::local_identity(&seed, SCOPE).unwrap(), seed }
    }

    fn row(p: &Person, dm_from: &Person, person_from: &Person) -> Member {
        let dm = seed::dm_key_pair(&dm_from.seed, SCOPE).unwrap().public_key;
        let pk = person_key::derive(&person_from.seed, SCOPE).unwrap().public_key;
        let mut m: Member = serde_json::from_value(json!({ "serverUserId": p.id })).unwrap();
        m.dm_key_binding = Some(dm_binding::sign(&p.identity, &dm, SCOPE, 1));
        m.person_key_binding = Some(person_key::sign_binding(&p.identity, &pk, SCOPE, 1));
        m
    }

    #[test]
    fn a_member_list_pins_others_on_first_sight_and_never_your_own_row() {
        let (me, them) = (person(1), person(2));
        let mut pins = Pins::new();
        let own = seed::dm_key_pair(&me.seed, SCOPE).unwrap().public_key;
        let own_person = person_key::derive(&me.seed, SCOPE).unwrap().public_key;
        let s = evaluate(&mut pins, SCOPE, Some(own), Some(own_person), &[row(&me, &me, &me), row(&them, &them, &them)], Some(&me.id), 5);
        assert!(peer_pins::get(&pins, SCOPE, &me.id).is_none());
        let pin = peer_pins::get(&pins, SCOPE, &them.id).unwrap();
        assert_eq!(pin.person_public_key, Some(b64url(&person_key::derive(&them.seed, SCOPE).unwrap().public_key)));
        assert_eq!((s[&me.id].own_key_rewritten, s[&me.id].own_person_key_rewritten), (Some(false), Some(false)));
        assert_eq!(s[&them.id].own_key_rewritten, None);

        let mut pins = Pins::new();
        let first: Member = { let mut m = row(&them, &them, &them); m.person_key_binding = None; m };
        evaluate(&mut pins, SCOPE, None, None, &[first], Some(&me.id), 5);
        let s = evaluate(&mut pins, SCOPE, None, None, &[row(&them, &me, &them)], Some(&me.id), 6);
        assert!(matches!(s[&them.id].decision, Decision::Changed { changed_key: true, .. }));
        assert_eq!(peer_pins::get(&pins, SCOPE, &them.id).unwrap().person_public_key, None);

        let s = evaluate(&mut Pins::new(), SCOPE, Some(own), Some(own_person), &[row(&me, &them, &them)], Some(&me.id), 7);
        assert_eq!((s[&me.id].own_key_rewritten, s[&me.id].own_person_key_rewritten), (Some(true), Some(true)));
    }

    #[test]
    fn a_person_key_pinned_for_two_members_names_neither() {
        let (me, bob, phantom) = (person(1), person(2), person(3));
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[row(&phantom, &phantom, &bob), row(&bob, &bob, &bob)], Some(&me.id), 5);
        let people = PinnedPeople {
            pins: Arc::new(Mutex::new(pins)),
            scope: SCOPE.into(),
            me: me.id.clone(),
            own_person_key: person_key::derive(&me.seed, SCOPE).unwrap().public_key,
            members: Mutex::new(HashMap::from([("both".to_string(), vec![phantom.id.clone(), bob.id.clone()]), ("one".to_string(), vec![bob.id.clone()])])),
            seen: Default::default(),
            save_seen: None,
        };
        let key = person_key::derive(&bob.seed, SCOPE).unwrap().public_key;
        assert_eq!(people.person_of("both", &key), None);
        assert_eq!(people.person_of("one", &key), Some(bob.id.clone()));
    }
}
