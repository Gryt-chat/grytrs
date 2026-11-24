//! `pairing-envelope.ts` from `@gryt/crypto`: what the approving device seals to the new one on
//! Approve. The seed, stored keys, the account, the servers, the pins and the history key, as
//! JSON under 256 KiB. The decoder builds everything fresh, so nothing unchecked gets written.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde_json::{json, Map, Value};

use crate::history_chunks::{self, Manifest};

pub const VERSION: u64 = 1;
pub const MAX_BYTES: usize = 256 * 1024;
const KEY_BYTES: usize = 32;

/// Which Keycloak N signs in with, and which account it has to end up as. Absent for a guest.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub issuer: String,
    pub client_id: String,
    pub identity_url: String,
    pub sub: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    pub host: String,
    pub name: String,
    /// From A's server pins. N derives its guest key under this, never its own guess.
    pub scope: String,
    pub nickname: Option<String>,
    pub scheme: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct History {
    pub key: Vec<u8>,
    pub manifest: Manifest,
    /// Which of `servers` holds the chunks, and under what id. Absent from older senders.
    pub host: Option<String>,
    pub transfer: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Envelope {
    pub seed: [u8; 32],
    /// Stored keys the seed can't derive, as `{scope, host?, privateJwk, publicJwk}`.
    pub keys: Vec<Value>,
    pub account: Option<Account>,
    pub servers: Vec<Server>,
    /// By scope, then member id, each `PeerPin` plus `seenOnMls`, rebuilt from checked fields.
    pub pins: BTreeMap<String, BTreeMap<String, Value>>,
    pub history: Option<History>,
    /// A's device name, for "linked from".
    pub from: String,
}

fn refuse<T>(field: &str) -> Result<T, String> {
    Err(format!("The pairing envelope's {field} isn't valid."))
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

fn time(v: &Value) -> bool {
    v.as_f64().is_some_and(|f| f.is_finite() && f >= 0.0)
}

/// `base64UrlDecode`, then exactly `len` bytes, or any non-empty length for None.
fn bytes_of(v: &Value, len: Option<usize>, field: &str) -> Result<Vec<u8>, String> {
    let Some(s) = v.as_str() else { return refuse(field) };
    let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')) else { return refuse(field) };
    match len {
        Some(n) if bytes.len() != n => refuse(field),
        None if bytes.is_empty() => refuse(field),
        _ => Ok(bytes),
    }
}

/// `https://host...`, or `http` on this machine only. N signs in wherever this points.
fn secure_url(v: &Value) -> Option<&str> {
    let s = v.as_str()?;
    let lower = s.to_lowercase();
    let (authority_and_path, local) = match (lower.strip_prefix("https://"), lower.strip_prefix("http://")) {
        (Some(r), _) => (r, false),
        (None, Some(r)) => (r, true),
        _ => return None,
    };
    let (authority, path) = authority_and_path.split_once('/').map_or((authority_and_path, None), |(a, p)| (a, Some(p)));
    if authority.is_empty() || authority.chars().any(char::is_whitespace) || path.is_some_and(|p| p.chars().any(char::is_whitespace)) {
        return None;
    }
    if local {
        let (host, port) = authority.split_once(':').map_or((authority, None), |(h, p)| (h, Some(p)));
        if !(host == "localhost" || host == "127.0.0.1") || port.is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
    }
    Some(s)
}

fn jwk(v: &Value, private: bool) -> bool {
    let fields: &[&str] = if private { &["kty", "crv", "x", "y", "d"] } else { &["kty", "crv", "x", "y"] };
    v.is_object() && fields.iter().all(|f| text(&v[*f]).is_some())
}

/// `isIdentityBackupEntry`, rebuilt with only its own fields.
fn read_key(v: &Value) -> Option<Value> {
    let scope = text(&v["scope"])?;
    let host = match v.get("host") {
        None => None,
        Some(Value::String(h)) => Some(h.clone()),
        _ => return None,
    };
    if !jwk(&v["privateJwk"], true) || !jwk(&v["publicJwk"], false) {
        return None;
    }
    let mut out = Map::new();
    out.insert("scope".into(), json!(scope));
    if let Some(h) = host {
        out.insert("host".into(), json!(h));
    }
    out.insert("privateJwk".into(), v["privateJwk"].clone());
    out.insert("publicJwk".into(), v["publicJwk"].clone());
    Some(Value::Object(out))
}

/// A plain map, with no key that could reach a prototype when somebody copies it later.
fn entries<'a>(v: &'a Value, field: &str) -> Result<&'a Map<String, Value>, String> {
    match v.as_object() {
        Some(m) if !m.keys().any(|k| k.is_empty() || k == "__proto__") => Ok(m),
        _ => refuse(field),
    }
}

