use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use gryt_core::dm::{conversation_title, Entry};
use gryt_core::lang::tr;
use gryt_core::new_message::{self as nm, Candidate};
use gryt_core::protocol::{SearchHit, SearchRequest};
use gryt_core::{dm_rows, trf};

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client, Panel, Shared};

const WIDTH: f32 = 640.0;
const TOP: f32 = 72.0;
const EDGE: f32 = 8.0;
const FACE: f32 = 40.0;
const DEBOUNCE: Duration = Duration::from_millis(250);
const UNANSWERED: Duration = Duration::from_secs(8);
const ROWS: usize = 5;
const PER_SERVER: u32 = 10;
const MESSAGES: usize = 30;

#[derive(Clone, Debug, Default)]
pub struct State {
    pub active: usize,
    asked: Option<String>,
    asked_at: Option<Instant>,
    dms: Vec<Found>,
}

// A message somewhere, with who wrote it as their server knows them.
#[derive(Clone, Debug)]
struct Found {
    host: String,
    hit: SearchHit,
    who: String,
    worn: Option<String>,
    file: Option<String>,
    mine: bool,
    at: i64,
    channel: Option<String>,
}

thread_local!(static SCROLL: gpui::ScrollHandle = gpui::ScrollHandle::new());

enum Hit {
    Chat(Entry),
    Person(Candidate),
    Message(Found),
}

static PENDING: Mutex<Option<(String, Instant)>> = Mutex::new(None);

impl Client {
    pub fn open_search_window(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shared.lock().expect("ui state").search_window.is_some() {
            return self.close_search_window();
        }
        let field = self.search_window_field.clone();
        field.update(cx, |f, cx| f.set_text_quietly(String::new(), cx));
        window.defer(cx, move |window, cx| window.focus(&field.read(cx).focus_handle.clone(), cx));
        self.ask_reachable(|st| st.search_window = Some(State::default()));
    }

    pub fn open_message(&mut self, host: &str, conversation: &str, message: Option<&str>, channel: bool) {
        if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
            self.leave_dms();
            self.switch_to(ix);
        }
        if channel {
            self.leave_dms();
            self.open_channel(conversation);
        } else {
            self.shared.lock().expect("ui state").panel = Panel::Messages;
            self.open_dm(conversation);
        }
        if let Some(id) = message {
            self.jump_to_message(id);
        }
    }

    pub fn close_search_window(&self) {
        for server in &self.servers {
            let mut st = server.shared.lock().expect("ui state");
            if st.search_window.take().is_some() {
                st.reachable = None;
                // The search panel shares each server's answers, so it has to ask again.
                st.search_answers = Default::default();
                st.search.ask_again();
            }
        }
    }
}

fn found(st: &Shared, hit: SearchHit, channel: Option<String>) -> Found {
    let member = st.members.iter().find(|m| m.id == hit.sender_server_id);
    Found {
        host: st.host.clone(),
        who: member.map(|m| m.name.clone()).or_else(|| hit.sender_display_name.clone().filter(|n| !n.is_empty())).unwrap_or_else(|| if hit.sender_server_id == "system" { tr("System").into() } else { tr("Someone").into() }),
        worn: member.and_then(|m| m.worn.clone()),
        file: member.and_then(|m| m.avatar.clone()),
        mine: hit.sender_server_id == st.me,
        // This computer's own history writes the time as a number, servers write a date.
        at: hit.created_at.parse().ok().or_else(|| gryt_core::protocol::iso_to_ms(&hit.created_at)).unwrap_or(0),
        channel,
        hit,
    }
}

// Direct messages are searched here at once; each server answers for its own channels once the typing stops.
pub fn ask(this: &Client, cx: &mut Context<Client>) {
    let query = this.search_window_field.read(cx).text().trim().to_string();
    let (asked, asked_at) = match &this.shared.lock().expect("ui state").search_window {
        Some(s) => (s.asked.clone(), s.asked_at),
        None => return,
    };
    if asked.as_deref() == Some(query.as_str()) {
        if asked_at.is_some_and(|at| at.elapsed() >= UNANSWERED) {
            for server in &this.servers {
                let mut st = server.shared.lock().expect("ui state");
                if st.search_answers.latest[0].is_some() {
                    st.state.search_unanswered(0);
                }
            }
        }
        return;
    }
    let mut dms = Vec::new();
    if !query.is_empty() {
        for server in &this.servers {
            let st = server.shared.lock().expect("ui state");
            let lists: Vec<(&str, &[gryt_core::protocol::Message])> = st.dm_messages.iter().map(|(id, l)| (id.as_str(), l.as_slice())).collect();
            let (hits, _) = gryt_core::dm_search::search(&lists, &query, &[]);
            dms.extend(hits.into_iter().take(MESSAGES).map(|h| found(&st, h, None)));
        }
    }
    for server in &this.servers {
        server.shared.lock().expect("ui state").search_answers = Default::default();
    }
    if let Some(s) = &mut this.shared.lock().expect("ui state").search_window {
        *s = State { asked: Some(query.clone()), dms, ..Default::default() };
    }
    *PENDING.lock().expect("search window") = (!query.is_empty()).then(|| (query, Instant::now()));
    wake_after(DEBOUNCE);
}

