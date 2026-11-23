//! `hiddenConversations` on disk, under the web client's key: one list per host and account.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use gryt_core::hidden::{storage_key, HiddenAt};

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("hidden-dms.json"))
}

static ALL: LazyLock<Mutex<HashMap<String, HiddenAt>>> =
    LazyLock::new(|| Mutex::new(path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));

pub fn load(host: &str, me: &str) -> HiddenAt {
    ALL.lock().expect("hidden dms").get(&storage_key(host, me)).cloned().unwrap_or_default()
}

pub fn save(host: &str, me: &str, held: &HiddenAt) {
    if me.is_empty() {
        return;
    }
    let mut all = ALL.lock().expect("hidden dms");
    if held.is_empty() {
        all.remove(&storage_key(host, me));
    } else {
        all.insert(storage_key(host, me), held.clone());
    }
    if let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&*all)) {
        crate::mls_desktop::write(&p, &b);
    }
}
