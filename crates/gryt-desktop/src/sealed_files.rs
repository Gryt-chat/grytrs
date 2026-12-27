use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::sealed_attachment::{self, SealedAttachmentKey};

use crate::Shared;

pub const PREFIX: &str = "sealed:";
const CAP: usize = 100 * 1024 * 1024;

// Any message can name any file id, so every key offered is kept and the one that authenticates wins.
struct File {
    keys: Vec<(String, SealedAttachmentKey)>,
    shared: Arc<Mutex<Shared>>,
}

static FILES: LazyLock<Mutex<HashMap<String, File>>> = LazyLock::new(Default::default);

pub fn valid_id(file_id: &str) -> bool {
    !file_id.is_empty() && file_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn register(file_id: &str, conversation_id: &str, key: SealedAttachmentKey, shared: Arc<Mutex<Shared>>) {
    if !valid_id(file_id) {
        return;
    }
    let mut files = FILES.lock().expect("sealed files");
    let file = files.entry(file_id.into()).or_insert_with(|| File { keys: Vec::new(), shared });
    let offered = (conversation_id.to_string(), key);
    if !file.keys.contains(&offered) {
        file.keys.push(offered);
    }
}

pub fn key(file_id: &str, conversation_id: &str) -> Option<SealedAttachmentKey> {
    let files = FILES.lock().expect("sealed files");
    files.get(file_id)?.keys.iter().find(|(c, _)| c == conversation_id).map(|(_, k)| k.clone())
}

pub fn ids() -> Vec<String> {
    FILES.lock().expect("sealed files").keys().cloned().collect()
}

pub fn url(file_id: &str) -> Option<String> {
    FILES.lock().expect("sealed files").contains_key(file_id).then(|| format!("{PREFIX}{file_id}"))
}

pub async fn fetch(file_id: &str) -> Result<gryt_core::http::Response, gryt_core::http::Error> {
    opened(file_id).await.map(|(r, _)| r)
}

async fn opened(file_id: &str) -> Result<(gryt_core::http::Response, Option<SealedAttachmentKey>), gryt_core::http::Error> {
    let fail = |e: &str| gryt_core::http::Error(e.to_string());
    let (keys, shared) = {
        let files = FILES.lock().expect("sealed files");
        let f = files.get(file_id).ok_or_else(|| fail("not a sealed file"))?;
        (f.keys.clone(), f.shared.clone())
    };
    let url = shared.lock().expect("ui state").server_file_url(file_id, false).ok_or_else(|| fail("no file address yet"))?;
    let mut r = gryt_core::http::get(&url, CAP).await?;
    if r.status != 200 {
        return Ok((r, None));
    }
    let mut last = String::from("no key");
    for (conversation_id, key) in keys {
        match sealed_attachment::open(&r.body, &conversation_id, &key) {
            Ok(body) => {
                r.body = body;
                r.content_type = key.mime.clone().unwrap_or_else(|| "application/octet-stream".into());
                return Ok((r, Some(key)));
            }
            Err(e) => last = e,
        }
    }
    Err(fail(&last))
}

pub fn clear_temp() {
    let _ = std::fs::remove_dir_all(crate::local_store::private_temp().join("gryt-dm-files"));
}

pub fn open_url(cx: &mut gpui::App, url: &str) {
    let Some(file_id) = url.strip_prefix(PREFIX).map(String::from) else {
        cx.open_url(url);
        return;
    };
    std::thread::spawn(move || {
        if let Some((path, marked)) = save(&file_id) {
            let _ = system_open(&path, !marked || !opens_directly(&path)).spawn();
        }
    });
}

const OPENS_DIRECTLY: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "heic", "mp3", "m4a", "aac", "wav", "ogg", "opus", "flac", "mp4", "m4v", "mov", "webm", "mkv", "pdf", "txt",
];

fn opens_directly(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| OPENS_DIRECTLY.contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(target_os = "macos")]
pub(crate) fn system_open(path: &Path, reveal: bool) -> Command {
    let mut c = Command::new("open");
    if reveal {
        c.arg("-R");
    }
    c.arg(path);
    c
}

#[cfg(windows)]
pub(crate) fn system_open(path: &Path, reveal: bool) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("explorer");
    if reveal {
        c.raw_arg(format!("/select,\"{}\"", path.display()));
    } else {
        c.raw_arg(format!("\"{}\"", path.display()));
    }
    c
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn system_open(path: &Path, reveal: bool) -> Command {
    let mut c = Command::new("xdg-open");
    c.arg(if reveal { path.parent().unwrap_or(path) } else { path });
    c
}

