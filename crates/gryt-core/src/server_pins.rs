use crate::trn;
use crate::lang::tr;
use crate::trf;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::js;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPin {
    pub key_id: String,
    pub jwk: Value,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub last_host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_key_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockReason {
    KeyMismatch,
    ProofWithdrawn,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedServer {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
    pub expected_key_id: String,
    pub blocked_at: i64,
    pub reason: BlockReason,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    Malformed(String),
    BadSignature(&'static str),
    NonceMismatch,
    Expired { skew_ms: Option<f64> },
    KeyMismatch { expected_key_id: String, presented_key_id: String },
    ProofWithdrawn { expected_key_id: String },
    Blocked { key_id: String },
}

impl Failure {
    pub fn reason(&self) -> &'static str {
        match self {
            Failure::Malformed(_) => "malformed",
            Failure::BadSignature(_) => "bad_signature",
            Failure::NonceMismatch => "nonce_mismatch",
            Failure::Expired { .. } => "expired",
            Failure::KeyMismatch { .. } => "key_mismatch",
            Failure::ProofWithdrawn { .. } => "proof_withdrawn",
            Failure::Blocked { .. } => "blocked",
        }
    }

    pub fn detail(&self) -> &str {
        match self {
            Failure::Malformed(d) => d,
            Failure::BadSignature(d) => d,
            Failure::NonceMismatch => tr("Proof answers a different challenge."),
            Failure::Expired { .. } => tr("Proof has expired"),
            Failure::KeyMismatch { .. } => tr("A different server is answering at this address."),
            Failure::ProofWithdrawn { .. } => tr("This address proved its identity before and no longer does."),
            Failure::Blocked { .. } => tr("This server was blocked."),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Trusted { key_id: String, moved_from: Option<String> },
    Pin { key_id: String, jwk: Value },
    Rotated { key_id: String, jwk: Value, previous_key_id: String, hops: Vec<String> },
    Unauthenticated,
    Block(Failure),
}

impl Decision {
    pub fn to_json(&self) -> Value {
        match self {
            Decision::Trusted { key_id, moved_from } => {
                let mut v = json!({ "action": "trusted", "keyId": key_id });
                if let Some(m) = moved_from {
                    v["movedFrom"] = json!(m);
                }
                v
            }
            Decision::Pin { key_id, jwk } => json!({ "action": "pin", "keyId": key_id, "jwk": jwk }),
            Decision::Rotated { key_id, jwk, previous_key_id, hops } => json!({
                "action": "rotated", "keyId": key_id, "jwk": jwk, "previousKeyId": previous_key_id, "hops": hops,
            }),
            Decision::Unauthenticated => json!({ "action": "unauthenticated" }),
            Decision::Block(f) => {
                let mut failure = json!({ "reason": f.reason(), "detail": f.detail() });
                match f {
                    Failure::Expired { skew_ms: Some(s) } => failure["skewMs"] = json!(s),
                    Failure::KeyMismatch { expected_key_id, presented_key_id } => {
                        failure["expectedKeyId"] = json!(expected_key_id);
                        failure["presentedKeyId"] = json!(presented_key_id);
                    }
                    Failure::ProofWithdrawn { expected_key_id } => failure["expectedKeyId"] = json!(expected_key_id),
                    Failure::Blocked { key_id } => failure["keyId"] = json!(key_id),
                    _ => {}
                }
                json!({ "action": "block", "failure": failure })
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thrown(pub String);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pins {
    #[serde(rename = "serverIdentityPins", default)]
    pub pins: BTreeMap<String, ServerPin>,
    #[serde(rename = "serverIdentityHostIndex", default)]
    pub host_index: BTreeMap<String, String>,
    #[serde(rename = "serverIdentityBlocklist", default)]
    pub blocked: Vec<BlockedServer>,
    #[serde(rename = "serverIdentityWithdrawnBlocksCleared", default)]
    pub withdrawn_cleared: bool,
    #[serde(rename = "serverIdentityLineageHints", default)]
    pub lineage_hints: BTreeMap<String, String>,
}

impl Pins {
    pub fn pin(&self, key_id: &str) -> Option<&ServerPin> {
        self.pins.get(key_id)
    }

    pub fn expected_key_id(&self, host: &str) -> Option<&str> {
        self.host_index.get(host).map(String::as_str)
    }

    pub fn origin_key_id(&self, host: &str) -> Option<String> {
        let key_id = self.expected_key_id(host)?;
        Some(self.pins.get(key_id).and_then(|p| p.origin_key_id.clone()).unwrap_or_else(|| key_id.to_string()))
    }

    pub fn save_pin(&mut self, key_id: &str, jwk: Value, host: &str, origin_key_id: Option<String>, now: i64) {
        let existing = self.pins.get(key_id);
        let pin = ServerPin {
            key_id: key_id.to_string(),
            jwk,
            first_seen_at: existing.map_or(now, |e| e.first_seen_at),
            last_seen_at: now,
            last_host: host.to_string(),
            origin_key_id: Some(
                existing
                    .and_then(|e| e.origin_key_id.clone().or_else(|| Some(e.key_id.clone())))
                    .or(origin_key_id)
                    .unwrap_or_else(|| key_id.to_string()),
            ),
        };
        self.pins.insert(key_id.to_string(), pin);
        self.host_index.insert(host.to_string(), key_id.to_string());
    }

    pub fn expect_lineage(&mut self, host: &str, origin_key_id: &str) {
        self.lineage_hints.insert(host.to_string(), origin_key_id.to_string());
    }

    pub fn replace_pin(&mut self, old_key_id: &str, new_key_id: &str, jwk: Value, host: &str, now: i64) {
        let previous = self.pins.remove(old_key_id);
        self.pins.insert(
            new_key_id.to_string(),
            ServerPin {
                key_id: new_key_id.to_string(),
                jwk,
                first_seen_at: previous.as_ref().map_or(now, |p| p.first_seen_at),
                last_seen_at: now,
                last_host: host.to_string(),
                origin_key_id: Some(previous.and_then(|p| p.origin_key_id).unwrap_or_else(|| old_key_id.to_string())),
            },
        );
        for id in self.host_index.values_mut() {
            if id == old_key_id {
                *id = new_key_id.to_string();
            }
        }
        self.host_index.insert(host.to_string(), new_key_id.to_string());
    }

    // Hosts this side has never seen take the other side's pin, so their identity scope comes out the same.
    pub fn add_missing(&mut self, other: &Pins) {
        for (host, key_id) in &other.host_index {
            let Some(pin) = other.pins.get(key_id).filter(|_| !self.host_index.contains_key(host)) else { continue };
            self.pins.entry(key_id.clone()).or_insert_with(|| pin.clone());
            self.host_index.insert(host.clone(), key_id.clone());
        }
        for (host, origin) in &other.lineage_hints {
            self.lineage_hints.entry(host.clone()).or_insert_with(|| origin.clone());
        }
    }

    // A host both sides pinned can still disagree on its origin after a key rotation; the scope the identity was made under wins.
    pub fn follow_scopes<'a>(&mut self, other: &Pins, servers: impl IntoIterator<Item = (&'a str, &'a str)>) {
        for (host, scope) in servers {
            if crate::seed::identity_scope_for(host, self.origin_key_id(host).as_deref()) == scope {
                continue;
            }
            if let Some((key_id, pin)) = other.expected_key_id(host).and_then(|k| Some((k, other.pins.get(k)?))) {
                self.pins.insert(key_id.to_string(), pin.clone());
                self.host_index.insert(host.to_string(), key_id.to_string());
            }
        }
    }

    pub fn forget_pin(&mut self, key_id: &str) {
        self.pins.remove(key_id);
        self.host_index.retain(|_, id| id != key_id);
    }

    pub fn forget_host(&mut self, host: &str) {
        let key_id = self.host_index.remove(host);
        self.blocked.retain(|b| b.host != host);
        if let Some(key_id) = key_id
            && !self.host_index.values().any(|id| *id == key_id)
        {
            self.pins.remove(&key_id);
        }
    }

    pub fn is_blocked(&self, key_id: &str) -> bool {
        self.blocked.iter().any(|b| b.key_id.as_deref() == Some(key_id))
    }

    pub fn block(&mut self, entry: BlockedServer) {
        self.blocked.retain(|b| !(b.host == entry.host && b.key_id == entry.key_id));
        self.blocked.push(entry);
    }

    pub fn clear_withdrawn_blocks_once(&mut self) -> usize {
        if self.withdrawn_cleared {
            return 0;
        }
        let before = self.blocked.len();
        self.blocked.retain(|b| b.reason != BlockReason::ProofWithdrawn);
        self.withdrawn_cleared = true;
        before - self.blocked.len()
    }

    pub fn unblock(&mut self, host: &str, key_id: Option<&str>) {
        self.blocked.retain(|b| !(b.host == host && b.key_id.as_deref() == key_id));
        self.host_index.remove(host);
    }

    pub fn unblock_and_retire(&mut self, entry: &BlockedServer) {
        self.unblock(&entry.host, entry.key_id.as_deref());
        if !self.host_index.values().any(|id| *id == entry.expected_key_id) {
            self.forget_pin(&entry.expected_key_id);
        }
    }

    pub fn duplicates_of(&self, ordered_hosts: &[String], host: &str) -> Vec<String> {
        let Some(id) = self.origin_key_id(host) else { return Vec::new() };
        ordered_hosts.iter().filter(|h| h.as_str() != host && self.origin_key_id(h).as_deref() == Some(id.as_str())).cloned().collect()
    }

    pub fn pins_by_last_seen(&self) -> Vec<&ServerPin> {
        let mut v: Vec<&ServerPin> = self.pins.values().collect();
        v.sort_by(|a, b| b.last_seen_at.cmp(&a.last_seen_at));
        v
    }

    pub fn blocked_by_date(&self) -> Vec<&BlockedServer> {
        let mut v: Vec<&BlockedServer> = self.blocked.iter().collect();
        v.sort_by(|a, b| b.blocked_at.cmp(&a.blocked_at));
        v
    }

    pub fn evaluate(&self, host: &str, proof: Option<&str>, sent_nonce: &str, vouches: &[String], now: i64) -> Result<Decision, Thrown> {
        let expected = self.expected_key_id(host);
        let Some(proof) = proof.filter(|p| !p.is_empty()) else {
            return Ok(match expected {
                Some(e) => Decision::Block(Failure::ProofWithdrawn { expected_key_id: e.to_string() }),
                None => Decision::Unauthenticated,
            });
        };
        let parsed = match parse_proof(proof, now)? {
            Ok(p) => p,
            Err(f) => return Ok(Decision::Block(f)),
        };
        if parsed.nonce != sent_nonce {
            return Ok(Decision::Block(Failure::NonceMismatch));
        }
        if self.is_blocked(&parsed.key_id) {
            return Ok(Decision::Block(Failure::Blocked { key_id: parsed.key_id }));
        }
        if let Some(expected) = expected
            && expected != parsed.key_id
        {
            if let Some(hops) = self.follow_vouches(vouches, expected, &parsed.key_id, now)? {
                return Ok(Decision::Rotated { key_id: parsed.key_id, jwk: parsed.jwk, previous_key_id: expected.to_string(), hops });
            }
            return Ok(Decision::Block(Failure::KeyMismatch { expected_key_id: expected.to_string(), presented_key_id: parsed.key_id }));
        }
        if let Some(pin) = self.pin(&parsed.key_id) {
            if !verify(&pin.jwk, &parsed.signing_input, &parsed.signature)? {
                return Ok(Decision::Block(Failure::BadSignature(tr("Proof does not verify against the pinned key."))));
            }
            let moved_from = (pin.last_host != host).then(|| pin.last_host.clone());
            return Ok(Decision::Trusted { key_id: parsed.key_id, moved_from });
        }
        if !verify(&parsed.jwk, &parsed.signing_input, &parsed.signature)? {
            return Ok(Decision::Block(Failure::BadSignature(tr("Proof is not self-consistent."))));
        }
        Ok(Decision::Pin { key_id: parsed.key_id, jwk: parsed.jwk })
    }

    pub fn apply(&mut self, host: &str, decision: &Decision, now: i64) {
        match decision {
            Decision::Pin { key_id, jwk } => {
                let hint = self.lineage_hints.remove(host);
                self.save_pin(key_id, jwk.clone(), host, hint, now);
            }
            Decision::Rotated { key_id, jwk, previous_key_id, .. } => self.replace_pin(previous_key_id, key_id, jwk.clone(), host, now),
            Decision::Trusted { key_id, .. } => {
                if let Some(jwk) = self.pin(key_id).map(|p| p.jwk.clone()) {
                    self.save_pin(key_id, jwk, host, None, now);
                }
            }
            Decision::Block(Failure::KeyMismatch { expected_key_id, presented_key_id }) => self.block(BlockedServer {
                host: host.to_string(),
                key_id: Some(presented_key_id.clone()),
                expected_key_id: expected_key_id.clone(),
                blocked_at: now,
                reason: BlockReason::KeyMismatch,
            }),
            Decision::Block(Failure::ProofWithdrawn { expected_key_id }) => self.block(BlockedServer {
                host: host.to_string(),
                key_id: None,
                expected_key_id: expected_key_id.clone(),
                blocked_at: now,
                reason: BlockReason::ProofWithdrawn,
            }),
            Decision::Block(_) | Decision::Unauthenticated => {}
        }
    }

    fn follow_vouches(&self, vouches: &[String], from: &str, to: &str, now: i64) -> Result<Option<Vec<String>>, Thrown> {
        if vouches.is_empty() || from == to {
            return Ok(None);
        }
        let mut parsed = Vec::new();
        for v in vouches {
            if let Some(p) = parse_vouch(v, now)? {
                parsed.push(p);
            }
        }
        let Some(pin) = self.pin(from) else { return Ok(None) };
        let (mut current, mut current_jwk) = (from.to_string(), pin.jwk.clone());
        let mut hops = Vec::new();
        let mut seen = vec![from.to_string()];
        for _ in 0..MAX_VOUCH_HOPS {
            let Some(step) = parsed.iter().find(|v| v.prev == current) else { return Ok(None) };
            if seen.contains(&step.next) || !verify(&current_jwk, &step.signing_input, &step.signature)? || self.is_blocked(&step.next) {
                return Ok(None);
            }
            seen.push(step.next.clone());
            hops.push(step.next.clone());
            current = step.next.clone();
            current_jwk = step.jwk.clone();
            if current == to {
                return Ok(Some(hops));
            }
        }
        Ok(None)
    }
}

const MAX_VOUCH_HOPS: usize = 16;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64url_decode(value: &str) -> Option<Vec<u8>> {
    let clean = value.trim_end_matches('=');
    let mut out = Vec::with_capacity(clean.len() * 6 / 8);
    let (mut bits, mut acc) = (0u32, 0u32);
    for ch in clean.chars() {
        let ch = match ch {
            '+' => '-',
            '/' => '_',
            c => c,
        };
        let digit = ALPHABET.iter().position(|&a| a as char == ch)? as u32;
        acc = (acc << 6) | digit;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub fn base64url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn client_nonce() -> String {
    use rand_core::RngCore as _;
    let mut b = [0u8; 32];
    rand_core::OsRng.fill_bytes(&mut b);
    base64url(&b)
}

fn js_json(v: &Value) -> String {
    match v {
        Value::Number(n) => js::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        other => other.to_string(),
    }
}

pub fn jwk_thumbprint(jwk: &Value) -> Result<String, String> {
    let get = |k: &str| jwk.get(k).filter(|v| js::truthy(v));
    let (Some(Value::String(kty)), Some(crv), Some(x), Some(y)) = (jwk.get("kty"), get("crv"), get("x"), get("y")) else {
        return Err("Error: Not an EC public JWK".into());
    };
    if kty != "EC" {
        return Err("Error: Not an EC public JWK".into());
    }
    let canonical = format!(
        "{{\"crv\":{},\"kty\":{},\"x\":{},\"y\":{}}}",
        js_json(crv),
        js_json(&Value::String(kty.clone())),
        js_json(x),
        js_json(y)
    );
    Ok(base64url(&Sha256::digest(canonical.as_bytes())))
}

fn verify(jwk: &Value, signing_input: &str, signature: &[u8]) -> Result<bool, Thrown> {
    use p256::ecdsa::signature::Verifier as _;
    if jwk.get("kty").and_then(Value::as_str) != Some("EC") {
        return Err(Thrown("DataError: Invalid keyData".into()));
    }
    if jwk.get("crv").and_then(Value::as_str) != Some("P-256") {
        return Err(Thrown("DataError: JWK \"crv\" does not match the requested algorithm".into()));
    }
    let coord = |k: &str| jwk.get(k).and_then(Value::as_str).and_then(base64url_decode).filter(|b| b.len() == 32);
    let (Some(x), Some(y)) = (coord("x"), coord("y")) else {
        return Err(Thrown("DataError: Invalid keyData".into()));
    };
    let point = p256::EncodedPoint::from_affine_coordinates(x.as_slice().into(), y.as_slice().into(), false);
    let key = p256::ecdsa::VerifyingKey::from_encoded_point(&point).map_err(|_| Thrown("DataError: Invalid keyData".into()))?;
    let Ok(sig) = p256::ecdsa::Signature::from_slice(signature) else { return Ok(false) };
    Ok(key.verify(signing_input.as_bytes(), &sig).is_ok())
}

struct ParsedProof {
    key_id: String,
    jwk: Value,
    nonce: String,
    signing_input: String,
    signature: Vec<u8>,
}

fn json_part(part: &str) -> Result<Value, String> {
    let bytes = base64url_decode(part).ok_or("Error: Not base64url")?;
    serde_json::from_str(&String::from_utf8_lossy(&bytes)).map_err(|e| format!("SyntaxError: {e}"))
}

fn parse_proof(proof: &str, now: i64) -> Result<Result<ParsedProof, Failure>, Thrown> {
    let parts: Vec<&str> = proof.split('.').collect();
    if parts.len() != 3 {
        return Ok(Err(Failure::Malformed(tr("Not a three-part JWT").into())));
    }
    let (header, payload) = match (json_part(parts[0]), json_part(parts[1])) {
        (Ok(h), Ok(p)) => (h, p),
        (Err(e), _) | (_, Err(e)) => return Ok(Err(Failure::Malformed(trf!("Undecodable JWT: {why}", why = e)))),
    };
    if header.is_null() {
        return Err(Thrown("TypeError: Cannot read properties of null (reading 'alg')".into()));
    }
    let alg = header.get("alg");
    if alg.and_then(Value::as_str) != Some("ES256") {
        let shown = alg.map_or_else(|| "undefined".to_string(), js::string);
        return Ok(Err(Failure::Malformed(trf!("Unexpected alg \"{shown}\"", shown))));
    }
    let Some(jwk) = header.get("jwk").filter(|j| js::truthy(j)) else {
        return Ok(Err(Failure::Malformed(tr("Proof carries no key").into())));
    };
    if payload.is_null() {
        return Err(Thrown("TypeError: Cannot read properties of null (reading 'nonce')".into()));
    }
    let Some(Value::String(nonce)) = payload.get("nonce") else {
        return Ok(Err(Failure::Malformed(tr("Proof carries no nonce").into())));
    };
    let key_id = match jwk_thumbprint(jwk) {
        Ok(k) => k,
        Err(e) => return Ok(Err(Failure::Malformed(e))),
    };
    let claims = |v: Option<&Value>| v.filter(|v| js::truthy(v)).is_some_and(|v| v.as_str() != Some(key_id.as_str()));
    if claims(header.get("kid")) {
        return Ok(Err(Failure::Malformed(tr("Header kid does not match the key").into())));
    }
    if claims(payload.get("iss")) {
        return Ok(Err(Failure::Malformed(tr("Issuer does not match the key").into())));
    }
    if let Some(exp) = payload.get("exp").and_then(Value::as_f64)
        && exp * 1000.0 < now as f64
    {
        let skew_ms = payload.get("iat").and_then(Value::as_f64).map(|iat| now as f64 - iat * 1000.0);
        return Ok(Err(Failure::Expired { skew_ms }));
    }
    let signature = base64url_decode(parts[2]).ok_or_else(|| Thrown("Error: Not base64url".into()))?;
    Ok(Ok(ParsedProof {
        key_id,
        jwk: jwk.clone(),
        nonce: nonce.clone(),
        signing_input: format!("{}.{}", parts[0], parts[1]),
        signature,
    }))
}

struct ParsedVouch {
    prev: String,
    next: String,
    jwk: Value,
    signing_input: String,
    signature: Vec<u8>,
}

fn parse_vouch(vouch: &str, now: i64) -> Result<Option<ParsedVouch>, Thrown> {
    let parts: Vec<&str> = vouch.split('.').collect();
    if parts.len() != 3 {
        return Ok(None);
    }
    let (Ok(header), Ok(payload)) = (json_part(parts[0]), json_part(parts[1])) else { return Ok(None) };
    if header.is_null() {
        return Err(Thrown("TypeError: Cannot read properties of null (reading 'alg')".into()));
    }
    if header.get("alg").and_then(Value::as_str) != Some("ES256") {
        return Ok(None);
    }
    if payload.is_null() {
        return Err(Thrown("TypeError: Cannot read properties of null (reading 'prev')".into()));
    }
    let (Some(Value::String(prev)), Some(Value::String(next))) = (payload.get("prev"), payload.get("next")) else { return Ok(None) };
    let Some(jwk) = payload.get("jwk").filter(|j| js::truthy(j)) else { return Ok(None) };
    if payload.get("exp").and_then(Value::as_f64).is_some_and(|exp| exp * 1000.0 < now as f64) {
        return Ok(None);
    }
    if jwk_thumbprint(jwk).ok().as_ref() != Some(next) {
        return Ok(None);
    }
    let signature = base64url_decode(parts[2]).ok_or_else(|| Thrown("Error: Not base64url".into()))?;
    Ok(Some(ParsedVouch {
        prev: prev.clone(),
        next: next.clone(),
        jwk: jwk.clone(),
        signing_input: format!("{}.{}", parts[0], parts[1]),
        signature,
    }))
}

pub fn log_line(host: &str, decision: &Decision) -> Option<String> {
    match decision {
        Decision::Pin { key_id, .. } => Some(format!("[ServerAuth] Pinned {host} as {key_id}")),
        Decision::Trusted { moved_from: Some(from), .. } => Some(format!("[ServerAuth] {host} is the server previously seen at {from}")),
        Decision::Trusted { .. } => None,
        Decision::Rotated { key_id, previous_key_id, hops, .. } => Some(format!(
            "[ServerAuth] {host} rotated its identity key ({previous_key_id} -> {key_id}{})",
            if hops.len() > 1 { format!(", {} rotations behind", hops.len()) } else { String::new() }
        )),
        Decision::Unauthenticated => Some(format!("[ServerAuth] {host} offered no identity proof \u{2014} not pinning.")),
        Decision::Block(f) => Some(format!("[ServerAuth] Refusing {host}: {}", f.reason())),
    }
}

pub fn describe_gap(ms: f64) -> String {
    let seconds = js::round(ms / 1000.0);
    if seconds < 90.0 {
        return trn!(seconds, "{count} second", "{count} seconds");
    }
    let minutes = js::round(seconds / 60.0);
    if minutes < 90.0 {
        return trn!(minutes, "{count} minute", "{count} minutes");
    }
    let hours = js::round(minutes / 60.0);
    if hours < 48.0 {
        return trn!(hours, "{count} hour", "{count} hours");
    }
    trn!(js::round(hours / 24.0), "{count} day", "{count} days")
}

pub fn help_url(failure: &Failure) -> Option<&'static str> {
    matches!(failure, Failure::Expired { .. }).then_some("https://docs.gryt.chat/docs/use/troubleshooting#server-clock-is-wrong")
}

pub fn refusal_message(failure: &Failure, pins: &Pins) -> String {
    match failure {
        Failure::KeyMismatch { .. } => tr("This address is answering with a different server identity than the one you joined before. If you rebuilt this server on purpose, remove it from the blocked list in settings.").into(),
        Failure::ProofWithdrawn { .. } => tr("This server proved its identity before and no longer does. If you rebuilt it on purpose, remove it from the blocked list in settings.").into(),
        Failure::Blocked { key_id } => match pins.blocked.iter().find(|b| b.key_id.as_deref() == Some(key_id)).map(|b| b.reason) {
            Some(BlockReason::KeyMismatch) => tr("Blocked: this address answered with a different server identity than the one you joined before. If you rebuilt this server on purpose, remove it from the blocked list in settings.").into(),
            Some(BlockReason::ProofWithdrawn) => tr("Blocked: this server proved its identity before and no longer does. If you rebuilt it on purpose, remove it from the blocked list in settings.").into(),
            None => tr("This server is on your blocked list.").into(),
        },
        Failure::NonceMismatch => tr("This server's identity proof answered a different request. Try again.").into(),
        Failure::Expired { skew_ms: None } => tr("This server's identity proof had expired, which usually means its clock is wrong.").into(),
        Failure::Expired { skew_ms: Some(skew) } if *skew > 0.0 => trf!("This server's clock is about {time} behind yours, so its identity proof looked expired. If it is your server, turn on time sync.", time = describe_gap(*skew)),
        Failure::Expired { skew_ms: Some(skew) } => trf!("This server's clock is about {time} ahead of yours, so its identity proof looked expired. If it is your server, turn on time sync.", time = describe_gap(skew.abs())),
        Failure::Malformed(_) | Failure::BadSignature(_) => tr("This server's identity proof could not be checked.").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocked(host: &str, expected: &str) -> BlockedServer {
        BlockedServer { host: host.into(), key_id: Some("new".into()), expected_key_id: expected.into(), blocked_at: 5, reason: BlockReason::KeyMismatch }
    }

    #[test]
    fn missing_hosts_take_the_other_pin_and_known_ones_keep_theirs() {
        let mut mine = Pins::default();
        mine.save_pin("k1", json!({}), "a", None, 1);
        let mut theirs = Pins::default();
        theirs.save_pin("k9", json!({}), "a", None, 1);
        theirs.save_pin("k2", json!({}), "b", Some("k0".into()), 1);
        theirs.expect_lineage("c", "k7");
        mine.add_missing(&theirs);
        assert_eq!((mine.expected_key_id("a"), mine.origin_key_id("b").as_deref()), (Some("k1"), Some("k0")));
        assert!(!mine.pins.contains_key("k9"));
        assert_eq!(mine.lineage_hints.get("c").map(String::as_str), Some("k7"));
    }

    #[test]
    fn a_host_pinned_after_a_rotation_follows_the_scope_it_was_joined_under() {
        let mut mine = Pins::default();
        mine.save_pin("k2", json!({}), "a", None, 1);
        let mut theirs = Pins::default();
        theirs.save_pin("k1", json!({}), "a", None, 1);
        theirs.replace_pin("k1", "k2", json!({}), "a", 2);
        mine.add_missing(&theirs);
        assert_eq!(mine.origin_key_id("a").as_deref(), Some("k2"), "the merge alone keeps this side's pin");
        mine.follow_scopes(&theirs, [("a", "srv:k1")]);
        assert_eq!(mine.origin_key_id("a").as_deref(), Some("k1"));
        mine.follow_scopes(&Pins::default(), [("a", "srv:k1")]);
        assert_eq!(mine.origin_key_id("a").as_deref(), Some("k1"));
    }

    #[test]
    fn duplicates_are_the_other_hosts_on_the_same_origin_key() {
        let mut p = Pins::default();
        p.save_pin("k1", json!({}), "a", None, 1);
        p.save_pin("k1", json!({}), "c", None, 2);
        p.save_pin("k2", json!({}), "b", None, 3);
        p.replace_pin("k1", "k3", json!({}), "d", 4);
        p.host_index.insert("a".into(), "k3".into());
        let order: Vec<String> = ["d", "b", "a", "c", "e"].map(String::from).to_vec();
        assert_eq!(p.duplicates_of(&order, "a"), ["d", "c"]);
        assert!(p.duplicates_of(&order, "b").is_empty());
        assert!(p.duplicates_of(&order, "e").is_empty());
    }

    #[test]
    fn unblocking_retires_the_old_key_only_when_nothing_else_expects_it() {
        let mut p = Pins::default();
        p.save_pin("old", json!({}), "a", None, 1);
        p.save_pin("old", json!({}), "b", None, 2);
        p.block(blocked("a", "old"));
        p.unblock_and_retire(&blocked("a", "old"));
        assert!(p.blocked.is_empty());
        assert_eq!(p.expected_key_id("a"), None);
        assert!(p.pin("old").is_some(), "b still expects it");

        p.block(blocked("b", "old"));
        p.unblock_and_retire(&blocked("b", "old"));
        assert!(p.pin("old").is_none());
    }
}
