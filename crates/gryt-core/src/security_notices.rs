use crate::lang::tr;
use crate::trf;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    pub surface: String,
    pub fixed_in: String,
    pub title: String,
    pub url: String,
    pub published: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerNotice {
    pub fixed_in: String,
    pub url: String,
    pub title: String,
    pub ids: Vec<String>,
}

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

pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (x, y) = (parse(a)?, parse(b)?);
    for i in 0..3 {
        if x.core[i] != y.core[i] {
            return Some(x.core[i].cmp(&y.core[i]));
        }
    }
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

fn higher<'a>(a: &'a Notice, b: &'a Notice) -> &'a Notice {
    match compare_versions(&b.fixed_in, &a.fixed_in) {
        Some(std::cmp::Ordering::Greater) => b,
        _ => a,
    }
}

pub fn notice_for_server(
    notices: &[Notice],
    version: Option<&str>,
    engine: Option<&str>,
    dismissed: &[String],
) -> Option<ServerNotice> {
    let version = version.filter(|v| is_version(v))?;
    // The Rust server counts its versions from 1.0, so the TS server's fixes say nothing about it.
    let surface = if engine == Some("rust") { "server-rs" } else { "server" };
    let below: Vec<&Notice> = notices
        .iter()
        .filter(|n| {
            n.surface == surface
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

const UNSUPPORTED: &str = "unsupported-server";

// Version and engine arrive together, so a version without an engine is the TS server.
pub fn unsupported_server(version: Option<&str>, engine: Option<&str>, dismissed: &[String]) -> Option<ServerNotice> {
    let old = version.is_some_and(is_version) && engine != Some("rust");
    (old && !dismissed.iter().any(|id| id == UNSUPPORTED)).then(|| ServerNotice {
        fixed_in: String::new(),
        url: "https://docs.gryt.chat/docs/host/move-to-rust".into(),
        title: String::new(),
        ids: vec![UNSUPPORTED.into()],
    })
}

pub fn notice_text(fixed_in: &str, hosted_here: bool) -> String {
    if fixed_in.is_empty() {
        tr("This server's version is no longer supported. Upgrade it to keep voice and video working.").into()
    } else if hosted_here {
        trf!(
            "This server has a known security issue. Update Gryt and it\u{2019}ll run {version} or later.", version = fixed_in
        )
    } else {
        trf!("This server has a known security issue. Update it to {version} or later.", version = fixed_in)
    }
}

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
        assert_eq!(
            compare_versions("1.2.3-beta.1", "1.2.3"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("1.2.3-beta.2", "1.2.3-beta.10"),
            Some(Ordering::Less)
        );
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
            RawNotice {
                id: Some("GRYT-2".into()),
                surface: Some("server".into()),
                fixed_in: Some("1.3.0".into()),
                url: Some("http://gryt.chat/b".into()),
                ..Default::default()
            },
            RawNotice {
                id: Some("GRYT-3".into()),
                surface: Some("server".into()),
                fixed_in: Some("soon".into()),
                url: Some("https://gryt.chat/c".into()),
                ..Default::default()
            },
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
        let found = notice_for_server(&notices, Some("1.1.0"), None, &[]).expect("below all three");
        assert_eq!(found.fixed_in, "1.5.0", "the highest fix");
        assert_eq!(found.ids.len(), 3, "dismissing hides them all");
    }

    #[test]
    fn a_dismissed_notice_stops_being_the_one_to_read() {
        let notices = vec![notice("a", "1.2.0"), notice("b", "1.5.0")];
        let found =
            notice_for_server(&notices, Some("1.1.0"), None, &["b".to_string()]).expect("a is left");
        assert_eq!(found.url, "https://gryt.chat/security/a");
        assert_eq!(found.fixed_in, "1.5.0");
        assert!(notice_for_server(&notices, Some("1.1.0"), None, &["a".into(), "b".into()]).is_none());
    }

    #[test]
    fn a_current_server_and_an_unreadable_version_both_get_nothing() {
        let notices = vec![notice("a", "1.2.0")];
        assert!(notice_for_server(&notices, Some("1.2.0"), None, &[]).is_none());
        assert!(notice_for_server(&notices, Some("2.0.0"), None, &[]).is_none());
        assert!(notice_for_server(&notices, None, None, &[]).is_none());
        assert!(notice_for_server(&notices, Some("dev"), None, &[]).is_none());
    }

    #[test]
    fn a_rust_server_only_hears_about_its_own_fixes() {
        let mut own = notice("r", "1.0.6");
        own.surface = "server-rs".into();
        let notices = vec![notice("a", "1.12.1"), own];
        assert_eq!(notice_for_server(&notices, Some("1.0.4"), Some("rust"), &[]).expect("below its own").ids, ["r"]);
        assert!(notice_for_server(&notices, Some("1.0.6"), Some("rust"), &[]).is_none());
        assert_eq!(notice_for_server(&notices, Some("1.0.4"), None, &[]).expect("an old TS server").ids, ["a"]);
    }

    #[test]
    fn only_the_server_surface_is_acted_on() {
        let mut voice = notice("v", "9.0.0");
        voice.surface = "voice".into();
        assert!(notice_for_server(&[voice], Some("1.0.0"), None, &[]).is_none());
    }

    #[test]
    fn only_a_server_that_isnt_rust_is_unsupported() {
        let shown = |version, engine, dismissed: &[String]| unsupported_server(version, engine, dismissed).is_some();
        assert!(shown(Some("1.16.0"), None, &[]));
        assert!(!shown(Some("1.1.31"), Some("rust"), &[]));
        assert!(!shown(None, None, &[]), "its details haven't come yet");
        assert!(!shown(Some("1.16.0"), None, &["unsupported-server".into()]));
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
