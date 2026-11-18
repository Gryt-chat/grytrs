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
            match rt.block_on(upload(&base, &token, f)) {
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

async fn upload(base: &str, token: &str, f: &Staged) -> Result<String, String> {
    let bytes = std::fs::read(&f.path).map_err(|_| format!("{} couldn't be read.", f.name))?;
    let size = f.mime.starts_with("image/").then(|| image::image_dimensions(&f.path).ok()).flatten().map(|(w, h)| (w.to_string(), h.to_string()));
    let fields: Vec<(&str, &str)> = size.as_ref().map(|(w, h)| vec![("width", w.as_str()), ("height", h.as_str())]).unwrap_or_default();
    let boundary = gryt_core::http::boundary();
    let form = gryt_core::http::multipart(&fields, "file", &f.name, f.mime, &bytes, &boundary);
    let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
    let r = gryt_core::http::send("POST", &format!("{base}/api/uploads"), 64 * 1024, (!token.is_empty()).then_some(token), Some(&body))
        .await
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        return Err(gryt_core::attach_files::upload_refused(&r.body, r.status));
    }
    let answer: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
    answer.get("fileId").and_then(serde_json::Value::as_str).map(str::to_string).ok_or_else(|| format!("Upload failed ({})", r.status))
}
