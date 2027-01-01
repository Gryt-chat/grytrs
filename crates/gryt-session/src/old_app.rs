use std::collections::btree_map::{BTreeMap, Entry};

use gryt_core::contact_prefs::{self, stricter_of};
use gryt_core::friend_list::BOOK_KEY;
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::identity_backup::{self, Key};
use gryt_core::invites::normalize_host;
use gryt_core::peer_pins::PeerPin;
use gryt_core::seed::{identity_scope_for, local_identity, SEED_BYTES};
use gryt_core::server_pins::{Pins, ServerPin};
use serde_json::{json, Map, Value};

use crate::storage::{self, Storage};

// What the React Native app kept, as it kept it: AsyncStorage's strings by key, and the imported keys from its secure store.
pub struct OldApp<'a> {
    pub values: &'a Map<String, Value>,
    pub imported_keys: Option<&'a str>,
}

// Fills in only what this app doesn't have, so running it again after a failure changes nothing it already took.
pub fn carry_over(store: &dyn Storage, seed: &[u8; SEED_BYTES], old: &OldApp) -> Result<Value, String> {
    let text = |key: &str| old.values.get(key).and_then(Value::as_str);
    let json_of = |key: &str| text(key).and_then(|t| serde_json::from_str::<Value>(t).ok());
    if store.get(storage::PINS_KEY)?.is_none()
        && let Some(pins) = json_of("serverPins").map(|v| server_pins(&v)).filter(|p| !p.pins.is_empty())
    {
        store.put(storage::PINS_KEY, &serde_json::to_vec(&pins).map_err(|e| e.to_string())?)?;
    }
    if store.get(storage::IMPORTED_KEY)?.is_none() {
        let [servers, pins, visits] = ["servers", "serverPins", "guestHistory"].map(|k| json_of(k).unwrap_or_default());
        let hosts = last_used(&servers, &pins, &visits);
        let keys = guest_keys(seed, imported(old.imported_keys), &hosts, &json_of("identity.linkedScopes").unwrap_or_default(), &storage::try_load_pins(store)?)?;
        if !keys.is_empty() {
            storage::note_seed_signs_dm_key(store, seed, &keys.iter().map(|k| k.scope.as_str()).collect::<Vec<_>>())?;
            storage::put_imported_keys(store, seed, &keys)?;
        }
    }
    if let Some(hosts) = json_of("account.servers").filter(|h| h[0].is_string() && crate::account::load(store).is_none()) {
        keep(store, crate::account::WAITING_KEY, hosts.to_string().as_bytes())?;
    }
    let listed = json_of("servers").unwrap_or_default();
    let guests = guest_servers(&listed, &json_of("guestHistory").unwrap_or_default(), &json_of("account.servers").unwrap_or_default());
    if !guests.is_empty() {
        keep(store, crate::account::GUEST_KEY, json!(guests).to_string().as_bytes())?;
    }
    if let Some(pins) = json_of("peerDmKeyPins").as_ref().and_then(Value::as_object) {
        let pins: BTreeMap<_, _> = pins.iter().filter_map(|(id, p)| Some((id, serde_json::from_value::<PeerPin>(p.clone()).ok()?))).collect();
        keep(store, storage::PEER_PINS_KEY, &serde_json::to_vec(&pins).map_err(|e| e.to_string())?)?;
    }
    for (from, to) in [("profile", storage::PROFILE_KEY), ("gryt:notificationPrefs", "notificationPrefs"), ("gryt:friends", BOOK_KEY), ("gryt:push", storage::PUSH_KEY)] {
        if json_of(from).is_some_and(|v| v.is_object()) {
            keep(store, to, text(from).unwrap_or_default().as_bytes())?;
        }
    }
    if let Some(id) = text("gryt:installId").filter(|id| !id.is_empty()) {
        keep(store, storage::INSTALL_ID_KEY, id.as_bytes())?;
    }
    if text("gryt:dmTextInNotifications") == Some("0") {
        keep(store, storage::DM_TEXT_KEY, b"0")?;
    }
    let strings = |key: &str| json_of(key).as_ref().and_then(Value::as_array).map(|a| a.iter().filter(|v| v.is_string()).cloned().collect::<Vec<_>>());
    let servers: Vec<Value> = json_of("servers").as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(server).collect();
    let host = text("activeServer").filter(|h| servers.iter().any(|s| s["host"] == *h));
    let auth = json_of("auth-server").unwrap_or_default();
    let (issuer, identity) = (auth["issuer"].as_str().filter(|s| !s.is_empty()), auth["identityUrl"].as_str().filter(|s| !s.is_empty()));
    Ok(json!({
        "active": host,
        "welcome": json_of("gryt.welcome").is_some_and(|w| w["seen"] == true) || !servers.is_empty(),
        "tour": text("gryt.onboardingTour") == Some("true"),
        "terms": text("gryt.termsAgreement").and_then(gryt_core::terms::parse_agreement).map(|a| json!({ "version": a.version, "agreedAt": a.agreed_at })),
        "last_channels": json_of("lastChannels").filter(Value::is_object).unwrap_or_else(|| json!({})),
        "push_to_talk": json_of("gryt:pushToTalk").is_some_and(|p| p["enabled"] == true),
        "contact_prefs": json_of("gryt:contactPrefs").map(|p| contact(&p)),
        "appearance": json_of("appearance").filter(Value::is_object).map(|a| appearance(&a)),
        "pinned_dms": strings("gryt:pinnedConversations"),
        "trusted_picture_hosts": strings("gryt:trustedPictureHosts"),
        "push_choices": json_of("gryt:pushChoice").as_ref().and_then(Value::as_object).and_then(push_choices),
        "servers": servers,
        "auth_server": (issuer.is_some() || identity.is_some()).then(|| json!({ "issuer": issuer.unwrap_or(gryt_core::oidc::DEFAULT_ISSUER), "identity": identity.unwrap_or(gryt_core::oidc::IDENTITY_SERVICE) })),
    }))
}

