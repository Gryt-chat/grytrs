use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use gryt_core::identity::Identity;
use gryt_core::identity_backup::{self, Key};
use gryt_core::seed::{assert_usable_seed, SEED_BYTES};

static SEED: std::sync::Mutex<Option<[u8; SEED_BYTES]>> = std::sync::Mutex::new(None);

const LOCKED: Msg = msg("Your saved identity could not be unlocked. If this computer's keychain was reset, restore it from your 24 words.");

#[cfg(not(test))]
const DEV_SEED_FILE: &str = "GRYT_RS_SEED_FILE";

#[cfg(test)]
pub fn dev_seed_file() -> Option<std::ffi::OsString> {
    Some(crate::local_store::config_base().expect("test configuration").join("seed").into_os_string())
}

#[cfg(not(test))]
pub fn dev_seed_file() -> Option<std::ffi::OsString> {
    let mut file = seed_file_override(std::env::var_os(DEV_SEED_FILE), cfg!(debug_assertions))?;
    match crate::accounts::active().as_str() {
        crate::accounts::FIRST => {}
        id => file.push(format!(".{id}")),
    }
    Some(file)
}

fn seed_file_override(value: Option<std::ffi::OsString>, debug_build: bool) -> Option<std::ffi::OsString> {
    value.filter(|_| debug_build)
}

const IMPORTED: &str = "imported-identities";

pub fn seed() -> Result<[u8; SEED_BYTES], String> {
    if let Some(seed) = *SEED.lock().unwrap() {
        return Ok(seed);
    }
    let _first_launch = one_at_a_time();
    crate::mls_desktop::finish_reset();
    let seed = gryt_session::storage::seed_or_create(&Store)?;
    if seed.created {
        crate::account_key::set_words_unsaved(true);
    }
    Ok(*SEED.lock().unwrap().get_or_insert(seed.bytes))
}

fn one_at_a_time() -> Option<std::fs::File> {
    let path = match dev_seed_file() {
        Some(p) => std::path::PathBuf::from(format!("{}.lock", p.to_string_lossy())),
        None => crate::local_store::config_base()?.join("gryt-rs").join("identity-seed.lock"),
    };
    std::fs::create_dir_all(path.parent()?).ok()?;
    let lock = std::fs::File::create(path).ok()?;
    lock.lock().ok()?;
    Some(lock)
}

pub struct Store;

impl gryt_session::storage::Storage for Store {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(file(key)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
        crate::local_store::write_private(&file(key)?, value).map_err(|e| e.to_string())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        match std::fs::remove_file(file(key)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
        let dev = dev_seed_file().map(std::path::PathBuf::from);
        match (&dev, (dev.is_none() && !is_off_icloud()).then(synced).flatten()) {
            (_, Some(s)) => {
                println!("seed     from iCloud Keychain");
                Ok(Some(s))
            }
            (Some(p), None) => read_file(p),
            (None, None) => read(),
        }
    }

    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
        match dev_seed_file() {
            Some(p) => write_file(std::path::Path::new(&p), seed),
            None => write(seed),
        }
    }
}

fn file(key: &str) -> Result<std::path::PathBuf, String> {
    let base = crate::local_store::config_base().ok_or(tr("No folder to keep Gryt's files in."))?;
    Ok(base.join("gryt-rs").join(format!("{key}.json")))
}

static IMPORTED_CACHE: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

pub fn imported_keys() -> Result<Vec<Key>, String> {
    let cached = IMPORTED_CACHE.lock().unwrap().clone();
    let raw = match cached {
        Some(raw) => raw,
        None => {
            let raw = read_imported().map_err(|e| trf!("Couldn't read your imported identities: {why}", why = e))?;
            IMPORTED_CACHE.lock().unwrap().get_or_insert(raw).clone()
        }
    };
    Ok(raw.and_then(|r| identity_backup::restore(&r).ok()).map_or_else(Vec::new, |r| r.keys))
}

