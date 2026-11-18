//! `SearchPanel.tsx`: messages and file names on this server, with filters as chips. A 380px
//! `--gryt-neutral-3` card whose header is the search field itself, a Messages/Files pair while
//! searching, and the hits grouped by day as cards. `useMessageSearch` is the requests: both tabs
//! asked 250ms after the box stops changing, and a reply to anything but the latest one dropped.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use gryt_core::protocol::{SearchHit, SearchKind, SearchRequest, SearchResults};
use gryt_core::session::Command;

use crate::composer::Composer;
use crate::icons;
use crate::theme::{self as t, rgb};
use crate::{ui, Client, Panel, Shared};

const PANEL_WIDTH: f32 = 380.0;
const DEBOUNCE: Duration = Duration::from_millis(250);
const PAGE: u32 = 25;

/// `SEARCH_FILTER_KEYS` with `FILTER_HINTS`.
const HINTS: [(&str, &str); 5] = [("from", "a person"), ("in", "a channel"), ("has", "image, link or file"), ("before", "a date"), ("after", "a date")];

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub key: &'static str,
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct Tab {
    pub items: Vec<SearchHit>,
    pub total: usize,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub filters: Vec<Chip>,
    pub tab: SearchKind,
    pub tabs: [Tab; 2],
    latest: [Option<String>; 2],
    /// What was last asked for, so the same box isn't asked twice.
    sent: Option<String>,
    pub opened: Option<String>,
}

fn slot(kind: SearchKind) -> usize {
    match kind {
        SearchKind::Messages => 0,
        SearchKind::Files => 1,
    }
}

/// The panel opening: a fresh state, scoped to the channel whose header opened it (`startIn`).
pub fn start(st: &mut Shared) {
    let start_in = st.open.clone().and_then(|id| st.channels.iter().find(|c| c.id == id && c.kind == "text").map(|c| Chip { key: "in", value: c.id.clone(), label: format!("#{}", c.name) }));
    st.search = State { filters: start_in.into_iter().collect(), ..Default::default() };
}

/// A page of hits, kept only if it answers the latest request for its tab.
pub fn results(st: &mut Shared, r: SearchResults) {
    let kind = if r.kind.as_deref() == Some("files") { SearchKind::Files } else { SearchKind::Messages };
    let i = slot(kind);
    if r.request_id.is_none() || r.request_id != st.search.latest[i] {
        return;
    }
    st.search.latest[i] = None;
    st.search.tabs[i] = Tab { items: r.items, total: r.total, loading: false, error: r.error };
}

static PENDING: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn request(query: &str, filters: &[Chip], kind: SearchKind) -> SearchRequest {
    let mut r = SearchRequest { query: query.to_string(), kind, limit: PAGE, ..Default::default() };
    for f in filters {
        let v = Some(f.value.clone());
        match f.key {
            "from" => r.sender_server_id = v,
            "in" => r.conversation_id = v,
            "has" => r.has = v,
            "before" => r.before = v,
            _ => r.after = v,
        }
    }
    r
}

