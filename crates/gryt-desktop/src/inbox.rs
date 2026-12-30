use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::{Arc, LazyLock, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::lang::tr;
use gryt_core::seed::SEED_BYTES;
use gryt_core::protocol::Message;
use gryt_session::inbox as kept;
use gryt_session::storage::Storage;
use serde_json::{json, Value};

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client, Panel, Server, Shared};

type Job = Box<dyn FnOnce(&dyn Storage) -> Option<Value> + Send>;

static SHOWN: LazyLock<Mutex<Arc<Value>>> = LazyLock::new(Default::default);
static OPEN: AtomicBool = AtomicBool::new(false);
static ALL: AtomicBool = AtomicBool::new(false);

// The list is read, sealed and written on a thread of its own, so a message never waits for the disk.
static JOBS: LazyLock<Sender<Job>> = LazyLock::new(|| {
    let (jobs, waiting) = std::sync::mpsc::channel::<Job>();
    std::thread::spawn(move || {
        for job in waiting {
            if let Some(list) = job(&Kept(crate::mls_desktop::files())) {
                *SHOWN.lock().expect("inbox") = Arc::new(list);
                crate::wake();
            }
        }
    });
    jobs
});

// The app's own files, with the seed it already holds instead of asking the keychain each time.
struct Kept(Arc<dyn Storage>);

impl Storage for Kept {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        self.0.get(key)
    }
    fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
        self.0.put(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.delete(key)
    }
    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
        crate::seed_store::seed().map(Some)
    }
    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
        self.0.put_seed(seed)
    }
}

fn run(job: impl FnOnce(&dyn Storage) -> Option<Value> + Send + 'static) {
    let _ = JOBS.send(Box::new(job));
}

fn tell(command: Value) {
    run(move |store| kept::handle(Some(store), &command));
}

fn list() -> Arc<Value> {
    SHOWN.lock().expect("inbox").clone()
}

