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

/// `challengeHostMatches`. An empty dialled host never matches, so leaving
/// the host out doesn't skip the check.
pub fn challenge_host_matches(dialled: &str, claimed: &str) -> bool {
    let dialled = normalize_host_for_comparison(dialled);
    !dialled.is_empty() && dialled == normalize_host_for_comparison(claimed)
}
