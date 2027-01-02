use gryt_core::trf;
use gryt_core::lang::tr;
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
    pub edit: Option<String>,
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
                        restore(&shared, Draft { dm: false, conversation_id, thread_id, text, reply_to, files, edit: None }, why);
                    }
                    return;
                }
            }
        }
        files.iter().filter(|f| f.voice.is_some()).for_each(|f| drop(std::fs::remove_file(&f.path)));
        if let Command::Send { attachments, .. } = &mut command {
            *attachments = ids;
        }
        crate::send_with_files(&shared, &commands, command, files);
        crate::wake();
    });
}

pub fn edit(shared: &Arc<Mutex<Shared>>, commands: UnboundedSender<Command>, files: Vec<Staged>, mut command: Command) {
    let (base, token, dm) = {
        let st = shared.lock().expect("ui state");
        let dm = matches!(&command, Command::Edit { conversation_id, .. } if crate::group_dm::group(&st.host, conversation_id).is_some());
        (st.http_base(), st.token.clone(), dm)
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut ids = Vec::with_capacity(files.len());
        for f in &files {
            match f.kept.clone().map_or_else(|| rt.block_on(upload_file(&base, &token, f)), Ok) {
                Ok(id) => ids.push(id),
                Err(why) => {
                    if let Command::Edit { conversation_id, message_id, text, .. } = command {
                        restore(&shared, Draft { dm, conversation_id, thread_id: None, text, files, reply_to: None, edit: Some(message_id) }, why);
                    }
                    return;
                }
            }
        }
        if let Command::Edit { attachments, .. } = &mut command {
            *attachments = Some(ids);
        }
        crate::send_chat(&shared, &commands, command);
        crate::wake();
    });
}

pub fn send_sealed(shared: &Arc<Mutex<Shared>>, (base, token): (String, String), mls: UnboundedSender<crate::mls_desktop::Job>, conversation_id: String, files: Vec<Staged>, text: String, reply_to: Option<String>) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let (ids, keys) = match upload_sealed(&base, &token, &conversation_id, &files) {
            Ok(up) => up,
            Err(why) => {
                restore(&shared, Draft { dm: true, conversation_id, thread_id: None, text, reply_to, files, edit: None }, why);
                return;
            }
        };
        let mut content = crate::mls_desktop::message(text.clone(), reply_to.clone());
        if let gryt_core::dm_archive::Content::Message { attachments, .. } = &mut content {
            // keys is sorted by upload id; readers show files in map order, so follow ids.
            *attachments = Some(ids.iter().filter_map(|id| Some((id.clone(), keys.get(id)?.clone()))).collect());
        }
        let local = ids.iter().zip(&files).map(|(id, f)| (id.clone(), f.path.to_string_lossy().into_owned())).collect();
        if mls.send(crate::mls_desktop::Job::Send { conversation_id: conversation_id.clone(), content, attachment_ids: ids, local }).is_err() {
            restore(&shared, Draft { dm: true, conversation_id, thread_id: None, text, reply_to, files, edit: None }, tr("Disconnected before sending files.").into());
        }
    });
}

// Kept files reuse the keys they were sent with; only new ones are sealed and uploaded.
pub fn edit_sealed(shared: &Arc<Mutex<Shared>>, (base, token): (String, String), mls: UnboundedSender<crate::mls_desktop::Job>, conversation_id: String, message_id: String, text: String, files: Vec<Staged>) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let fail = |why: String| restore(&shared, Draft { dm: true, conversation_id: conversation_id.clone(), thread_id: None, text: text.clone(), files: files.clone(), reply_to: None, edit: Some(message_id.clone()) }, why);
        let fresh: Vec<Staged> = files.iter().filter(|f| f.kept.is_none()).cloned().collect();
        let (ids, keys) = match upload_sealed(&base, &token, &conversation_id, &fresh) {
            Ok(up) => up,
            Err(why) => return fail(why),
        };
        let mut new_ids = ids.iter();
        let mut attachments = serde_json::Map::new();
        for f in &files {
            let entry = match &f.kept {
                Some(id) => crate::sealed_files::key(id, &conversation_id).map(|k| (id.clone(), serde_json::to_value(k).expect("a key serializes"))),
                None => new_ids.next().and_then(|id| Some((id.clone(), keys.get(id)?.clone()))),
            };
            let Some((id, key)) = entry else { return fail(trf!("{file} couldn't be kept.", file = f.name)) };
            attachments.insert(id, key);
        }
        let content = gryt_core::dm_archive::Content::Edit { id: message_id.clone(), text: text.clone(), attachments: Some(attachments) };
        let local = ids.iter().zip(&fresh).map(|(id, f)| (id.clone(), f.path.to_string_lossy().into_owned())).collect();
        if mls.send(crate::mls_desktop::Job::Send { conversation_id: conversation_id.clone(), content, attachment_ids: ids, local }).is_err() {
            fail(tr("Disconnected before saving the edit.").into());
        }
    });
}

