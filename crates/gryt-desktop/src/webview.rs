use std::cell::RefCell;
use std::rc::Rc;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

use gpui::{canvas, prelude::*, AnyElement, Bounds, Pixels};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, Rect, WebView, WebViewBuilder};

pub use gryt_core::embeds::Player;
use gryt_core::embeds::XEvent;

#[cfg(target_os = "linux")]
static BUILD_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NOT_FOUND: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
static SIZES: LazyLock<Mutex<HashMap<String, (u32, u32)>>> = LazyLock::new(Default::default);

const X_ORIGIN: &str = "https://platform.twitter.com";
// A scrollbar inside a player's frame steals width; X then reports itself 15px narrower, again and again.
const UNSCROLL: &str = "if (window.top !== window) addEventListener('DOMContentLoaded', () => { const s = document.createElement('style'); s.textContent = '*{scrollbar-width:none!important}'; document.head.append(s); });";
const X_FORWARD: &str = "if (window.top === window) window.addEventListener('message', (e) => { if (e.origin === 'https://platform.twitter.com') window.ipc.postMessage(typeof e.data === 'string' ? e.data : JSON.stringify(e.data)); });";

struct Live {
    view: Rc<WebView>,
    seen: bool,
    visible_at: Option<Bounds<Pixels>>,
    placed: Option<Bounds<Pixels>>,
}

thread_local! {
    static STARTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static LIVE: RefCell<HashMap<String, Live>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<Vec<Op>> = const { RefCell::new(Vec::new()) };
}

// WebView2 pumps messages on start/move/show/close; mid-paint that re-enters GPUI and panics.
enum Op {
    Build(String, Player, wry::raw_window_handle::RawWindowHandle),
    Place(Rc<WebView>, Option<Bounds<Pixels>>),
    Close(Rc<WebView>),
}

struct Parent(wry::raw_window_handle::RawWindowHandle);

