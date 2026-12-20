use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::http::{self, status_text};
use crate::updater::{github_json, newer};

const LIMIT: Duration = Duration::from_secs(120);
const BINARY_CAP: usize = 128 << 20;
// goreleaser ships Windows as a .zip and everything else as a .tar.gz.
const ARCHIVE: &str = if cfg!(windows) { ".zip" } else { ".tar.gz" };
const BINARY: &str = if cfg!(windows) { "gryt.exe" } else { "gryt" };

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

fn latest(beta: bool, limit: Duration) -> Result<Release, String> {
    if !beta {
        let body = github_json("https://api.github.com/repos/Gryt-chat/cli/releases/latest", limit)?;
        return serde_json::from_slice(&body).map_err(|e| e.to_string());
    }
    let body = github_json("https://api.github.com/repos/Gryt-chat/cli/releases?per_page=10", limit)?;
    let list: Vec<Release> = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    list.into_iter().find(|r| !r.draft).ok_or_else(|| "no installable release found".into())
}

pub fn check_channel(beta: bool, limit: Duration) -> Result<String, String> {
    latest(beta, limit).map(|r| r.tag_name)
}

pub fn apply_newest(beta: bool) -> Result<String, String> {
    let release = latest(beta, LIMIT)?;
    apply(&release, &self_path()?)?;
    Ok(release.tag_name)
}

pub fn run_cli(version: &str, beta: bool, args: &[String]) -> i32 {
    let check_only = args.first().is_some_and(|a| a == "--check" || a == "check");
    let release = match latest(beta, LIMIT) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("gryt: could not reach the releases API: {e}");
            return 1;
        }
    };
    let tag = &release.tag_name;
    if !newer(version, tag) {
        println!("gryt {version} is the newest release.");
        return 0;
    }
    if check_only {
        println!("{tag} is available. You have {version}. Run: gryt update");
        return 0;
    }
    let path = self_path().unwrap_or_else(|e| crate::fatal(e));
    println!("Updating {version} to {tag}");
    if let Err(e) = apply(&release, &path) {
        eprintln!("gryt: {e}");
        eprintln!("If the binary is somewhere you cannot write, re-run the installer instead:");
        eprintln!("  curl -fsSL https://get.gryt.chat | sh");
        return 1;
    }
    println!("Updated to {tag}");
    0
}

fn self_path() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(std::fs::canonicalize(&me).unwrap_or(me))
}

fn platform() -> (&'static str, &'static str) {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    (os, arch)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let res = http::block_on(LIMIT, gryt_core::http::get_following(url, BINARY_CAP))?;
    if res.status != 200 {
        return Err(format!("downloading {url}: {}", status_text(res.status)));
    }
    Ok(res.body)
}

