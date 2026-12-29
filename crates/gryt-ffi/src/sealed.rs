use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use gryt_core::files::Access;
use gryt_core::protocol::Attachment;
use gryt_core::sealed_attachment::{self, SealedAttachmentKey};
use serde_json::{json, Map, Value};

use crate::{push, Events};

const CAP: usize = 100 * 1024 * 1024;

#[derive(Default)]
pub struct Held {
    access: Option<(String, bool, Access)>,
    keys: HashMap<String, (String, SealedAttachmentKey)>,
}

pub type Files = Arc<Mutex<Held>>;

pub fn signed_in(files: &Files, host: &str, secure: bool, access: &Access) {
    let mut held = files.lock().expect("sealed files");
    if held.access.as_ref().map(|a| &a.2) != Some(access) {
        held.access = Some((host.into(), secure, access.clone()));
    }
}

pub fn access(files: &Files) -> Option<(String, bool, Access)> {
    files.lock().expect("sealed files").access.clone()
}

// Signed now, so a link handed out when the card opens hasn't lapsed like the member list's.
pub fn link(files: &Files, id: &str, thumb: bool) -> Option<String> {
    access(files).map(|(host, secure, access)| access.url(&host, secure, id, thumb, crate::now_ms()))
}

pub fn preview_image(files: &Files, id: &str) -> Option<String> {
    access(files).map(|(host, secure, access)| access.preview_image_url(&host, secure, id, crate::now_ms()))
}

// A new link for one that may have lapsed, or None when it isn't this server's file.
pub fn relink(files: &Files, url: &str) -> Option<String> {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let (host, secure, access) = access(files)?;
    let base = format!("{}://{host}/api/", if secure { "https" } else { "http" });
    let rest = path.strip_prefix(&base)?;
    let id = |p: &str| rest.strip_prefix(p).and_then(gryt_core::md_image::percent_decode);
    if let Some(id) = id("uploads/files/") {
        return Some(access.url(&host, secure, &id, query.split('&').any(|q| q == "thumb=1"), crate::now_ms()));
    }
    id("link-preview/image/").map(|id| access.preview_image_url(&host, secure, &id, crate::now_ms()))
}

pub fn keep(files: &Files, conversation_id: &str, keys: impl IntoIterator<Item = (String, SealedAttachmentKey)>) {
    let mut held = files.lock().expect("sealed files");
    for (id, key) in keys {
        held.keys.insert(id, (conversation_id.into(), key));
    }
}

pub fn key(files: &Files, id: &str) -> Option<SealedAttachmentKey> {
    files.lock().expect("sealed files").keys.get(id).map(|(_, key)| key.clone())
}

pub fn dm_keys(attachments: Option<&Map<String, Value>>) -> Vec<(String, SealedAttachmentKey)> {
    attachments.into_iter().flatten().filter_map(|(id, k)| Some((id.clone(), serde_json::from_value(k.clone()).ok()?))).collect()
}

pub fn row(id: &str, k: &SealedAttachmentKey) -> Attachment {
    Attachment { file_id: id.into(), mime: k.mime.clone(), size: k.size, original_name: k.name.clone(), width: k.width, height: k.height, voice: k.voice.clone(), open_sealed: true, ..Default::default() }
}

