//! Who a joining client is: `server/src/auth/identity.ts`. Certificates are
//! dispatched on `iss`, never tried against each verifier in turn.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use p256::ecdsa::VerifyingKey;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::jws::{self, Checks, Claims, VerifyError, b64url};

const SELF_ISSUER: &str = "gryt:self";
const BOT_ISSUER: &str = "gryt:bot";
const DELEGATED_ISSUER: &str = "gryt:delegated";
const LINK_ISSUER: &str = "gryt:link";
pub const LOCAL_SUB_PREFIX: &str = "key:";
pub const BOT_SUB_PREFIX: &str = "BOT_";
/// Not valid in a URL host and not produced by Keycloak, so a `sub` carrying one is refused.
const ISSUER_SEPARATOR: char = '|';

/// Wide because the nonce is single use and bounded on our clock; narrow for
/// certificates, since widening that postpones a withdrawn identity's expiry.
const NONCE_BOUND_TOLERANCE: i64 = 12 * 3600;
const CERTIFICATE_TOLERANCE: i64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Account,
    Local,
    Bot,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Local => "local",
            Self::Bot => "bot",
        }
    }
}

/// Read off the prefix alone, so rows from before tiers need no backfill.
pub fn tier_of(sub: &str) -> Tier {
    if sub.starts_with(BOT_SUB_PREFIX) {
        Tier::Bot
    } else if sub.starts_with(LOCAL_SUB_PREFIX) {
        Tier::Local
    } else {
        Tier::Account
    }
}

/// A CA's public key. Every one is EC P-256, `alg` ES256 and `use` sig, so only
/// `kid` picks between them.
#[derive(Debug, Clone)]
pub struct CaKey {
    pub issuer: String,
    pub kid: String,
    pub x: String,
    pub y: String,
}

/// `/^\s*\[?\s*bot\s*\]?\s*([_\-–—:.]|\s)/i`, or exactly "bot". Applied to people
/// only: a bot's name comes from its registration.
pub fn looks_like_a_bot_name(nickname: &str) -> bool {
    let ws = |c: char| crate::js::trim(c.encode_utf8(&mut [0; 4])).is_empty();
    let sep = |r: &str| r.chars().next().is_some_and(|c| ws(c) || "_-–—:.".contains(c));
    let s = nickname.trim_start_matches(ws);
    let s = s.strip_prefix('[').unwrap_or(s).trim_start_matches(ws);
    let after = s.get(..3).filter(|p| p.eq_ignore_ascii_case("bot")).map(|_| &s[3..]);
    after.is_some_and(|r| sep(r) || r.strip_prefix(']').is_some_and(sep)) || crate::js::trim(nickname).to_lowercase() == "bot"
}

/// Shipped rather than fetched, because fetching told the CA which servers exist.
/// Update from `id.gryt.chat/.well-known/jwks.json`, keeping the old key 30 days.
pub fn bundled_ca_keys() -> Vec<CaKey> {
    vec![CaKey {
        issuer: "https://id.gryt.chat".into(),
        kid: "6a73d78f6211120b".into(),
        x: "6Gr3PcpdiUbD0UQbB4xXlJ0DaKYUTelOs7tTEiDe0a8".into(),
        y: "Jfh6Qe_aPLv0YozJgKfgeQ9NQw5UQ7sd9RdQ6fz3Uis".into(),
    }]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    CertificateRejected,
    AssertionRejected,
    NonceMismatch,
    ServerKeyMismatch,
    /// Anything outside the three, such as an assertion naming somebody else.
    Unknown,
}

impl FailureReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CertificateRejected => "certificate_rejected",
            Self::AssertionRejected => "assertion_rejected",
            Self::NonceMismatch => "nonce_mismatch",
            Self::ServerKeyMismatch => "server_key_mismatch",
            Self::Unknown => "unknown",
        }
    }
}

/// The message goes to the log; only the reason and the skew go over the wire.
#[derive(Debug)]
pub struct IdentityError {
    pub reason: FailureReason,
    pub message: String,
    /// Positive means their clock is behind ours. Set only when time was the problem.
    pub skew_ms: Option<i64>,
}

fn fail(reason: FailureReason, message: impl Into<String>) -> IdentityError {
    IdentityError { reason, message: message.into(), skew_ms: None }
}

#[derive(Debug, Clone)]
pub struct VerifiedCertificate {
    /// What the assertion must claim. Never stored: that's `gryt_user_id`.
    pub sub: String,
    pub gryt_user_id: String,
    pub preferred_username: Option<String>,
    /// The key the assertion is signed with.
    pub jwk: Claims,
    pub issuer: String,
    pub tier: Tier,
    pub account_key: Option<String>,
}

