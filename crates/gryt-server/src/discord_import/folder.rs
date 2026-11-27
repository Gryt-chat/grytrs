//! `import/discord/exportFolder.ts`: the folder under `DATA_DIR/imports` an export sits in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

/// Past this a folder is not an export, and walking it would hold the job for no reason.
const MAX_FILES: usize = 1_000_000;

/// Every regular file under the root, by path relative to it. Symlinks are never followed.
pub(crate) struct ExportFolder {
    pub(crate) root: PathBuf,
    pub(crate) files: HashMap<String, PathBuf>,
    by_name: HashMap<String, Vec<PathBuf>>,
}

pub(crate) fn imports_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("imports")
}

/// A folder name under `DATA_DIR/imports`, never a path: no slashes and no `..`.
pub(crate) fn resolve(data_dir: &Path, name: &str) -> Option<PathBuf> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-Za-z0-9][A-Za-z0-9._ -]{0,127}$").expect("a fixed pattern"));
    if !NAME.is_match(name) || name.contains("..") {
        return None;
    }
    let base = std::fs::canonicalize(imports_dir(data_dir)).ok()?;
    let full = std::fs::canonicalize(base.join(name)).ok()?;
    let inside = full.to_string_lossy().starts_with(&format!("{}/", base.to_string_lossy()));
    (inside && full.is_dir()).then_some(full)
}

/// `indexExportFolder`. Each folder is read in libuv's order, sorted by name.
pub(crate) fn index(root: &Path) -> Result<ExportFolder, String> {
    let mut folder = ExportFolder { root: root.to_path_buf(), files: HashMap::new(), by_name: HashMap::new() };
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.filter_map(Result::ok).collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let Ok(kind) = entry.file_type() else { continue };
            let full = entry.path();
            if kind.is_dir() {
                pending.push(full);
            } else if kind.is_file() {
                let rel = full.strip_prefix(root).map_err(|e| e.to_string())?.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                folder.files.insert(rel, full.clone());
                folder.by_name.entry(entry.file_name().to_string_lossy().into_owned()).or_default().push(full);
                if folder.files.len() > MAX_FILES {
                    return Err(format!("The export has over {MAX_FILES} files."));
                }
            }
        }
    }
    Ok(folder)
}

/// `path.posix.normalize`.
fn normalize(p: &str) -> String {
    let (absolute, trailing) = (p.starts_with('/'), p.ends_with('/'));
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." if out.last().is_some_and(|l| *l != "..") => drop(out.pop()),
            ".." if absolute => {}
            s => out.push(s),
        }
    }
    let s = out.join("/");
    match (s.is_empty(), absolute, trailing) {
        (true, true, _) => "/".into(),
        (true, false, t) => if t { "./" } else { "." }.into(),
        (false, a, t) => format!("{}{s}{}", if a { "/" } else { "" }, if t { "/" } else { "" }),
    }
}

/// `path.posix.basename`.
fn basename(p: &str) -> &str {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// The local file a DCE path points at. Paths come from the JSON and are untrusted, so only
/// files found by the walk come back.
pub(crate) fn asset(folder: &ExportFolder, json_dir: &str, reference: Option<&Value>) -> Option<PathBuf> {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)^[a-z][a-z0-9+.-]*://").expect("a fixed pattern"));
    let r = reference?.as_str().filter(|r| !r.is_empty() && crate::js::len(r) <= 4096)?;
    if SCHEME.is_match(r) {
        return None;
    }
    let clean = r.replace('\\', "/");
    let b = clean.as_bytes();
    let absolute = clean.starts_with('/') || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/');
    if !absolute && let Some(hit) = folder.files.get(&normalize(&format!("{json_dir}/{clean}"))) {
        return Some(hit.clone());
    }
    // DCE writes an absolute path when --media-dir is outside the output folder, and its file
    // names carry a hash of the URL, so the name alone finds it.
    folder.by_name.get(basename(&clean)).and_then(|f| f.first()).cloned()
}

/// `readExportHead`: DCE writes `guild` and `channel` before `messages`, so the first megabyte
/// is enough to plan with.
pub(crate) fn head(path: &Path) -> std::io::Result<Option<Value>> {
    use std::io::Read;
    static MESSAGES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\n\s*"messages"\s*:\s*\["#).expect("a fixed pattern"));
    let mut buf = Vec::new();
    std::fs::File::open(path)?.take(1024 * 1024).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let head = match MESSAGES.find(text) {
        Some(m) => {
            let before = &text[..m.start()];
            let trimmed = before.trim_end_matches(crate::js::is_space);
            format!("{}}}", trimmed.strip_suffix(',').unwrap_or(before))
        }
        None => text.to_string(),
    };
    Ok(serde_json::from_str(&head).ok())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    #[test]
    fn normalize_and_basename_match_posix() {
        for (p, want) in [("./a/b.png", "a/b.png"), ("a/../../x", "../x"), ("a/./b/", "a/b/"), ("..", ".."), ("a/..", "."), ("/../a", "/a")] {
            assert_eq!(super::normalize(p), want, "{p}");
        }
        assert_eq!((super::basename("a/b.png/"), super::basename("/")), ("b.png", ""));
    }

    #[test]
    fn assets_are_found_by_path_then_name() {
        let dir = std::env::temp_dir().join(format!("gryt-dce-{}", crate::db::members::random_uuid()));
        std::fs::create_dir_all(dir.join("ch/media")).unwrap();
        std::fs::write(dir.join("ch/media/a-1F2E.png"), b"x").unwrap();
        std::fs::write(dir.join("ch/x.json"), "{\n  \"guild\": {\"id\": \"1\"},\n  \"channel\": {\"id\": \"2\"},\n  \"messages\": [\n").unwrap();
        let f = super::index(&dir).unwrap();
        let found = |dir: &str, r: &str| super::asset(&f, dir, Some(&json!(r))).map(|p| p.strip_prefix(&f.root).unwrap().to_path_buf());
        assert_eq!(found("ch", "media/a-1F2E.png"), Some(PathBuf::from("ch/media/a-1F2E.png")));
        assert_eq!(found(".", "C:\\exports\\media\\a-1F2E.png"), Some(PathBuf::from("ch/media/a-1F2E.png")));
        assert_eq!(found("ch", "https://cdn.discordapp.com/a-1F2E.png"), None);
        assert_eq!(super::head(&dir.join("ch/x.json")).unwrap(), Some(json!({ "guild": { "id": "1" }, "channel": { "id": "2" } })));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
