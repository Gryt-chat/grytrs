use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::previews::escape;

pub type List = Arc<Mutex<Vec<(String, String)>>>;

const CAP: usize = 512 * 1024;

// TS emojiImageUrl: the server caches by name, so the file id makes a replaced picture load again.
pub fn parse(base: &str, body: &[u8]) -> Vec<(String, String)> {
    let rows: Vec<Value> = serde_json::from_slice(body).unwrap_or_default();
    rows.iter().filter_map(|r| {
        let (name, file) = (r["name"].as_str()?, r["file_id"].as_str()?);
        Some((name.to_string(), format!("{base}/api/emojis/img/{}?v={}", escape(name), escape(file))))
    }).collect()
}

pub fn json(list: &[(String, String)]) -> Value {
    json!({ "type": "custom_emojis", "items": list.iter().map(|(n, u)| json!({ "name": n, "url": u })).collect::<Vec<_>>() })
}

pub fn load(base: String, list: List, events: super::Events) {
    std::thread::spawn(move || {
        let got = tokio::runtime::Builder::new_current_thread().enable_all().build().ok().and_then(|rt| rt.block_on(gryt_core::http::get(&format!("{base}/api/emojis"), CAP)).ok());
        let Some(r) = got.filter(|r| r.status == 200) else { return };
        let parsed = parse(&base, &r.body);
        *list.lock().expect("emojis") = parsed.clone();
        super::push(&events, json(&parsed));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_becomes_picture_links() {
        let got = parse("http://h", br#"[{"name":"party","file_id":"f 1"},{"name":"x"}]"#);
        assert_eq!(got, vec![("party".to_string(), "http://h/api/emojis/img/party?v=f%201".to_string())]);
    }
}

fn valid_change(from: Option<&str>, name: &str, list: &[(String, String)]) -> bool {
    gryt_core::emoji_files::valid_name(name)
        && !list.iter().any(|(n, _)| n == name)
        && from.is_none_or(|old| gryt_core::emoji_files::valid_name(old) && list.iter().any(|(n, _)| n == old))
}

pub(super) fn admin(link: &super::Link, events: &super::Events, data: &Value) -> Option<Value> {
    use gryt_core::{emoji_files, http, session::Command};
    let message = |text: &str| json!({"type":"emoji_result","message":text});
    {
        let st = link.state.lock().expect("state");
        if !st.is_owner && !(st.permissions_known && st.permissions.iter().any(|p| p == "manage_emojis")) {
            return Some(message("Manage emoji permission required."));
        }
    }
    let Some((base, token)) = link.upload.lock().expect("upload").clone() else {
        return Some(message("Reconnect to manage emoji."));
    };
    if data["type"] == "emoji_admin" {
        load(base, link.emojis.clone(), events.clone());
        let _ = link.commands.send(Command::EmojiQueue);
        return None;
    }
    let name = data["name"].as_str().unwrap_or_default().trim();
    let from = if data["type"] == "emoji_rename" { Some(data["from"].as_str().unwrap_or_default()) } else { None };
    if !valid_change(from, name, &link.emojis.lock().expect("emojis")) {
        return Some(message("Choose an unused name with 2-32 letters, numbers or underscores."));
    }
    let (method, url, content_type, bytes) = if let Some(old) = from {
        ("PATCH", format!("{base}/api/emojis/{}", escape(old)), "application/json".to_owned(), json!({"name":name}).to_string().into_bytes())
    } else {
        use base64::Engine;
        let encoded = data["image"].as_str().unwrap_or_default();
        let max = emoji_files::DEFAULT_MAX_EMOJI_BYTES as usize;
        let ext = data["extension"].as_str().unwrap_or_default();
        if !emoji_files::IMAGE_EXT.contains(&ext) || encoded.len() > max.div_ceil(3) * 4 {
            return Some(message("Choose a supported image up to 5 MiB."));
        }
        let Ok(image) = base64::engine::general_purpose::STANDARD.decode(encoded) else { return Some(message("Invalid image.")); };
        if image.is_empty() || image.len() > max { return Some(message("Choose a nonempty image up to 5 MiB.")); }
        let file = format!("emoji.{ext}");
        let edge = http::boundary();
        let form = http::multipart(&[("name", name)], "file", &file, emoji_files::mime_of(&file), &image, &edge);
        ("POST", format!("{base}/api/emojis/stage"), format!("multipart/form-data; boundary={edge}"), form)
    };
    let (events, list, tx) = (events.clone(), link.emojis.clone(), link.commands.clone());
    std::thread::spawn(move || {
        let body = http::Body { content_type: &content_type, bytes: &bytes };
        let response = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()
            .and_then(|rt| rt.block_on(http::send(method, &url, 65536, Some(&token), Some(&body))).ok());
        let text = match response {
            Some(r) if (200..300).contains(&r.status) => {
                load(base, list, events.clone());
                let _ = tx.send(Command::EmojiQueue);
                if method == "POST" { "Emoji queued for processing." } else { "Emoji renamed." }
            }
            Some(_) => "Server refused the emoji change. Check permissions, name and image size.",
            None => "Could not reach the server. Refresh before retrying.",
        };
        super::push(&events, message(text));
    });
    None
}

#[test]
fn emoji_changes_reject_invalid_names_collisions_and_missing_sources() {
    let list = [("wave".to_owned(), String::new())];
    assert!(valid_change(Some("wave"), "Wave_2", &list));
    assert!(!valid_change(Some("missing"), "Wave_2", &list));
    assert!(!valid_change(None, "wave", &list));
    assert!(!valid_change(None, "a/b", &list));
}
