use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use gpui::{canvas, prelude::*, AnyElement, Bounds, Pixels, Window};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::header::{HeaderMap, HeaderValue, REFERER};
use wry::{NewWindowResponse, Rect, WebView, WebViewBuilder};

const YOUTUBE: &str = "https://www.youtube-nocookie.com/";
const VIMEO: &str = "https://player.vimeo.com/";

struct Live {
    view: WebView,
    seen: bool,
    visible_at: Option<Bounds<Pixels>>,
    placed: Option<Bounds<Pixels>>,
}

thread_local! {
    static STARTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static LIVE: RefCell<HashMap<String, Live>> = RefCell::new(HashMap::new());
}

pub fn supported() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| wry::webview_version().is_ok())
}

pub fn embed_src(url: &str) -> Option<String> {
    youtube_src(url).or_else(|| vimeo_src(url))
}

fn youtube_src(url: &str) -> Option<String> {
    let id = gryt_core::embeds::youtube(url)?;
    let clean = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    clean.then(|| format!("{YOUTUBE}embed/{id}?autoplay=1"))
}

fn vimeo_src(url: &str) -> Option<String> {
    let id = gryt_core::embeds::vimeo(url)?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| format!("{VIMEO}video/{id}?autoplay=1"))
}

fn origin(src: &str) -> &'static str {
    if src.starts_with(VIMEO) { VIMEO } else { YOUTUBE }
}

pub fn playing(key: &str) -> bool {
    STARTED.with_borrow(|s| s.contains(key))
}

pub fn play(key: String) {
    STARTED.with_borrow_mut(|s| s.insert(key));
}

pub fn frame(key: String, src: String) -> AnyElement {
    canvas(|_, _, _| {}, move |bounds, _, window, cx| {
        let visible = window.content_mask().bounds.intersect(&bounds) == bounds;
        let built = LIVE.with_borrow_mut(|live| {
            let Some(l) = live.get_mut(&key) else { return false };
            l.seen = true;
            l.visible_at = visible.then_some(bounds);
            true
        });
        if !built {
            // WebView2 pumps the message loop while it starts, so never build in the middle of a paint.
            window.defer(cx, move |window, _| {
                if LIVE.with_borrow(|live| live.contains_key(&key)) {
                    return;
                }
                let Some(view) = build(&src, window) else {
                    STARTED.with_borrow_mut(|s| s.remove(&key));
                    return window.refresh();
                };
                LIVE.with_borrow_mut(|live| live.insert(key, Live { view, seen: false, visible_at: None, placed: None }));
                window.refresh();
            });
        }
    })
    .size_full()
    .into_any_element()
}

pub fn sweep(covered: bool) -> AnyElement {
    canvas(|_, _, _| {}, move |_, _, _, _| {
        LIVE.with_borrow_mut(|live| {
            live.retain(|key, l| {
                if !std::mem::take(&mut l.seen) {
                    STARTED.with_borrow_mut(|s| s.remove(key));
                    return false;
                }
                let want = l.visible_at.filter(|_| !covered);
                if want != l.placed {
                    if let Some(b) = want {
                        let _ = l.view.set_bounds(rect(b));
                    }
                    let _ = l.view.set_visible(want.is_some());
                    l.placed = want;
                }
                true
            });
        });
    })
    .absolute()
    .size_0()
    .into_any_element()
}

fn build(src: &str, window: &Window) -> Option<WebView> {
    let origin = origin(src);
    let mut headers = HeaderMap::new();
    headers.insert(REFERER, HeaderValue::from_static(origin));
    WebViewBuilder::new()
        .with_url(src)
        .with_headers(headers)
        .with_autoplay(true)
        .with_visible(false)
        .with_navigation_handler(move |url| url.starts_with(origin) || url == "about:blank")
        .with_new_window_req_handler(|url, _| {
            to_browser(&url);
            NewWindowResponse::Deny
        })
        .build_as_child(window)
        .ok()
}

fn to_browser(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "open" }).arg(url).spawn();
    }
}

fn rect(b: Bounds<Pixels>) -> Rect {
    let (x, y) = (f32::from(b.origin.x) as f64, f32::from(b.origin.y) as f64);
    let (w, h) = (f32::from(b.size.width) as f64, f32::from(b.size.height) as f64);
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w, h).into() }
}

#[cfg(test)]
mod tests {
    use super::{embed_src, youtube_src};

    #[test]
    fn only_a_plain_video_id_reaches_the_web_view() {
        assert_eq!(
            youtube_src("https://www.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1")
        );
        assert_eq!(youtube_src("https://youtu.be/a-b_C1").as_deref(), Some("https://www.youtube-nocookie.com/embed/a-b_C1?autoplay=1"));
        assert_eq!(youtube_src("https://www.youtube.com/watch?v=x%22%3E"), None);
        assert_eq!(youtube_src("https://vimeo.com/1"), None);
        assert_eq!(embed_src("https://vimeo.com/76979871").as_deref(), Some("https://player.vimeo.com/video/76979871?autoplay=1"));
        assert_eq!(embed_src("https://player.vimeo.com/video/12").as_deref(), Some("https://player.vimeo.com/video/12?autoplay=1"));
        assert_eq!(embed_src("https://vimeo.com/channels/staffpicks"), None);
    }
}
