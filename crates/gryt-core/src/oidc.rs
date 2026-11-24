//! `electron-auth.ts`: signing in to Gryt's Keycloak with PKCE, and keeping the tokens fresh. The
//! HTTP and the browser are the caller's; this is the URLs, the bodies and what the answers mean.

use rand_core::{OsRng, RngCore};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::identity::b64url;
use crate::js::{form_decode, form_encode};

/// `config.ts`'s defaults.
pub const DEFAULT_ISSUER: &str = "https://auth.gryt.chat/realms/gryt";
pub const CLIENT_ID: &str = "gryt-web";
pub const IDENTITY_SERVICE: &str = "https://id.gryt.chat";
const SCOPE: &str = "openid profile email offline_access";

/// Keycloak takes `http://127.0.0.1` on any port for this client (RFC 8252), so the callback comes
/// back to a listener of our own rather than through `gryt://`, which the Electron app holds.
pub const CALLBACK_PATH: &str = "/auth/callback";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    hex(&b)
}

/// One sign-in's secrets: the verifier stays here, the challenge and state go in the URL.
#[derive(Debug, Clone)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl Pkce {
    /// `generateCodeVerifier` (64 random bytes as hex), `S256` of it, and 32 bytes of state.
    pub fn new() -> Pkce {
        let verifier = random_hex(64);
        Pkce { challenge: challenge_of(&verifier), verifier, state: random_hex(32) }
    }
}

impl Default for Pkce {
    fn default() -> Self {
        Self::new()
    }
}

pub fn challenge_of(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

fn query(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v))).collect::<Vec<_>>().join("&")
}

/// The authorize URL, or Keycloak's registration page with `register`. `another_account` asks
/// for the login form even when the browser is still signed in; `action` is a `kc_action`.
pub fn authorize_url(issuer: &str, redirect_uri: &str, pkce: &Pkce, register: bool, another_account: bool, action: Option<&str>) -> String {
    let endpoint = if register { "registrations" } else { "auth" };
    let mut pairs = vec![
        ("client_id", CLIENT_ID),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", pkce.state.as_str()),
        ("code_challenge", pkce.challenge.as_str()),
        ("code_challenge_method", "S256"),
    ];
    if another_account {
        pairs.push(("prompt", "login"));
    }
    if let Some(action) = action {
        pairs.push(("kc_action", action));
    }
    format!("{}/protocol/openid-connect/{endpoint}?{}", issuer.trim_end_matches('/'), query(&pairs))
}

pub fn token_url(issuer: &str) -> String {
    format!("{}/protocol/openid-connect/token", issuer.trim_end_matches('/'))
}

pub fn logout_url(issuer: &str) -> String {
    format!("{}/protocol/openid-connect/logout", issuer.trim_end_matches('/'))
}

/// The code exchange. `redirect_uri` must be the one the authorize URL carried.
pub fn code_body(code: &str, redirect_uri: &str, verifier: &str) -> String {
    query(&[("grant_type", "authorization_code"), ("client_id", CLIENT_ID), ("code", code), ("redirect_uri", redirect_uri), ("code_verifier", verifier)])
}

pub fn refresh_body(refresh_token: &str) -> String {
    query(&[("grant_type", "refresh_token"), ("client_id", CLIENT_ID), ("refresh_token", refresh_token)])
}

pub fn logout_body(refresh_token: &str) -> String {
    query(&[("client_id", CLIENT_ID), ("refresh_token", refresh_token)])
}

/// What the browser came back with: the code, once the state matches the one we sent.
pub fn callback_code(query_string: &str, expected_state: &str) -> Result<String, String> {
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for pair in query_string.trim_start_matches('?').split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => code = Some(form_decode(v)),
            "state" => state = Some(form_decode(v)),
            "error_description" => error = Some(form_decode(v)),
            "error" if error.is_none() => error = Some(form_decode(v)),
            _ => {}
        }
    }
    if let Some(e) = error {
        return Err(e);
    }
    if state.as_deref() != Some(expected_state) {
        return Err("The sign-in didn't match the one this app started. Try again.".into());
    }
    code.filter(|c| !c.is_empty()).ok_or_else(|| "The sign-in came back without a code. Try again.".into())
}

/// `kc_action_status` from the callback: `success`, `cancelled` or `error` once a required action ran.
pub fn action_status(query_string: &str) -> Option<String> {
    query_string.trim_start_matches('?').split('&').find_map(|pair| pair.strip_prefix("kc_action_status=").map(form_decode))
}

/// `formatDate`: Keycloak's `created_at`, as the account page shows it, in UTC.
pub fn registered(created_at_secs: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = crate::discord_import::ymd(created_at_secs * 1000);
    format!("{} {d}, {y}", MONTHS[m - 1])
}

/// `ElectronTokens`, with when the access token runs out.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(default)]
    pub id_token: String,
    pub expires_at_ms: i64,
}

