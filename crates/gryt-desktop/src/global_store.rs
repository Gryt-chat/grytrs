//! `globalStore.ts`: settings that belong to this machine rather than a user, as one JSON object
//! in `%APPDATA%/gryt-rs/gryt-global.json`.

use serde_json::{Map, Value};

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("gryt-global.json"))
}

fn read() -> Map<String, Value> {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn get(key: &str) -> Option<Value> {
    read().remove(key).filter(|v| !v.is_null())
}

/// `setGlobalValue`, written to a temporary file and renamed over, as `atomicWrite` does.
pub fn set(key: &str, value: Value) {
    let mut all = read();
    all.insert(key.to_string(), value);
    let (Some(p), Ok(text)) = (path(), serde_json::to_string_pretty(&Value::Object(all))) else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}
