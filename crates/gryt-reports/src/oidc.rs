use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use gryt_core::http;
use rand_core::{OsRng, RngCore};
use ring::{hmac, signature};
use sha2::{Digest, Sha256};
use url::Url;

use crate::admin::{js_to_string, truthy};
use crate::auth::jose_b64;
use crate::config::trimmed;
use crate::http::HttpError;
use crate::json::{self, Obj, Value};

const CAP: usize = 1 << 20;
const JWKS_TIMEOUT: Duration = Duration::from_secs(5);
const JWKS_COOLDOWN: Duration = Duration::from_secs(30);
const JWKS_MAX_AGE: Duration = Duration::from_secs(600);

pub struct OidcConfig {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub bootstrap: Option<String>,
    pub session_secret: String,
    pub session_max_age_sec: i64,
}

impl OidcConfig {
    pub fn from_env(public_url: Option<&str>) -> Result<Option<OidcConfig>, String> {
        let Some(issuer) = trimmed("REPORTS_OIDC_ISSUER") else { return Ok(None) };
        let (Some(client_id), Some(client_secret)) = (trimmed("REPORTS_OIDC_CLIENT_ID"), trimmed("REPORTS_OIDC_CLIENT_SECRET")) else {
            return Err("REPORTS_OIDC_ISSUER is set, so sign-in is on, but REPORTS_OIDC_CLIENT_ID or REPORTS_OIDC_CLIENT_SECRET is empty.".into());
        };
        let redirect_uri = trimmed("REPORTS_OIDC_REDIRECT_URI").or_else(|| public_url.map(|u| format!("{u}/admin/callback"))).unwrap_or_default();
        if redirect_uri.is_empty() {
            return Err("OIDC needs somewhere to come back to. Set REPORTS_PUBLIC_URL, or REPORTS_OIDC_REDIRECT_URI if the inbox is not on that host.".into());
        }
        let session_secret = trimmed("REPORTS_SESSION_SECRET").unwrap_or_else(|| client_secret.clone());
        if session_secret == client_secret {
            eprintln!("[oidc] No REPORTS_SESSION_SECRET, so sessions are signed with the client secret. Works, but rotating that secret signs everybody out.");
        }
        Ok(Some(OidcConfig { issuer, client_id, client_secret, redirect_uri, bootstrap: trimmed("REPORTS_BOOTSTRAP_ADMIN"), session_secret, session_max_age_sec: 12 * 60 * 60 }))
    }

    pub fn secure(&self) -> bool {
        self.redirect_uri.starts_with("https://")
    }
}

#[derive(Clone)]
struct Endpoints {
    authorization: String,
    token: String,
    jwks: String,
    end_session: Option<String>,
}

#[derive(Default)]
pub struct Runtime {
    endpoints: Mutex<Option<Endpoints>>,
    jwks: Mutex<Option<(Vec<Obj>, Instant)>>,
}

pub struct LoginStart {
    pub url: String,
    pub state: String,
    pub verifier: String,
}

pub struct Person {
    pub subject: String,
    pub name: String,
    pub email: Option<String>,
}

pub struct Session {
    pub subject: String,
    pub name: String,
}

fn internal<E>(_: E) -> HttpError {
    HttpError::internal()
}

fn parse_text(bytes: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(bytes);
    json::parse(&json::u(text.strip_prefix('\u{feff}').unwrap_or(&text)))
}

fn parse_strict(bytes: &[u8]) -> Option<Value> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf][..]).unwrap_or(bytes);
    json::parse(&json::u(std::str::from_utf8(bytes).ok()?))
}

fn str_of(o: &Obj, key: &str) -> Option<String> {
    match o.get(key) {
        Some(Value::Str(s)) => Some(json::utf8(s)),
        _ => None,
    }
}

fn is_str(v: Option<&Value>, want: &str) -> bool {
    matches!(v, Some(Value::Str(s)) if *s == json::u(want))
}

pub(crate) fn set_pair(pairs: &mut Vec<(String, String)>, key: &str, value: &str) {
    match pairs.iter().position(|(k, _)| k == key) {
        Some(i) => {
            pairs[i].1 = value.into();
            let mut seen = false;
            pairs.retain(|(k, _)| k != key || !std::mem::replace(&mut seen, true));
        }
        None => pairs.push((key.into(), value.into())),
    }
}

fn set_param(url: &mut Url, key: &str, value: &str) {
    let mut pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    set_pair(&mut pairs, key, value);
    url.query_pairs_mut().clear().extend_pairs(pairs);
}

