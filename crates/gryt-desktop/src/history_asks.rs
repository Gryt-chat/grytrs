//! `historyAsk.ts`: "Send me your copy" asks this device made, kept a week and sent again
//! while the other person is online, since the server keeps nothing. Keyed "host conversation".

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const KEEP_MS: i64 = 7 * 24 * 60 * 60 * 1000;
pub const RESEND_EVERY_MS: i64 = 10 * 60 * 1000;

#[derive(Clone)]
pub struct Ask {
    pub peer: String,
    pub at: i64,
    /// When it last went, this run only.
    pub sent: i64,
}

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("history-asks.json"))
}

static ASKS: LazyLock<Mutex<HashMap<String, Ask>>> = LazyLock::new(|| {
    let raw: HashMap<String, (String, i64)> = path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    Mutex::new(raw.into_iter().map(|(k, (peer, at))| (k, Ask { peer, at, sent: 0 })).collect())
});

fn save(asks: &HashMap<String, Ask>) {
    let raw: HashMap<&String, (&String, i64)> = asks.iter().map(|(k, a)| (k, (&a.peer, a.at))).collect();
    if let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&raw)) {
        crate::mls_desktop::write(&p, &b);
    }
}

fn key(host: &str, conversation_id: &str) -> String {
    format!("{host} {conversation_id}")
}

pub fn remember(host: &str, conversation_id: &str, peer: &str, now: i64) {
    let mut asks = ASKS.lock().expect("asks");
    asks.insert(key(host, conversation_id), Ask { peer: peer.into(), at: now, sent: now });
    save(&asks);
}

/// Their copy arrived, so the ask is done.
pub fn forget(host: &str, conversation_id: &str) {
    let mut asks = ASKS.lock().expect("asks");
    if asks.remove(&key(host, conversation_id)).is_some() {
        save(&asks);
    }
}

/// `resendHistoryAsks`: this server's asks whose person is online and that haven't gone in ten
/// minutes, marked as sent now. Week-old ones are dropped.
pub fn due(host: &str, online: impl Fn(&str) -> bool, now: i64) -> Vec<String> {
    let mut asks = ASKS.lock().expect("asks");
    asks.retain(|_, a| now - a.at < KEEP_MS);
    let mut out = Vec::new();
    for (k, a) in asks.iter_mut() {
        if let Some(conversation_id) = k.strip_prefix(&format!("{host} ")) && online(&a.peer) && now - a.sent >= RESEND_EVERY_MS {
            a.sent = now;
            out.push(conversation_id.to_string());
        }
    }
    out
}