fn rows(list: &Value) -> impl Iterator<Item = &Value> {
    list["groups"].as_array().into_iter().flatten().flat_map(|g| g["rows"].as_array().into_iter().flatten())
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

pub fn unseen() -> usize {
    list()["unseen"].as_u64().unwrap_or(0) as usize
}

// The days and ages come back in this computer's own time.
pub fn servers_changed(servers: &[(String, String)]) {
    let names: serde_json::Map<String, Value> = servers.iter().map(|(host, name)| (host.clone(), json!(name))).collect();
    tell(json!({ "type": "notices", "utc_offset": chrono::Local::now().offset().local_minus_utc() / 60, "servers": names }));
}

pub fn show(open: bool, servers: &[(String, String)]) {
    OPEN.store(open, Relaxed);
    ALL.store(false, Relaxed);
    if open {
        servers_changed(servers);
    }
}

// What's in the conversation on screen is read already.
pub fn reading(host: &str, conversation_id: &str) {
    let now = list();
    let here = |r: &Value| r["read"] == false && text(r, "host") == host && text(r, "conversation_id") == conversation_id;
    if !rows(&now).any(here) {
        return;
    }
    let mut next = Value::clone(&now);
    for r in next["groups"].as_array_mut().into_iter().flatten().filter_map(|g| g["rows"].as_array_mut()).flatten().filter(|r| here(r)) {
        r["read"] = json!(true);
    }
    *SHOWN.lock().expect("inbox") = Arc::new(next);
    tell(json!({ "type": "notices_read", "host": host, "conversation_id": conversation_id }));
}

pub fn message(st: &Shared, m: &Message, level: gryt_core::notification_prefs::Level, suppress_everyone: bool) {
    if m.is_system || m.sender_id.as_deref() == Some("system") {
        return;
    }
    let Some(said) = st.state.message_notice(m, level, suppress_everyone, false, false) else { return };
    let channel = st.channels.iter().find(|c| c.id == m.conversation_id).map(|c| &c.name);
    let banner = json!({ "channel": channel, "sender": said.title, "text": said.body });
    let notice = kept::from_message(&st.host, &st.state, m, &banner, |a| {
        (json!({ "id": a.file_id }), a.open_sealed.then(|| crate::sealed_files::key(&a.file_id, &m.conversation_id)).flatten())
    });
    run(|store| kept::add(Some(store), notice));
}

pub fn direct(st: &Shared, conversation_id: &str, sender: &str, at: i64, content: &gryt_core::dm_archive::Content) {
    let level = crate::notify_prefs::prefs().conversation_level(&st.host, conversation_id, Some(&crate::notify_prefs::placement(st, conversation_id)));
    if level == gryt_core::notification_prefs::Level::None {
        return;
    }
    if let Some(notice) = kept::from_direct(&st.host, &st.state, conversation_id, sender, at, content, |a| json!({ "id": a.file_id })) {
        run(|store| kept::add(Some(store), notice));
    }
}

// Its lines quote direct messages, so they go when this device's history of them does.
pub fn forget(host: &str) {
    tell(json!({ "type": "notices_clear", "host": host }));
}

pub fn friends(host: &str) {
    let host = host.to_string();
    run(move |store| kept::friend_requests(Some(store), &host));
}

pub fn requests(host: &str) {
    let host = host.to_string();
    run(move |store| kept::told_requests(Some(store), &host));
}

// A sealed picture opens from the list after a restart, before its chat has loaded.
pub fn keep_keys(host: &str, shared: Arc<Mutex<Shared>>) {
    let host = host.to_string();
    run(move |store| {
        for (conversation_id, id, key) in kept::picture_keys(store, &host) {
            crate::sealed_files::register(&id, &conversation_id, key, shared.clone());
        }
        None
    });
}

impl Client {
    fn open_notice(&mut self, item: &Value) {
        let host = text(item, "host");
        if !self.servers.iter().any(|s| s.host == host) {
            return self.toast_bad("notice-gone", tr("You\u{2019}ve left that server"));
        }
        let Some(conversation) = item["conversation_id"].as_str() else {
            return tell(json!({ "type": "notices_read", "host": host, "kind": item["kind"] }));
        };
        show(false, &[]);
        // A sign-in or an invite is about no message in there.
        let about = matches!(text(item, "kind"), "dm" | "group" | "channel" | "reaction");
        let thread = item["thread_id"].as_str();
        self.open_message(host, conversation, item["message_id"].as_str().filter(|_| about && thread.is_none()), item["kind"] == "channel");
        if let Some(id) = thread {
            let thread = gryt_core::protocol::Thread { thread_id: id.into(), conversation_id: conversation.into(), ..Default::default() };
            self.shared.lock().expect("ui state").thread = Some(crate::thread_panel::Open { thread, ..Default::default() });
            self.load_thread(id, conversation, None);
        }
    }

    fn open_asks(&self, asks: &Value) {
        show(false, &[]);
        self.shared.lock().expect("ui state").panel = Panel::Messages;
        self.back_to_tiny_list();
        {
            let mut st = self.shared.lock().expect("ui state");
            st.friend_requests_open = asks["kind"] == "friend";
            st.requests_expanded = asks["kind"] == "request";
        }
        if asks["unread"] == true {
            tell(json!({ "type": "notices_read", "kind": asks["kind"] }));
        }
    }
}

const FACE: f32 = 56.0;

pub fn page(view: &Shared, servers: &[Server], space: f32, cx: &mut Context<Client>) -> AnyElement {
    let list = list();
    if list["unseen"].as_u64().is_some_and(|n| n > 0) && crate::away::focused() {
        let mut next = Value::clone(&list);
        next["unseen"] = json!(0);
        *SHOWN.lock().expect("inbox") = Arc::new(next);
        tell(json!({ "type": "notices_seen" }));
    }
    let groups = list["groups"].as_array().cloned().unwrap_or_default();
    let asks: Vec<&Value> = [&list["requests"], &list["message_requests"]].into_iter().filter(|r| r.is_object()).collect();
    let empty = groups.is_empty() && asks.is_empty();
    let head = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px_4()
        .mt_2()
        .h(px(crate::phone_size::HEADER))
        .child(bold(div()).id("notices-title").role(gpui::Role::Heading).text_size(px(28.0)).line_height(px(34.0)).text_color(rgb(t::TEXT)).child(tr("Notifications")))
        .children((!groups.is_empty()).then(|| {
            crate::fade::fill(div().id("notices-clear").role(gpui::Role::Button), gpui::transparent_black(), gpui::transparent_black())
                .text(rgb(t::MUTED), rgb(t::TEXT))
                .flex()
                .items_center()
                .min_h(px(36.0))
                .cursor_pointer()
                .text_size(px(15.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr("Clear"))
                .on_release(cx.listener(|_, _, _, cx| {
                    tell(json!({ "type": "notices_clear" }));
                    cx.notify();
                }))
        }));
    let page = div().flex().flex_col().flex_1().min_w(px(0.0)).h_full().child(head);
    if empty {
        return page
            .child(div().flex().flex_1().flex_col().items_center().justify_center().gap_3().pb(px(space)).child(icons::icon(icons::BELL_FILL, 40.0, t::MUTED)).child(div().text_size(px(17.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::TEXT)).child(tr("Nothing yet"))))
            .into_any_element();
    }
    let mut lines: Vec<AnyElement> = asks.into_iter().map(|r| asks_row(view, servers, r, cx)).collect();
    for g in &groups {
        let all = g["rows"].as_array().map_or(&[][..], Vec::as_slice);
        let short = g["short"].as_u64().filter(|_| !ALL.load(Relaxed)).map(|n| n as usize);
        lines.push(bold(div()).flex_none().px_4().pt_4().pb_1().text_size(px(17.0)).text_color(rgb(t::TEXT)).child(text(g, "title").to_string()).into_any_element());
        lines.extend(all.iter().take(short.unwrap_or(usize::MAX)).map(|r| row(view, servers, r, cx)));
        if short.is_some() {
            lines.push(more(cx));
        }
    }
    let area = div().id("phone-notices").size_full().flex().flex_col().pb(px(space)).overflow_y_scroll().children(lines);
    page.child(ui::with_bar("phone-notices-bar", area).flex_1()).into_any_element()
}

fn bold(d: gpui::Div) -> gpui::Div {
    d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
}

fn more(cx: &mut Context<Client>) -> AnyElement {
    div()
        .id("notices-more")
        .role(gpui::Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .min_h(px(48.0))
        .cursor_pointer()
        .text_size(px(15.0))
        .text_color(rgb(t::MUTED))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(tr("Show more"))
        .child(icons::icon(icons::CARET_DOWN_BOLD, 14.0, t::MUTED))
        .on_release(cx.listener(|_, _, _, cx| {
            ALL.store(true, Relaxed);
            cx.notify();
        }))
        .into_any_element()
}

fn dot() -> gpui::Div {
    div().flex_none().size(px(9.0)).rounded_full().bg(rgb(t::ACCENT))
}

fn line(id: String, unread: bool, said: String) -> crate::fade::Fade {
    crate::fade::fill(div().id(gpui::SharedString::from(id)).role(gpui::Role::Button).aria_label(if unread { gryt_core::trf!("{name}, unread", name = said) } else { said }), gpui::transparent_black(), rgb(t::NEUTRAL_4))
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .px_4()
        .py(px(9.0))
        .cursor_pointer()
}

fn asks_row(view: &Shared, servers: &[Server], asks: &Value, cx: &mut Context<Client>) -> AnyElement {
    let people: Vec<(&str, &str)> = asks["people"].as_array().into_iter().flatten().map(|p| (text(p, "host"), text(p, "id"))).collect();
    let (title, who, unread) = (text(asks, "title").to_string(), text(asks, "line").to_string(), asks["unread"] == true);
    let open = asks.clone();
    line(format!("notices-{}", text(asks, "kind")), unread, format!("{title}, {who}"))
        .child(faces(view, servers, &people))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(bold(div()).text_size(px(16.0)).text_color(rgb(t::TEXT)).child(title))
                .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(15.0)).text_color(rgb(t::MUTED)).child(who)),
        )
        .children(unread.then(dot))
        .child(icons::icon(icons::CARET_RIGHT_BOLD, 16.0, t::MUTED))
        .on_release(cx.listener(move |this, _, _, cx| {
            this.open_asks(&open);
            cx.notify();
        }))
        .into_any_element()
}

