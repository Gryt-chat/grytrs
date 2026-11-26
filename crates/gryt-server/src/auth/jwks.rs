//! jose's `createRemoteJWKSet` for a CA the bundled keys don't cover: `<issuer>/.well-known/jwks.json`,
//! cached 10 minutes, one fetch at a time per issuer, and again at most every 30 seconds.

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

/// A member `isUsableJWK` keeps for ES256, whatever the token's `kid`.
#[derive(Debug, Clone)]
pub struct RemoteKey {
    pub kid: Option<String>,
    pub jwk: Claims,
}

/// The last fetch per issuer, failed ones too, so a CA that's down is asked every 30 s at most.
type Fetched = (Instant, Result<Vec<RemoteKey>, String>);

fn cache() -> &'static Mutex<HashMap<String, Fetched>> {
    static C: OnceLock<Mutex<HashMap<String, Fetched>>> = OnceLock::new();
    C.get_or_init(Mutex::default)
}

/// Held across a fetch, so a burst of joins shares one, as jose's pending fetch does.
fn in_flight(issuer: &str) -> Arc<tokio::sync::Mutex<()>> {
    static L: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    L.get_or_init(Mutex::default).lock().unwrap().entry(issuer.into()).or_default().clone()
}

/// `isJwkSet`, then `isUsableJWK` without the `kid` half.
fn usable(body: &str) -> Result<Vec<RemoteKey>, String> {
    let parsed: Value = serde_json::from_str(body).map_err(|_| "Failed to parse the JSON Web Key Set HTTP response as JSON")?;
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

/// Which keys a token with this `kid` could be checked against.
pub fn matching<'a>(keys: &'a [RemoteKey], kid: Option<&Value>) -> Vec<&'a RemoteKey> {
    keys.iter().filter(|k| kid.is_none_or(|v| v.as_str().is_some_and(|s| k.kid.as_deref() == Some(s)))).collect()
}

async fn fetch(issuer: &str) -> Result<Vec<RemoteKey>, String> {
    let url = format!("{issuer}/.well-known/jwks.json");
    let got = match crate::fetch::get_capped(&url, &[("accept", "application/json, application/jwk-set+json")], TIMEOUT, MAX_BODY).await {
        Ok(r) if r.status == 200 => usable(&r.body),
        Ok(_) => Err("Expected 200 OK from the JSON Web Key Set HTTP response".into()),
        Err(e) => Err(e),
    };
    cache().lock().unwrap().insert(issuer.into(), (Instant::now(), got.clone()));
    got
}

/// Run before `server:verify`: the fetched set when the bundled keys can't check this certificate,
/// None when they can or it isn't a CA's. Err is the fetch failing, which rejects the certificate.
pub async fn prepare(trusted: &[String], cert: &str) -> Option<Result<Vec<RemoteKey>, String>> {
    let claims = jws::decode(cert).ok()?;
    let iss = claims.get("iss")?.as_str()?.trim_end_matches('/').trim();
    let issuer = trusted.iter().map(|t| t.trim_end_matches('/').trim()).find(|t| *t == iss)?.to_string();
    let header = jws::es256_header(cert).ok()?;
    let kid = header.get("kid");
    if bundled_ca_keys().iter().any(|k: &CaKey| k.issuer == issuer && kid.is_none_or(|v| v.as_str() == Some(&k.kid))) {
        return None;
    }
    let lock = in_flight(&issuer);
    let _held = lock.lock().await;
    let last = cache().lock().unwrap().get(&issuer).cloned();
    let keys = match last {
        Some((at, Err(e))) if at.elapsed() < COOLDOWN => return Some(Err(e)),
        Some((at, Ok(keys))) if at.elapsed() < MAX_AGE => {
            if matching(&keys, kid).is_empty() && at.elapsed() >= COOLDOWN {
                return Some(fetch(&issuer).await);
            }
            keys
        }
        _ => return Some(fetch(&issuer).await),
    };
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
    }
}
