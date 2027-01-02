use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use gryt_core::dm_archive::Content;
use gryt_core::history_ask::Asks;
use gryt_core::peer_pins::Decision;

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("history-asks.json"))
}

static ASKS: LazyLock<Mutex<BTreeMap<String, Asks>>> = LazyLock::new(|| {
    Mutex::new(path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
});

fn change<T>(host: &str, f: impl FnOnce(&mut Asks) -> T) -> T {
    let mut all = ASKS.lock().expect("asks");
    let before = all.get(host).cloned();
    let out = f(all.entry(host.into()).or_default());
    if all.get(host).is_some_and(Asks::is_empty) {
        all.remove(host);
    }
    if all.get(host) != before.as_ref()
        && let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&*all))
    {
        crate::mls_desktop::write(&p, &b);
    }
    out
}

pub fn want(host: &str, conversation_id: &str, peer: &str, now: i64) {
    change(host, |a| a.want(conversation_id, peer, now));
}

pub fn asked_by_hand(host: &str, conversation_id: &str, peer: &str, heard: bool, now: i64) {
    change(host, |a| {
        a.again(conversation_id, peer, now);
        a.sent(conversation_id, heard, now);
    });
}

pub fn due(host: &str, online: impl Fn(&str) -> bool, now: i64) -> Vec<String> {
    change(host, |a| a.due(now, online))
}

pub fn sent(host: &str, conversation_id: &str, heard: bool, now: i64) {
    change(host, |a| a.sent(conversation_id, heard, now));
}

pub fn forget(host: &str, conversation_id: &str) {
    change(host, |a| a.answered(conversation_id));
}

pub fn forget_host(host: &str) {
    let mut all = ASKS.lock().expect("asks");
    if all.remove(host).is_some()
        && let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&*all))
    {
        crate::mls_desktop::write(&p, &b);
    }
}

pub fn next_due(host: &str) -> Option<i64> {
    ASKS.lock().expect("asks").get(host).and_then(Asks::next_due)
}

pub fn answer(host: &str, conversation_id: &str, members: &[String], me: &str, from: &str, decision: Option<&Decision>, waiting: bool, now: i64) -> Option<String> {
    if waiting {
        return None;
    }
    let known = matches!(decision, Some(Decision::Known { .. }));
    change(host, |a| a.limits.copy_to(conversation_id, members, me, from, known, now))
}

pub fn admit(host: &str, conversation_id: &str, members: &[String], have: impl Fn(&str) -> bool, content: Content, now: i64) -> Content {
    change(host, |a| a.limits.admit(conversation_id, members, have, content, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::contact_filter::direct_conversation_id;
    use gryt_core::peer_pins::PeerPin;

    fn pinned(known: bool) -> Decision {
        let verified = gryt_core::dm_binding::Verified { dm_public_key: [1; 32], identity_thumbprint: "t".into(), scope: "s".into(), signed_at: 0.0, proven: true, prev: None };
        let pin = PeerPin { thumbprint: "t".into(), dm_public_key: "k".into(), person_public_key: None, first_seen_at: 0, last_seen_at: 0, compared_at: None, dm_proven_at: None, person_proven_at: None };
        if known { Decision::Known { verified, pin } } else { Decision::First(verified) }
    }

    fn pair(me: &str, them: &str) -> (String, Vec<String>) {
        (direct_conversation_id(me, them), vec![me.into(), them.into()])
    }

    #[test]
    fn the_desktop_copies_a_chat_to_a_pinned_friend_once_per_gap() {
        let (c, members) = pair("desk-a", "friend");
        let known = pinned(true);
        assert_eq!(answer("a.test", &c, &members, "desk-a", "friend", Some(&known), false, 0).as_deref(), Some("friend"));
        assert_eq!(answer("a.test", &c, &members, "desk-a", "friend", Some(&known), false, 1), None);
        assert_eq!(answer("a.test", &c, &members, "desk-a", "desk-a", None, false, 2).as_deref(), Some("friend"), "my own device needs no pin");
        let saved: BTreeMap<String, Asks> = serde_json::from_slice(&std::fs::read(path().unwrap()).unwrap()).unwrap();
        assert!(saved.get("a.test").is_some_and(|a| !a.is_empty()), "kept for the next start");
        forget_host("a.test");
        assert_eq!(answer("a.test", &c, &members, "desk-a", "friend", Some(&known), false, 3).as_deref(), Some("friend"), "a removed server forgets them");
    }

    #[test]
    fn the_desktop_copies_nothing_while_a_request_waits_or_to_a_key_only_seen_once() {
        let (c, members) = pair("desk-b", "friend");
        assert_eq!(answer("b.test", &c, &members, "desk-b", "friend", Some(&pinned(false)), false, 0), None);
        assert_eq!(answer("b.test", &c, &members, "desk-b", "friend", None, false, 0), None);
        assert_eq!(answer("b.test", &c, &members, "desk-b", "friend", Some(&pinned(true)), true, 0), None);
        assert_eq!(answer("b.test", &c, &members, "desk-b", "friend", Some(&pinned(true)), false, 0).as_deref(), Some("friend"));
    }

    #[test]
    fn the_desktop_copies_nothing_when_the_server_relists_the_chat_with_someone_else() {
        let (c, _) = pair("desk-c", "friend");
        let relisted = vec!["desk-c".to_string(), "mallory".to_string()];
        assert_eq!(answer("c.test", &c, &relisted, "desk-c", "mallory", Some(&pinned(true)), false, 0), None);
        assert_eq!(answer("c.test", &c, &relisted, "desk-c", "desk-c", None, false, 0), None);
    }
}
