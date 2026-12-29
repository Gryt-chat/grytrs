use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gryt_core::update_check::{self as uc, Manifest};

use crate::http::{self, status_text};

const LIMIT: Duration = Duration::from_secs(120);
const BINARY_CAP: usize = 128 << 20;
// scripts/bundle-cli.sh packs Windows as a .zip and everything else as a .tar.gz.
const ARCHIVE: &str = if cfg!(windows) { ".zip" } else { ".tar.gz" };
const BINARY: &str = if cfg!(windows) { "gryt.exe" } else { "gryt" };

pub struct Release {
    tag: String,
    base: String,
    manifest: Manifest,
}

pub enum Lookup {
    UpToDate,
    NoBuild(String),
    Found(Release),
}

fn get(url: &str, cap: usize, limit: Duration) -> Result<http::Response, String> {
    http::block_on(limit, gryt_core::http::get_following(url, cap))
}

fn latest(feed: &str, current: &str, beta: bool, limit: Duration) -> Result<Lookup, String> {
    if gryt_core::semver::valid(current).is_none() {
        return Ok(Lookup::UpToDate);
    }
    let atom = get(&uc::atom_url(feed), 2 << 20, limit)?;
    if atom.status != 200 {
        return Err(format!("github returned {}", status_text(atom.status)));
    }
    let tags = uc::atom_tags(&String::from_utf8_lossy(&atom.body));
    let floor = gryt_core::update_feed::version_to_beat(current, beta, false);
    // Leaving beta only takes the newest stable, as the app does, rather than walking back to an old one.
    let tries = if floor == "0.0.0" { 1 } else { usize::MAX };
    let name = cli_manifest();
    let mut newest = None;
    for (tag, version) in gryt_core::update_feed::newer_release_tags(&tags, &floor, beta).into_iter().take(tries) {
        newest.get_or_insert_with(|| tag.clone());
        let base = uc::download_base(feed, &tag);
        let yml = get(&format!("{base}{name}"), 64 << 10, limit)?;
        if yml.status != 200 {
            continue;
        }
        let sig = get(&format!("{base}{}", gryt_core::update_sign::sig_name(&name)), 64 << 10, limit)?;
        if sig.status != 200 || !gryt_core::update_sign::verify(&yml.body, &sig.body) {
            return Err(format!("the CLI manifest for {tag} isn't signed by Gryt"));
        }
        let manifest = uc::parse_manifest(&String::from_utf8_lossy(&yml.body), ARCHIVE)
            .filter(|m| m.version == version && !m.url.contains(['/', '\\']))
            .ok_or_else(|| format!("the CLI manifest for {tag} doesn't check out"))?;
        return Ok(Lookup::Found(Release { tag, base, manifest }));
    }
    Ok(newest.map_or(Lookup::UpToDate, Lookup::NoBuild))
}

// scripts/bundle-cli.sh publishes this beside each release's app builds.
fn cli_manifest() -> String {
    format!("latest-cli-{}-rs.yml", platform_name())
}

fn no_build(tag: &str) -> String {
    format!("{tag} has no gryt CLI build for {}, so this binary stays as it is", platform_name())
}

pub fn check_channel(current: &str, beta: bool, limit: Duration) -> Result<Option<String>, String> {
    Ok(match latest(uc::FEED, current, beta, limit)? {
        Lookup::Found(r) => Some(r.tag),
        _ => None,
    })
}

pub fn apply_newest(current: &str, beta: bool) -> Result<String, String> {
    match latest(uc::FEED, current, beta, LIMIT)? {
        Lookup::Found(r) => apply(&r, &self_path()?).map(|()| r.tag),
        Lookup::NoBuild(tag) => Err(no_build(&tag)),
        Lookup::UpToDate => Err(format!("gryt {current} is the newest release")),
    }
}