pub fn upload_sealed(base: &str, token: &str, conversation_id: &str, files: &[Staged]) -> Result<(Vec<String>, BTreeMap<String, serde_json::Value>), String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let mut keys = BTreeMap::new();
    let mut ids = Vec::with_capacity(files.len());
    for f in files {
        let (id, key) = std::fs::read(&f.path).map_err(|_| trf!("{file} couldn't be read.", file = f.name)).and_then(|bytes| {
            let (ciphertext, mut key) = gryt_core::sealed_attachment::seal(&bytes, conversation_id, Some(&f.name), Some(f.mime), dimensions(f));
            let id = rt.block_on(upload_sealed_bytes(base, token, &ciphertext))?;
            key.voice = f.voice.clone();
            Ok((id, key))
        }).inspect_err(|why| eprintln!("attach   a sealed file was refused: {why}"))?;
        keys.insert(id.clone(), serde_json::to_value(key).expect("a key serializes"));
        ids.push(id);
    }
    Ok((ids, keys))
}

// A recording is only on disk until it's sent.
pub fn forget_recordings(files: &[Staged]) {
    files.iter().filter(|f| f.voice.is_some()).for_each(|f| drop(std::fs::remove_file(&f.path)));
}

pub async fn upload_sealed_bytes(base: &str, token: &str, sealed: &[u8]) -> Result<String, String> {
    upload(base, token, "sealed.bin", "application/octet-stream", sealed, &[("sealed", "1")]).await
}

fn dimensions(f: &Staged) -> Option<(u32, u32)> {
    f.mime.starts_with("image/").then(|| crate::images::upright_size(&std::fs::read(&f.path).ok()?)).flatten()
}

// The size as shown, and six colours with their places: what others see while the server checks the picture.
fn looks(bytes: &[u8]) -> Option<((u32, u32), String)> {
    let picture = crate::images::upright(bytes)?;
    let (w, h) = (picture.width(), picture.height());
    let (cols, rows) = gryt_core::palette_mesh::grid(w, h);
    let small = picture.thumbnail_exact(cols, rows).to_rgba8();
    Some(((w, h), gryt_core::palette_mesh::palette(w, h, small.pixels().map(|p| (p[3] > 31).then_some([p[0], p[1], p[2]])))))
}

#[test]
fn a_picture_is_described_by_its_size_and_six_colours() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(120, 60, |x, _| image::Rgba(if x < 60 { [200, 0, 0, 255] } else { [0, 0, 200, 255] })).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let (size, palette) = looks(png.get_ref()).unwrap();
    assert_eq!(size, (120, 60));
    let points = gryt_core::links::read_palette(&serde_json::from_str(&palette).unwrap());
    assert_eq!(points.len(), 6);
    assert_eq!((points[0].colour, points[2].colour), (0xc80000, 0x0000c8));
    assert!(looks(b"not a picture").is_none());
}

async fn upload_file(base: &str, token: &str, f: &Staged) -> Result<String, String> {
    let bytes = std::fs::read(&f.path).map_err(|_| trf!("{file} couldn't be read.", file = f.name))?;
    let looks = f.mime.starts_with("image/").then(|| looks(&bytes)).flatten();
    let size = looks.as_ref().map(|l| l.0).or_else(|| dimensions(f)).map(|(w, h)| (w.to_string(), h.to_string()));
    let mut fields: Vec<(&str, &str)> = size.as_ref().map(|(w, h)| vec![("width", w.as_str()), ("height", h.as_str())]).unwrap_or_default();
    fields.extend(looks.as_ref().map(|l| ("palette", l.1.as_str())));
    let voice = f.voice.as_ref().map(|v| serde_json::to_string(v).expect("a voice note serializes"));
    fields.extend(voice.as_deref().map(|v| ("voice", v)));
    upload(base, token, &f.name, f.mime, &bytes, &fields).await
}

