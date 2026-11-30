use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::identity::{CaKey, bundled_ca_keys};
use super::jws::{self, Claims};

const MAX_AGE: Duration = Duration::from_secs(600);
const COOLDOWN: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY: usize = 1 << 20;

#[derive(Debug, Clone)]
pub struct RemoteKey {
    pub kid: Option<String>,
    pub jwk: Claims,
}

#[derive(Default)]
struct Set {
    keys: Option<(Instant, Vec<RemoteKey>)>,
    reloads: u64,
    last_error: Option<String>,
}

type Shared = Arc<(Mutex<Set>, tokio::sync::Mutex<()>)>;

fn set_for(issuer: &str) -> Shared {
    static S: OnceLock<Mutex<HashMap<String, Shared>>> = OnceLock::new();
    S.get_or_init(Mutex::default).lock().unwrap().entry(issuer.into()).or_default().clone()
}

fn usable(body: &str) -> Result<Vec<RemoteKey>, String> {
    // Node's fetch drops up to two leading BOMs: undici strips one, then TextDecoder another.
    let body = (0..2).fold(body, |b, _| b.strip_prefix('\u{feff}').unwrap_or(b));
    let parsed: Value = serde_json::from_str(body).or_else(|_| serde_json::from_str(&crate::discord::rest::lone_to_fffd(body))).map_err(|_| "Failed to parse the JSON Web Key Set HTTP response as JSON")?;
    let keys = parsed.get("keys").and_then(Value::as_array).filter(|k| parsed.is_object() && k.iter().all(Value::is_object));
    let Some(keys) = keys else { return Err("JSON Web Key Set malformed".into()) };
    let ok = |k: &Claims| {
        let ops = k.get("key_ops").map(|o| {
            o.as_array().is_some_and(|a| {
                a.iter().enumerate().all(|(i, v)| v.is_string() && a.iter().position(|w| w == v) == Some(i)) && a.iter().any(|v| v == "verify")
            })
        });
        k.get("ext").is_none_or(Value::is_boolean)
            && ops.unwrap_or(true)
            && k.get("kty").and_then(Value::as_str) == Some("EC")
            && k.get("alg").is_none_or(|a| a == "ES256")
            && k.get("use").is_none_or(|u| u == "sig")
            && k.get("crv").and_then(Value::as_str) == Some("P-256")
    };
    Ok(keys
        .iter()
        .filter_map(Value::as_object)
        .filter(|k| ok(k))
        .map(|k| RemoteKey { kid: k.get("kid").and_then(Value::as_str).map(String::from), jwk: k.clone() })
        .collect())
}

pub fn matching<'a>(keys: &'a [RemoteKey], kid: Option<&Value>) -> Vec<&'a RemoteKey> {
    keys.iter().filter(|k| kid.is_none_or(|v| v.as_str().is_some_and(|s| k.kid.as_deref() == Some(s)))).collect()
}

async fn fetch(issuer: &str) -> Result<Vec<RemoteKey>, String> {
    let url = format!("{issuer}/.well-known/jwks.json");
    match crate::fetch::get_capped(&url, &[("accept", "application/json, application/jwk-set+json")], TIMEOUT, MAX_BODY).await {
        Ok(r) if r.status == 200 => usable(&r.body),
        Ok(_) => Err("Expected 200 OK from the JSON Web Key Set HTTP response".into()),
        Err(e) => Err(e),
    }
}

async fn reload(issuer: &str, set: &Shared, seen: u64) -> Result<(), String> {
    let _fetching = set.1.lock().await;
    {
        let s = set.0.lock().unwrap();
        if s.reloads != seen {
            return s.last_error.clone().map_or(Ok(()), Err);
        }
    }
    let got = fetch(issuer).await;
    let mut s = set.0.lock().unwrap();
    s.reloads += 1;
    match got {
        Ok(keys) => {
            s.keys = Some((Instant::now(), keys));
            s.last_error = None;
            Ok(())
        }
        Err(e) => {
            s.last_error = Some(e.clone());
            Err(e)
        }
    }
}

fn snapshot(set: &Shared, max_age: Duration) -> (Option<Vec<RemoteKey>>, bool, u64) {
    let s = set.0.lock().unwrap();
    let fresh = s.keys.as_ref().is_some_and(|(at, _)| at.elapsed() < max_age);
    (s.keys.as_ref().map(|(_, k)| k.clone()), fresh, s.reloads)
}

pub fn import(key: &RemoteKey) -> Result<p256::ecdsa::VerifyingKey, String> {
    if key.jwk.contains_key("d") {
        return Err("JSON Web Key Set members must be public keys".into());
    }
    if key.jwk.get("key_ops").and_then(Value::as_array).is_some_and(|ops| ops.len() > 1) {
        return Err("Unsupported key usage for ECDSA key".into());
    }
    jws::import_p256(&key.jwk)
}