fn row(view: &Shared, servers: &[Server], item: &Value, cx: &mut Context<Client>) -> AnyElement {
    let (host, unread) = (text(item, "host"), item["read"] == false);
    let parts: Vec<(String, bool)> = item["parts"].as_array().into_iter().flatten().map(|p| (crate::emoji::shortcodes(text(p, "text")).into_owned(), p["bold"] == true)).collect();
    let age = format!(" {}", text(item, "age"));
    let said: String = parts.iter().map(|(s, _)| s.as_str()).chain([age.as_str()]).collect();
    let picture = item["picture"]["id"].as_str().map(|id| {
        let url = crate::sealed_files::url(id).or_else(|| crate::file_url_on(view, host, id, true));
        let frame = div().flex_none().w(px(44.0)).h(px(56.0)).rounded(px(8.0)).overflow_hidden().bg(rgb(t::NEUTRAL_4));
        frame.children(url.and_then(|u| crate::images::cache().get(&u)).map(|p| gpui::img(p).size_full().object_fit(gpui::ObjectFit::Cover)))
    });
    let open = item.clone();
    line(format!("notice-{}", text(item, "id")), unread, said)
        .child(face(view, servers, item))
        .child(div().flex_1().min_w(px(0.0)).text_size(px(15.5)).line_height(px(20.0)).text_color(rgb(t::TEXT)).child(crate::discord_import::rich_and(&parts, &age)))
        .children(picture)
        .children(unread.then(dot))
        .on_release(cx.listener(move |this, _, _, cx| {
            this.open_notice(&open);
            cx.notify();
        }))
        .into_any_element()
}