// A page's files go up as they're picked, so the page shows them before it's saved.
pub fn to_page(shared: &Arc<Mutex<Shared>>, files: Vec<Staged>) {
    let (base, token) = {
        let mut st = shared.lock().expect("ui state");
        let Some(edit) = &mut st.readme.edit else { return };
        edit.uploading += files.len();
        (st.http_base(), st.token.clone())
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        for f in files {
            let sent = rt.block_on(upload_file(&base, &token, &f));
            let mut st = shared.lock().expect("ui state");
            if let Some(edit) = &mut st.readme.edit {
                edit.uploading = edit.uploading.saturating_sub(1);
                if let Ok(id) = &sent {
                    edit.marks.push(gryt_core::readme::file_mark(&f.name, id));
                    let size = dimensions(&f);
                    edit.files.push(gryt_core::protocol::Attachment {
                        file_id: id.clone(), mime: Some(f.mime.into()), size: Some(f.size), original_name: Some(f.name.clone()), width: size.map(|s| s.0), height: size.map(|s| s.1), ..Default::default()
                    });
                }
            }
            if let Err(why) = sent {
                toasts::push(&mut st, toasts::line("attach", why, toasts::Tone::Bad, crate::now_ms()));
            }
            crate::wake();
        }
    });
}

// One picture, then what to do with it.
pub fn picture(shared: &Arc<Mutex<Shared>>, path: std::path::PathBuf, done: impl FnOnce(Option<String>) + Send + 'static) {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mime = gryt_core::attach_files::mime_for(&name);
    let (base, token) = {
        let st = shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let sent = if mime.starts_with("image/") || matches!(mime, "video/mp4" | "video/webm") {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(upload_file(&base, &token, &Staged { path, name, size, mime, kept: None, url: None, voice: None }))
        } else {
            Err(tr("Pick a picture or a video for the banner.").to_string())
        };
        if let Err(why) = &sent {
            toasts::push(&mut shared.lock().expect("ui state"), toasts::line("attach", why.clone(), toasts::Tone::Bad, crate::now_ms()));
        }
        done(sent.ok());
        crate::wake();
    });
}

pub fn upload_bytes(base: &str, token: &str, name: &str, mime: &str, bytes: &[u8]) -> Result<String, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(upload(base, token, name, mime, bytes, &[]))
}

pub fn to_browser(base: &str, token: &str, host: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(post_file(&format!("{base}/api/browser/files?to={host}"), base, token, name, gryt_core::attach_files::mime_for(name), bytes, &[]))
}

async fn upload(base: &str, token: &str, name: &str, mime: &str, bytes: &[u8], fields: &[(&str, &str)]) -> Result<String, String> {
    post_file(&format!("{base}/api/uploads"), base, token, name, mime, bytes, fields).await
}

async fn post_file(url: &str, base: &str, token: &str, name: &str, mime: &str, bytes: &[u8], fields: &[(&str, &str)]) -> Result<String, String> {
    let boundary = gryt_core::http::boundary();
    let form = gryt_core::http::multipart(fields, "file", name, mime, bytes, &boundary);
    let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
    let r = gryt_core::http::send("POST", url, 64 * 1024, (!token.is_empty()).then_some(token), Some(&body))
        .await
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        if let Some(full) = gryt_core::storage::full(&r.body) {
            crate::storage_full::record(base, full);
        }
        return Err(gryt_core::attach_files::upload_refused(&r.body, r.status));
    }
    let answer: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
    answer.get("fileId").and_then(serde_json::Value::as_str).map(str::to_string).ok_or_else(|| trf!("Upload failed ({status})", status = r.status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn a_voice_message_stays_on_disk_after_its_upload_until_the_send_is_done() {
        let path = std::env::temp_dir().join(format!("gryt-voice-kept-{}.m4a", std::process::id()));
        std::fs::write(&path, b"a voice message").unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let answered = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            while !String::from_utf8_lossy(&got).trim_end().ends_with("--") {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 15\r\nconnection: close\r\n\r\n{\"fileId\":\"f1\"}").unwrap();
        });
        let voice = Some(gryt_core::voice_note::VoiceNote::new(2.0, &[0.0, 1.0]));
        let staged = Staged { path: path.clone(), name: "voice-message.m4a".into(), size: 15, mime: "audio/mp4", kept: None, url: None, voice };
        let (ids, _) = upload_sealed(&base, "t", "c1", std::slice::from_ref(&staged)).unwrap();
        answered.join().unwrap();
        assert_eq!(ids, ["f1"]);
        assert!(path.exists());
        forget_recordings(&[staged]);
        assert!(!path.exists());
    }
}