impl wry::raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<wry::raw_window_handle::WindowHandle<'_>, wry::raw_window_handle::HandleError> {
        Ok(unsafe { wry::raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}

fn queue(op: Op, cx: &mut gpui::App) {
    let first = PENDING.with_borrow_mut(|p| {
        p.push(op);
        p.len() == 1
    });
    if first {
        cx.spawn(async move |cx| {
            for op in PENDING.with_borrow_mut(std::mem::take) {
                match op {
                    Op::Build(key, player, parent) => {
                        if LIVE.with_borrow(|live| live.contains_key(&key)) {
                            continue;
                        }
                        match build(&key, &player, &Parent(parent)) {
                            Some(view) => {
                                LIVE.with_borrow_mut(|live| live.insert(key, Live { view: Rc::new(view), seen: false, visible_at: None, placed: None }));
                                #[cfg(target_os = "linux")]
                                let _ = cx.update(pump);
                            }
                            None => {
                                #[cfg(target_os = "linux")]
                                BUILD_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                                STARTED.with_borrow_mut(|s| s.remove(&key));
                            }
                        }
                    }
                    Op::Place(view, at) => {
                        if let Some(b) = at {
                            let _ = view.set_bounds(rect(b));
                        }
                        let _ = view.set_visible(at.is_some());
                    }
                    Op::Close(view) => drop(view),
                }
            }
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }
}

#[cfg(target_os = "linux")]
fn gtk_ready() -> bool {
    use gtk::prelude::*;
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    gtk::init().is_ok() && gtk::gdk::Display::default().is_some_and(|display| display.type_().name() == "GdkX11Display")
}

#[cfg(target_os = "linux")]
fn pump(cx: &mut gpui::App) {
    thread_local!(static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if RUNNING.with(|running| running.replace(true)) { return; }
    cx.spawn(async move |cx| {
        loop {
            for _ in 0..32 {
                if !gtk::events_pending() { break; }
                gtk::main_iteration_do(false);
            }
            if LIVE.with_borrow(|live| live.is_empty()) { break; }
            cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
        }
        RUNNING.with(|running| running.set(false));
    }).detach();
}

pub fn supported() -> bool {
    #[cfg(target_os = "linux")]
    if BUILD_FAILED.load(std::sync::atomic::Ordering::Relaxed) { return false; }
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        #[cfg(target_os = "linux")]
        if !gtk_ready() { return false; }
        wry::webview_version().is_ok()
    })
}

pub fn player(url: &str, large: bool) -> Option<Player> {
    gryt_core::embeds::player(url, crate::theme::is_light(), large)
}

pub fn size(key: &str, player: &Player) -> (u32, u32) {
    SIZES.lock().expect("embed sizes").get(key).copied().unwrap_or((player.width, player.height))
}

pub fn not_found(key: &str) -> bool {
    NOT_FOUND.lock().expect("embed not found").contains(key)
}

pub fn playing(key: &str) -> bool {
    STARTED.with_borrow(|s| s.contains(key))
}

pub fn play(key: String) {
    STARTED.with_borrow_mut(|s| s.insert(key));
}

pub fn frame(key: String, player: Player) -> AnyElement {
    canvas(|_, _, _| {}, move |bounds, _, window, cx| {
        let visible = window.content_mask().bounds.intersect(&bounds) == bounds;
        let built = LIVE.with_borrow_mut(|live| {
            let Some(l) = live.get_mut(&key) else { return false };
            l.seen = true;
            l.visible_at = visible.then_some(bounds);
            true
        });
        let queued = PENDING.with_borrow(|p| p.iter().any(|op| matches!(op, Op::Build(k, ..) if *k == key)));
        if !built && !queued {
            if let Ok(parent) = wry::raw_window_handle::HasWindowHandle::window_handle(window) {
                let parent = parent.as_raw();
                #[cfg(target_os = "linux")]
                let parent = match parent {
                    wry::raw_window_handle::RawWindowHandle::Xcb(x) => {
                        let handle = wry::raw_window_handle::XlibWindowHandle::new(x.window.get().into());
                        wry::raw_window_handle::RawWindowHandle::Xlib(handle)
                    }
                    wry::raw_window_handle::RawWindowHandle::Xlib(_) => parent,
                    _ => return,
                };
                queue(Op::Build(key.clone(), player.clone(), parent), cx);
            }
        }
    })
    .size_full()
    .into_any_element()
}

pub fn sweep(covered: bool) -> AnyElement {
    canvas(|_, _, _| {}, move |_, _, _, cx| {
        let mut ops = Vec::new();
        LIVE.with_borrow_mut(|live| {
            live.retain(|key, l| {
                if !std::mem::take(&mut l.seen) {
                    STARTED.with_borrow_mut(|s| s.remove(key));
                    ops.push(Op::Close(l.view.clone()));
                    return false;
                }
                let want = l.visible_at.filter(|_| !covered);
                if want != l.placed {
                    ops.push(Op::Place(l.view.clone(), want));
                    l.placed = want;
                }
                true
            });
        });
        for op in ops {
            queue(op, cx);
        }
    })
    .absolute()
    .size_0()
    .into_any_element()
}

fn origin_of(src: &str) -> String {
    let rest = src.strip_prefix("https://").unwrap_or(src);
    format!("https://{}/", rest.split('/').next().unwrap_or(""))
}

// Players pick what to serve from this, so ours keeps WebView2's own Chromium text and adds Gryt's name.
#[cfg(target_os = "windows")]
fn user_agent() -> Option<String> {
    let v = wry::webview_version().ok()?;
    Some(format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v} Safari/537.36 Edg/{v} GrytChat/{}",
        env!("CARGO_PKG_VERSION")
    ))
}

#[cfg(not(target_os = "windows"))]
fn user_agent() -> Option<String> {
    None
}

fn build(key: &str, player: &Player, window: &impl wry::raw_window_handle::HasWindowHandle) -> Option<WebView> {
    let origin = origin_of(&player.src);
    let local = page::origin();
    let (r, g, b) = page::background();
    let mut builder = WebViewBuilder::new()
        .with_autoplay(true)
        .with_visible(false)
        .with_incognito(true)
        .with_background_color((r, g, b, 255))
        .with_url(page::serve(&player.src)?)
        .with_initialization_script_for_main_only(UNSCROLL, false);
    if let Some(agent) = user_agent() {
        builder = builder.with_user_agent(&agent);
    }
    if player.src.starts_with(X_ORIGIN) {
        let key = key.to_string();
        builder = builder.with_initialization_script(X_FORWARD).with_ipc_handler(move |request| {
            match gryt_core::embeds::x_event(request.body()) {
                Some(XEvent::Resize(w, h)) => {
                    let mut sizes = SIZES.lock().expect("embed sizes");
                    let size = sizes.entry(key.clone()).or_insert((w, h));
                    *size = (size.0.max(w), h);
                }
                Some(XEvent::NoResults) => {
                    NOT_FOUND.lock().expect("embed not found").insert(key.clone());
                }
                None => return,
            }
            crate::wake();
        });
    }
    builder
        .with_navigation_handler(move |url| url.starts_with(&origin) || local.as_deref().is_some_and(|l| url.starts_with(l)) || url == "about:blank")
        .with_new_window_req_handler(|url, _| {
            to_browser(&url);
            NewWindowResponse::Deny
        })
        .build_as_child(window)
        .ok()
}

