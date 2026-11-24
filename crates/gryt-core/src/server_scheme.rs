//! `url.ts`'s remembered scheme: which of http and https a host answers on, found once with
//! `/info` and kept under `serverSchemeOverrides`. Plain comes first, since Gryt's server has
//! no TLS of its own and a deployment that has it redirects or refuses.

use std::collections::BTreeMap;

pub const KEY: &str = "serverSchemeOverrides";
const PROBE_SECS: u64 = 8;

fn read(stored: Option<&str>) -> BTreeMap<String, String> {
    stored.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

/// What answered for this host before, if anything ever has: true for https.
pub fn remembered(stored: Option<&str>, host: &str) -> Option<bool> {
    read(stored).get(host).map(|s| s == "https")
}

/// The stored map with this host's answer in it.
pub fn remember(stored: Option<&str>, host: &str, secure: bool) -> String {
    let mut all = read(stored);
    all.insert(host.into(), if secure { "https" } else { "http" }.into());
    serde_json::to_string(&all).unwrap_or_default()
}

/// What a reply over plain http says: a redirect to https means https, anything else http.
pub fn answer_over_plain(status: u16, location: Option<&str>) -> bool {
    (300..400).contains(&status) && location.is_some_and(|l| l.starts_with("https://"))
}

/// `ensureSchemeKnown`'s probe: Some(true) for https, or None when nothing answered either way,
/// which is left unrecorded so the next start tries again.
pub async fn probe(host: &str) -> Option<bool> {
    let attempt = |scheme: &str| {
        let url = format!("{scheme}://{host}/info");
        async move { tokio::time::timeout(std::time::Duration::from_secs(PROBE_SECS), crate::http::get(&url, 64 * 1024)).await.ok()?.ok() }
    };
    if let Some(r) = attempt("http").await {
        return Some(answer_over_plain(r.status, r.location.as_deref()));
    }
    attempt("https").await.map(|_| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_kept_per_host() {
        let stored = remember(None, "gryt.chat", true);
        let stored = remember(Some(&stored), "10.0.0.2:5000", false);
        assert_eq!(remembered(Some(&stored), "gryt.chat"), Some(true));
        assert_eq!(remembered(Some(&stored), "10.0.0.2:5000"), Some(false));
        assert_eq!(remembered(Some(&stored), "other"), None);
        assert_eq!(remembered(Some("not json"), "gryt.chat"), None);
        assert!(answer_over_plain(301, Some("https://gryt.chat/info")));
        assert!(!answer_over_plain(200, None));
        assert!(!answer_over_plain(302, Some("http://elsewhere/info")));
    }
}