fn random_b64(n: usize) -> String {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    B64.encode(b)
}

fn sign(secret: &str, body: &str) -> String {
    B64.encode(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()), body.as_bytes()).as_ref())
}

pub fn sign_session(cfg: &OidcConfig, person: &Person, now_ms: i64) -> String {
    let mut payload = Obj::default();
    payload.set(json::u("sub"), json::s(&person.subject));
    payload.set(json::u("name"), json::s(&person.name));
    payload.set(json::u("exp"), Value::Num((now_ms.div_euclid(1000) + cfg.session_max_age_sec) as f64));
    let body = B64.encode(json::stringify(&Value::Obj(payload)));
    format!("{body}.{}", sign(&cfg.session_secret, &body))
}

pub fn read_session(cfg: &OidcConfig, cookie: &str, now_ms: i64) -> Option<Session> {
    let mut parts = cookie.split('.');
    let (body, signature) = (parts.next().filter(|p| !p.is_empty())?, parts.next().filter(|p| !p.is_empty())?);
    let expected = sign(&cfg.session_secret, body);
    if signature.len() != expected.len() || signature.bytes().zip(expected.bytes()).fold(0, |acc, (a, b)| acc | (a ^ b)) != 0 {
        return None;
    }
    let payload = json::into_obj(parse_text(&B64.decode(body).ok()?)?)?;
    let sub = str_of(&payload, "sub").filter(|s| !s.is_empty())?;
    let exp = match payload.get("exp") {
        Some(Value::Num(n)) if *n != 0.0 && !n.is_nan() => *n,
        _ => return None,
    };
    if exp * 1000.0 < now_ms as f64 {
        return None;
    }
    Some(Session { name: str_of(&payload, "name").unwrap_or_else(|| sub.clone()), subject: sub })
}

fn post_logout_target(redirect_uri: &str) -> Result<String, HttpError> {
    Url::parse(redirect_uri).and_then(|u| u.join("/admin/login")).map(String::from).map_err(internal)
}