pub fn run_cli(version: &str, beta: bool, args: &[String]) -> i32 {
    let check_only = args.first().is_some_and(|a| a == "--check" || a == "check");
    let release = match latest(uc::FEED, version, beta, LIMIT) {
        Ok(Lookup::Found(r)) => r,
        Ok(Lookup::UpToDate) => {
            println!("gryt {version} is the newest release.");
            return 0;
        }
        Ok(Lookup::NoBuild(tag)) => {
            eprintln!("gryt: {}", no_build(&tag));
            return 1;
        }
        Err(e) => {
            eprintln!("gryt: could not check for a newer release: {e}");
            return 1;
        }
    };
    let tag = &release.tag;
    if check_only {
        println!("{tag} is available. You have {version}. Run: gryt update");
        return 0;
    }
    let path = self_path().unwrap_or_else(|e| crate::fatal(e));
    println!("Updating {version} to {tag}");
    if let Err(e) = apply(&release, &path) {
        eprintln!("gryt: {e}");
        return 1;
    }
    println!("Updated to {tag}");
    0
}

fn self_path() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(std::fs::canonicalize(&me).unwrap_or(me))
}

fn platform_name() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}-{arch}")
}

fn apply(release: &Release, path: &Path) -> Result<(), String> {
    let url = format!("{}{}", release.base, release.manifest.url);
    let res = get(&url, BINARY_CAP, LIMIT)?;
    if res.status != 200 {
        return Err(format!("downloading {url}: {}", status_text(res.status)));
    }
    if !uc::matches(&release.manifest, &res.body) {
        return Err(format!("the download for {} didn't match its signed manifest", release.tag));
    }
    let binary = if ARCHIVE == ".zip" { extract_zip(&res.body)? } else { extract(&res.body)? };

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

    fn serve(routes: Vec<(String, Vec<u8>)>) -> String {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let feed = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or_default();
                let (status, body) = routes.iter().find(|(p, _)| p == path).map_or((404, Vec::new()), |(_, b)| (200, b.clone()));
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(&body);
            }
        });
        feed
    }

    fn atom(tags: &[&str]) -> (String, Vec<u8>) {
        let links: String = tags.iter().map(|t| format!("<link href=\"https://github.com/Gryt-chat/grytrs/releases/tag/{t}\"/>")).collect();
        ("/releases.atom".into(), links.into_bytes())
    }

    const QUICK: Duration = Duration::from_secs(5);

    #[test]
    fn a_release_without_a_cli_build_is_refused() {
        let feed = serve(vec![atom(&["v9.0.0", "v8.0.0"])]);
        assert!(matches!(latest(&feed, "1.0.0", false, QUICK), Ok(Lookup::NoBuild(t)) if t == "v9.0.0"));
    }

    #[test]
    fn nothing_newer_is_up_to_date() {
        let feed = serve(vec![atom(&["v1.0.0", "v1.1.0-beta.1"])]);
        assert!(matches!(latest(&feed, "1.0.0", false, QUICK), Ok(Lookup::UpToDate)));
        assert!(matches!(latest(&feed, "dev", false, QUICK), Ok(Lookup::UpToDate)));
    }

    #[test]
    fn an_unsigned_manifest_is_refused() {
        let name = format!("/releases/download/v9.0.0/{}", cli_manifest());
        let yml = uc::write_manifest("9.0.0", &[(&format!("gryt-cli-9.0.0{ARCHIVE}"), b"x")], "2026-12-21T00:00:00.000Z");
        let feed = serve(vec![atom(&["v9.0.0"]), (name.clone(), yml.into_bytes()), (format!("{name}.sig"), b"AAAA".to_vec())]);
        assert!(matches!(latest(&feed, "1.0.0", false, QUICK), Err(e) if e.contains("isn't signed")));
    }

    #[test]
    fn a_download_that_doesnt_match_its_manifest_is_not_installed() {
        let archive = format!("gryt{ARCHIVE}");
        let feed = serve(vec![(format!("/releases/download/v9.0.0/{archive}"), b"tampered".to_vec())]);
        let manifest = uc::parse_manifest(&uc::write_manifest("9.0.0", &[(&archive, b"original")], "2026-12-21T00:00:00.000Z"), ARCHIVE).unwrap();
        let release = Release { tag: "v9.0.0".into(), base: format!("{feed}/releases/download/v9.0.0/"), manifest };
        let dir = std::env::temp_dir().join(format!("gryt-mismatch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(BINARY);
        std::fs::write(&path, b"old").unwrap();
        assert!(matches!(apply(&release, &path), Err(e) if e.contains("didn't match")));
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        std::fs::remove_dir_all(dir).unwrap();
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