// Every address the old app knew, the one it was last a guest at in the end.
fn last_used(servers: &Value, pins: &Value, visits: &Value) -> Vec<String> {
    let listed = servers.as_array().into_iter().flatten().filter_map(|s| s["host"].as_str());
    let pinned = pins.as_object().into_iter().flatten().map(|(host, _)| host.as_str());
    let mut hosts: Vec<String> = listed.chain(pinned).map(String::from).collect();
    hosts.sort_by_key(|h| (visits[normalize_host(h)]["lastUsed"].as_i64().unwrap_or(0), h.clone()));
    hosts.dedup();
    hosts
}

// The old app made a guest's key under the address, or the scope a linked desktop gave it. Here it's under the server's key, so the one it used is kept as it was.
fn guest_keys(seed: &[u8; SEED_BYTES], mut keys: Vec<Key>, hosts: &[String], linked: &Value, pins: &Pins) -> Result<Vec<Key>, String> {
    let old: BTreeMap<String, Vec<u8>> = keys.iter().map(|k| (k.scope.clone(), k.identity.secret_bytes().to_vec())).collect();
    for host in hosts {
        let was = linked[normalize_host(host)].as_str().filter(|s| !s.is_empty()).unwrap_or(host);
        let scope = identity_scope_for(host, pins.origin_key_id(host).as_deref());
        if was == scope {
            continue;
        }
        let identity = match old.get(was) {
            Some(secret) => Identity::from_secret(secret, SELF_ISSUER).map_err(|e| e.to_string())?,
            None => local_identity(seed, was)?,
        };
        keys.retain(|k| k.scope != scope);
        keys.push(Key { scope, host: Some(host.clone()), identity });
    }
    Ok(keys)
}

