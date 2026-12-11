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

impl MemberKeyState {
    pub fn key_conflict(&self) -> bool {
        matches!(&self.decision, Decision::Unusable(r) if r == peer_pins::KEY_CONFLICT) || matches!(&self.person_key, PersonDecision::Unusable(r) if r == peer_pins::KEY_CONFLICT)
    }
}

fn contested(pins: &Pins, scope: &str, members: &[Member]) -> (HashSet<String>, HashSet<String>) {
    let (mut dm, mut person) = (HashMap::<String, HashSet<&str>>::new(), HashMap::<String, HashSet<&str>>::new());
    for m in members {
        let id = m.server_user_id.as_str();
        if let Some(v) = m.dm_key_binding.as_deref().and_then(|b| dm_binding::verify(b, scope, Some(id)).ok()).filter(|v| v.proven) {
            dm.entry(b64url(&v.dm_public_key)).or_default().insert(id);
        }
        if let Some(v) = m.person_key_binding.as_deref().and_then(|b| person_key::verify_binding(b, scope, Some(id)).ok()).filter(|v| v.proven) {
            person.entry(b64url(&v.person_public_key)).or_default().insert(id);
        }
    }
    let prefix = format!("{scope} ");
    let ours = pins.iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(_, p)| p);
    let (dm_held, person_held): (HashSet<_>, HashSet<_>) = (
        ours.clone().filter(|p| p.dm_proven_at.is_some()).map(|p| p.dm_public_key.clone()).collect(),
        ours.filter(|p| p.person_proven_at.is_some()).filter_map(|p| p.person_public_key.clone()).collect(),
    );
    let new_and_shared = |keys: HashMap<String, HashSet<&str>>, held: &HashSet<String>| keys.into_iter().filter(|(k, ids)| ids.len() > 1 && !held.contains(k)).map(|(k, _)| k).collect();
    (new_and_shared(dm, &dm_held), new_and_shared(person, &person_held))
}

