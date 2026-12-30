use crate::trf;
use crate::lang::tr;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

use crate::{semver, update_sign};

// One release holds the server program for good, so a client finds it without going through the app's versions.
pub const TAG: &str = "server-program";
pub const PLATFORM: Option<&str> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("mac-arm64")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("win-x64")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-x64")
} else {
    None
};
const CONTEXT: &[u8] = b"gryt-rs server manifest v1\n";
pub const SERVER: &str = "gryt-server";
pub const SFU: &str = "gryt-sfu";
pub const WORKER: &str = "gryt-image-worker";
pub const MANIFEST: &str = "manifest.json";
pub const NEXT: &str = "next";
pub const PREVIOUS: &str = "previous";
const PART_MAX: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub at: String,
    pub size: u64,
    pub sha512: String,
    pub raw_size: u64,
    pub raw_sha512: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub parts: Vec<Part>,
}

impl Manifest {
    pub fn size(&self) -> u64 {
        self.parts.iter().map(|p| p.size).sum()
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        let file = file_name(name);
        self.parts.iter().find(|p| p.name == file)
    }
}

pub fn file_name(program: &str) -> String {
    format!("{program}{}", std::env::consts::EXE_SUFFIX)
}

pub fn manifest_asset(platform: &str, beta: bool) -> String {
    format!("server-{platform}{}.json", if beta { "-beta" } else { "" })
}

fn sha512(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(Sha512::digest(bytes))
}

pub fn pack(name: &str, at: &str, raw: &[u8]) -> (Part, Vec<u8>) {
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(raw, 9);
    let part = Part { name: name.into(), at: at.into(), size: packed.len() as u64, sha512: sha512(&packed), raw_size: raw.len() as u64, raw_sha512: sha512(raw) };
    (part, packed)
}

// The signature is the first line, so the two can never be from different releases.
pub fn seal(m: &Manifest, secret: &[u8; 32]) -> String {
    seal_as(CONTEXT, m, secret)
}

pub(crate) fn seal_as(context: &[u8], m: &Manifest, secret: &[u8; 32]) -> String {
    let json = serde_json::to_string_pretty(m).expect("plain strings and numbers");
    format!("{}\n{json}", update_sign::sign_as(context, json.as_bytes(), secret))
}

pub fn open(sealed: &[u8]) -> Result<Manifest, String> {
    open_with(sealed, update_sign::KEYS)
}

fn open_with(sealed: &[u8], keys: &[[u8; 32]]) -> Result<Manifest, String> {
    open_as(CONTEXT, sealed, keys, |m| [SERVER, SFU, WORKER].iter().all(|p| m.part(p).is_some()) && m.parts.iter().all(|p| expected(&p.name)))
}

pub(crate) fn open_as(context: &[u8], sealed: &[u8], keys: &[[u8; 32]], holds: impl Fn(&Manifest) -> bool) -> Result<Manifest, String> {
    let at = sealed.iter().position(|b| *b == b'\n').ok_or("the program's list isn't signed by Gryt")?;
    let (sig, json) = (&sealed[..at], &sealed[at + 1..]);
    if !update_sign::signed(&[context, json].concat(), sig, keys) {
        return Err("the program's list isn't signed by Gryt".into());
    }
    let m: Manifest = serde_json::from_slice(json).map_err(|_| "the program's list doesn't read")?;
    let sound = semver::valid(&m.version).is_some()
        && holds(&m)
        && m.parts.iter().all(|p| bare(&p.name) && bare(&p.at) && p.size <= PART_MAX && p.raw_size <= PART_MAX)
        && m.parts.iter().enumerate().all(|(i, p)| m.parts[..i].iter().all(|q| q.name != p.name));
    sound.then_some(m).ok_or_else(|| "the program's list doesn't check out".into())
}

// dav1d comes along on macOS, under whatever number its library has.
fn expected(name: &str) -> bool {
    [SERVER, SFU, WORKER].iter().any(|p| file_name(p) == name) || (name.starts_with("libdav1d.") && bare(name))
}

fn bare(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains("..") && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn newer(advertised: &str, installed: Option<&str>) -> bool {
    installed.is_none_or(|i| semver::gt(advertised, i))
}

pub fn unpack(part: &Part, packed: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || trf!("the download of {file} didn't match its list", file = part.name);
    if packed.len() as u64 != part.size || sha512(packed) != part.sha512 {
        return Err(bad());
    }
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, part.raw_size as usize).ok().filter(|raw| raw_matches(part, raw)).ok_or_else(bad)
}

