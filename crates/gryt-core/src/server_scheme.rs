use std::collections::BTreeMap;

pub const KEY: &str = "serverSchemeOverrides";
const PROBE_SECS: u64 = 8;

fn read(stored: Option<&str>) -> BTreeMap<String, String> {
    stored.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

pub fn plain_first(host: &str) -> bool {
    !crate::invites::is_public_host(host)
}

pub fn remembered(stored: Option<&str>, host: &str) -> Option<bool> {
    read(stored).get(host).map(|s| s == "https").filter(|&secure| secure || plain_first(host))
}

pub fn remember(stored: Option<&str>, host: &str, secure: bool) -> String {
    let mut all = read(stored);
    if secure || plain_first(host) {
        all.insert(host.into(), if secure { "https" } else { "http" }.into());
    } else {
        all.remove(host);
    }
    serde_json::to_string(&all).unwrap_or_default()
}

pub fn answer_over_plain(status: u16, location: Option<&str>) -> bool {
    (300..400).contains(&status) && location.is_some_and(|l| l.starts_with("https://"))
}

pub async fn probe(host: &str) -> Option<bool> {
    let attempt = |scheme: &str| {
        let url = format!("{scheme}://{host}/info");
        async move { tokio::time::timeout(std::time::Duration::from_secs(PROBE_SECS), crate::http::get(&url, 64 * 1024)).await.ok()?.ok() }
    };
    if !plain_first(host) {
        return attempt("https").await.map(|_| true);
    }
    if let Some(r) = attempt("http").await {
        return Some(answer_over_plain(r.status, r.location.as_deref()));
    }
    attempt("https").await.map(|_| true)
}

pub async fn pick(host: &str, read: impl Fn() -> Option<String>, save: impl FnOnce(String)) -> bool {
    if let Some(secure) = remembered(read().as_deref(), host) {
        return secure;
    }
    let Some(found) = probe(host).await else { return false };
    save(remember(read().as_deref(), host, found));
    found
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

    #[test]
    fn plain_is_never_kept_for_a_public_host() {
        assert!(plain_first("localhost:5001") && plain_first("192.168.1.42:5001") && plain_first("box.local") && plain_first("[fe80::1]:5000"));
        assert!(!plain_first("gryt.chat") && !plain_first("8.8.8.8:5000"));
        let stored = remember(None, "gryt.chat", true);
        assert_eq!(remembered(Some(&remember(Some(&stored), "gryt.chat", false)), "gryt.chat"), None);
        assert_eq!(remembered(Some(r#"{"gryt.chat":"http"}"#), "gryt.chat"), None);
        assert_eq!(remembered(Some(r#"{"gryt.chat":"https"}"#), "gryt.chat"), Some(true));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_remembered_scheme_is_used_without_asking_and_a_silent_host_is_plain() {
        let stored = remember(None, "127.0.0.1:1", true);
        assert!(pick("127.0.0.1:1", || Some(stored.clone()), |_| panic!("nothing new to save")).await);
        let saved = std::cell::Cell::new(false);
        assert!(!pick("127.0.0.1:1", || None, |_| saved.set(true)).await);
        assert!(!saved.get());
    }
}