fn read_pin(v: &Value) -> Result<Value, String> {
    if !v.is_object() || text(&v["thumbprint"]).is_none() || !time(&v["firstSeenAt"]) || !time(&v["lastSeenAt"]) {
        return refuse("pins");
    }
    bytes_of(&v["dmPublicKey"], Some(KEY_BYTES), "pins")?;
    let mut pin = Map::new();
    for k in ["thumbprint", "dmPublicKey", "firstSeenAt", "lastSeenAt"] {
        pin.insert(k.into(), v[k].clone());
    }
    if let Some(p) = v.get("personPublicKey") {
        bytes_of(p, None, "pins")?;
        pin.insert("personPublicKey".into(), p.clone());
    }
    if let Some(c) = v.get("comparedAt") {
        if !time(c) {
            return refuse("pins");
        }
        pin.insert("comparedAt".into(), c.clone());
    }
    if let Some(s) = v.get("seenOnMls") {
        if !s.is_boolean() {
            return refuse("pins");
        }
        pin.insert("seenOnMls".into(), s.clone());
    }
    Ok(Value::Object(pin))
}

fn read_server(v: &Value) -> Result<Server, String> {
    let (Some(host), Some(name), Some(scope)) = (text(&v["host"]), v["name"].as_str(), text(&v["scope"])) else { return refuse("servers") };
    let nickname = match v.get("nickname") {
        None => None,
        Some(Value::String(n)) => Some(n.clone()),
        _ => return refuse("servers"),
    };
    let scheme = match v.get("scheme") {
        None => None,
        Some(Value::String(s)) if s == "http" || s == "https" => Some(s.clone()),
        _ => return refuse("servers"),
    };
    Ok(Server { host: host.into(), name: name.into(), scope: scope.into(), nickname, scheme })
}

fn read_account(v: &Value) -> Result<Account, String> {
    match (secure_url(&v["issuer"]), secure_url(&v["identityUrl"]), text(&v["clientId"]), text(&v["sub"]), text(&v["username"])) {
        (Some(issuer), Some(identity_url), Some(client_id), Some(sub), Some(username)) if v.is_object() => {
            Ok(Account { issuer: issuer.into(), client_id: client_id.into(), identity_url: identity_url.into(), sub: sub.into(), username: username.into() })
        }
        _ => refuse("account"),
    }
}

