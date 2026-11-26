//! `MyServersSettings` with a server bundled, and `EmbeddedServerLogs` inside each card.

use crate::embedded_server::{self as es, Source, State, Status};
use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::embedded_config::LogLevel;
use gryt_core::hosted_servers as h;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

/// One card's log pane: open or shut, its filters, and how many lines it last showed.
struct Pane {
    open: bool,
    source: Option<Source>,
    level: LogLevel,
    seen: usize,
}

static PANES: Mutex<Option<HashMap<String, Pane>>> = Mutex::new(None);

thread_local! {
    static SCROLLS: RefCell<HashMap<String, gpui::ScrollHandle>> = RefCell::new(HashMap::new());
}

fn pane<R>(id: &str, f: impl FnOnce(&mut Pane) -> R) -> R {
    let mut all = PANES.lock().expect("log panes");
    f(all.get_or_insert_with(HashMap::new).entry(id.to_string()).or_insert(Pane { open: false, source: None, level: LogLevel::Info, seen: 0 }))
}

fn scroll_of(id: &str) -> gpui::ScrollHandle {
    SCROLLS.with(|s| s.borrow_mut().entry(id.to_string()).or_insert_with(gpui::ScrollHandle::new).clone())
}

/// The debug socket's `hosting pane <id> open|shut | source <s> | level <l>`.
pub fn debug(id: &str, what: &str, value: &str) {
    pane(id, |p| match what {
        "open" => p.open = true,
        "shut" => p.open = false,
        "source" => p.source = source_of(value),
        "level" => p.level = level_of(value),
        _ => {}
    });
    crate::wake();
}

fn source_of(v: &str) -> Option<Source> {
    match v {
        "server" => Some(Source::Server),
        "sfu" => Some(Source::Sfu),
        "worker" => Some(Source::Worker),
        _ => None,
    }
}

fn level_of(v: &str) -> LogLevel {
    match v {
        "debug" => LogLevel::Debug,
        "warn" => LogLevel::Warn,
        "error" => LogLevel::Error,
        _ => LogLevel::Info,
    }
}

/// `Chip` with Gryt's `tone="neutral"`. Gryt also passes `color`, which Chip ignores.
fn chip(text: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .px_3()
        .py_1()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(text)
}

fn code(text: String) -> gpui::Div {
    div().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text)
}

fn open_add_dialog(c: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    c.shared.lock().expect("ui state").user_settings = None;
    crate::add_server::open(c, window, cx);
}

/// The page: what these are, a card each, and a way to host another.
pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let servers = es::states();
    let lan_ip = gryt_core::embedded_config::lan_ip();
    let mut list = div().flex().flex_col().gap_3().child(div().text_size(px(t::TEXT_XS)).child(h::MY_SERVERS_INTRO));
    let host_button = |id: &'static str, icon: &'static str, size: f32, label: &'static str, cx: &mut Context<Client>| {
        ui::button(id, ui::Tone::Primary, ui::Size::Small)
            .child(icons::icon(icon, size, t::ON_ACCENT))
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                open_add_dialog(this, window, cx);
                cx.notify();
            }))
    };
    if servers.is_empty() {
        list = list.child(
            div().flex().flex_col().gap_3().items_start().child(div().text_size(px(t::TEXT_SM)).child(h::NONE_YET)).child(host_button("host-a-server", icons::HARD_DRIVES_FILL, 16.0, h::HOST_A_SERVER, cx)),
        );
    } else {
        for s in &servers {
            list = list.child(card(s, &lan_ip, cx));
        }
        list = list.child(div().flex().child(host_button("host-another", icons::PLUS_BOLD, 14.0, h::HOST_ANOTHER, cx)));
    }
    crate::user_settings::container().child(crate::user_settings::heading(gryt_core::user_settings::MY_SERVERS_TITLE)).child(list).into_any_element()
}

/// `HostedServerCard`.
// shortcut: no Delete, advertised addresses or ports panel yet; each is its own follow-up.
fn card(s: &State, lan_ip: &str, cx: &mut Context<Client>) -> AnyElement {
    let id = s.id.clone();
    let up = matches!(s.status, Status::Running | Status::Starting);
    let label = match s.status {
        Status::Running => h::RUNNING,
        Status::Starting => h::STARTING,
        _ => h::STOPPED,
    };
    let name = s.config.server_name.clone();
    let port = s.config.server_port;
    let mut addresses = div().flex().flex_col().gap_1().child(code(format!("127.0.0.1:{port}")));
    if s.config.lan_discoverable {
        addresses = addresses.child(div().flex().gap_1().text_size(px(t::TEXT_XS)).child(h::ON_YOUR_NETWORK).child(code(format!("{lan_ip}:{port}"))));
    }
    let toggle = {
        let id = id.clone();
        ui::button(gpui::SharedString::from(format!("hosted-run-{id}")), ui::Tone::Primary, ui::Size::Small)
            .child(icons::icon(if up { icons::STOP_FILL } else { icons::PLAY_FILL }, 16.0, t::ON_ACCENT))
            .child(if up { h::STOP } else { h::START })
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                let id = id.clone();
                if up {
                    es::stop(&id);
                } else {
                    std::thread::spawn(move || es::start(&id));
                }
            })
    };
    let url = s.server_url();
    let open = ui::button(gpui::SharedString::from(format!("hosted-open-{id}")), ui::Tone::Primary, ui::Size::Small)
        .child(h::OPEN)
        .when(s.status != Status::Running, |b| b.opacity(0.5))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            if es::states().iter().any(|x| x.server_url() == url && x.status == Status::Running) {
                this.shared.lock().expect("ui state").user_settings = None;
                this.add_server(&gryt_core::invites::normalize_host(&url), None);
            }
            cx.notify();
        }));
    let auto = es::auto_start(&id);
    let auto_id = id.clone();
    let mut body = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(gpui::img(crate::owls::for_server(&name)).size(px(40.0)).flex_none().rounded_full())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(div().flex().items_center().gap_2().child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).truncate().child(name)).child(chip(label)))
                        .child(addresses),
                )
                .child(div().flex().gap_2().items_center().ml_auto().child(toggle).child(open)),
        )
        .child(
            div()
                .id(gpui::SharedString::from(format!("hosted-auto-{id}")))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .child(crate::bug_report::checkbox(auto))
                .child(div().text_size(px(t::TEXT_XS)).child(h::AUTO_START))
                .on_mouse_down(MouseButton::Left, move |_, _, _| es::set_auto_start(&auto_id, !auto)),
        )
        .child(logs_accordion(&id, cx));
    if let (Status::Error, Some(error)) = (s.status, s.error.clone()) {
        let id = id.clone();
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(crate::pairing::alert(crate::pairing::Severity::Error, div().flex().items_start().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::DANGER_11)).child(error)))
                .child(
                    div().flex().justify_end().child(
                        ui::button(gpui::SharedString::from(format!("hosted-dismiss-{id}")), ui::Tone::Ghost, ui::Size::XSmall)
                            .child(icons::icon(icons::X_REGULAR, 14.0, t::MUTED))
                            .child(h::DISMISS)
                            .on_mouse_down(MouseButton::Left, move |_, _, _| es::dismiss_error(&id)),
                    ),
                ),
        );
    }
    ui::surface(false).p_4().child(body).into_any_element()
}