/// A token response. A refresh that leaves the refresh token out keeps the old one.
pub fn tokens_from(body: &Value, now_ms: i64, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let s = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_string);
    let access_token = s("access_token").ok_or("The sign-in answer had no access token.")?;
    let refresh_token = s("refresh_token").or_else(|| old_refresh.map(str::to_string)).ok_or("The sign-in answer had no refresh token.")?;
    let expires_in = body.get("expires_in").and_then(Value::as_f64).unwrap_or(300.0);
    Ok(Tokens { access_token, refresh_token, id_token: s("id_token").unwrap_or_default(), expires_at_ms: now_ms + (expires_in * 1000.0) as i64 })
}

/// Why a refresh didn't work, which decides whether the session is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshFailure {
    /// `invalid_grant` or a 401: revoked, expired or used. Sign in again.
    Rejected,
    /// Nobody answered usefully. Keep the tokens and try later.
    Unavailable,
}

pub fn refresh_failure(status: u16, body: &Value) -> RefreshFailure {
    let invalid_grant = body.get("error").and_then(Value::as_str) == Some("invalid_grant");
    if status == 401 || (status == 400 && invalid_grant) { RefreshFailure::Rejected } else { RefreshFailure::Unavailable }
}

/// `scheduleRefresh`: three quarters of the way through, at least 30 s early and never under 10 s.
pub fn refresh_in_secs(ttl_secs: f64) -> f64 {
    (ttl_secs * 0.75).min(ttl_secs - 30.0).max(10.0)
}

/// `getValidAccessToken`'s test: refresh first when under 30 s are left.
pub fn needs_refresh(tokens: &Tokens, now_ms: i64) -> bool {
    tokens.expires_at_ms - now_ms < 30_000
}

/// The token's own claims, unverified: the caller only reads its own token's `sub`.
pub fn claims(token: &str) -> Option<Value> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pkce_is_hex_and_s256() {
        let p = Pkce::new();
        assert_eq!(p.verifier.len(), 128);
        assert_eq!(p.state.len(), 64);
        // RFC 7636 appendix B's example.
        assert_eq!(challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn the_authorize_url_carries_what_keycloak_checks() {
        let p = Pkce { verifier: "v".into(), challenge: "c".into(), state: "s".into() };
        let url = authorize_url("https://auth.example/realms/gryt/", "http://127.0.0.1:5123/auth/callback", &p, false, true, None);
        assert_eq!(
            url,
            "https://auth.example/realms/gryt/protocol/openid-connect/auth?client_id=gryt-web&redirect_uri=http%3A%2F%2F127.0.0.1%3A5123%2Fauth%2Fcallback&response_type=code&scope=openid+profile+email+offline_access&state=s&code_challenge=c&code_challenge_method=S256&prompt=login"
        );
        assert!(authorize_url("https://a/realms/gryt", "r", &p, true, false, None).contains("/openid-connect/registrations?"));
        assert!(authorize_url("https://a/realms/gryt", "r", &p, false, false, Some("UPDATE_PASSWORD")).ends_with("&kc_action=UPDATE_PASSWORD"));
        assert_eq!(action_status("code=x&kc_action_status=cancelled&state=s").as_deref(), Some("cancelled"));
        assert_eq!(action_status("code=x&state=s"), None);
        assert_eq!(registered(1_754_265_600), "Aug 4, 2025");
        assert_eq!(code_body("k", "r", "v"), "grant_type=authorization_code&client_id=gryt-web&code=k&redirect_uri=r&code_verifier=v");
    }

    #[test]
    fn a_callback_needs_our_state_and_a_code() {
        assert_eq!(callback_code("?code=abc&state=s", "s"), Ok("abc".into()));
        assert!(callback_code("code=abc&state=other", "s").is_err());
        assert_eq!(callback_code("error=access_denied&error_description=No+thanks&state=s", "s"), Err("No thanks".into()));
        assert!(callback_code("state=s", "s").is_err());
    }

    #[test]
    fn tokens_and_refresh() {
        let t = tokens_from(&json!({"access_token": "a", "refresh_token": "r", "expires_in": 300}), 1_000, None).unwrap();
        assert_eq!(t.expires_at_ms, 301_000);
        let kept = tokens_from(&json!({"access_token": "a2", "expires_in": 300}), 0, Some("r")).unwrap();
        assert_eq!(kept.refresh_token, "r");
        assert_eq!(refresh_in_secs(300.0), 225.0);
        assert_eq!(refresh_in_secs(20.0), 10.0);
        assert!(needs_refresh(&t, 280_000) && !needs_refresh(&t, 200_000));
        assert_eq!(refresh_failure(400, &json!({"error": "invalid_grant"})), RefreshFailure::Rejected);
        assert_eq!(refresh_failure(401, &json!({})), RefreshFailure::Rejected);
        assert_eq!(refresh_failure(503, &json!({})), RefreshFailure::Unavailable);
        assert_eq!(refresh_failure(400, &json!({"error": "invalid_request"})), RefreshFailure::Unavailable);
    }

    #[test]
    fn claims_reads_the_payload() {
        let token = format!("h.{}.s", b64url(br#"{"sub":"u1"}"#));
        assert_eq!(claims(&token).unwrap()["sub"], "u1");
        assert!(claims("bad").is_none());
    }
}
