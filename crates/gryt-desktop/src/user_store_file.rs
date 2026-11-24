//! The per-user store in `%APPDATA%/gryt-rs/user-store.json`. Gryt keeps one per signed-in user;
//! the port has one identity, so it has one file.

use gryt_core::user_store::{self as us, UserStore};

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("user-store.json"))
}

pub fn read() -> UserStore {
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| UserStore::from_json(&t)).unwrap_or_default()
}

/// The audio settings at launch, from what was saved or Gryt's defaults.
pub fn audio() -> gryt_core::voice_effects::Audio {
    us::audio_effects(&us::load_audio(&read()))
}

/// The stored `micID` and `outputDeviceID`, as device names, blank for the default.
pub fn devices() -> (String, String) {
    let audio = us::load_audio(&read());
    let name = |k: &str| audio.get(k).and_then(serde_json::Value::as_str).filter(|s| *s != "default").unwrap_or("").to_string();
    (name("micID"), name("outputDeviceID"))
}

/// `rnnoiseEnabled`, `eSportsModeEnabled` and `outputVolume` as a gain, as stored or Gryt's defaults.
pub fn switches() -> (bool, bool, f32) {
    let audio = us::load_audio(&read());
    let flag = |k: &str, d: bool| audio.get(k).and_then(serde_json::Value::as_bool).unwrap_or(d);
    let output = audio.get("outputVolume").and_then(serde_json::Value::as_f64).unwrap_or(100.0);
    (flag("rnnoiseEnabled", true), flag("eSportsModeEnabled", false), output as f32 / 100.0)
}

/// `afkTimeoutMinutes`, as stored or Gryt's default of 5.
pub fn afk_minutes() -> u32 {
    read().get("afkTimeoutMinutes", serde_json::json!(gryt_core::voice_afk::DEFAULT_MINUTES)).as_f64().map_or(gryt_core::voice_afk::DEFAULT_MINUTES, |v| v.max(0.0).round() as u32)
}

/// `voiceBitrateKbps`, as stored or Gryt's default.
pub fn bitrate_kbps() -> u32 {
    us::voice_bitrate_kbps(&us::load_audio(&read()))
}

fn write(store: &UserStore) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, store.to_json());
    }
}

/// `setUserValue`: one key, over whatever else the file holds.
pub fn set(key: &str, value: serde_json::Value) {
    let mut store = read();
    store.set(key, value);
    write(&store);
}

/// Writes the engine's settings back over whatever else the file holds. A file that can't be
/// written means the next launch starts from the defaults again.
pub fn save_audio(a: &gryt_core::voice_effects::Audio) {
    let mut store = read();
    us::save_audio_effects(&mut store, a);
    write(&store);
}

/// `servers`: every server joined, in the shape Gryt keeps, `{host: {host, name}}`.
pub fn servers() -> Vec<String> {
    read().get("servers", serde_json::json!({})).as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

/// Adds or names one, keeping whatever else Gryt stores beside it.
pub fn save_server(host: &str, name: &str) {
    let mut all = read().get("servers", serde_json::json!({}));
    let Some(map) = all.as_object_mut() else { return };
    let entry = map.entry(host.to_string()).or_insert_with(|| serde_json::json!({ "host": host, "name": "" }));
    if !name.is_empty() {
        entry["name"] = serde_json::json!(name);
    }
    set("servers", all);
}

pub fn forget_server(host: &str) {
    let mut all = read().get("servers", serde_json::json!({}));
    if let Some(map) = all.as_object_mut() {
        if map.remove(host).is_some() {
            set("servers", all);
        }
    }
}
