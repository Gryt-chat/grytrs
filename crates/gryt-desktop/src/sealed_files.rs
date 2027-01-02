use gryt_core::trf;
use gryt_core::lang::tr;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::sealed_attachment::{self, SealedAttachmentKey};

use gpui::Context;
use gryt_core::protocol::Attachment;

use crate::toasts::{self, Tone};
use crate::{Client, Shared};

pub const PREFIX: &str = "sealed:";
const CAP: usize = 100 * 1024 * 1024;
const SAVE_CAP: usize = 4 * 1024 * 1024 * 1024 - 1;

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

// The original bytes, where the person picks. The address is signed when the bytes are fetched, as the dialog can sit open past its life.
pub fn save_as(c: &Client, file_id: &str, name: &str, cx: &mut Context<Client>) {
    let (shared, id) = (c.shared.clone(), file_id.to_string());
    let picked = cx.prompt_for_new_path(&crate::owl_designer::dirs_download(), Some(name));
    cx.spawn(async move |_, _| {
        let path = match picked.await {
            Ok(Ok(Some(path))) => path,
            Ok(Ok(None)) | Err(_) => return,
            Ok(Err(e)) => {
                eprintln!("save     no dialog: {e}");
                return say(&shared, tr("Couldn\u{2019}t open the save dialog."), Tone::Bad);
            }
        };
        std::thread::spawn(move || match save_to(&shared, &id, &path) {
            Ok(()) => say(&shared, tr("Saved"), Tone::Good),
            Err(e) => {
                eprintln!("save     {e}");
                say(&shared, tr("Couldn\u{2019}t save the file."), Tone::Bad);
            }
        });
    })
    .detach();
}

fn say(shared: &Mutex<Shared>, text: &str, tone: Tone) {
    toasts::push(&mut shared.lock().expect("ui state"), toasts::line("save-file", text, tone, crate::now_ms()));
    crate::wake();
}

fn save_to(shared: &Mutex<Shared>, file_id: &str, path: &Path) -> Result<(), String> {
    let bytes = if crate::images::local_allowed(file_id) {
        std::fs::read(file_id).map_err(|e| e.to_string())?
    } else {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let r = if url(file_id).is_some() {
            rt.block_on(fetch(file_id))
        } else {
            let url = shared.lock().expect("ui state").server_file_url(file_id, false).ok_or("no file address yet")?;
            // Watched, so a big file has no overall time limit, only a quiet one.
            rt.block_on(gryt_core::http::get_downloading(&url, SAVE_CAP, None, &|_, _| {}))
        }
        .map_err(|e| e.0)?;
        if r.status != 200 {
            return Err(trf!("the server answered {status}", status = r.status));
        }
        r.body
    };
    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    mark_downloaded(path);
    Ok(())
}

pub fn name_of(view: &Shared, file_id: &str) -> String {
    view.attachment(file_id).map(save_name).unwrap_or_else(|| temp_name(Some(file_id)))
}

// The server can turn a picture into another format and keep its name, so the ending follows what the file is now.
pub fn save_name(f: &Attachment) -> String {
    let name = temp_name(f.original_name.as_deref());
    let ext = match f.mime.as_deref().unwrap_or("") {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/gif" => "gif",
        _ => return name,
    };
    let had = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if had == ext || (ext == "jpg" && had == "jpeg") { name } else { Path::new(&name).with_extension(ext).to_string_lossy().into_owned() }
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
    std::fs::write(stream, tr("[ZoneTransfer]\r\nZoneId=3\r\n")).is_ok()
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
    fn saving_writes_the_servers_bytes_and_a_refusal_writes_nothing() {
        let base = crate::images::tests::serve(|path| if path.contains("/save-f1?") { (200, b"the original".to_vec()) } else { (401, b"no".to_vec()) });
        let mut shared = Shared::default();
        shared.host = base.trim_start_matches("http://").into();
        shared.file_access = gryt_core::files::Access::Token("t0".into());
        let shared = Mutex::new(shared);
        let dir = std::env::temp_dir().join(format!("gryt-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        save_to(&shared, "save-f1", &dir.join("a.jpg")).unwrap();
        assert_eq!(std::fs::read(dir.join("a.jpg")).unwrap(), b"the original");
        assert!(save_to(&shared, "save-f2", &dir.join("b.jpg")).is_err());
        assert!(!dir.join("b.jpg").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_saved_file_keeps_its_name_with_the_ending_it_has_now() {
        let name = |name: Option<&str>, mime: &str| save_name(&Attachment { original_name: name.map(Into::into), mime: Some(mime.into()), ..Default::default() });
        assert_eq!(name(Some("IMG_1.JPG"), "image/jpeg"), "IMG_1.JPG");
        assert_eq!(name(Some("IMG_1.jpeg"), "image/jpeg"), "IMG_1.jpeg");
        assert_eq!(name(Some("IMG_1.jpg"), "image/avif"), "IMG_1.avif");
        assert_eq!(name(None, "image/png"), "file.png");
        assert_eq!(name(Some("../notes.pdf"), "application/pdf"), "notes.pdf");
    }
}
