use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use gryt_core::theme::settings::ThemeSettings;

// The files of the account in use.
pub fn config_base() -> Option<std::path::PathBuf> {
    root().map(crate::accounts::base)
}

// What every account on this PC shares.
#[cfg(test)]
pub fn root() -> Option<std::path::PathBuf> {
    thread_local!(static TEST_DIR: tempfile::TempDir = tempfile::tempdir().expect("test configuration directory"));
    Some(TEST_DIR.with(|dir| dir.path().to_owned()))
}

#[cfg(not(test))]
pub fn root() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
}

// Linux /tmp is shared by every account, so decrypted and downloaded files go in a 0700 folder of our own.
pub fn private_temp() -> std::path::PathBuf {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let cache = std::env::var_os("XDG_CACHE_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".cache")));
        if let Some(dir) = cache.map(|c| c.join("gryt-rs").join("tmp")) {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let made = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir);
            if made.is_ok() && std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).is_ok() {
                return dir;
            }
        }
    }
    std::env::temp_dir()
}

fn path() -> Option<std::path::PathBuf> {
    let base = config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("local-storage.json"))
}

struct Cache {
    path: Option<PathBuf>,
    stamp: Option<(SystemTime, u64)>,
    all: BTreeMap<String, String>,
    dirty: bool,
}

static STORE: Mutex<Option<Cache>> = Mutex::new(None);

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    let modified = m.modified().ok()?;
    let settled = SystemTime::now().duration_since(modified).is_ok_and(|age| age >= Duration::from_secs(2));
    settled.then_some((modified, m.len()))
}

pub(crate) fn write_atomically(p: &Path, text: &str) -> std::io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let tmp = p.with_extension(format!("json.{}-{nonce}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let synced = std::fs::File::create(&tmp).and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()));
    let written = synced.and_then(|()| std::fs::rename(&tmp, p));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn with_store<R>(path: Option<PathBuf>, f: impl FnOnce(&mut BTreeMap<String, String>) -> (bool, R)) -> R {
    with_store_then(path, false, f)
}

fn with_store_then<R>(path: Option<PathBuf>, later: bool, f: impl FnOnce(&mut BTreeMap<String, String>) -> (bool, R)) -> R {
    let mut guard = STORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = path.as_deref().and_then(stamp);
    let cache = match guard.take() {
        Some(c) if c.path == path && (c.dirty || (now.is_some() && c.stamp == now)) => c,
        Some(mut c) if c.dirty => {
            write_cache(&mut c);
            let all = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            Cache { path, stamp: now, all, dirty: false }
        }
        _ => {
            let all = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            Cache { path, stamp: now, all, dirty: false }
        }
    };
    let cache = guard.insert(cache);
    let (changed, out) = f(&mut cache.all);
    if changed && later {
        cache.dirty = true;
        drop(guard);
        write_soon();
    } else if changed || cache.dirty {
        write_cache(cache);
    }
    out
}

fn write_cache(cache: &mut Cache) {
    if let (Some(p), Ok(text)) = (&cache.path, serde_json::to_string(&cache.all)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        cache.stamp = write_atomically(p, &text).ok().and_then(|()| stamp(p));
    }
    cache.dirty = false;
}

// A dragged slider saves on every step; the file is written once it settles, on its own thread, so a frame never waits on fsync.
fn write_soon() {
    static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if WAITING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(150));
        WAITING.store(false, Ordering::Release);
        flush();
    });
}

pub fn flush() {
    let mut guard = STORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(cache) = guard.as_mut().filter(|c| c.dirty) {
        write_cache(cache);
    }
}

fn read() -> BTreeMap<String, String> {
    with_store(path(), |all| (false, all.clone()))
}

pub fn set_item(key: &str, value: String) {
    with_store_then(path(), true, |all| (all.get(key) != Some(&value), all.insert(key.to_string(), value)));
}

pub fn contact_prefs() -> gryt_core::contact_prefs::Stored {
    use gryt_core::contact_prefs as cp;
    cp::parse_stored(&get_item(cp::STORAGE_KEY).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
}

pub fn save_contact_prefs(stored: &gryt_core::contact_prefs::Stored) {
    use gryt_core::contact_prefs as cp;
    set_item(cp::STORAGE_KEY, cp::to_json(stored).to_string());
}

pub fn remove_item(key: &str) {
    with_store(path(), |all| (all.remove(key).is_some(), ()));
}

pub fn keys() -> Vec<String> {
    read().into_keys().collect()
}

pub fn get_item(key: &str) -> Option<String> {
    with_store(path(), |all| (false, all.get(key).cloned()))
}

pub fn theme() -> ThemeSettings {
    theme_with(true)
}

pub fn theme_with(system_dark: bool) -> ThemeSettings {
    let all = read();
    ThemeSettings::load(&|k| all.get(k).cloned(), system_dark)
}

pub fn save(write: impl FnOnce(&mut ThemeSettings) -> (&'static str, String)) {
    let (key, value) = write(&mut theme());
    set_item(key, value);
}

// Keys, pins and the seed: 0600 in a 0700 folder, so another account on the machine can't read them.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
        #[cfg(unix)]
        std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    }
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("gryt-private-{}", std::process::id())).join("inner");
        write_private(&dir.join("pins.json"), b"{}").unwrap();
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(dir.join("pins.json")).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn writes_from_many_threads_all_land_and_outside_edits_are_read() {
        let dir = std::env::temp_dir().join(format!("gryt-local-store-{}", std::process::id()));
        let file = dir.join("local-storage.json");
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let file = file.clone();
                std::thread::spawn(move || (0..25).for_each(|i| with_store(Some(file.clone()), |all| (true, drop(all.insert(format!("{t}.{i}"), "v".into()))))))
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        let on_disk: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(on_disk.len(), 200);
        std::fs::write(&file, r#"{"k":"outside"}"#).unwrap();
        assert_eq!(with_store(Some(file), |all| (false, all.clone())), BTreeMap::from([("k".to_string(), "outside".to_string())]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_deferred_write_reads_back_at_once_and_reaches_the_file() {
        let file = path().unwrap();
        set_item("deferred", "1".into());
        assert_eq!(get_item("deferred").as_deref(), Some("1"));
        flush();
        let on_disk: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(on_disk.get("deferred").map(String::as_str), Some("1"));
    }
}