pub fn ask_servers(this: &Client) {
    let query = {
        let mut pending = PENDING.lock().expect("search window");
        match pending.take_if(|(_, since)| since.elapsed() >= DEBOUNCE) {
            Some((query, _)) => query,
            None => return,
        }
    };
    match &mut this.shared.lock().expect("ui state").search_window {
        Some(s) => s.asked_at = Some(Instant::now()),
        None => return,
    }
    for server in &this.servers {
        let mut st = server.shared.lock().expect("ui state");
        if st.connected() {
            let ask = st.state.ask_search(SearchRequest { query: query.clone(), limit: PER_SERVER, ..Default::default() }, false);
            let _ = server.commands.send(ask);
        }
    }
    wake_after(UNANSWERED);
}

fn wake_after(wait: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(wait + Duration::from_millis(10));
        crate::wake();
    });
}

struct Results {
    groups: Vec<(&'static str, Vec<Hit>)>,
    searching: bool,
    missed: Vec<String>,
}

fn results(this: &Client, view: &Shared, query: &str) -> Results {
    let needle = query.to_lowercase();
    let (mut messages, mut missed, mut searching) = (view.search_window.as_ref().map(|s| s.dms.clone()).unwrap_or_default(), Vec::new(), PENDING.lock().expect("search window").is_some());
    for server in &this.servers {
        let st = server.shared.lock().expect("ui state");
        let tab = &st.search_answers.tabs[0];
        searching |= tab.loading;
        if !st.connected() || tab.error.is_some() {
            missed.push(crate::dm_feeds::store().name(&server.host));
        }
        messages.extend(tab.items.iter().filter(|h| h.sender_server_id != "system").filter_map(|h| {
            let channel = st.channels.iter().find(|c| c.id == h.conversation_id)?;
            Some(found(&st, h.clone(), Some(crate::emoji::shortcodes(&channel.name).into_owned())))
        }));
    }
    messages.sort_by_key(|f| std::cmp::Reverse(f.at));
    messages.truncate(MESSAGES);

    let every = crate::dm_feeds::store().all();
    let chats: Vec<Entry> = gryt_core::dm::listed(&every, None).into_iter().filter(|e| conversation_title(&e.conversation).to_lowercase().contains(&needle)).take(ROWS).collect();
    let people: Vec<Hit> = if needle.is_empty() {
        Vec::new()
    } else {
        nm::candidates_for(&crate::new_message::people(view, &this.servers, &this.shared), nm::Mode::Message)
            .into_iter()
            .filter(|c| c.nickname.to_lowercase().contains(&needle))
            .filter(|c| !chats.iter().any(|e| e.host == c.host && e.conversation.other.as_ref().is_some_and(|o| o.server_user_id == c.server_user_id)))
            .take(ROWS)
            .map(Hit::Person)
            .collect()
    };
    let groups = [
        (if needle.is_empty() { tr("Recent") } else { tr("Chats") }, chats.into_iter().map(Hit::Chat).collect::<Vec<_>>()),
        (tr("People"), people),
        (tr("Messages"), messages.into_iter().map(Hit::Message).collect()),
    ];
    Results { groups: groups.into_iter().filter(|(_, hits)| !hits.is_empty()).collect(), searching: searching && !needle.is_empty(), missed }
}

fn go(this: &mut Client, hit: Hit) {
    this.close_search_window();
    let (host, conversation, message, channel) = match hit {
        Hit::Chat(e) => (e.host, e.conversation.conversation_id, None, false),
        Hit::Message(f) => (f.host, f.hit.conversation_id, Some(f.hit.message_id), f.channel.is_some()),
        Hit::Person(c) => {
            this.shared.lock().expect("ui state").panel = Panel::Messages;
            return this.start_direct_message(&c.host, &c.server_user_id);
        }
    };
    this.open_message(&host, &conversation, message.as_deref(), channel);
}

fn key_down(this: &mut Client, e: &gpui::KeyDownEvent, cx: &mut Context<Client>) -> bool {
    let view = this.shared.lock().expect("ui state").clone();
    let Some(state) = &view.search_window else { return false };
    let query = this.search_window_field.read(cx).text().trim().to_string();
    let groups = results(this, &view, &query).groups;
    let sizes: Vec<usize> = groups.iter().map(|(_, h)| h.len()).collect();
    let mut hits: Vec<Hit> = groups.into_iter().flat_map(|(_, h)| h).collect();
    if hits.is_empty() {
        return false;
    }
    let at = state.active.min(hits.len() - 1);
    let to = match e.keystroke.key.as_str() {
        "down" => (at + 1) % hits.len(),
        "up" => (at + hits.len() - 1) % hits.len(),
        "enter" => {
            go(this, hits.swap_remove(at));
            return true;
        }
        _ => return false,
    };
    if let Some(s) = &mut this.shared.lock().expect("ui state").search_window {
        s.active = to;
    }
    SCROLL.with(|s| s.scroll_to_item(child_of(&sizes, to)));
    true
}

// Each group's title is a child of the list too, so a hit sits that many further down.
fn child_of(sizes: &[usize], hit: usize) -> usize {
    let mut end = 0;
    let titles = sizes.iter().take_while(|n| { let before = end; end += **n; before <= hit }).count();
    if hit == 0 { 0 } else { hit + titles }
}

fn from_line(f: &Found) -> AnyElement {
    let line = div().flex().flex_none().items_center().gap(px(6.0)).max_w(gpui::relative(0.44)).text_size(px(13.0)).text_color(rgb(t::MUTED));
    let label = |text: String| div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(text);
    match &f.channel {
        None => line.child(icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 16.0, t::MUTED)).child(label(tr("Direct message").into())),
        Some(channel) => {
            let server = crate::dm_feeds::store().name(&f.host);
            line.child(crate::friends::server_mark(&f.host, &server, 18.0)).child(label(format!("{server} \u{b7} {channel}")))
        }
    }
    .into_any_element()
}

