use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::lan_discovery::{self as ld, LanServer};
use gryt_session::lan_scan::LanScan;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

static SCAN: OnceLock<Option<LanScan>> = OnceLock::new();

struct Browse {
    joining: Option<String>,
    errors: std::collections::HashMap<String, String>,
}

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

fn remembered(key: &str) -> HashSet<String> {
    read_memory().get(key).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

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
            joining: None,
            errors: Default::default(),
        }))
}

fn scan() -> Option<&'static LanScan> {
    SCAN.get().and_then(Option::as_ref)
}

pub fn start() {
    SCAN.get_or_init(|| LanScan::start(remembered("lanServersSeen"), |_| crate::wake()).map_err(|e| eprintln!("mdns     {e}")).ok());
}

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

pub fn press_join_named(c: &mut Client, name: &str) {
    let found = scan().and_then(|s| s.servers().into_iter().find(|s| s.name == name));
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
    if let Some(s) = scan() {
        s.new_visit();
    }
}

pub fn rescan() {
    if let Some(s) = scan() {
        s.rescan();
    }
}

fn undiscovered(view: &Shared, hosts: &[String]) -> (Vec<LanServer>, usize) {
    let _ = view;
    let all = scan().map(LanScan::servers).unwrap_or_default();
    let total = all.len();
    let left: Vec<LanServer> = all.into_iter().filter(|s| !hosts.contains(&gryt_core::invites::normalize_host(&ld::addr(s)))).collect();
    let hidden = total - left.len();
    (left, hidden)
}

pub fn new_count(hosts: &[String]) -> usize {
    let Some(scan) = scan() else { return 0 };
    scan.servers().iter().filter(|s| !scan.is_seen(&ld::key(s)) && !hosts.contains(&gryt_core::invites::normalize_host(&ld::addr(s)))).count()
}

pub fn rail_button(open: bool, hosts: &[String], cx: &mut Context<Client>) -> AnyElement {
    let count = if open { 0 } else { new_count(hosts) };
    div()
        .relative()
        .child(
            ui::icon_button("discovery", ui::Tone::Neutral, ui::Size::XSmall)
                .aria_label(if count > 0 { format!("Servers on your network, {count} new") } else { "Servers on your network".into() })
                .child(icons::icon(icons::BROADCAST_FILL, 16.0, t::MUTED))
                .on_hover(|over, _, _| crate::rail_hover::point(crate::rail_hover::Target::Tip("Servers on your network"), *over))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.toggle_discovery();
                    cx.notify();
                })),
        )
        .child(crate::rail_hover::anchor(&crate::rail_hover::Target::Tip("Servers on your network")))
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

pub fn pane(view: &Shared, hosts: &[String], cx: &mut Context<Client>) -> Option<AnyElement> {
    let opened = view.discovery_opened?;
    let (left, hidden) = undiscovered(view, hosts);
    let expired = crate::now_ms() - opened >= ld::EMPTY_AFTER_MS;
    if let Some(seen) = scan().and_then(|s| s.show(&left)) {
        remember_seen(&seen);
    }
    let fresh = scan().map(LanScan::fresh).unwrap_or_default();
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
    let width = crate::probe::bounds("discovery-grid").map_or(ld::CARD_MIN, |b| ld::card_width(f32::from(b.size.width)));
    pane = pane.child(
        div()
            .relative()
            .flex()
            .flex_wrap()
            .gap(px(ld::CARD_GAP))
            .child(crate::probe::probe("discovery-grid"))
            .children(left.iter().enumerate().map(|(i, s)| card(i, s, fresh.contains(&ld::key(s)), width, cx))),
    );
    Some(pane.into_any_element())
}

fn card(i: usize, s: &LanServer, new: bool, width: f32, cx: &mut Context<Client>) -> AnyElement {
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
        .w(px(width))
        .flex_none()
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
                            .when(busy, ui::off)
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
