//! `ProfileSettings`: the name and the activity line, per server or for all
//! of them, and "What you're playing", which has the programs you add but not Rich Presence yet.

use crate::user_settings::container;
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::profile_settings as ps;
use gryt_core::session::Command;
use std::sync::Mutex;

/// The tab on screen: "all", or a server's host.
static TAB: Mutex<String> = Mutex::new(String::new());
/// `activity` from `useSettings`, kept under the same key.
static ACTIVITY: std::sync::LazyLock<Mutex<String>> =
    std::sync::LazyLock::new(|| Mutex::new(crate::local_store::get_item("activity").unwrap_or_default()));
/// What each field was last filled from, so a change outside it (another tab,
/// a save) refills it the way `useEffect(() => setDraft(nickname))` does.
static SYNCED: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static COPIED_UNTIL: Mutex<i64> = Mutex::new(0);
/// The line servers were last told, which is `effectiveActivity` and not always the typed one.
static SENT: Mutex<String> = Mutex::new(String::new());

pub fn current_tab() -> String {
    tab()
}

fn tab() -> String {
    let t = TAB.lock().expect("tab").clone();
    if t.is_empty() { "all".into() } else { t }
}

pub fn set_tab(c: &Client, to: &str) {
    *TAB.lock().expect("tab") = if c.servers.iter().any(|s| s.host == to) { to.to_string() } else { "all".into() };
}

/// The name this tab shows: what that server's member list has for you,
/// or the one every new server gets.
fn nickname_here(c: &Client, tab: &str) -> String {
    c.servers
        .iter()
        .find(|s| s.host == tab)
        .and_then(|s| {
            let st = s.shared.lock().expect("ui state");
            st.members.iter().find(|m| m.id == st.me).map(|m| m.name.clone())
        })
        .unwrap_or_else(|| c.session.nickname.clone())
}

fn server_name(c: &Client, host: &str) -> String {
    c.servers
        .iter()
        .find(|s| s.host == host)
        .map(|s| s.shared.lock().expect("ui state").server.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| host.to_string())
}

/// `handleSaveNickname`. All Servers changes the name new servers get and
/// tells every server; a server's tab tells that one only.
pub fn save_name(c: &mut Client, cx: &mut Context<Client>) {
    let tab = tab();
    let draft = c.profile_name.read(cx).text().to_string();
    let Some(name) = ps::nickname_to_save(&draft, &nickname_here(c, &tab)) else { return };
    if tab == "all" {
        c.session.nickname = name.clone();
        crate::user_store_file::set("nickname", serde_json::json!(name));
    }
    for s in c.servers.iter().filter(|s| tab == "all" || s.host == tab) {
        let _ = s.commands.send(Command::Nickname(name.clone()));
    }
    c.profile_name.update(cx, |f, cx| f.set_text_quietly(name.clone(), cx));
    SYNCED.lock().expect("synced").0 = format!("{tab}\u{0}{name}");
}

/// `ActivityField`'s save: the line goes to every server.
pub fn save_activity(c: &mut Client, cx: &mut Context<Client>) {
    let draft = c.profile_activity.read(cx).text().to_string();
    let Some(next) = ps::activity_to_save(&draft, &ACTIVITY.lock().expect("activity")) else { return };
    *ACTIVITY.lock().expect("activity") = next.clone();
    crate::local_store::set_item("activity", next);
    push_activity(c);
}

/// `setActivity` from an addon: the typed line, stored and sent, as `updateActivity` does.
pub fn set_activity(c: &Client, line: String) {
    *ACTIVITY.lock().expect("activity") = line.clone();
    crate::local_store::set_item("activity", line);
    push_activity(c);
}

/// Tells every server the line when it changed: a watched program running wins over the typed one.
pub fn push_activity(c: &Client) {
    let typed = ACTIVITY.lock().expect("activity").clone();
    let line = gryt_core::watched_programs::effective_activity(None, &crate::watched_programs::playing(), &typed);
    let mut sent = SENT.lock().expect("activity");
    if *sent == line {
        return;
    }
    *sent = line.clone();
    for s in &c.servers {
        let _ = s.commands.send(Command::Activity(line.clone()));
    }
}