// Twitch only plays inside a page whose host it was told in `parent`, and X's widget posts its height to the page around it.
mod page {
    use std::collections::{hash_map::DefaultHasher, HashMap};
    use std::hash::{Hash, Hasher};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{LazyLock, Mutex, OnceLock};

    static PAGES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

    fn port() -> Option<u16> {
        static PORT: OnceLock<Option<u16>> = OnceLock::new();
        *PORT.get_or_init(|| {
            let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
            let port = listener.local_addr().ok()?.port();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    std::thread::spawn(move || answer(stream));
                }
            });
            Some(port)
        })
    }

    pub fn origin() -> Option<String> {
        port().map(|p| format!("http://{}:{p}/", gryt_core::embeds::PAGE_HOST))
    }

    pub fn serve(src: &str) -> Option<String> {
        let mut hasher = DefaultHasher::new();
        src.hash(&mut hasher);
        let path = format!("p{:x}", hasher.finish());
        PAGES.lock().expect("embed pages").insert(format!("/{path}"), html(src));
        origin().map(|o| format!("{o}{path}"))
    }

    pub fn background() -> (u8, u8, u8) {
        let c = u32::from_str_radix(&crate::theme::hex(crate::theme::NEUTRAL_3)[1..], 16).unwrap_or(crate::theme::NEUTRAL_3);
        ((c >> 16) as u8, (c >> 8) as u8, c as u8)
    }

    // Players are framed in our own page so YouTube sees a referrer, and so their corners round onto the chat's colour.
    pub fn html(src: &str) -> String {
        let src = src.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
        let (r, g, b) = background();
        let radius = crate::theme::radius_md();
        format!(
            "<!doctype html><meta name=referrer content=strict-origin-when-cross-origin><style>html,body{{margin:0;height:100%;overflow:hidden;background:rgb({r},{g},{b})}}iframe{{display:block;border:0;width:100%;height:100%;border-radius:{radius}px;overflow:hidden}}</style><iframe src=\"{src}\" allow=\"autoplay; fullscreen; encrypted-media; clipboard-write; picture-in-picture\" allowfullscreen></iframe>"
        )
    }

    fn answer(mut stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut head = [0u8; 2048];
        let n = stream.read(&mut head).unwrap_or(0);
        let line = String::from_utf8_lossy(&head[..n]);
        let path = line.split_whitespace().nth(1).unwrap_or("");
        let body = PAGES.lock().expect("embed pages").get(path).cloned();
        let reply = match body {
            Some(body) => format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}", body.len()),
            None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
        };
        let _ = stream.write_all(reply.as_bytes());
    }
}

fn to_browser(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else if cfg!(target_os = "linux") { "xdg-open" } else { "open" }).arg(url).spawn();
    }
}

fn rect(b: Bounds<Pixels>) -> Rect {
    let (x, y) = (f32::from(b.origin.x) as f64, f32::from(b.origin.y) as f64);
    let (w, h) = (f32::from(b.size.width) as f64, f32::from(b.size.height) as f64);
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w, h).into() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wrapper_page_escapes_the_src_it_frames() {
        let html = super::page::html("https://player.twitch.tv/?channel=a&parent=localhost\"><script>");
        assert!(html.contains("&amp;parent=localhost&quot;>&lt;script>"));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn an_origin_is_the_scheme_and_host_of_the_src() {
        assert_eq!(super::origin_of("https://player.vimeo.com/video/1?autoplay=1"), "https://player.vimeo.com/");
    }
}
