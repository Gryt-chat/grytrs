//! `electron/updateFeedPin.ts`: which release a pressed Check for Updates points at, and what
//! to say when GitHub can't be asked.

use crate::semver;

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Pinned { release: Release, version: String, skipped: Vec<String> },
    NothingNewer,
    NoneInstallable { skipped: Vec<String> },
}

fn without_v(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

/// `versionToBeat`. A pending variant switch, or leaving beta, wants a release that isn't newer.
pub fn version_to_beat(current: &str, want_prerelease: bool, variant_switch_pending: bool) -> String {
    if variant_switch_pending || (!want_prerelease && semver::prerelease(current).is_some()) {
        return "0.0.0".into();
    }
    current.to_string()
}

/// `chooseFeedRelease`: newest first, and the first that has its files up.
pub fn choose_feed_release(
    releases: &[Release],
    current: &str,
    want_prerelease: bool,
    variant_switch_pending: bool,
    is_installable: &mut dyn FnMut(&Release) -> bool,
) -> Choice {
    let floor = version_to_beat(current, want_prerelease, variant_switch_pending);
    let mut candidates: Vec<(&Release, String)> = releases
        .iter()
        .filter(|r| !r.draft && (want_prerelease || !r.prerelease))
        .map(|r| (r, without_v(&r.tag_name).to_string()))
        .filter(|(_, v)| semver::valid(v).is_some() && semver::gt(v, &floor))
        .collect();
    candidates.sort_by(|a, b| semver::rcompare(&a.1, &b.1).unwrap_or(std::cmp::Ordering::Equal));
    if candidates.is_empty() {
        return Choice::NothingNewer;
    }
    let mut skipped = Vec::new();
    for (release, version) in candidates {
        if is_installable(release) {
            return Choice::Pinned { release: release.clone(), version, skipped };
        }
        skipped.push(version);
    }
    Choice::NoneInstallable { skipped }
}

/// `newerReleaseTags`: tags from releases.atom newer than `floor`, newest first, each once.
pub fn newer_release_tags(tags: &[String], floor: &str, want_prerelease: bool) -> Vec<(String, String)> {
    let mut seen: Vec<&String> = Vec::new();
    for t in tags {
        if !seen.contains(&t) {
            seen.push(t);
        }
    }
    let mut out: Vec<(String, String)> = seen
        .into_iter()
        .map(|t| (t.clone(), without_v(t).to_string()))
        .filter(|(_, v)| semver::valid(v).is_some() && semver::gt(v, floor))
        .filter(|(_, v)| want_prerelease || semver::prerelease(v).is_none())
        .collect();
    out.sort_by(|a, b| semver::rcompare(&a.1, &b.1).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// `rateLimitResetAt`: `retry-after` or a spent hour's `x-ratelimit-reset`, the later one.
/// Header names match case-blind and values come trimmed, as `Headers` gives them.
pub fn rate_limit_reset_at(headers: &[(&str, &str)], now: f64) -> Option<f64> {
    let get = |name: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim());
    let mut times = Vec::new();
    if let Some(r) = get("retry-after").filter(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())) {
        times.push(now + crate::js::string_to_number(r) * 1000.0);
    }
    let reset = get("x-ratelimit-reset").map_or(0.0, crate::js::string_to_number);
    if get("x-ratelimit-remaining") == Some("0") && reset > 0.0 {
        times.push(reset * 1000.0);
    }
    times.into_iter().reduce(f64::max)
}

/// `lookupFailedMessage`, with the reset rounded up to the minute.
pub fn lookup_failed_message(retry_at: Option<f64>, now: f64, format_time: &dyn Fn(f64) -> String) -> String {
    let could_not = "Couldn't check GitHub for updates right now.";
    match retry_at {
        Some(at) if at > now => format!("{could_not} Try again after {}.", format_time((at / 60_000.0).ceil() * 60_000.0)),
        _ => format!("{could_not} Try again in a few minutes."),
    }
}