// Its guest history was a bare list before it had dates.
fn guest_servers<'a>(servers: &'a Value, visits: &Value, as_account: &Value) -> Vec<&'a str> {
    let visited = |h: &str| visits.as_array().map_or(visits.get(normalize_host(h)).is_some(), |a| a.iter().any(|v| v.as_str() == Some(&normalize_host(h))));
    let joined_as_account = |h: &str| as_account.as_array().is_some_and(|a| a.iter().any(|v| v.as_str() == Some(h)));
    servers.as_array().into_iter().flatten().filter_map(|s| s["host"].as_str()).filter(|h| visited(h) && !joined_as_account(h)).collect()
}

fn push_choices(old: &Map<String, Value>) -> Option<Map<String, Value>> {
    let choices: Map<String, Value> = old
        .iter()
        .filter_map(|(host, choice)| match choice.as_str() {
            Some("yes") => Some((host.clone(), Value::Bool(true))),
            Some("no") => Some((host.clone(), Value::Bool(false))),
            _ => None,
        })
        .collect();
    (!choices.is_empty()).then_some(choices)
}

fn contact(old: &Value) -> Value {
    let stored = contact_prefs::parse_stored(old);
    let overrides = stored.servers.values();
    let messages = overrides.clone().filter_map(|o| o.messages).fold(stored.global.messages, stricter_of);
    let calls = overrides.filter_map(|o| o.calls).fold(stored.global.calls, stricter_of);
    json!({ "messages": messages.as_str(), "calls": stricter_of(calls, messages).as_str() })
}

fn appearance(old: &Value) -> Value {
    let one_of = |key: &str, allowed: &[&str]| old[key].as_str().filter(|v| allowed.iter().any(|a| a == v)).map(String::from);
    json!({
        "appearance": one_of("appearance", &["system", "light", "dark"]),
        "message_layout": one_of("messageLayout", &["cozy", "compact", "bubbles"]),
        "own_side": one_of("ownMessageSide", &["left", "right"]),
        "sounds": old["sounds"].as_bool(),
        "dm_themes": old["showDmThemes"].as_bool(),
    })
}

fn keep(store: &dyn Storage, key: &str, value: &[u8]) -> Result<(), String> {
    if store.get(key)?.is_some() { Ok(()) } else { store.put(key, value) }
}

