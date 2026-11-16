//! `lib/serverDoctor.ts`: what is broken between here and one server, in
//! connection order, so the first failure is the one to act on and anything
//! after it is reported as untested.
//!
//! The pure half is here — the check model, the URL rules and the summary.
//! Running the probes is the app's, because a browser and a native client
//! reach a server differently.

pub const DOCS: &str = "https://docs.gryt.chat/docs/use/troubleshooting";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckId {
    ServerHttp,
    ServerSocket,
    SfuHttp,
    SfuWs,
    Media,
    Call,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Running,
    Pass,
    Warn,
    Fail,
    Skipped,
}

/// Per-address findings, for the checks that try more than one.
#[derive(Debug, Clone, PartialEq)]
pub struct Address {
    pub address: String,
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub id: CheckId,
    pub label: &'static str,
    pub status: Status,
    /// One line saying what happened. Shown whether it passed or not.
    pub detail: Option<String>,
    pub addresses: Vec<Address>,
    /// The anchor in the troubleshooting guide that covers this failure.
    pub help: Option<(&'static str, String)>,
}

pub fn help_server() -> (&'static str, String) {
    ("Server unreachable", format!("{DOCS}#websocket-connection-fails"))
}

pub fn help_sfu() -> (&'static str, String) {
    ("SFU connection fails", format!("{DOCS}#sfu-connection-fails"))
}

/// `initialChecks`, in the order the connection runs them.
pub fn initial_checks() -> Vec<Check> {
    [
        (CheckId::ServerHttp, "Server reachable"),
        (CheckId::ServerSocket, "Server connection"),
        (CheckId::SfuHttp, "Voice signalling reachable"),
        (CheckId::SfuWs, "Voice signalling accepts a connection"),
        (CheckId::Media, "Voice and video path"),
        (CheckId::Call, "A real call to this server"),
    ]
    .into_iter()
    .map(|(id, label)| Check {
        id,
        label,
        status: Status::Pending,
        detail: None,
        addresses: Vec::new(),
        help: None,
    })
    .collect()
}

/// One advertised address as a WebSocket URL. Not the voice engine's version,
/// which caches and falls back — the behaviour being diagnosed.
///
/// The browser's rule is that an https page may open only secure connections.
/// A native client is not a page, so `wss` here means the address asked for
/// it, and a bare IP or localhost is downgraded the way the engine's own
/// private-address check does.
pub fn sfu_ws_url(raw: &str) -> String {
    let (scheme, rest) = match raw.split_once("://") {
        Some((s, rest)) => (Some(s), rest),
        None => (None, raw),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let name = match host.rsplit_once(':') {
        Some((n, p)) if p.chars().all(|c| c.is_ascii_digit()) => n,
        _ => host,
    };
    let private = name == "localhost" || name.chars().all(|c| c.is_ascii_digit() || c == '.');
    let keeps_tls = scheme == Some("wss") && !private;
    let out = if keeps_tls { "wss" } else { "ws" };
    format!("{out}://{rest}")
}

/// `healthUrlFor`: the same address over http, with `/health` on the end.
pub fn health_url_for(ws_url: &str) -> String {
    let rest = ws_url
        .strip_prefix("wss://")
        .map(|r| format!("https://{r}"))
        .or_else(|| ws_url.strip_prefix("ws://").map(|r| format!("http://{r}")))
        .unwrap_or_else(|| ws_url.to_string());
    format!("{}/health", rest.trim_end_matches('/'))
}

/// `httpBase`: a bare host is plain http.
pub fn http_base(host: &str) -> String {
    if host.starts_with("http://") || host.starts_with("https://") {
        host.to_string()
    } else {
        format!("http://{host}")
    }
}

/// Whether an advertised voice address is really the Gryt server. A server
/// that points `SFU_PUBLIC_HOST` at itself is the one misconfiguration this
/// catches by name.
pub fn is_gryt_server_address(raw: &str, server_host: &str, service: Option<&str>) -> bool {
    if service.is_some_and(|s| s == "gryt-server") {
        return true;
    }
    let authority = |value: &str| {
        let rest = value.split_once("://").map(|(_, r)| r).unwrap_or(value);
        rest.split(['/', '?', '#']).next().unwrap_or("").to_string()
    };
    !server_host.is_empty() && authority(raw) == authority(server_host)
}

/// `signallingDetail`.
pub fn signalling_detail(reachable: usize, total: usize) -> String {
    if reachable == total {
        if total == 1 {
            "The address advertised for voice answers.".into()
        } else {
            format!("All {total} addresses advertised for voice answer.")
        }
    } else {
        format!(
            "{reachable} of {total} addresses advertised for voice answer from here. \
             That is normal when a server advertises a LAN address and a public one."
        )
    }
}

/// `summarise`: the first failure, else the first warning.
pub fn summarise(checks: &[Check]) -> Option<&Check> {
    checks
        .iter()
        .find(|c| c.status == Status::Fail)
        .or_else(|| checks.iter().find(|c| c.status == Status::Warn))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checks_run_in_connection_order() {
        let checks = initial_checks();
        assert_eq!(checks[0].id, CheckId::ServerHttp);
        assert_eq!(checks[1].id, CheckId::ServerSocket);
        assert_eq!(checks.last().unwrap().id, CheckId::Call);
        assert!(checks.iter().all(|c| c.status == Status::Pending));
    }

    #[test]
    fn a_private_address_is_not_kept_on_tls() {
        // A bare IP or localhost cannot hold a certificate, so wss is dropped
        // the way the engine's own private-address check drops it.
        assert_eq!(sfu_ws_url("wss://127.0.0.1:5005"), "ws://127.0.0.1:5005");
        assert_eq!(sfu_ws_url("wss://localhost:5005"), "ws://localhost:5005");
        // A real hostname keeps it.
        assert_eq!(sfu_ws_url("wss://sfu.gryt.chat"), "wss://sfu.gryt.chat");
        // And a bare address is plain ws.
        assert_eq!(sfu_ws_url("127.0.0.1:5005"), "ws://127.0.0.1:5005");
        assert_eq!(sfu_ws_url("ws://127.0.0.1:5005"), "ws://127.0.0.1:5005");
    }

    #[test]
    fn the_health_url_is_the_same_address_over_http() {
        assert_eq!(
            health_url_for("ws://127.0.0.1:5005"),
            "http://127.0.0.1:5005/health"
        );
        assert_eq!(
            health_url_for("wss://sfu.gryt.chat/"),
            "https://sfu.gryt.chat/health"
        );
    }

    #[test]
    fn an_sfu_pointed_at_the_gryt_server_is_named() {
        assert!(is_gryt_server_address(
            "ws://127.0.0.1:5099",
            "127.0.0.1:5099",
            None
        ));
        assert!(!is_gryt_server_address(
            "ws://127.0.0.1:5005",
            "127.0.0.1:5099",
            None
        ));
        // Or by what it says it is.
        assert!(is_gryt_server_address(
            "ws://elsewhere:9000",
            "127.0.0.1:5099",
            Some("gryt-server")
        ));
    }

    #[test]
    fn some_reachable_and_some_not_is_normal() {
        assert!(signalling_detail(2, 2).contains("All 2"));
        assert!(signalling_detail(1, 1).contains("The address"));
        let mixed = signalling_detail(1, 2);
        assert!(mixed.contains("1 of 2"));
        assert!(mixed.contains("LAN address and a public one"));
    }

    #[test]
    fn the_summary_is_the_first_failure_then_the_first_warning() {
        let mut checks = initial_checks();
        assert!(summarise(&checks).is_none());
        checks[2].status = Status::Warn;
        assert_eq!(summarise(&checks).unwrap().id, CheckId::SfuHttp);
        checks[3].status = Status::Fail;
        assert_eq!(
            summarise(&checks).unwrap().id,
            CheckId::SfuWs,
            "a failure beats a warning even when it is later"
        );
        checks[0].status = Status::Fail;
        assert_eq!(summarise(&checks).unwrap().id, CheckId::ServerHttp);
    }
}