/// The `d` check is the one that matters: a certificate carrying a private key
/// still verifies, and we'd be holding signing material for that identity.
fn public_p256(value: Option<&Value>) -> Result<(Claims, VerifyingKey), String> {
    let Some(Value::Object(jwk)) = value else { return Err("Certificate missing or invalid jwk claim".into()) };
    if jwk.get("kty").and_then(Value::as_str) != Some("EC") || jwk.get("crv").and_then(Value::as_str) != Some("P-256") {
        return Err("Certificate jwk must be an EC P-256 key".into());
    }
    if jwk.contains_key("d") {
        return Err("Certificate jwk contains private key material".into());
    }
    let key = jws::import_p256(jwk)?;
    Ok((jwk.clone(), key))
}

/// RFC 7638 over a JWK `public_p256` accepted, so the members need no escaping.
pub(crate) fn thumbprint(jwk: &Claims) -> String {
    let s = |k: &str| jwk[k].as_str().expect("checked by public_p256");
    let canonical = format!(r#"{{"crv":"{}","kty":"{}","x":"{}","y":"{}"}}"#, s("crv"), s("kty"), s("x"), s("y"));
    b64url(&Sha256::digest(canonical.as_bytes()))
}

fn normalize_url(v: &str) -> &str {
    v.trim_end_matches('/').trim()
}

pub struct Verifier {
    /// Normalised already. The first owns the unqualified namespace.
    pub trusted_issuers: Vec<String>,
    pub ca_keys: Vec<CaKey>,
    /// `jwks::prepare`'s answer, used only when `ca_keys` has nothing for the token.
    pub remote: Option<Result<Vec<super::jwks::RemoteKey>, String>>,
}

impl Verifier {
    pub fn verify_certificate(&self, cert: &str, now: i64) -> Result<VerifiedCertificate, IdentityError> {
        let rejected = |m: String| fail(FailureReason::CertificateRejected, m);
        let claims = jws::decode(cert).map_err(|_| rejected("Certificate is not a well-formed JWT".into()))?;
        let iss = claims.get("iss");
        let iss_str = iss.and_then(Value::as_str);
        if let Some((issuer, prefix, tier)) = match iss_str {
            Some(SELF_ISSUER) => Some((SELF_ISSUER, LOCAL_SUB_PREFIX, Tier::Local)),
            Some(BOT_ISSUER) => Some((BOT_ISSUER, BOT_SUB_PREFIX, Tier::Bot)),
            _ => None,
        } {
            return self_signed(cert, &claims, issuer, prefix, tier, now)
                .map_err(|e| rejected(format!("Self-signed certificate verification failed: {e}")));
        }
        if iss_str == Some(DELEGATED_ISSUER) {
            return delegated(cert, &claims, now).map_err(|e| rejected(format!("Delegated certificate verification failed: {e}")));
        }
        // `String(iss ?? "")`: a non-string issuer can't match a URL, so it's only for the message.
        let claimed = match iss {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => normalize_url(s).to_string(),
            Some(v) => v.to_string(),
        };
        let Some(issuer) = self.trusted_issuers.iter().find(|t| normalize_url(t) == claimed) else {
            let shown = if claimed.is_empty() { "(none)" } else { &claimed };
            return Err(rejected(format!("Certificate issuer is not trusted by this server: {shown}")));
        };
        self.check_ca(cert, issuer, now).map_err(|e| rejected(format!("Certificate verification failed for {issuer}: {e}")))
    }

    fn check_ca(&self, cert: &str, issuer: &str, now: i64) -> Result<VerifiedCertificate, String> {
        let header = jws::es256_header(cert).map_err(|e| e.to_string())?;
        let kid = header.get("kid");
        let candidates: Vec<&CaKey> = self
            .ca_keys
            .iter()
            .filter(|k| k.issuer == issuer && kid.is_none_or(|v| v.as_str() == Some(&k.kid)))
            .collect();
        const NONE: &str = "no applicable key found in the JSON Web Key Set";
        const MANY: &str = "multiple matching keys found in the JSON Web Key Set";
        let key = match candidates.as_slice() {
            // Rotated, or a CA this build doesn't ship: the fetched set, and only on a miss.
            [] => {
                let keys = match &self.remote {
                    None => return Err(NONE.into()),
                    Some(r) => r.as_ref().map_err(|e| e.clone())?,
                };
                match super::jwks::matching(keys, kid).as_slice() {
                    [] => return Err(NONE.into()),
                    [k] if k.jwk.contains_key("d") => return Err("JSON Web Key Set members must be public keys".into()),
                    [k] => jws::import_p256(&k.jwk)?,
                    _ => return Err(MANY.into()),
                }
            }
            [k] => {
                let mut jwk = Claims::new();
                for (name, v) in [("kty", "EC"), ("crv", "P-256"), ("x", &k.x), ("y", &k.y)] {
                    jwk.insert(name.into(), v.into());
                }
                jws::import_p256(&jwk)?
            }
            _ => return Err(MANY.into()),
        };
        let checks = Checks { issuer: Some(issuer), tolerance: CERTIFICATE_TOLERANCE, ..Default::default() };
        let claims = jws::verify_es256(cert, &key, &checks, now).map_err(|e| e.to_string())?;
        let sub = match claims.get("sub") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            _ => return Err("Certificate missing sub claim".into()),
        };
        let (jwk, _) = public_p256(claims.get("jwk"))?;
        for prefix in [BOT_SUB_PREFIX, LOCAL_SUB_PREFIX] {
            if sub.starts_with(prefix) {
                return Err(format!("Certificate sub must not use the reserved \"{prefix}\" prefix"));
            }
        }
        if sub.contains(ISSUER_SEPARATOR) {
            return Err(format!("Certificate sub must not contain \"{ISSUER_SEPARATOR}\""));
        }
        let primary = normalize_url(&self.trusted_issuers[0]);
        let gryt_user_id =
            if normalize_url(issuer) == primary { sub.clone() } else { format!("{}{ISSUER_SEPARATOR}{sub}", normalize_url(issuer)) };
        let seed = claims.get("seed").and_then(Value::as_str).filter(|s| {
            (16..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        });
        Ok(VerifiedCertificate {
            sub,
            gryt_user_id,
            preferred_username: claims.get("preferred_username").and_then(Value::as_str).map(String::from),
            jwk,
            issuer: issuer.to_string(),
            tier: Tier::Account,
            account_key: seed.map(String::from),
        })
    }
}

/// The `sub` comes from the key, never the payload, or anybody could name any identity.
fn self_signed(cert: &str, claims: &Claims, issuer: &str, prefix: &str, tier: Tier, now: i64) -> Result<VerifiedCertificate, String> {
    let (jwk, key) = public_p256(claims.get("jwk"))?;
    let checks = Checks { issuer: Some(issuer), tolerance: CERTIFICATE_TOLERANCE, ..Default::default() };
    jws::verify_es256(cert, &key, &checks, now).map_err(|e| e.to_string())?;
    let sub = format!("{prefix}{}", thumbprint(&jwk));
    // A self-signed name could say anything and would read as vouched-for.
    Ok(VerifiedCertificate {
        gryt_user_id: sub.clone(),
        sub,
        preferred_username: None,
        jwk,
        issuer: issuer.into(),
        tier,
        account_key: None,
    })
}

/// A key you keep signs that some device key is you. Revocation is expiry.
fn delegated(cert: &str, claims: &Claims, now: i64) -> Result<VerifiedCertificate, String> {
    let (signing_jwk, signing_key) = public_p256(claims.get("iss_jwk"))?;
    let (device_jwk, _) = public_p256(claims.get("jwk"))?;
    let signing = thumbprint(&signing_jwk);
    // Delegating to itself would be a self-signed certificate under another issuer.
    if signing == thumbprint(&device_jwk) {
        return Err("Delegated certificate names its own signing key".into());
    }
    let checks = Checks { issuer: Some(DELEGATED_ISSUER), tolerance: CERTIFICATE_TOLERANCE, ..Default::default() };
    jws::verify_es256(cert, &signing_key, &checks, now).map_err(|e| e.to_string())?;
    let sub = format!("{LOCAL_SUB_PREFIX}{signing}");
    Ok(VerifiedCertificate {
        gryt_user_id: sub.clone(),
        sub,
        preferred_username: None,
        jwk: device_jwk,
        issuer: DELEGATED_ISSUER.into(),
        tier: Tier::Local,
        account_key: None,
    })
}

/// `Date.now() - signedAt * 1000`, from `iat` or else `exp` minus the client's 60 s lifetime.
fn clock_skew(token: &str, now_ms: i64) -> Option<i64> {
    let c = jws::decode(token).ok()?;
    let signed_at = match (c.get("iat").and_then(Value::as_f64), c.get("exp").and_then(Value::as_f64)) {
        (Some(iat), _) => iat,
        (None, Some(exp)) => exp - 60.0,
        _ => return None,
    };
    Some(now_ms - (signed_at * 1000.0) as i64)
}

/// Returns the `sub` (or `iss`) it claims. The caller compares that to the certificate.
pub fn verify_assertion(assertion: &str, jwk: &Claims, aud: &str, nonce: &str, now_ms: i64) -> Result<String, IdentityError> {
    let key = jws::import_p256(jwk).map_err(|e| fail(FailureReason::AssertionRejected, e))?;
    let checks = Checks { audience: Some(aud), tolerance: NONCE_BOUND_TOLERANCE, ..Default::default() };
    let claims = jws::verify_es256(assertion, &key, &checks, now_ms.div_euclid(1000)).map_err(|e| IdentityError {
        reason: FailureReason::AssertionRejected,
        message: e.to_string(),
        skew_ms: (e == VerifyError::Expired).then(|| clock_skew(assertion, now_ms)).flatten(),
    })?;
    let sub = [claims.get("sub"), claims.get("iss")].into_iter().flatten().find_map(Value::as_str);
    let Some(sub) = sub else { return Err(fail(FailureReason::AssertionRejected, "Assertion missing sub/iss claim")) };
    if claims.get("nonce").and_then(Value::as_str) != Some(nonce) {
        return Err(fail(FailureReason::NonceMismatch, "Assertion nonce mismatch"));
    }
    Ok(sub.to_string())
}

/// The rest of `verifyAssertion`, on an assertion that already verified. True for a legacy
/// one with no `server_key`, let in until the cut-over in GRYT-2371.
pub fn verify_server_key(assertion: &str, expected: Option<&str>, required: bool) -> Result<bool, IdentityError> {
    let key = jws::decode(assertion).ok().and_then(|c| c.get("server_key").cloned());
    match key {
        None if !required => Ok(true),
        Some(Value::String(k)) if Some(k.as_str()) == expected => Ok(false),
        None => Err(fail(FailureReason::ServerKeyMismatch, "Assertion does not name this server's key")),
        Some(_) => Err(fail(FailureReason::ServerKeyMismatch, "Assertion names a different server's key")),
    }
}

/// Proof that the joining account also holds a local identity, bound to this
/// challenge's nonce and naming the account, so it can't be replayed onto another.
pub fn verify_identity_link(link: &str, aud: &str, nonce: &str, target: &str, now: i64) -> Result<String, IdentityError> {
    let rejected = |m: String| fail(FailureReason::AssertionRejected, m);
    let claims = jws::decode(link).map_err(|_| rejected("Identity link is not a well-formed JWT".into()))?;
    // Outside the TS try block, so it surfaces as `unknown` there too.
    let (jwk, key) = public_p256(claims.get("jwk")).map_err(|m| fail(FailureReason::Unknown, m))?;
    let checks = Checks { issuer: Some(LINK_ISSUER), audience: Some(aud), tolerance: NONCE_BOUND_TOLERANCE };
    let verified = jws::verify_es256(link, &key, &checks, now).map_err(|e| rejected(format!("Identity link rejected: {e}")))?;
    if verified.get("nonce").and_then(Value::as_str) != Some(nonce) {
        return Err(rejected("Identity link rejected: Identity link nonce mismatch".into()));
    }
    if verified.get("link_to").and_then(Value::as_str) != Some(target) {
        return Err(rejected("Identity link rejected: Identity link does not name this identity".into()));
    }
    Ok(format!("{LOCAL_SUB_PREFIX}{}", thumbprint(&jwk)))
}

const NONCE_TTL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default)]
pub struct BotDeclaration {
    pub permissions: Vec<String>,
    pub description: Option<String>,
    pub claim_token: Option<String>,
}

