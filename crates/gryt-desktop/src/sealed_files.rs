use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::sealed_attachment::{self, SealedAttachmentKey};

use crate::Shared;

pub const PREFIX: &str = "sealed:";
const CAP: usize = 100 * 1024 * 1024;

struct File {
    conversation_id: String,
    key: SealedAttachmentKey,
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
    FILES.lock().expect("sealed files").insert(file_id.into(), File { conversation_id: conversation_id.into(), key, shared });
}

pub fn ids() -> Vec<String> {
    FILES.lock().expect("sealed files").keys().cloned().collect()
}

pub fn url(file_id: &str) -> Option<String> {
    FILES.lock().expect("sealed files").contains_key(file_id).then(|| format!("{PREFIX}{file_id}"))
}

pub async fn fetch(file_id: &str) -> Result<gryt_core::http::Response, gryt_core::http::Error> {
    let fail = |e: &str| gryt_core::http::Error(e.to_string());
    let (conversation_id, key, shared) = {
        let files = FILES.lock().expect("sealed files");
        let f = files.get(file_id).ok_or_else(|| fail("not a sealed file"))?;
        (f.conversation_id.clone(), f.key.clone(), f.shared.clone())
    };
    let url = shared.lock().expect("ui state").server_file_url(file_id, false).ok_or_else(|| fail("no file address yet"))?;
    let mut r = gryt_core::http::get(&url, CAP).await?;
    if r.status == 200 {
        r.body = sealed_attachment::open(&r.body, &conversation_id, &key).map_err(|e| fail(&e))?;
        r.content_type = key.mime.unwrap_or_else(|| "application/octet-stream".into());
    }
    Ok(r)
}

pub fn waiting_for_address(file_id: &str) -> bool {
    let shared = FILES.lock().expect("sealed files").get(file_id).map(|f| f.shared.clone());
    shared.is_some_and(|s| s.lock().expect("ui state").server_file_url(file_id, false).is_none())
}

pub fn clear_temp() {
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("gryt-dm-files"));
}

pub fn open_url(cx: &mut gpui::App, url: &str) {
    let Some(file_id) = url.strip_prefix(PREFIX).map(String::from) else {
        cx.open_url(url);
        return;
    };
    std::thread::spawn(move || {
        if let Some(path) = to_temp(&file_id) {
            let _ = system_open(&path, !opens_directly(&path)).spawn();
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
fn system_open(path: &Path, reveal: bool) -> Command {
    let mut c = Command::new("open");
    if reveal {
        c.arg("-R");
    }
    c.arg(path);
    c
}

#[cfg(windows)]
fn system_open(path: &Path, reveal: bool) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("explorer");
    if reveal {
        c.raw_arg(format!("/select,\"{}\"", path.display()));
    } else {
        c.arg(path);
    }
    c
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system_open(path: &Path, reveal: bool) -> Command {
    let mut c = Command::new("xdg-open");
    c.arg(if reveal { path.parent().unwrap_or(path) } else { path });
    c
}

#[cfg(target_os = "macos")]
fn mark_downloaded(path: &Path) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", &format!("0081;{now:x};Gryt;")]).arg(path).status();
}

#[cfg(windows)]
fn mark_downloaded(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(not(any(target_os = "macos", windows)))]
fn mark_downloaded(_: &Path) {}

fn temp_name(name: Option<&str>) -> String {
    let name = name.and_then(|n| Path::new(n).file_name()).map(|n| n.to_string_lossy().replace(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c), "_")).unwrap_or_default();
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() { "file".into() } else { name.into() }
}

pub fn to_temp(file_id: &str) -> Option<PathBuf> {
    if !valid_id(file_id) {
        return None;
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let opened = match rt.block_on(fetch(file_id)) {
        Ok(r) if r.status == 200 => r.body,
        Ok(r) => {
            eprintln!("sealed   {} for {file_id}", r.status);
            return None;
        }
        Err(e) => {
            eprintln!("sealed   {e} for {file_id}");
            return None;
        }
    };
    let name = FILES.lock().expect("sealed files").get(file_id).and_then(|f| f.key.name.clone());
    let dir = std::env::temp_dir().join("gryt-dm-files").join(file_id);
    let path = dir.join(temp_name(name.as_deref()));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, opened)).ok()?;
    mark_downloaded(&path);
    Some(path)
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
