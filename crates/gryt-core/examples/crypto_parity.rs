use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use gryt_core::device_certificate::{self, DeviceCertificate};
use gryt_core::dm_preview::{self, DmPreview};
use gryt_core::identity::{b64url, jwk_thumbprint, Identity, SELF_ISSUER};
use gryt_core::peer_pins::{self, Decision, PersonDecision, Pins};
use gryt_core::protocol::Member;
use gryt_core::sealed_attachment::{self, SealedAttachmentKey};
use gryt_core::sealed_message::{self, Recipient, SealDecision};
use gryt_core::seed::{self, DmKeyPair};
use gryt_core::server_pins::base64url_decode;
use gryt_core::{comparison_code, device_name, dm_binding, history_chunks, identity_backup, member_keys, mls, pairing_crypto as pc, pairing_envelope, person_key};
use serde_json::{json, Value};

type Out = Result<Value, String>;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(v: &Value) -> Vec<u8> {
    let s = v.as_str().unwrap_or_else(|| panic!("hex expected, got {v}"));
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn fixed<const N: usize>(v: &Value) -> Result<[u8; N], String> {
    unhex(v).try_into().map_err(|_| format!("{N} bytes expected"))
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("string expected, got {v}"))
}

fn opt(v: &Value) -> Option<&str> {
    v.as_str()
}

fn side(s: &Value) -> comparison_code::Side<'_> {
    comparison_code::Side { thumbprint: text(&s["thumbprint"]), dm_public_key: text(&s["dmPublicKey"]), person_public_key: opt(&s["personPublicKey"]) }
}

fn keys(v: &Value) -> Result<DmKeyPair, String> {
    Ok(DmKeyPair { private_key: fixed(&v["privateKey"])?, public_key: fixed(&v["publicKey"])? })
}

fn verified_dm(v: &dm_binding::Verified) -> Value {
    json!({ "dmPublicKey": hex(&v.dm_public_key), "identityThumbprint": v.identity_thumbprint, "scope": v.scope, "signedAt": v.signed_at, "proven": v.proven })
}

fn verified_person(v: &person_key::Verified) -> Value {
    json!({ "personPublicKey": hex(&v.person_public_key), "identityThumbprint": v.identity_thumbprint, "scope": v.scope, "signedAt": v.signed_at, "proven": v.proven })
}

fn decision(d: &Decision) -> Value {
    match d {
        Decision::None => json!({ "kind": "none" }),
        Decision::Unusable(reason) => json!({ "kind": "unusable", "reason": reason }),
        Decision::Claimed { held_by } => json!({ "kind": "unusable", "reason": peer_pins::SEEN_FIRST.english(), "heldBy": held_by }),
        Decision::Conflict { conflict_with, verified } => json!({ "kind": "conflict", "reason": peer_pins::SAME_TIME.english(), "conflictWith": conflict_with, "verified": verified_dm(verified) }),
        Decision::First(v) => json!({ "kind": "first", "verified": verified_dm(v) }),
        Decision::Known { verified, pin } => json!({ "kind": "known", "verified": verified_dm(verified), "pin": pin }),
        Decision::Changed { verified, pin, changed_identity, changed_key } => {
            json!({ "kind": "changed", "verified": verified_dm(verified), "pin": pin, "changedIdentity": changed_identity, "changedKey": changed_key })
        }
    }
}

fn person_decision(d: &PersonDecision) -> Value {
    match d {
        PersonDecision::None => json!({ "kind": "none" }),
        PersonDecision::Unusable(reason) => json!({ "kind": "unusable", "reason": reason }),
        PersonDecision::Claimed { held_by } => json!({ "kind": "unusable", "reason": peer_pins::SEEN_FIRST.english(), "heldBy": held_by }),
        PersonDecision::Conflict { conflict_with, verified } => json!({ "kind": "conflict", "reason": peer_pins::SAME_TIME.english(), "conflictWith": conflict_with, "verified": verified_person(verified) }),
        PersonDecision::Unpinned(v) => json!({ "kind": "unpinned", "verified": verified_person(v) }),
        PersonDecision::First { verified, pin } => json!({ "kind": "first", "verified": verified_person(verified), "pin": pin }),
        PersonDecision::Known { verified, pin } => json!({ "kind": "known", "verified": verified_person(verified), "pin": pin }),
        PersonDecision::Changed { verified, pin, changed_identity, changed_key } => {
            json!({ "kind": "changed", "verified": verified_person(verified), "pin": pin, "changedIdentity": changed_identity, "changedKey": changed_key })
        }
    }
}

