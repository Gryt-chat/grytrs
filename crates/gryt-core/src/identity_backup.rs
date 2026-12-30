use crate::lang::{Msg, msg, tr};
use std::num::NonZeroU32;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::Aes256Gcm;
use serde_json::{json, Map, Value};

use crate::identity::{b64url, Identity, SELF_ISSUER};
use crate::js;
use crate::server_pins::base64url_decode;

pub const BACKUP_TYPE: &str = "gryt-local-identity-backup";
pub const LOCKED_BACKUP_TYPE: &str = "gryt-local-identity-backup-locked";
const PBKDF2_ITERATIONS: u32 = 600_000;
const NOT_A_BACKUP: Msg = msg("That file isn't a Gryt identity backup.");
const NO_IDENTITIES: Msg = msg("That backup contained no identities.");
const SEED_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub seed: Option<String>,
    pub identities: Vec<Value>,
}

pub struct Key {
    pub scope: String,
    pub host: Option<String>,
    pub identity: Identity,
}

impl Key {
    pub fn restored_name(&self) -> &str {
        self.host.as_deref().unwrap_or(&self.scope)
    }
}

pub struct Restored {
    pub seed: Option<[u8; SEED_BYTES]>,
    pub keys: Vec<Key>,
}

impl Restored {
    pub fn restored_names(&self) -> Result<Vec<&str>, String> {
        if self.keys.is_empty() {
            return Err(tr(NO_IDENTITIES).into());
        }
        Ok(self.keys.iter().map(Key::restored_name).collect())
    }
}

pub fn parse(raw: &str) -> Result<Parsed, String> {
    let b: Value = serde_json::from_str(raw).map_err(|_| tr(NOT_A_BACKUP).to_string())?;
    let version = b["version"].as_f64();
    let Some(identities) = b["identities"].as_array().filter(|_| b["type"] == BACKUP_TYPE) else {
        return Err(tr(NOT_A_BACKUP).into());
    };
    match version {
        Some(v) if v == 2.0 => Ok(Parsed { seed: b["seed"].as_str().map(str::to_string), identities: identities.clone() }),
        Some(v) if v == 1.0 => {
            let identities = identities.iter().map(v1_entry).collect::<Result<_, _>>()?;
            Ok(Parsed { seed: None, identities })
        }
        _ => Err(tr(NOT_A_BACKUP).into()),
    }
}

fn v1_entry(e: &Value) -> Result<Value, String> {
    if e.is_null() {
        return Err("Cannot read properties of null (reading 'host')".into());
    }
    let mut out = Map::new();
    for (to, from) in [("scope", "host"), ("host", "host"), ("privateJwk", "privateJwk"), ("publicJwk", "publicJwk")] {
        if let Some(v) = e.get(from) {
            out.insert(to.into(), v.clone());
        }
    }
    Ok(Value::Object(out))
}

pub fn restore(raw: &str) -> Result<Restored, String> {
    let Parsed { seed, identities } = parse(raw)?;
    let seed = match seed.filter(|s| !s.is_empty()) {
        Some(s) => base64url_decode(&s).ok_or(tr("Not base64url"))?.try_into().ok(),
        None => None,
    };
    let mut keys = Vec::new();
    for e in &identities {
        let (scope, private, public) = (&e["scope"], &e["privateJwk"], &e["publicJwk"]);
        if !js::truthy(scope) || !js::truthy(private) || !js::truthy(public) {
            continue;
        }
        let identity = import_jwk(private, "sign")?.ok_or_else(|| tr("The backup's private key can't be read.").to_string())?;
        import_jwk(public, "verify")?;
        let host = e.get("host").filter(|h| !h.is_null()).map(js::string);
        keys.push(Key { scope: js::string(scope), host, identity });
    }
    Ok(Restored { seed, keys })
}

