use gryt_core::trf;
use gryt_core::lang::tr;
use gryt_core::http::{boundary, multipart, send, Body};
use gryt_core::refile::{Later, Uploads};
use gryt_core::session::Command;
use gryt_core::voice_note::VoiceNote;
use gryt_session::mls_dm::{GroupFiles, Input};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::picture::Upload;
use crate::{push, Events};

struct Staged {
    path: String,
    name: String,
    mime: String,
    size: Option<(u64, u64)>,
    palette: Option<String>,
    voice: Option<VoiceNote>,
}

fn staged(files: &[Value]) -> Option<Vec<Staged>> {
    files
        .iter()
        .map(|f| {
            let levels = |v: &Value| v.as_array().map(|l| l.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
            let voice = levels(&f["levels"]).zip(f["seconds"].as_f64()).map(|(levels, seconds)| VoiceNote::new(seconds, &levels));
            let size = f["width"].as_u64().zip(f["height"].as_u64()).filter(|(w, h)| *w > 0 && *h > 0);
            let colour = |c: &Value| c.as_str().and_then(gryt_core::links::parse_hex).map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
            let palette = f["colours"].as_array().zip(size).filter(|(c, _)| c.len() == 6).map(|(c, (w, h))| gryt_core::palette_mesh::palette(w as u32, h as u32, c.iter().map(colour)));
            Some(Staged { path: f["path"].as_str()?.into(), name: f["name"].as_str()?.into(), mime: f["mime"].as_str()?.into(), size, palette, voice })
        })
        .collect()
}

fn read(f: &Staged) -> Result<Vec<u8>, String> {
    std::fs::read(&f.path).map_err(|_| trf!("{file} couldn't be read.", file = f.name))
}

fn upload(rt: &tokio::runtime::Runtime, base: &str, token: &str, f: &Staged) -> Result<String, String> {
    let size = f.size.map(|(w, h)| (w.to_string(), h.to_string()));
    let mut fields: Vec<(&str, &str)> = size.as_ref().map(|(w, h)| vec![("width", w.as_str()), ("height", h.as_str())]).unwrap_or_default();
    fields.extend(f.palette.as_deref().map(|p| ("palette", p)));
    post(rt, base, token, (&f.name, &f.mime), &read(f)?, &fields)
}

fn post(rt: &tokio::runtime::Runtime, base: &str, token: &str, file: (&str, &str), bytes: &[u8], fields: &[(&str, &str)]) -> Result<String, String> {
    rt.block_on(posted(base, token, file, bytes, fields))
}

async fn posted(base: &str, token: &str, (name, mime): (&str, &str), bytes: &[u8], fields: &[(&str, &str)]) -> Result<String, String> {
    let edge = boundary();
    let form = multipart(fields, "file", name, mime, bytes, &edge);
    let body = Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form };
    let r = send("POST", &format!("{base}/api/uploads"), 64 * 1024, Some(token), Some(&body)).await.map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        return Err(gryt_core::attach_files::upload_refused(&r.body, r.status));
    }
    let answer: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    answer["fileId"].as_str().map(str::to_string).ok_or_else(|| "The server accepted the file without giving it an id.".into())
}

// Each file is sealed before it leaves the phone; the server gets neither its name nor its type.
fn upload_sealed(rt: &tokio::runtime::Runtime, base: &str, token: &str, conversation_id: &str, f: &Staged) -> Result<(String, Value), String> {
    let size = f.size.filter(|_| f.mime.starts_with("image/")).and_then(|(w, h)| Some((w.try_into().ok()?, h.try_into().ok()?)));
    let (ciphertext, mut key) = gryt_core::sealed_attachment::seal(&read(f)?, conversation_id, Some(&f.name), Some(&f.mime), size);
    key.voice = f.voice.clone();
    let id = post(rt, base, token, ("sealed.bin", "application/octet-stream"), &ciphertext, &[("sealed", "1")])?;
    Ok((id, serde_json::to_value(key).expect("a key serializes")))
}