fn certificate(c: &DeviceCertificate) -> Value {
    json!({
        "scope": c.scope, "personPublicKey": hex(&c.person_public_key), "leafSignatureKey": hex(&c.leaf_signature_key),
        "deviceId": c.device_id, "deviceName": c.device_name, "signedAt": c.signed_at,
    })
}

fn identity(d: &Value) -> Result<Identity, String> {
    Identity::from_secret(&unhex(d), SELF_ISSUER).map_err(|e| e.to_string())
}

fn records(v: &Value) -> Result<Vec<history_chunks::Record>, String> {
    v.as_array().expect("records").iter().map(history_chunks::check_record).collect()
}

fn envelope(e: &pairing_envelope::Envelope) -> Value {
    json!({
        "seed": hex(&e.seed),
        "keys": e.keys,
        "account": e.account.as_ref().map(|a| json!({ "issuer": a.issuer, "clientId": a.client_id, "identityUrl": a.identity_url, "sub": a.sub, "username": a.username })),
        "servers": e.servers.iter().map(|s| json!({ "host": s.host, "name": s.name, "scope": s.scope, "nickname": s.nickname, "scheme": s.scheme })).collect::<Vec<_>>(),
        "pins": e.pins,
        "history": e.history.as_ref().map(|h| json!({ "key": hex(&h.key), "manifest": h.manifest.to_json(), "host": h.host, "transfer": h.transfer })),
        "from": e.from,
    })
}

fn session(a: &Value) -> Out {
    let (mut n, mut ap) = (pc::PairingKey::from_bytes(fixed(&a["skN"])?), pc::PairingKey::from_bytes(fixed(&a["skA"])?));
    let (pk_n, pk_a) = (n.public, ap.public);
    let sid = unhex(&a["sessionId"]);
    let commit = if a["commit"].is_null() { pc::commitment(&pk_n).to_vec() } else { unhex(&a["commit"]) };
    let scanned = (!a["scanned"].is_null()).then(|| unhex(&a["scanned"]));
    let mut ns = pc::start_new_device(&mut n, &sid, &pk_a)?;
    let mut sa = pc::start_approver(&mut ap, &sid, &commit, &pk_n, scanned.as_deref())?;
    let mut sealed: Vec<Vec<u8>> = Vec::new();
    let mut results = Vec::new();
    for step in a["steps"].as_array().expect("steps") {
        let side = if step["side"] == "n" { &mut ns } else { &mut sa };
        let r = match text(&step["act"]) {
            "seal" => side.seal(&unhex(&step["data"])).inspect(|b| sealed.push(b.clone())).map(|b| json!(hex(&b))),
            "open" => {
                let mut bytes = sealed[step["from"].as_u64().unwrap() as usize].clone();
                if step["flip"] == true {
                    bytes[0] ^= 1;
                }
                side.open(&bytes).map(|b| json!(hex(&b)))
            }
            _ => {
                side.close();
                Ok(Value::Null)
            }
        };
        results.push(match r {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e }),
        });
    }
    let emoji = |s: &pc::Session| s.emoji.iter().map(|(e, name)| json!([e, name.english()])).collect::<Vec<_>>();
    Ok(json!({ "emojiN": emoji(&ns), "emojiA": emoji(&sa), "nonceN": ns.keycloak_nonce, "nonceA": sa.keycloak_nonce, "results": results }))
}

