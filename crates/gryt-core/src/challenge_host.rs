//! The client's `utils/challengeHost.ts`. The host arrives in the server's
//! challenge, so signing it unchecked signs an audience the other end chose.

/// `normalizeHostForComparison`: case, outer whitespace and one trailing dot.
/// The port stays, and an IPv6 literal keeps its brackets.
pub fn normalize_host_for_comparison(value: &str) -> String {
    let trimmed = crate::js::trim(value).to_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    let split = match (trimmed.rfind(':'), trimmed.rfind(']')) {
        (Some(colon), Some(bracket)) if colon > bracket => Some(colon),
        (Some(colon), None) => Some(colon),
        _ => None,
    };
    let (host, port) = match split {
        Some(at) => trimmed.split_at(at),
        None => (trimmed.as_str(), ""),
    };
    format!("{}{port}", host.strip_suffix('.').unwrap_or(host))
}

/// `bindChallengeToServer` from @gryt/core: `Err` refuses, `Ok` is the `server_key` to sign.
/// `proved` is what `server:identify` proved on this connection, never the challenge's.
pub fn bind_challenge_to_server<'a>(challenge_key: Option<&str>, proved: Option<&'a str>) -> Result<Option<&'a str>, &'static str> {
    match challenge_key {
        Some(k) if !k.is_empty() && Some(k) != proved => Err("This server's join request names a different server. Not signing in."),
        _ => Ok(proved),
    }
}

/// `challengeHostMatches`. An empty dialled host never matches, so leaving
/// the host out doesn't skip the check.
pub fn challenge_host_matches(dialled: &str, claimed: &str) -> bool {
    let dialled = normalize_host_for_comparison(dialled);
    !dialled.is_empty() && dialled == normalize_host_for_comparison(claimed)
}
