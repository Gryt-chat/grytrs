//! The five things Gryt's updater asks of npm's `semver` 7: `valid`, `prerelease`, `compare`,
//! `gt` and `rcompare`, in its strict mode. Ours rather than a crate, per the dependency rule.

use std::cmp::Ordering;

const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const MAX_LENGTH: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ident {
    Num(u64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Vec<Ident>,
}

fn numeric(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse::<u64>().ok().filter(|n| *n <= MAX_SAFE_INTEGER)
}

/// `NUMERICIDENTIFIER | NONNUMERICIDENTIFIER`: no leading zero on a number, and anything
/// with a letter or dash is text.
fn pre_ident(s: &str) -> Option<Ident> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        if s.len() > 1 && s.starts_with('0') {
            return None;
        }
        // Past the safe range it stays a string, which still compares as a number.
        return Some(s.parse::<u64>().ok().filter(|n| *n < MAX_SAFE_INTEGER).map_or_else(|| Ident::Text(s.into()), Ident::Num));
    }
    Some(Ident::Text(s.into()))
}

/// `new SemVer(v)` in strict mode: trimmed, an optional `v`, then `x.y.z[-pre][+build]`.
pub fn parse(input: &str) -> Option<Version> {
    if input.len() > MAX_LENGTH {
        return None;
    }
    let s = input.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let (s, build) = match s.split_once('+') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    };
    if let Some(b) = build
        && (b.is_empty() || b.split('.').any(|p| p.is_empty() || !p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')))
    {
        return None;
    }
    let (main, pre) = match s.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    };
    let mut parts = main.split('.');
    let (major, minor, patch) = (numeric(parts.next()?)?, numeric(parts.next()?)?, numeric(parts.next()?)?);
    if parts.next().is_some() {
        return None;
    }
    let prerelease = match pre {
        None => Vec::new(),
        Some(p) => p.split('.').map(pre_ident).collect::<Option<Vec<_>>>()?,
    };
    Some(Version { major, minor, patch, prerelease })
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (i, id) in self.prerelease.iter().enumerate() {
            f.write_str(if i == 0 { "-" } else { "." })?;
            match id {
                Ident::Num(n) => write!(f, "{n}")?,
                Ident::Text(t) => f.write_str(t)?,
            }
        }
        Ok(())
    }
}

/// `semver.valid`: the cleaned version, or None.
pub fn valid(v: &str) -> Option<String> {
    parse(v).map(|p| p.to_string())
}

/// `semver.prerelease`: None for a release, the identifiers for a prerelease.
pub fn prerelease(v: &str) -> Option<Vec<Ident>> {
    parse(v).map(|p| p.prerelease).filter(|p| !p.is_empty())
}

fn as_number(id: &Ident) -> Option<f64> {
    match id {
        Ident::Num(n) => Some(*n as f64),
        Ident::Text(t) if t.bytes().all(|b| b.is_ascii_digit()) => t.parse::<f64>().ok(),
        Ident::Text(_) => None,
    }
}

/// `compareIdentifiers`: numbers by value and before text, text by code unit.
fn compare_ident(a: &Ident, b: &Ident) -> Ordering {
    match (as_number(a), as_number(b)) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => match (a, b) {
            (Ident::Text(x), Ident::Text(y)) => x.encode_utf16().cmp(y.encode_utf16()),
            _ => Ordering::Equal,
        },
    }
}

pub fn compare_versions(a: &Version, b: &Version) -> Ordering {
    (a.major, a.minor, a.patch).cmp(&(b.major, b.minor, b.patch)).then_with(|| match (a.prerelease.is_empty(), b.prerelease.is_empty()) {
        (false, true) => Ordering::Less,
        (true, false) => Ordering::Greater,
        (true, true) => Ordering::Equal,
        (false, false) => {
            for i in 0.. {
                match (a.prerelease.get(i), b.prerelease.get(i)) {
                    (None, None) => return Ordering::Equal,
                    (Some(_), None) => return Ordering::Greater,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(x), Some(y)) if x == y => continue,
                    (Some(x), Some(y)) => return compare_ident(x, y),
                }
            }
            Ordering::Equal
        }
    })
}

/// `semver.compare`. None where either side isn't a version, which `semver` throws on.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    Some(compare_versions(&parse(a)?, &parse(b)?))
}

pub fn gt(a: &str, b: &str) -> bool {
    compare(a, b) == Some(Ordering::Greater)
}

pub fn rcompare(a: &str, b: &str) -> Option<Ordering> {
    compare(b, a)
}
