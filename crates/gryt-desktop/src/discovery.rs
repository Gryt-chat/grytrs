//! `Discovery`, `useLanDiscovery` and the browse in `electron/lanDiscovery.ts`.
//! The browse is Gryt's raw mDNS one: a socket on 5353 in the multicast
//! group, a `_gryt._tcp` PTR query every 15 seconds, and the replies parsed
//! by `gryt_core::lan_discovery`.

use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::lan_discovery::{self as ld, Found, LanServer};
use std::collections::HashSet;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

struct Browse {
    found: Found,
    /// Keys looked at in the pane, so the rail's count is of new ones only.
    seen: HashSet<String>,
    /// New when the pane opened, or while it was open. Cleared on the next open.
    new_this_visit: HashSet<String>,
    rescan: bool,
    /// The card whose join is out. One at a time, as in Gryt.
    joining: Option<String>,
    /// Whichever card's join failed, and why.
    errors: std::collections::HashMap<String, String>,
}

/// `lanServerMemory.ts`: the device's seen and dismissed lists, under Gryt's own
/// keys, so a server already looked at isn't new again after a restart.
fn memory_path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("lan-servers.json"))
}

fn read_memory() -> serde_json::Map<String, serde_json::Value> {
    memory_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// `read`: a list of strings, anything else in it dropped.
fn remembered(key: &str) -> HashSet<String> {
    read_memory().get(key).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// A full or blocked disk loses the memory, not the pane.
fn remember_seen(seen: &HashSet<String>) {
    let mut all = read_memory();
    let mut keys: Vec<&String> = seen.iter().collect();
    keys.sort();
    all.insert("lanServersSeen".into(), serde_json::json!(keys));
    if let (Some(p), Ok(text)) = (memory_path(), serde_json::to_string(&all)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}

fn browse() -> &'static Mutex<Browse> {
    static B: OnceLock<Mutex<Browse>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(Browse {
            found: Found::default(),
            seen: remembered("lanServersSeen"),
            new_this_visit: HashSet::new(),
            rescan: false,
            joining: None,
            errors: Default::default(),
        }))
}

/// Port 5353 is shared with the OS's own responder and every server on this
/// machine, so it has to be bound with SO_REUSEADDR, which std can't set.
#[cfg(windows)]
fn mdns_socket() -> std::io::Result<UdpSocket> {
    use std::os::windows::io::FromRawSocket;
    #[repr(C)]
    struct SockAddrIn {
        family: u16,
        port: u16,
        addr: u32,
        zero: [u8; 8],
    }
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn socket(af: i32, kind: i32, protocol: i32) -> usize;
        fn setsockopt(s: usize, level: i32, name: i32, value: *const i32, len: i32) -> i32;
        fn bind(s: usize, addr: *const SockAddrIn, len: i32) -> i32;
        fn closesocket(s: usize) -> i32;
    }
    // std starts Winsock on its first socket, and the raw calls need it started.
    drop(UdpSocket::bind("127.0.0.1:0")?);
    let addr = SockAddrIn { family: 2, port: ld::MDNS_PORT.to_be(), addr: 0, zero: [0; 8] };
    let one: i32 = 1;
    // SAFETY: plain Winsock calls on a socket this function owns until it's
    // handed to std, and closed on every path that doesn't hand it over.
    unsafe {
        let s = socket(2, 2, 17);
        if s == usize::MAX {
            return Err(std::io::Error::last_os_error());
        }
        if setsockopt(s, 0xffff, 4, &one, 4) != 0 || bind(s, &addr, std::mem::size_of::<SockAddrIn>() as i32) != 0 {
            let e = std::io::Error::last_os_error();
            closesocket(s);
            return Err(e);
        }
        Ok(UdpSocket::from_raw_socket(s as u64))
    }
}

#[cfg(not(windows))]
fn mdns_socket() -> std::io::Result<UdpSocket> {
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, ld::MDNS_PORT))
}

/// Started once, the first time the pane opens, and left running: Gryt's
/// browse runs for the life of the app too.
pub fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let sock = match mdns_socket() {
            Ok(s) => s,
            Err(e) => return eprintln!("mdns     socket: {e}"),
        };
        let group = Ipv4Addr::from(ld::MDNS_ADDR);
        if let Err(e) = sock.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED) {
            eprintln!("mdns     multicast: {e}");
        }
        let _ = sock.set_multicast_ttl_v4(255);
        let _ = sock.set_multicast_loop_v4(true);
        let _ = sock.set_read_timeout(Some(std::time::Duration::from_millis(500)));
        let query = ld::ptr_query(true);
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(60);
        let mut buf = [0u8; 9000];
        loop {
            let rescan = std::mem::take(&mut browse().lock().expect("browse").rescan);
            if rescan || last.elapsed().as_millis() as u64 >= ld::QUERY_INTERVAL_MS {
                let _ = sock.send_to(&query, (group, ld::MDNS_PORT));
                last = std::time::Instant::now();
            }
            if let Ok((n, from)) = sock.recv_from(&mut buf) {
                let ip = from.ip().to_string();
                let changes = ld::handle_response(&buf[..n], Some(&ip), &mut browse().lock().expect("browse").found);
                if !changes.is_empty() {
                    crate::wake();
                }
            }
        }
    });
}

