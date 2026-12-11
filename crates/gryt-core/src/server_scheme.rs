use std::collections::BTreeMap;

pub const KEY: &str = "serverSchemeOverrides";
const PROBE_SECS: u64 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plain {
    Direct,
    Fallback,
    Never,
}

fn read(stored: Option<&str>) -> BTreeMap<String, String> {
    stored.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

pub fn plain(host: &str) -> Plain {
    use crate::invites as i;
    let ip = i::is_ip_literal(host);
    if i::is_loopback_host(host) || i::is_mdns_name(host) || (ip && !i::is_public_host(host)) {
        Plain::Direct
    } else if ip {
        Plain::Fallback
    } else {
        Plain::Never
    }
}

pub fn plain_first(host: &str) -> bool {
    plain(host) == Plain::Direct
}

pub(crate) fn plain_usable(p: Plain, remembered: Option<bool>) -> bool {
    p == Plain::Direct || (p == Plain::Fallback && remembered != Some(true))
}

pub fn remembered(stored: Option<&str>, host: &str) -> Option<bool> {
    remembered_as(stored, host, plain(host))
}

fn remembered_as(stored: Option<&str>, host: &str, p: Plain) -> Option<bool> {
    if p == Plain::Never {
        return Some(true);
    }
    read(stored).get(host).map(|s| s == "https").filter(|&secure| secure || p == Plain::Direct)
}

pub fn remember(stored: Option<&str>, host: &str, secure: bool) -> String {
    let mut all = read(stored);
    let p = plain(host);
    let secure = secure || p == Plain::Never;
    if secure || p == Plain::Direct {
        all.insert(host.into(), if secure { "https" } else { "http" }.into());
    }
    serde_json::to_string(&all).unwrap_or_default()
}

async fn https_answers(host: &str) -> bool {
    let url = format!("https://{host}/info");
    matches!(tokio::time::timeout(std::time::Duration::from_secs(PROBE_SECS), crate::http::get(&url, 64 * 1024)).await, Ok(Ok(_)))
}

pub async fn pick(host: &str, read: impl Fn() -> Option<String>, save: impl FnOnce(String)) -> bool {
    pick_as(host, plain(host), read, save).await
}

async fn pick_as(host: &str, p: Plain, read: impl Fn() -> Option<String>, save: impl FnOnce(String)) -> bool {
    if let Some(secure) = remembered_as(read().as_deref(), host, p) {
        return secure;
    }
    if p != Plain::Fallback || !https_answers(host).await {
        return false;
    }
    save(remember(read().as_deref(), host, true));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_addresses_get_their_rule() {
        for host in ["box.local", "box.local.", "box.local.:5000", "localhost.", "localhost.:5001", "a.localhost.", "box.local:5000", "localhost:5001", "a.localhost", "127.0.0.1", "192.168.1.42:5001", "10.0.0.2", "[fe80::1]:5000", "[::1]"] {
            assert_eq!(plain(host), Plain::Direct, "{host}");
        }
        for host in ["8.8.8.8:5000", "[2001:db8::1]:443"] {
            assert_eq!(plain(host), Plain::Fallback, "{host}");
        }
        for host in ["gryt.chat", "chat.example.com:5000", "box.lan", "nas", "router.home"] {
            assert_eq!(plain(host), Plain::Never, "{host}");
        }
    }

    #[test]
    fn the_answer_is_kept_per_host() {
        let stored = remember(None, "8.8.8.8", true);
        let stored = remember(Some(&stored), "10.0.0.2:5000", false);
        assert_eq!(remembered(Some(&stored), "8.8.8.8"), Some(true));
        assert_eq!(remembered(Some(&stored), "10.0.0.2:5000"), Some(false));
        assert_eq!(remembered(Some(&stored), "1.1.1.1"), None);
        assert_eq!(remembered(Some("not json"), "10.0.0.2"), None);
        assert_eq!(remembered(Some(&remember(Some(&stored), "8.8.8.8", false)), "8.8.8.8"), Some(true), "plain never undoes https on a public address");
        assert_eq!(remembered(Some(&remember(None, "8.8.8.8", false)), "8.8.8.8"), None, "nor is it kept for one");
    }

    #[test]
    fn stored_plain_for_a_hostname_becomes_https() {
        let old = r#"{"gryt.chat":"http"}"#;
        assert_eq!(remembered(Some(old), "gryt.chat"), Some(true));
        assert_eq!(remembered(None, "gryt.chat"), Some(true));
        assert_eq!(remember(Some(old), "gryt.chat", false), r#"{"gryt.chat":"https"}"#);
        assert_eq!(remembered(Some(r#"{"box.local":"http"}"#), "box.local"), Some(false));
        assert_eq!(remembered(Some(r#"{"box.local":"https"}"#), "box.local"), Some(true));
    }

    fn quiet_listener() -> (std::net::TcpListener, String) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let host = listener.local_addr().unwrap().to_string();
        (listener, host)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn lan_names_and_private_addresses_go_plain_without_asking() {
        assert!(!pick("box.local:5000", || None, |_| panic!("nothing to learn")).await);
        assert!(!pick("localhost:1", || None, |_| panic!("nothing to learn")).await);
        let (listener, host) = quiet_listener();
        assert!(!pick(&host, || None, |_| panic!("nothing to learn")).await);
        assert!(listener.accept().is_err(), "no https attempt");
        let stored = remember(None, &host, true);
        assert!(pick(&host, || Some(stored.clone()), |_| panic!("nothing new")).await);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_hostname_is_https_without_asking() {
        let (listener, host) = quiet_listener();
        assert!(pick_as(&host, Plain::Never, || Some(format!(r#"{{"{host}":"http"}}"#)), |_| panic!("nothing to learn")).await);
        assert!(listener.accept().is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_public_address_tries_https_then_goes_plain() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let asked = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut first = [0u8; 1];
            let _ = std::io::Read::read(&mut s, &mut first);
            first[0]
        });
        assert!(!pick_as(&host, Plain::Fallback, || None, |_| panic!("plain is not kept")).await);
        assert_eq!(asked.join().unwrap(), 0x16, "the one attempt was TLS");
    }
}
