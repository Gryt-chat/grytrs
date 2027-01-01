use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use gryt_core::dm_archive::Content;
use gryt_core::history_ask::{Asks, Limits};

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("history-asks.json"))
}

static ASKS: LazyLock<Mutex<BTreeMap<String, Asks>>> = LazyLock::new(|| {
    Mutex::new(path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
});

static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(Default::default);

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

pub fn next_due(host: &str) -> Option<i64> {
    ASKS.lock().expect("asks").get(host).and_then(Asks::next_due)
}

pub fn may_answer(conversation_id: &str, members: &[String], me: &str, from: &str, trusted: bool, now: i64) -> bool {
    gryt_core::history_ask::may_answer(members, me, from, trusted) && LIMITS.lock().expect("limits").answer(conversation_id, from, now)
}

pub fn admit(conversation_id: &str, members: &[String], have: impl Fn(&str) -> bool, content: Content, now: i64) -> Content {
    LIMITS.lock().expect("limits").admit(conversation_id, members, have, content, now)
}