/// Opening the pane starts a fresh visit.
/// A card's Join. One join at a time across the pane.
pub fn press_join(c: &mut Client, key: &str, host: &str) {
    let mut b = browse().lock().expect("browse");
    if b.joining.is_some() {
        return;
    }
    b.joining = Some(key.to_string());
    b.errors.remove(key);
    drop(b);
    crate::add_server::start_join(c, crate::add_server::Origin::Discovery(key.to_string()), host.to_string(), None, String::new());
}

/// The debug verb's way in: the card named `name`.
pub fn press_join_named(c: &mut Client, name: &str) {
    let found = browse().lock().expect("browse").found.servers().into_iter().find(|s| s.name == name);
    if let Some(s) = found {
        press_join(c, &ld::key(&s), &gryt_core::invites::normalize_host(&ld::addr(&s)));
    }
}

pub fn joined(key: &str, error: Option<String>) {
    let mut b = browse().lock().expect("browse");
    b.joining = None;
    match error {
        Some(e) => b.errors.insert(key.to_string(), e),
        None => b.errors.remove(key),
    };
}

pub fn new_visit() {
    browse().lock().expect("browse").new_this_visit.clear();
}

/// `rescan`: forget what was found and ask again.
pub fn rescan() {
    let mut b = browse().lock().expect("browse");
    b.found = Found::default();
    b.rescan = true;
}

fn undiscovered(view: &Shared, hosts: &[String]) -> (Vec<LanServer>, usize) {
    let _ = view;
    let all = browse().lock().expect("browse").found.servers();
    let total = all.len();
    let left: Vec<LanServer> = all.into_iter().filter(|s| !hosts.contains(&gryt_core::invites::normalize_host(&ld::addr(s)))).collect();
    let hidden = total - left.len();
    (left, hidden)
}

/// `newLanServers`: found, not joined, and not looked at yet.
pub fn new_count(hosts: &[String]) -> usize {
    let b = browse().lock().expect("browse");
    b.found.servers().iter().filter(|s| !b.seen.contains(&ld::key(s)) && !hosts.contains(&gryt_core::invites::normalize_host(&ld::addr(s)))).count()
}

/// The rail's broadcast button, with its count of new servers.
pub fn rail_button(open: bool, hosts: &[String], cx: &mut Context<Client>) -> AnyElement {
    let count = if open { 0 } else { new_count(hosts) };
    div()
        .relative()
        .child(
            ui::icon_button("discovery", ui::Tone::Neutral, ui::Size::XSmall)
                .aria_label(if count > 0 { format!("Servers on your network, {count} new") } else { "Servers on your network".into() })
                // `tone="neutral"`: muted until hovered.
                .child(icons::icon(icons::BROADCAST_FILL, 16.0, t::MUTED))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.toggle_discovery();
                    cx.notify();
                })),
        )
        .children((count > 0).then(|| {
            div()
                .absolute()
                .top(px(-4.0))
                .right(px(-4.0))
                .min_w(px(16.0))
                .h(px(16.0))
                .px(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(rgb(t::ACCENT_9))
                .border_2()
                .border_color(rgb(t::NEUTRAL_1))
                .text_color(rgb(t::ON_ACCENT))
                .text_size(px(10.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(count.to_string())
        }))
        .into_any_element()
}

/// `Discovery`: the pane that takes the server view's place.
pub fn pane(view: &Shared, hosts: &[String], cx: &mut Context<Client>) -> Option<AnyElement> {
    let opened = view.discovery_opened?;
    let (left, hidden) = undiscovered(view, hosts);
    let expired = crate::now_ms() - opened >= ld::EMPTY_AFTER_MS;
    {
        // Arriving is the look the rail's count is measured against, and a
        // server that turns up while it's open counts as seen too.
        let mut b = browse().lock().expect("browse");
        let mut grew = false;
        for s in &left {
            if b.seen.insert(ld::key(s)) {
                b.new_this_visit.insert(ld::key(s));
                grew = true;
            }
        }
        // `rememberLanServersSeen` accumulates: one that drops off the network and comes back isn't new.
        if grew {
            remember_seen(&b.seen);
        }
    }
    let fresh = browse().lock().expect("browse").new_this_visit.clone();
    let muted = |s: String| div().text_color(rgb(t::MUTED)).child(s);
    let mut pane = div()
        .id("discovery")
        .flex()
        .flex_col()
        .flex_grow(1.0)
        .min_w_0()
        .gap_4()
        .p_6()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(icons::icon(icons::BROADCAST_FILL, 20.0, t::TEXT))
                .child(div().text_size(px(20.0)).line_height(px(28.0)).child(ld::TITLE))
                .child(
                    ui::icon_button("discovery-again", ui::Tone::Neutral, ui::Size::XSmall)
                        .aria_label("Look again")
                        .ml_auto()
                        .child(icons::icon(icons::ARROWS_CLOCKWISE_BOLD, 14.0, t::TEXT))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            rescan();
                            this.shared.lock().expect("ui state").discovery_opened = Some(crate::now_ms());
                            cx.notify();
                        })),
                ),
        )
        .child(muted(ld::INTRO.into()))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)));
    if left.is_empty() && !expired {
        pane = pane.child(div().flex().items_center().gap_2().child(ui::spinner("discovery-search", 16.0)).child(muted(ld::SEARCHING.into())));
    }
    if left.is_empty() && expired {
        pane = pane.child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(muted(ld::nothing_new(hidden)))
                .child(muted(ld::STILL_LOOKING.into()))
                .child(ui::button("discovery-add", ui::Tone::Neutral, ui::Size::Small).mt_2().child(ld::ADD_SERVER).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.shared.lock().expect("ui state").discovery_opened = None;
                        crate::add_server::open(this, window, cx);
                        cx.notify();
                    }),
                )),
        );
    }
    // `repeat(auto-fill, minmax(280px, 1fr))` as a wrap of 280px-based cards.
    pane = pane.child(div().flex().flex_wrap().gap_3().children(left.iter().enumerate().map(|(i, s)| card(i, s, fresh.contains(&ld::key(s)), cx))));
    Some(pane.into_any_element())
}