impl Runtime {
    async fn discover(&self, cfg: &OidcConfig) -> Result<Endpoints, HttpError> {
        if let Some(e) = self.endpoints.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Ok(e);
        }
        let url = format!("{}/.well-known/openid-configuration", cfg.issuer.strip_suffix('/').unwrap_or(&cfg.issuer));
        let res = http::get_following(&url, CAP).await.map_err(internal)?;
        if !(200..300).contains(&res.status) {
            return Err(HttpError::new(503, "oidc_unreachable", &format!("Could not read {url}: {}", res.status)));
        }
        let doc = parse_text(&res.body).ok_or_else(HttpError::internal)?;
        if doc == Value::Null {
            return Err(HttpError::internal());
        }
        let doc = json::into_obj(doc).unwrap_or_default();
        let endpoint = |key: &str| match doc.get(key) {
            Some(Value::Str(s)) if !s.is_empty() => Ok(Some(json::utf8(s))),
            v if !truthy(v) => Ok(None),
            _ => Err(HttpError::internal()),
        };
        let (Some(authorization), Some(token), Some(jwks)) = (endpoint("authorization_endpoint")?, endpoint("token_endpoint")?, endpoint("jwks_uri")?) else {
            return Err(HttpError::new(503, "oidc_unreachable", &format!("{url} is missing endpoints")));
        };
        let found = Endpoints { authorization, token, jwks, end_session: str_of(&doc, "end_session_endpoint").filter(|s| !s.is_empty()) };
        *self.endpoints.lock().unwrap_or_else(|e| e.into_inner()) = Some(found.clone());
        eprintln!("[oidc] Realm {} ready", cfg.issuer);
        Ok(found)
    }

    pub async fn start_login(&self, cfg: &OidcConfig) -> Result<LoginStart, HttpError> {
        let endpoints = self.discover(cfg).await?;
        let state = random_b64(16);
        let verifier = random_b64(32);
        let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(&endpoints.authorization).map_err(internal)?;
        for (k, v) in [
            ("client_id", cfg.client_id.as_str()),
            ("redirect_uri", &cfg.redirect_uri),
            ("response_type", "code"),
            ("scope", "openid profile email"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ] {
            set_param(&mut url, k, v);
        }
        Ok(LoginStart { url: url.into(), state, verifier })
    }

    pub async fn end_session(&self, cfg: &OidcConfig) -> Option<String> {
        let found = async {
            let Some(endpoint) = self.discover(cfg).await?.end_session else { return Ok(None) };
            let mut url = Url::parse(&endpoint).map_err(internal)?;
            set_param(&mut url, "client_id", &cfg.client_id);
            set_param(&mut url, "post_logout_redirect_uri", &post_logout_target(&cfg.redirect_uri)?);
            Ok::<_, HttpError>(Some(String::from(url)))
        };
        found.await.unwrap_or_else(|e| {
            eprintln!("[oidc] Could not read the logout endpoint: {}", e.message);
            None
        })
    }

    pub async fn complete_login(&self, cfg: &OidcConfig, code: &str, verifier: &str) -> Result<Person, HttpError> {
        let endpoints = self.discover(cfg).await?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &cfg.redirect_uri), ("client_id", &cfg.client_id), ("client_secret", &cfg.client_secret), ("code_verifier", verifier)])
            .finish();
        let body = http::Body { content_type: "application/x-www-form-urlencoded", bytes: form.as_bytes() };
        let res = http::send("POST", &endpoints.token, CAP, None, Some(&body)).await.map_err(internal)?;
        if !(200..300).contains(&res.status) {
            return Err(HttpError::new(401, "oidc_exchange_failed", &format!("The realm refused the code ({})", res.status)));
        }
        let tokens = parse_text(&res.body).ok_or_else(HttpError::internal)?;
        let id_token = match &tokens {
            Value::Null => return Err(HttpError::internal()),
            Value::Obj(o) => o.get("id_token").cloned().filter(|v| truthy(Some(v))),
            _ => None,
        };
        let Some(id_token) = id_token else { return Err(HttpError::new(401, "oidc_exchange_failed", "No id token came back")) };
        let Value::Str(ref id_token) = id_token else { return Err(HttpError::internal()) };
        let payload = self.verify(cfg, &endpoints, &json::utf8(id_token)).await?;

        let sub = payload.get("sub");
        let one = |v: Option<&Value>| match v {
            None => Ok("undefined".to_string()),
            Some(Value::Null) => Ok("null".to_string()),
            Some(v) => js_to_string(v),
        };
        let nullish = |k: &str| payload.get(k).filter(|v| **v != Value::Null);
        let email = nullish("email");
        Ok(Person {
            subject: one(sub)?,
            name: one(nullish("preferred_username").or(email).or(sub))?,
            email: if payload.get("email_verified") == Some(&Value::Bool(true)) && truthy(payload.get("email")) { Some(one(payload.get("email"))?) } else { None },
        })
    }

    async fn reload_jwks(&self, url: &str) -> Result<(), HttpError> {
        let res = tokio::time::timeout(JWKS_TIMEOUT, http::get(url, CAP)).await.map_err(internal)?.map_err(internal)?;
        if res.status != 200 {
            return Err(HttpError::internal());
        }
        let set = json::into_obj(parse_text(&res.body).ok_or_else(HttpError::internal)?).ok_or_else(HttpError::internal)?;
        let Some(Value::Arr(keys)) = set.get("keys") else { return Err(HttpError::internal()) };
        let keys: Vec<Obj> = keys.iter().map(|k| if let Value::Obj(o) = k { Some(o.clone()) } else { None }).collect::<Option<_>>().ok_or_else(HttpError::internal)?;
        *self.jwks.lock().unwrap_or_else(|e| e.into_inner()) = Some((keys, Instant::now()));
        Ok(())
    }

    async fn pick_key(&self, url: &str, alg: &str, kid: Option<&Value>) -> Result<Obj, HttpError> {
        let age = || self.jwks.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, at)| at.elapsed());
        if age().is_none_or(|a| a >= JWKS_MAX_AGE) {
            self.reload_jwks(url).await?;
        }
        let matching = || -> Vec<Obj> { self.jwks.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(keys, _)| keys.iter().filter(|k| usable(k, alg, kid)).cloned().collect()).unwrap_or_default() };
        let mut found = matching();
        if found.is_empty() && age().is_none_or(|a| a >= JWKS_COOLDOWN) {
            self.reload_jwks(url).await?;
            found = matching();
        }
        match found.len() {
            1 => Ok(found.remove(0)),
            _ => Err(HttpError::internal()),
        }
    }

    async fn verify(&self, cfg: &OidcConfig, endpoints: &Endpoints, jwt: &str) -> Result<Obj, HttpError> {
        let parts: Vec<&str> = jwt.split('.').collect();
        let [head, body, sig] = parts[..] else { return Err(HttpError::internal()) };
        if !jwt.is_ascii() {
            return Err(HttpError::internal());
        }
        let header = json::into_obj(parse_strict(&jose_b64(head).ok_or_else(HttpError::internal)?).ok_or_else(HttpError::internal)?).ok_or_else(HttpError::internal)?;
        let Some(Value::Str(alg)) = header.get("alg").filter(|_| header.get("crit").is_none()) else { return Err(HttpError::internal()) };
        let alg = json::utf8(alg);
        kty_for(&alg).ok_or_else(HttpError::internal)?;
        let key = self.pick_key(&endpoints.jwks, &alg, header.get("kid")).await?;
        let signature = jose_b64(sig).ok_or_else(HttpError::internal)?;
        if key.get("d").is_some() || !signature_ok(&alg, &key, format!("{head}.{body}").as_bytes(), &signature) {
            return Err(HttpError::internal());
        }

        let payload = json::into_obj(parse_strict(&jose_b64(body).ok_or_else(HttpError::internal)?).ok_or_else(HttpError::internal)?).ok_or_else(HttpError::internal)?;
        let aud_ok = match payload.get("aud") {
            Some(Value::Str(s)) => *s == json::u(&cfg.client_id),
            Some(Value::Arr(a)) => a.iter().any(|v| is_str(Some(v), &cfg.client_id)),
            _ => false,
        };
        if !is_str(payload.get("iss"), &cfg.issuer) || !aud_ok {
            return Err(HttpError::internal());
        }
        let now = (crate::time::now_ms().div_euclid(1000)) as f64;
        let number = |k: &str| match payload.get(k) {
            None => Ok(None),
            Some(Value::Num(n)) => Ok(Some(*n)),
            _ => Err(HttpError::internal()),
        };
        number("iat")?;
        if number("nbf")?.is_some_and(|nbf| nbf > now) || number("exp")?.is_some_and(|exp| exp <= now) {
            return Err(HttpError::internal());
        }
        Ok(payload)
    }
}

