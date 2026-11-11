//! `ProfileSettings`: the name and the activity line, per server or for all
//! of them. Avatars, the owl designer and "What you're playing" aren't here.

use crate::user_settings::container;
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};
use gryt_core::profile_settings as ps;
use gryt_core::session::Command;
use std::sync::Mutex;

/// The tab on screen: "all", or a server's host.
static TAB: Mutex<String> = Mutex::new(String::new());
/// `activity` from `useSettings`. Gryt stores it; here it's memory.
static ACTIVITY: Mutex<String> = Mutex::new(String::new());
/// What each field was last filled from, so a change outside it (another tab,
/// a save) refills it the way `useEffect(() => setDraft(nickname))` does.
static SYNCED: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static COPIED_UNTIL: Mutex<i64> = Mutex::new(0);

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
    for s in &c.servers {
        let _ = s.commands.send(Command::Activity(next.clone()));
    }
}

/// "Sync to all servers": the name to every server. Gryt sends the designed
/// owl with it, which this port has none of, so it's the name alone.
fn sync_all(c: &Client) {
    for s in &c.servers {
        let _ = s.commands.send(Command::Nickname(c.session.nickname.clone()));
    }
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

/// `Tabs.List` with a tab per server, centred.
fn tabs(c: &Client, active: &str, cx: &mut Context<Client>) -> AnyElement {
    let mut list: Vec<(String, String)> = vec![("all".into(), ps::ALL_SERVERS.into())];
    list.extend(c.servers.iter().map(|s| (s.host.clone(), server_name(c, &s.host))));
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
    let picture = avatar_file.as_deref().and_then(|url| crate::images::cache().get(url));
    let worn = c.servers.iter().find(|s| s.host == tab).and_then(|s| {
        let st = s.shared.lock().expect("ui state");
        st.worn_of(&st.me).map(String::from)
    });
    div()
        .flex()
        .flex_col()
        .gap_6()
        .items_center()
        .pt_2()
        .children(label.map(|l| div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::FONT_BODY_MEDIUM).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(l))))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("profile-avatar")
                        .relative()
                        .cursor_pointer()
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
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            crate::avatar_change::choose(this, current_tab(), cx);
                            cx.notify();
                        })),
                )
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(ps::avatar_hint(
                    crate::avatar_change::UPLOADING.load(std::sync::atomic::Ordering::Relaxed),
                    crate::avatar_change::REMOVING.load(std::sync::atomic::Ordering::Relaxed),
                )))),
        )
        .children(avatar_file.map(|_| {
            ui::button("profile-remove-avatar", ui::Tone::Primary, ui::Size::Small).child(ps::REMOVE_AVATAR).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    crate::avatar_change::remove(this, &current_tab());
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
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::FONT_BODY_MEDIUM).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(ps::NICKNAME)))
                    .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(if all { ps::MAIN_IDENTITY.to_string() } else { ps::seen_on(&server_name(c, tab)) })))
                    .child(c.profile_name.clone()),
            ),
        )
        .into_any_element()
}

pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let tab = tab();
    refill(c, &tab, cx);
    let copied = crate::now_ms() < *COPIED_UNTIL.lock().expect("copied");
    container()
        .child(crate::user_settings::heading(ps::TITLE))
        .children((!c.servers.is_empty()).then(|| tabs(c, &tab, cx)))
        .child(editor(c, &tab, cx))
        .children((tab == "all" && !c.servers.is_empty()).then(|| {
            div().flex().justify_center().pt_1().child(
                ui::button("profile-sync", ui::Tone::Primary, ui::Size::Small)
                    .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, t::ON_ACCENT))
                    .child(crate::ui::lift(ps::SYNC))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        sync_all(this);
                        cx.notify();
                    })),
            )
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD).child(ui::lift(ps::ACTIVITY)))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(ps::ACTIVITY_TEXT)))
                .child(c.profile_activity.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .pt_4()
                .child(div().text_size(px(t::TEXT_XS)).font_family(t::FONT_MONO).child(ps::EPHEMERAL_DEVICE_ID))
                .child(
                    ui::icon_button("profile-copy-id", ui::Tone::Ghost, ui::Size::XSmall)
                        .flex_none()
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