pub fn raw_matches(part: &Part, raw: &[u8]) -> bool {
    raw.len() as u64 == part.raw_size && sha512(raw) == part.raw_sha512
}

pub fn installed(dir: &Path) -> Option<Manifest> {
    open(&std::fs::read(dir.join(MANIFEST)).ok()?).ok()
}

pub fn check(dir: &Path) -> Result<Manifest, String> {
    let m = installed(dir).ok_or(tr("the server program is missing"))?;
    m.parts.iter().try_for_each(|part| check_part(dir, part)).map(|_| m)
}

pub(crate) fn check_part(dir: &Path, part: &Part) -> Result<(), String> {
    let path = dir.join(&part.name);
    let plain = std::fs::symlink_metadata(&path).is_ok_and(|f| f.is_file());
    if !plain || !std::fs::read(&path).is_ok_and(|raw| raw_matches(part, &raw)) {
        return Err(trf!("{file} is missing or changed", file = part.name));
    }
    signed_by_gryt(&path, None).then_some(()).ok_or_else(|| trf!("{file} isn't signed by Gryt", file = part.name))
}

// Checked before every start, since anything the user runs can write to this folder.
pub fn program(dir: &Path, name: &str) -> Result<PathBuf, String> {
    // A debug build runs the ones built next to it.
    if !(cfg!(debug_assertions) && !dir.join(MANIFEST).exists()) {
        let m = installed(dir).ok_or(tr("the server program is missing"))?;
        for part in m.parts.iter().filter(|p| p.name == file_name(name) || p.name.starts_with("lib")) {
            check_part(dir, part)?;
        }
    }
    Ok(dir.join(file_name(name)))
}

pub const TEAM: &str = "8883W2XTQ8";

pub fn signed_by_gryt(path: &Path, identifier: Option<&str>) -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    let identifier = identifier.map(|i| format!(" and identifier \"{i}\"")).unwrap_or_default();
    let requirement = format!("=anchor apple generic and certificate leaf[subject.OU] = \"{TEAM}\"{identifier} and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists");
    std::process::Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict", "-R"]).arg(requirement).arg(path).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

// No version in the path: Windows Firewall remembers programs by where they are.
pub fn folder() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return Some(var("LOCALAPPDATA")?.join("Gryt").join("server"));
    }
    let data = var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(if cfg!(target_os = "macos") { "Library/Application Support" } else { ".local/share" })))?;
    Some(data.join(if cfg!(target_os = "macos") { "GrytRS" } else { "gryt-rs" }).join("server"))
}

fn swap(from: &Path, to: &Path, names: &[String]) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for (i, name) in names.iter().enumerate() {
        if let Err(e) = std::fs::rename(from.join(name), to.join(name)) {
            for name in &names[..i] {
                let _ = std::fs::rename(to.join(name), from.join(name));
            }
            return Err(e);
        }
    }
    Ok(())
}

fn names(m: &Manifest) -> Vec<String> {
    m.parts.iter().map(|p| p.name.clone()).chain([MANIFEST.to_string()]).collect()
}

// Moves what's in `next` into place and what was there into `previous`. A program that runs can be renamed on every OS.
pub fn put_in_place(dir: &Path) -> Result<Manifest, String> {
    let next = dir.join(NEXT);
    let new = check(&next)?;
    let was = installed(dir);
    if was.as_ref().is_some_and(|was| semver::gt(&was.version, &new.version)) {
        return Err(trf!("{version} is older than what's installed", version = new.version));
    }
    let previous = dir.join(PREVIOUS);
    if previous.exists() {
        std::fs::remove_dir_all(&previous).map_err(|e| e.to_string())?;
    }
    if let Some(was) = &was {
        swap(dir, &previous, &names(was)).map_err(|e| e.to_string())?;
    }
    if let Err(e) = swap(&next, dir, &names(&new)) {
        if let Some(was) = &was {
            let _ = swap(&previous, dir, &names(was));
        }
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&next);
    Ok(new)
}

