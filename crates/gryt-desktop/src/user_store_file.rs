use gryt_core::user_store::{self as us, UserStore};

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("user-store.json"))
}

static PENDING: std::sync::Mutex<std::collections::BTreeMap<std::path::PathBuf, serde_json::Map<String, serde_json::Value>>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

pub fn read() -> UserStore {
    let Some(p) = path() else { return UserStore::default() };
    let mut store = std::fs::read_to_string(&p).ok().map(|t| UserStore::from_json(&t)).unwrap_or_default();
    if let Some(waiting) = PENDING.lock().expect("user store").get(&p) {
        store.0.extend(waiting.clone());
    }
    store
}

// A dragged slider sets on every move; the write waits a moment on its own thread, so a frame never waits on fsync.
fn later(values: serde_json::Map<String, serde_json::Value>) {
    let Some(path) = path() else { return };
    let mut pending = PENDING.lock().expect("user store");
    let idle = !pending.contains_key(&path);
    pending.entry(path.clone()).or_default().extend(values);
    drop(pending);
    if idle {
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(150));
            if !write_pending(&path) {
                break;
            }
        });
    }
}

fn write_pending(path: &std::path::Path) -> bool {
    let batch = {
        let mut pending = PENDING.lock().expect("user store");
        match pending.get(path) {
            Some(b) if !b.is_empty() => b.clone(),
            _ => {
                pending.remove(path);
                return false;
            }
        }
    };
    if let Err(e) = update_at(path, |store| store.0.extend(batch.clone())) {
        eprintln!("Could not save user preferences: {e}");
    }
    if let Some(left) = PENDING.lock().expect("user store").get_mut(path) {
        left.retain(|k, v| batch.get(k) != Some(v));
    }
    true
}

pub fn flush() {
    if let Some(p) = path() {
        write_pending(&p);
    }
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

pub fn away_deafen() -> bool {
    read().get("deafenWhenAway", serde_json::json!(true)).as_bool().unwrap_or(true)
}

pub fn bitrate_kbps() -> u32 {
    us::voice_bitrate_kbps(&us::load_audio(&read()))
}

fn update_at<T>(path: &std::path::Path, edit: impl FnOnce(&mut UserStore) -> T) -> std::io::Result<T> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut store = match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(map) => UserStore(map),
            Err(e) => {
                eprintln!("User preferences were unreadable ({e}), kept them as .corrupt and started fresh");
                std::fs::rename(path, path.with_extension("corrupt"))?;
                UserStore::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => UserStore::default(),
        Err(e) => return Err(e),
    };
    let result = edit(&mut store);
    crate::local_store::write_atomically(path, &store.to_json())?;
    Ok(result)
}

fn update<T>(edit: impl FnOnce(&mut UserStore) -> T) -> Option<T> {
    match update_at(&path()?, edit) {
        Ok(value) => Some(value),
        Err(e) => {
            eprintln!("Could not save user preferences: {e}");
            None
        }
    }
}

pub fn set(key: &str, value: serde_json::Value) {
    later(serde_json::Map::from_iter([(key.to_string(), value)]));
}

pub fn save_audio(a: &gryt_core::voice_effects::Audio) {
    let mut store = UserStore::default();
    us::save_audio_effects(&mut store, a);
    later(store.0);
}

pub fn set_user_volume(server_user_id: &str, percent: Option<u32>) -> std::collections::BTreeMap<String, u32> {
    let mut store = read();
    us::set_user_volume(&mut store, server_user_id, percent);
    set(us::USER_VOLUMES, store.get(us::USER_VOLUMES, serde_json::json!({})));
    us::user_volumes(&store)
}

pub fn servers() -> Vec<String> {
    read().get("servers", serde_json::json!({})).as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

fn remember(store: &mut UserStore, host: &str, name: &str) {
    let mut all = store.get("servers", serde_json::json!({}));
    let Some(map) = all.as_object_mut() else { return };
    let entry = map.entry(host.to_string()).or_insert_with(|| serde_json::json!({ "host": host, "name": "" }));
    if !name.is_empty() {
        entry["name"] = serde_json::json!(name);
    }
    store.set("servers", all);
}

pub fn save_server(host: &str, name: &str) {
    update(|store| remember(store, host, name));
}

pub fn forget_server(host: &str) {
    update(|store| {
        if let Some(map) = store.0.get_mut("servers").and_then(serde_json::Value::as_object_mut) {
            map.remove(host);
        }
    });
}

#[test]
fn a_setting_reads_back_at_once_and_reaches_the_disk_on_flush() {
    set("laterTest", 7.into());
    assert_eq!(read().get("laterTest", serde_json::Value::Null), 7);
    flush();
    let disk = UserStore::from_json(&std::fs::read_to_string(path().unwrap()).unwrap());
    assert_eq!(disk.get("laterTest", serde_json::Value::Null), 7);
    assert_eq!(read().get("laterTest", serde_json::Value::Null), 7);
}

#[test]
fn simultaneous_servers_and_preferences_survive_and_invalid_json_is_set_aside() {
    let path = std::env::temp_dir().join(format!("gryt-store-{}.json", std::process::id()));
    let start = std::sync::Barrier::new(12);
    std::thread::scope(|scope| {
        for i in 0..12 {
            let (path, start) = (&path, &start);
            scope.spawn(move || {
                start.wait();
                update_at(path, |store| {
                    if i % 2 == 0 {
                        remember(store, &format!("{i}.example"), "test");
                    } else {
                        store.set(&format!("setting-{i}"), i.into());
                    }
                }).unwrap();
            });
        }
    });
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["servers"].as_object().unwrap().len(), 6);
    for i in (1..12).step_by(2) {
        assert_eq!(saved[format!("setting-{i}")], i);
    }
    std::fs::write(&path, b"invalid").unwrap();
    update_at(&path, |store| store.set("after", 1.into())).unwrap();
    assert_eq!(std::fs::read(path.with_extension("corrupt")).unwrap(), b"invalid");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["after"], 1);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(path.with_extension("corrupt")).unwrap();
    std::fs::remove_file(path.with_extension("lock")).unwrap();
}