/// Bound before the identity is known, so none of it can change between the two steps.
#[derive(Debug, Clone)]
pub struct Challenge {
    pub nonce: String,
    pub server_host: String,
    pub server_key: Option<String>,
    pub nickname: String,
    pub invite_code: Option<String>,
    pub bot: Option<BotDeclaration>,
    created: Instant,
}

/// One pending challenge per socket, single use, 60 seconds.
#[derive(Default)]
pub struct Challenges(Mutex<HashMap<String, Challenge>>);

impl Challenges {
    pub fn create(&self, socket_id: &str, server_host: &str, server_key: Option<String>, nickname: &str, invite_code: Option<String>, bot: Option<BotDeclaration>) -> String {
        let mut bytes = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut bytes);
        let nonce = b64url(&bytes);
        let mut map = self.0.lock().unwrap();
        // Swept here rather than on a timer; the TS server sweeps every 30 seconds.
        map.retain(|_, c| c.created.elapsed() <= NONCE_TTL);
        let challenge = Challenge {
            nonce: nonce.clone(),
            server_host: server_host.into(),
            server_key,
            nickname: nickname.into(),
            invite_code,
            bot,
            created: Instant::now(),
        };
        map.insert(socket_id.into(), challenge);
        nonce
    }

    pub fn consume(&self, socket_id: &str) -> Option<Challenge> {
        self.0.lock().unwrap().remove(socket_id).filter(|c| c.created.elapsed() <= NONCE_TTL)
    }
}