fn kty_for(alg: &str) -> Option<&'static str> {
    match alg.get(..2) {
        Some("RS" | "PS") => Some("RSA"),
        Some("ES") => Some("EC"),
        _ => None,
    }
}

fn signature_ok(alg: &str, key: &Obj, message: &[u8], sig: &[u8]) -> bool {
    let raw = |k: &str| match key.get(k) {
        Some(Value::Str(s)) => jose_b64(&json::utf8(s)),
        _ => None,
    };
    let (ec, size): (&signature::EcdsaVerificationAlgorithm, usize) = match alg {
        "ES256" => (&signature::ECDSA_P256_SHA256_FIXED, 32),
        "ES384" => (&signature::ECDSA_P384_SHA384_FIXED, 48),
        _ => {
            let Some(params) = rsa_params(alg) else { return false };
            let unpadded = |k: &str| raw(k).and_then(|r| Some(r[r.iter().position(|&b| b != 0)?..].to_vec()));
            let (Some(n), Some(e)) = (unpadded("n"), unpadded("e")) else { return false };
            return signature::RsaPublicKeyComponents { n, e }.verify(params, message, sig).is_ok();
        }
    };
    let (Some(x), Some(y)) = (raw("x"), raw("y")) else { return false };
    if x.len() != size || y.len() != size {
        return false;
    }
    signature::UnparsedPublicKey::new(ec, [&[4u8][..], &x, &y].concat()).verify(message, sig).is_ok()
}

fn rsa_params(alg: &str) -> Option<&'static signature::RsaParameters> {
    Some(match alg {
        "RS256" => &signature::RSA_PKCS1_2048_8192_SHA256,
        "RS384" => &signature::RSA_PKCS1_2048_8192_SHA384,
        "RS512" => &signature::RSA_PKCS1_2048_8192_SHA512,
        "PS256" => &signature::RSA_PSS_2048_8192_SHA256,
        "PS384" => &signature::RSA_PSS_2048_8192_SHA384,
        "PS512" => &signature::RSA_PSS_2048_8192_SHA512,
        _ => return None,
    })
}

