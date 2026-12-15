use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use gryt_core::session::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::composer::Staged;
use crate::{toasts, Shared};

#[derive(Clone)]
pub struct Draft {
    pub dm: bool,
    pub conversation_id: String,
    pub thread_id: Option<String>,
    pub text: String,
    pub files: Vec<Staged>,
    pub reply_to: Option<String>,
}

pub fn restore(shared: &Arc<Mutex<Shared>>, draft: Draft, why: String) {
    let mut st = shared.lock().expect("ui state");
    st.returned_uploads.push(draft);
    toasts::push(&mut st, toasts::line("attach", why, toasts::Tone::Bad, crate::now_ms()));
    crate::wake();
}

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
                    eprintln!("attach   a file was refused: {why}");
                    if let Command::Send { conversation_id, thread_id, text, reply_to, .. } = command {
                        restore(&shared, Draft { dm: false, conversation_id, thread_id, text, reply_to, files }, why);
                    }
                    return;
                }
            }
        }
        if let Command::Send { attachments, .. } = &mut command {
            *attachments = ids;
        }
        crate::send_with_files(&shared, &commands, command, files);
        crate::wake();
    });
}

pub fn send_sealed(shared: &Arc<Mutex<Shared>>, (base, token): (String, String), mls: UnboundedSender<crate::mls_desktop::Job>, conversation_id: String, files: Vec<Staged>, text: String, reply_to: Option<String>) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let (ids, keys) = match upload_sealed(&base, &token, &conversation_id, &files) {
            Ok(up) => up,
            Err(why) => {
                restore(&shared, Draft { dm: true, conversation_id, thread_id: None, text, reply_to, files }, why);
                return;
            }
        };
        let mut content = crate::mls_desktop::message(text.clone(), reply_to.clone());
        if let gryt_core::dm_archive::Content::Message { attachments, .. } = &mut content {
            // keys is sorted by upload id; readers show files in map order, so follow ids.
            *attachments = Some(ids.iter().filter_map(|id| Some((id.clone(), keys.get(id)?.clone()))).collect());
        }
        if mls.send(crate::mls_desktop::Job::Send { conversation_id: conversation_id.clone(), content, attachment_ids: ids }).is_err() {
            restore(&shared, Draft { dm: true, conversation_id, thread_id: None, text, reply_to, files }, "Disconnected before sending files.".into());
        }
    });
}

pub fn upload_sealed(base: &str, token: &str, conversation_id: &str, files: &[Staged]) -> Result<(Vec<String>, BTreeMap<String, serde_json::Value>), String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let mut keys = BTreeMap::new();
    let mut ids = Vec::with_capacity(files.len());
    for f in files {
        let (id, key) = std::fs::read(&f.path).map_err(|_| format!("{} couldn't be read.", f.name)).and_then(|bytes| {
            let (ciphertext, key) = gryt_core::sealed_attachment::seal(&bytes, conversation_id, Some(&f.name), Some(f.mime), dimensions(f));
            let id = rt.block_on(upload(base, token, "sealed.bin", "application/octet-stream", &ciphertext, &[("sealed", "1")]))?;
            Ok((id, key))
        }).inspect_err(|why| eprintln!("attach   a sealed file was refused: {why}"))?;
        keys.insert(id.clone(), serde_json::to_value(key).expect("a key serializes"));
        ids.push(id);
    }
    Ok((ids, keys))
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
