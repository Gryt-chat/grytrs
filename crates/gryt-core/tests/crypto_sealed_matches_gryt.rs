//! DMs sealed before MLS, against `@gryt/crypto`'s `message-keys.ts` and
//! `conversation-encryption.ts`, from `scripts/crypto-fixtures.ts`.

use std::collections::BTreeMap;

use gryt_core::dm_binding::Verified;
use gryt_core::identity::b64url;
use gryt_core::peer_pins::{Decision, PeerPin};
use gryt_core::sealed_message::{self, Recipient, SealDecision};
use gryt_core::seed::DmKeyPair;
use gryt_core::server_pins::base64url_decode;
use serde_json::{json, Value};

fn rows(kind: &str) -> Vec<Value> {
    include_str!("crypto_sealed_fixtures.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["kind"] == kind)
        .collect()
}

fn key32(hex: &Value) -> [u8; 32] {
    let s = hex.as_str().unwrap();
    std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
}

fn keys(r: &Value) -> DmKeyPair {
    DmKeyPair { private_key: key32(&r["keys"]["private"]), public_key: key32(&r["keys"]["public"]) }
}

/// Gryt's own words are matched exactly; an AES-GCM failure only has to fail.
const OWN_WORDS: [&str; 2] = ["That message is not a sealed envelope.", "That is not a sealed message this version can read."];

#[test]
fn messages_sealed_by_gryt_open_the_same_here() {
    let rows = rows("open");
    assert!(rows.len() > 30);
    for r in rows {
        let got = sealed_message::open(r["sealed"].as_str().unwrap(), r["conversation"].as_str().unwrap(), r["member"].as_str().unwrap(), &keys(&r));
        match (r.get("opened"), r.get("error")) {
            (Some(Value::Null), _) => assert_eq!(got.unwrap(), None),
            (Some(o), _) => {
                let opened = got.unwrap().expect("sealed for this member");
                assert_eq!(opened.text, o["text"]);
                assert_eq!(serde_json::to_value(&opened.attachments).unwrap(), o["attachments"]);
            }
            (_, Some(e)) => {
                let err = got.unwrap_err();
                if OWN_WORDS.contains(&e.as_str().unwrap()) {
                    assert_eq!(err, e.as_str().unwrap());
                }
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn sealing_refuses_what_gryt_refuses() {
    let opens = rows("open");
    let recipient = |member: &str| {
        let r = opens.iter().find(|r| r["member"] == member && r.get("opened").is_some_and(|o| !o.is_null())).unwrap();
        (keys(r), Recipient { member_id: member.into(), public_key: keys(r).public_key })
    };
    let (me, a) = recipient("1001");
    let (_, b) = recipient("1002");
    let (_, c) = recipient("u-æøå");
    for r in rows("seal_error") {
        let list = match r["name"].as_str().unwrap() {
            "none" => vec![],
            "twice" => vec![a.clone(), b.clone(), b.clone()],
            _ => vec![b.clone(), c.clone()],
        };
        assert_eq!(sealed_message::seal("hi", "dm-0", &me, &list, &BTreeMap::new()).unwrap_err(), r["error"].as_str().unwrap());
    }
}

#[test]
fn the_seal_or_send_plain_decision_matches() {
    let verified = |dm: &Value| Verified {
        dm_public_key: base64url_decode(dm.as_str().unwrap()).unwrap().try_into().unwrap(),
        identity_thumbprint: String::new(),
        scope: String::new(),
        signed_at: 0.0,
    };
    let pin = PeerPin { thumbprint: String::new(), dm_public_key: String::new(), person_public_key: None, first_seen_at: 0, last_seen_at: 0, compared_at: None };
    for r in rows("decide") {
        let decisions: Vec<(String, Option<Decision>)> = r["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let d = match m["kind"].as_str() {
                    None => None,
                    Some("none") => Some(Decision::None),
                    Some("unusable") => Some(Decision::Unusable(String::new())),
                    Some("first") => Some(Decision::First(verified(&m["dm"]))),
                    Some("known") => Some(Decision::Known { verified: verified(&m["dm"]), pin: pin.clone() }),
                    Some(_) => Some(Decision::Changed { verified: verified(&m["dm"]), pin: pin.clone(), changed_identity: false, changed_key: true }),
                };
                (m["memberId"].as_str().unwrap().to_string(), d)
            })
            .collect();
        let members: Vec<(String, Option<&Decision>)> = decisions.iter().map(|(m, d)| (m.clone(), d.as_ref())).collect();
        let me = r["self"].as_object().map(|s| Recipient {
            member_id: s["memberId"].as_str().unwrap().into(),
            public_key: base64url_decode(s["dm"].as_str().unwrap()).unwrap().try_into().unwrap(),
        });
        let got = match sealed_message::decide_sealing(&members, me.as_ref()) {
            SealDecision::Seal(list) => json!({ "kind": "seal", "recipients": list.iter().map(|r| json!({ "memberId": r.member_id, "dm": b64url(&r.public_key) })).collect::<Vec<_>>() }),
            SealDecision::Plaintext(blocked) => json!({ "kind": "plaintext", "blockedBy": blocked.iter().map(|(m, why)| json!({ "memberId": m, "reason": why.as_str() })).collect::<Vec<_>>() }),
        };
        assert_eq!(got, r["result"], "{}", r["name"]);
    }
}
