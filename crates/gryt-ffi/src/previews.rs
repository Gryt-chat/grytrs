use gryt_core::lang::tr;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use gryt_core::embeds::{always_load, asks_first, embed_type, loads_from, twitch, LOAD};
use gryt_core::links::{self, Layout, Preview};
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};

use crate::{push, Events};

const MAX_PER_MESSAGE: usize = 3;
const CAP: usize = 256 * 1024;
// Twitch refuses to start in a page under 400 by 300, so it gets a wider one shown smaller.
const TWITCH_PAGE: u32 = 640;
// Who is live changes, unlike the page behind most links.
const TWITCH_FRESH_MS: i64 = 5 * 60_000;

pub fn urls(text: &str) -> Vec<String> {
    links::extract_urls(text).into_iter().take(MAX_PER_MESSAGE).collect()
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

// The provider's mark as absolute M/L/Q/C/Z segments in its 24-unit box; usvg turns the relative commands and arcs into curves.
fn logo(id: &str) -> Option<Value> {
    use resvg::usvg::{tiny_skia_path::PathSegment, Node, Options, Tree};
    let d = gryt_core::link_logos::provider_logo(id)?;
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{}"><path d="{d}"/></svg>"#, gryt_core::link_logos::VIEW_BOX);
    let tree = Tree::from_str(&svg, &Options::default()).ok()?;
    let Some(Node::Path(path)) = tree.root().children().first() else { return None };
    let r = |v: f32| (f64::from(v) * 1000.0).round() / 1000.0;
    let segments: Vec<Value> = path
        .data()
        .segments()
        .map(|s| match s {
            PathSegment::MoveTo(p) => json!(["M", r(p.x), r(p.y)]),
            PathSegment::LineTo(p) => json!(["L", r(p.x), r(p.y)]),
            PathSegment::QuadTo(a, p) => json!(["Q", r(a.x), r(a.y), r(p.x), r(p.y)]),
            PathSegment::CubicTo(a, b, p) => json!(["C", r(a.x), r(a.y), r(b.x), r(b.y), r(p.x), r(p.y)]),
            PathSegment::Close => json!(["Z"]),
        })
        .collect();
    Some(Value::Array(segments))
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
    let player = gryt_core::embeds::player(url, false, false);
    let ask = player.as_ref().and_then(|_| asks_first(embed_type(url), url, "")).map(|p| json!({ "name": p.name, "host": p.host, "line": loads_from(&p.host), "load": tr(LOAD), "always": always_load(&p.host) }));
    Some(json!({
        "site": provider.map(|p| p.label.to_string()).or_else(|| p.site_name.clone().filter(|s| !s.is_empty())).unwrap_or_else(|| links::hostname_of(url)),
        "title": title,
        "subtitle": links::card_subtitle(p.title.as_deref(), detail.as_deref()),
        "description": p.description.clone().filter(|d| !d.is_empty()),
        "failure": failure,
        "image": image,
        "image_alt": p.image_alt,
        "ratio": ratio,
        "blur": crate::art::blur(&p.image_palette, (ratio * 100.0) as u32, 100),
        "thumbnail": layout == Layout::Thumbnail,
        "favicon": p.favicon,
        "logo": provider.and_then(|p| logo(p.id)),
        "accent": provider.map(|p| hex(p.brand_dark.unwrap_or(p.brand))).or_else(|| links::accent(url, p.theme_color.as_deref()).map(hex)),
        "accent_light": provider.map(|p| hex(p.brand)).or_else(|| links::accent(url, p.theme_color.as_deref()).map(hex)),
        "host": gryt_core::embeds::authority(url),
        "image_id": p.image_id,
        "kind": if player.is_some() { "player" } else { "link" },
        "player": player.map(|p| json!({ "src": p.src, "src_light": gryt_core::embeds::player(url, true, false).map(|p| p.src), "width": p.width, "height": p.height, "page_width": twitch(url).map(|_| TWITCH_PAGE) })),
        "ask": ask,
    }))
}

#[derive(Default)]
struct Held {
    cards: HashMap<String, (Option<Preview>, i64)>,
    asked: HashSet<String>,
}

fn held() -> Arc<Mutex<Held>> {
    static HELD: PerAccount<Mutex<Held>> = PerAccount::new();
    HELD.get()
}

// A picture the server fetched comes from the server, so the site doesn't see who looked and the app needn't ask.
fn answer(files: &crate::sealed::Files, url: &str, preview: Option<&Preview>) -> Value {
    let mut card = preview.and_then(|p| card(url, p)).unwrap_or(Value::Null);
    let own = card["image_id"].as_str().filter(|_| !card["image"].is_null()).and_then(|id| crate::sealed::preview_image(files, id));
    if let Some(own) = own {
        card["image"] = json!(own);
        card["own_image"] = json!(true);
    }
    if let Some(twitch) = crate::cards::twitch(files, url, preview).filter(|_| !card.is_null()) {
        card["kind"] = json!("twitch");
        card["twitch"] = twitch;
    }
    json!({ "type": "link_preview", "url": url, "card": card })
}

fn loading(files: &crate::sealed::Files, url: &str) -> Option<Value> {
    let twitch = crate::cards::twitch(files, url, None)?;
    let mut card = card(url, &Preview::default())?;
    card["kind"] = json!("twitch");
    card["twitch"] = twitch;
    Some(json!({ "type": "link_preview", "url": url, "card": card }))
}

pub fn fetch(link: &crate::Link, storage: Option<Arc<crate::HostStorage>>, events: &Events, command: &Value) -> Option<Value> {
    let (files, state) = (&link.files, &link.state);
    let url = command["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://"))?.to_string();
    if let Some(card) = crate::cards::own(&url, storage, events, command) {
        return Some(json!({ "type": "link_preview", "url": url, "card": card }));
    }
    let allowed = {
        let st = state.lock().expect("state");
        let channel = command["conversation_id"].as_str().and_then(|id| st.channels.iter().find(|c| c.id == id));
        gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| st.can(p), "use_link_previews")
    };
    if !allowed {
        return Some(answer(files, &url, None));
    }
    let Some((base, token)) = link.upload.lock().expect("upload").clone() else { return Some(answer(files, &url, None)) };
    let held = held();
    let mut h = held.lock().expect("previews");
    // Each server fetches its own preview, so one server's answer is never shown for another.
    let key = format!("{base} {url}");
    let had = h.cards.get(&key).cloned();
    let stale = had.as_ref().is_some_and(|(_, at)| gryt_core::embeds::twitch_channel_login(&url).is_some() && crate::now_ms() - at > TWITCH_FRESH_MS);
    let shown = had.map(|(p, _)| answer(files, &url, p.as_ref()));
    if shown.is_some() && !stale {
        return shown;
    }
    let shown = shown.or_else(|| loading(files, &url));
    if !h.asked.insert(key.clone()) {
        return shown;
    }
    let (events, files) = (events.clone(), files.clone());
    turn::spawn(move || {
        let endpoint = format!("{base}/api/link-preview?url={}", escape(&url));
        let timeout = std::time::Duration::from_millis(gryt_core::preview_retry::PREVIEW_REQUEST_TIMEOUT_MS as u64);
        let got = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()
            .and_then(|rt| rt.block_on(async { tokio::time::timeout(timeout, gryt_core::http::get_with(&endpoint, CAP, Some(&token))).await }).ok())
            .and_then(Result::ok);
        // A 4xx is the server's verdict and stays; a 5xx or no answer gets asked again next time.
        let (preview, keep) = match got {
            Some(r) if r.status == 200 => (serde_json::from_slice::<Preview>(&r.body).ok(), true),
            Some(r) if (400..500).contains(&r.status) => (None, true),
            _ => (None, false),
        };
        let preview = preview.or_else(|| gryt_core::embeds::player(&url, false, false).map(|_| Preview::default()));
        let held = self::held();
        let mut h = held.lock().expect("previews");
        if keep {
            h.cards.insert(key.clone(), (preview.clone(), crate::now_ms()));
        }
        h.asked.remove(&key);
        drop(h);
        push(&events, answer(&files, &url, preview.as_ref()));
    });
    shown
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
    fn a_player_asks_for_its_own_host_and_a_page_does_not_ask() {
        let c = card("https://vimeo.com/123456", &Preview::default()).unwrap();
        assert_eq!((c["kind"].as_str(), c["ask"]["host"].as_str(), c["ask"]["name"].as_str()), (Some("player"), Some("player.vimeo.com"), Some("Vimeo video")));
        assert!(c["logo"].is_array());
        let x = card("https://x.com/a/status/12", &Preview::default()).unwrap();
        assert!(x["player"]["src"].as_str().unwrap().contains("theme=dark") && x["player"]["src_light"].as_str().unwrap().contains("theme=light"));
        let page = card("https://github.com/a/b", &Preview::default()).unwrap();
        assert_eq!((page["kind"].as_str(), page["ask"].is_null()), (Some("link"), true));
    }

    #[test]
    fn a_twitch_channel_answers_with_its_own_kind() {
        let files = crate::sealed::Files::default();
        let c = loading(&files, "https://www.twitch.tv/finch").unwrap()["card"].clone();
        assert_eq!((c["kind"].as_str(), c["twitch"]["state"].as_str(), c["ask"]["host"].as_str()), (Some("twitch"), Some("loading"), Some("twitch.tv")));
        assert!(loading(&files, "https://vimeo.com/123456").is_none());
    }

    #[test]
    fn only_three_links_per_message() {
        assert_eq!(urls("https://a.com https://b.com https://c.com https://d.com").len(), 3);
    }

    #[test]
    fn every_provider_logo_becomes_absolute_segments_in_its_box() {
        for (id, _) in gryt_core::link_logos::LOGOS {
            let segs = logo(id).unwrap_or_else(|| panic!("{id}"));
            let segs = segs.as_array().unwrap();
            assert_eq!(segs[0][0], "M", "{id}");
            for s in segs {
                assert!(["M", "L", "Q", "C", "Z"].contains(&s[0].as_str().unwrap()), "{id}");
                assert!(s.as_array().unwrap()[1..].iter().all(|n| (-5.0..=29.0).contains(&n.as_f64().unwrap())), "{id}");
            }
        }
        assert!(card("https://github.com/a/b", &Preview::default()).unwrap()["logo"].is_array());
        assert!(card("https://example.com/x", &Preview { status: Some(404), ..Default::default() }).unwrap()["logo"].is_null());
    }
}
