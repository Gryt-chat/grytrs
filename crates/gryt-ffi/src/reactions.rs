use gryt_core::protocol::Message;
use gryt_core::emoji;
use gryt_core::lang::tr;
use gryt_core::recent_reactions as rr;
use gryt_core::trf;
use gryt_session::state::ServerState;
use gryt_session::storage::Storage;
use serde_json::{json, Value};

const QUICK: usize = 6;

fn stored(store: &dyn Storage, host: &str) -> Option<String> {
    store.get(&rr::storage_key(Some(host))).ok().flatten().and_then(|b| String::from_utf8(b).ok())
}

pub fn quick(store: Option<&dyn Storage>, host: &str) -> Value {
    let raw = store.and_then(|s| stored(s, host));
    json!({ "type": "quick_reactions", "list": rr::frequent_reactions(raw.as_deref(), super::now_ms() as f64, QUICK) })
}

pub fn record(store: Option<&dyn Storage>, host: &str, src: &str) -> Value {
    if let Some(s) = store {
        let _ = s.put(&rr::storage_key(Some(host)), rr::record_reaction(stored(s, host).as_deref(), src, super::now_ms() as f64).as_bytes());
    }
    quick(store, host)
}

fn items<'a>(list: impl IntoIterator<Item = &'a emoji::Emoji>) -> Vec<Value> {
    list.into_iter().map(|e| json!({ "e": e.emoji, "n": e.name })).collect()
}

// A server's own emoji react as their :name: shortcode, as in TS reactionSrcFor.
fn custom_item((name, url): &(String, String)) -> Value {
    json!({ "e": format!(":{name}:"), "n": name, "u": url })
}

pub fn picker(store: Option<&dyn Storage>, host: &str, custom: &[(String, String)]) -> Value {
    let raw = store.and_then(|s| stored(s, host));
    let all = || emoji::GROUPS.iter().flat_map(|g| g.items);
    let recent: Vec<Value> = rr::recent_reactions(raw.as_deref(), super::now_ms() as f64, 16).iter().filter_map(|src| match src.strip_prefix(':').and_then(|s| s.strip_suffix(':')) {
        Some(name) => custom.iter().find(|c| c.0 == name).map(custom_item),
        None => all().find(|e| e.emoji == src).map(|e| json!({ "e": e.emoji, "n": e.name })),
    }).collect();
    let groups: Vec<Value> = emoji::GROUPS.iter().map(|g| json!({ "label": g.label.english(), "items": items(g.items) })).collect();
    json!({ "type": "emoji_picker", "custom": custom.iter().map(custom_item).collect::<Vec<_>>(), "recent": recent, "groups": groups })
}

pub fn search(query: &str, custom: &[(String, String)]) -> Value {
    let q = query.trim().to_lowercase();
    let mut matches = Vec::new();
    let mut score = |name: &str, terms: &str, item: &dyn Fn() -> Value| {
        let name = name.to_lowercase();
        let tier = if name.starts_with(&q) {
            0
        } else if name.split(['_', '-']).any(|part| part.starts_with(&q)) {
            1
        } else if name.contains(&q) {
            2
        } else if terms.split_whitespace().skip(1).any(|term| term.to_lowercase().starts_with(&q)) {
            3
        } else {
            return;
        };
        matches.push((tier, name, item()));
    };
    if !q.is_empty() {
        for entry in custom {
            score(&entry.0, "", &|| custom_item(entry));
        }
        for item in emoji::GROUPS.iter().flat_map(|group| group.items) {
            score(item.name, item.terms, &|| json!({ "e": item.emoji, "n": item.name }));
        }
    }
    matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let found: Vec<_> = matches.into_iter().map(|(_, _, item)| item).collect();
    json!({ "type": "emoji_results", "query": query, "items": found })
}

// TS reactionSummaries: the server sends null for none, and amount wins over a short users list.
pub fn json(st: &ServerState, m: &Message) -> Value {
    view(st, m.reactions.iter().flatten().map(|r| (r.src.as_str(), usize::try_from(r.amount).unwrap_or(0), r.users.as_slice())))
}

pub fn view<'a>(st: &ServerState, list: impl Iterator<Item = (&'a str, usize, &'a [String])>) -> Value {
    let name = |id: &str| if id == st.me { tr("You").to_string() } else { st.members.iter().find(|m| m.id == id).map_or(tr("Someone").into(), |m| m.name.clone()) };
    list.filter(|(src, amount, _)| *amount > 0 && !src.is_empty()).map(|(src, amount, users)| {
        let people: Vec<Value> = users.iter().map(|u| json!({ "id": u, "name": name(u) })).collect();
        let mine = users.iter().any(|u| *u == st.me);
        json!({ "src": src, "count": amount, "mine": mine, "people": people, "label": if mine { trf!("{emoji}, {count}, including you", emoji = src, count = amount) } else { trf!("{emoji}, {count}", emoji = src, count = amount) } })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;

    #[test]
    fn rank_both_sources_before_aliases_and_keep_equal_names() {
        let own = ["aparty", "a-party", "party", "partying_face"].map(|name| (name.to_string(), "url".to_string()));
        let hits = search(" PARTY ", &own);
        let names: Vec<_> = hits["items"].as_array().unwrap().iter().map(|item| item["n"].as_str().unwrap()).collect();
        let pos = |name| names.iter().position(|n| *n == name).unwrap();
        assert!(pos("party") < pos("a-party") && pos("a-party") < pos("aparty") && pos("aparty") < pos("tada"));
        assert_eq!(names.iter().filter(|n| **n == "partying_face").count(), 2);
        assert_eq!(hits["items"][pos("partying_face")]["u"], "url");
        assert_eq!(search(" ", &own)["items"], json!([]));
    }

    #[test]
    fn the_picker_puts_recent_reactions_first() {
        let store = Memory::default();
        record(Some(&store), "h", "🎉");
        let v = picker(Some(&store), "h", &[]);
        assert_eq!(v["recent"][0]["e"], "🎉");
        assert_eq!(v["groups"][0]["label"], "Smileys");
        assert_eq!(search("tada", &[])["items"][0]["e"], "🎉");
        let own = [("party_owl".to_string(), "http://h/p".to_string())];
        record(Some(&store), "h", ":party_owl:");
        let v = picker(Some(&store), "h", &own);
        assert_eq!(v["custom"][0]["e"], ":party_owl:");
        assert_eq!(v["recent"][0]["u"], "http://h/p");
        let results = search("owl", &own);
        assert_eq!(results["items"][0]["n"], "owl");
        assert_eq!(results["items"][1]["n"], "party_owl");
    }

    #[test]
    fn a_recorded_reaction_leads_the_quick_row() {
        let store = Memory::default();
        assert_eq!(quick(Some(&store), "h")["list"][0], json!("\u{1f44d}"));
        record(Some(&store), "h", "🎉");
        record(Some(&store), "h", "🎉");
        assert_eq!(quick(Some(&store), "h")["list"][0], json!("🎉"));
        assert_eq!(quick(Some(&store), "other")["list"][0], json!("\u{1f44d}"));
    }
}
