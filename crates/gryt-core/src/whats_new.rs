//! `whatsNewSince.ts`: which of the site's release lines to show, for the
//! app after an update and for a server that's behind.

use crate::security_notices::compare_versions;
use serde::Deserialize;
use std::cmp::Ordering;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Change {
    pub kind: String,
    #[serde(default)]
    pub area: Option<String>,
    pub text: String,
    #[serde(default)]
    pub thanks: Option<String>,
}

/// One release as `changelog.json` has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub line: String,
    #[serde(default)]
    pub changes: Option<Vec<Change>>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub note: Option<bool>,
    #[serde(default)]
    pub post: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
}

impl Release {
    fn beta(&self) -> bool {
        self.channel.as_deref() == Some("beta")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToShow {
    pub releases: Vec<Release>,
    pub since: Option<String>,
    pub capped: bool,
}

/// More than this and the dialog is a changelog, which the site already is.
pub const MAX_RELEASES: usize = 10;

fn core_of(version: &str) -> &str {
    version.split('-').next().unwrap_or(version)
}

fn above(a: &str, b: &str) -> bool {
    compare_versions(a, b) == Some(Ordering::Greater)
}

fn at_most(a: &str, b: &str) -> bool {
    matches!(compare_versions(a, b), Some(Ordering::Less | Ordering::Equal))
}

fn newest_first(mut list: Vec<Release>) -> Vec<Release> {
    let mut seen = std::collections::HashSet::new();
    list.retain(|r| seen.insert(r.version.clone()));
    list.sort_by(|a, b| compare_versions(&b.version, &a.version).unwrap_or(Ordering::Equal));
    list
}

/// Every beta of one version as one entry under the newest beta's version.
/// The folded entry has no line; its changes say it all.
pub fn fold_betas(newest_first: Vec<Release>) -> Vec<Release> {
    let mut out: Vec<Release> = Vec::new();
    for r in newest_first {
        let same = out.last().is_some_and(|last| r.beta() && last.beta() && core_of(&r.version) == core_of(&last.version));
        if !same {
            out.push(r);
            continue;
        }
        let last = out.last_mut().expect("checked");
        let mut changes = last.changes.clone().unwrap_or_default();
        let seen: std::collections::HashSet<String> = changes.iter().map(|c| c.text.clone()).collect();
        changes.extend(r.changes.unwrap_or_default().into_iter().filter(|c| !seen.contains(&c.text)));
        if !changes.is_empty() {
            last.line = String::new();
        }
        last.changes = Some(changes);
    }
    out
}

/// The releases between the one last seen and the one running. Beta lines
/// only reach a beta build, and anything odd falls back to the running one.
pub fn releases_to_show(app: &[Release], seen: Option<&str>, running: &str, beta: bool) -> ToShow {
    let Some(found) = app.iter().find(|r| r.version == running) else {
        return ToShow { releases: Vec::new(), since: None, capped: false };
    };
    let current = if found.beta() {
        let betas = app
            .iter()
            .filter(|r| r.beta() && core_of(&r.version) == core_of(running) && at_most(&r.version, running))
            .cloned()
            .collect();
        fold_betas(newest_first(betas)).into_iter().next().unwrap_or_else(|| found.clone())
    } else {
        found.clone()
    };
    let only = ToShow { releases: vec![current], since: None, capped: false };
    let Some(seen) = seen else { return only };
    let between = newest_first(
        app.iter()
            .filter(|r| beta || !r.beta() || r.version == running)
            .filter(|r| above(&r.version, seen) && at_most(&r.version, running))
            .cloned()
            .collect(),
    );
    if between.len() <= 1 {
        return only;
    }
    let folded = fold_betas(between);
    ToShow { capped: folded.len() > MAX_RELEASES, releases: folded.into_iter().take(MAX_RELEASES).collect(), since: Some(seen.into()) }
}

/// The lines after the version a server runs, up to the newest it could move to.
pub fn releases_ahead(list: &[Release], running: &str, latest: &str, beta: bool) -> (Vec<Release>, bool) {
    let ahead = newest_first(
        list.iter()
            .filter(|r| beta || !r.beta())
            .filter(|r| above(&r.version, running) && at_most(&r.version, latest))
            .cloned()
            .collect(),
    );
    let folded = fold_betas(ahead);
    let capped = folded.len() > MAX_RELEASES;
    (folded.into_iter().take(MAX_RELEASES).collect(), capped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(version: &str, channel: Option<&str>, changes: &[&str]) -> Release {
        Release {
            version: version.into(),
            line: format!("line {version}"),
            channel: channel.map(Into::into),
            changes: (!changes.is_empty()).then(|| changes.iter().map(|t| Change { kind: "new".into(), text: (*t).into(), ..Default::default() }).collect()),
            ..Default::default()
        }
    }

    fn versions(list: &[Release]) -> Vec<&str> {
        list.iter().map(|r| r.version.as_str()).collect()
    }

    #[test]
    fn a_fresh_seen_shows_the_running_one_alone() {
        let app = [r("1.2.0", None, &[]), r("1.1.0", None, &[])];
        let s = releases_to_show(&app, None, "1.2.0", false);
        assert_eq!((versions(&s.releases), s.since), (vec!["1.2.0"], None));
        assert!(releases_to_show(&app, None, "9.9.9", false).releases.is_empty());
    }

    #[test]
    fn between_skips_betas_on_a_stable_build_and_caps() {
        let mut app = vec![r("1.3.0", None, &[]), r("1.3.0-beta.1", Some("beta"), &["x"]), r("1.2.0", None, &[]), r("1.1.0", None, &[])];
        let s = releases_to_show(&app, Some("1.1.0"), "1.3.0", false);
        assert_eq!((versions(&s.releases), s.since.as_deref(), s.capped), (vec!["1.3.0", "1.2.0"], Some("1.1.0"), false));
        for i in 0..12 {
            app.push(r(&format!("1.0.{i}"), None, &[]));
        }
        let s = releases_to_show(&app, Some("0.9.0"), "1.3.0", false);
        assert_eq!((s.releases.len(), s.capped), (MAX_RELEASES, true));
    }

    #[test]
    fn betas_fold_into_the_newest() {
        let app = [r("2.0.0-beta.2", Some("beta"), &["b", "a"]), r("2.0.0-beta.1", Some("beta"), &["a", "c"])];
        let s = releases_to_show(&app, None, "2.0.0-beta.2", true);
        assert_eq!(s.releases.len(), 1);
        let texts: Vec<&str> = s.releases[0].changes.as_ref().unwrap().iter().map(|c| c.text.as_str()).collect();
        assert_eq!((s.releases[0].line.as_str(), texts), ("", vec!["b", "a", "c"]));
    }

    #[test]
    fn ahead_is_after_running_up_to_latest() {
        let list = [r("1.4.0", None, &[]), r("1.3.0", None, &[]), r("1.2.0", None, &[]), r("1.3.1-beta.1", Some("beta"), &[])];
        let (ahead, capped) = releases_ahead(&list, "1.2.0", "1.3.0", false);
        assert_eq!((versions(&ahead), capped), (vec!["1.3.0"], false));
    }
}