pub struct Refiler {
    pub files: crate::sealed::Files,
    pub upload: Upload,
}

impl Uploads for Refiler {
    fn gone<'a>(&'a self, id: &'a str) -> Later<'a, bool> {
        let url = crate::sealed::link(&self.files, id, false);
        Box::pin(async move { if let Some(url) = url { gryt_core::refile::gone_at(&url).await } else { false } })
    }

    fn upload(&self, sealed: Vec<u8>) -> Later<'_, Result<String, String>> {
        let to = self.upload.lock().expect("upload").clone();
        Box::pin(async move {
            let (base, token) = to.ok_or_else(|| tr("Wait until you're connected to send files.").to_string())?;
            posted(&base, &token, ("sealed.bin", "application/octet-stream"), &sealed, &[("sealed", "1")]).await
        })
    }
}

// Refused files answer files_sent with an error and a sent message answers dm_sent; the app deletes its copies then.
pub fn dm_send(upload_to: &Upload, inputs: &UnboundedSender<Input>, events: &Events, command: &Value) -> Option<Value> {
    let failed = |message: &str| Some(json!({ "type": "files_sent", "conversation_id": command["conversation_id"], "error": message }));
    let (Some(conversation_id), Some(files)) = (command["conversation_id"].as_str().map(str::to_string), command["files"].as_array().and_then(|f| staged(f))) else {
        return failed("dm_send needs a conversation_id and each file's path, name and mime");
    };
    let Some((base, token)) = upload_to.lock().expect("upload").clone() else { return failed(tr("Wait until you're connected to send files.")) };
    let (inputs, events, id, text, reply_to) = (inputs.clone(), events.clone(), command["id"].clone(), command["text"].as_str().unwrap_or_default().to_string(), command["reply_to"].clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let sealed: Result<Vec<(String, Value)>, String> = files.iter().map(|f| upload_sealed(&rt, &base, &token, &conversation_id, f)).collect();
        let refused = match sealed {
            Ok(sealed) => {
                let local: serde_json::Map<String, Value> = sealed.iter().zip(&files).map(|((id, _), f)| (id.clone(), json!(f.path))).collect();
                let attachments: serde_json::Map<String, Value> = sealed.into_iter().collect();
                let content = json!({ "type": "message", "id": id, "text": text, "replyTo": reply_to, "attachments": attachments });
                crate::dm::send(&inputs, &json!({ "conversation_id": conversation_id, "content": content, "local": local }))
            }
            Err(message) => Some(json!({ "type": "files_sent", "conversation_id": conversation_id, "error": message })),
        };
        if let Some(event) = refused {
            push(&events, event);
        }
    });
    None
}

