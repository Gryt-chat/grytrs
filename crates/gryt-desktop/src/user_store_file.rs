use gryt_core::user_store::{self as us, UserStore};

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("user-store.json"))
}

pub fn read() -> UserStore {
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| UserStore::from_json(&t)).unwrap_or_default()
}

pub fn audio() -> gryt_core::voice_effects::Audio {
    us::audio_effects(&us::load_audio(&read()))
}

pub fn devices() -> (String, String) {
    let audio = us::load_audio(&read());
    let name = |k: &str| audio.get(k).and_then(serde_json::Value::as_str).filter(|s| *s != "default").unwrap_or("").to_string();
    (name("micID"), name("outputDeviceID"))
}

pub fn switches() -> (bool, bool, f32) {
    let audio = us::load_audio(&read());
    let flag = |k: &str, d: bool| audio.get(k).and_then(serde_json::Value::as_bool).unwrap_or(d);
    let output = audio.get("outputVolume").and_then(serde_json::Value::as_f64).unwrap_or(100.0);
    (flag("rnnoiseEnabled", true), flag("eSportsModeEnabled", false), output as f32 / 100.0)
}

pub fn afk_minutes() -> u32 {
    read().get("afkTimeoutMinutes", serde_json::json!(gryt_core::voice_afk::DEFAULT_MINUTES)).as_f64().map_or(gryt_core::voice_afk::DEFAULT_MINUTES, |v| v.max(0.0).round() as u32)
}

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

pub fn set(key: &str, value: serde_json::Value) {
    let mut store = read();
    store.set(key, value);
    write(&store);
}

pub fn save_audio(a: &gryt_core::voice_effects::Audio) {
    let mut store = read();
    us::save_audio_effects(&mut store, a);
    write(&store);
}

pub fn set_user_volume(server_user_id: &str, percent: Option<u32>) -> std::collections::BTreeMap<String, u32> {
    let mut store = read();
    us::set_user_volume(&mut store, server_user_id, percent);
    write(&store);
    us::user_volumes(&store)
}

pub fn servers() -> Vec<String> {
    read().get("servers", serde_json::json!({})).as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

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