pub fn go_back(dir: &Path) -> Result<Manifest, String> {
    let previous = dir.join(PREVIOUS);
    let was = check(&previous)?;
    let bad = dir.join("bad");
    let _ = std::fs::remove_dir_all(&bad);
    if let Some(now) = installed(dir) {
        swap(dir, &bad, &names(&now)).map_err(|e| e.to_string())?;
    }
    swap(&previous, dir, &names(&was)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&bad);
    Ok(was)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: [u8; 32] = [7; 32];

    fn made(version: &str) -> (Manifest, Vec<(String, Vec<u8>)>) {
        let raw: Vec<(String, Vec<u8>)> = [SERVER, SFU, WORKER].iter().map(|p| (file_name(p), format!("{p} {version}").into_bytes())).collect();
        let parts = raw.iter().map(|(n, b)| pack(n, &format!("{n}-{version}.z"), b).0).collect();
        (Manifest { version: version.into(), parts }, raw)
    }

    #[test]
    fn a_sealed_list_opens_only_unchanged_and_under_our_key() {
        let keys = [update_sign::public_key(&SECRET)];
        let (m, _) = made("1.2.0");
        let sealed = seal(&m, &SECRET);
        assert_eq!(open_with(sealed.as_bytes(), &keys), Ok(m));
        assert!(open_with(sealed.replace("1.2.0", "1.2.1").as_bytes(), &keys).is_err());
        assert!(open_with(sealed.as_bytes(), &[[1; 32]]).is_err());
        assert!(open_with(b"", &keys).is_err());
    }

    #[test]
    fn a_signed_app_manifest_cant_stand_in_for_the_server_program() {
        let json = serde_json::to_string(&made("1.2.0").0).unwrap();
        let sealed = format!("{}\n{json}", update_sign::sign(json.as_bytes(), &SECRET));
        assert!(open_with(sealed.as_bytes(), &[update_sign::public_key(&SECRET)]).is_err());
    }

    #[test]
    fn only_the_expected_files_get_in() {
        let keys = [update_sign::public_key(&SECRET)];
        let refused = |change: &dyn Fn(&mut Manifest)| {
            let mut m = made("1.2.0").0;
            change(&mut m);
            open_with(seal(&m, &SECRET).as_bytes(), &keys).is_err()
        };
        assert!(!refused(&|_| ()));
        for name in ["../gryt-server", "a/b", "evil", "libdav1d./../x", "", ".hidden"] {
            assert!(refused(&|m| m.parts.push(Part { name: name.into(), ..m.parts[0].clone() })), "{name}");
            assert!(refused(&|m| m.parts[0].at = format!("https://{name}/x")), "{name}");
        }
        assert!(!refused(&|m| m.parts.push(Part { name: "libdav1d.7.dylib".into(), ..m.parts[0].clone() })));
        assert!(refused(&|m| m.parts.push(m.parts[0].clone())), "twice");
        assert!(refused(&|m| drop(m.parts.pop())), "one missing");
        assert!(refused(&|m| m.parts[0].raw_size = PART_MAX + 1));
        assert!(refused(&|m| m.version = "../1".into()));
    }

    #[test]
    fn a_download_is_checked_before_and_after_unpacking() {
        let (part, packed) = pack("gryt-server", "x.z", &[5; 9000]);
        assert_eq!(unpack(&part, &packed).unwrap(), [5; 9000]);
        assert!(unpack(&part, &packed[..packed.len() - 1]).is_err());
        let mut flipped = packed.clone();
        flipped[4] ^= 1;
        assert!(unpack(&part, &flipped).is_err());
        assert!(unpack(&Part { raw_size: 100, ..part.clone() }, &packed).is_err(), "bigger than it says");
        assert!(unpack(&Part { raw_sha512: String::new(), ..part }, &packed).is_err());
    }

    #[test]
    fn versions_only_go_up() {
        assert!(newer("1.0.0", None));
        assert!(newer("1.0.1", Some("1.0.0")) && newer("1.0.1", Some("1.0.1-beta.2")));
        assert!(!newer("1.0.0", Some("1.0.0")) && !newer("1.0.0", Some("1.0.1-beta.1")));
    }

    #[test]
    fn a_half_done_swap_puts_everything_back() {
        let dir = std::env::temp_dir().join(format!("gryt-swap-test-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a"), "a").unwrap();
        assert!(swap(&from, &to, &["a".into(), "missing".into()]).is_err());
        assert!(from.join("a").exists() && !to.join("a").exists());
        swap(&from, &to, &["a".into()]).unwrap();
        assert!(to.join("a").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