fn title(text: String) -> gpui::Div {
    div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(16.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::TEXT)).child(crate::emoji::shortcodes(&text).into_owned())
}

fn row(view: &Shared, hit: &Hit, i: usize, on: bool, cx: &mut Context<Client>) -> AnyElement {
    let now = crate::now_ms();
    let under = |line: AnyElement, when: String| {
        div().flex().gap_1().text_size(px(14.5)).text_color(rgb(t::MUTED)).child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(line)).children((!when.is_empty()).then(|| div().flex_none().child(format!("\u{b7} {when}"))))
    };
    let (face, name, line, from) = match hit {
        Hit::Chat(e) => {
            let c = &e.conversation;
            let last = crate::dm_feeds::store().preview(&dm_rows::preview_key(&e.host, &c.conversation_id)).unwrap_or_else(|| dm_rows::no_preview_line(e));
            (crate::dm_list::face(view, e, FACE, t::NEUTRAL_2), conversation_title(c), Some(under(crate::emoji::shortcodes(&last).into_owned().into_any_element(), dm_rows::short_ago(c.last_message_at.as_deref(), now))), None)
        }
        Hit::Person(c) => {
            let server = crate::dm_feeds::store().name(&c.host);
            let from = div().flex().flex_none().items_center().gap(px(6.0)).text_size(px(13.0)).text_color(rgb(t::MUTED)).child(crate::friends::server_mark(&c.host, &server, 18.0)).child(server);
            (crate::dm_list::disc(view, &c.host, &c.nickname, c.avatar_worn.as_deref(), c.avatar_file_id.as_deref(), &c.server_user_id, FACE), c.nickname.clone(), None, Some(from.into_any_element()))
        }
        Hit::Message(f) => {
            let (text, marks) = crate::search_panel::snippet(&f.hit, &if f.mine { trf!("You: {message}", message = "") } else { String::new() }, gpui::transparent_black());
            let text = crate::chat::marked(text, marks, rgb(t::TEXT).into(), 0.0, 0.0);
            let chat = f.channel.is_none().then(|| crate::dm_feeds::store().all().into_iter().find(|e| e.host == f.host && e.conversation.conversation_id == f.hit.conversation_id)).flatten();
            let (face, name) = match &chat {
                Some(e) => (crate::dm_list::face(view, e, FACE, t::NEUTRAL_2), conversation_title(&e.conversation)),
                None => (crate::dm_list::disc(view, &f.host, &f.who, f.worn.as_deref(), f.file.as_deref(), &f.hit.sender_server_id, FACE), f.who.clone()),
            };
            (face, name, Some(under(text, dm_rows::ago_since(f.at, now))), (!view.tiny()).then(|| from_line(f)))
        }
    };
    div()
        .id(("search-window-row", i as u64))
        .role(gpui::Role::ListBoxOption)
        .aria_selected(on)
        .relative()
        .flex()
        .flex_none()
        .w_full()
        .items_center()
        .gap_3()
        .p(px(EDGE))
        .rounded(px(t::radius_lg()))
        .when(on, |d| d.bg(rgb(t::NEUTRAL_5)))
        .cursor_pointer()
        .child(face)
        .child(div().flex().flex_col().flex_1().min_w(px(0.0)).child(title(name)).children(line))
        .children(from)
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if let Some(s) = this.shared.lock().expect("ui state").search_window.as_mut().filter(|s| s.active != i) {
                s.active = i;
                cx.notify();
            }
        }))
        .on_release(cx.listener(move |this, _, _, cx| {
            let view = this.shared.lock().expect("ui state").clone();
            let query = this.search_window_field.read(cx).text().trim().to_string();
            if let Some(hit) = results(this, &view, &query).groups.into_iter().flat_map(|(_, h)| h).nth(i) {
                go(this, hit);
            }
            cx.notify();
        }))
        .into_any_element()
}

