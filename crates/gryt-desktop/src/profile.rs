use gryt_core::lang::{Msg, msg, tr};
use crate::user_settings::container;
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::profile_settings as ps;
use gryt_core::session::Command;
use std::sync::Mutex;

static TAB: Mutex<String> = Mutex::new(String::new());
static ACTIVITY: std::sync::LazyLock<Mutex<String>> =
    std::sync::LazyLock::new(|| Mutex::new(crate::local_store::get_item("activity").unwrap_or_default()));
static SYNCED: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static COPIED_UNTIL: Mutex<i64> = Mutex::new(0);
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

pub fn dirty(c: &Client, cx: &gpui::App) -> bool {
    let tab = tab();
    ps::nickname_to_save(c.profile_name.read(cx).text(), &nickname_here(c, &tab)).is_some()
        || ps::activity_to_save(c.profile_activity.read(cx).text(), &ACTIVITY.lock().expect("activity")).is_some()
}

pub fn save(c: &mut Client, cx: &mut Context<Client>) {
    save_name(c, cx);
    save_activity(c, cx);
}

pub fn revert(c: &mut Client, cx: &mut Context<Client>) {
    let name = nickname_here(c, &tab());
    let activity = ACTIVITY.lock().expect("activity").clone();
    c.profile_name.update(cx, |f, cx| f.set_text_quietly(name, cx));
    c.profile_activity.update(cx, |f, cx| f.set_text_quietly(activity, cx));
}

pub fn footer(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    crate::server_details::save_footer(false, dirty(c, cx), revert, save, cx)
}

static ASK_CLOSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn ask_close(c: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    let profile = c.shared.lock().expect("ui state").user_settings.as_deref().map(|t| gryt_core::user_settings::resolve(t).0) == Some("profile");
    if profile && dirty(c, cx) {
        ASK_CLOSE.store(true, std::sync::atomic::Ordering::Relaxed);
    } else {
        crate::user_settings::close(c, window, cx);
    }
}