fn card(i: usize, s: &LanServer, new: bool, cx: &mut Context<Client>) -> AnyElement {
    let addr = ld::addr(s);
    let host = gryt_core::invites::normalize_host(&addr);
    let join = host.clone();
    let key = ld::key(s);
    let (busy, this_one, error) = {
        let b = browse().lock().expect("browse");
        (b.joining.is_some(), b.joining.as_deref() == Some(key.as_str()), b.errors.get(&key).cloned())
    };
    let picture = crate::images::cache()
        .get(&format!("http://{host}/icon"))
        .unwrap_or_else(|| crate::owls::for_server(if s.name.is_empty() { &host } else { &s.name }));
    ui::surface(false)
        .flex_grow(1.0)
        .flex_basis(px(280.0))
        .min_w(px(280.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(gpui::img(picture).flex_none().size(px(40.0)).rounded(px(t::radius_md())))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).overflow_hidden().text_ellipsis().whitespace_nowrap().child(s.name.clone()))
                                .children(new.then(|| {
                                    // `Chip tone="primary"`.
                                    div()
                                        .flex_none()
                                        .px_3()
                                        .py_1()
                                        .rounded_full()
                                        .border_1()
                                        .border_color(rgb(t::ACCENT_6))
                                        .bg(rgb(t::ACCENT_3))
                                        .text_size(px(t::TEXT_XS))
                                        .font_family(t::font_body_medium())
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(t::ACCENT_11))
                                        .child("New")
                                })),
                        )
                        .child(div().text_color(rgb(t::MUTED)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(addr)),
                )
                .child(
                    div().ml_auto().flex_none().child(
                        ui::button(("discovery-join", i), ui::Tone::Primary, ui::Size::XSmall)
                            .when(this_one, |b| b.child(ui::spinner("discovery-joining", 12.0)))
                            .child(if this_one { ld::JOINING } else { ld::JOIN })
                            .when(busy, |b| b.opacity(0.5))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    press_join(this, &key, &join);
                                    cx.notify();
                                }),
                            ),
                    ),
                ),
        )
        .children(error.map(|e| {
            // An invite can't be typed here, so a refusal for want of one
            // offers the dialog that takes it.
            let wants_invite = e.to_lowercase().contains("invite");
            crate::pairing::alert(
                crate::pairing::Severity::Error,
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(div().flex_none().pt(px(3.0)).child(icons::icon(icons::WARNING_FILL, 14.0, t::DANGER_11)))
                    .child(div().min_w_0().child(e))
                    .when(wants_invite, |d| {
                        d.child(ui::button(("discovery-use-invite", i), ui::Tone::Ghost, ui::Size::XSmall).child(ld::USE_INVITE).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                crate::add_server::open(this, window, cx);
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .mt_3()
        }))
        .into_any_element()
}