#[cfg(target_os = "macos")]
fn mark_downloaded(path: &Path) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", &format!("0081;{now:x};Gryt;")]).arg(path).status().is_ok_and(|s| s.success())
}

#[cfg(windows)]
fn mark_downloaded(path: &Path) -> bool {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn mark_downloaded(_: &Path) -> bool {
    true
}

const MAX_NAME: usize = 200;

fn temp_name(name: Option<&str>) -> String {
    let hidden = |c: &char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain = |c: char| if c.is_control() || "<>:\"/\\|?*,".contains(c) { '_' } else { c };
    let name: String = name.and_then(|n| Path::new(n).file_name()).map(|n| n.to_string_lossy().chars().filter(|c| !hidden(c)).map(plain).collect()).unwrap_or_default();
    let name = match name.trim_end_matches(['.', ' ']) {
        "" => "file".to_string(),
        name => name.to_string(),
    };
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).map(|n| n.chars().collect::<Vec<_>>());
    let numbered = port.is_some_and(|n| matches!(n[..], ['1'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}']));
    let name = if numbered || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) { format!("_{name}") } else { name };
    if name.len() <= MAX_NAME {
        return name;
    }
    let ext = Path::new(&name).extension().and_then(|e| e.to_str()).filter(|e| e.len() < 20).map(|e| format!(".{e}")).unwrap_or_default();
    let mut cut = MAX_NAME - ext.len();
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{ext}", &name[..cut])
}

pub fn to_temp(file_id: &str) -> Option<PathBuf> {
    save(file_id).map(|(path, _)| path)
}

fn save(file_id: &str) -> Option<(PathBuf, bool)> {
    if !valid_id(file_id) {
        return None;
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let (opened, key) = match rt.block_on(opened(file_id)) {
        Ok((r, key)) if r.status == 200 => (r.body, key),
        Ok((r, _)) => {
            eprintln!("sealed   {} for {file_id}", r.status);
            return None;
        }
        Err(e) => {
            eprintln!("sealed   {e} for {file_id}");
            return None;
        }
    };
    let name = key.and_then(|k| k.name);
    let dir = crate::local_store::private_temp().join("gryt-dm-files").join(file_id);
    let path = dir.join(temp_name(name.as_deref()));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, opened)).ok()?;
    let marked = mark_downloaded(&path);
    Some((path, marked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_ids_name_a_temp_folder() {
        assert!(valid_id("0b8f3c2e-5d1a-4c7e-9f00-1a2b3c4d5e6f"));
        for bad in ["", "..", "../x", "a/b", "a\\b", "C:x", "a b", "\u{e9}"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_senders_file_name_stays_one_plain_file() {
        assert_eq!(temp_name(Some("photo.png")), "photo.png");
        assert_eq!(temp_name(Some("../../x.sh")), "x.sh");
        assert_eq!(temp_name(Some("..")), "file");
        assert_eq!(temp_name(None), "file");
        assert_eq!(temp_name(Some("a.pdf:b.exe")), "a.pdf_b.exe");
        assert_eq!(temp_name(Some("run.exe. . ")), "run.exe");
        assert_eq!(temp_name(Some("photo\u{202e}gnp.exe")), "photognp.exe");
        assert_eq!(temp_name(Some("a\u{200f}b\u{2066}c\u{2069}.txt")), "abc.txt");
        assert_eq!(temp_name(Some("a,b.pdf")), "a_b.pdf");
        for reserved in ["CON", "con.txt", "Nul .pdf", "COM1.log", "lpt9", "com\u{b9}.txt", "LPT\u{b3}"] {
            assert_eq!(temp_name(Some(reserved)), format!("_{reserved}"));
        }
        assert_eq!(temp_name(Some("COM0.txt")), "COM0.txt");
        assert_eq!(temp_name(Some("CONSOLE.txt")), "CONSOLE.txt");
        let long = temp_name(Some(&format!("{}.pdf", "\u{e9}".repeat(150))));
        assert!(long.len() <= MAX_NAME && long.ends_with(".pdf"), "{long}");
    }

    #[test]
    fn only_media_and_documents_open_directly() {
        assert!(opens_directly(Path::new("a/clip.MP4")));
        assert!(opens_directly(Path::new("a/notes.pdf")));
        for other in ["a/x.exe", "a/x.app", "a/x.command", "a/x.sh", "a/x.html", "a/x.svg", "a/x.lnk", "a/x", "a/x.pdf.exe"] {
            assert!(!opens_directly(Path::new(other)), "{other}");
        }
    }
}
