use std::collections::BTreeMap;

pub const KEY: &str = "serverSchemeOverrides";
const PROBE_SECS: u64 = 8;

fn read(stored: Option<&str>) -> BTreeMap<String, String> {
    stored.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

pub fn public_hosts_refuse_plain() -> bool {
    false
}

pub fn plain_first(host: &str) -> bool {
    !crate::invites::is_public_host(host)
}

pub fn plain_allowed(host: &str, remembered: Option<bool>) -> bool {
    plain_allowed_as(plain_first(host), remembered)
}

pub(crate) fn plain_allowed_as(lan: bool, remembered: Option<bool>) -> bool {
    lan || (remembered != Some(true) && !public_hosts_refuse_plain())
}

pub fn remembered(stored: Option<&str>, host: &str) -> Option<bool> {
    read(stored).get(host).map(|s| s == "https").filter(|&secure| secure || plain_first(host))
}

pub fn remember(stored: Option<&str>, host: &str, secure: bool) -> String {
    let mut all = read(stored);
    if secure || plain_first(host) {
        all.insert(host.into(), if secure { "https" } else { "http" }.into());
    }
    serde_json::to_string(&all).unwrap_or_default()
}

pub fn answer_over_plain(status: u16, location: Option<&str>) -> bool {
    (300..400).contains(&status) && location.is_some_and(|l| l.starts_with("https://"))
}

pub async fn probe(host: &str) -> Option<bool> {
    probe_as(host, plain_first(host)).await
}

async fn probe_as(host: &str, lan: bool) -> Option<bool> {
    let attempt = |scheme: &str| {
        let url = format!("{scheme}://{host}/info");
        async move { tokio::time::timeout(std::time::Duration::from_secs(PROBE_SECS), crate::http::get(&url, 64 * 1024)).await.ok()?.ok() }
    };
    if !lan {
        return attempt("https").await.map(|_| true);
    }
    if let Some(r) = attempt("http").await {
        return Some(answer_over_plain(r.status, r.location.as_deref()));
    }
    attempt("https").await.map(|_| true)
}

pub async fn pick(host: &str, read: impl Fn() -> Option<String>, save: impl FnOnce(String)) -> bool {
    pick_as(host, plain_first(host), read, save).await
}

async fn pick_as(host: &str, lan: bool, read: impl Fn() -> Option<String>, save: impl FnOnce(String)) -> bool {
    if let Some(secure) = remembered(read().as_deref(), host) {
        return secure;
    }
    let Some(found) = probe_as(host, lan).await else { return !plain_allowed_as(lan, None) };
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
        assert_eq!(remembered(Some(&remember(Some(&stored), "gryt.chat", false)), "gryt.chat"), Some(true), "plain never undoes https");
        assert_eq!(remembered(Some(&remember(None, "gryt.chat", false)), "gryt.chat"), None);
        assert_eq!(remembered(Some(&remember(Some(&stored), "10.0.0.2", false)), "10.0.0.2"), Some(false));
        assert!(plain_allowed("gryt.chat", None) && !plain_allowed("gryt.chat", Some(true)) && plain_allowed("10.0.0.2", Some(true)));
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

    #[tokio::test(flavor = "current_thread")]
    async fn a_public_host_is_only_asked_over_https() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let asked = std::thread::spawn(move || {
            let mut first = [0u8; 1];
            let mut seen = Vec::new();
            while let Ok((mut s, _)) = listener.accept() {
                let _ = std::io::Read::read(&mut s, &mut first);
                seen.push(first[0]);
                if seen.len() == 2 {
                    break;
                }
            }
            seen
        });
        assert_eq!(probe_as(&host, false).await, None);
        assert!(!pick_as(&host, false, || None, |_| panic!("nothing learned")).await);
        assert_eq!(asked.join().unwrap(), [0x16, 0x16], "both attempts were TLS");
    }
}
