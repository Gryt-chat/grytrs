// The code behind noise suppression, a library the voice helper loads. Signed and checked like the server program.
use std::path::{Path, PathBuf};

use crate::server_program::{self as sp, Manifest};
use crate::update_sign;

// The number goes up when the app needs another library than the one people have.
pub const TAG: &str = "noise-program-1";
pub const PLATFORM: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "aarch64")) { Some("linux-arm64") } else { sp::PLATFORM };
const CONTEXT: &[u8] = b"gryt-rs noise program manifest v1\n";

pub fn file_name() -> String {
    format!("{}gryt_denoise{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

pub fn manifest_asset(platform: &str) -> String {
    format!("noise-{platform}.json")
}

pub fn seal(m: &Manifest, secret: &[u8; 32]) -> String {
    sp::seal_as(CONTEXT, m, secret)
}

pub fn open(sealed: &[u8]) -> Result<Manifest, String> {
    open_with(sealed, update_sign::KEYS)
}

fn open_with(sealed: &[u8], keys: &[[u8; 32]]) -> Result<Manifest, String> {
    sp::open_as(CONTEXT, sealed, keys, |m| matches!(m.parts.as_slice(), [p] if p.name == file_name()))
}

// Whether it looks installed. Only library() says it may be loaded.
pub fn there(dir: &Path) -> bool {
    [file_name().as_str(), sp::MANIFEST].iter().all(|f| dir.join(f).is_file())
}

pub fn library(dir: &Path) -> Result<PathBuf, String> {
    library_with(dir, update_sign::KEYS)
}

fn library_with(dir: &Path, keys: &[[u8; 32]]) -> Result<PathBuf, String> {
    let sealed = std::fs::read(dir.join(sp::MANIFEST)).map_err(|_| "it's missing")?;
    sp::check_part(dir, &open_with(&sealed, keys)?.parts[0])?;
    Ok(dir.join(file_name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: [u8; 32] = [7; 32];

    fn made(name: &str) -> Manifest {
        Manifest { version: "1.0.0".into(), parts: vec![sp::pack(name, "x-1.0.0.z", b"the library").0] }
    }

    #[test]
    fn only_a_list_of_the_one_library_signed_for_this_opens() {
        let keys = [update_sign::public_key(&SECRET)];
        let good = made(&file_name());
        assert_eq!(open_with(seal(&good, &SECRET).as_bytes(), &keys), Ok(good.clone()));
        assert!(open(seal(&good, &SECRET).as_bytes()).is_err(), "a key the app doesn't have");
        assert!(open_with(sp::seal(&good, &SECRET).as_bytes(), &keys).is_err(), "signed as a server program");
        assert!(open_with(seal(&made("gryt-server"), &SECRET).as_bytes(), &keys).is_err());
        let two = Manifest { parts: [good.parts.clone(), made("libdav1d.7.dylib").parts].concat(), ..good };
        assert!(open_with(seal(&two, &SECRET).as_bytes(), &keys).is_err());
    }

    #[test]
    fn a_changed_or_unsigned_library_isnt_handed_out() {
        let keys = [update_sign::public_key(&SECRET)];
        let dir = std::env::temp_dir().join(format!("gryt-noise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(library_with(&dir, &keys), Err("it's missing".into()));
        std::fs::write(dir.join(sp::MANIFEST), seal(&made(&file_name()), &SECRET)).unwrap();
        assert!(library_with(&dir, &keys).unwrap_err().contains("missing or changed"));
        std::fs::write(dir.join(file_name()), b"the librarY").unwrap();
        assert!(library_with(&dir, &keys).unwrap_err().contains("missing or changed"));
        std::fs::write(dir.join(file_name()), b"the library").unwrap();
        // macOS also wants Apple's word that it's ours, which a test file doesn't have.
        assert_eq!(library_with(&dir, &keys).is_ok(), !cfg!(target_os = "macos"));
        assert!(library_with(&dir, &[[1; 32]]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