fn transfer_ok(t: &str) -> bool {
    (22..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The envelope from its bytes, or an error. Unknown fields are dropped.
pub fn decode(bytes: &[u8]) -> Result<Envelope, String> {
    if bytes.len() > MAX_BYTES {
        return refuse("size");
    }
    let Ok(raw) = std::str::from_utf8(bytes).map_err(|_| ()).and_then(|t| serde_json::from_str::<Value>(t).map_err(|_| ())) else { return refuse("encoding") };
    if !raw.is_object() {
        return refuse("encoding");
    }
    match raw.get("v").and_then(Value::as_f64) {
        Some(v) if v > VERSION as f64 => return Err("This device was linked from a newer version of Gryt. Update this one first.".into()),
        Some(v) if v == VERSION as f64 => {}
        _ => return refuse("version"),
    }
    let seed: [u8; 32] = bytes_of(&raw["seed"], Some(KEY_BYTES), "seed")?.try_into().map_err(|_| "seed")?;
    if seed.iter().all(|b| *b == seed[0]) {
        return refuse("seed");
    }
    let Some(keys) = raw["keys"].as_array().and_then(|k| k.iter().map(read_key).collect::<Option<Vec<_>>>()) else { return refuse("keys") };
    let Some(servers) = raw["servers"].as_array() else { return refuse("servers") };
    let servers = servers.iter().map(read_server).collect::<Result<Vec<_>, _>>()?;
    let mut pins = BTreeMap::new();
    for (scope, members) in entries(&raw["pins"], "pins")? {
        let mut by_member = BTreeMap::new();
        for (member, pin) in entries(members, "pins")? {
            by_member.insert(member.clone(), read_pin(pin)?);
        }
        pins.insert(scope.clone(), by_member);
    }
    let Some(from) = raw["from"].as_str() else { return refuse("from") };
    let account = raw.get("account").map(read_account).transpose()?;
    let history = match raw.get("history") {
        None => None,
        Some(h) if h.is_object() => {
            let manifest = history_chunks::parse_manifest(&h["manifest"]).or_else(|_| refuse("history"))?;
            let key = bytes_of(&h["key"], Some(KEY_BYTES), "history")?;
            let (host, transfer) = match (h.get("host"), h.get("transfer")) {
                (None, None) => (None, None),
                (Some(Value::String(host)), Some(Value::String(t))) if servers.iter().any(|s| &s.host == host) && transfer_ok(t) => (Some(host.clone()), Some(t.clone())),
                // Only a server handed over in this same envelope, so N never fetches from anywhere else.
                _ => return refuse("history"),
            };
            Some(History { key, manifest, host, transfer })
        }
        Some(_) => return refuse("history"),
    };
    Ok(Envelope { seed, keys, account, servers, pins, history, from: from.into() })
}

fn to_json(e: &Envelope) -> Value {
    let mut out = Map::new();
    out.insert("v".into(), json!(VERSION));
    out.insert("seed".into(), json!(b64(&e.seed)));
    out.insert("keys".into(), json!(e.keys));
    if let Some(a) = &e.account {
        out.insert("account".into(), json!({ "issuer": a.issuer, "clientId": a.client_id, "identityUrl": a.identity_url, "sub": a.sub, "username": a.username }));
    }
    let servers: Vec<Value> = e.servers.iter().map(|s| {
        let mut m = Map::new();
        m.insert("host".into(), json!(s.host));
        m.insert("name".into(), json!(s.name));
        m.insert("scope".into(), json!(s.scope));
        if let Some(n) = &s.nickname {
            m.insert("nickname".into(), json!(n));
        }
        if let Some(sc) = &s.scheme {
            m.insert("scheme".into(), json!(sc));
        }
        Value::Object(m)
    }).collect();
    out.insert("servers".into(), Value::Array(servers));
    out.insert("pins".into(), json!(e.pins));
    if let Some(h) = &e.history {
        let mut m = Map::new();
        m.insert("key".into(), json!(b64(&h.key)));
        m.insert("manifest".into(), h.manifest.to_json());
        if let (Some(host), Some(t)) = (&h.host, &h.transfer) {
            m.insert("host".into(), json!(host));
            m.insert("transfer".into(), json!(t));
        }
        out.insert("history".into(), Value::Object(m));
    }
    out.insert("from".into(), json!(e.from));
    Value::Object(out)
}

/// Written from what the decoder accepts, so it never sends what N would refuse.
pub fn encode(e: &Envelope) -> Result<Vec<u8>, String> {
    let first = serde_json::to_vec(&to_json(e)).map_err(|e| e.to_string())?;
    serde_json::to_vec(&to_json(&decode(&first)?)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_as_grytss_does() {
        let f: Value = serde_json::from_str(include_str!("../tests/pairing_envelope_fixtures.json")).unwrap();
        let good = decode(f["good"].as_str().unwrap().as_bytes()).unwrap();
        assert_eq!(good.from, "Wren's Mac");
        assert_eq!(good.account.as_ref().unwrap().username, "wren");
        assert_eq!(good.history.as_ref().unwrap().manifest.chunks.len(), 1);
        for c in f["cases"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let got = decode(c["text"].as_str().unwrap().as_bytes());
            assert_eq!(got.is_ok(), c["ok"].as_bool().unwrap(), "{name}: {got:?}");
            match got {
                Ok(e) => {
                    let back: Value = serde_json::from_slice(&encode(&e).unwrap()).unwrap();
                    assert_eq!(back, c["back"], "{name}");
                }
                Err(err) => assert_eq!(err, c["error"].as_str().unwrap(), "{name}"),
            }
        }
        assert!(decode(&vec![b' '; MAX_BYTES + 1]).is_err());
    }
}
