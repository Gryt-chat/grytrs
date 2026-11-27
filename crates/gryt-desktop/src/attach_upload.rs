//! `uploadChatFile` for each staged file, then the message with their ids. Off the UI thread,
//! like the avatar upload, and the first refusal stops the send with the server's reason.

use std::sync::{Arc, Mutex};

use gryt_core::session::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::composer::Staged;
use crate::{toasts, Shared};

pub fn send(shared: &Arc<Mutex<Shared>>, commands: UnboundedSender<Command>, files: Vec<Staged>, mut command: Command) {
    let (base, token) = {
        let st = shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut ids = Vec::with_capacity(files.len());
        for f in &files {
            match rt.block_on(upload_file(&base, &token, f)) {
                Ok(id) => ids.push(id),
                Err(why) => {
                    eprintln!("attach   {} refused: {why}", f.name);
                    let mut st = shared.lock().expect("ui state");
                    toasts::push(&mut st, toasts::line("attach", why, toasts::Tone::Bad, crate::now_ms()));
                    crate::wake();
                    return;
                }
            }
        }
        if let Command::Send { attachments, .. } = &mut command {
            *attachments = ids;
        }
        let _ = commands.send(command);
        crate::wake();
    });
}

/// `uploadChatFile` with a seal: the file is encrypted here and goes up as `sealed.bin`, so
/// its name, type and size in pixels only travel inside the message.
/// Called with the state already locked, so the server's address and token come in.
pub fn send_sealed(shared: &Arc<Mutex<Shared>>, (base, token): (String, String), mls: UnboundedSender<crate::mls_desktop::Job>, conversation_id: String, files: Vec<Staged>, text: String, reply_to: Option<String>) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut keys = serde_json::Map::new();
        let mut ids = Vec::with_capacity(files.len());
        for f in &files {
            let sealed = std::fs::read(&f.path).map_err(|_| format!("{} couldn't be read.", f.name)).and_then(|bytes| {
                let (ciphertext, key) = gryt_core::sealed_attachment::seal(&bytes, &conversation_id, Some(&f.name), Some(f.mime), dimensions(f));
                let id = rt.block_on(upload(&base, &token, "sealed.bin", "application/octet-stream", &ciphertext, &[("sealed", "1")]))?;
                Ok((id, key))
            });
            match sealed {
                Ok((id, key)) => {
                    keys.insert(id.clone(), serde_json::to_value(key).expect("a key serializes"));
                    ids.push(id);
                }
                Err(why) => {
                    eprintln!("attach   {} refused: {why}", f.name);
                    let mut st = shared.lock().expect("ui state");
                    toasts::push(&mut st, toasts::line("attach", why, toasts::Tone::Bad, crate::now_ms()));
                    crate::wake();
                    return;
                }
            }
        }
        let mut content = crate::mls_desktop::message(text, reply_to);
        if let gryt_core::dm_archive::Content::Message { attachments, .. } = &mut content {
            *attachments = Some(keys);
        }
        let _ = mls.send(crate::mls_desktop::Job::Send { conversation_id, content, attachment_ids: ids });
    });
}

fn dimensions(f: &Staged) -> Option<(u32, u32)> {
    f.mime.starts_with("image/").then(|| image::image_dimensions(&f.path).ok()).flatten()
}

async fn upload_file(base: &str, token: &str, f: &Staged) -> Result<String, String> {
    let bytes = std::fs::read(&f.path).map_err(|_| format!("{} couldn't be read.", f.name))?;
    let size = dimensions(f).map(|(w, h)| (w.to_string(), h.to_string()));
    let fields: Vec<(&str, &str)> = size.as_ref().map(|(w, h)| vec![("width", w.as_str()), ("height", h.as_str())]).unwrap_or_default();
    upload(base, token, &f.name, f.mime, &bytes, &fields).await
}

async fn upload(base: &str, token: &str, name: &str, mime: &str, bytes: &[u8], fields: &[(&str, &str)]) -> Result<String, String> {
    let boundary = gryt_core::http::boundary();
    let form = gryt_core::http::multipart(fields, "file", name, mime, bytes, &boundary);
    let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
    let r = gryt_core::http::send("POST", &format!("{base}/api/uploads"), 64 * 1024, (!token.is_empty()).then_some(token), Some(&body))
        .await
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        if let Some(full) = gryt_core::storage::full(&r.body) {
            crate::storage_full::record(base, full);
        }
        return Err(gryt_core::attach_files::upload_refused(&r.body, r.status));
    }
    let answer: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
    answer.get("fileId").and_then(serde_json::Value::as_str).map(str::to_string).ok_or_else(|| format!("Upload failed ({})", r.status))
}
