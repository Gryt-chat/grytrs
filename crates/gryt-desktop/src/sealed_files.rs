//! Files in MLS DMs: the server holds ciphertext, and the key came inside the message.
//! A file shows under a `sealed:` address that the image loader and `open` know how to read.

use std::collections::HashMap;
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

pub fn register(file_id: &str, conversation_id: &str, key: SealedAttachmentKey, shared: Arc<Mutex<Shared>>) {
    FILES.lock().expect("sealed files").insert(file_id.into(), File { conversation_id: conversation_id.into(), key, shared });
}

/// Every file with a key here, for the debug socket.
pub fn ids() -> Vec<String> {
    FILES.lock().expect("sealed files").keys().cloned().collect()
}

/// The address a sealed file shows under, if it's one.
pub fn url(file_id: &str) -> Option<String> {
    FILES.lock().expect("sealed files").contains_key(file_id).then(|| format!("{PREFIX}{file_id}"))
}

/// Downloads and opens one, as an http answer with the sender's type, for the image loader.
pub async fn fetch(file_id: &str) -> Result<gryt_core::http::Response, gryt_core::http::Error> {
    let fail = |e: &str| gryt_core::http::Error(e.to_string());
    let (conversation_id, key, shared) = {
        let files = FILES.lock().expect("sealed files");
        let f = files.get(file_id).ok_or_else(|| fail("not a sealed file"))?;
        (f.conversation_id.clone(), f.key.clone(), f.shared.clone())
    };
    // Asked for now, so the address carries a token that's current.
    let url = shared.lock().expect("ui state").server_file_url(file_id, false).ok_or_else(|| fail("no file address yet"))?;
    let mut r = gryt_core::http::get(&url, CAP).await?;
    if r.status == 200 {
        r.body = sealed_attachment::open(&r.body, &conversation_id, &key).map_err(|e| fail(&e))?;
        r.content_type = key.mime.unwrap_or_else(|| "application/octet-stream".into());
    }
    Ok(r)
}

/// Decrypted copies opened on an earlier run, gone before this one shows anything.
pub fn clear_temp() {
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("gryt-dm-files"));
}

/// `cx.open_url`, except a sealed file is opened into a temporary copy and handed to the system.
pub fn open_url(cx: &mut gpui::App, url: &str) {
    let Some(file_id) = url.strip_prefix(PREFIX).map(String::from) else {
        cx.open_url(url);
        return;
    };
    std::thread::spawn(move || {
        if let Some(path) = to_temp(&file_id) {
            let _ = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(&path).spawn();
        }
    });
}

/// Downloads and opens one into the temporary folder, blocking. Cleared on quit and start.
pub fn to_temp(file_id: &str) -> Option<std::path::PathBuf> {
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
    let name = FILES.lock().expect("sealed files").get(file_id).and_then(|f| f.key.name.clone()).unwrap_or_else(|| "file".into());
    // The sender's name, kept to its last part so it can't point outside the folder.
    let name = std::path::Path::new(&name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let dir = std::env::temp_dir().join("gryt-dm-files").join(file_id);
    let path = dir.join(name);
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, opened)).ok().map(|_| path)
}
