//! Uploads on disk: `storage/index.ts` and `storage/filesystem.ts`. A file lives at
//! `DATA_DIR/<folder>/<key>`.

use std::path::PathBuf;

/// `uploadsFolder`: `S3_BUCKET` still names it on a server that came over from S3.
pub(crate) fn folder() -> String {
    std::env::var("S3_BUCKET").ok().map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).unwrap_or("gryt".into())
}

/// `uploadsDisabled`: `DISABLE_S3` is the old name.
pub(crate) fn disabled() -> bool {
    ["DISABLE_UPLOADS", "DISABLE_S3"].iter().any(|k| std::env::var(k).is_ok_and(|v| v.trim().eq_ignore_ascii_case("true")))
}

pub(crate) fn path(data_dir: &std::path::Path, key: &str) -> PathBuf {
    data_dir.join(folder()).join(key)
}

/// `deleteObject`: a file already gone is fine, and its `.meta` may never have existed.
pub(crate) fn remove(data_dir: &std::path::Path, key: &str) -> std::io::Result<()> {
    let p = path(data_dir, key);
    if let Err(e) = std::fs::remove_file(&p)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(e);
    }
    let mut meta = p.into_os_string();
    meta.push(".meta");
    let _ = std::fs::remove_file(meta);
    Ok(())
}

/// `resolveByteRange`: one well-formed range or the whole file. A last byte past the end is
/// clamped, a first byte at or past it is unsatisfiable, and `-N` is the final N bytes.
pub(crate) enum Range {
    Full,
    Part(u64, u64),
    Unsatisfiable,
}

pub(crate) fn range(header: Option<&str>, size: u64) -> Range {
    let Some(h) = header else { return Range::Full };
    let Some(spec) = h.get(..6).filter(|p| p.eq_ignore_ascii_case("bytes=")).map(|_| h[6..].trim_matches([' ', '\t'])) else { return Range::Full };
    let Some((first, last)) = spec.split_once('-') else { return Range::Full };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !digits(first) || !digits(last) || (first.is_empty() && last.is_empty()) {
        return Range::Full;
    }
    let (f, l) = (first.parse::<u64>().ok(), last.parse::<u64>().ok());
    if let (Some(f), Some(l)) = (f, l)
        && f > l
    {
        return Range::Full;
    }
    match (f, l) {
        (None, Some(suffix)) if suffix == 0 || size == 0 => Range::Unsatisfiable,
        (None, Some(suffix)) => Range::Part(size.saturating_sub(suffix), size - 1),
        (Some(f), _) if f >= size => Range::Unsatisfiable,
        (Some(f), l) => Range::Part(f, l.map_or(size - 1, |l| l.min(size - 1))),
        (None, None) => Range::Full,
    }
}

#[cfg(test)]
mod tests {
    use super::{Range, range};

    #[test]
    fn ranges_read_as_rfc_9110_says() {
        let r = |h: &str, n| match range(Some(h), n) {
            Range::Full => "full".to_string(),
            Range::Part(a, b) => format!("{a}-{b}"),
            Range::Unsatisfiable => "416".into(),
        };
        assert_eq!(r("bytes=0-9", 100), "0-9");
        assert_eq!(r("bytes=90-200", 100), "90-99");
        assert_eq!(r("bytes=-10", 100), "90-99");
        assert_eq!(r("bytes=100-", 100), "416");
        assert_eq!(r("bytes=-0", 100), "416");
        assert_eq!(r("bytes=5-2", 100), "full");
        assert_eq!(r("bytes=0-1,4-5", 100), "full");
        assert_eq!(r("BYTES= 3-", 100), "3-99");
        assert_eq!(r("items=0-1", 100), "full");
    }
}
