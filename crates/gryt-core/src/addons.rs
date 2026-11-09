//! The client's `addons/src/capabilities.ts`, and the manifest checks and
//! release-tag reading from `electron/addonManager.ts`. A granted capability
//! bounds what a plugin can read, not where it sends what it was given.

use serde_json::Value;

/// Everything a plugin can ask for, in the order they're shown.
pub const CAPABILITIES: [&str; 6] = ["status", "messaging", "display", "processes", "media", "activity"];

/// What each one lets a plugin do, in the words somebody agreeing to it reads.
pub fn capability_label(c: &str) -> &'static str {
    match c {
        "status" => "Set what you are doing, on every server you are on",
        "messaging" => "Exchange its own messages with the servers you are on",
        "display" => "Show its own panel beside the member list",
        "processes" => "See which of your listed programs are running",
        "media" => "See what your computer's media controls say is playing",
        "activity" => "Put a card on your profile, like \"Listening to\", on every server you are on",
        _ => "",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// Only changes what you see.
    Low,
    /// Shows something about you to others.
    Medium,
    /// Sends data somewhere else.
    High,
}

pub fn capability_risk(c: &str) -> Risk {
    match c {
        "display" => Risk::Low,
        "messaging" => Risk::High,
        _ => Risk::Medium,
    }
}

pub fn risk_label(r: Risk) -> &'static str {
    match r {
        Risk::Low => "Low: only changes what you see",
        Risk::Medium => "Medium: can show things about you to others",
        Risk::High => "High: can send data to the servers you're on",
    }
}

/// `addonRisk`: its riskiest permission, or `None` when it asks for none.
pub fn addon_risk(capabilities: &[&str]) -> Option<Risk> {
    (!capabilities.is_empty()).then(|| capabilities.iter().map(|c| capability_risk(c)).fold(Risk::Low, Risk::max))
}

/// `declaredCapabilities`: what a manifest asks for, unknown names dropped so a
/// manifest from a newer Gryt still loads. Deduplicated, in `CAPABILITIES` order.
pub fn declared_capabilities(value: &Value) -> Vec<&'static str> {
    let Value::Array(list) = value else { return Vec::new() };
    CAPABILITIES.iter().copied().filter(|c| list.iter().any(|v| v.as_str() == Some(c))).collect()
}

const GRANT_PREFIX: &str = "addons.capabilities.";

pub fn grant_key(addon_id: &str) -> String {
    format!("{GRANT_PREFIX}{addon_id}")
}

/// `grantedCapabilities`: what somebody agreed this addon may do. Stored per
/// addon, so a grant can't carry over to whatever takes that id next.
pub fn granted_capabilities(stored: Option<&str>) -> Vec<&'static str> {
    match stored.filter(|s| !s.is_empty()).map(serde_json::from_str::<Value>) {
        Some(Ok(v)) => declared_capabilities(&v),
        _ => Vec::new(),
    }
}

/// What `setGrantedCapabilities` stores for these.
pub fn grant_value(capabilities: &[&str]) -> String {
    let list = Value::Array(capabilities.iter().map(|c| Value::String(c.to_string())).collect());
    Value::Array(declared_capabilities(&list).into_iter().map(|c| Value::String(c.into())).collect()).to_string()
}

/// `pruneGrants`: the stored keys to forget. Nothing when `installed` is empty,
/// since pruning against a list that hasn't loaded would wipe every grant.
pub fn stale_grants(stored_keys: &[String], installed: &[&str]) -> Vec<String> {
    if installed.is_empty() {
        return Vec::new();
    }
    stored_keys.iter().filter(|k| k.strip_prefix(GRANT_PREFIX).is_some_and(|id| !installed.contains(&id))).cloned().collect()
}

/// `addonMay`: declared and granted both. A grant kept after the manifest drops
/// the capability is a permission nobody agreed to.
pub fn addon_may(stored_grant: Option<&str>, capability: &str, declared: &[&str]) -> bool {
    declared.contains(&capability) && granted_capabilities(stored_grant).contains(&capability)
}

/// `isValidRepository`: `owner/repo`, each part GitHub's characters, and not `.` or `..`.
pub fn is_valid_repository(value: &Value) -> bool {
    let Some(s) = value.as_str() else { return false };
    let parts: Vec<&str> = s.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            (1..=100).contains(&p.len())
                && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                && *p != "."
                && *p != ".."
        })
}

fn text(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| !crate::js::trim(s).is_empty())
}

/// `null` or missing, which `!= null` lets through.
fn absent(v: Option<&Value>) -> bool {
    v.is_none_or(Value::is_null)
}

/// `isValidManifest`: an addon's `manifest.json`, checked when it's read, since
/// it's a file anybody can drop in and `repository` decides what gets fetched.
pub fn is_valid_manifest(data: &Value) -> bool {
    let Value::Object(o) = data else { return false };
    if !text(o.get("id")) || !text(o.get("name")) || !text(o.get("version")) {
        return false;
    }
    let kind = o.get("type").and_then(Value::as_str);
    if !matches!(kind, Some("plugin" | "theme")) {
        return false;
    }
    for key in ["banner", "description", "author"] {
        if !absent(o.get(key)) && !o[key].is_string() {
            return false;
        }
    }
    if !absent(o.get("repository")) && !is_valid_repository(&o["repository"]) {
        return false;
    }
    match kind {
        Some("theme") => matches!(o.get("styles"), Some(Value::Array(s)) if s.iter().all(|s| text(Some(s)))),
        _ => text(o.get("main")) && (absent(o.get("requiresReloadOnDisable")) || o["requiresReloadOnDisable"].is_boolean()),
    }
}

/// `decodeURIComponent`, or `None` where it would throw.
fn decode_uri_component(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok().filter(|_| hex.bytes().all(|c| c.is_ascii_hexdigit()))?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The newest release tag from GitHub's redirect for `/releases/latest`,
/// read off the `Location` header so it costs no API quota.
pub fn release_tag(location: Option<&str>) -> Option<(String, String)> {
    let location = location.filter(|l| !l.is_empty())?;
    let (_, tag) = location.rsplit_once("/releases/tag/")?;
    if tag.is_empty() || tag.contains(['/', '?', '#']) {
        return None;
    }
    Some((decode_uri_component(tag)?, location.to_string()))
}

/// The version a tag names, without a leading `v`.
pub fn tag_version(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}
