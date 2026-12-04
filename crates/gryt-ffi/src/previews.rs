use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use gryt_core::links::{self, Layout, Preview};
use gryt_session::state::ServerState;
use serde_json::{json, Value};

use crate::picture::Upload;
use crate::{push, Events};

const MAX_PER_MESSAGE: usize = 3;
const CAP: usize = 256 * 1024;

pub fn urls(text: &str) -> Vec<String> {
    links::extract_urls(text).into_iter().take(MAX_PER_MESSAGE).collect()
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

// What the card draws, worked out here so both apps agree. None means draw nothing: the link is already in the text.
pub fn card(url: &str, p: &Preview) -> Option<Value> {
    let layout = links::layout(p);
    let failure = links::describe_failure(p.status);
    let provider = links::provider_for(url);
    if layout == Layout::Bare && failure.is_none() && provider.is_none() {
        return None;
    }
    let detail = links::provider_detail(url);
    let title = p.title.clone().filter(|t| !t.is_empty()).or_else(|| detail.clone());
    let image = p.image.clone().filter(|_| matches!(layout, Layout::Large | Layout::Thumbnail));
    let ratio = match (p.image_width, p.image_height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => f64::from(w) / f64::from(h),
        _ => 16.0 / 9.0,
    };
    Some(json!({
        "site": provider.map(|p| p.label.to_string()).or_else(|| p.site_name.clone().filter(|s| !s.is_empty())).unwrap_or_else(|| links::hostname_of(url)),
        "title": title,
        "subtitle": links::card_subtitle(p.title.as_deref(), detail.as_deref()),
        "description": p.description.clone().filter(|d| !d.is_empty()),
        "failure": failure,
        "image": image,
        "image_alt": p.image_alt,
        "ratio": ratio,
        "thumbnail": layout == Layout::Thumbnail,
        "favicon": p.favicon,
        "accent": provider.map(|p| hex(p.brand_dark.unwrap_or(p.brand))).or_else(|| links::accent(url, p.theme_color.as_deref()).map(hex)),
        "accent_light": provider.map(|p| hex(p.brand)).or_else(|| links::accent(url, p.theme_color.as_deref()).map(hex)),
        "host": gryt_core::embeds::authority(url),
    }))
}

#[derive(Default)]
struct Held {
    cards: HashMap<String, Value>,
    asked: HashSet<String>,
}

fn held() -> &'static Mutex<Held> {
    static HELD: OnceLock<Mutex<Held>> = OnceLock::new();
    HELD.get_or_init(Mutex::default)
}

fn answer(url: &str, card: Value) -> Value {
    json!({ "type": "link_preview", "url": url, "card": card })
}

pub fn fetch(upload: &Upload, state: &Arc<Mutex<ServerState>>, events: &Events, command: &Value) -> Option<Value> {
    let url = command["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://"))?.to_string();
    let allowed = {
        let st = state.lock().expect("state");
        let channel = command["conversation_id"].as_str().and_then(|id| st.channels.iter().find(|c| c.id == id));
        gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| st.can(p), "use_link_previews")
    };
    if !allowed {
        return Some(answer(&url, Value::Null));
    }
    let mut h = held().lock().expect("previews");
    if let Some(card) = h.cards.get(&url) {
        return Some(answer(&url, card.clone()));
    }
    let Some((base, token)) = upload.lock().expect("upload").clone() else { return Some(answer(&url, Value::Null)) };
    if !h.asked.insert(url.clone()) {
        return None;
    }
    let events = events.clone();
    std::thread::spawn(move || {
        let endpoint = format!("{base}/api/link-preview?url={}", escape(&url));
        let timeout = std::time::Duration::from_millis(gryt_core::preview_retry::PREVIEW_REQUEST_TIMEOUT_MS as u64);
        let got = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()
            .and_then(|rt| rt.block_on(async { tokio::time::timeout(timeout, gryt_core::http::get_with(&endpoint, CAP, Some(&token))).await }).ok())
            .and_then(Result::ok);
        // A 4xx is the server's verdict and stays; a 5xx or no answer gets asked again next time.
        let (card, keep) = match got {
            Some(r) if r.status == 200 => (serde_json::from_slice::<Preview>(&r.body).ok().and_then(|p| card(&url, &p)).unwrap_or(Value::Null), true),
            Some(r) if (400..500).contains(&r.status) => (Value::Null, true),
            _ => (Value::Null, false),
        };
        let mut h = held().lock().expect("previews");
        if keep {
            h.cards.insert(url.clone(), card.clone());
        } else {
            h.asked.remove(&url);
        }
        drop(h);
        push(&events, answer(&url, card));
    });
    None
}

pub(crate) fn escape(value: &str) -> String {
    value.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_answer_for_an_unknown_site_draws_nothing() {
        assert!(card("https://example.com/x", &Preview::default()).is_none());
    }

    #[test]
    fn a_large_picture_is_kept_and_a_page_title_wins() {
        let p = Preview { title: Some("Hello".into()), image: Some("https://example.com/a.png".into()), image_width: Some(1200), image_height: Some(600), site_name: Some("Example".into()), ..Default::default() };
        let c = card("https://example.com/x", &p).unwrap();
        assert_eq!(c["title"], "Hello");
        assert_eq!(c["site"], "Example");
        assert_eq!(c["image"], "https://example.com/a.png");
        assert_eq!(c["ratio"], 2.0);
        assert_eq!(c["thumbnail"], false);
        assert_eq!(c["host"], "example.com");
    }

    #[test]
    fn a_text_only_card_has_no_picture_and_a_failure_is_said() {
        let p = Preview { status: Some(404), ..Default::default() };
        let c = card("https://example.com/x", &p).unwrap();
        assert_eq!(c["failure"], "Page not found");
        assert!(c["image"].is_null());
    }

    #[test]
    fn only_three_links_per_message() {
        assert_eq!(urls("https://a.com https://b.com https://c.com https://d.com").len(), 3);
    }
}
