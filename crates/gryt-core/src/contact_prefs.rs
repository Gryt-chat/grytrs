use crate::trf;
use crate::lang::tr;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    Everyone,
    Friends,
    Nobody,
}

impl Rule {
    pub fn parse(value: &str) -> Option<Rule> {
        match value {
            "everyone" => Some(Rule::Everyone),
            "friends" => Some(Rule::Friends),
            "nobody" => Some(Rule::Nobody),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Rule::Everyone => "everyone",
            Rule::Friends => "friends",
            Rule::Nobody => "nobody",
        }
    }

    fn looseness(self) -> u8 {
        match self {
            Rule::Everyone => 2,
            Rule::Friends => 1,
            Rule::Nobody => 0,
        }
    }
}

pub fn stricter_of(a: Rule, b: Rule) -> Rule {
    if a.looseness() <= b.looseness() { a } else { b }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    pub messages: Rule,
    pub calls: Rule,
}

pub const DEFAULT: Prefs = Prefs {
    messages: Rule::Friends,
    calls: Rule::Friends,
};

impl Default for Prefs {
    fn default() -> Self {
        DEFAULT
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Override {
    pub messages: Option<Rule>,
    pub calls: Option<Rule>,
}

impl Override {
    fn is_empty(&self) -> bool {
        self.messages.is_none() && self.calls.is_none()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stored {
    pub global: Prefs,
    pub servers: BTreeMap<String, Override>,
}

pub fn parse_stored(raw: &serde_json::Value) -> Stored {
    let mut out = Stored::default();
    let Some(outer) = raw.as_object() else {
        return out;
    };
    if let Some(global) = outer.get("global").and_then(|g| g.as_object()) {
        if let Some(r) = global.get("messages").and_then(|v| v.as_str()).and_then(Rule::parse) {
            out.global.messages = r;
        }
        if let Some(r) = global.get("calls").and_then(|v| v.as_str()).and_then(Rule::parse) {
            out.global.calls = r;
        }
    }
    if let Some(servers) = outer.get("servers").and_then(|s| s.as_object()) {
        for (host, value) in servers {
            let Some(scope) = value.as_object().filter(|_| !host.is_empty()) else {
                continue;
            };
            let entry = Override {
                messages: scope.get("messages").and_then(|v| v.as_str()).and_then(Rule::parse),
                calls: scope.get("calls").and_then(|v| v.as_str()).and_then(Rule::parse),
            };
            if !entry.is_empty() {
                out.servers.insert(host.clone(), entry);
            }
        }
    }
    out
}

pub const STORAGE_KEY: &str = "gryt_contact_prefs";

pub fn to_json(stored: &Stored) -> serde_json::Value {
    let scope = |o: &Override| {
        let mut m = serde_json::Map::new();
        if let Some(r) = o.messages {
            m.insert("messages".into(), r.as_str().into());
        }
        if let Some(r) = o.calls {
            m.insert("calls".into(), r.as_str().into());
        }
        serde_json::Value::Object(m)
    };
    serde_json::json!({
        "global": { "messages": stored.global.messages.as_str(), "calls": stored.global.calls.as_str() },
        "servers": stored.servers.iter().map(|(h, o)| (h.clone(), scope(o))).collect::<serde_json::Map<_, _>>(),
    })
}

pub fn resolve(stored: &Stored, host: &str) -> Prefs {
    let own = stored.servers.get(host).copied().unwrap_or_default();
    let messages = own.messages.unwrap_or(stored.global.messages);
    let calls = own.calls.unwrap_or(stored.global.calls);
    Prefs {
        messages,
        calls: stricter_of(calls, messages),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Messages,
    Calls,
}

pub fn set_server_rule(stored: &mut Stored, host: &str, kind: Kind, rule: Option<Rule>) {
    let mut entry = stored.servers.get(host).copied().unwrap_or_default();
    match kind {
        Kind::Messages => entry.messages = rule,
        Kind::Calls => entry.calls = rule,
    }
    if entry.is_empty() {
        stored.servers.remove(host);
    } else {
        stored.servers.insert(host.to_string(), entry);
    }
}

pub fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Messages => tr("Who can send me messages"),
        Kind::Calls => tr("Who can call me"),
    }
}

pub fn words(kind: Kind, rule: Rule) -> &'static str {
    match (kind, rule) {
        (Kind::Messages, Rule::Everyone) => tr("Anyone on the server"),
        (Kind::Calls, Rule::Everyone) => tr("Anyone who can message me"),
        (_, Rule::Friends) => tr("Friends"),
        (_, Rule::Nobody) => tr("Nobody"),
    }
}

pub fn menu_choices(stored: &Stored, kind: Kind) -> Vec<(String, Option<Rule>)> {
    let inherited = match kind {
        Kind::Messages => stored.global.messages,
        Kind::Calls => stored.global.calls,
    };
    let mut out: Vec<(String, Option<Rule>)> =
        [Rule::Everyone, Rule::Friends, Rule::Nobody].into_iter().map(|r| (words(kind, r).to_string(), Some(r))).collect();
    out.push((trf!("Default ({choice})", choice = words(kind, inherited).to_lowercase()), None));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_stored_reads_back_the_same() {
        let mut stored = Stored { global: Prefs { messages: Rule::Everyone, calls: Rule::Nobody }, servers: BTreeMap::new() };
        set_server_rule(&mut stored, "gryt.chat", Kind::Calls, Some(Rule::Friends));
        let json = to_json(&stored);
        assert_eq!(json["servers"]["gryt.chat"], serde_json::json!({ "calls": "friends" }));
        assert_eq!(parse_stored(&json), stored);
    }

    #[test]
    fn a_server_rule_set_and_cleared_leaves_no_entry() {
        let mut stored = Stored::default();
        set_server_rule(&mut stored, "h", Kind::Calls, Some(Rule::Nobody));
        assert_eq!(stored.servers["h"], Override { messages: None, calls: Some(Rule::Nobody) });
        set_server_rule(&mut stored, "h", Kind::Messages, Some(Rule::Everyone));
        set_server_rule(&mut stored, "h", Kind::Calls, None);
        assert_eq!(stored.servers["h"], Override { messages: Some(Rule::Everyone), calls: None });
        set_server_rule(&mut stored, "h", Kind::Messages, None);
        assert!(stored.servers.is_empty());
    }

    #[test]
    fn the_menu_names_what_default_follows() {
        let stored = Stored::default();
        let calls: Vec<String> = menu_choices(&stored, Kind::Calls).into_iter().map(|(w, _)| w).collect();
        assert_eq!(calls, ["Anyone who can message me", "Friends", "Nobody", "Default (friends)"]);
        assert_eq!(menu_choices(&stored, Kind::Messages)[0].0, "Anyone on the server");
    }

    #[test]
    fn the_stricter_rule_wins_either_way_round() {
        assert_eq!(stricter_of(Rule::Everyone, Rule::Nobody), Rule::Nobody);
        assert_eq!(stricter_of(Rule::Nobody, Rule::Everyone), Rule::Nobody);
        assert_eq!(stricter_of(Rule::Friends, Rule::Everyone), Rule::Friends);
        assert_eq!(stricter_of(Rule::Friends, Rule::Friends), Rule::Friends);
    }

    #[test]
    fn a_call_is_never_looser_than_a_message() {
        let stored = Stored {
            global: Prefs { messages: Rule::Friends, calls: Rule::Everyone },
            servers: BTreeMap::new(),
        };
        assert_eq!(resolve(&stored, "a").calls, Rule::Friends);
    }

    #[test]
    fn a_server_override_covers_only_the_half_it_names() {
        let stored = parse_stored(&json!({
            "global": { "messages": "everyone", "calls": "everyone" },
            "servers": { "gryt.chat": { "calls": "nobody" } },
        }));
        let here = resolve(&stored, "gryt.chat");
        assert_eq!(here.messages, Rule::Everyone);
        assert_eq!(here.calls, Rule::Nobody);
        assert_eq!(resolve(&stored, "other").calls, Rule::Everyone);
    }

    #[test]
    fn an_unreadable_half_falls_back_without_taking_the_other_with_it() {
        let stored = parse_stored(&json!({
            "global": { "messages": "everyone", "calls": "sometimes" },
        }));
        assert_eq!(stored.global.messages, Rule::Everyone);
        assert_eq!(stored.global.calls, DEFAULT.calls);
    }

    #[test]
    fn nothing_readable_at_all_is_the_defaults() {
        for raw in [json!(null), json!([]), json!("nope"), json!({})] {
            let stored = parse_stored(&raw);
            assert_eq!(stored.global, DEFAULT);
            assert!(stored.servers.is_empty());
        }
    }

    #[test]
    fn an_override_naming_nothing_readable_is_not_stored() {
        let stored = parse_stored(&json!({
            "servers": { "a": { "messages": "maybe" }, "": { "calls": "nobody" } },
        }));
        assert!(stored.servers.is_empty());
    }

    #[test]
    fn the_default_is_friends_on_both_halves() {
        assert_eq!(DEFAULT.messages, Rule::Friends);
        assert_eq!(DEFAULT.calls, Rule::Friends);
    }
}