/// `Accordion` with one item, Server logs. The pane is only built while it's open.
fn logs_accordion(id: &str, cx: &mut Context<Client>) -> AnyElement {
    let open = pane(id, |p| p.open);
    let flip = id.to_string();
    let trigger = div()
        .id(gpui::SharedString::from(format!("hosted-logs-{id}")))
        .flex()
        .w_full()
        .cursor_pointer()
        .items_center()
        .justify_between()
        .gap_3()
        .rounded(px(t::radius_lg()))
        .px_3()
        .py(px(10.0))
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .hover(|s| s.bg(rgb(t::SURFACE_RAISED)))
        .child(h::SERVER_LOGS)
        .child(
            gpui::svg()
                .path(icons::CARET_DOWN_REGULAR)
                .size(px(16.0))
                .flex_none()
                .text_color(rgb(t::TEXT))
                .with_transformation(gpui::Transformation::rotate(gpui::percentage(if open { 0.5 } else { 0.0 }))),
        )
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            pane(&flip, |p| p.open = !p.open);
            cx.notify();
        }));
    div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .p_2()
        .child(trigger)
        .children(open.then(|| div().px_3().pt_1().pb_3().child(logs(id, cx))))
        .into_any_element()
}

/// `EmbeddedServerLogs`: this server's lines and the shared SFU's, filtered, following the tail.
fn logs(id: &str, cx: &mut Context<Client>) -> AnyElement {
    let all = es::logs(id);
    let (source, level) = pane(id, |p| (p.source, p.level));
    let scroll = scroll_of(id);
    let visible = es::visible(&all, source, level);
    let at_bottom = scroll.max_offset().y - (-scroll.offset().y) < px(24.0);
    let grew = pane(id, |p| std::mem::replace(&mut p.seen, visible.len()) != visible.len());
    if grew && at_bottom {
        scroll.scroll_to_bottom();
    }
    let mut sources = ui::tab_list();
    for (key, label) in h::LOG_SOURCES {
        let id2 = id.to_string();
        sources = sources.child(ui::tab(gpui::SharedString::from(format!("log-source-{key}-{id}")), label, source_of(key) == source).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            pane(&id2, |p| p.source = source_of(key));
            cx.notify();
        })));
    }
    let mut levels = ui::tab_list();
    for (key, label) in h::LOG_LEVELS {
        let id2 = id.to_string();
        levels = levels.child(ui::tab(gpui::SharedString::from(format!("log-level-{key}-{id}")), label, level_of(key) == level).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            pane(&id2, |p| p.level = level_of(key));
            cx.notify();
        })));
    }
    let clear_id = id.to_string();
    let clear = ui::button(gpui::SharedString::from(format!("log-clear-{id}")), ui::Tone::Neutral, ui::Size::XSmall)
        .child(icons::icon(icons::TRASH_SIMPLE_FILL, 14.0, t::TEXT))
        .child(h::CLEAR)
        .on_mouse_down(MouseButton::Left, move |_, _, _| es::clear_logs(&clear_id));
    let mut lines = div()
        .id(gpui::SharedString::from(format!("log-lines-{id}")))
        .h(px(320.0))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .rounded(px(t::radius_md()))
        .py(px(8.0))
        .px(px(10.0))
        .font_family(t::font_mono())
        .text_size(px(11.0))
        .line_height(px(11.0 * 1.55));
    if visible.is_empty() {
        let text = if all.is_empty() { h::LOGS_EMPTY } else { h::LOGS_FILTERED };
        lines = lines.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text));
    }
    for l in visible {
        let source = match l.source {
            Source::Server => "server",
            Source::Sfu => "sfu",
            Source::Worker => "worker",
        };
        let ink = match l.level {
            LogLevel::Error => t::DANGER_11,
            LogLevel::Warn => t::WARNING_11,
            _ => t::NEUTRAL_12,
        };
        lines = lines.child(div().flex().gap_2().items_start().child(chip(h::source_label(source)).min_w(px(62.0))).child(div().flex_1().min_w_0().text_color(rgb(ink)).child(l.text)));
    }
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().flex_wrap().items_center().gap_3().child(sources).child(levels).child(clear))
        .child(lines)
        .into_any_element()
}
