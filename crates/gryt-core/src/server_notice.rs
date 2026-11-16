//! `useServerNotice.ts` and the copy in `ServerNoticePanel.tsx`: something a
//! server needs one person to see. The server sends a kind and a version.
//! Every word on screen is here, so nothing it sends can put a sentence or a
//! link in front of somebody.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// A Windows build that downloads updates and installs none of them.
    OutdatedClient { version: String },
}

impl Notice {
    pub fn kind(&self) -> &'static str {
        match self {
            Notice::OutdatedClient { .. } => "outdated_client",
        }
    }
}

/// `x.y.z`, each part up to four digits. Checked again here rather than
/// trusted: the server's check guards against a bug, this one against the
/// server.
pub fn is_plain_version(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `parseServerNotice`. Anything this build won't render is dropped in silence.
pub fn parse(payload: &Value) -> Option<Notice> {
    let obj = payload.as_object()?;
    match obj.get("kind")?.as_str()? {
        "outdated_client" => {
            let version = obj.get("version")?.as_str()?;
            is_plain_version(version).then(|| Notice::OutdatedClient { version: version.to_string() })
        }
        _ => None,
    }
}

pub const INSTALLER_URL: &str = "https://gryt.chat/download?os=windows";
pub const INSTRUCTIONS_URL: &str = "https://docs.gryt.chat/docs/use/updates";

pub struct Copy {
    pub title: &'static str,
    pub body: String,
    pub detail: &'static str,
    pub action: (&'static str, &'static str),
    pub more: (&'static str, &'static str),
}

/// `copyFor`.
pub fn copy(notice: &Notice) -> Copy {
    match notice {
        Notice::OutdatedClient { version } => Copy {
            title: "This client can't update itself",
            body: format!(
                "Gryt {version} on Windows downloads every new release and installs none of them. Installing is the step that fails, so it can't repair itself."
            ),
            detail: "Download the current installer, close Gryt including the tray icon, and run it. Updates work on their own again afterwards, and your settings and servers are untouched.",
            action: ("Download the installer", INSTALLER_URL),
            more: ("Full instructions", INSTRUCTIONS_URL),
        },
    }
}

/// "From **name**, only to you": the parts either side of the bold name.
pub fn from_line(server_name: &str) -> (&'static str, String, &'static str) {
    ("From ", server_name.to_string(), ", only to you")
}

/// The fallback chain for the name in that line.
pub fn server_label(name: &str, host: &str) -> String {
    if !name.is_empty() {
        name.to_string()
    } else if !host.is_empty() {
        host.to_string()
    } else {
        "this server".to_string()
    }
}

/// One notice per server at most, and what has been dismissed, per host and
/// kind. A second notice replaces the first rather than stacking.
#[derive(Debug, Clone, Default)]
pub struct Store {
    held: HashMap<String, Notice>,
    dismissed: HashSet<String>,
}

fn key(host: &str, kind: &str) -> String {
    format!("{host}:{kind}")
}

impl Store {
    /// `setServerNotice`. True when it was kept.
    pub fn set(&mut self, host: &str, payload: &Value) -> bool {
        let Some(notice) = parse(payload) else { return false };
        if self.dismissed.contains(&key(host, notice.kind())) {
            return false;
        }
        self.held.insert(host.to_string(), notice);
        true
    }

    pub fn get(&self, host: &str) -> Option<&Notice> {
        self.held.get(host)
    }

    /// For good, and the server isn't told.
    pub fn dismiss(&mut self, host: &str, kind: &str) {
        self.dismissed.insert(key(host, kind));
        self.held.remove(host);
    }

    /// On leaving a server. What was dismissed stays dismissed.
    pub fn clear(&mut self, host: &str) {
        self.held.remove(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_plain_version_passes() {
        assert!(is_plain_version("1.4.2"));
        assert!(is_plain_version("2026.12.0"));
        assert!(!is_plain_version("1.4"));
        assert!(!is_plain_version("1.4.2-beta.1"));
        assert!(!is_plain_version("12345.0.0"));
        assert!(!is_plain_version("1.4.2 click here"));
        assert!(!is_plain_version("１.4.2"));
    }

    #[test]
    fn unknown_or_malformed_notices_are_dropped() {
        assert_eq!(
            parse(&json!({ "kind": "outdated_client", "version": "1.4.2" })),
            Some(Notice::OutdatedClient { version: "1.4.2".into() })
        );
        assert_eq!(parse(&json!({ "kind": "outdated_client", "version": "see gryt.example" })), None);
        assert_eq!(parse(&json!({ "kind": "outdated_client" })), None);
        assert_eq!(parse(&json!({ "kind": "anything", "version": "1.0.0" })), None);
        assert_eq!(parse(&json!("outdated_client")), None);
    }

    #[test]
    fn the_copy_carries_only_the_version() {
        let c = copy(&Notice::OutdatedClient { version: "1.4.2".into() });
        assert_eq!(c.title, "This client can't update itself");
        assert!(c.body.starts_with("Gryt 1.4.2 on Windows downloads"));
        assert_eq!(c.action.1, INSTALLER_URL);
    }

    #[test]
    fn a_second_notice_replaces_the_first() {
        let mut s = Store::default();
        assert!(s.set("a", &json!({ "kind": "outdated_client", "version": "1.0.0" })));
        assert!(s.set("a", &json!({ "kind": "outdated_client", "version": "1.0.1" })));
        assert_eq!(s.get("a"), Some(&Notice::OutdatedClient { version: "1.0.1".into() }));
        assert!(s.get("b").is_none());
    }

    #[test]
    fn a_dismissed_kind_stays_gone_on_that_host_only() {
        let mut s = Store::default();
        let n = json!({ "kind": "outdated_client", "version": "1.0.0" });
        s.set("a", &n);
        s.dismiss("a", "outdated_client");
        assert!(s.get("a").is_none());
        assert!(!s.set("a", &n));
        assert!(s.set("b", &n));
        s.clear("b");
        assert!(s.get("b").is_none());
    }

    #[test]
    fn the_name_falls_back_to_the_host() {
        assert_eq!(server_label("Bokhylla", "h"), "Bokhylla");
        assert_eq!(server_label("", "127.0.0.1:5099"), "127.0.0.1:5099");
        assert_eq!(server_label("", ""), "this server");
    }
}