pub fn discard_confirm(_c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !ASK_CLOSE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let discard = cx.listener(|this, _, window, cx| {
        ASK_CLOSE.store(false, std::sync::atomic::Ordering::Relaxed);
        revert(this, cx);
        crate::user_settings::close(this, window, cx);
        cx.notify();
    });
    let keep = cx.listener(|_, _, _, cx| {
        ASK_CLOSE.store(false, std::sync::atomic::Ordering::Relaxed);
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("profile-discard", tr(DISCARD_TITLE), tr(crate::server_details::DISCARD), Box::new(discard), Box::new(keep));
    c.tone = ui::Tone::Danger;
    c.cancel_label = tr(crate::server_details::KEEP_EDITING).into();
    Some(crate::confirm_dialog::confirm(c))
}

const DISCARD_TITLE: Msg = msg("Discard your profile changes?");

pub fn save_activity(c: &mut Client, cx: &mut Context<Client>) {
    let draft = c.profile_activity.read(cx).text().to_string();
    let Some(next) = ps::activity_to_save(&draft, &ACTIVITY.lock().expect("activity")) else { return };
    *ACTIVITY.lock().expect("activity") = next.clone();
    crate::local_store::set_item("activity", next);
    push_activity(c);
}

pub fn set_activity(c: &Client, line: String) {
    *ACTIVITY.lock().expect("activity") = line.clone();
    crate::local_store::set_item("activity", line);
    push_activity(c);
}

pub fn push_activity(c: &Client) {
    let typed = ACTIVITY.lock().expect("activity").clone();
    let card = crate::rich_presence::card();
    let line = gryt_core::watched_programs::effective_activity(card.as_ref().map(|c| c.name.as_str()), &crate::watched_programs::playing(), &typed);
    let rich = card.and_then(|c| serde_json::to_value(c).ok());
    let mut sent = SENT.lock().expect("activity");
    let key = rich.as_ref().map_or(line.clone(), |r| format!("{line}\u{0}{r}"));
    if *sent == key {
        return;
    }
    *sent = key;
    for s in &c.servers {
        let _ = s.commands.send(Command::Presence { activity: line.clone(), rich: rich.clone() });
    }
}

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

static REMOVE_CONFIRM: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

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
    let mut confirm = crate::confirm_dialog::Confirm::new("profile-remove-confirm", tr(ps::REMOVE_TITLE), tr(ps::REMOVE), Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(ps::remove_description(label.as_deref())).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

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

fn server_select(list: Vec<(String, String)>, active: &str, cx: &mut Context<Client>) -> AnyElement {
    use std::sync::atomic::Ordering;
    let open = SELECT_OPEN.load(Ordering::Relaxed);
    let current = list.iter().find(|(v, _)| v == active).map(|(_, l)| l.clone()).unwrap_or_else(|| tr(ps::WHICH_SERVER).into());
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
        .on_mouse_down(MouseButton::Left, cx.listener(|_, e: &gpui::MouseDownEvent, _, cx| {
            if !SELECT_OPEN.fetch_xor(true, Ordering::Relaxed) {
                crate::ui::menu_pressed(e.position);
            }
            cx.notify();
        }));
    let rows = list.len();
    let menu = open.then(|| {
        div()
            .flex()
            .flex_col()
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
                    .on_pick(cx.listener(move |this, _, _, cx| {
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
        .child(div().relative().child(trigger).children(menu.map(|m| gpui::deferred(crate::select::dropdown("profile-server-select", rows, None, m)).with_priority(1))))
        .into_any_element()
}

fn tabs(c: &Client, active: &str, cx: &mut Context<Client>) -> AnyElement {
    let mut list: Vec<(String, String)> = vec![("all".into(), tr(ps::ALL_SERVERS).into())];
    list.extend(c.servers.iter().map(|s| (s.host.clone(), server_name(c, &s.host))));
    if c.servers.len() >= ps::SERVERS_BEFORE_DROPDOWN {
        return server_select(list, active, cx);
    }
    div()
        .flex()
        .justify_center()
        .py_1()
        .child(crate::ui::tab_list().children(list.into_iter().enumerate().map(|(i, (value, label))| {
            crate::ui::tab(("profile-tab", i), label, value == active).on_release(
                cx.listener(move |this, _, _, cx| {
                    set_tab(this, &value);
                    cx.notify();
                }),
            )
        })))
        .into_any_element()
}

fn editor(c: &Client, tab: &str, cx: &mut Context<Client>) -> AnyElement {
    let all = tab == "all";
    let label = if all { (!c.servers.is_empty()).then(|| tr(ps::APPLIES_TO_ALL).to_string()) } else { Some(server_name(c, tab)) };
    let draft = c.profile_name.read(cx).text().to_string();
    let avatar_file = c.servers.iter().find(|s| s.host == tab).and_then(|s| {
        let st = s.shared.lock().expect("ui state");
        let file = st.members.iter().find(|m| m.id == st.me).and_then(|m| m.avatar.clone())?;
        st.file_url(&file, true)
    });
    let stored = crate::avatar_store::image();
    let stored_none = stored.is_none();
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
    let moving = c.servers.iter().find(|s| s.host == tab || (all && stored_none)).and_then(|s| {
        let st = s.shared.lock().expect("ui state");
        let row = st.members.iter().find(|m| m.id == st.me)?;
        crate::member_card::moving_face(&st, row, picture.clone().or_else(|| st.avatar_url(&st.me).and_then(|url| crate::images::cache().get(&url))))
    });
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
                        .tooltip(ui::tip(tr(ps::BEST_SIZE)))
                        .child(match moving {
                            Some(face) => ui::avatar_frame(96.0).child(face).into_any_element(),
                            None => ui::avatar_for(&draft, worn.as_deref(), picture, 96.0).into_any_element(),
                        })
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
                        .on_release(cx.listener(|_, _, _, cx| {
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
            let button = ui::button("profile-remove-avatar", ui::Tone::Primary, ui::Size::Small).child(tr(ps::REMOVE_AVATAR));
            if working {
                return ui::off(button);
            }
            let label = label.clone();
            button.on_release(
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
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(tr(ps::NICKNAME))))
                    .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(if all { tr(ps::MAIN_IDENTITY).to_string() } else { ps::seen_on(&server_name(c, tab)) })))
                    .child(c.profile_name.clone()),
            ),
        )
        .into_any_element()
}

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
        .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, if busy { t::MUTED } else { t::ON_ACCENT }))
        .child(crate::ui::lift(if busy { ps::COPYING } else { tr(ps::USE_EVERYWHERE) }));
    let button = if busy {
        ui::off(button)
    } else {
        button.on_release(cx.listener(move |this, _, _, cx| {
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
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr(ps::NAME_STAYS)))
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
        .child(div().relative().child(editor(c, &tab, cx)).child(crate::tour::anchor("profile-editor")))
        .children(copy_outward(c, &tab, cx))
        .children((tab == "all" && c.servers.iter().any(live)).then(|| {
            let syncing = crate::avatar_change::SYNCING.load(std::sync::atomic::Ordering::Relaxed);
            let button = ui::button("profile-sync", ui::Tone::Primary, ui::Size::Small)
                .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, if busy() { t::MUTED } else { t::ON_ACCENT }))
                .child(crate::ui::lift(if syncing { ps::SYNCING } else { tr(ps::SYNC) }));
            let button = if busy() {
                ui::off(button)
            } else {
                button.on_release(cx.listener(|this, _, _, cx| {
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
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift(tr(ps::ACTIVITY))))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(tr(ps::ACTIVITY_TEXT))))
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
                        .child(div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift(tr(gryt_core::watched_programs::SECTION_TITLE))))
                        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(tr(ps::PLAYING_TEXT)))),
                )
                .children(crate::rich_presence_page::section(c, cx))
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
                        .aria_label(if copied { tr(ps::COPIED_TIP) } else { tr(ps::COPY_USER_ID) })
                        .flex_none()
                        .tooltip(ui::tip(if copied { tr(ps::COPIED_TIP) } else { tr(ps::COPY_USER_ID) }))
                        .child(icons::icon(if copied { icons::CHECK_REGULAR } else { icons::COPY_FILL }, 12.0, t::TEXT))
                        .on_release(cx.listener(|_, _, _, cx| {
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