fn pins_script(a: &Value) -> Out {
    let mut pins: Pins = serde_json::from_value(a["pins"].clone()).map_err(|e| e.to_string())?;
    let steps = a["steps"].as_array().expect("steps").iter().map(|step| {
        let r = match pins_step(&mut pins, step) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e }),
        };
        json!({ "result": r, "pins": pins })
    });
    Ok(Value::Array(steps.collect()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn pins_step(pins: &mut Pins, a: &Value) -> Out {
    let scope = text(&a["scope"]);
    let member = a["memberId"].as_str().unwrap_or_default();
    let result = match text(&a["step"]) {
        "listPeerPins" => json!(*pins),
        "getPeerPin" => json!(peer_pins::get(pins, scope, member)),
        "pinPeerKey" => {
            let v = dm_binding::verify(text(&a["binding"]), scope, Some(member))?;
            json!(peer_pins::pin_peer_key(pins, scope, member, &v, a["now"].as_i64().unwrap()))
        }
        "markPeerCompared" => {
            let k = &a["keys"];
            json!(peer_pins::mark_compared(pins, scope, member, text(&k["thumbprint"]), text(&k["dmPublicKey"]), opt(&k["personPublicKey"]), a["now"].as_i64().unwrap()))
        }
        "forgetPeerPin" => {
            peer_pins::forget(pins, scope, member);
            Value::Null
        }
        "forgetPeerPinsForScope" => {
            peer_pins::forget_scope(pins, scope);
            Value::Null
        }
        "evaluatePeerKey" => decision(&peer_pins::evaluate(pins, scope, member, opt(&a["binding"]), a["now"].as_i64().unwrap_or_else(now_ms))),
        "evaluatePersonKey" => person_decision(&peer_pins::evaluate_person(pins, scope, member, opt(&a["binding"]), a["now"].as_i64().unwrap_or_else(now_ms))),
        "pinPersonKey" => {
            let v = person_key::verify_binding(text(&a["binding"]), scope, Some(member))?;
            json!(peer_pins::pin_person_key(pins, scope, member, &v, a["now"].as_i64().unwrap()))
        }
        "trustPinnedPersonKeys" => {
            let members: Vec<String> = serde_json::from_value(a["memberIds"].clone()).unwrap();
            let c = &a["certificate"];
            let cert = DeviceCertificate {
                scope: text(&c["scope"]).into(),
                person_public_key: fixed(&c["personPublicKey"])?,
                leaf_signature_key: [0; 32],
                device_id: String::new(),
                device_name: String::new(),
                signed_at: 0,
            };
            json!(peer_pins::trusts_person_key(pins, scope, &members, &fixed(&a["ownPersonKey"])?, &cert, a["requireProof"].as_bool().unwrap_or(false)))
        }
        "evaluateMemberKeys" => {
            let members: Vec<Member> = serde_json::from_value(a["members"].clone()).map_err(|e| e.to_string())?;
            let own = |k: &str| a[k].is_string().then(|| fixed(&a[k])).transpose();
            let states = member_keys::evaluate(pins, scope, own("ownKey")?, own("ownPersonKey")?, &members, opt(&a["me"]), a["now"].as_i64().unwrap());
            let states: BTreeMap<_, _> = states
                .iter()
                .map(|(id, s)| {
                    let v = json!({ "decision": decision(&s.decision), "isSelf": s.is_self, "personKey": person_decision(&s.person_key), "ownKeyRewritten": s.own_key_rewritten, "ownPersonKeyRewritten": s.own_person_key_rewritten });
                    (id.clone(), v)
                })
                .collect();
            json!(states)
        }
        other => panic!("unknown pins step {other}"),
    };
    Ok(result)
}

fn run(op: &str, a: &Value) -> Out {
    Ok(match op {
        "base64Url" => json!(b64url(&unhex(&a["bytes"]))),
        "base64UrlDecode" => json!(hex(&base64url_decode(text(&a["text"])).ok_or("Not base64url")?)),
        "jwkThumbprint" => json!(jwk_thumbprint(&a["jwk"])?),
        "assertUsableSeed" => {
            seed::assert_usable_seed(&unhex(&a["seed"]))?;
            Value::Null
        }
        "seedToWords" => json!(seed::seed_to_words(&unhex(&a["seed"]))?),
        "wordsToSeed" => json!(hex(&seed::words_to_seed(text(&a["phrase"]))?)),
        "deriveDmKeyPair" => {
            let k = seed::dm_key_pair(&unhex(&a["seed"]), text(&a["scope"]))?;
            json!({ "privateKey": hex(&k.private_key), "publicKey": hex(&k.public_key) })
        }
        "dmSharedSecret" => json!(hex(&seed::dm_shared_secret(&fixed(&a["privateKey"])?, &fixed(&a["publicKey"])?, text(&a["conversationId"]))?)),
        "comparisonCode" => {
            json!(comparison_code::comparison_code(&side(&a["a"]), &side(&a["b"])))
        }
        "normalizeCrockford" => json!(pc::normalize_crockford(text(&a["text"]))),
        "crockfordEncode" => json!(pc::crockford_encode(&unhex(&a["bytes"]))),
        "crockfordDecode" => json!(pc::crockford_decode(text(&a["text"]), a["byteLength"].as_u64().unwrap() as usize).map(|b| hex(&b))),
        "sealDeviceName" => json!(device_name::seal_with_nonce(&unhex(&a["seed"]), text(&a["name"]), fixed(&a["nonce"])?)),
        "openDeviceName" => json!(device_name::open(&unhex(&a["seed"]), text(&a["sealed"]))),
        "signDmKeyBinding" => json!(dm_binding::sign(&identity(&a["d"])?, &fixed(&a["dmPublicKey"])?, text(&a["scope"]), a["now"].as_i64().unwrap())),
        "verifyDmKeyBinding" => verified_dm(&dm_binding::verify(text(&a["binding"]), text(&a["scope"]), opt(&a["memberId"]))?),
        "es256Valid" => json!(dm_binding::es256_valid(&unhex(&a["publicKey"]), &unhex(&a["message"]), &unhex(&a["signature"]))),
        "derivePersonKeyPair" => {
            let k = person_key::derive(&unhex(&a["seed"]), text(&a["scope"]))?;
            json!({ "privateKey": hex(&k.private_key), "publicKey": hex(&k.public_key) })
        }
        "signPersonKeyBinding" => json!(person_key::sign_binding(&identity(&a["d"])?, &fixed(&a["personPublicKey"])?, text(&a["scope"]), a["now"].as_i64().unwrap())),
        "verifyPersonKeyBinding" => verified_person(&person_key::verify_binding(text(&a["binding"]), text(&a["scope"]), opt(&a["memberId"]))?),
        "signDeviceCertificate" => json!(hex(&device_certificate::sign(
            &fixed(&a["personPrivateKey"])?,
            text(&a["scope"]),
            &fixed(&a["leafSignatureKey"])?,
            text(&a["deviceId"]),
            text(&a["deviceName"]),
            a["now"].as_u64().unwrap()
        )?)),
        "readDeviceCertificate" => certificate(&device_certificate::read(&unhex(&a["bytes"]), text(&a["scope"]))?),
        "deviceCertificateOf" => json!(device_certificate::read(&unhex(&a["bytes"]), text(&a["scope"])).ok().as_ref().map(certificate)),
        "validateCredential" => {
            json!(device_certificate::credential_trusted(&unhex(&a["bytes"]), &unhex(&a["signaturePublicKey"]), text(&a["scope"]), |_| a["trust"] == true))
        }
        "mlsDevice" => {
            let d = mls::MlsDevice::create(&unhex(&a["seed"]), text(&a["scope"]), text(&a["name"]), a["now"].as_u64().unwrap())?;
            json!({ "deviceId": d.device_id, "signKey": hex(&d.sign_key()), "leafKey": hex(&d.leaf_key()), "certificate": hex(&d.certificate) })
        }
        "sealDmPreview" => {
            let preview: DmPreview = serde_json::from_value(a["preview"].clone()).map_err(|e| e.to_string())?;
            json!(dm_preview::seal_with(&fixed(&a["recipientPublicKey"])?, text(&a["deviceId"]), &preview, fixed(&a["ephemeral"])?, fixed(&a["nonce"])?).ok_or("invalid private or public key received")?)
        }
        "openDmPreview" => json!(dm_preview::open(&fixed(&a["privateKey"])?, text(&a["deviceId"]), text(&a["blob"]))),
        "dmPreviewKeyPair" => {
            let k = dm_preview::generate_key_pair(&mut rand_core::OsRng);
            json!({ "privateKey": hex(&k.private_key), "publicKey": hex(&k.public_key) })
        }
        "signDmPreviewKey" => json!(dm_preview::sign_key(&fixed(&a["signKey"])?, text(&a["deviceId"]), &fixed(&a["previewPublicKey"])?)),
        "verifyDmPreviewKey" => {
            json!(dm_preview::verify_key(&fixed(&a["publicKey"])?, text(&a["deviceId"]), &unhex(&a["previewPublicKey"]), text(&a["signature"])))
        }
        "sealAttachment" => {
            let size = a["width"].as_u64().zip(a["height"].as_u64()).map(|(w, h)| (w as u32, h as u32));
            let (ct, meta) = sealed_attachment::seal(&unhex(&a["bytes"]), text(&a["conversationId"]), opt(&a["name"]), opt(&a["mime"]), size);
            json!({ "ciphertext": hex(&ct), "meta": meta })
        }
        "openAttachment" => {
            let meta: SealedAttachmentKey = serde_json::from_value(a["meta"].clone()).map_err(|e| e.to_string())?;
            json!(hex(&sealed_attachment::open(&unhex(&a["ciphertext"]), text(&a["conversationId"]), &meta)?))
        }
        "sealMessage" => {
            let recipients = a["recipients"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| Ok(Recipient { member_id: text(&r["memberId"]).into(), public_key: fixed(&r["publicKey"])? }))
                .collect::<Result<Vec<_>, String>>()?;
            let attachments: BTreeMap<String, Value> = serde_json::from_value(a.get("attachments").cloned().unwrap_or(json!({}))).unwrap();
            json!(sealed_message::seal(text(&a["plaintext"]), text(&a["conversationId"]), &keys(&a["senderKeys"])?, &recipients, &attachments)?)
        }
        "openForConversation" => {
            let opened = sealed_message::open(text(&a["sealed"]), text(&a["conversationId"]), text(&a["memberId"]), &keys(&a["recipientKeys"])?)?;
            json!(opened.map(|o| json!({ "text": o.text, "attachments": o.attachments })))
        }
        "sealForConversation" => {
            let decision = match a["decision"]["kind"].as_str() {
                Some("seal") => SealDecision::Seal(
                    a["decision"]["recipients"].as_array().unwrap().iter().map(|r| Ok(Recipient { member_id: text(&r["memberId"]).into(), public_key: fixed(&r["publicKey"])? })).collect::<Result<_, String>>()?,
                ),
                _ => SealDecision::Plaintext(Vec::new()),
            };
            let attachments: BTreeMap<String, Value> = serde_json::from_value(a.get("attachments").cloned().unwrap_or(json!({}))).unwrap();
            json!(sealed_message::seal_for_conversation(text(&a["plaintext"]), text(&a["conversationId"]), &keys(&a["senderKeys"])?, &decision, &attachments)?)
        }
        "openRow" => {
            let mut row: gryt_core::protocol::Message = serde_json::from_value(a["row"].clone()).map_err(|e| e.to_string())?;
            let k = keys(&a["recipientKeys"])?;
            // The TS side has no pin here, so the envelope's own sender stands in for it.
            let sender = serde_json::from_str::<Value>(row.sealed.as_deref().unwrap_or("null")).ok().and_then(|v| gryt_core::server_pins::base64url_decode(v["sender"].as_str()?).and_then(|b| b.try_into().ok()));
            row.sender_id.get_or_insert_with(|| "sender".into());
            let files = sealed_message::open_row(&mut row, Some((text(&a["memberId"]), &k)), |_| sender, false);
            let state = match row.sealed_state {
                Some(sealed_message::SealedState::Open) => "open",
                Some(sealed_message::SealedState::Locked) => "locked",
                Some(sealed_message::SealedState::Broken) => "broken",
                _ => "opening",
            };
            json!({ "state": state, "text": row.text.filter(|_| state == "open"), "files": files.keys().collect::<Vec<_>>() })
        }
        "decideSealing" => {
            let decisions: Vec<(String, Option<Decision>)> = a["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| {
                    let v = || Ok::<_, String>(dm_binding::Verified { dm_public_key: fixed(&m["dm"])?, identity_thumbprint: String::new(), scope: String::new(), signed_at: 0.0, proven: false, prev: None });
                    let pin = || serde_json::from_value(json!({ "thumbprint": "", "dmPublicKey": "", "firstSeenAt": 0, "lastSeenAt": 0 })).unwrap();
                    let d = match m["kind"].as_str() {
                        None => None,
                        Some("none") => Some(Decision::None),
                        Some("unusable") => Some(Decision::Unusable(String::new())),
                        Some("first") => Some(Decision::First(v()?)),
                        Some("known") => Some(Decision::Known { verified: v()?, pin: pin() }),
                        Some(_) => Some(Decision::Changed { verified: v()?, pin: pin(), changed_identity: false, changed_key: true }),
                    };
                    Ok((text(&m["memberId"]).to_string(), d))
                })
                .collect::<Result<_, String>>()?;
            let members: Vec<(String, Option<&Decision>)> = decisions.iter().map(|(m, d)| (m.clone(), d.as_ref())).collect();
            let me = if a["self"].is_null() { None } else { Some(Recipient { member_id: text(&a["self"]["memberId"]).into(), public_key: fixed(&a["self"]["publicKey"])? }) };
            match sealed_message::decide_sealing(&members, me.as_ref()) {
                SealDecision::Seal(r) => json!({ "kind": "seal", "recipients": r.iter().map(|r| json!({ "memberId": r.member_id, "publicKey": hex(&r.public_key) })).collect::<Vec<_>>() }),
                SealDecision::Plaintext(b) => json!({ "kind": "plaintext", "blockedBy": b.iter().map(|(m, r)| json!({ "memberId": m, "reason": r.as_str() })).collect::<Vec<_>>() }),
            }
        }
        "planHistoryChunks" => json!(history_chunks::plan(&records(&a["records"])?)?),
        "sealHistoryChunk" => {
            let (entry, sealed) = history_chunks::seal(&unhex(&a["key"]), &records(&a["records"])?)?;
            json!({ "entry": entry, "sealed": hex(&sealed) })
        }
        "openHistoryChunk" => json!(history_chunks::open(&unhex(&a["key"]), &history_chunks::parse_entry(&a["entry"])?, &unhex(&a["sealed"]))?),
        "parseHistoryChunkEntry" => json!(history_chunks::parse_entry(&a["value"])?),
        "parseHistoryManifest" => history_chunks::parse_manifest(&a["value"])?.to_json(),
        "historyKey" => json!(hex(&history_chunks::new_key())),
        "parseIdentityBackup" => {
            let p = identity_backup::parse(text(&a["raw"]))?;
            json!({ "seed": p.seed, "identities": p.identities })
        }
        "isIdentityBackupEntry" => json!(pairing_envelope::read_key(&a["value"]).is_some()),
        "decodePairingEnvelope" => envelope(&pairing_envelope::decode(&unhex(&a["bytes"]))?),
        "encodePairingEnvelope" => {
            let bytes = pairing_envelope::encode(&pairing_envelope::decode(&unhex(&a["bytes"]))?)?;
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
        }
        "createPairingKey" => json!(hex(&pc::PairingKey::from_bytes(fixed(&a["secret"])?).public)),
        "pairingCommitment" => json!(hex(&pc::commitment(&fixed(&a["publicKey"])?))),
        "pairingSession" => session(a)?,
        "pairingNewDevice" => {
            let s = pc::start_new_device(&mut pc::PairingKey::from_bytes(fixed(&a["skN"])?), &unhex(&a["sessionId"]), &fixed(&a["approverPublicKey"])?)?;
            json!({ "emoji": s.emoji.iter().map(|(e, name)| json!([e, name.english()])).collect::<Vec<_>>(), "keycloakNonce": s.keycloak_nonce })
        }
        "decodePairingSessionId" => json!(pc::crockford_decode(text(&a["text"]), pc::SESSION_ID_BYTES).map(|b| hex(&b))),
        "formatPairingQr" => {
            json!(pc::format_qr(&pc::Qr { session_id: unhex(&a["sessionId"]), public_key: unhex(&a["publicKey"]), relay_origin: opt(&a["relayOrigin"]).map(String::from) })?)
        }
        "parsePairingQr" => match pc::parse_qr(text(&a["text"])) {
            Ok(q) => json!({ "ok": true, "sessionId": hex(&q.session_id), "publicKey": hex(&q.public_key), "relayOrigin": q.relay_origin }),
            Err(r) => json!({ "ok": false, "reason": match r {
                pc::QrRefusal::NotPairing => "not-pairing",
                pc::QrRefusal::NewerVersion => "newer-version",
                pc::QrRefusal::Malformed => "malformed",
            } }),
        },
        "formatPairingCode" => json!(pc::format_code(text(&a["code"])).ok_or("That isn't a pairing code.")?),
        "parsePairingCode" => json!(pc::parse_code(text(&a["text"]))),
        "pins" => pins_script(a)?,
        "constants" => json!({
            "BACKUP_WORDS": seed::BACKUP_WORDS,
            "COMPARISON_CODE_DIGITS": comparison_code::DIGITS,
            "DM_POP_CONTEXT": gryt_core::binding_pop::DM_POP_CONTEXT,
            "HISTORY_CHUNK_MAX_BYTES": history_chunks::MAX_BYTES,
            "HISTORY_CHUNK_MAX_RAW_BYTES": history_chunks::MAX_RAW_BYTES,
            "HISTORY_CHUNK_MAX_RECORDS": history_chunks::MAX_RECORDS,
            "HISTORY_KEY_BYTES": history_chunks::KEY_BYTES,
            "MAX_DEVICE_NAME_BYTES": device_certificate::MAX_DEVICE_NAME_BYTES,
            "MLS_KEY_PACKAGE_BACKDATE": mls::KEY_PACKAGE_BACKDATE,
            "MLS_KEY_PACKAGE_LIFETIME": mls::KEY_PACKAGE_LIFETIME,
            "PAIRING_EMOJI": pc::EMOJI.iter().map(|(e, name)| json!({ "emoji": e, "name": name.english() })).collect::<Vec<_>>(),
            "PAIRING_ENVELOPE_MAX_BYTES": pairing_envelope::MAX_BYTES,
            "PAIRING_ENVELOPE_VERSION": pairing_envelope::VERSION,
            "PAIRING_KEY_BYTES": pc::KEY_BYTES,
            "PAIRING_SESSION_ID_BYTES": pc::SESSION_ID_BYTES,
            "PERSON_POP_CONTEXT": gryt_core::binding_pop::PERSON_POP_CONTEXT,
            "SEALED_ATTACHMENT_TYPE": sealed_attachment::SEALED_ATTACHMENT_TYPE,
            "SEALED_MESSAGE_TYPE": sealed_message::SEALED_MESSAGE_TYPE,
            "SEED_BYTES": seed::SEED_BYTES,
        }),
        other => panic!("unknown op {other}"),
    })
}

fn main() {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let reply = match std::panic::catch_unwind(|| run(text(&req["op"]), &req["args"])) {
            Ok(Ok(v)) => json!({ "ok": v }),
            Ok(Err(e)) => json!({ "error": e }),
            Err(_) => json!({ "panic": true }),
        };
        writeln!(out, "{reply}").unwrap();
    }
}
