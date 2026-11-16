//! `lib/securityNotices.ts` and `compareVersions` out of
//! `components/whatsNewSince.ts`: the security fixes the site publishes in
//! `changelog.json`, and which servers they apply to.
//!
//! A malformed notice is dropped rather than guessed at, which is the same
//! rule the site's own check uses, so a hand-edited file cannot smuggle in
//! something odd.

use serde::Deserialize;

/// One entry of `securityNotices`, once it has been checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    /// "server", "voice", "images" or "app". Only "server" is acted on.
    pub surface: String,
    /// The first release with the fix.
    pub fixed_in: String,
    pub title: String,
    pub url: String,
    pub published: String,
}

/// What the banner draws for one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerNotice {
    /// The highest `fixedIn` this server is below, so one update covers every
    /// notice.
    pub fixed_in: String,
    /// The notice to read about: the highest fix nobody here has dismissed.
    pub url: String,
    pub title: String,
    /// Every notice this server is below. Dismissing hides them all.
    pub ids: Vec<String>,
}

/// As the feed has them, before checking.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawNotice {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(rename = "fixedIn", default)]
    pub fixed_in: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
}

/// `^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$`.
fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

/// `^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$`.
fn parse(version: &str) -> Option<Version> {
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let mut parts = core.split('.');
    let mut out = [0u64; 3];
    for slot in &mut out {
        let part = parts.next()?;
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre {
        None => Vec::new(),
        Some(pre) => {
            if pre.is_empty()
                || !pre
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            {
                return None;
            }
            pre.split('.').map(str::to_string).collect()
        }
    };
    Some(Version { core: out, pre })
}

pub fn is_version(value: &str) -> bool {
    parse(value).is_some()
}

/// Semver precedence: a prerelease sits below its release, and numeric parts
/// compare as numbers. None when either side is not a version, which is what
/// the `NaN` there means.
pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (x, y) = (parse(a)?, parse(b)?);
    for i in 0..3 {
        if x.core[i] != y.core[i] {
            return Some(x.core[i].cmp(&y.core[i]));
        }
    }
    // A release beats a prerelease of the same core.
    if x.pre.is_empty() || y.pre.is_empty() {
        return Some(y.pre.len().cmp(&x.pre.len()));
    }
    for i in 0..x.pre.len().max(y.pre.len()) {
        let (p, q) = (x.pre.get(i), y.pre.get(i));
        match (p, q) {
            (None, _) => return Some(Ordering::Less),
            (_, None) => return Some(Ordering::Greater),
            (Some(p), Some(q)) if p == q => continue,
            (Some(p), Some(q)) => {
                let pn = !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
                let qn = !q.is_empty() && q.chars().all(|c| c.is_ascii_digit());
                return Some(match (pn, qn) {
                    (true, true) => p
                        .parse::<u64>()
                        .unwrap_or(0)
                        .cmp(&q.parse::<u64>().unwrap_or(0)),
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (false, false) => p.cmp(q),
                });
            }
        }
    }
    Some(Ordering::Equal)
}

/// The notices this build can act on. A malformed one is dropped.
pub fn parse_notices(raw: &[RawNotice]) -> Vec<Notice> {
    raw.iter()
        .filter_map(|entry| {
            let id = entry.id.as_deref()?;
            if !valid_id(id) {
                return None;
            }
            let surface = entry.surface.as_deref()?;
            let fixed_in = entry.fixed_in.as_deref().filter(|v| is_version(v))?;
            let url = entry.url.as_deref().filter(|u| u.starts_with("https://"))?;
            Some(Notice {
                id: id.to_string(),
                surface: surface.to_string(),
                fixed_in: fixed_in.to_string(),
                title: entry.title.clone().unwrap_or_default(),
                url: url.to_string(),
                published: entry.published.clone().unwrap_or_default(),
            })
        })
        .collect()
}

/// The later of two notices by `fixedIn`. The first wins a tie, and the list
/// is newest first.
fn higher<'a>(a: &'a Notice, b: &'a Notice) -> &'a Notice {
    match compare_versions(&b.fixed_in, &a.fixed_in) {
        Some(std::cmp::Ordering::Greater) => b,
        _ => a,
    }
}

/// What to tell whoever manages a server running `version`, or nothing. A
/// server that reports no version, or one this cannot read, gets nothing.
pub fn notice_for_server(
    notices: &[Notice],
    version: Option<&str>,
    dismissed: &[String],
) -> Option<ServerNotice> {
    let version = version.filter(|v| is_version(v))?;
    let below: Vec<&Notice> = notices
        .iter()
        .filter(|n| {
            n.surface == "server"
                && compare_versions(version, &n.fixed_in) == Some(std::cmp::Ordering::Less)
        })
        .collect();
    let undismissed: Vec<&Notice> = below
        .iter()
        .copied()
        .filter(|n| !dismissed.contains(&n.id))
        .collect();
    let read = undismissed.into_iter().reduce(higher)?;
    let highest = below.iter().copied().reduce(higher)?;
    Some(ServerNotice {
        fixed_in: highest.fixed_in.clone(),
        url: read.url.clone(),
        title: read.title.clone(),
        ids: below.iter().map(|n| n.id.clone()).collect(),
    })
}