fn note(text: String) -> gpui::Div {
    div().px(px(EDGE)).pt_2().pb_3().text_size(px(14.5)).text_color(rgb(t::MUTED)).child(text)
}

pub fn dialog(this: &Client, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let state = view.search_window.as_ref()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_search_window());
    let query = this.search_window_field.read(cx).text().trim().to_string();
    let Results { groups, searching, missed } = results(this, view, &query);
    let count: usize = groups.iter().map(|(_, h)| h.len()).sum();
    let active = state.active.min(count.saturating_sub(1));
    let tiny = view.tiny();
    let scroll = SCROLL.with(|s| s.clone());
    let focus = this.search_window_field.read(cx).focus_handle.clone();

    let field = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .h(px(44.0))
        .pl_4()
        .pr(px(6.0))
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_4))
        .cursor(gpui::CursorStyle::IBeam)
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
        .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 18.0, t::MUTED))
        .child(div().flex_1().min_w(px(0.0)).text_size(px(17.0)).child(this.search_window_field.clone()))
        .child(ui::icon_button("search-window-close", ui::Tone::Ghost, ui::Size::Small).aria_label(tr("Close")).child(icons::icon(icons::X_BOLD, 14.0, t::MUTED)).on_release(cx.listener(|this, _, _, cx| {
            this.close_search_window();
            cx.notify();
        })));

    let mut list = div().id("search-window-list").role(gpui::Role::ListBox).aria_label(tr("Results")).flex().flex_col().flex_1().min_h_0().overflow_y_scroll();
    let mut i = 0;
    for (label, hits) in &groups {
        list = list.child(div().flex_none().px(px(EDGE)).pt_2().pb_1().text_size(px(14.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(*label));
        for hit in hits {
            list = list.child(row(view, hit, i, i == active, cx));
            i += 1;
        }
    }
    if !query.is_empty() {
        if searching {
            list = list.child(note(tr("Searching\u{2026}").into()));
        } else if count == 0 {
            list = list.child(note(trf!("Nothing matches \u{201c}{query}\u{201d}.", query = query)));
        }
        if !missed.is_empty() && !searching {
            list = list.child(note(trf!("Not searched: {servers}", servers = gryt_core::lang::list(&missed))));
        }
    }

    let card = div()
        .flex()
        .flex_col()
        .gap_1()
        .p(px(EDGE))
        .overflow_hidden()
        .map(|d| if tiny { d.size_full().bg(rgb(t::NEUTRAL_1)) } else { d.w(px(WIDTH)).max_w_full().max_h_full().rounded(px(t::radius_xl())).map(ui::glass) })
        .text_color(rgb(t::TEXT))
        .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
            if key_down(this, e, cx) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .child(field)
        .child(div().relative().flex().flex_col().min_h_0().child(list.track_scroll(&scroll)).children(ui::scrollbar("search-window-bar", &scroll)));
    Some(
        ui::scrim("search-window-backdrop")
            .items_start()
            .when(!tiny, |d| d.px_4().pt(px(TOP)).pb(px(48.0)))
            .child(div().id("search-window").min_h_0().max_w_full().max_h_full().flex().flex_col().when(tiny, |d| d.size_full()).child(card))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hit_counts_the_titles_above_it() {
        let at = |hit| super::child_of(&[2, 3], hit);
        assert_eq!([at(0), at(1), at(2), at(4)], [0, 2, 4, 6]);
    }
}