/// "Sync to all servers": the name and the designed owl to every server, the owl sent even
/// when there's none, so a server holding a dropped look lets it go.
fn sync_all(c: &Client) {
    if busy() {
        return;
    }
    let worn = crate::local_store::get_item(gryt_core::owl_designer::STORED_WORN_KEY).filter(|w| !w.is_empty());
    for s in c.servers.iter().filter(|s| live(s)) {
        let payload = serde_json::json!({ "nickname": c.session.nickname, "avatarWorn": worn });
        let _ = s.commands.send(Command::ProfileUpdate(payload));
    }
    crate::avatar_change::sync_stored(c);
}

fn live(s: &crate::Server) -> bool {
    s.shared.lock().expect("ui state").link == gryt_core::server_ring::Link::Up
}

fn busy() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    crate::avatar_change::SYNCING.load(Relaxed) || crate::avatar_change::UPLOADING.load(Relaxed) || crate::avatar_change::REMOVING.load(Relaxed)
}

/// The tab whose Remove avatar is waiting on its confirm, with the label the editor shows.
/// On All Servers that label is the heading, so the line says "from Changes apply to all servers" (GRYT-2377).
static REMOVE_CONFIRM: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

/// `ProfileEditor`'s `ConfirmDialog`.
pub fn remove_confirm(_c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (tab, label) = REMOVE_CONFIRM.lock().expect("confirm").clone()?;
    let on_confirm = cx.listener(move |this, _, _, cx| {
        *REMOVE_CONFIRM.lock().expect("confirm") = None;
        crate::avatar_change::remove(this, &tab);
        cx.notify();
    });
    let on_cancel = cx.listener(|_, _, _, cx| {
        *REMOVE_CONFIRM.lock().expect("confirm") = None;
        cx.notify();
    });
    let mut confirm = crate::confirm_dialog::Confirm::new("profile-remove-confirm", ps::REMOVE_TITLE, ps::REMOVE, Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(ps::remove_description(label.as_deref())).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

/// Refills a field when what it shows changed under it, and leaves it alone
/// while somebody is typing in it.
fn refill(c: &Client, tab: &str, cx: &mut Context<Client>) {
    let name_key = format!("{tab}\u{0}{}", nickname_here(c, tab));
    let activity = ACTIVITY.lock().expect("activity").clone();
    let mut synced = SYNCED.lock().expect("synced");
    if synced.0 != name_key {
        synced.0 = name_key;
        let name = nickname_here(c, tab);
        c.profile_name.update(cx, |f, cx| f.set_text_quietly(name, cx));
    }
    if synced.1 != activity {
        synced.1 = activity.clone();
        c.profile_activity.update(cx, |f, cx| f.set_text_quietly(activity, cx));
    }
}

static SELECT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Past a handful of servers the tabs run off the panel, so a `Select` holds them instead.
fn server_select(list: Vec<(String, String)>, active: &str, cx: &mut Context<Client>) -> AnyElement {
    use std::sync::atomic::Ordering;
    let open = SELECT_OPEN.load(Ordering::Relaxed);
    let current = list.iter().find(|(v, _)| v == active).map(|(_, l)| l.clone()).unwrap_or_else(|| ps::WHICH_SERVER.into());
    let trigger = div()
        .id("profile-server-select")
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .min_w(px(220.0))
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(current)
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            SELECT_OPEN.fetch_xor(true, Ordering::Relaxed);
            cx.notify();
        }));
    let menu = open.then(|| {
        div()
            .absolute()
            .top(px(48.0))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            .children(list.into_iter().enumerate().map(|(i, (value, label))| {
                let on = value == active;
                div()
                    .id(("profile-server-option", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .child(label)
                    .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        SELECT_OPEN.store(false, Ordering::Relaxed);
                        set_tab(this, &value);
                        cx.notify();
                    }))
            }))
    });
    div()
        .flex()
        .justify_center()
        .py_1()
        .child(div().relative().child(trigger).children(menu.map(|m| gpui::deferred(m).with_priority(1))))
        .into_any_element()
}

