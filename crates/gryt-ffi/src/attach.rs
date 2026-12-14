use gryt_core::http::{boundary, multipart, send, Body};
use gryt_core::session::Command;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::picture::Upload;
use crate::{push, Events};

struct Staged {
    path: String,
    name: String,
    mime: String,
    size: Option<(u64, u64)>,
}

fn staged(files: &[Value]) -> Option<Vec<Staged>> {
    files
        .iter()
        .map(|f| {
            let size = f["width"].as_u64().zip(f["height"].as_u64()).filter(|(w, h)| *w > 0 && *h > 0);
            Some(Staged { path: f["path"].as_str()?.into(), name: f["name"].as_str()?.into(), mime: f["mime"].as_str()?.into(), size })
        })
        .collect()
}

fn upload(rt: &tokio::runtime::Runtime, base: &str, token: &str, f: &Staged) -> Result<String, String> {
    let bytes = std::fs::read(&f.path).map_err(|_| format!("{} couldn't be read.", f.name))?;
    let size = f.size.map(|(w, h)| (w.to_string(), h.to_string()));
    let fields: Vec<(&str, &str)> = size.as_ref().map(|(w, h)| vec![("width", w.as_str()), ("height", h.as_str())]).unwrap_or_default();
    let edge = boundary();
    let form = multipart(&fields, "file", &f.name, &f.mime, &bytes, &edge);
    let body = Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form };
    let r = rt.block_on(send("POST", &format!("{base}/api/uploads"), 64 * 1024, Some(token), Some(&body))).map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        return Err(gryt_core::attach_files::upload_refused(&r.body, r.status));
    }
    let answer: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    answer["fileId"].as_str().map(str::to_string).ok_or_else(|| "The server accepted the file without giving it an id.".into())
}

// One file a request, as the route takes them; a refusal stops the rest and keeps the copies for another try.
pub fn send_with(upload_to: &Upload, commands: &UnboundedSender<Command>, events: &Events, conversation_id: String, thread_id: Option<String>, request_id: Option<String>, text: String, reply_to: Option<String>, files: &[Value]) -> Option<Value> {
    let mut event = json!({ "type": "files_sent", "conversation_id": conversation_id });
    if let Some(id) = &thread_id {
        event["thread_id"] = json!(id);
    }
    if let Some(id) = request_id {
        event["request_id"] = json!(id);
    }
    let failed = |message: &str| {
        let mut reply = event.clone();
        reply["error"] = json!(message);
        Some(reply)
    };
    let Some(files) = staged(files) else { return failed("send needs each file's path, name and mime") };
    let Some((base, token)) = upload_to.lock().expect("upload").clone() else { return failed("Wait until you're connected to send files.") };
    let (commands, events) = (commands.clone(), events.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let ids: Result<Vec<String>, String> = files.iter().map(|f| upload(&rt, &base, &token, f)).collect();
        let result = ids.and_then(|attachments| {
            let command = Command::Send { thread_id, conversation_id: conversation_id.clone(), text, reply_to, attachments };
            enqueue(&commands, command, &files)
        });
        if let Err(message) = result {
            event["error"] = message.into();
        }
        push(&events, event);
    });
    None
}

fn enqueue(commands: &UnboundedSender<Command>, command: Command, files: &[Staged]) -> Result<(), String> {
    commands.send(command).map_err(|_| "Disconnected before the message could be queued. Try again.".to_string())?;
    for file in files {
        let _ = std::fs::remove_file(&file.path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_queue_keeps_the_staged_file_for_retry() {
        let path = std::env::temp_dir().join(format!("gryt-staged-{}", std::process::id()));
        std::fs::write(&path, b"staged").unwrap();
        let files = staged(&[json!({"path":path, "name":"a.png", "mime":"image/png"})]).unwrap();
        let command = || Command::Send {
            thread_id: None, conversation_id: "c".into(), text: "hi".into(), reply_to: None, attachments: vec!["a".into()],
        };
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        drop(rx);
        assert!(enqueue(&tx, command(), &files).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"staged");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        enqueue(&tx, command(), &files).unwrap();
        assert!(!path.exists());
        assert!(matches!(rx.try_recv(), Ok(Command::Send { .. })));
    }

    #[test]
    fn a_file_without_a_path_is_refused_before_anything_uploads() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let up = Upload::default();
        let got = send_with(&up, &tx, &Events::default(), "c".into(), Some("thread".into()), Some("attempt".into()), "".into(), None, &[json!({ "name": "a.png", "mime": "image/png" })]).unwrap();
        assert_eq!(got["request_id"], "attempt");
        assert_eq!(got["thread_id"], "thread");
        assert!(got["error"].as_str().unwrap().contains("path"));
        let got = send_with(&up, &tx, &Events::default(), "c".into(), None, None, "".into(), None, &[json!({ "path": "/x", "name": "a.png", "mime": "image/png" })]).unwrap();
        assert!(got.get("request_id").is_none() && got.get("thread_id").is_none());
        assert!(got["error"].as_str().unwrap().contains("connected"));
    }
}
