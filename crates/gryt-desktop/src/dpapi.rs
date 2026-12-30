use gryt_core::lang::tr;
use gryt_core::trf;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

const HEADER: &[u8] = b"gryt-dpapi\n";

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 }
}

fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: DPAPI hands back cbData bytes it allocated with LocalAlloc, which the caller frees.
    unsafe {
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        bytes
    }
}

fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input blob borrows `plain` for the length of the call only.
    unsafe { CryptProtectData(&blob(plain), windows::core::w!("Gryt"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }.map_err(|e| trf!("Windows couldn't encrypt it: {why}", why = e))?;
    Ok(take(out))
}

fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input blob borrows `sealed` for the length of the call only.
    unsafe { CryptUnprotectData(&blob(sealed), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }.map_err(|e| trf!("Windows couldn't decrypt it: {why}", why = e))?;
    Ok(take(out))
}

fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
    let sealed = protect(plain)?;
    if unprotect(&sealed)? != plain {
        return Err(tr("what came back isn't what was saved").into());
    }
    Ok([HEADER, &sealed].concat())
}

fn temp(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".next");
    name.into()
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| e.to_string())?;
    f.write_all(bytes).and_then(|()| f.sync_all()).map_err(|e| e.to_string())
}

pub fn load(file: &Path) -> Result<Option<Vec<u8>>, String> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if let Some(sealed) = bytes.strip_prefix(HEADER) {
        return unprotect(sealed).map(Some);
    }
    match save(file, Some(&bytes), true) {
        Ok(()) => println!("dpapi    encrypted {}", file.display()),
        Err(e) => eprintln!("dpapi    {} is still in the clear: {e}", file.display()),
    }
    Ok(Some(bytes))
}

pub fn save(file: &Path, value: Option<&[u8]>, replace: bool) -> Result<(), String> {
    let Some(value) = value else {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    };
    let sealed = seal(value)?;
    std::fs::create_dir_all(file.parent().expect("has a parent")).map_err(|e| e.to_string())?;
    if !replace {
        return write_new(file, &sealed);
    }
    let next = temp(file);
    let _ = std::fs::remove_file(&next);
    write_new(&next, &sealed)?;
    std::fs::rename(&next, file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gryt-dpapi-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        let _ = std::fs::remove_file(&file);
        file
    }

    #[test]
    fn a_saved_value_loads_back_and_isnt_on_disk_in_the_clear() {
        let file = scratch("saved");
        save(&file, Some(b"0123456789abcdef"), false).unwrap();
        let raw = std::fs::read(&file).unwrap();
        assert!(raw.starts_with(HEADER));
        assert!(!raw.windows(16).any(|w| w == b"0123456789abcdef"));
        assert_eq!(load(&file).unwrap().as_deref(), Some(&b"0123456789abcdef"[..]));
        assert!(save(&file, Some(b"other"), false).is_err());
        save(&file, Some(b"other"), true).unwrap();
        assert_eq!(load(&file).unwrap().as_deref(), Some(&b"other"[..]));
        save(&file, None, true).unwrap();
        assert_eq!(load(&file).unwrap(), None);
    }

    #[test]
    fn a_file_left_in_the_clear_is_encrypted_on_first_read() {
        let file = scratch("clear");
        std::fs::write(&file, b"{\"token\":\"t\"}").unwrap();
        assert_eq!(load(&file).unwrap().as_deref(), Some(&b"{\"token\":\"t\"}"[..]));
        assert!(std::fs::read(&file).unwrap().starts_with(HEADER));
        assert_eq!(load(&file).unwrap().as_deref(), Some(&b"{\"token\":\"t\"}"[..]));
        assert!(!temp(&file).exists());
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_missing_one() {
        let file = scratch("damaged");
        std::fs::write(&file, [HEADER, b"not a dpapi blob"].concat()).unwrap();
        assert!(load(&file).is_err());
    }
}
