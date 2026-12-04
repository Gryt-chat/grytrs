use gryt_core::protocol::Message;
use gryt_core::emoji;
use gryt_core::recent_reactions as rr;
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

// shortcut: no custom server emoji yet; add them once the app has the server's emoji list.
pub fn picker(store: Option<&dyn Storage>, host: &str) -> Value {
    let raw = store.and_then(|s| stored(s, host));
    let all = || emoji::GROUPS.iter().flat_map(|g| g.items);
    let recent: Vec<&emoji::Emoji> = rr::recent_reactions(raw.as_deref(), super::now_ms() as f64, 16).iter().filter_map(|src| all().find(|e| e.emoji == src)).collect();
    let groups: Vec<Value> = emoji::GROUPS.iter().map(|g| json!({ "label": g.label, "items": items(g.items) })).collect();
    json!({ "type": "emoji_picker", "recent": items(recent), "groups": groups })
}

pub fn search(query: &str) -> Value {
    json!({ "type": "emoji_results", "query": query, "items": items(emoji::search(query, 0)) })
}

// TS reactionSummaries: the server sends null for none, and amount wins over a short users list.
pub fn json(st: &ServerState, m: &Message) -> Value {
    let name = |id: &str| if id == st.me { "You".to_string() } else { st.members.iter().find(|m| m.id == id).map_or("Someone".into(), |m| m.name.clone()) };
    m.reactions.iter().flatten().filter(|r| r.amount > 0 && !r.src.is_empty()).map(|r| {
        let people: Vec<Value> = r.users.iter().map(|u| json!({ "id": u, "name": name(u) })).collect();
        let mine = r.users.iter().any(|u| *u == st.me);
        json!({ "src": r.src, "count": r.amount, "mine": mine, "people": people, "label": format!("{}, {}{}", r.src, r.amount, if mine { ", including you" } else { "" }) })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;

    #[test]
    fn the_picker_puts_recent_reactions_first() {
        let store = Memory::default();
        record(Some(&store), "h", "🎉");
        let v = picker(Some(&store), "h");
        assert_eq!(v["recent"][0]["e"], "🎉");
        assert_eq!(v["groups"][0]["label"], "Smileys");
        assert_eq!(search("tada")["items"][0]["e"], "🎉");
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
