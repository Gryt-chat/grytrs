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
