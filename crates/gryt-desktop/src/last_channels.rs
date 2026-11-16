//! `lastSelectedChannels`: the channel last open on each server, by normalised
//! host, so coming back to a server opens there rather than on its first channel.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("last-channels.json"))
}

fn held() -> &'static Mutex<HashMap<String, String>> {
    static HELD: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    HELD.get_or_init(|| {
        let read = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok());
        Mutex::new(read.unwrap_or_default())
    })
}

/// `getLastSelectedChannel`.
pub fn get(host: &str) -> Option<String> {
    held().lock().expect("last channels").get(&gryt_core::invites::normalize_host(host)).cloned()
}

/// `setLastSelectedChannelForServer`. Written only when it changes.
pub fn set(host: &str, channel_id: &str) {
    let mut all = held().lock().expect("last channels");
    let key = gryt_core::invites::normalize_host(host);
    if all.get(&key).map(String::as_str) == Some(channel_id) {
        return;
    }
    all.insert(key, channel_id.to_string());
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string(&*all)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}
