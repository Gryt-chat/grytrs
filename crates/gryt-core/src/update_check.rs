use sha2::{Digest, Sha512};

pub const FEED: &str = "https://github.com/Gryt-chat/grytrs";
pub const MAC_MANIFEST: &str = "latest-mac-rs.yml";
pub const WIN_MANIFEST: &str = "latest-win-rs.yml";
pub const LINUX_MANIFEST: &str = "latest-linux-rs.yml";
pub const MANIFEST: &str = if cfg!(windows) { WIN_MANIFEST } else if cfg!(target_os = "linux") { LINUX_MANIFEST } else { MAC_MANIFEST };
// The first one a manifest has is used. Apps up to 1.1 only look for a .zip.
pub const PACKAGES: &[&str] = if cfg!(target_os = "linux") { &[".AppImage"] } else { &[".tar.xz", ".zip"] };
pub const INTERVAL_SECS: u64 = 10 * 60;
pub const LAUNCH_DELAY_SECS: u64 = 10;

pub fn atom_url(feed: &str) -> String {
    format!("{}/releases.atom", feed.trim_end_matches('/'))
}

pub fn download_base(feed: &str, tag: &str) -> String {
    format!("{}/releases/download/{tag}/", feed.trim_end_matches('/'))
}

pub fn atom_tags(atom: &str) -> Vec<String> {
    atom.split("/releases/tag/")
        .skip(1)
        .filter_map(|rest| {
            let end = rest.find(|c: char| matches!(c, '"' | '\'' | '<' | '>') || c.is_whitespace()).unwrap_or(rest.len());
            (end > 0).then(|| rest[..end].to_string())
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha512: String,
    pub size: Option<u64>,
}

pub fn parse_manifest(yml: &str, package: &str) -> Option<Manifest> {
    let value = |line: &str, key: &str| {
        line.trim_start_matches(['-', ' ']).strip_prefix(key).and_then(|r| r.strip_prefix(':')).map(|v| v.trim().trim_matches(['\'', '"']).to_string())
    };
    let version = yml.lines().find_map(|l| (!l.starts_with(' ')).then(|| value(l, "version")).flatten())?;
    let (mut url, mut sha512, mut size) = (None::<String>, None::<String>, None);
    for line in yml.lines().skip_while(|l| !l.starts_with("files:")).skip(1) {
        if !line.starts_with(' ') {
            break;
        }
        if line.trim_start().starts_with('-') && url.as_ref().is_some_and(|u| u.ends_with(package)) && sha512.is_some() {
            break;
        }
        if let Some(u) = value(line, "url") {
            (url, sha512, size) = (Some(u), None, None);
        } else if let Some(h) = value(line, "sha512") {
            sha512 = Some(h);
        } else if let Some(n) = value(line, "size") {
            size = n.parse().ok();
        }
    }
    let url = url.filter(|u| u.ends_with(package))?;
    Some(Manifest { version, url, sha512: sha512?, size })
}

pub fn matches(manifest: &Manifest, bytes: &[u8]) -> bool {
    use base64::Engine as _;
    let ours = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(bytes));
    manifest.size.is_none_or(|n| n == bytes.len() as u64) && ours == manifest.sha512
}

// A redirect's own small body counts for nothing; only a body the manifest's size, or a large one, is the download.
pub fn download_percent(got: u64, total: u64, expected: Option<u64>) -> Option<u32> {
    if total == 0 || expected.map_or(total < 64 * 1024, |n| n != total) {
        return None;
    }
    Some((got.min(total) * 100 / total) as u32)
}

// The zip goes first: it's the one `path` names.
pub fn write_manifest(version: &str, files: &[(&str, &[u8])], release_date: &str) -> String {
    use base64::Engine as _;
    let sha = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(Sha512::digest(bytes));
    let listed: String = files.iter().map(|(name, bytes)| format!("  - url: {name}\n    sha512: {}\n    size: {}\n", sha(bytes), bytes.len())).collect();
    let (name, bytes) = files[0];
    format!("version: {version}\nfiles:\n{listed}path: {name}\nsha512: {}\nreleaseDate: '{release_date}'\n", sha(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_download_percent_skips_redirects_and_rounds_down() {
        assert_eq!(download_percent(0, 0, None), None);
        assert_eq!(download_percent(20, 200, Some(9_000_000)), None, "a redirect");
        assert_eq!(download_percent(20, 200, None), None, "a small body with no size to match");
        assert_eq!(download_percent(3_779_999, 9_000_000, Some(9_000_000)), Some(41));
        assert_eq!(download_percent(3_780_000, 9_000_000, Some(9_000_000)), Some(42));
        assert_eq!(download_percent(9_000_000, 9_000_000, None), Some(100));
        assert_eq!(download_percent(9_500_000, 9_000_000, Some(9_000_000)), Some(100));
    }

    #[test]
    fn tags_come_from_the_links_not_the_titles() {
        let atom = r#"<entry><title>Big release!</title><link href="https://github.com/Gryt-chat/gryt/releases/tag/v1.13.0"/></entry>
<entry><link href='https://github.com/Gryt-chat/gryt/releases/tag/v1.13.1-beta.2'/></entry>"#;
        assert_eq!(atom_tags(atom), vec!["v1.13.0", "v1.13.1-beta.2"]);
        assert_eq!(download_base(FEED, "v1.13.0"), "https://github.com/Gryt-chat/grytrs/releases/download/v1.13.0/");
    }

    #[test]
    fn a_written_manifest_reads_back_and_checks_the_bytes() {
        let bytes = b"zip bytes";
        let yml = write_manifest("1.13.0", &[("GrytRS-1.13.0-mac-arm64.zip", bytes)], "2026-11-24T20:00:00.000Z");
        let m = parse_manifest(&yml, ".zip").unwrap();
        assert_eq!((m.version.as_str(), m.url.as_str(), m.size), ("1.13.0", "GrytRS-1.13.0-mac-arm64.zip", Some(9)));
        assert!(matches(&m, bytes));
        assert!(!matches(&m, b"zip bytez"));
    }

    #[test]
    fn an_old_app_takes_the_zip_and_a_new_one_the_smaller_file() {
        let yml = write_manifest("1.3.0", &[("GrytRS-1.3.0-mac-arm64.zip", b"zip"), ("GrytRS-1.3.0-mac-arm64.tar.xz", b"xz bytes")], "2026-12-28T12:00:00.000Z");
        let (zip, xz) = (parse_manifest(&yml, ".zip").unwrap(), parse_manifest(&yml, ".tar.xz").unwrap());
        assert_eq!((zip.url.as_str(), xz.url.as_str()), ("GrytRS-1.3.0-mac-arm64.zip", "GrytRS-1.3.0-mac-arm64.tar.xz"));
        assert!(matches(&zip, b"zip") && matches(&xz, b"xz bytes") && !matches(&zip, b"xz bytes"));
        let old = write_manifest("1.1.6", &[("GrytRS-1.1.6-mac-arm64.zip", b"zip")], "2026-12-28T12:00:00.000Z");
        assert!(parse_manifest(&old, ".tar.xz").is_none());
    }

    #[test]
    fn electron_builders_own_manifest_parses() {
        let yml = "version: 1.12.3\nfiles:\n  - url: Gryt-Chat-1.12.3-arm64-mac.dmg\n    sha512: AAA=\n    size: 10\n  - url: Gryt-Chat-1.12.3-arm64-mac.zip\n    sha512: BBB=\n    size: 20\npath: Gryt-Chat-1.12.3-arm64-mac.zip\nsha512: BBB=\nreleaseDate: '2026-11-01T00:00:00.000Z'\n";
        let m = parse_manifest(yml, ".zip").unwrap();
        assert_eq!((m.url.as_str(), m.sha512.as_str(), m.size), ("Gryt-Chat-1.12.3-arm64-mac.zip", "BBB=", Some(20)));
        assert!(parse_manifest("version: 1\nfiles:\n  - url: a.dmg\n    sha512: x\n", ".zip").is_none());
    }

    #[test]
    fn the_linux_manifest_names_an_appimage() {
        let bytes = b"appimage bytes";
        let yml = write_manifest("1.13.0", &[("GrytRS-1.13.0-linux-x86_64.AppImage", bytes)], "2026-11-24T20:00:00.000Z");
        let m = parse_manifest(&yml, ".AppImage").unwrap();
        assert_eq!(m.url, "GrytRS-1.13.0-linux-x86_64.AppImage");
        assert!(matches(&m, bytes));
        assert!(parse_manifest(&yml, ".zip").is_none());
    }
}
