//! What `electron/main.ts` asks GitHub when it looks for a release: the tags in `releases.atom`,
//! each release's manifest, and the download checked against it. The HTTP is the caller's.

use sha2::{Digest, Sha512};

/// Gryt Chat's own releases. GrytRS reads the same feed, since it's meant to take over from it.
pub const FEED: &str = "https://github.com/Gryt-chat/gryt";
/// GrytRS's manifest beside Gryt Chat's `latest-mac.yml`, so neither reads the other's.
pub const MANIFEST: &str = "latest-mac-rs.yml";
/// `UPDATE_CHECK_INTERVAL_MS` and `LAUNCH_UPDATE_CHECK_DELAY_MS`.
pub const INTERVAL_SECS: u64 = 10 * 60;
pub const LAUNCH_DELAY_SECS: u64 = 10;

pub fn atom_url(feed: &str) -> String {
    format!("{}/releases.atom", feed.trim_end_matches('/'))
}

/// `releaseDownloadBase`: where a tag's files are.
pub fn download_base(feed: &str, tag: &str) -> String {
    format!("{}/releases/download/{tag}/", feed.trim_end_matches('/'))
}

/// The tags `releases.atom` links, in order. The entry title is free text; the link is the tag.
pub fn atom_tags(atom: &str) -> Vec<String> {
    atom.split("/releases/tag/")
        .skip(1)
        .filter_map(|rest| {
            let end = rest.find(|c: char| matches!(c, '"' | '\'' | '<' | '>') || c.is_whitespace()).unwrap_or(rest.len());
            (end > 0).then(|| rest[..end].to_string())
        })
        .collect()
}

/// The parts of an electron-builder manifest the updater uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    /// Base64, as electron-builder writes it.
    pub sha512: String,
    pub size: Option<u64>,
}

/// `latest-mac.yml`'s shape: `version`, then the first `files` entry ending in `.zip`.
pub fn parse_manifest(yml: &str) -> Option<Manifest> {
    let value = |line: &str, key: &str| {
        line.trim_start_matches(['-', ' ']).strip_prefix(key).and_then(|r| r.strip_prefix(':')).map(|v| v.trim().trim_matches(['\'', '"']).to_string())
    };
    let version = yml.lines().find_map(|l| (!l.starts_with(' ')).then(|| value(l, "version")).flatten())?;
    let (mut url, mut sha512, mut size) = (None::<String>, None::<String>, None);
    for line in yml.lines().skip_while(|l| !l.starts_with("files:")).skip(1) {
        if !line.starts_with(' ') {
            break;
        }
        if line.trim_start().starts_with('-') && url.as_ref().is_some_and(|u| u.ends_with(".zip")) && sha512.is_some() {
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
    let url = url.filter(|u| u.ends_with(".zip"))?;
    Some(Manifest { version, url, sha512: sha512?, size })
}

/// Whether `bytes` are the file the manifest names.
pub fn matches(manifest: &Manifest, bytes: &[u8]) -> bool {
    use base64::Engine as _;
    let ours = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(bytes));
    manifest.size.is_none_or(|n| n == bytes.len() as u64) && ours == manifest.sha512
}

/// The manifest GrytRS publishes for its zip, in electron-builder's shape.
pub fn write_manifest(version: &str, zip_name: &str, bytes: &[u8], release_date: &str) -> String {
    use base64::Engine as _;
    let sha = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(bytes));
    format!("version: {version}\nfiles:\n  - url: {zip_name}\n    sha512: {sha}\n    size: {}\npath: {zip_name}\nsha512: {sha}\nreleaseDate: '{release_date}'\n", bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_come_from_the_links_not_the_titles() {
        let atom = r#"<entry><title>Big release!</title><link href="https://github.com/Gryt-chat/gryt/releases/tag/v1.13.0"/></entry>
<entry><link href='https://github.com/Gryt-chat/gryt/releases/tag/v1.13.1-beta.2'/></entry>"#;
        assert_eq!(atom_tags(atom), vec!["v1.13.0", "v1.13.1-beta.2"]);
        assert_eq!(download_base(FEED, "v1.13.0"), "https://github.com/Gryt-chat/gryt/releases/download/v1.13.0/");
    }

    #[test]
    fn a_written_manifest_reads_back_and_checks_the_bytes() {
        let bytes = b"zip bytes";
        let yml = write_manifest("1.13.0", "GrytRS-1.13.0-mac-arm64.zip", bytes, "2026-11-24T20:00:00.000Z");
        let m = parse_manifest(&yml).unwrap();
        assert_eq!((m.version.as_str(), m.url.as_str(), m.size), ("1.13.0", "GrytRS-1.13.0-mac-arm64.zip", Some(9)));
        assert!(matches(&m, bytes));
        assert!(!matches(&m, b"zip bytez"));
    }

    #[test]
    fn electron_builders_own_manifest_parses() {
        let yml = "version: 1.12.3\nfiles:\n  - url: Gryt-Chat-1.12.3-arm64-mac.dmg\n    sha512: AAA=\n    size: 10\n  - url: Gryt-Chat-1.12.3-arm64-mac.zip\n    sha512: BBB=\n    size: 20\npath: Gryt-Chat-1.12.3-arm64-mac.zip\nsha512: BBB=\nreleaseDate: '2026-11-01T00:00:00.000Z'\n";
        let m = parse_manifest(yml).unwrap();
        assert_eq!((m.url.as_str(), m.sha512.as_str(), m.size), ("Gryt-Chat-1.12.3-arm64-mac.zip", "BBB=", Some(20)));
        assert!(parse_manifest("version: 1\nfiles:\n  - url: a.dmg\n    sha512: x\n").is_none());
    }
}