// Opened into the app's own folder and kept there, so each file downloads once a session.
pub fn open(files: &Files, events: &Events, command: &Value) -> Option<Value> {
    let (Some(id), Some(dir)) = (command["id"].as_str(), command["dir"].as_str()) else {
        return Some(json!({ "type": "error", "message": "open_file needs an id and a dir" }));
    };
    let failed = |message: &str| Some(json!({ "type": "file_opened", "id": id, "error": message }));
    let held = files.lock().expect("sealed files");
    let Some((conversation_id, key)) = held.keys.get(id).cloned() else { return failed("not a sealed file") };
    let Some((host, secure, access)) = held.access.clone() else { return failed("Wait until you're connected.") };
    drop(held);
    let name = key.name.as_deref().and_then(|n| Path::new(n).file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let path = Path::new(dir).join(id).join(name);
    let opened = |path: &Path| json!({ "type": "file_opened", "id": id, "path": path.to_string_lossy() });
    if path.exists() {
        return Some(opened(&path));
    }
    let url = access.url(&host, secure, id, false, crate::now_ms());
    let (id, events) = (id.to_string(), events.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let done = match rt.block_on(gryt_core::http::get(&url, CAP)) {
            Ok(r) if r.status == 200 => sealed_attachment::open(&r.body, &conversation_id, &key)
                .and_then(|plain| path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&path, plain)).map_err(|e| e.to_string())),
            Ok(r) => Err(format!("HTTP {}", r.status)),
            Err(e) => Err(e.to_string()),
        };
        push(&events, match done {
            Ok(()) => json!({ "type": "file_opened", "id": id, "path": path.to_string_lossy() }),
            Err(error) => json!({ "type": "file_opened", "id": id, "error": error }),
        });
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dm_key_is_kept_and_an_unknown_file_or_missing_access_is_refused() {
        let files = Files::default();
        let (_, key) = sealed_attachment::seal(b"hi", "c", Some("../hei.txt"), Some("text/plain"), None);
        let map: Map<String, Value> = [("f1".to_string(), serde_json::to_value(&key).unwrap()), ("junk".to_string(), json!(1))].into_iter().collect();
        let keys = dm_keys(Some(&map));
        assert_eq!(keys.len(), 1);
        keep(&files, "c", keys);
        let ask = |id: &str| open(&files, &Events::default(), &json!({ "id": id, "dir": "/nowhere" })).unwrap();
        assert_eq!(ask("f2")["error"], "not a sealed file");
        assert!(ask("f1")["error"].as_str().unwrap().contains("connected"));
        assert!(row("f1", &key).open_sealed);
    }

    #[test]
    fn a_link_is_signed_only_once_signed_in() {
        let files = Files::default();
        assert!(link(&files, "f1", false).is_none());
        signed_in(&files, "h:1", false, &Access::Token("tok".into()));
        assert_eq!(link(&files, "f1", true).as_deref(), Some("http://h:1/api/uploads/files/f1?t=tok&thumb=1"));
    }

    #[test]
    fn a_file_downloads_opens_and_lands_under_its_own_name_in_the_folder() {
        use std::io::{Read, Write};
        let (ciphertext, key) = sealed_attachment::seal(b"hello", "c", Some("../../notes.txt"), Some("text/plain"), None);
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = server.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let _ = s.read(&mut [0u8; 4096]);
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", ciphertext.len()).as_bytes());
            let _ = s.write_all(&ciphertext);
        });
        let (files, events) = (Files::default(), Events::default());
        signed_in(&files, &host, false, &Access::None);
        keep(&files, "c", [("f1".to_string(), key)]);
        let dir = std::env::temp_dir().join(format!("gryt-sealed-test-{}", std::process::id()));
        assert!(open(&files, &events, &json!({ "id": "f1", "dir": dir.to_string_lossy() })).is_none());
        let got = (0..200).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            events.lock().unwrap().queue.pop_front()
        });
        let path = dir.join("f1").join("notes.txt");
        assert_eq!(got.unwrap()["path"], json!(path.to_string_lossy()));
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        assert_eq!(open(&files, &events, &json!({ "id": "f1", "dir": dir.to_string_lossy() })).unwrap()["path"], json!(path.to_string_lossy()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_lapsed_link_is_signed_again_only_for_its_own_server() {
        let files = Files::default();
        assert_eq!(relink(&files, "https://chat.example/api/uploads/files/a"), None);
        files.lock().unwrap().access = Some(("chat.example".into(), true, gryt_core::files::Access::Token("new".into())));
        assert_eq!(relink(&files, "https://chat.example/api/uploads/files/a%20b?t=old&thumb=1").as_deref(), Some("https://chat.example/api/uploads/files/a%20b?t=new&thumb=1"));
        assert_eq!(relink(&files, "https://chat.example/api/link-preview/image/p?t=old").as_deref(), Some("https://chat.example/api/link-preview/image/p?t=new"));
        for other in ["https://evil.example/api/uploads/files/a", "http://chat.example/api/uploads/files/a", "https://chat.example/icon"] {
            assert_eq!(relink(&files, other), None);
        }
    }
}