/// `useMessageSearch`'s debounce: ask both tabs once the box has stood still for 250ms.
fn ask_when_still(this: &Client, query: &str, filters: &[Chip]) {
    let key = format!("{}\u{1}{:?}", query.trim(), filters);
    let nothing = query.trim().is_empty() && filters.is_empty();
    let mut st = this.shared.lock().expect("ui state");
    if st.search.sent.as_deref() == Some(key.as_str()) {
        return;
    }
    if nothing {
        st.search.sent = Some(key);
        st.search.latest = [None, None];
        st.search.tabs = Default::default();
        return;
    }
    let mut pending = PENDING.lock().unwrap();
    match pending.as_ref() {
        Some((k, since)) if *k == key && since.elapsed() >= DEBOUNCE => {
            *pending = None;
            st.search.sent = Some(key);
            for kind in [SearchKind::Messages, SearchKind::Files] {
                let id = format!("{}-{}", kind.as_str(), NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
                st.search.latest[slot(kind)] = Some(id.clone());
                let _ = this.commands.send(Command::Search(SearchRequest { request_id: Some(id), ..request(query, filters, kind) }));
            }
        }
        Some((k, _)) if *k == key => {}
        _ => {
            *pending = Some((key, Instant::now()));
            for tab in &mut st.search.tabs {
                tab.loading = true;
            }
            std::thread::spawn(|| {
                std::thread::sleep(DEBOUNCE + Duration::from_millis(10));
                crate::wake();
            });
        }
    }
}

fn muted() -> u32 {
    t::NEUTRAL_11
}

fn chip(f: &Chip, cx: &mut Context<Client>) -> AnyElement {
    let key = f.key;
    div()
        .flex()
        .items_center()
        .gap_1()
        .flex_none()
        .pl(px(6.0))
        .pr(px(2.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .bg(rgb(t::ACCENT_5))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::NEUTRAL_12))
        .whitespace_nowrap()
        .child(div().text_color(rgb(t::ACCENT_11)).child(format!("{key}:")))
        .child(f.label.clone())
        .child(
            div()
                .id(gpui::SharedString::from(format!("search-chip-x-{key}")))
                .flex()
                .p(px(2.0))
                .cursor_pointer()
                .child(icons::icon(icons::X_BOLD, 10.0, t::ACCENT_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").search.filters.retain(|c| c.key != key);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn header(view: &Shared, searching: bool, field: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.search;
    let tabs = searching.then(|| {
        let tab = |kind: SearchKind, label: &str| {
            let on = s.tab == kind;
            let t = &s.tabs[slot(kind)];
            let count = if t.loading && t.items.is_empty() { String::new() } else if t.total >= 1000 { " 1000+".into() } else { format!(" {}", t.total) };
            div()
                .id(gpui::SharedString::from(format!("search-tab-{}", kind.as_str())))
                .rounded(px(999.0))
                .px(px(10.0))
                .py(px(3.0))
                .border_1()
                .border_color(if on { t::rgba(0x00000000) } else { rgb(t::NEUTRAL_6) })
                .when(on, |d| d.bg(rgb(t::ACCENT_5)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::NEUTRAL_12))
                .cursor_pointer()
                .child(format!("{label}{count}"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").search.tab = kind;
                        cx.notify();
                    }),
                )
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(tab(SearchKind::Messages, "Messages"))
            .child(tab(SearchKind::Files, "Files"))
            .child(div().ml_auto().text_size(px(t::TEXT_XS)).text_color(rgb(muted())).child("Newest first"))
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .border_b_1()
        .border_color(rgb(t::NEUTRAL_6))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .min_h(px(34.0))
                        .rounded(px(t::radius_md()))
                        .bg(rgb(t::NEUTRAL_1))
                        .border_1()
                        .border_color(rgb(t::ACCENT_8))
                        .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 14.0, muted()))
                        .children(s.filters.iter().map(|f| chip(f, cx)))
                        .child(div().flex_1().min_w(px(80.0)).text_size(px(t::TEXT_SM)).child(field.clone())),
                )
                .child(
                    div()
                        .id("search-close")
                        .flex()
                        .p_1()
                        .rounded(px(t::radius_sm()))
                        .cursor_pointer()
                        .child(icons::icon(icons::X_BOLD, 14.0, muted()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.open_panel(Panel::None);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .children(tabs)
        .into_any_element()
}

fn hints() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(muted())).child("NARROW IT DOWN"))
        .child(div().flex().flex_wrap().gap(px(6.0)).children(HINTS.iter().map(|(k, hint)| {
            div()
                .flex()
                .gap_1()
                .rounded(px(999.0))
                .px(px(10.0))
                .py_1()
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .bg(rgb(t::NEUTRAL_2))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::NEUTRAL_12))
                .child(div().text_color(rgb(t::ACCENT_11)).child(format!("{k}:")))
                .child(*hint)
        })))
        .child(div().mt_2().text_size(px(t::TEXT_XS)).text_color(rgb(muted())).child("Searches the channels you can read here. Direct messages aren\u{2019}t included."))
        .into_any_element()
}

fn ms_of(hit: &SearchHit) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(&hit.created_at).ok().map(|d| d.timestamp_millis())
}

fn local(ms: i64) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::from_timestamp_millis(ms).map(chrono::DateTime::<chrono::Local>::from)
}

/// `formatTime`: `toLocaleTimeString` with the hour and two-digit minute, in en-US as the rest of the port is.
fn time_of(ms: i64) -> String {
    local(ms).map(|d| d.format("%-I:%M %p").to_string()).unwrap_or_default()
}

/// `dayLabel`: Today, Yesterday, or the day and month, with the year when it isn't this one.
fn day_label(ms: i64) -> String {
    let now = crate::now_ms();
    match crate::day_label(ms, now).as_str() {
        "Today" => "Today".into(),
        "Yesterday" => "Yesterday".into(),
        _ => match (local(ms), local(now)) {
            (Some(d), Some(n)) if chrono::Datelike::year(&d) == chrono::Datelike::year(&n) => d.format("%B %-d").to_string(),
            (Some(d), _) => d.format("%B %-d, %Y").to_string(),
            _ => String::new(),
        },
    }
}

fn no_hits_line(error: Option<&str>, tab: SearchKind) -> &'static str {
    match error {
        Some("unsupported") => "This server doesn't support search yet. It needs an update.",
        Some("rate_limited") => "Searching too fast. Give it a few seconds.",
        Some(_) => "Search didn't work this time. Try again.",
        None if tab == SearchKind::Files => "No files match.",
        None => "No messages match.",
    }
}