/// `Tabs.List` with a tab per server, centred.
fn tabs(c: &Client, active: &str, cx: &mut Context<Client>) -> AnyElement {
    let mut list: Vec<(String, String)> = vec![("all".into(), ps::ALL_SERVERS.into())];
    list.extend(c.servers.iter().map(|s| (s.host.clone(), server_name(c, &s.host))));
    if c.servers.len() >= ps::SERVERS_BEFORE_DROPDOWN {
        return server_select(list, active, cx);
    }
    div()
        .flex()
        .justify_center()
        .py_1()
        .child(crate::ui::tab_list().children(list.into_iter().enumerate().map(|(i, (value, label))| {
            crate::ui::tab(("profile-tab", i), label, value == active).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    set_tab(this, &value);
                    cx.notify();
                }),
            )
        })))
        .into_any_element()
}

/// `ProfileEditor`.
fn editor(c: &Client, tab: &str, cx: &mut Context<Client>) -> AnyElement {
    let all = tab == "all";
    let label = if all { (!c.servers.is_empty()).then(|| ps::APPLIES_TO_ALL.to_string()) } else { Some(server_name(c, tab)) };
    // From the box, not what's saved: the name is the owl's seed.
    let draft = c.profile_name.read(cx).text().to_string();
    let avatar_file = c.servers.iter().find(|s| s.host == tab).and_then(|s| {
        let st = s.shared.lock().expect("ui state");
        let file = st.members.iter().find(|m| m.id == st.me).and_then(|m| m.avatar.clone())?;
        st.file_url(&file, true)
    });
    // A server with no picture of yours shows this device's, as `allServerAvatarUrl` does.
    let stored = crate::avatar_store::image();
    let has_picture = avatar_file.is_some() || stored.is_some();
    let picture = match avatar_file.as_deref() {
        Some(url) => crate::images::cache().get(url),
        None => stored,
    };
    let worn = c
        .servers
        .iter()
        .find(|s| s.host == tab)
        .and_then(|s| {
            let st = s.shared.lock().expect("ui state");
            st.worn_of(&st.me).map(String::from)
        })
        .or_else(|| crate::local_store::get_item(gryt_core::owl_designer::STORED_WORN_KEY).filter(|w| !w.is_empty()));
    let working = crate::avatar_change::UPLOADING.load(std::sync::atomic::Ordering::Relaxed) || crate::avatar_change::REMOVING.load(std::sync::atomic::Ordering::Relaxed);
    div()
        .flex()
        .flex_col()
        .gap_6()
        .items_center()
        .pt_2()
        .children(label.clone().map(|l| div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(l))))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .opacity(if working { 0.6 } else { 1.0 })
                .child(
                    div()
                        .id("profile-avatar")
                        .relative()
                        .when(!working, |d| d.cursor_pointer())
                        .tooltip(ui::tip(ps::BEST_SIZE))
                        .child(ui::avatar_for(&draft, worn.as_deref(), picture, 96.0))
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .right_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(28.0))
                                .rounded_full()
                                .bg(rgb(t::ACCENT_9))
                                .shadow_sm()
                                .child(icons::icon(icons::CAMERA_FILL, 14.0, t::ON_ACCENT)),
                        )
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            if !crate::avatar_change::UPLOADING.load(std::sync::atomic::Ordering::Relaxed) {
                                crate::owl_designer::open(current_tab());
                            }
                            cx.notify();
                        })),
                )
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(ps::avatar_hint(
                    crate::avatar_change::UPLOADING.load(std::sync::atomic::Ordering::Relaxed),
                    crate::avatar_change::REMOVING.load(std::sync::atomic::Ordering::Relaxed),
                )))),
        )
        .children(has_picture.then(|| {
            let button = ui::button("profile-remove-avatar", ui::Tone::Primary, ui::Size::Small).child(ps::REMOVE_AVATAR);
            if working {
                return button.opacity(0.5);
            }
            let label = label.clone();
            button.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    *REMOVE_CONFIRM.lock().expect("confirm") = Some((current_tab(), label.clone()));
                    cx.notify();
                }),
            )
        }))
        .child(
            div().flex().justify_center().w_full().child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w_full()
                    .max_w(px(400.0))
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(ps::NICKNAME)))
                    .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(if all { ps::MAIN_IDENTITY.to_string() } else { ps::seen_on(&server_name(c, tab)) })))
                    .child(c.profile_name.clone()),
            ),
        )
        .into_any_element()
}

