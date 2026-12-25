use std::path::PathBuf;

pub(crate) fn folder() -> String {
    std::env::var("S3_BUCKET").ok().map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).unwrap_or("gryt".into())
}

pub(crate) fn disabled() -> bool {
    ["DISABLE_UPLOADS", "DISABLE_S3"].iter().any(|k| std::env::var(k).is_ok_and(|v| v.trim().eq_ignore_ascii_case("true")))
}

// Keys can come from stored settings; one that would leave the bucket gets a name nothing ever writes.
pub(crate) fn path(data_dir: &std::path::Path, key: &str) -> PathBuf {
    let plain = !key.is_empty() && !key.contains(['\\', '\0']) && std::path::Path::new(key).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    data_dir.join(folder()).join(if plain { key } else { ".refused-key" })
}

pub(crate) fn content_type(path: &std::path::Path) -> Option<String> {
    let mut meta = path.as_os_str().to_owned();
    meta.push(".meta");
    let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(meta).ok()?).ok()?;
    meta["contentType"].as_str().map(String::from)
}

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
    #[test]
    fn a_key_never_leaves_the_bucket() {
        let dir = std::path::Path::new("data");
        let bucket = dir.join(super::folder());
        assert_eq!(super::path(dir, "server-icons/h/a.avif"), bucket.join("server-icons/h/a.avif"));
        for bad in ["../gryt.db", "a/../../b", "/srv/other.png", "", "a\\..\\..\\b", "./a"] {
            assert_eq!(super::path(dir, bad), bucket.join(".refused-key"), "{bad}");
        }
    }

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