fn face(view: &Shared, servers: &[Server], item: &Value) -> AnyElement {
    let host = text(item, "host");
    let disc = |fill: u32, glyph: &'static str, ink: u32| div().flex().flex_none().size(px(FACE)).items_center().justify_center().rounded_full().bg(rgb(fill)).child(icons::icon(glyph, 26.0, ink)).into_any_element();
    let badge = match text(item, "badge") {
        "security" => return disc(t::DANGER, icons::WARNING_FILL, t::ON_DANGER),
        "device" => return disc(t::NEUTRAL_4, icons::DEVICES_FILL, t::TEXT),
        "mention" => Some((t::ACCENT, icons::AT_BOLD, t::ON_ACCENT)),
        "reply" => Some((t::ACCENT, icons::ARROW_BEND_UP_LEFT_BOLD, t::ON_ACCENT)),
        "thread" => Some((t::ACCENT, icons::CHATS_TEARDROP_FILL, t::ON_ACCENT)),
        "invite" => Some((t::ACCENT, icons::LINK_FILL, t::ON_ACCENT)),
        "call" => Some((t::DANGER, icons::PHONE_FILL, t::ON_DANGER)),
        "reaction" => Some((t::DANGER, icons::HEART_FILL, t::ON_DANGER)),
        _ => None,
    };
    let people: Vec<(&str, &str)> = item["people"].as_array().into_iter().flatten().filter_map(|id| Some((host, id.as_str()?))).collect();
    let ring = |(fill, glyph, ink): (u32, &'static str, u32)| {
        div().absolute().right(px(-4.0)).bottom(px(-4.0)).p(px(2.0)).rounded_full().bg(rgb(t::BG)).child(div().flex().size(px(22.0)).items_center().justify_center().rounded_full().bg(rgb(fill)).child(icons::icon(glyph, 13.0, ink)))
    };
    div().relative().flex().flex_none().child(faces(view, servers, &people)).children(badge.map(ring)).into_any_element()
}

fn faces(view: &Shared, servers: &[Server], people: &[(&str, &str)]) -> AnyElement {
    let one = |&(host, id): &(&str, &str), size: f32| {
        let find = |st: &Shared| st.members.iter().find(|m| m.id == id).map(|m| (m.name.clone(), m.worn.clone(), m.avatar.clone()));
        let who = if host == view.host { find(view) } else { servers.iter().find(|s| s.host == host).and_then(|s| find(&s.shared.lock().expect("ui state"))) };
        let (name, worn, picture) = who.unwrap_or_default();
        crate::dm_list::disc(view, host, &name, worn.as_deref(), picture.as_deref(), id, size)
    };
    match people {
        [a, b, ..] => {
            let small = FACE * 0.68;
            div()
                .relative()
                .flex_none()
                .size(px(FACE))
                .child(div().absolute().top_0().left_0().child(one(a, small)))
                .child(div().absolute().right_0().bottom_0().p(px(2.0)).rounded_full().bg(rgb(t::BG)).child(one(b, small)))
                .into_any_element()
        }
        [a] => one(a, FACE),
        [] => one(&("", ""), FACE),
    }
}
