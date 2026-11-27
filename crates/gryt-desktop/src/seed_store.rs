//! The identity seed, made once on first use and kept the way Gryt's `identity-keys.ts`
//! keeps it: in the macOS Keychain. Every guest key is worked out from it per server.

use gryt_core::seed::{assert_usable_seed, generate_seed, SEED_BYTES};

static SEED: std::sync::OnceLock<Result<[u8; SEED_BYTES], String>> = std::sync::OnceLock::new();

/// Gryt's message when a saved seed won't open. A new one is never made over it.
const LOCKED: &str = "Your saved identity could not be unlocked. If this computer's keychain was reset, restore it from your 24 words.";

/// Dev runs: a seed in this file instead of the Keychain, so a rebuilt binary starts without
/// a prompt and a test identity never touches the real one.
const DEV_SEED_FILE: &str = "GRYT_RS_SEED_FILE";

pub fn seed() -> Result<[u8; SEED_BYTES], String> {
    SEED.get_or_init(|| {
        let dev = std::env::var_os(DEV_SEED_FILE).map(std::path::PathBuf::from);
        // The account's own seed, where this build may read it, before anything kept only here. Read
        // first, so a build signed differently isn't held up by a Keychain prompt for the local one.
        let stored = match (&dev, dev.is_none().then(synced).flatten()) {
            (_, Some(s)) => {
                println!("seed     from iCloud Keychain");
                Some(s)
            }
            (Some(p), None) => read_file(p)?,
            (None, None) => read()?,
        };
        let seed = match stored {
            Some(s) => s,
            None => {
                let s = generate_seed();
                crate::account_key::set_words_unsaved(true);
                match &dev {
                    Some(p) => write_file(p, &s)?,
                    None => write(&s)?,
                }
                s
            }
        };
        assert_usable_seed(&seed)?;
        Ok(seed)
    })
    .clone()
}

/// `restoreIdentityFromWords`' write: the seed the words describe, in place of this one. The app
/// relaunches straight after, since every key in memory came from the old seed.
pub fn replace(seed: &[u8; SEED_BYTES]) -> Result<(), String> {
    assert_usable_seed(seed)?;
    // Restored on purpose, so iCloud follows, as Gryt Chat and the phone do.
    #[cfg(target_os = "macos")]
    if std::env::var_os(DEV_SEED_FILE).is_none() {
        write_synced(seed);
    }
    match std::env::var_os(DEV_SEED_FILE) {
        Some(p) => replace_file(std::path::Path::new(&p), seed),
        #[cfg(target_os = "macos")]
        None => write(seed),
        #[cfg(not(target_os = "macos"))]
        None => replace_file(&path()?, seed),
    }
}

/// A new file beside the old one, then renamed over it, so a failed write leaves the old seed.
fn replace_file(path: &std::path::Path, seed: &[u8]) -> Result<(), String> {
    let next = path.with_extension("next");
    let _ = std::fs::remove_file(&next);
    write_file(&next, seed)?;
    std::fs::rename(&next, path).map_err(|e| format!("Couldn't save your identity: {e}"))
}

fn from_hex(text: &[u8]) -> Result<[u8; SEED_BYTES], String> {
    let text = std::str::from_utf8(text).map_err(|_| LOCKED.to_string())?.trim();
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect::<Option<_>>()
        .ok_or_else(|| LOCKED.to_string())?;
    bytes.try_into().map_err(|_| LOCKED.to_string())
}

fn to_hex(seed: &[u8]) -> String {
    seed.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(target_os = "macos")]
const SERVICE: &str = "gryt-rs";
#[cfg(target_os = "macos")]
const ACCOUNT: &str = "identity-seed";

/// The seed Gryt Chat and the iPhone app keep in iCloud Keychain (GRYT-1881). Only a build signed
/// with Gryt's provisioning profile is in this access group; any other reads nothing.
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
    from_hex(&security_framework::passwords::generic_password(synced_options()).ok()?).ok()
}

#[cfg(not(target_os = "macos"))]
fn synced() -> Option<[u8; SEED_BYTES]> {
    None
}

#[cfg(target_os = "macos")]
fn write_synced(seed: &[u8]) {
    let _ = security_framework::passwords::set_generic_password_options(to_hex(seed).as_bytes(), synced_options());
}

#[cfg(target_os = "macos")]
fn read() -> Result<Option<[u8; SEED_BYTES]>, String> {
    const NOT_FOUND: i32 = -25300;
    match security_framework::passwords::get_generic_password(SERVICE, ACCOUNT) {
        Ok(text) => from_hex(&text).map(Some),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(_) => Err(LOCKED.into()),
    }
}

#[cfg(target_os = "macos")]
fn write(seed: &[u8]) -> Result<(), String> {
    security_framework::passwords::set_generic_password(SERVICE, ACCOUNT, to_hex(seed).as_bytes())
        .map_err(|e| format!("Couldn't save your identity to the keychain: {e}"))
}

// shortcut: a plain file outside macOS, readable only by this user on Unix. Windows needs
// DPAPI like Gryt's safeStorage before the port ships there (GRYT-2232).
#[cfg(not(target_os = "macos"))]
fn path() -> Result<std::path::PathBuf, String> {
    let base = crate::local_store::config_base().ok_or("No folder to keep your identity in.")?;
    Ok(base.join("gryt-rs").join("identity-seed"))
}

#[cfg(not(target_os = "macos"))]
fn read() -> Result<Option<[u8; SEED_BYTES]>, String> {
    read_file(&path()?)
}

#[cfg(not(target_os = "macos"))]
fn write(seed: &[u8]) -> Result<(), String> {
    write_file(&path()?, seed)
}

fn read_file(path: &std::path::Path) -> Result<Option<[u8; SEED_BYTES]>, String> {
    match std::fs::read(path) {
        Ok(text) => from_hex(&text).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(LOCKED.into()),
    }
}

fn write_file(path: &std::path::Path, seed: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Couldn't save your identity: {e}");
    std::fs::create_dir_all(path.parent().expect("has a parent")).map_err(fail)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path).map_err(fail)?, to_hex(seed).as_bytes()).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_junk_is_locked_not_replaced() {
        let seed = generate_seed();
        assert_eq!(from_hex(to_hex(&seed).as_bytes()).unwrap(), seed);
        assert_eq!(from_hex(b"zz").unwrap_err(), LOCKED);
        assert_eq!(from_hex(b"0102").unwrap_err(), LOCKED);
    }
}
