use gryt_core::lang::tr;
use gryt_core::trf;
use std::sync::{Arc, Mutex};

use gryt_core::http::{boundary, multipart, send, Body};
use gryt_core::profile_settings::upload_error;
use gryt_core::session::Command;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::{push, Events};

pub type Upload = Arc<Mutex<Option<(String, String)>>>;

pub fn signed_in(upload: &Upload, host: &str, secure: bool, token: Option<&str>) {
    let mut held = upload.lock().expect("upload");
    if held.as_ref().map(|(_, t)| t.as_str()) != token {
        *held = token.map(|t| (format!("{}://{host}", if secure { "https" } else { "http" }), t.to_string()));
    }
}

fn post(base: &str, token: &str, bytes: &[u8], mime: &str) -> Result<(), String> {
    let edge = boundary();
    let ext = mime.rsplit('/').next().unwrap_or("jpg");
    let form = multipart(&[], "file", &format!("avatar.{ext}"), mime, bytes, &edge);
    let body = Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    match rt.block_on(send("POST", &format!("{base}/api/uploads/avatar"), 64 * 1024, Some(token), Some(&body))) {
        Ok(r) if (200..300).contains(&r.status) => Ok(()),
        Ok(r) => Err(upload_error(&r.body, r.status)),
        Err(e) => Err(e.to_string()),
    }
}

pub fn set(upload: &Upload, commands: &UnboundedSender<Command>, events: &Events, command: &Value) -> Option<Value> {
    let (Some(path), Some(mime)) = (command["path"].as_str(), command["mime"].as_str().filter(|m| m.starts_with("image/"))) else {
        return Some(json!({ "type": "picture_saved", "error": tr("That file isn't a picture.") }));
    };
    let Some((base, token)) = upload.lock().expect("upload").clone() else {
        return Some(json!({ "type": "picture_saved", "error": tr("Wait until you're connected to change your picture.") }));
    };
    let (path, mime, commands, events) = (path.to_string(), mime.to_string(), commands.clone(), events.clone());
    std::thread::spawn(move || {
        let done = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| post(&base, &token, &bytes, &mime));
        let _ = std::fs::remove_file(&path);
        match done {
            Ok(()) => {
                // A designed owl is shown before a picture, so it has to go.
                let _ = commands.send(Command::AvatarWorn(None));
                let _ = commands.send(Command::AvatarUpdated);
                push(&events, json!({ "type": "picture_saved" }));
            }
            Err(message) => push(&events, json!({ "type": "picture_saved", "error": trf!("Couldn't change your picture: {message}", message) })),
        }
    });
    None
}

pub fn fetch(events: &Events, command: &Value) -> Option<Value> {
    use base64::Engine as _;
    // A sealed file open_file already wrote to the app's cache.
    if let Some((url, path)) = command["url"].as_str().and_then(|u| Some((u, u.strip_prefix("file://")?))) {
        push(events, match std::fs::read(path) {
            Ok(bytes) => json!({ "type": "image", "url": url, "data": base64::engine::general_purpose::STANDARD.encode(bytes) }),
            Err(e) => json!({ "type": "image", "url": url, "error": e.to_string() }),
        });
        return None;
    }
    if let Some(url) = command["url"].as_str().filter(|u| ["gryt-owl:", "gryt-scene:", crate::editors::SWATCH_URL].iter().any(|s| u.starts_with(s))) {
        let (url, events) = (url.to_string(), events.clone());
        std::thread::spawn(move || {
            let out = crate::art::owl_png(&url).map_or_else(|| json!({ "type": "image", "url": url, "error": "no such owl" }), |data| json!({ "type": "image", "url": url, "data": data }));
            push(&events, out);
        });
        return None;
    }
    let Some(url) = command["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://")) else {
        return Some(json!({ "type": "error", "message": "fetch_image needs an http(s) url" }));
    };
    let (url, events) = (url.to_string(), events.clone());
    std::thread::spawn(move || {
        let got = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string()).and_then(|rt| rt.block_on(gryt_core::http::get(&url, 16 << 20)).map_err(|e| e.to_string()));
        push(&events, match got {
            Ok(r) if (200..300).contains(&r.status) => json!({ "type": "image", "url": url, "data": base64::engine::general_purpose::STANDARD.encode(&r.body) }),
            Ok(r) => json!({ "type": "image", "url": url, "error": format!("HTTP {}", r.status) }),
            Err(e) => json!({ "type": "image", "url": url, "error": e }),
        });
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_follows_the_session_and_a_missing_one_refuses() {
        let upload = Upload::default();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let refused = set(&upload, &tx, &Events::default(), &json!({ "path": "/x", "mime": "image/png" })).unwrap();
        assert!(refused["error"].as_str().unwrap().contains("connected"));
        signed_in(&upload, "chat.example", true, Some("t1"));
        assert_eq!(upload.lock().unwrap().clone(), Some(("https://chat.example".into(), "t1".into())));
        signed_in(&upload, "chat.example", true, None);
        assert!(upload.lock().unwrap().is_none());
        assert!(set(&upload, &tx, &Events::default(), &json!({ "path": "/x", "mime": "text/plain" })).unwrap()["error"].as_str().unwrap().contains("picture"));
    }
}