pub async fn prepare(trusted: &[String], cert: &str) -> Option<Result<Vec<RemoteKey>, String>> {
    let claims = jws::decode(cert).ok()?;
    let iss = claims.get("iss")?.as_str()?.trim_end_matches('/').trim();
    let issuer = trusted.iter().map(|t| t.trim_end_matches('/').trim()).find(|t| *t == iss)?.to_string();
    let header = jws::es256_header(cert).ok()?;
    let kid = header.get("kid");
    if bundled_ca_keys().iter().any(|k: &CaKey| k.issuer == issuer && kid.is_none_or(|v| v.as_str() == Some(&k.kid))) {
        return None;
    }
    let set = set_for(&issuer);
    let (mut keys, fresh, seen) = snapshot(&set, MAX_AGE);
    if !fresh {
        if let Err(e) = reload(&issuer, &set, seen).await {
            return Some(Err(e));
        }
        keys = snapshot(&set, MAX_AGE).0;
    }
    let mut keys = keys.unwrap_or_default();
    let (_, cooling, seen) = snapshot(&set, COOLDOWN);
    if matching(&keys, kid).is_empty() && !cooling {
        if let Err(e) = reload(&issuer, &set, seen).await {
            return Some(Err(e));
        }
        keys = snapshot(&set, MAX_AGE).0.unwrap_or_default();
    }
    Some(Ok(keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_jose_would_use_for_es256() {
        let set = r#"{"keys":[
            {"kty":"EC","crv":"P-256","kid":"a","x":"x","y":"y"},
            {"kty":"EC","crv":"P-256","kid":"b","use":"enc","x":"x","y":"y"},
            {"kty":"EC","crv":"P-384","kid":"c","x":"x","y":"y"},
            {"kty":"EC","crv":"P-256","kid":"d","alg":"ES384","x":"x","y":"y"},
            {"kty":"EC","crv":"P-256","kid":"e","key_ops":["verify","verify"],"x":"x","y":"y"},
            {"kty":"EC","crv":"P-256","x":"x","y":"y","key_ops":["verify"],"ext":true},
            {"kty":"RSA","kid":"f"}]}"#;
        let keys = usable(set).unwrap();
        assert_eq!(keys.iter().map(|k| k.kid.as_deref()).collect::<Vec<_>>(), [Some("a"), None]);
        assert_eq!(matching(&keys, Some(&"a".into())).len(), 1);
        assert_eq!(matching(&keys, None).len(), 2);
        assert!(matching(&keys, Some(&5.into())).is_empty());
        assert!(usable(r#"{"keys":[1]}"#).is_err());
        assert!(usable("[]").is_err());
        assert!(usable("\u{feff}\u{feff}{\"keys\":[]}").is_ok());
        assert!(usable("\u{feff}\u{feff}\u{feff}{\"keys\":[]}").is_err());
        assert!(usable(r#"{"keys":[],"note":"\ud800"}"#).is_ok());
        let key = |extra: Value| {
            let mut jwk = serde_json::json!({"kty":"EC","crv":"P-256","x":"6Gr3PcpdiUbD0UQbB4xXlJ0DaKYUTelOs7tTEiDe0a8","y":"Jfh6Qe_aPLv0YozJgKfgeQ9NQw5UQ7sd9RdQ6fz3Uis"});
            jwk.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            import(&RemoteKey { kid: None, jwk: jwk.as_object().unwrap().clone() })
        };
        assert!(key(serde_json::json!({"key_ops":["verify"]})).is_ok());
        assert!(key(serde_json::json!({"key_ops":["verify","sign"]})).is_err());
        assert!(key(serde_json::json!({"d":""})).is_err());
    }

    #[tokio::test]
    #[ignore = "needs the fake CA from scripts/server-parity/jwks-parity.cjs"]
    async fn jwks_steps() {
        let steps: Value = serde_json::from_str(&std::fs::read_to_string(std::env::var("GRYT_JWKS_STEPS").unwrap()).unwrap()).unwrap();
        let control = steps["control"].as_str().unwrap().to_string();
        let trusted: Vec<String> = serde_json::from_value(steps["trusted"].clone()).unwrap();
        let call = |what: &str, issuer: &str, body: String| {
            let url = format!("{control}/{what}?side=rust&issuer={issuer}");
            async move {
                let r = crate::fetch::post(&url, &[], &body, Duration::from_secs(5)).await.unwrap();
                serde_json::from_str::<Value>(&r.body).unwrap()["hits"].clone()
            }
        };
        let mut out = vec![];
        for s in steps["steps"].as_array().unwrap() {
            let issuer = s["issuer"].as_str().unwrap();
            if !s["ca"].is_null() {
                call("_mode", issuer, s["ca"].to_string()).await;
            }
            tokio::time::sleep(Duration::from_millis(s["wait"].as_u64().unwrap())).await;
            let runs: Vec<_> = s["certs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    let (trusted, cert) = (trusted.clone(), c.as_str().unwrap().to_string());
                    tokio::spawn(async move {
                        let remote = prepare(&trusted, &cert).await;
                        let v = super::super::identity::Verifier { trusted_issuers: trusted, ca_keys: bundled_ca_keys(), remote };
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
                        match v.verify_certificate(&cert, now) {
                            Ok(c) => format!("ok:{}", c.gryt_user_id),
                            Err(e) => format!("refused: {}", e.message),
                        }
                    })
                })
                .collect();
            let mut verdicts = vec![];
            for r in runs {
                verdicts.push(r.await.unwrap());
            }
            out.push(serde_json::json!({ "name": s["name"], "verdicts": verdicts, "hits": call("_hits", issuer, "null".into()).await }));
        }
        println!("{}", Value::from(out));
    }
}
