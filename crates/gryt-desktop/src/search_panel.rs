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
    pub has_more: bool,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub filters: Vec<Chip>,
    pub tab: SearchKind,
    pub tabs: [Tab; 2],
    latest: [Option<String>; 2],
    /// When each tab's request went out, and whether it was for a next page.
    asked: [Option<(Instant, bool)>; 2],
    /// What was last asked for, so the same box isn't asked twice.
    sent: Option<String>,
    pub opened: Option<String>,
    /// The picker's highlighted option while a filter is being typed.
    pub option: usize,
    /// The highlighted hit, which arrows move and Enter opens.
    pub active: usize,
}

const MAX_OPTIONS: usize = 8;

/// One row of the filter picker: the chip it makes, and what was typed when that differs from its label.
#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    pub chip: Chip,
    pub detail: Option<String>,
}

/// `parseSearchDate`: today, yesterday, or `YYYY-MM-DD` that is a real day.
fn parse_date(input: &str, today: chrono::NaiveDate) -> Option<chrono::NaiveDate> {
    let s = input.trim().to_lowercase();
    match s.as_str() {
        "today" => return Some(today),
        "yesterday" => return today.pred_opt(),
        _ => {}
    }
    let mut parts = s.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.is_empty() || m.len() > 2 || d.is_empty() || d.len() > 2 {
        return None;
    }
    chrono::NaiveDate::from_ymd_opt(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
}

/// Local midnight of `day`, plus a day less a millisecond for `after:`, as `toISOString` writes it.
fn iso(day: chrono::NaiveDate, end: bool) -> Option<String> {
    use chrono::TimeZone;
    let start = chrono::Local.from_local_datetime(&day.and_hms_opt(0, 0, 0)?).earliest()?;
    let at = if end { start + chrono::Duration::days(1) - chrono::Duration::milliseconds(1) } else { start };
    Some(at.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// The picker's rows for `key:partial`, as `SearchPanel`'s `options` builds them.
pub fn options(view: &Shared, key: &'static str, partial: &str, today: chrono::NaiveDate) -> Vec<Opt> {
    let q = partial.to_lowercase();
    let plain = |key: &'static str, value: String, label: String| Opt { chip: Chip { key, value, label }, detail: None };
    match key {
        "from" => view.members.iter().filter(|m| m.name.to_lowercase().contains(&q)).take(MAX_OPTIONS).map(|m| plain(key, m.id.clone(), m.name.clone())).collect(),
        "in" => {
            let q = q.trim_start_matches('#');
            view.channels.iter().filter(|c| c.kind == "text" && c.name.to_lowercase().contains(q)).take(MAX_OPTIONS).map(|c| plain(key, c.id.clone(), format!("#{}", c.name))).collect()
        }
        "has" => ["image", "link", "file"].into_iter().filter(|v| v.starts_with(&q)).map(|v| plain(key, v.into(), v.into())).collect(),
        _ => {
            let typed: Vec<String> = if q.is_empty() { vec!["today".into(), "yesterday".into()] } else { vec![q.clone()] };
            typed
                .into_iter()
                .filter_map(|d| {
                    let day = parse_date(&d, today)?;
                    let label = day.format("%b %-d, %Y").to_string();
                    Some(Opt { chip: Chip { key, value: iso(day, key == "after")?, label: label.clone() }, detail: (d != label).then_some(d) })
                })
                .collect()
        }
    }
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

/// Search in a DM: the panel beside it, scoped to it, reading this device's archive. Again closes it.
pub fn toggle_dm(this: &Client) {
    let mut st = this.shared.lock().expect("ui state");
    st.dm_search = !st.dm_search;
    if st.dm_search {
        let title = st.dm_open.as_ref().and_then(|id| crate::dm_feeds::store().for_host(&st.host).into_iter().find(|c| &c.conversation_id == id).map(|c| gryt_core::dm::conversation_title(&c)));
        let start_in = st.dm_open.clone().map(|id| Chip { key: "in", value: id, label: title.unwrap_or_else(|| "this chat".into()) });
        st.search = State { filters: start_in.into_iter().collect(), ..Default::default() };
    }
}

/// The panel closing: the DM's side search, or the channel search panel.
fn close(this: &Client) {
    let in_dm = this.shared.lock().expect("ui state").dm_search;
    if in_dm {
        this.shared.lock().expect("ui state").dm_search = false;
    } else {
        close(this);
    }
}

/// A page of hits, kept only if it answers the latest request for its tab.
pub fn results(st: &mut Shared, r: SearchResults) {
    let kind = if r.kind.as_deref() == Some("files") { SearchKind::Files } else { SearchKind::Messages };
    let i = slot(kind);
    if r.request_id.is_none() || r.request_id != st.search.latest[i] {
        return;
    }
    st.search.latest[i] = None;
    let append = st.search.asked[i].is_some_and(|(_, a)| a);
    let tab = &mut st.search.tabs[i];
    if append {
        tab.items.extend(r.items);
    } else {
        tab.items = r.items;
    }
    (tab.total, tab.loading, tab.error, tab.has_more) = (r.total, false, r.error, r.has_more);
}

/// A server from before search never answers, so silence this long means it can't.
const UNANSWERED: Duration = Duration::from_secs(8);

fn send(this: &Client, st: &mut Shared, req: SearchRequest, append: bool) {
    this.search_near_end.set(false);
    let i = slot(req.kind);
    let id = format!("{}-{}", req.kind.as_str(), NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    st.search.latest[i] = Some(id.clone());
    st.search.asked[i] = Some((Instant::now(), append));
    st.search.tabs[i].loading = true;
    let _ = this.commands.send(Command::Search(SearchRequest { request_id: Some(id), ..req }));
    std::thread::spawn(|| {
        std::thread::sleep(UNANSWERED + Duration::from_millis(10));
        crate::wake();
    });
}

fn expire(st: &mut Shared) {
    for i in 0..2 {
        if st.search.latest[i].is_some() && st.search.asked[i].is_some_and(|(at, _)| at.elapsed() >= UNANSWERED) {
            st.search.latest[i] = None;
            let tab = &mut st.search.tabs[i];
            (tab.loading, tab.error) = (false, Some("unsupported".into()));
        }
    }
}

/// `loadMore`: the next page once the list's end is within 200px of showing.
fn more_when_near_end(this: &Client, query: &str, filters: &[Chip]) {
    if !this.search_near_end.get() {
        return;
    }
    let mut st = this.shared.lock().expect("ui state");
    let kind = st.search.tab;
    let tab = &st.search.tabs[slot(kind)];
    let Some(last) = tab.items.last().map(|h| h.created_at.clone()) else { return };
    if tab.loading || !tab.has_more {
        return;
    }
    send(this, &mut st, SearchRequest { before: Some(last), ..request(query, filters, kind) }, true);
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
    expire(&mut st);
    if st.search.sent.as_deref() == Some(key.as_str()) {
        return;
    }
    if nothing {
        st.search.sent = Some(key);
        st.search.latest = [None, None];
        st.search.tabs = Default::default();
        return;
    }
    // `useLocalDmSearch`: a DM's search never asks the server, which only holds ciphertext.
    if st.dm_search && st.panel == Panel::Messages {
        let chips: Vec<(&str, &str)> = filters.iter().map(|f| (f.key, f.value.as_str())).collect();
        let lists: Vec<(&str, &[gryt_core::protocol::Message])> = st.dm_messages.iter().map(|(id, l)| (id.as_str(), l.as_slice())).collect();
        let (messages, files) = gryt_core::dm_search::search(&lists, query, &chips);
        st.search.sent = Some(key);
        st.search.active = 0;
        for (i, items) in [messages, files].into_iter().enumerate() {
            st.search.tabs[i] = Tab { total: items.len(), items, loading: false, error: None, has_more: false };
        }
        return;
    }
    let mut pending = PENDING.lock().unwrap();
    match pending.as_ref() {
        Some((k, since)) if *k == key && since.elapsed() >= DEBOUNCE => {
            *pending = None;
            st.search.sent = Some(key);
            st.search.active = 0;
            for kind in [SearchKind::Messages, SearchKind::Files] {
                send(this, &mut st, request(query, filters, kind), false);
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
                                close(this);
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

/// `formatTime`: `toLocaleTimeString` with the hour and two-digit minute.
fn time_of(ms: i64) -> String {
    crate::locale_skeleton(ms, "jmm", "%-I:%M %p")
}

/// `dayLabel`: Today, Yesterday, or the day and month, with the year when it isn't this one.
fn day_label(ms: i64) -> String {
    let now = crate::now_ms();
    match crate::day_label(ms, now).as_str() {
        "Today" => "Today".into(),
        "Yesterday" => "Yesterday".into(),
        _ => match (local(ms), local(now)) {
            (Some(d), Some(n)) if chrono::Datelike::year(&d) == chrono::Datelike::year(&n) => crate::locale_skeleton(ms, "MMMMd", "%B %-d"),
            (Some(_), _) => crate::locale_skeleton(ms, "yMMMMd", "%B %-d, %Y"),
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
    let selected = !opened && view.search.active == i;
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
            // A span's whitespace collapses, so the lines of a message run together as Gryt shows them.
            for (run, matched) in hit.runs() {
                let mut flat = String::new();
                for c in run.chars().map(|c| if c.is_whitespace() { ' ' } else { c }) {
                    if c == ' ' && (flat.ends_with(' ') || (flat.is_empty() && text.ends_with(' '))) {
                        continue;
                    }
                    flat.push(c);
                }
                let run = flat;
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
        .border_color(rgb(if opened || selected { t::ACCENT_8 } else { t::NEUTRAL_6 }))
        .bg(rgb(if opened { t::ACCENT_4 } else if selected { t::NEUTRAL_4 } else { t::NEUTRAL_2 }))
        .text_color(rgb(t::NEUTRAL_12))
        .cursor_pointer()
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            if st.search.active != i {
                st.search.active = i;
                cx.notify();
            }
        }))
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
                open(this, &id, &conversation, &message);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// `open`: marks the card and opens its channel.
fn open(this: &mut Client, id: &str, conversation: &str, message: &str) {
    let in_dm = {
        let mut st = this.shared.lock().expect("ui state");
        st.search.opened = Some(id.to_string());
        st.dm_search && st.dm_messages.contains_key(conversation)
    };
    if in_dm {
        this.open_dm(conversation);
    } else {
        this.open_channel(conversation);
    }
    this.jump_to_message(message);
}

/// The hits the panel shows: the current tab's, in channels this list knows.
fn shown(view: &Shared) -> Vec<SearchHit> {
    view.search.tabs[slot(view.search.tab)].items.iter().filter(|h| view.channels.iter().any(|c| c.id == h.conversation_id) || (view.dm_search && view.dm_messages.contains_key(&h.conversation_id))).cloned().collect()
}

/// `onKeyDown`: the picker's keys while a filter is typed, the hits' otherwise.
fn key_down(this: &mut Client, e: &gpui::KeyDownEvent, cx: &mut Context<Client>) -> bool {
    let key = e.keystroke.key.as_str();
    let text = this.search_box.read(cx).text().to_string();
    let view = this.shared.lock().expect("ui state").clone();
    if key == "escape" {
        close(this);
        return true;
    }
    if key == "backspace" && text.is_empty() && !view.search.filters.is_empty() {
        this.shared.lock().expect("ui state").search.filters.pop();
        return true;
    }
    if let Some((k, partial, start)) = gryt_core::message_search::active_filter_token(&text) {
        let opts = options(&view, k, partial, chrono::Local::now().date_naive());
        if opts.is_empty() {
            return false;
        }
        let at = view.search.option.min(opts.len() - 1);
        match key {
            "down" => this.shared.lock().expect("ui state").search.option = (at + 1).min(opts.len() - 1),
            "up" => this.shared.lock().expect("ui state").search.option = at.saturating_sub(1),
            "enter" | "tab" => pick(this, opts[at].chip.clone(), start, cx),
            _ => return false,
        }
        return true;
    }
    let list = shown(&view);
    let searching = !text.trim().is_empty() || !view.search.filters.is_empty();
    match key {
        "down" if !list.is_empty() => this.shared.lock().expect("ui state").search.active = (view.search.active + 1).min(list.len() - 1),
        "up" => this.shared.lock().expect("ui state").search.active = view.search.active.saturating_sub(1),
        "enter" => {
            let Some(hit) = list.get(view.search.active) else { return false };
            let id = format!("{}{}", hit.message_id, hit.file.as_ref().map_or("", |f| f.file_id.as_str()));
            open(this, &id, &hit.conversation_id, &hit.message_id);
        }
        "tab" if searching => {
            let mut st = this.shared.lock().expect("ui state");
            st.search.tab = if st.search.tab == SearchKind::Messages { SearchKind::Files } else { SearchKind::Messages };
            st.search.active = 0;
        }
        _ => return false,
    }
    true
}

fn hits(view: &Shared, scroll: &gpui::ScrollHandle, near_end: &std::rc::Rc<std::cell::Cell<bool>>, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.search;
    let tab = &s.tabs[slot(s.tab)];
    let readable = shown(view);
    let mut list = div().id("search-results").flex().flex_col().flex_1().min_h_0().gap(px(6.0)).px(px(10.0)).pb_3().overflow_y_scroll().track_scroll(scroll);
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
    if tab.has_more {
        // The sentinel: laid-out bounds, so a frame still showing the last layout can't trigger it.
        let (scroll, near) = (scroll.clone(), near_end.clone());
        let sentinel = gpui::canvas(
            move |b, window, _| {
                let seen = b.top() <= scroll.bounds().bottom() + px(200.0);
                if seen != near.get() {
                    near.set(seen);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        );
        list = list.child(sentinel.w_full().h(px(1.0)));
    }
    list.into_any_element()
}

/// The picker under the field while a filter is typed: `key:` in the accent, the label, what was typed.
fn picker(key: &'static str, opts: &[Opt], chosen: usize, start: usize, cx: &mut Context<Client>) -> AnyElement {
    let muted_line = |text: &'static str| div().px_3().py_2().text_size(px(t::TEXT_SM)).text_color(rgb(muted())).child(text).into_any_element();
    let mut list = div().flex().flex_col().py_1();
    if opts.is_empty() {
        return list.child(muted_line(if key == "before" || key == "after" { "Type a date like 2026-10-01, or today." } else { "Nothing matches that." })).into_any_element();
    }
    for (i, o) in opts.iter().enumerate() {
        let chip = o.chip.clone();
        list = list.child(
            div()
                .id(("search-option", i as u64))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::NEUTRAL_12))
                .cursor_pointer()
                .when(i == chosen, |d| d.bg(rgb(t::NEUTRAL_5)))
                .child(div().text_color(rgb(t::ACCENT_11)).child(format!("{}:", o.chip.key)))
                .child(o.chip.label.clone())
                .children(o.detail.clone().map(|d| div().ml_auto().text_size(px(t::TEXT_XS)).text_color(rgb(muted())).child(d)))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    if st.search.option != i {
                        st.search.option = i;
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        pick(this, chip.clone(), start, cx);
                        cx.notify();
                    }),
                ),
        );
    }
    list.into_any_element()
}

/// `pick`: the chip replaces any other of its key, and the half-typed filter leaves the box.
fn pick(this: &mut Client, chip: Chip, start: usize, cx: &mut Context<Client>) {
    {
        let mut st = this.shared.lock().expect("ui state");
        st.search.filters.retain(|f| f.key != chip.key);
        st.search.filters.push(chip);
        st.search.option = 0;
    }
    let kept: String = this.search_box.read(cx).text().get(..start).unwrap_or_default().to_string();
    this.search_box.update(cx, |b, cx| b.set_text_quietly(kept, cx));
}

pub fn pane(this: &Client, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let text = this.search_box.read(cx).text().to_string();
    // A half-typed `from:al` is a filter being picked, not words to search for.
    let token = gryt_core::message_search::active_filter_token(&text).map(|(k, p, start)| (k, p.to_string(), start));
    let query = token.as_ref().map_or(text.as_str(), |(_, _, start)| &text[..*start]).to_string();
    ask_when_still(this, &query, &view.search.filters);
    more_when_near_end(this, &query, &view.search.filters);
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
        .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
            if key_down(this, e, cx) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .child(header(view, searching, &this.search_box, cx))
        .child(match &token {
            Some((key, partial, start)) => {
                let opts = options(view, key, partial, chrono::Local::now().date_naive());
                picker(key, &opts, view.search.option.min(opts.len().saturating_sub(1)), *start, cx)
            }
            None if searching => hits(view, &this.search_scroll, &this.search_near_end, cx),
            None => hints(),
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{expire, iso, parse_date, results, slot, UNANSWERED};
    use gryt_core::protocol::{SearchHit, SearchKind, SearchResults};
    use std::time::Instant;

    fn reply(id: &str, n: usize, more: bool) -> SearchResults {
        let items = (0..n).map(|i| SearchHit { message_id: format!("m{i}"), ..Default::default() }).collect();
        SearchResults { request_id: Some(id.into()), kind: Some("messages".into()), items, total: 30, has_more: more, ..Default::default() }
    }

    #[test]
    fn a_next_page_appends_and_a_silent_server_is_unsupported() {
        let mut st = crate::Shared::default();
        let i = slot(SearchKind::Messages);
        st.search.latest[i] = Some("a".into());
        st.search.asked[i] = Some((Instant::now(), false));
        results(&mut st, reply("a", 25, true));
        st.search.latest[i] = Some("b".into());
        st.search.asked[i] = Some((Instant::now(), true));
        results(&mut st, reply("b", 5, false));
        assert_eq!((st.search.tabs[i].items.len(), st.search.tabs[i].has_more), (30, false));

        st.search.latest[i] = Some("c".into());
        st.search.asked[i] = Some((Instant::now() - UNANSWERED, false));
        expire(&mut st);
        assert_eq!(st.search.tabs[i].error.as_deref(), Some("unsupported"));
        results(&mut st, reply("c", 1, false));
        assert_eq!(st.search.tabs[i].items.len(), 30, "a reply after giving up is dropped");
    }

    #[test]
    fn dates_are_today_yesterday_or_a_real_day() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        assert_eq!(parse_date("Today", today), Some(today));
        assert_eq!(parse_date("yesterday", today), chrono::NaiveDate::from_ymd_opt(2026, 11, 17));
        assert_eq!(parse_date("2026-10-1", today), chrono::NaiveDate::from_ymd_opt(2026, 10, 1));
        assert_eq!(parse_date("2026-02-30", today), None);
        assert_eq!(parse_date("next week", today), None);
    }

    #[test]
    fn after_a_day_means_from_its_last_millisecond() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let (start, end) = (iso(day, false).unwrap(), iso(day, true).unwrap());
        let ms = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis();
        assert_eq!(ms(&end) - ms(&start), 86_400_000 - 1);
        assert!(start.ends_with(".000Z"));
    }
}