fn card(view: &Shared, hit: &SearchHit, i: usize, cx: &mut Context<Client>) -> AnyElement {
    let who = view
        .members
        .iter()
        .find(|m| m.id == hit.sender_server_id)
        .map(|m| m.name.clone())
        .or_else(|| hit.sender_display_name.clone().filter(|n| !n.is_empty()))
        .unwrap_or_else(|| "Someone".into());
    let channel = view.channels.iter().find(|c| c.id == hit.conversation_id).map(|c| format!("#{}", c.name)).unwrap_or_default();
    let time = ms_of(hit).map(time_of).unwrap_or_default();
    let id = format!("{}{}", hit.message_id, hit.file.as_ref().map_or("", |f| f.file_id.as_str()));
    let opened = view.search.opened.as_deref() == Some(id.as_str());
    let (conversation, message) = (hit.conversation_id.clone(), hit.message_id.clone());
    let lead = match &hit.file {
        Some(_) => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.0))
            .rounded(px(t::radius_sm()))
            .bg(rgb(t::NEUTRAL_4))
            .child(icons::icon(icons::FILE_FILL, 16.0, t::ACCENT_11))
            .into_any_element(),
        None => ui::avatar_frame(32.0).text_size(px(t::TEXT_XS)).child(ui::owl_fill_for(&who, view.worn_of(&hit.sender_server_id))).into_any_element(),
    };
    let title = match &hit.file {
        Some(f) => f.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Unnamed file".into()),
        None => who.clone(),
    };
    let body = match &hit.file {
        Some(f) => div()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(muted()))
            .child([f.size.map(gryt_core::discord_import::format_file_size), Some(who), Some(time.clone())].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "))
            .into_any_element(),
        None => {
            // `line-clamp-3`, with each match a `<mark>`: `--gryt-accent-5`, 3px corners, 1px each side.
            let mut text = String::new();
            let mut marks = Vec::new();
            for (run, matched) in hit.runs() {
                if matched {
                    marks.push((text.len()..text.len() + run.len(), rgb(t::ACCENT_5).into()));
                }
                text.push_str(&run);
            }
            if text.is_empty() {
                text.push_str("Attachment");
            }
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(muted()))
                .line_clamp(3)
                .text_ellipsis()
                .child(crate::chat::marked(text, marks, rgb(t::NEUTRAL_12).into(), 1.0, 3.0))
                .into_any_element()
        }
    };
    div()
        .id(("search-hit", i as u64))
        .flex()
        .w_full()
        .gap(px(10.0))
        .p(px(10.0))
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(if opened { t::ACCENT_8 } else { t::NEUTRAL_6 }))
        .bg(rgb(if opened { t::ACCENT_4 } else { t::NEUTRAL_2 }))
        .text_color(rgb(t::NEUTRAL_12))
        .cursor_pointer()
        .when(!opened, |d| d.hover(|d| d.border_color(rgb(t::ACCENT_8)).bg(rgb(t::NEUTRAL_4))))
        .child(lead)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                        .when(hit.file.is_none(), |d| d.child(div().flex_none().text_color(rgb(muted())).child(time)))
                        .child(div().ml_auto().flex_none().text_color(rgb(muted())).child(channel)),
                )
                .child(body)
                .when(hit.thread_id.is_some(), |d| d.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(muted())).child("In a thread"))),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").search.opened = Some(id.clone());
                // shortcut: opens the channel; Gryt also scrolls to and marks the message, which the port can't yet.
                let _ = &message;
                this.open_channel(&conversation);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn hits(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.search;
    let tab = &s.tabs[slot(s.tab)];
    let readable: Vec<&SearchHit> = tab.items.iter().filter(|h| view.channels.iter().any(|c| c.id == h.conversation_id)).collect();
    let mut list = div().id("search-results").flex().flex_col().flex_1().min_h_0().gap(px(6.0)).px(px(10.0)).pb_3().overflow_y_scroll();
    let mut day: Option<chrono::NaiveDate> = None;
    for (i, hit) in readable.iter().enumerate() {
        let ms = ms_of(hit);
        let this_day = ms.and_then(crate::local_day);
        if this_day != day {
            day = this_day;
            list = list.child(div().px(px(2.0)).pt_2().text_size(px(t::TEXT_XS)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(muted())).child(ms.map(day_label).unwrap_or_default()));
        }
        list = list.child(card(view, hit, i, cx));
    }
    if readable.is_empty() && !tab.loading {
        list = list.child(div().px_1().py(px(24.0)).text_center().text_size(px(t::TEXT_SM)).text_color(rgb(muted())).child(no_hits_line(tab.error.as_deref(), s.tab)));
    }
    if tab.loading {
        list = list.child(div().px_1().py_3().text_center().text_size(px(t::TEXT_XS)).text_color(rgb(muted())).child("Searching\u{2026}"));
    }
    list.into_any_element()
}

pub fn pane(this: &Client, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let query = this.search_box.read(cx).text().to_string();
    ask_when_still(this, &query, &view.search.filters);
    let prompt = if view.search.filters.is_empty() { format!("Search {}", view.server) } else { String::new() };
    if this.search_box.read(cx).placeholder() != prompt {
        this.search_box.update(cx, |b, _| b.set_placeholder(prompt));
    }
    let searching = !query.trim().is_empty() || !view.search.filters.is_empty();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(PANEL_WIDTH))
        .h_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        .child(header(view, searching, &this.search_box, cx))
        .child(if searching { hits(view, cx) } else { hints() })
        .into_any_element()
}
