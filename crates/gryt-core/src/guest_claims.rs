//! `guest-history.ts` and `identity-claims.ts`: which servers this device was a guest on, and
//! whether the signed-in account may take that guest over. Both live in local storage as JSON.

use serde_json::{Map, Value};

pub const HISTORY_KEY: &str = "gryt_guest_history";
pub const CLAIMS_KEY: &str = "gryt_identity_claims";

/// `getGuestVisit`: `Some(last used)` for a known scope; the date is `None` when nothing says when.
pub fn visit(history: Option<&str>, scope: &str) -> Option<Option<i64>> {
    read_history(history).remove(scope)
}

/// Both shapes: a bare array of scopes from before the date was added, or `{ scope: { lastUsed } }`.
fn read_history(raw: Option<&str>) -> std::collections::BTreeMap<String, Option<i64>> {
    match raw.and_then(|r| serde_json::from_str::<Value>(r).ok()) {
        Some(Value::Array(a)) => a.into_iter().filter_map(|s| s.as_str().map(|s| (s.to_string(), None))).collect(),
        Some(Value::Object(o)) => o
            .into_iter()
            .filter(|(k, _)| !k.is_empty())
            .map(|(k, v)| (k, v.get("lastUsed").and_then(Value::as_f64).map(|n| n as i64)))
            .collect(),
        _ => Default::default(),
    }
}

fn write_history(h: std::collections::BTreeMap<String, Option<i64>>) -> String {
    let map: Map<String, Value> = h.into_iter().map(|(k, v)| (k, serde_json::json!({ "lastUsed": v }))).collect();
    Value::Object(map).to_string()
}

/// `rememberGuestScope`: written on every guest join, since the date reads as "last used".
pub fn remember(history: Option<&str>, scope: &str, now_ms: i64) -> String {
    let mut h = read_history(history);
    h.insert(scope.to_string(), Some(now_ms));
    write_history(h)
}

/// `forgetGuestScope`. `None` when there was nothing to drop.
pub fn forget(history: Option<&str>, scope: &str) -> Option<String> {
    let mut h = read_history(history);
    h.remove(scope)?;
    Some(write_history(h))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Yes,
    No,
}

/// `getClaimDecision`. Unreadable is unanswered, which proves nothing to anybody.
pub fn decision(claims: Option<&str>, scope: &str) -> Option<Decision> {
    let v: Value = serde_json::from_str(claims?).ok()?;
    match v.as_object()?.get(scope)?.as_str()? {
        "yes" => Some(Decision::Yes),
        "no" => Some(Decision::No),
        _ => None,
    }
}

/// `setClaimDecision`. Anything that isn't a yes or no is dropped on the way, as `read` does.
pub fn set_decision(claims: Option<&str>, scope: &str, d: Decision) -> String {
    let mut map: Map<String, Value> = claims
        .and_then(|c| serde_json::from_str::<Value>(c).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, v)| v == "yes" || v == "no")
        .collect();
    map.insert(scope.to_string(), Value::from(if d == Decision::Yes { "yes" } else { "no" }));
    Value::Object(map).to_string()
}

/// `answerChallenge`'s link rule: only on an explicit yes, and only where this device was a guest.
pub fn signs_link(claims: Option<&str>, history: Option<&str>, scope: &str) -> bool {
    decision(claims, scope) == Some(Decision::Yes) && visit(history, scope).is_some()
}

/// `IdentityClaimPrompt`'s ask: been a guest here and nobody has said either way.
pub fn should_ask(claims: Option<&str>, history: Option<&str>, scope: &str) -> Option<Option<i64>> {
    visit(history, scope).filter(|_| decision(claims, scope).is_none())
}

/// `canClaim`: still on the table unless a yes already happened.
pub fn can_claim(claims: Option<&str>, scope: &str) -> bool {
    decision(claims, scope) != Some(Decision::Yes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_reads_both_shapes_and_writes_the_dated_one() {
        assert_eq!(visit(Some(r#"["srv:a"]"#), "srv:a"), Some(None));
        assert_eq!(visit(Some(r#"{"srv:a":{"lastUsed":5}}"#), "srv:a"), Some(Some(5)));
        assert_eq!(visit(Some("junk"), "srv:a"), None);
        let h = remember(Some(r#"["srv:a"]"#), "srv:b", 9);
        assert_eq!(h, r#"{"srv:a":{"lastUsed":null},"srv:b":{"lastUsed":9}}"#);
        assert_eq!(forget(Some(&h), "srv:a").as_deref(), Some(r#"{"srv:b":{"lastUsed":9}}"#));
        assert_eq!(forget(Some(&h), "srv:z"), None);
    }

    #[test]
    fn only_an_explicit_yes_on_a_guest_scope_signs_the_link() {
        let h = remember(None, "srv:a", 1);
        let yes = set_decision(Some(r#"{"x":"maybe"}"#), "srv:a", Decision::Yes);
        assert_eq!(yes, r#"{"srv:a":"yes"}"#);
        assert!(signs_link(Some(&yes), Some(&h), "srv:a"));
        assert!(!signs_link(Some(&yes), None, "srv:a"));
        let no = set_decision(Some(&yes), "srv:a", Decision::No);
        assert!(!signs_link(Some(&no), Some(&h), "srv:a"));
        assert_eq!(should_ask(Some(&no), Some(&h), "srv:a"), None);
        assert_eq!(should_ask(None, Some(&h), "srv:a"), Some(Some(1)));
        assert!(can_claim(Some(&no), "srv:a") && !can_claim(Some(&yes), "srv:a"));
    }
}