fn apply(release: &Release, path: &Path) -> Result<(), String> {
    let (os, arch) = platform();
    let assets: BTreeMap<&str, &str> =
        release.assets.iter().map(|a| (a.name.as_str(), a.browser_download_url.as_str())).collect();
    let Some((name, url)) = assets.iter().find(|(n, _)| {
        let lower = n.to_lowercase();
        lower.ends_with(ARCHIVE) && lower.contains(os) && lower.contains(arch)
    }) else {
        return Err(format!("{} has no {os}/{arch} build", release.tag_name));
    };
    let archive = download(url)?;
    if let Some(sums) = assets.get("checksums.txt") {
        verify(&download(sums)?, name, &archive)?;
    }
    let binary = if ARCHIVE == ".zip" { extract_zip(&archive)? } else { extract(&archive)? };

    let dir = path.parent().unwrap_or(Path::new("."));
    let temp = dir.join(format!(".gryt-update-{}", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    // create_new refuses an existing file or symlink, so a planted link can't redirect the write.
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).and_then(|mut f| std::io::Write::write_all(&mut f, &binary)).map_err(|e| format!("cannot write to {}: {e}", dir.display()));
    let result = written.and_then(|()| {
        #[cfg(unix)]
        std::fs::set_permissions(&temp, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        return replace_windows(path, &temp);
        #[cfg(not(windows))]
        std::fs::rename(&temp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
    });
    let _ = std::fs::remove_file(&temp);
    result
}

#[cfg(any(windows, test))]
fn replace_windows(path: &Path, temp: &Path) -> Result<(), String> {
    let backup = old_path(path);
    std::fs::rename(path, &backup).map_err(|e| format!("cannot back up {}: {e}", path.display()))?;
    if let Err(install) = std::fs::rename(temp, path) {
        std::fs::rename(&backup, path).map_err(|restore| {
            format!("cannot replace {}: {install}. Restore failed: {restore}. Previous executable: {}", path.display(), backup.display())
        })?;
        return Err(format!("cannot replace {}: {install}. Restored previous executable.", path.display()));
    }
    Ok(())
}

#[cfg_attr(not(windows), allow(dead_code))]
fn old_path(path: &Path) -> std::path::PathBuf {
    path.with_extension(if cfg!(windows) { "exe.old" } else { "old" })
}

fn verify(sums: &[u8], name: &str, archive: &[u8]) -> Result<(), String> {
    let actual: String = Sha256::digest(archive).iter().map(|b| format!("{b:02x}")).collect();
    for line in String::from_utf8_lossy(sums).split('\n') {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 2 || fields[1].trim_start_matches('*') != name {
            continue;
        }
        if fields[0] != actual {
            return Err(format!("checksum mismatch for {name}"));
        }
        return Ok(());
    }
    Err(format!("{name} is not listed in checksums.txt"))
}

fn extract(archive: &[u8]) -> Result<Vec<u8>, String> {
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(archive).read_to_end(&mut tar).map_err(|e| format!("gzip: {e}"))?;
    let mut at = 0;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let text = |range: std::ops::Range<usize>| {
            let field = &header[range];
            let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
            String::from_utf8_lossy(&field[..end]).into_owned()
        };
        let size = usize::from_str_radix(text(124..136).trim(), 8).map_err(|_| "archive/tar: invalid header".to_string())?;
        let (prefix, name) = (text(345..500), text(0..100));
        let name = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let body = at + 512;
        let end = body.checked_add(size).filter(|&e| e <= tar.len()).ok_or("unexpected EOF")?;
        let regular = header[156] == b'0' || header[156] == 0;
        if regular && Path::new(&name).file_name().is_some_and(|f| f == BINARY) {
            return Ok(tar[body..end.min(body + BINARY_CAP)].to_vec());
        }
        at = body + size.div_ceil(512) * 512;
    }
    Err("no gryt binary in the archive".into())
}

fn extract_zip(zip: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "zip: invalid archive".to_string();
    let le = |at: usize, n: usize| -> Result<usize, String> {
        let b = zip.get(at..at + n).ok_or_else(bad)?;
        Ok(b.iter().rev().fold(0, |v, &x| v << 8 | x as usize))
    };
    let eocd = (0..=zip.len().saturating_sub(22)).rev().find(|&i| zip[i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
    let (count, mut at) = (le(eocd + 10, 2)?, le(eocd + 16, 4)?);
    for _ in 0..count {
        if !zip.get(at..).ok_or_else(bad)?.starts_with(b"PK\x01\x02") {
            return Err(bad());
        }
        let (method, csize, usize_, name_len) = (le(at + 10, 2)?, le(at + 20, 4)?, le(at + 24, 4)?, le(at + 28, 2)?);
        let (extra, comment, local) = (le(at + 30, 2)?, le(at + 32, 2)?, le(at + 42, 4)?);
        let name = String::from_utf8_lossy(zip.get(at + 46..at + 46 + name_len).ok_or_else(bad)?);
        at += 46 + name_len + extra + comment;
        if !Path::new(name.as_ref()).file_name().is_some_and(|f| f == BINARY) {
            continue;
        }
        if !zip.get(local..).ok_or_else(bad)?.starts_with(b"PK\x03\x04") {
            return Err(bad());
        }
        let start = local + 30 + le(local + 26, 2)? + le(local + 28, 2)?;
        let data = zip.get(start..start + csize).ok_or("unexpected EOF")?;
        let mut out = Vec::new();
        match method {
            0 => out.extend_from_slice(data),
            8 => {
                flate2::read::DeflateDecoder::new(data).take(BINARY_CAP as u64).read_to_end(&mut out).map_err(|e| format!("deflate: {e}"))?;
            }
            m => return Err(format!("zip: unsupported compression method {m}")),
        }
        if out.len() != usize_.min(BINARY_CAP) {
            return Err(bad());
        }
        return Ok(out);
    }
    Err("no gryt binary in the archive".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: u8, body: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        h[156] = kind;
        h.extend_from_slice(body);
        h.resize(512 + body.len().div_ceil(512) * 512, 0);
        h
    }

    #[test]
    fn failed_replacement_restores_the_original() {
        let dir = std::env::temp_dir().join(format!("gryt-replace-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("gryt.exe");
        let stage = dir.join("stage");
        let backup = old_path(&path);
        std::fs::write(&path, b"previous").unwrap();
        assert!(replace_windows(&path, &stage).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
        assert!(!backup.exists());
        std::fs::write(&stage, b"next").unwrap();
        std::fs::create_dir(&backup).unwrap();
        assert!(replace_windows(&path, &stage).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
        std::fs::remove_dir(&backup).unwrap();
        replace_windows(&path, &stage).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"next");
        assert_eq!(std::fs::read(&backup).unwrap(), b"previous");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(backup).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn old_name_keeps_the_exe_on_windows() {
        let old = old_path(Path::new("gryt.exe"));
        assert_eq!(old.to_str().unwrap(), if cfg!(windows) { "gryt.exe.old" } else { "gryt.old" });
    }

    #[test]
    fn extracts_the_binary_from_a_tar_gz() {
        let path = format!("bin/{BINARY}");
        let mut tar = [entry("LICENSE", b'0', b"agpl"), entry(&path, b'5', b""), entry(&path, b'0', b"\x7fELF")].concat();
        tar.extend_from_slice(&[0u8; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar).unwrap();
        assert_eq!(extract(&gz.finish().unwrap()).unwrap(), b"\x7fELF");
    }

    #[test]
    fn checksums() {
        let sum: String = Sha256::digest(b"x").iter().map(|b| format!("{b:02x}")).collect();
        assert!(verify(format!("{sum}  a.tar.gz\n").as_bytes(), "a.tar.gz", b"x").is_ok());
        assert_eq!(verify(b"00  a.tar.gz", "a.tar.gz", b"x").unwrap_err(), "checksum mismatch for a.tar.gz");
        assert_eq!(verify(b"", "a.tar.gz", b"x").unwrap_err(), "a.tar.gz is not listed in checksums.txt");
    }

    fn zip_of(entries: &[(&str, u16, &[u8], usize)]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for &(name, method, data, size) in entries {
            let local = out.len() as u32;
            let mut head = b"PK\x03\x04".to_vec();
            head.extend_from_slice(&[20, 0, 0, 0]);
            head.extend_from_slice(&method.to_le_bytes());
            head.extend_from_slice(&[0; 16]);
            head.extend_from_slice(&(name.len() as u16).to_le_bytes());
            head.extend_from_slice(&[0, 0]);
            head.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&head);
            out.extend_from_slice(data);
            let mut c = b"PK\x01\x02".to_vec();
            c.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            c.extend_from_slice(&method.to_le_bytes());
            c.extend_from_slice(&[0; 8]);
            c.extend_from_slice(&(data.len() as u32).to_le_bytes());
            c.extend_from_slice(&(size as u32).to_le_bytes());
            c.extend_from_slice(&(name.len() as u16).to_le_bytes());
            c.extend_from_slice(&[0; 12]);
            c.extend_from_slice(&local.to_le_bytes());
            c.extend_from_slice(name.as_bytes());
            central.extend_from_slice(&c);
        }
        let mut end = b"PK\x05\x06".to_vec();
        end.extend_from_slice(&[0; 4]);
        end.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        end.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        end.extend_from_slice(&(central.len() as u32).to_le_bytes());
        end.extend_from_slice(&(out.len() as u32).to_le_bytes());
        end.extend_from_slice(&[0, 0]);
        [out, central, end].concat()
    }

    const BINARY_PATH: &str = if cfg!(windows) { "dist/gryt.exe" } else { "dist/gryt" };

    fn deflate(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut e, data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn extracts_the_binary_from_a_zip() {
        let exe = b"MZ".repeat(5000);
        let packed = deflate(&exe);
        let zip = zip_of(&[("LICENSE", 0, b"agpl", 4), ("gryt_1.0_windows_amd64/", 0, b"", 0), (BINARY_PATH, 8, &packed, exe.len())]);
        assert_eq!(extract_zip(&zip).unwrap(), exe);
        let stored = zip_of(&[(BINARY_PATH, 0, b"MZ!", 3)]);
        assert_eq!(extract_zip(&stored).unwrap(), b"MZ!");
    }

    #[test]
    fn zip_errors() {
        assert_eq!(extract_zip(b"").unwrap_err(), "zip: invalid archive");
        assert_eq!(extract_zip(&zip_of(&[("LICENSE", 0, b"x", 1)])).unwrap_err(), "no gryt binary in the archive");
        assert_eq!(extract_zip(&zip_of(&[(BINARY_PATH, 9, b"x", 1)])).unwrap_err(), "zip: unsupported compression method 9");
        assert_eq!(extract_zip(&zip_of(&[(BINARY_PATH, 0, b"x", 2)])).unwrap_err(), "zip: invalid archive");
        let mut cut = zip_of(&[(BINARY_PATH, 0, b"xyz", 3)]);
        cut.truncate(cut.len() - 30);
        assert!(extract_zip(&cut).is_err());
    }
}