fn import_jwk(jwk: &Value, usage: &str) -> Result<Option<Identity>, String> {
    let bad = || if usage == "sign" { tr("The backup has a sign key that can't be read.") } else { tr("The backup has a verify key that can't be read.") }.to_string();
    let text = |field: &str| jwk.get(field).map(|v| v.as_str().map(str::to_string).ok_or_else(bad)).transpose();
    let point = |field: &str| text(field)?.and_then(|s| base64url_decode(&s)).filter(|b| b.len() == 32).ok_or_else(bad);
    if !jwk.is_object() || text("kty")?.as_deref() != Some("EC") || text("crv")?.as_deref() != Some("P-256") {
        return Err(bad());
    }
    if text("alg")?.is_some_and(|a| a != "ES256") || text("use")?.is_some_and(|u| u != "sig") {
        return Err(bad());
    }
    if jwk.get("ext").is_some_and(|e| !js::truthy(e)) {
        return Err(bad());
    }
    if let Some(ops) = jwk.get("key_ops") {
        let ops: Vec<String> = ops.as_array().ok_or_else(bad)?.iter().map(js::string).collect();
        let unique = ops.iter().enumerate().all(|(i, o)| !ops[..i].contains(o));
        if !unique || !ops.iter().any(|o| o == usage) {
            return Err(bad());
        }
    }
    let (x, y) = (point("x")?, point("y")?);
    let public = p256::EncodedPoint::from_affine_coordinates(x.as_slice().into(), y.as_slice().into(), false);
    if usage == "verify" {
        if jwk.get("d").is_some() || p256::PublicKey::from_sec1_bytes(public.as_bytes()).is_err() {
            return Err(bad());
        }
        return Ok(None);
    }
    let identity = Identity::from_secret(&point("d")?, SELF_ISSUER).map_err(|_| bad())?;
    let derived = identity.public_jwk();
    if derived.x != b64url(&x) || derived.y != b64url(&y) {
        return Err(bad());
    }
    Ok(Some(identity))
}

fn private_jwk(identity: &Identity) -> Value {
    let p = identity.public_jwk();
    json!({ "crv": p.crv, "d": b64url(&identity.secret_bytes()), "ext": true, "key_ops": ["sign"], "kty": p.kty, "x": p.x, "y": p.y })
}

fn public_jwk(identity: &Identity) -> Value {
    let p = identity.public_jwk();
    json!({ "crv": p.crv, "ext": true, "key_ops": ["verify"], "kty": p.kty, "x": p.x, "y": p.y })
}

pub fn export(seed: Option<&[u8; SEED_BYTES]>, keys: &[Key], exported_at_ms: i64) -> String {
    let identities: Vec<Value> = keys
        .iter()
        .map(|k| {
            let mut e = Map::new();
            e.insert("scope".into(), json!(k.scope));
            if let Some(h) = &k.host {
                e.insert("host".into(), json!(h));
            }
            e.insert("privateJwk".into(), private_jwk(&k.identity));
            e.insert("publicJwk".into(), public_jwk(&k.identity));
            Value::Object(e)
        })
        .collect();
    let mut b = Map::new();
    b.insert("type".into(), json!(BACKUP_TYPE));
    b.insert("version".into(), json!(2));
    b.insert("exportedAt".into(), json!(js::iso_string(exported_at_ms)));
    if let Some(seed) = seed {
        b.insert("seed".into(), json!(b64url(seed)));
    }
    b.insert("identities".into(), Value::Array(identities));
    Value::Object(b).to_string()
}

pub fn is_locked(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw).is_ok_and(|b| b["type"] == LOCKED_BACKUP_TYPE)
}

pub fn unlock(raw: &str, passphrase: &str) -> Result<String, String> {
    let b: Value = serde_json::from_str(raw).map_err(|_| tr(NOT_A_BACKUP).to_string())?;
    if b["type"] != LOCKED_BACKUP_TYPE {
        return Err(tr("That file isn't a locked Gryt identity backup.").into());
    }
    let damaged = || tr("Wrong password, or the backup file is damaged.").to_string();
    let field = |name: &str| b[name].as_str().and_then(base64url_decode).ok_or_else(damaged);
    let (salt, iv, data) = (field("salt")?, field("iv")?, field("data")?);
    let iterations = match &b["iterations"] {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).and_then(NonZeroU32::new).ok_or_else(damaged)?,
        _ => NonZeroU32::new(PBKDF2_ITERATIONS).expect("non-zero"),
    };
    let mut key = [0u8; 32];
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, iterations, &salt, passphrase.as_bytes(), &mut key);
    let nonce: [u8; 12] = iv.try_into().map_err(|_| damaged())?;
    let plain = Aes256Gcm::new(&key.into()).decrypt(&nonce.into(), data.as_slice()).map_err(|_| damaged())?;
    Ok(String::from_utf8_lossy(&plain).into_owned())
}