// As dm_send, but the group's keys decide first whether the files are sealed.
pub fn group_send(upload_to: &Upload, inputs: &UnboundedSender<Input>, events: &Events, command: &Value) -> Option<Value> {
    let failed = |message: &str| Some(json!({ "type": "files_sent", "conversation_id": command["conversation_id"], "error": message }));
    let text = |key: &str| command[key].as_str().map(str::to_string);
    let (Some(conversation_id), Some(id), Some(files)) = (text("conversation_id"), text("id"), command["files"].as_array().and_then(|f| staged(f))) else {
        return failed("group_send needs a conversation_id, an id and each file's path, name and mime");
    };
    let Some((base, token)) = upload_to.lock().expect("upload").clone() else { return failed(tr("Wait until you're connected to send files.")) };
    let (inputs, events, body, reply_to, plaintext_ok) = (inputs.clone(), events.clone(), text("text").unwrap_or_default(), text("reply_to"), command["plaintext_ok"] == true);
    std::thread::spawn(move || {
        let (sealed, answer) = std::sync::mpsc::channel();
        let _ = inputs.send(Input::GroupGate { conversation_id: conversation_id.clone(), id: id.clone(), plaintext_ok, sealed });
        let Ok(sealed) = answer.recv() else { return };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let uploaded: Result<GroupFiles, String> = if sealed {
            files.iter().map(|f| upload_sealed(&rt, &base, &token, &conversation_id, f)).collect::<Result<_, _>>().map(GroupFiles::Sealed)
        } else {
            files.iter().map(|f| upload(&rt, &base, &token, f)).collect::<Result<_, _>>().map(GroupFiles::Plain)
        };
        match uploaded {
            Ok(files) => drop(inputs.send(Input::GroupSend { conversation_id, id, text: body, reply_to, plaintext_ok, files: Some(files) })),
            Err(message) => push(&events, json!({ "type": "files_sent", "conversation_id": conversation_id, "error": message })),
        }
    });
    None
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
    let Some((base, token)) = upload_to.lock().expect("upload").clone() else { return failed(tr("Wait until you're connected to send files.")) };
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

pub fn one(base: &str, token: &str, file: &Value) -> Result<String, String> {
    let file = staged(std::slice::from_ref(file)).and_then(|mut f| f.pop()).ok_or(tr("That file couldn't be read."))?;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let id = upload(&rt, base, token, &file);
    let _ = std::fs::remove_file(&file.path);
    id
}

// Both halves of a theme, by the ids the server gave them.
pub fn pictures(base: &str, token: &str, paths: [&str; 2]) -> Result<[String; 2], String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let send = |path: &str, name: &str| upload(&rt, base, token, &Staged { path: path.into(), name: name.into(), mime: "image/jpeg".into(), palette: None, size: None, voice: None });
    Ok([send(paths[0], "theme-light.jpg")?, send(paths[1], "theme-dark.jpg")?])
}

fn enqueue(commands: &UnboundedSender<Command>, command: Command, files: &[Staged]) -> Result<(), String> {
    commands.send(command).map_err(|_| tr("Disconnected before the message could be queued. Try again.").to_string())?;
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

    #[test]
    fn a_file_in_a_direct_message_leaves_sealed_and_its_key_goes_in_the_message() {
        use std::io::{Read, Write};
        let path = std::env::temp_dir().join(format!("gryt-dm-file-{}", std::process::id()));
        std::fs::write(&path, b"a private picture").unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            while !String::from_utf8_lossy(&got).trim_end().ends_with("--") {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 15\r\nconnection: close\r\n\r\n{\"fileId\":\"f1\"}").unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        let up = Upload::default();
        *up.lock().unwrap() = Some((base, "token".into()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let command = json!({ "conversation_id": "c", "id": "m1", "text": "look", "files": [{ "path": path, "name": "me.png", "mime": "image/png", "width": 4, "height": 3, "seconds": 2.4, "levels": [0, 1] }] });
        assert!(dm_send(&up, &tx, &Events::default(), &command).is_none());
        let sent = seen.join().unwrap();
        assert!(!sent.contains("a private picture") && !sent.contains("me.png") && !sent.contains("image/png"));
        let Some(Input::Send { content: gryt_core::dm_archive::Content::Message { text, attachments, .. }, local, .. }) = rx.blocking_recv() else { panic!("no message") };
        assert_eq!(local.get("f1").map(String::as_str), path.to_str(), "the file stays known, to upload again");
        let key = &attachments.unwrap()["f1"];
        assert_eq!((text.as_str(), key["name"].as_str(), key["width"].as_u64()), ("look", Some("me.png"), Some(4)));
        assert_eq!(key["voice"], json!({ "seconds": 2, "wave": "0v" }));
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn a_picture_goes_with_its_six_colours() {
    let of = |colours: Value| staged(&[json!({ "path": "p", "name": "n", "mime": "image/png", "width": 2, "height": 4, "colours": colours })]).unwrap().remove(0).palette;
    let sent: Value = serde_json::from_str(&of(json!(["#c80000", null, "#0000c8", "#0000c8", "#0000c8", "#ffffff"])).unwrap()).unwrap();
    let points = gryt_core::links::read_palette(&sent);
    assert_eq!((points.len(), points[0].colour, points[1].x, points[1].y), (5, 0xc80000, 0.25, 0.5));
    assert!(of(Value::Null).is_none() && of(json!(["#c80000"])).is_none());
}
