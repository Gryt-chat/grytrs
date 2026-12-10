use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use gryt_core::dm_privacy::Decision;

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("encrypted-since.json"))
}

static SINCE: LazyLock<Mutex<HashMap<String, i64>>> =
    LazyLock::new(|| Mutex::new(path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));
static LAST: LazyLock<Mutex<HashMap<String, Decision>>> = LazyLock::new(Default::default);

fn key(host: &str, conversation_id: &str) -> String {
    format!("{host}/{conversation_id}")
}

pub fn since(host: &str, conversation_id: &str) -> Option<i64> {
    SINCE.lock().expect("encrypted since").get(&key(host, conversation_id)).copied()
}

// Only a switch this device saw while the conversation was open gets the divider, as in Gryt.
pub fn seen(host: &str, conversation_id: &str, now: Decision) {
    if now == Decision::Unknown {
        return;
    }
    let k = key(host, conversation_id);
    let was = LAST.lock().expect("encrypted since").insert(k.clone(), now);
    if was == Some(Decision::Plaintext) && now == Decision::Seal {
        let mut all = SINCE.lock().expect("encrypted since");
        all.insert(k, crate::now_ms());
        if let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&*all)) {
            crate::mls_desktop::write(&p, &b);
        }
    }
}
