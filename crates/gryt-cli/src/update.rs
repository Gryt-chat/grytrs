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

fn latest_stable() -> Result<Release, String> {
    let body = github_json("https://api.github.com/repos/Gryt-chat/cli/releases/latest", LIMIT)?;
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

/// updater.CheckChannel's tag: beta reads the newest release that isn't a draft.
pub fn check_channel(beta: bool, limit: Duration) -> Result<String, String> {
    if !beta {
        let body = github_json("https://api.github.com/repos/Gryt-chat/cli/releases/latest", limit)?;
        return serde_json::from_slice::<Release>(&body).map(|r| r.tag_name).map_err(|e| e.to_string());
    }
    let body = github_json("https://api.github.com/repos/Gryt-chat/cli/releases?per_page=10", limit)?;
    let list: Vec<Release> = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    list.into_iter().find(|r| !r.draft).map(|r| r.tag_name).ok_or_else(|| "no installable release found".into())
}

/// The manager's u key: the stable release again, whatever the channel offered (GRYT-2406).
pub fn apply_newest() -> Result<String, String> {
    let release = latest_stable()?;
    apply(&release, &self_path()?)?;
    Ok(release.tag_name)
}

pub fn run_cli(version: &str, args: &[String]) -> i32 {
    let check_only = args.first().is_some_and(|a| a == "--check" || a == "check");
    // Go's runUpdate asks for the stable release even on the beta channel; copied (GRYT-2406).
    let release = match latest_stable() {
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

/// os.Executable with symlinks resolved, so the real file is replaced rather than the link.
fn self_path() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(std::fs::canonicalize(&me).unwrap_or(me))
}

/// Go's GOOS/GOARCH names, which is what the release archives are named by.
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
        lower.ends_with(".tar.gz") && lower.contains(os) && lower.contains(arch)
    }) else {
        return Err(format!("{} has no {os}/{arch} build", release.tag_name));
    };
    let archive = download(url)?;
    if let Some(sums) = assets.get("checksums.txt") {
        verify(&download(sums)?, name, &archive)?;
    }
    let binary = extract(&archive)?;

    let dir = path.parent().unwrap_or(Path::new("."));
    let temp = dir.join(format!(".gryt-update-{}", std::process::id()));
    let written = std::fs::write(&temp, &binary).map_err(|e| format!("cannot write to {}: {e}", dir.display()));
    let result = written.and_then(|()| {
        #[cfg(unix)]
        std::fs::set_permissions(&temp, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
        std::fs::rename(&temp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
    });
    let _ = std::fs::remove_file(&temp);
    result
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

/// The gryt binary out of a .tar.gz, in memory. Plain ustar is all goreleaser writes.
// shortcut: no PAX or GNU long-name headers and no header checksum check; add them if a release ever needs them.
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
        if regular && Path::new(&name).file_name().is_some_and(|f| f == "gryt") {
            return Ok(tar[body..end.min(body + BINARY_CAP)].to_vec());
        }
        at = body + size.div_ceil(512) * 512;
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
    fn extracts_the_binary_from_a_tar_gz() {
        let mut tar = [entry("LICENSE", b'0', b"agpl"), entry("bin/gryt", b'5', b""), entry("bin/gryt", b'0', b"\x7fELF")].concat();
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
}