/// "Use this avatar everywhere", on a server's tab when that server has a picture of its own and
/// there's somewhere else to put it.
fn copy_outward(c: &Client, tab: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    if tab == "all" || c.servers.len() < 2 {
        return None;
    }
    let server = c.servers.iter().find(|s| s.host == tab)?;
    let has_own = {
        let st = server.shared.lock().expect("ui state");
        st.members.iter().find(|m| m.id == st.me).is_some_and(|m| m.avatar.is_some())
    };
    if !has_own {
        return None;
    }
    let busy = crate::avatar_change::UPLOADING.load(std::sync::atomic::Ordering::Relaxed);
    let host = tab.to_string();
    let button = ui::button("profile-copy-avatar", ui::Tone::Primary, ui::Size::Small)
        .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, t::ON_ACCENT))
        .child(crate::ui::lift(if busy { ps::COPYING } else { ps::USE_EVERYWHERE }));
    let button = if busy {
        button.opacity(0.5)
    } else {
        button.on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            crate::avatar_change::copy_everywhere(this, &host);
            cx.notify();
        }))
    };
    Some(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .pt_1()
            .child(button)
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ps::NAME_STAYS))
            .into_any_element(),
    )
}

pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let tab = tab();
    refill(c, &tab, cx);
    let copied = crate::now_ms() < *COPIED_UNTIL.lock().expect("copied");
    container()
        .child(crate::user_settings::heading(ps::TITLE))
        .children((!c.servers.is_empty()).then(|| tabs(c, &tab, cx)))
        .child(editor(c, &tab, cx))
        .children(copy_outward(c, &tab, cx))
        .children((tab == "all" && c.servers.iter().any(live)).then(|| {
            let syncing = crate::avatar_change::SYNCING.load(std::sync::atomic::Ordering::Relaxed);
            let button = ui::button("profile-sync", ui::Tone::Primary, ui::Size::Small)
                .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, t::ON_ACCENT))
                .child(crate::ui::lift(if syncing { ps::SYNCING } else { ps::SYNC }));
            let button = if busy() {
                button.opacity(0.5)
            } else {
                button.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    sync_all(this);
                    cx.notify();
                }))
            };
            div().flex().justify_center().pt_1().child(button)
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift(ps::ACTIVITY)))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(ps::ACTIVITY_TEXT)))
                .child(c.profile_activity.clone()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift(gryt_core::watched_programs::SECTION_TITLE)))
                        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(ps::PLAYING_TEXT))),
                )
                .child(crate::watched_programs::section(c, cx)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .pt_4()
                .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_mono()).child(ps::EPHEMERAL_DEVICE_ID))
                .child(
                    ui::icon_button("profile-copy-id", ui::Tone::Ghost, ui::Size::XSmall)
                        .aria_label(if copied { ps::COPIED_TIP } else { ps::COPY_USER_ID })
                        .flex_none()
                        .tooltip(ui::tip(if copied { ps::COPIED_TIP } else { ps::COPY_USER_ID }))
                        .child(icons::icon(if copied { icons::CHECK_REGULAR } else { icons::COPY_FILL }, 12.0, t::TEXT))
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(ps::EPHEMERAL_DEVICE_ID.into()));
                            *COPIED_UNTIL.lock().expect("copied") = crate::now_ms() + 2000;
                            std::thread::spawn(|| {
                                std::thread::sleep(std::time::Duration::from_millis(2050));
                                crate::wake();
                            });
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}
