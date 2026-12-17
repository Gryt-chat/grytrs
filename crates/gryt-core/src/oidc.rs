use rand_core::{OsRng, RngCore};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::identity::b64url;
use crate::js::{form_decode, form_encode};

pub const DEFAULT_ISSUER: &str = "https://auth.gryt.chat/realms/gryt";
pub const CLIENT_ID: &str = "gryt-web";
pub const IDENTITY_SERVICE: &str = "https://id.gryt.chat";
const SCOPE: &str = "openid profile email offline_access";

pub const CALLBACK_PATH: &str = "/auth/callback";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    hex(&b)
}

#[derive(Debug, Clone)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl Pkce {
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
    // Gryt auth answers select_account with "Continue as ...?" when the browser is already signed in.
    if another_account {
        pairs.push(("prompt", "login"));
    } else if !register && action.is_none() {
        pairs.push(("prompt", "select_account"));
    }
    if let Some(action) = action {
        pairs.push(("kc_action", action));
    }
    format!("{}/protocol/openid-connect/{endpoint}?{}", issuer.trim_end_matches('/'), query(&pairs))
}

pub fn token_url(issuer: &str) -> String {
    format!("{}/protocol/openid-connect/token", issuer.trim_end_matches('/'))
}

pub fn account_url(issuer: &str) -> String {
    format!("{}/account", issuer.trim_end_matches('/'))
}

pub fn logout_url(issuer: &str) -> String {
    format!("{}/protocol/openid-connect/logout", issuer.trim_end_matches('/'))
}

pub fn code_body(code: &str, redirect_uri: &str, verifier: &str) -> String {
    query(&[("grant_type", "authorization_code"), ("client_id", CLIENT_ID), ("code", code), ("redirect_uri", redirect_uri), ("code_verifier", verifier)])
}

pub fn refresh_body(refresh_token: &str) -> String {
    query(&[("grant_type", "refresh_token"), ("client_id", CLIENT_ID), ("refresh_token", refresh_token)])
}

pub fn logout_body(refresh_token: &str) -> String {
    query(&[("client_id", CLIENT_ID), ("refresh_token", refresh_token)])
}

pub fn check_state(query_string: &str, expected_state: &str) -> Result<(), String> {
    let states: Vec<String> = query_string.trim_start_matches('?').split('&').filter_map(|p| p.strip_prefix("state=")).map(form_decode).collect();
    match states.as_slice() {
        [state] if state == expected_state => Ok(()),
        _ => Err("The sign-in didn't match the one this app started. Try again.".into()),
    }
}

pub fn callback_code(query_string: &str, expected_state: &str) -> Result<String, String> {
    check_state(query_string, expected_state)?;
    let mut code = None;
    let mut error = None;
    for pair in query_string.trim_start_matches('?').split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => code = Some(form_decode(v)),
            "error_description" => error = Some(form_decode(v)),
            "error" if error.is_none() => error = Some(form_decode(v)),
            _ => {}
        }
    }
    if let Some(e) = error {
        return Err(e);
    }
    code.filter(|c| !c.is_empty()).ok_or_else(|| "The sign-in came back without a code. Try again.".into())
}

pub fn action_status(query_string: &str) -> Option<String> {
    query_string.trim_start_matches('?').split('&').find_map(|pair| pair.strip_prefix("kc_action_status=").map(form_decode))
}

pub fn action_callback(query_string: &str, expected_state: &str) -> Result<Option<String>, String> {
    check_state(query_string, expected_state)?;
    match action_status(query_string) {
        Some(s) if s == "error" => Err("That didn't go through. Try again.".into()),
        status => Ok(status),
    }
}

pub fn registered(created_at_secs: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = crate::discord_import::ymd(created_at_secs * 1000);
    format!("{} {d}, {y}", MONTHS[m - 1])
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(default)]
    pub id_token: String,
    pub expires_at_ms: i64,
}

pub fn tokens_from(body: &Value, now_ms: i64, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let s = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_string);
    let access_token = s("access_token").ok_or("The sign-in answer had no access token.")?;
    let refresh_token = s("refresh_token").or_else(|| old_refresh.map(str::to_string)).ok_or("The sign-in answer had no refresh token.")?;
    let expires_in = body.get("expires_in").and_then(Value::as_f64).unwrap_or(300.0);
    Ok(Tokens { access_token, refresh_token, id_token: s("id_token").unwrap_or_default(), expires_at_ms: now_ms + (expires_in * 1000.0) as i64 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshFailure {
    Rejected,
    Unavailable,
}

pub fn refresh_failure(status: u16, body: &Value) -> RefreshFailure {
    let invalid_grant = body.get("error").and_then(Value::as_str) == Some("invalid_grant");
    if status == 401 || (status == 400 && invalid_grant) { RefreshFailure::Rejected } else { RefreshFailure::Unavailable }
}

pub fn refresh_in_secs(ttl_secs: f64) -> f64 {
    (ttl_secs * 0.75).min(ttl_secs - 30.0).max(10.0)
}

pub fn needs_refresh(tokens: &Tokens, now_ms: i64) -> bool {
    tokens.expires_at_ms - now_ms < 30_000
}

pub fn refresh_wait_secs(tokens: &Tokens, now_ms: i64) -> f64 {
    let ttl = (tokens.expires_at_ms - now_ms) as f64 / 1000.0;
    if ttl <= 0.0 { 0.0 } else { refresh_in_secs(ttl) }
}

pub fn retry_secs(failures: u32) -> f64 {
    let jitter = OsRng.next_u32() as f64 / u32::MAX as f64;
    (30.0 * 2f64.powi(failures.clamp(1, 9) as i32 - 1)).min(300.0) * (0.75 + jitter * 0.5)
}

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
        assert!(authorize_url("https://a/realms/gryt", "r", &p, false, false, None).ends_with("&prompt=select_account"));
        assert!(!authorize_url("https://a/realms/gryt", "r", &p, true, false, None).contains("prompt="));
        assert!(!authorize_url("https://a/realms/gryt", "r", &p, false, false, Some("UPDATE_PASSWORD")).contains("prompt="));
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
        assert!(callback_code("error=access_denied&error_description=Call+us&state=other", "s").unwrap_err().contains("didn't match"));
        assert!(check_state("kc_action_status=success&state=s", "s").is_ok());
        assert!(check_state("kc_action_status=success", "s").is_err());
        assert!(check_state("state=s&state=t", "s").is_err());
    }

    #[test]
    fn an_action_that_failed_or_is_not_ours_stops_before_the_exchange() {
        assert!(action_callback("code=c&kc_action_status=error&state=s", "s").is_err());
        assert!(action_callback("code=c&kc_action_status=cancelled&state=x", "s").is_err());
        assert_eq!(action_callback("code=c&kc_action_status=cancelled&state=s", "s"), Ok(Some("cancelled".into())));
        assert_eq!(action_callback("code=c&state=s", "s"), Ok(None));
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
        assert_eq!(refresh_wait_secs(&t, 1_000), 225.0);
        assert_eq!(refresh_wait_secs(&t, 400_000), 0.0);
        assert!((22.5..=37.5).contains(&retry_secs(1)));
        assert!((45.0..=75.0).contains(&retry_secs(2)));
        assert!((225.0..=375.0).contains(&retry_secs(40)));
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
