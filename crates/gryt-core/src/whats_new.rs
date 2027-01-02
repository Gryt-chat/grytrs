use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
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
    #[serde(default)]
    pub sponsor: Option<String>,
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
    fn thanks_bolds_only_the_name() {
        let (text, name) = thanks("Mira");
        assert_eq!(text, "Thanks to Mira for sponsoring this release.");
        assert_eq!(&text[name[0].clone()], "Mira");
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

pub const KIND_ORDER: [&str; 4] = ["security", "new", "changed", "fixed"];

pub fn kind_label(kind: &str) -> &str {
    match kind {
        "new" => tr("New"),
        "fixed" => tr("Fixed"),
        "changed" => tr("Changed"),
        "security" => tr("Security"),
        other => other,
    }
}

pub fn ordered(changes: &[Change]) -> Vec<Change> {
    let mut kinds: Vec<&str> = Vec::new();
    for c in changes {
        if !kinds.contains(&c.kind.as_str()) {
            kinds.push(&c.kind);
        }
    }
    let order: Vec<&str> = KIND_ORDER
        .iter()
        .copied()
        .filter(|k| kinds.contains(k))
        .chain(kinds.iter().copied().filter(|k| !KIND_ORDER.contains(k)))
        .collect();
    order.into_iter().flat_map(|k| changes.iter().filter(move |c| c.kind == k).cloned()).collect()
}

pub const AREAS: [(&str, Msg); 14] = [
    ("browser", msg("Browser")),
    ("voice", msg("Voice & video")),
    ("screen", msg("Screen sharing")),
    ("chat", msg("Chat")),
    ("dms", msg("Direct messages")),
    ("people", msg("Friends & profiles")),
    ("notifications", msg("Notifications")),
    ("servers", msg("Servers & invites")),
    ("looks", msg("Themes & looks")),
    ("bots", msg("Bots & plugins")),
    ("account", msg("Account & devices")),
    ("settings", msg("Settings & app")),
    ("phone", msg("Phone")),
    ("self-hosting", msg("Self-hosting")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaGroup {
    pub area: String,
    pub label: String,
    pub changes: Vec<Change>,
}

pub fn grouped(changes: &[Change]) -> Vec<AreaGroup> {
    let area_of = |c: &Change| c.area.clone().unwrap_or_default();
    let mut present: Vec<String> = Vec::new();
    for c in changes {
        let a = area_of(c);
        if !present.contains(&a) {
            present.push(a);
        }
    }
    let known: Vec<String> = AREAS.iter().map(|(a, _)| a.to_string()).filter(|a| present.contains(a)).collect();
    let unknown: Vec<String> = present.iter().filter(|a| !a.is_empty() && !AREAS.iter().any(|(k, _)| k == a)).cloned().collect();
    let none = present.iter().any(|a| a.is_empty()).then(String::new);
    known
        .into_iter()
        .chain(unknown)
        .chain(none)
        .map(|area| AreaGroup {
            label: AREAS.iter().find(|(k, _)| *k == area).map(|(_, l)| tr(*l).to_string()).unwrap_or_else(|| if area.is_empty() { tr("Other").into() } else { area.clone() }),
            changes: changes.iter().filter(|c| area_of(c) == area).cloned().collect(),
            area,
        })
        .collect()
}

pub fn readable_date(iso: &str) -> String {
    let parts: Vec<u32> = iso.split('-').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [y, m @ 1..=12, d] if *y > 0 && *d > 0 => crate::lang::dates::Moment::day(i64::from(*y), *m as usize, i64::from(*d)).show(crate::lang::tr("{month} {day}")),
        _ => iso.to_string(),
    }
}

pub fn ahead_line(count: usize, capped: bool, latest: &str) -> String {
    if count == 0 {
        trf!("The newest is {version}", version = latest)
    } else if capped {
        trn!(count, "The newest {count} release, up to {version}", "The newest {count} releases, up to {version}", version = latest)
    } else {
        trn!(count, "{count} newer release, up to {version}", "{count} newer releases, up to {version}", version = latest)
    }
}

pub fn greeting(several: bool, since: Option<&str>) -> String {
    match since.filter(|_| several) {
        Some(v) => trf!("What\u{2019}s new since {version}", version = v),
        None => tr("Here\u{2019}s what\u{2019}s new in Gryt Chat").into(),
    }
}

pub fn meta(releases: &[Release], several: bool, capped: bool) -> String {
    match (several, releases.first()) {
        (false, Some(r)) => format!("{} \u{b7} {}", r.version, readable_date(&r.date)),
        _ if capped => trn!(releases.len(), "The {count} newest release", "The {count} newest releases"),
        _ => trn!(releases.len(), "{count} release", "{count} releases"),
    }
}

pub fn version_heading(r: &Release) -> String {
    format!("{} \u{b7} {}", r.version, readable_date(&r.date))
}

pub fn blog_href(post: &str) -> String {
    format!("https://gryt.chat/blog/{post}")
}

pub fn foot_link(several: bool, newest: &str, changelog_href: Option<&str>) -> (String, &'static str) {
    if several {
        (changelog_href.unwrap_or("https://gryt.chat/changelog").to_string(), tr("Full changelog"))
    } else {
        (format!("https://gryt.chat/changelog/{newest}"), tr("Read more"))
    }
}

pub const READ_POST: Msg = msg("Read the post");

// The thank-you line and the byte range of the sponsor's name, which is set bold.
pub fn thanks(sponsor: &str) -> (String, Vec<std::ops::Range<usize>>) {
    crate::spans!("Thanks to {sponsor} for sponsoring this release.", sponsor)
}
pub const DONE: Msg = msg("Done");
pub const SECURITY: Msg = msg("Security");
pub const NOT_YET: Msg = msg("Not on this server yet");

pub const HOW_TO_UPDATE: Msg = msg("How to update");
pub const HOSTED_HERE: Msg = msg("This app hosts the server, so there\u{2019}s nothing to do. It updates by itself.");
pub const DEPENDS: Msg = msg("It depends on how the server is run.");
pub const ROUTES: &[(Msg, Option<Msg>, &str, Option<&str>)] = &[
    (msg("Gryt CLI"), None, "gryt pull <server>", Some("gryt list")),
    (msg("Docker Compose"), Some(msg("In the folder with the compose file:")), "docker compose pull\ndocker compose up -d", None),
    (msg("Gryt desktop app"), Some(msg("Nothing to do. It updates by itself.")), "", None),
];
pub const SHOWS_THE_NAME: Msg = msg("{command} shows the name.");
pub const UPDATED: Msg = msg("Gryt updated");
pub const NO_NOTES: Msg = msg("No notes for this version yet.");
pub const NO_NOTES_YET: Msg = msg("There aren\u{2019}t any notes for these releases yet.");
pub const SERVER_CHANGELOG: &str = "https://gryt.chat/changelog?surface=server";

pub fn chip(latest: &str) -> String {
    format!("v{latest}")
}

pub fn server_runs(running: &str) -> String {
    trf!("This server runs {version}", version = running)
}

pub fn ahead_lead(latest: &str) -> String {
    trf!("None of this is on the server yet. Updating to {version} adds all of it.", version = latest)
}

#[cfg(test)]
mod dialog_tests {
    use super::*;

    fn c(kind: &str, area: Option<&str>, text: &str) -> Change {
        Change { kind: kind.into(), area: area.map(Into::into), text: text.into(), thanks: None }
    }

    #[test]
    fn kinds_order_security_first_and_keep_unknowns_last() {
        let list = [c("fixed", None, "a"), c("odd", None, "b"), c("security", None, "c"), c("new", None, "d")];
        let texts: Vec<String> = ordered(&list).into_iter().map(|c| c.text).collect();
        assert_eq!(texts, ["c", "d", "a", "b"]);
    }

    #[test]
    fn areas_follow_the_site_order_with_other_last() {
        let list = [c("new", None, "x"), c("new", Some("mystery"), "y"), c("new", Some("chat"), "z"), c("new", Some("voice"), "w"), c("new", Some("browser"), "v")];
        let labels: Vec<String> = grouped(&list).into_iter().map(|g| g.label).collect();
        assert_eq!(labels, ["Browser", "Voice & video", "Chat", "mystery", "Other"]);
    }

    #[test]
    fn dates_and_lines() {
        assert_eq!(readable_date("2026-09-08"), "September 8");
        assert_eq!(readable_date("soon"), "soon");
        assert_eq!(ahead_line(0, false, "1.2.0"), "The newest is 1.2.0");
        assert_eq!(ahead_line(1, false, "1.2.0"), "1 newer release, up to 1.2.0");
        assert_eq!(greeting(true, Some("1.1.0")), "What\u{2019}s new since 1.1.0");
        assert_eq!(greeting(false, Some("1.1.0")), "Here\u{2019}s what\u{2019}s new in Gryt Chat");
    }
}