/// A server this app hosts is updated along with the app, so it says to
/// update Gryt.
pub fn notice_text(fixed_in: &str, hosted_here: bool) -> String {
    if hosted_here {
        format!(
            "This server has a known security issue. Update Gryt and it\u{2019}ll run {fixed_in} or later."
        )
    } else {
        format!("This server has a known security issue. Update it to {fixed_in} or later.")
    }
}

/// The owner, and anyone holding the owner or admin role. By role rather than
/// a permission, because the servers most in need of this predate the newer
/// ones.
pub fn manages_server(is_owner: bool, role: &str) -> bool {
    is_owner || role == "owner" || role == "admin"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    fn notice(id: &str, fixed_in: &str) -> Notice {
        Notice {
            id: id.into(),
            surface: "server".into(),
            fixed_in: fixed_in.into(),
            title: format!("Fix {id}"),
            url: format!("https://gryt.chat/security/{id}"),
            published: String::new(),
        }
    }

    #[test]
    fn versions_compare_by_semver_precedence() {
        assert_eq!(compare_versions("1.2.3", "1.2.4"), Some(Ordering::Less));
        assert_eq!(compare_versions("1.10.0", "1.9.0"), Some(Ordering::Greater));
        assert_eq!(compare_versions("2.0.0", "2.0.0"), Some(Ordering::Equal));
        // A prerelease sits below its release.
        assert_eq!(
            compare_versions("1.2.3-beta.1", "1.2.3"),
            Some(Ordering::Less)
        );
        // Numeric prerelease parts compare as numbers, not as text.
        assert_eq!(
            compare_versions("1.2.3-beta.2", "1.2.3-beta.10"),
            Some(Ordering::Less)
        );
        // And a numeric part sits below an alphabetic one.
        assert_eq!(
            compare_versions("1.2.3-1", "1.2.3-alpha"),
            Some(Ordering::Less)
        );
        assert_eq!(compare_versions("not a version", "1.0.0"), None);
    }

    #[test]
    fn a_malformed_notice_is_dropped_rather_than_guessed_at() {
        let raw = vec![
            RawNotice {
                id: Some("GRYT-1".into()),
                surface: Some("server".into()),
                fixed_in: Some("1.2.0".into()),
                url: Some("https://gryt.chat/a".into()),
                ..Default::default()
            },
            // http, not https.
            RawNotice {
                id: Some("GRYT-2".into()),
                surface: Some("server".into()),
                fixed_in: Some("1.3.0".into()),
                url: Some("http://gryt.chat/b".into()),
                ..Default::default()
            },
            // Not a version.
            RawNotice {
                id: Some("GRYT-3".into()),
                surface: Some("server".into()),
                fixed_in: Some("soon".into()),
                url: Some("https://gryt.chat/c".into()),
                ..Default::default()
            },
            // An id with a character the rule does not allow.
            RawNotice {
                id: Some("../etc".into()),
                surface: Some("server".into()),
                fixed_in: Some("1.4.0".into()),
                url: Some("https://gryt.chat/d".into()),
                ..Default::default()
            },
        ];
        let out = parse_notices(&raw);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "GRYT-1");
    }

    #[test]
    fn one_update_covers_every_notice_the_server_is_below() {
        let notices = vec![notice("a", "1.2.0"), notice("b", "1.5.0"), notice("c", "1.3.0")];
        let found = notice_for_server(&notices, Some("1.1.0"), &[]).expect("below all three");
        assert_eq!(found.fixed_in, "1.5.0", "the highest fix");
        assert_eq!(found.ids.len(), 3, "dismissing hides them all");
    }

    #[test]
    fn a_dismissed_notice_stops_being_the_one_to_read() {
        let notices = vec![notice("a", "1.2.0"), notice("b", "1.5.0")];
        let found =
            notice_for_server(&notices, Some("1.1.0"), &["b".to_string()]).expect("a is left");
        assert_eq!(found.url, "https://gryt.chat/security/a");
        // But the version to update to is still the highest.
        assert_eq!(found.fixed_in, "1.5.0");
        // Both dismissed and there is nothing to say.
        assert!(notice_for_server(&notices, Some("1.1.0"), &["a".into(), "b".into()]).is_none());
    }

    #[test]
    fn a_current_server_and_an_unreadable_version_both_get_nothing() {
        let notices = vec![notice("a", "1.2.0")];
        assert!(notice_for_server(&notices, Some("1.2.0"), &[]).is_none());
        assert!(notice_for_server(&notices, Some("2.0.0"), &[]).is_none());
        assert!(notice_for_server(&notices, None, &[]).is_none());
        assert!(notice_for_server(&notices, Some("dev"), &[]).is_none());
    }

    #[test]
    fn only_the_server_surface_is_acted_on() {
        let mut voice = notice("v", "9.0.0");
        voice.surface = "voice".into();
        assert!(notice_for_server(&[voice], Some("1.0.0"), &[]).is_none());
    }

    #[test]
    fn who_sees_it() {
        assert!(manages_server(true, "member"));
        assert!(manages_server(false, "owner"));
        assert!(manages_server(false, "admin"));
        assert!(!manages_server(false, "member"));
    }

    #[test]
    fn the_wording_changes_when_gryt_hosts_the_server() {
        assert!(notice_text("1.5.0", false).contains("Update it to 1.5.0"));
        assert!(notice_text("1.5.0", true).contains("Update Gryt"));
    }
}