fn server(s: &Value) -> Option<Value> {
    let host = s["host"].as_str().filter(|h| !h.is_empty())?;
    let secure = match s["scheme"].as_str() {
        Some("https") => Some(true),
        Some("http") => Some(false),
        _ => None,
    };
    Some(json!({ "host": host, "name": s["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(host), "secure": secure }))
}

// The old app kept one pin per address; here a pin belongs to the server's key and the address points at it.
fn server_pins(old: &Value) -> Pins {
    let mut out = Pins { withdrawn_cleared: true, ..Default::default() };
    for (host, pin) in old.as_object().into_iter().flatten() {
        let (Some(key_id), true) = (pin["keyId"].as_str(), pin["jwk"].is_object()) else { continue };
        let pinned_at = pin["pinnedAt"].as_i64().unwrap_or(0);
        let pin = ServerPin {
            key_id: key_id.into(),
            jwk: pin["jwk"].clone(),
            first_seen_at: pinned_at,
            last_seen_at: pinned_at,
            last_host: host.clone(),
            origin_key_id: pin["originKeyId"].as_str().map(String::from),
        };
        out.host_index.insert(host.clone(), pin.key_id.clone());
        match out.pins.entry(pin.key_id.clone()) {
            Entry::Vacant(e) => drop(e.insert(pin)),
            Entry::Occupied(mut e) => {
                let first = pin.first_seen_at.min(e.get().first_seen_at);
                if pin.last_seen_at > e.get().last_seen_at {
                    e.insert(pin);
                }
                e.get_mut().first_seen_at = first;
            }
        }
    }
    out
}

// One that can't be read is skipped, as the old app did: it already used the seed's key there.
fn imported(raw: Option<&str>) -> Vec<Key> {
    let old: Map<String, Value> = raw.and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
    old.iter()
        .filter_map(|(scope, k)| {
            let public = json!({ "kty": "EC", "crv": "P-256", "x": k["x"], "y": k["y"] });
            let mut private = public.clone();
            private["d"] = k["d"].clone();
            let entry = json!({ "scope": scope, "privateJwk": private, "publicJwk": public });
            let backup = json!({ "type": identity_backup::BACKUP_TYPE, "version": 2, "identities": [entry] });
            identity_backup::restore(&backup.to_string()).ok()?.keys.pop()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::Memory;
    use crate::storage::{imported_keys, load_peer_pins, nickname, try_load_pins};

    const SEED: [u8; SEED_BYTES] = *b"a seed only ever used in a test.";

    fn values() -> Map<String, Value> {
        let pin = |key: &str, at: i64| json!({ "keyId": key, "jwk": { "kty": "EC" }, "host": "a.example", "pinnedAt": at, "originKeyId": key });
        let kept = [
            ("servers", json!([{ "host": "a.example", "name": "Kari's", "scheme": "https" }, { "host": "c.example:5000", "name": "", "scheme": "http" }, { "host": "b.example", "name": "B" }, { "name": "no host" }])),
            ("serverPins", json!({ "a.example": pin("k1", 9), "alias.example": pin("k1", 2), "b.example": pin("k2", 1), "bad": { "keyId": 4 } })),
            ("guestHistory", json!({ "a.example": { "lastUsed": 9 }, "alias.example": { "lastUsed": 2 } })),
            ("peerDmKeyPins", json!({ "srv:k1 u1": { "thumbprint": "t", "dmPublicKey": "p", "firstSeenAt": 1, "lastSeenAt": 2 }, "broken": 1 })),
            ("profile", json!({ "nickname": "Kari", "avatarUri": "file:///a.jpg" })),
            ("gryt:friends", json!({ "a.example": { "friends": { "u1": { "nickname": "Jonas", "since": 4 } }, "asked": {}, "notified": [] } })),
            ("gryt.welcome", json!({ "seen": true })),
            ("lastChannels", json!({ "a.example": "c1" })),
        ];
        let mut out: Map<String, Value> = kept.into_iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
        out.insert("activeServer".into(), "b.example".into());
        out.insert("gryt:installId".into(), "install".into());
        out
    }

    fn old_key(seed: u8) -> (Value, String) {
        let identity = gryt_core::seed::local_identity(&std::array::from_fn::<u8, SEED_BYTES, _>(|i| seed + i as u8), "srv:k1").unwrap();
        let backup = identity_backup::export(None, &[Key { scope: "srv:k1".into(), host: None, identity }], 0);
        let jwk = serde_json::from_str::<Value>(&backup).unwrap()["identities"][0]["privateJwk"].clone();
        (json!({ "d": jwk["d"], "x": jwk["x"], "y": jwk["y"] }), backup)
    }

    #[test]
    fn servers_trust_and_settings_come_over() {
        let store = Memory::default();
        let values = values();
        let out = carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert_eq!(out["servers"], json!([
            { "host": "a.example", "name": "Kari's", "secure": true },
            { "host": "c.example:5000", "name": "c.example:5000", "secure": false },
            { "host": "b.example", "name": "B", "secure": null },
        ]));
        assert_eq!((&out["active"], &out["welcome"], &out["last_channels"]["a.example"]), (&json!("b.example"), &json!(true), &json!("c1")));
        let pins = try_load_pins(&store).unwrap();
        assert_eq!((pins.expected_key_id("alias.example"), pins.expected_key_id("b.example"), pins.pins.len()), (Some("k1"), Some("k2"), 2));
        assert_eq!((pins.pins["k1"].first_seen_at, pins.pins["k1"].last_seen_at), (2, 9), "two addresses of one server share its pin");
        assert_eq!(load_peer_pins(&store).unwrap().keys().collect::<Vec<_>>(), ["srv:k1 u1"]);
        assert_eq!(nickname(&store).unwrap(), "Kari");
        assert_eq!(storage::install_id(&store).unwrap(), "install");
        assert!(store.get(BOOK_KEY).unwrap().is_some());
    }

    // What the old app signed in to this address with, and what this one will.
    fn same_guest(store: &Memory, host: &str, was: &Identity) -> bool {
        let origin = try_load_pins(store).unwrap().origin_key_id(host);
        storage::identity_for(store, &SEED, &identity_scope_for(host, origin.as_deref())).unwrap().subject() == was.subject()
    }

    #[test]
    fn a_guest_stays_the_same_guest_on_every_server() {
        let store = Memory::default();
        let mut values = values();
        values.insert("identity.linkedScopes".into(), json!({ "b.example": "srv:elsewhere" }).to_string().into());
        carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        for (host, was) in [("a.example", "a.example"), ("b.example", "srv:elsewhere"), ("c.example:5000", "c.example:5000")] {
            assert!(same_guest(&store, host, &local_identity(&SEED, was).unwrap()), "{host}");
        }
    }

    #[test]
    fn a_server_joined_with_the_account_waits_for_the_sign_in() {
        let store = Memory::default();
        let mut values = values();
        values.insert("account.servers".into(), json!(["b.example"]).to_string().into());
        carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert!(crate::account::waits_for_sign_in(&store, "b.example") && !crate::account::waits_for_sign_in(&store, "a.example"));
    }

    #[test]
    fn a_server_joined_as_a_guest_stays_a_guest_after_the_sign_in() {
        let store = Memory::default();
        let mut values = values();
        values.insert("guestHistory".into(), json!({ "a.example": { "lastUsed": 9 }, "c.example:5000": { "lastUsed": null }, "b.example": { "lastUsed": 3 } }).to_string().into());
        values.insert("account.servers".into(), json!(["b.example"]).to_string().into());
        carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        let stays = |host| crate::account::stays_guest(&store, host);
        assert!(stays("a.example") && stays("c.example:5000") && !stays("b.example"), "b.example was joined with the account");
    }

    #[test]
    fn a_guest_history_from_before_it_had_dates_counts_too() {
        let store = Memory::default();
        let mut values = values();
        values.insert("guestHistory".into(), json!(["a.example"]).to_string().into());
        carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert!(crate::account::stays_guest(&store, "a.example") && !crate::account::stays_guest(&store, "b.example"));
    }

    #[test]
    fn a_guest_key_brought_to_the_old_app_is_used_where_it_used_it() {
        let store = Memory::default();
        let (key, _) = old_key(9);
        let keys = json!({ "a.example": key, "srv:k2": old_key(20).0 }).to_string();
        carry_over(&store, &SEED, &OldApp { values: &values(), imported_keys: Some(&keys) }).unwrap();
        assert!(same_guest(&store, "a.example", &local_identity(&std::array::from_fn::<u8, SEED_BYTES, _>(|i| 9 + i as u8), "srv:k1").unwrap()));
        assert!(same_guest(&store, "b.example", &local_identity(&SEED, "b.example").unwrap()), "the old app never used this one here");
    }

    #[test]
    fn a_key_the_seed_cant_make_comes_over_and_a_broken_one_is_left() {
        let store = Memory::default();
        let (key, backup) = old_key(9);
        let keys = json!({ "srv:k1": key, "srv:k2": { "d": "x", "x": "y", "y": "z" } }).to_string();
        carry_over(&store, &SEED, &OldApp { values: &Map::new(), imported_keys: Some(&keys) }).unwrap();
        assert_eq!(identity_backup::export(None, &imported_keys(&store, &SEED).unwrap(), 0), backup);
        assert!(carry_over(&Memory::default(), &SEED, &OldApp { values: &values(), imported_keys: Some("not json") }).is_ok());
    }

    #[test]
    fn the_phones_own_settings_come_over() {
        let store = Memory::default();
        let mut values = values();
        let appearance = json!({ "appearance": "light", "messageLayout": "compact", "ownMessageSide": "left", "sounds": false, "showDmThemes": false, "activeThemeId": "t" });
        for (key, value) in [
            ("gryt:contactPrefs", json!({ "global": { "messages": "everyone", "calls": "nobody" }, "servers": {} })),
            ("appearance", appearance),
            ("gryt:pinnedConversations", json!(["a.example/c1", 4])),
            ("gryt:trustedPictureHosts", json!(["pictures.example"])),
            ("gryt:pushChoice", json!({ "a.example": "yes", "b.example": "no", "c.example:5000": "maybe" })),
        ] {
            values.insert(key.into(), value.to_string().into());
        }
        values.insert("gryt:dmTextInNotifications".into(), "0".into());
        let out = carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert_eq!(out["contact_prefs"], json!({ "messages": "everyone", "calls": "nobody" }));
        assert_eq!(out["appearance"], json!({ "appearance": "light", "message_layout": "compact", "own_side": "left", "sounds": false, "dm_themes": false }));
        assert_eq!((&out["pinned_dms"], &out["trusted_picture_hosts"]), (&json!(["a.example/c1"]), &json!(["pictures.example"])));
        assert_eq!(out["push_choices"], json!({ "a.example": true, "b.example": false }));
        assert_eq!(store.get(storage::DM_TEXT_KEY).unwrap().as_deref(), Some(&b"0"[..]), "message text stays hidden");
    }

    #[test]
    fn settings_the_old_app_never_changed_are_left_to_this_one() {
        let store = Memory::default();
        let out = carry_over(&store, &SEED, &OldApp { values: &values(), imported_keys: None }).unwrap();
        for key in ["contact_prefs", "appearance", "pinned_dms", "trusted_picture_hosts", "push_choices", "terms"] {
            assert!(out[key].is_null(), "{key}");
        }
        assert!(store.get(storage::DM_TEXT_KEY).unwrap().is_none());
    }

    #[test]
    fn no_readable_push_answer_is_no_answer() {
        for raw in [json!({}), json!({ "a.example": "maybe", "b.example": true }), json!(["a.example"])] {
            let mut values = values();
            values.insert("gryt:pushChoice".into(), raw.to_string().into());
            let out = carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
            assert!(out["push_choices"].is_null(), "{raw}");
        }
    }

    #[test]
    fn nobody_stays_nobody() {
        let taken = |prefs: Value| {
            let mut values = values();
            values.insert("gryt:contactPrefs".into(), prefs.to_string().into());
            carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap()["contact_prefs"].clone()
        };
        let nobody = json!({ "messages": "nobody", "calls": "nobody" });
        assert_eq!(taken(json!({ "global": { "messages": "nobody", "calls": "everyone" } })), nobody, "no calls from people who can't write");
        assert_eq!(taken(json!({ "global": { "messages": "everyone", "calls": "everyone" }, "servers": { "a.example": { "messages": "nobody" } } })), nobody, "a server's own nobody");
        assert_eq!(taken(json!({ "global": { "messages": "friends", "calls": "friends" }, "servers": { "a.example": { "messages": "everyone", "calls": "everyone" } } })), json!({ "messages": "friends", "calls": "friends" }));
        assert_eq!(taken(json!({ "global": { "messages": "everyone", "calls": "everyone" }, "servers": { "a.example": { "calls": "nobody" } } })), json!({ "messages": "everyone", "calls": "nobody" }));
    }

    #[test]
    fn a_contact_rule_it_cant_read_is_friends_as_in_the_old_app() {
        let taken = |raw: &str| {
            let mut values = values();
            values.insert("gryt:contactPrefs".into(), raw.into());
            carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap()["contact_prefs"].clone()
        };
        assert_eq!(taken(r#"{"global":{"messages":"sometimes","calls":7}}"#), json!({ "messages": "friends", "calls": "friends" }));
        assert!(taken("not json").is_null(), "left to this app's default, friends");
    }

    #[test]
    fn a_phone_linked_from_a_desktop_signs_its_dm_key_with_the_seeds_key() {
        let store = Memory::default();
        let pins = json!({ "a.example": { "keyId": "k1", "jwk": { "kty": "EC" }, "pinnedAt": 1, "originKeyId": "k1" } });
        let kept = [("servers", json!([{ "host": "a.example" }])), ("serverPins", pins), ("identity.linkedScopes", json!({ "a.example": "srv:k1" }))];
        let values: Map<String, Value> = kept.into_iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
        let keys = json!({ "srv:k1": old_key(9).0 }).to_string();
        carry_over(&store, &SEED, &OldApp { values: &values, imported_keys: Some(&keys) }).unwrap();
        let (dm, signs_in) = (storage::dm_identity_for(&store, &SEED, "srv:k1").unwrap(), storage::identity_for(&store, &SEED, "srv:k1").unwrap());
        assert_eq!(dm.subject(), local_identity(&SEED, "srv:k1").unwrap().subject());
        assert_ne!(signs_in.subject(), dm.subject(), "it signs in with the key it was linked with");
    }

    #[test]
    fn a_seed_from_linking_later_signs_with_the_key_that_came_with_it() {
        let store = Memory::default();
        carry_over(&store, &SEED, &OldApp { values: &values(), imported_keys: None }).unwrap();
        let later: [u8; SEED_BYTES] = *b"a second seed, from a link later";
        let desktop = local_identity(&std::array::from_fn::<u8, SEED_BYTES, _>(|i| 40 + i as u8), "srv:k1").unwrap();
        let subject = desktop.subject().to_string();
        storage::put_imported_keys(&store, &later, &[Key { scope: "srv:k1".into(), host: None, identity: desktop }]).unwrap();
        assert_eq!(storage::dm_identity_for(&store, &later, "srv:k1").unwrap().subject(), subject);
    }

    #[test]
    fn a_second_run_keeps_what_changed_since() {
        let store = Memory::default();
        let old = values();
        let old = OldApp { values: &old, imported_keys: None };
        carry_over(&store, &SEED, &old).unwrap();
        storage::set_nickname(&store, "Kari N").unwrap();
        carry_over(&store, &SEED, &old).unwrap();
        assert_eq!(nickname(&store).unwrap(), "Kari N");
    }

    #[test]
    fn the_terms_agreement_comes_over_at_the_version_agreed_to() {
        let taken = |raw: &str| {
            let mut values = values();
            values.insert("gryt.termsAgreement".into(), raw.into());
            carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap()["terms"].clone()
        };
        let agreed = json!({ "version": gryt_core::terms::TERMS_VERSION, "agreedAt": "2026-10-01T12:00:00.000Z" });
        assert_eq!(taken(&agreed.to_string()), agreed);
        let older = json!({ "version": "2026-01-01", "agreedAt": "2026-02-01T12:00:00.000Z" });
        assert_eq!(taken(&older.to_string()), older, "newer terms still ask");
        for raw in [r#"{"version":"soon","agreedAt":"x"}"#, r#"{"version":"2026-09-03"}"#, "not json"] {
            assert!(taken(raw).is_null(), "{raw}");
        }
    }

    #[test]
    fn its_own_account_service_is_kept_for_the_next_sign_in() {
        let mut values = values();
        let taken = carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert!(taken["auth_server"].is_null(), "Gryt's own");
        values.insert("auth-server".into(), json!({ "issuer": "https://auth.example/realms/r", "identityUrl": null }).to_string().into());
        let taken = carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert_eq!(taken["auth_server"], json!({ "issuer": "https://auth.example/realms/r", "identity": gryt_core::oidc::IDENTITY_SERVICE }));
        values.insert("auth-server".into(), json!({ "issuer": null, "identityUrl": "https://id.example" }).to_string().into());
        let taken = carry_over(&Memory::default(), &SEED, &OldApp { values: &values, imported_keys: None }).unwrap();
        assert_eq!(taken["auth_server"], json!({ "issuer": gryt_core::oidc::DEFAULT_ISSUER, "identity": "https://id.example" }), "the half it left as Gryt's");
    }
}