pub fn evaluate(pins: &mut Pins, scope: &str, own_key: Option<[u8; 32]>, own_person_key: Option<[u8; 32]>, members: &[Member], me: Option<&str>, now: i64) -> BTreeMap<String, MemberKeyState> {
    let me_known = me.is_some_and(|m| !m.is_empty());
    let mine = own_key.filter(|_| me_known).map(|k| b64url(&k));
    let mine_person = own_person_key.filter(|_| me_known).map(|k| b64url(&k));
    let mut states = BTreeMap::new();
    let (dm_contested, person_contested) = contested(pins, scope, members);
    for m in members {
        let is_self = Some(m.server_user_id.as_str()) == me;
        let mut decision = peer_pins::evaluate(pins, scope, &m.server_user_id, m.dm_key_binding.as_deref());
        if let Decision::First(v) | Decision::Known { verified: v, .. } = &decision
            && dm_contested.contains(&b64url(&v.dm_public_key))
            && peer_pins::moved_from(pins, scope, &m.server_user_id, v).is_none()
        {
            decision = Decision::Unusable(peer_pins::KEY_CONFLICT.into());
        }
        let upgrade = matches!(&decision, Decision::Known { verified, pin } if verified.proven && pin.dm_proven_at.is_none());
        if let (Decision::First(v) | Decision::Known { verified: v, .. }, false) = (&decision, is_self)
            && (upgrade || matches!(decision, Decision::First(_)))
        {
            if let Some(from) = peer_pins::moved_from(pins, scope, &m.server_user_id, v) {
                peer_pins::move_pin(pins, scope, &from, &m.server_user_id);
            }
            peer_pins::pin_peer_key(pins, scope, &m.server_user_id, v, now);
        }
        let mut person = peer_pins::evaluate_person(pins, scope, &m.server_user_id, m.person_key_binding.as_deref());
        if let PersonDecision::Unpinned(v) | PersonDecision::First { verified: v, .. } | PersonDecision::Known { verified: v, .. } = &person
            && person_contested.contains(&b64url(&v.person_public_key))
        {
            person = PersonDecision::Unusable(peer_pins::KEY_CONFLICT.into());
        }
        let upgrade = matches!(&person, PersonDecision::Known { verified, pin } if verified.proven && pin.person_proven_at.is_none());
        if let (PersonDecision::First { verified, .. } | PersonDecision::Known { verified, .. }, false, Decision::First(_) | Decision::Known { .. }) = (&person, is_self, &decision)
            && (upgrade || matches!(person, PersonDecision::First { .. }))
        {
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

pub type OwnIds = BTreeMap<String, String>;

pub const ID_CHANGED: &str = "This server now says you're a different member than before, so this device won't sign new keys for you there. Your messages still open. If you moved a guest to your account on another device, sign out and back in here.";

const SIGNED_IN: &str = "signedInAt";

#[derive(Debug, Clone, PartialEq)]
pub struct OwnMemberId {
    pub id: String,
    pub prev: Option<String>,
}

pub fn note_account_sign_in(own_ids: &mut OwnIds, now: i64) {
    own_ids.insert(SIGNED_IN.into(), now.to_string());
}

// The client resends the claim on every connect: only the first send per scope counts until sign-out.
pub fn note_guest_claim(own_ids: &mut OwnIds, scope: &str) {
    if own_ids.insert(format!("carried {scope}"), "1".into()).is_none() {
        own_ids.insert(format!("carry {scope}"), "1".into());
    }
}

pub fn id_to_sign(own_ids: &mut OwnIds, scope: &str, thumbprint: &str, me: &str) -> Result<OwnMemberId, String> {
    if me.is_empty() {
        return Err("This server hasn't said which member this device is yet, so it won't publish its keys here.".into());
    }
    let (key, used) = (format!("{scope} {thumbprint}"), format!("used {scope}"));
    let prev_key = format!("prev {key}");
    let signed_in = own_ids.get(SIGNED_IN).cloned();
    let carry = own_ids.remove(&format!("carry {scope}")).is_some();
    let may_change = carry || signed_in.as_ref().is_some_and(|s| own_ids.get(&used) != Some(s));
    if let Some(s) = signed_in {
        own_ids.insert(used, s);
    }
    if let Some(pinned) = own_ids.get(&key).cloned().filter(|p| p != me) {
        if !may_change {
            return Err(ID_CHANGED.into());
        }
        match carry {
            true => own_ids.insert(prev_key.clone(), pinned),
            false => own_ids.remove(&prev_key),
        };
    }
    own_ids.insert(key, me.into());
    Ok(OwnMemberId { id: me.into(), prev: own_ids.get(&prev_key).cloned() })
}

pub async fn publish(wire: &Wire, identity: &Identity, seed: &[u8], scope: &str, member: &OwnMemberId, device_name: &str, now: i64) -> Result<(), Refusal> {
    publish_with(wire, identity, seed, scope, member, device_name, now, None).await
}

pub async fn publish_as_account(wire: &Wire, identity: &Identity, seed: &[u8], scope: &str, member: &OwnMemberId, device_name: &str, now: i64) -> Result<(), Refusal> {
    let account = seed::local_identity(seed, crate::account_cert::PROOF_SCOPE).map_err(|e| Refusal { error: "failed".into(), message: e, body: json!(null) })?;
    publish_with(wire, identity, seed, scope, member, device_name, now, Some(&account)).await
}

#[allow(clippy::too_many_arguments)]
async fn publish_with(wire: &Wire, identity: &Identity, seed: &[u8], scope: &str, member: &OwnMemberId, device_name: &str, now: i64, account: Option<&Identity>) -> Result<(), Refusal> {
    let failed = |e: String| Refusal { error: "failed".into(), message: e, body: json!(null) };
    let dm = seed::dm_key_pair(seed, scope).map_err(failed)?;
    let binding = dm_binding::sign_proven(identity, &dm, scope, &member.id, member.prev.as_deref(), now).map_err(failed)?;
    let mut payload = json!({ "binding": binding, "deviceName": device_name });
    if let Some(account) = account {
        payload["replace"] = json!(true);
        payload["account"] = json!(crate::account_cert::account_key_proof(account, &binding, now));
    }
    wire.call("dm:key:publish", payload, vec![]).await?;
    let person = person_key::derive(seed, scope).map_err(failed)?;
    let binding = person_key::sign_proven_binding(identity, &person, scope, &member.id, member.prev.as_deref(), now).map_err(failed)?;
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
    pub require_proof: bool,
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
        let require_proof = self.require_proof || peer_pins::person_key_proven_in(&pins, &self.scope, &presented);
        let mut matching = members.get(conversation_id)?.iter().filter(|m| *m != &self.me && peer_pins::holds_person_key(peer_pins::get(&pins, &self.scope, m), &presented, require_proof));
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
            require_proof: false,
            members: Mutex::new(HashMap::from([("both".to_string(), vec![phantom.id.clone(), bob.id.clone()]), ("one".to_string(), vec![bob.id.clone()])])),
            seen: Default::default(),
            save_seen: None,
        };
        let key = person_key::derive(&bob.seed, SCOPE).unwrap().public_key;
        assert_eq!(people.person_of("both", &key), None);
        assert_eq!(people.person_of("one", &key), Some(bob.id.clone()));
    }

    fn proven_row(p: &Person, sub: &str) -> Member {
        moved_row(p, sub, None)
    }

    fn moved_row(p: &Person, sub: &str, prev: Option<&str>) -> Member {
        let mut m: Member = serde_json::from_value(json!({ "serverUserId": sub })).unwrap();
        m.dm_key_binding = Some(dm_binding::sign_proven(&p.identity, &seed::dm_key_pair(&p.seed, SCOPE).unwrap(), SCOPE, sub, prev, 2).unwrap());
        m.person_key_binding = Some(person_key::sign_proven_binding(&p.identity, &person_key::derive(&p.seed, SCOPE).unwrap(), SCOPE, sub, prev, 2).unwrap());
        m
    }

    #[test]
    fn a_signed_prev_moves_the_pin_and_keeps_its_comparison() {
        let (me, bob) = (person(1), person(2));
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, "guest")], Some(&me.id), 5);
        let pin = peer_pins::get(&pins, SCOPE, "guest").unwrap().clone();
        assert!(peer_pins::mark_compared(&mut pins, SCOPE, "guest", &pin.thumbprint, &pin.dm_public_key, pin.person_public_key.as_deref(), 6));

        let s = evaluate(&mut pins, SCOPE, None, None, &[moved_row(&bob, "account", Some("guest"))], Some(&me.id), 7);
        assert!(matches!(s["account"].decision, Decision::First(_)) && matches!(s["account"].person_key, PersonDecision::Known { .. }));
        assert!(peer_pins::get(&pins, SCOPE, "guest").is_none());
        let moved = peer_pins::get(&pins, SCOPE, "account").unwrap();
        assert_eq!((moved.first_seen_at, moved.compared_at, moved.dm_proven_at, moved.person_proven_at), (5, Some(6), Some(5), Some(5)));

        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, "guest")], Some(&me.id), 5);
        let s = evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, "account")], Some(&me.id), 7);
        assert!(s["account"].key_conflict());
        assert!(peer_pins::get(&pins, SCOPE, "guest").is_some() && peer_pins::get(&pins, SCOPE, "account").is_none());
    }

    #[test]
    fn a_refusal_never_changes_the_refused_rows_pin() {
        let (me, bob, carol) = (person(1), person(2), person(3));
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, &bob.id), proven_row(&carol, &carol.id)], Some(&me.id), 5);
        let pin = peer_pins::get(&pins, SCOPE, &bob.id).unwrap().clone();
        assert!(peer_pins::mark_compared(&mut pins, SCOPE, &bob.id, &pin.thumbprint, &pin.dm_public_key, pin.person_public_key.as_deref(), 6));
        let before = peer_pins::get(&pins, SCOPE, &bob.id).unwrap().clone();

        let carol_as_bob = Person { id: bob.id.clone(), identity: seed::local_identity(&carol.seed, SCOPE).unwrap(), seed: carol.seed };
        for refused in [proven_row(&carol_as_bob, &bob.id), row(&bob, &bob, &bob), moved_row(&carol_as_bob, &bob.id, Some(&carol.id))] {
            let s = evaluate(&mut pins, SCOPE, None, None, &[refused], Some(&me.id), 7);
            assert!(!matches!(s[&bob.id].decision, Decision::First(_) | Decision::Known { .. }));
            assert_eq!(peer_pins::get(&pins, SCOPE, &bob.id), Some(&before));
        }
    }

    fn unusable(s: &MemberKeyState) -> bool {
        matches!(s.decision, Decision::Unusable(_)) && matches!(s.person_key, PersonDecision::Unusable(_))
    }

    #[test]
    fn a_copied_or_rogue_binding_pins_nothing() {
        let (me, bob, phantom) = (person(1), person(2), person(3));
        let mut pins = Pins::new();
        let copied = Member { server_user_id: phantom.id.clone(), ..proven_row(&bob, &bob.id) };
        let s = evaluate(&mut pins, SCOPE, None, None, &[copied], Some(&me.id), 5);
        assert!(unusable(&s[&phantom.id]));
        assert!(peer_pins::get(&pins, SCOPE, &phantom.id).is_none());

        let bob_person = person_key::derive(&bob.seed, SCOPE).unwrap();
        let rogue = person_key::sign_proven_binding(&phantom.identity, &bob_person, SCOPE, &bob.id, None, 2).unwrap();
        assert!(person_key::verify_binding(&rogue, SCOPE, Some(&phantom.id)).is_err());
        let mut forged = row(&phantom, &phantom, &bob);
        let payload = rogue.split('.').nth(1).unwrap();
        let pop = serde_json::from_slice::<serde_json::Value>(&crate::server_pins::base64url_decode(payload).unwrap()).unwrap()["pop"].clone();
        let made_up = format!(r#"{{"iss":"{}","scope":"{SCOPE}","person":"{}","iat":2,"sub":"{}","pop":{pop}}}"#, person_key::ISSUER, b64url(&bob_person.public_key), phantom.id);
        let header = format!(r#"{{"alg":"ES256","typ":"JWT","jwk":{}}}"#, phantom.identity.public_jwk().to_json());
        let input = format!("{}.{}", b64url(header.as_bytes()), b64url(made_up.as_bytes()));
        forged.person_key_binding = Some(format!("{input}.{}", b64url(&phantom.identity.sign_es256(input.as_bytes()))));
        let s = evaluate(&mut pins, SCOPE, None, None, &[forged], Some(&me.id), 6);
        assert!(matches!(s[&phantom.id].person_key, PersonDecision::Unusable(_)));
        assert_eq!(peer_pins::get(&pins, SCOPE, &phantom.id).unwrap().person_public_key, None);
    }

    #[test]
    fn a_proven_key_refuses_a_downgrade_and_a_legacy_claim_by_another_member() {
        let (me, bob, phantom) = (person(1), person(2), person(3));
        let mut pins = Pins::new();
        let s = evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, &bob.id)], Some(&me.id), 5);
        assert!(matches!(s[&bob.id].decision, Decision::First(_)));
        let pin = peer_pins::get(&pins, SCOPE, &bob.id).unwrap().clone();
        assert_eq!((pin.dm_proven_at, pin.person_proven_at), (Some(5), Some(5)));

        let s = evaluate(&mut pins, SCOPE, None, None, &[row(&bob, &bob, &bob)], Some(&me.id), 6);
        assert!(unusable(&s[&bob.id]));
        assert_eq!(peer_pins::get(&pins, SCOPE, &bob.id), Some(&pin));

        let s = evaluate(&mut pins, SCOPE, None, None, &[row(&phantom, &bob, &bob)], Some(&me.id), 7);
        assert!(unusable(&s[&phantom.id]));
        assert!(peer_pins::get(&pins, SCOPE, &phantom.id).is_none());
    }

    #[test]
    fn a_key_proven_by_another_row_is_a_conflict() {
        let (me, bob) = (person(1), person(2));
        let alias = Person { id: "u9".into(), identity: seed::local_identity(&bob.seed, SCOPE).unwrap(), seed: bob.seed };
        let mut pins = Pins::new();
        for order in [[proven_row(&bob, &bob.id), proven_row(&alias, &alias.id)], [proven_row(&alias, &alias.id), proven_row(&bob, &bob.id)]] {
            let mut pins = Pins::new();
            let s = evaluate(&mut pins, SCOPE, None, None, &order, Some(&me.id), 5);
            assert!(s.values().all(|k| k.key_conflict() && unusable(k)));
            assert!(pins.is_empty());
        }

        evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, &bob.id)], Some(&me.id), 5);
        let s = evaluate(&mut pins, SCOPE, None, None, &[proven_row(&alias, &alias.id), proven_row(&bob, &bob.id)], Some(&me.id), 6);
        assert!(!s[&bob.id].key_conflict());
        assert!(s[&alias.id].key_conflict() && unusable(&s[&alias.id]));
        assert!(peer_pins::get(&pins, SCOPE, &alias.id).is_none());
    }

    #[test]
    fn a_younger_proven_holder_never_blocks_an_older_pins_upgrade() {
        let (me, bob) = (person(1), person(2));
        let alias = Person { id: "u9".into(), identity: seed::local_identity(&bob.seed, SCOPE).unwrap(), seed: bob.seed };
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[row(&bob, &bob, &bob)], Some(&me.id), 1000);
        evaluate(&mut pins, SCOPE, None, None, &[proven_row(&alias, &alias.id)], Some(&me.id), 2000);
        let s = evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, &bob.id)], Some(&me.id), 3000);
        assert!(!unusable(&s[&bob.id]), "the younger holder blocked the older pin");
        assert!(peer_pins::get(&pins, SCOPE, &bob.id).unwrap().dm_proven_at.is_some());
    }

    #[test]
    fn a_pin_with_no_time_still_loads_and_never_counts_as_a_holder() {
        let pin: peer_pins::PeerPin = serde_json::from_value(json!({ "thumbprint": "t", "dmPublicKey": "k", "lastSeenAt": 1 })).unwrap();
        assert_eq!(pin.first_seen_at, 0);
    }

    #[test]
    fn a_legacy_pin_is_not_named_for_a_key_another_row_proved() {
        let (me, bob, phantom) = (person(1), person(2), person(3));
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[row(&phantom, &phantom, &bob), row(&bob, &bob, &bob)], Some(&me.id), 5);
        evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, &bob.id)], Some(&me.id), 6);
        let people = PinnedPeople {
            pins: Arc::new(Mutex::new(pins)),
            scope: SCOPE.into(),
            me: me.id.clone(),
            own_person_key: person_key::derive(&me.seed, SCOPE).unwrap().public_key,
            require_proof: false,
            members: Mutex::new(HashMap::from([("p".to_string(), vec![phantom.id.clone()]), ("b".to_string(), vec![bob.id.clone()])])),
            seen: Default::default(),
            save_seen: None,
        };
        let key = person_key::derive(&bob.seed, SCOPE).unwrap().public_key;
        assert_eq!(people.person_of("p", &key), None);
        assert_eq!(people.person_of("b", &key), Some(bob.id.clone()));
    }

    #[test]
    fn a_legacy_pin_upgrades_in_place_and_keeps_its_comparison() {
        let (me, bob) = (person(1), person(2));
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[row(&bob, &bob, &bob)], Some(&me.id), 5);
        let legacy = peer_pins::get(&pins, SCOPE, &bob.id).unwrap().clone();
        assert!(peer_pins::mark_compared(&mut pins, SCOPE, &bob.id, &legacy.thumbprint, &legacy.dm_public_key, legacy.person_public_key.as_deref(), 6));
        let s = evaluate(&mut pins, SCOPE, None, None, &[proven_row(&bob, &bob.id)], Some(&me.id), 7);
        assert!(matches!(s[&bob.id].decision, Decision::Known { .. }));
        let pin = peer_pins::get(&pins, SCOPE, &bob.id).unwrap();
        assert_eq!((pin.compared_at, pin.dm_proven_at, pin.person_proven_at), (Some(6), Some(7), Some(7)));
        assert_eq!(pin.person_public_key, legacy.person_public_key);
    }

    #[test]
    fn require_proof_names_only_proven_holders() {
        let (me, bob, carol) = (person(1), person(2), person(3));
        let mut pins = Pins::new();
        evaluate(&mut pins, SCOPE, None, None, &[row(&bob, &bob, &bob), proven_row(&carol, &carol.id)], Some(&me.id), 5);
        let people = |require_proof| PinnedPeople {
            pins: Arc::new(Mutex::new(pins.clone())),
            scope: SCOPE.into(),
            me: me.id.clone(),
            own_person_key: person_key::derive(&me.seed, SCOPE).unwrap().public_key,
            require_proof,
            members: Mutex::new(HashMap::from([("c".to_string(), vec![bob.id.clone(), carol.id.clone()])])),
            seen: Default::default(),
            save_seen: None,
        };
        let key = |p: &Person| person_key::derive(&p.seed, SCOPE).unwrap().public_key;
        assert_eq!(people(false).person_of("c", &key(&bob)), Some(bob.id.clone()));
        assert_eq!(people(true).person_of("c", &key(&bob)), None);
        assert_eq!(people(true).person_of("c", &key(&carol)), Some(carol.id.clone()));
    }

    #[test]
    fn a_device_signs_only_for_the_member_it_first_signed_as() {
        let id = |id: &str, prev: Option<&str>| OwnMemberId { id: id.into(), prev: prev.map(String::from) };
        let mut ids = OwnIds::new();
        assert!(id_to_sign(&mut ids, SCOPE, "t1", "").is_err());
        assert!(ids.is_empty());
        assert_eq!(id_to_sign(&mut ids, SCOPE, "t1", "u1"), Ok(id("u1", None)));
        assert_eq!(id_to_sign(&mut ids, SCOPE, "t1", "u1"), Ok(id("u1", None)));
        assert_eq!(id_to_sign(&mut ids, SCOPE, "t1", "u2").unwrap_err(), ID_CHANGED);
        assert_eq!(id_to_sign(&mut ids, SCOPE, "t1", "u1"), Ok(id("u1", None)));
        assert_eq!(id_to_sign(&mut ids, SCOPE, "t2", "u2"), Ok(id("u2", None)));
        assert_eq!(id_to_sign(&mut ids, "srv:other", "t1", "u3"), Ok(id("u3", None)));
    }

    #[test]
    fn a_claim_from_this_device_moves_the_id_once_signed_as_a_move() {
        let id = |id: &str, prev: Option<&str>| OwnMemberId { id: id.into(), prev: prev.map(String::from) };
        let mut ids = OwnIds::new();
        id_to_sign(&mut ids, SCOPE, "k1", "guest").unwrap();
        note_guest_claim(&mut ids, SCOPE);
        assert_eq!(id_to_sign(&mut ids, SCOPE, "k1", "account"), Ok(id("account", Some("guest"))));
        assert_eq!(id_to_sign(&mut ids, SCOPE, "k1", "account"), Ok(id("account", Some("guest"))));
        assert!(id_to_sign(&mut ids, SCOPE, "k1", "phantom").is_err());
    }

    #[test]
    fn a_resent_claim_never_moves_the_id_again() {
        let mut ids = OwnIds::new();
        id_to_sign(&mut ids, SCOPE, "k1", "guest").unwrap();
        note_guest_claim(&mut ids, SCOPE);
        id_to_sign(&mut ids, SCOPE, "k1", "account").unwrap();
        note_guest_claim(&mut ids, SCOPE);
        assert!(id_to_sign(&mut ids, SCOPE, "k1", "phantom").is_err(), "a resent claim moved it again");
    }

    #[test]
    fn a_sign_in_moves_each_scopes_id_once_without_prev() {
        let id = |id: &str| OwnMemberId { id: id.into(), prev: None };
        let mut ids = OwnIds::new();
        id_to_sign(&mut ids, "srv:a", "k1", "guest_a").unwrap();
        id_to_sign(&mut ids, "srv:b", "k1", "guest_b").unwrap();
        note_account_sign_in(&mut ids, 1);
        assert_eq!(id_to_sign(&mut ids, "srv:a", "k1", "account_a"), Ok(id("account_a")));
        assert!(id_to_sign(&mut ids, "srv:a", "k1", "phantom").is_err());
        assert_eq!(id_to_sign(&mut ids, "srv:b", "k1", "account_b"), Ok(id("account_b")));

        let mut ids = OwnIds::new();
        id_to_sign(&mut ids, "srv:a", "k1", "bob").unwrap();
        note_guest_claim(&mut ids, "srv:a");
        note_account_sign_in(&mut ids, 1);
        assert_eq!(id_to_sign(&mut ids, "srv:a", "k1", "bob"), Ok(id("bob")));
        assert!(id_to_sign(&mut ids, "srv:a", "k1", "phantom").is_err(), "the flags are spent on the next connect");
    }
}