fn usable(jwk: &Obj, alg: &str, kid: Option<&Value>) -> bool {
    let ext_ok = matches!(jwk.get("ext"), None | Some(Value::Bool(_)));
    let ops_ok = match jwk.get("key_ops") {
        None => true,
        Some(Value::Arr(ops)) => ops.iter().all(|o| matches!(o, Value::Str(_))) && ops.iter().enumerate().all(|(i, o)| ops.iter().position(|p| p == o) == Some(i)) && ops.iter().any(|o| is_str(Some(o), "verify")),
        Some(_) => false,
    };
    // As jose: a header kid or a jwk alg/use that isn't a string is ignored rather than refused.
    let kid_ok = match kid {
        Some(k @ Value::Str(_)) => jwk.get("kid") == Some(k),
        _ => true,
    };
    let alg_ok = !matches!(jwk.get("alg"), Some(Value::Str(_))) || is_str(jwk.get("alg"), alg);
    let use_ok = !matches!(jwk.get("use"), Some(Value::Str(_))) || is_str(jwk.get("use"), "sig");
    let crv_ok = match alg {
        "ES256" => is_str(jwk.get("crv"), "P-256"),
        "ES384" => is_str(jwk.get("crv"), "P-384"),
        _ => true,
    };
    ext_ok && ops_ok && kty_for(alg).is_some_and(|kty| is_str(jwk.get("kty"), kty)) && kid_ok && alg_ok && use_ok && crv_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> OidcConfig {
        OidcConfig { issuer: "https://idp.example/realms/x".into(), client_id: "c".into(), client_secret: "s".into(), redirect_uri: "https://app.example/admin/callback".into(), bootstrap: None, session_secret: "secret".into(), session_max_age_sec: 60 }
    }

    #[test]
    fn a_session_round_trips_until_it_expires() {
        let person = Person { subject: "u-1".into(), name: "Ada".into(), email: None };
        let cookie = sign_session(&cfg(), &person, 1_000_000);
        let s = read_session(&cfg(), &cookie, 1_000_000 + 59_000).unwrap();
        assert_eq!((s.subject.as_str(), s.name.as_str()), ("u-1", "Ada"));
        assert!(read_session(&cfg(), &cookie, 1_000_000 + 61_000).is_none());
    }

    #[test]
    fn a_tampered_session_is_refused() {
        let person = Person { subject: "u-1".into(), name: "Ada".into(), email: None };
        let cookie = sign_session(&cfg(), &person, 0);
        let (body, sig) = cookie.split_once('.').unwrap();
        assert!(read_session(&cfg(), &format!("{body}x.{sig}"), 0).is_none());
        assert!(read_session(&cfg(), &format!("{body}.{sig}x"), 0).is_none());
        assert!(read_session(&cfg(), body, 0).is_none());
    }

    #[test]
    fn set_replaces_the_first_and_drops_the_rest() {
        let mut u = Url::parse("https://a.example/p?x=1&state=old&state=older#f").unwrap();
        set_param(&mut u, "state", "new one");
        set_param(&mut u, "y", "a&b");
        assert_eq!(u.as_str(), "https://a.example/p?x=1&state=new+one&y=a%26b#f");
    }

    fn ec_jwk(sk: &p256::ecdsa::SigningKey) -> Obj {
        let point = sk.verifying_key().to_encoded_point(false);
        let mut o = Obj::default();
        for (k, v) in [("kty", "EC".to_string()), ("crv", "P-256".into()), ("x", B64.encode(point.x().unwrap())), ("y", B64.encode(point.y().unwrap()))] {
            o.set(json::u(k), json::s(&v));
        }
        o
    }

    #[test]
    fn an_es256_signature_verifies_against_its_jwk() {
        use p256::ecdsa::signature::Signer;
        let sk = p256::ecdsa::SigningKey::random(&mut OsRng);
        let sig: p256::ecdsa::Signature = sk.sign(b"head.body");
        let jwk = ec_jwk(&sk);
        assert!(usable(&jwk, "ES256", None));
        assert!(!usable(&jwk, "ES384", None) && !usable(&jwk, "RS256", None));
        assert!(signature_ok("ES256", &jwk, b"head.body", &sig.to_bytes()));
        assert!(!signature_ok("ES256", &jwk, b"head.bodx", &sig.to_bytes()));
        assert!(!signature_ok("ES384", &jwk, b"head.body", &sig.to_bytes()));
    }

    #[test]
    fn non_string_kid_alg_and_use_are_ignored_as_jose_does() {
        let mut jwk = ec_jwk(&p256::ecdsa::SigningKey::random(&mut OsRng));
        jwk.set(json::u("alg"), Value::Num(1.0));
        jwk.set(json::u("use"), Value::Null);
        assert!(usable(&jwk, "ES256", Some(&Value::Num(3.0))));
        jwk.set(json::u("use"), json::s("enc"));
        assert!(!usable(&jwk, "ES256", None));
    }
}