fn read_imported() -> Result<Option<String>, String> {
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    #[cfg(target_os = "macos")]
    if dev_seed_file().is_none() {
        return match security_framework::passwords::get_generic_password(&crate::accounts::service(), IMPORTED) {
            Ok(bytes) => Ok(Some(text(bytes))),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(e.to_string()),
        };
    }
    #[cfg(target_os = "linux")]
    if dev_seed_file().is_none() {
        return crate::secret_service::load(IMPORTED, &file(IMPORTED)?).map(|found| found.map(text));
    }
    #[cfg(windows)]
    if dev_seed_file().is_none() {
        return crate::dpapi::load(&file(IMPORTED)?).map(|found| found.map(text));
    }
    match std::fs::read(file(IMPORTED)?) {
        Ok(bytes) => Ok(Some(text(bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn put_imported_keys(keys: &[Key]) -> Result<(), String> {
    let text = (!keys.is_empty()).then(|| identity_backup::export(None, keys, crate::now_ms()));
    write_imported(text.as_deref())?;
    *IMPORTED_CACHE.lock().unwrap() = Some(text);
    Ok(())
}

fn write_imported(text: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if dev_seed_file().is_none() {
        let saved = match text {
            None => security_framework::passwords::delete_generic_password(&crate::accounts::service(), IMPORTED).or_else(|e| if e.code() == NOT_FOUND { Ok(()) } else { Err(e) }),
            Some(t) => security_framework::passwords::set_generic_password(&crate::accounts::service(), IMPORTED, t.as_bytes()),
        };
        return saved.map_err(|e| trf!("Couldn't save your identity to the keychain: {why}", why = e));
    }
    #[cfg(target_os = "linux")]
    if dev_seed_file().is_none() {
        return crate::secret_service::save(IMPORTED, &file(IMPORTED)?, text.map(str::as_bytes), true).map_err(|e| trf!("Couldn't save your identity: {why}", why = e));
    }
    #[cfg(windows)]
    if dev_seed_file().is_none() {
        return crate::dpapi::save(&file(IMPORTED)?, text.map(str::as_bytes), true).map_err(|e| trf!("Couldn't save your identity: {why}", why = e));
    }
    let path = file(IMPORTED)?;
    let Some(text) = text else {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(trf!("Couldn't save your identity: {why}", why = e)),
            _ => Ok(()),
        };
    };
    let next = path.with_extension("next");
    let _ = std::fs::remove_file(&next);
    write_private(&next, text.as_bytes())?;
    std::fs::rename(&next, path).map_err(|e| trf!("Couldn't save your identity: {why}", why = e))
}

// Uncached, for an account that isn't the one in use. iCloud's copy stays: the phone uses it.
pub fn erase() -> Result<(), String> {
    write_imported(None)?;
    if let Some(p) = dev_seed_file() {
        return match std::fs::remove_file(p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    #[cfg(target_os = "macos")]
    return security_framework::passwords::delete_generic_password(&crate::accounts::service(), ACCOUNT).or_else(|e| if e.code() == NOT_FOUND { Ok(()) } else { Err(e.to_string()) });
    #[cfg(target_os = "linux")]
    return crate::secret_service::save(ACCOUNT, &path()?, None, true);
    #[cfg(windows)]
    return crate::dpapi::save(&path()?, None, true).map_err(|e| e.to_string());
}

pub fn identity_for(seed: &[u8; SEED_BYTES], scope: &str) -> Result<Identity, String> {
    match imported_keys()?.into_iter().find(|k| k.scope == scope) {
        Some(k) => Ok(k.identity),
        None => gryt_core::seed::local_identity(seed, scope),
    }
}

pub fn replace(seed: &[u8; SEED_BYTES]) -> Result<(), String> {
    assert_usable_seed(seed)?;
    if KEEP_OFF_ICLOUD.get() {
        gryt_session::storage::Storage::put(&Store, OFF_ICLOUD, b"1")?;
    }
    #[cfg(target_os = "macos")]
    if dev_seed_file().is_none() && !is_off_icloud() {
        write_synced(seed);
    }
    match dev_seed_file() {
        Some(p) => replace_file(std::path::Path::new(&p), seed),
        #[cfg(target_os = "macos")]
        None => write(seed),
        #[cfg(target_os = "linux")]
        None => crate::secret_service::save(ACCOUNT, &path()?, Some(to_hex(seed).as_bytes()), true).map_err(|e| trf!("Couldn't save your identity: {why}", why = e)),
        #[cfg(windows)]
        None => crate::dpapi::save(&path()?, Some(to_hex(seed).as_bytes()), true).map_err(|e| trf!("Couldn't save your identity: {why}", why = e)),
    }?;
    *SEED.lock().unwrap() = Some(*seed);
    Ok(())
}

fn replace_file(path: &std::path::Path, seed: &[u8]) -> Result<(), String> {
    let next = path.with_extension("next");
    let _ = std::fs::remove_file(&next);
    write_file(&next, seed)?;
    std::fs::rename(&next, path).map_err(|e| trf!("Couldn't save your identity: {why}", why = e))
}

fn from_hex(mut text: Vec<u8>) -> Result<[u8; SEED_BYTES], String> {
    let mut seed = [0u8; SEED_BYTES];
    let hex = std::str::from_utf8(&text).map(str::trim).unwrap_or_default();
    let parsed = hex.len() == SEED_BYTES * 2
        && seed.iter_mut().enumerate().all(|(i, b)| hex.get(2 * i..2 * i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).map(|v| *b = v).is_some());
    wipe(&mut text);
    if !parsed {
        wipe(&mut seed);
        return Err(tr(LOCKED).into());
    }
    Ok(seed)
}

struct Hex(String);

impl std::ops::Deref for Hex {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl Drop for Hex {
    fn drop(&mut self) {
        wipe(unsafe { self.0.as_mut_vec() });
    }
}

fn to_hex(seed: &[u8]) -> Hex {
    let mut hex = String::with_capacity(seed.len() * 2);
    for b in seed {
        hex.push(char::from_digit(u32::from(b >> 4), 16).expect("a nibble"));
        hex.push(char::from_digit(u32::from(b & 15), 16).expect("a nibble"));
    }
    Hex(hex)
}

fn wipe(bytes: &mut [u8]) {
    bytes.iter_mut().for_each(|b| unsafe { std::ptr::write_volatile(b, 0) });
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
const ACCOUNT: &str = "identity-seed";
#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
fn synced_options() -> security_framework::passwords_options::PasswordOptions {
    let mut o = security_framework::passwords_options::PasswordOptions::new_generic_password("chat.gryt.identity", "seed");
    o.set_access_group("8883W2XTQ8.chat.gryt.app");
    o.set_access_synchronized(Some(true));
    o.use_protected_keychain();
    o
}

#[cfg(target_os = "macos")]
fn synced() -> Option<[u8; SEED_BYTES]> {
    // iCloud holds one identity, the phone's, so only the first account here is that person.
    if crate::accounts::active() != crate::accounts::FIRST {
        return None;
    }
    from_hex(security_framework::passwords::generic_password(synced_options()).ok()?).ok()
}

#[cfg(not(target_os = "macos"))]
fn synced() -> Option<[u8; SEED_BYTES]> {
    None
}

// Anything but "not found" counts: a locked or damaged item may still be the phone's seed.
#[cfg(target_os = "macos")]
pub fn in_icloud() -> bool {
    if dev_seed_file().is_some() || crate::accounts::active() != crate::accounts::FIRST {
        return false;
    }
    !matches!(security_framework::passwords::generic_password(synced_options()), Err(e) if e.code() == NOT_FOUND)
}

#[cfg(not(target_os = "macos"))]
pub fn in_icloud() -> bool {
    false
}

// A locked or damaged item can't be compared, so it counts as another identity.
pub fn other_than_icloud(seed: &[u8; SEED_BYTES]) -> bool {
    differs(in_icloud(), is_off_icloud, synced, seed)
}

fn differs(in_icloud: bool, off: impl FnOnce() -> bool, synced: impl FnOnce() -> Option<[u8; SEED_BYTES]>, seed: &[u8; SEED_BYTES]) -> bool {
    in_icloud && !off() && synced().as_ref() != Some(seed)
}

const OFF_ICLOUD: &str = "seed-off-icloud";

thread_local!(static KEEP_OFF_ICLOUD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

// An iCloud item that hasn't synced yet looks missing, so the seed written here stays on this Mac and is read from here from then on.
pub fn off_icloud<T>(f: impl FnOnce() -> T) -> T {
    KEEP_OFF_ICLOUD.set(true);
    let out = f();
    KEEP_OFF_ICLOUD.set(false);
    out
}

// A marker that can't be read counts as set, so a read error never lets iCloud back in.
pub fn is_off_icloud() -> bool {
    !matches!(gryt_session::storage::Storage::get(&Store, OFF_ICLOUD), Ok(None))
}

#[cfg(target_os = "macos")]
fn write_synced(seed: &[u8]) {
    if crate::accounts::active() != crate::accounts::FIRST {
        return;
    }
    let _ = security_framework::passwords::set_generic_password_options(to_hex(seed).as_bytes(), synced_options());
}

#[cfg(target_os = "macos")]
fn read() -> Result<Option<[u8; SEED_BYTES]>, String> {
    match security_framework::passwords::get_generic_password(&crate::accounts::service(), ACCOUNT) {
        Ok(text) => from_hex(text).map(Some),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(_) => Err(tr(LOCKED).into()),
    }
}

#[cfg(target_os = "macos")]
fn write(seed: &[u8]) -> Result<(), String> {
    security_framework::passwords::set_generic_password(&crate::accounts::service(), ACCOUNT, to_hex(seed).as_bytes())
        .map_err(|e| trf!("Couldn't save your identity to the keychain: {why}", why = e))
}

#[cfg(not(target_os = "macos"))]
fn path() -> Result<std::path::PathBuf, String> {
    let base = crate::local_store::config_base().ok_or(tr("No folder to keep your identity in."))?;
    Ok(base.join("gryt-rs").join("identity-seed"))
}

#[cfg(target_os = "linux")]
fn read() -> Result<Option<[u8; SEED_BYTES]>, String> {
    match crate::secret_service::load(ACCOUNT, &path()?) {
        Ok(found) => found.map(from_hex).transpose(),
        Err(e) => {
            eprintln!("seed     {e}");
            Err(tr(LOCKED).into())
        }
    }
}

#[cfg(target_os = "linux")]
fn write(seed: &[u8]) -> Result<(), String> {
    crate::secret_service::save(ACCOUNT, &path()?, Some(to_hex(seed).as_bytes()), false).map_err(|e| trf!("Couldn't save your identity: {why}", why = e))
}

#[cfg(windows)]
fn read() -> Result<Option<[u8; SEED_BYTES]>, String> {
    match crate::dpapi::load(&path()?) {
        Ok(found) => found.map(from_hex).transpose(),
        Err(e) => {
            eprintln!("seed     {e}");
            Err(tr(LOCKED).into())
        }
    }
}

#[cfg(windows)]
fn write(seed: &[u8]) -> Result<(), String> {
    crate::dpapi::save(&path()?, Some(to_hex(seed).as_bytes()), false).map_err(|e| trf!("Couldn't save your identity: {why}", why = e))
}

fn read_file(path: &std::path::Path) -> Result<Option<[u8; SEED_BYTES]>, String> {
    match std::fs::read(path) {
        Ok(text) => from_hex(text).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(tr(LOCKED).into()),
    }
}

fn write_file(path: &std::path::Path, seed: &[u8]) -> Result<(), String> {
    write_private(path, to_hex(seed).as_bytes())
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| trf!("Couldn't save your identity: {why}", why = e);
    std::fs::create_dir_all(path.parent().expect("has a parent")).map_err(fail)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path).map_err(fail)?, bytes).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::seed::generate_seed;

    #[test]
    fn a_seed_the_import_writes_stays_off_icloud_for_good() {
        replace(&generate_seed()).unwrap();
        assert!(!is_off_icloud());
        off_icloud(|| replace(&generate_seed())).unwrap();
        assert!(is_off_icloud());
        replace(&generate_seed()).unwrap();
        assert!(is_off_icloud(), "a later seed change doesn't write to iCloud either");
    }

    #[test]
    fn a_release_build_ignores_the_seed_file_override() {
        assert_eq!(seed_file_override(Some("/tmp/seed".into()), false), None);
        assert_eq!(seed_file_override(Some("/tmp/seed".into()), true), Some("/tmp/seed".into()));
    }

    #[test]
    fn hex_round_trips_and_junk_is_locked_not_replaced() {
        let seed = generate_seed();
        assert_eq!(from_hex(to_hex(&seed).as_bytes().to_vec()).unwrap(), seed);
        assert_eq!(from_hex(b"zz".to_vec()).unwrap_err(), tr(LOCKED));
        assert_eq!(from_hex(b"0102".to_vec()).unwrap_err(), tr(LOCKED));
    }

    #[test]
    fn only_a_seed_unlike_the_icloud_one_is_asked_about() {
        let (phone, other) = (generate_seed(), generate_seed());
        assert!(!differs(true, || false, || Some(phone), &phone));
        assert!(differs(true, || false, || Some(phone), &other));
        assert!(differs(true, || false, || None, &other));
        assert!(!differs(true, || true, || Some(phone), &other));
        assert!(!differs(false, || false, || None, &other));
    }
}
