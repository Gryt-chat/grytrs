use gryt_core::lang::tr;
use gryt_core::trf;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::accounts::{self, Entry};
use crate::sidebar_menu::{item_in, rule, submenu_with};
use crate::theme::rgb;
use crate::ui::Release;
use crate::{icons, theme as t, toasts, ui, Client};

const FACE: f32 = 36.0;
const WIDTH: f32 = 288.0;
const TALLEST: f32 = 420.0;

#[derive(Clone)]
struct Known {
    entry: Entry,
    picture: Option<Arc<gpui::Image>>,
    worn: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Ask {
    // Then this account, or the ways to add one.
    LeaveCall(Option<(Entry, Option<&'static str>)>),
    Add,
    Browser,
    Remove(Entry),
}

#[derive(Clone, Default)]
struct Page {
    known: Option<Vec<Known>>,
    menu: Option<(String, gpui::Point<gpui::Pixels>)>,
    ask: Option<Ask>,
    switching: Option<String>,
}

static PAGE: Mutex<Page> = Mutex::new(Page { known: None, menu: None, ask: None, switching: None });

fn page<T>(f: impl FnOnce(&mut Page) -> T) -> T {
    f(&mut PAGE.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

fn say(c: &Client, text: String) {
    toasts::push(&mut c.shared.lock().expect("ui state"), toasts::line("accounts", text, toasts::Tone::Bad, crate::now_ms()));
}

fn note_self() {
    // A new account keeps the address it signed in with until its certificate is there.
    if crate::account::pending().is_some() {
        return;
    }
    let name = crate::user_store_file::read().get("nickname", serde_json::json!("")).as_str().unwrap_or_default().to_string();
    accounts::note_self(&name, crate::account::profile().and_then(|p| p.email));
}

pub fn at_launch(c: &mut Client, cx: &mut Context<Client>) {
    std::thread::spawn(note_self);
    accounts::finish_removing();
    match accounts::take_then().as_deref() {
        Some("words") => crate::account_key::show_words(c),
        Some("sign-in") => crate::account::sign_in(c.shared.clone(), false, cx),
        _ => {}
    }
}

// Read once per time the menu opens: the names and faces are in the other accounts' files.
fn known() -> Vec<Known> {
    if let Some(known) = page(|p| p.known.clone()) {
        return known;
    }
    note_self();
    let read = |entry: Entry| {
        let (picture, worn) = accounts::with(&entry.id, || (crate::avatar_store::load(), crate::local_store::get_item(gryt_core::owl_designer::STORED_WORN_KEY)));
        Known { entry, picture, worn }
    };
    let mut all: Vec<Known> = accounts::all().into_iter().map(read).collect();
    all.sort_by_key(|k| k.entry.id != accounts::active());
    page(|p| p.known = Some(all.clone()));
    all
}

pub fn more_open() -> bool {
    page(|p| p.menu.is_some())
}

pub fn forget() {
    page(|p| p.known = None);
}

fn in_call(c: &Client) -> bool {
    c.call_server().0.lock().expect("ui state").in_voice.is_some()
}

fn close_menu(_: &Client) {
    page(|p| p.menu = None);
}

fn go(c: &mut Client, entry: &Entry, then: Option<&'static str>, cx: &mut Context<Client>) {
    c.close_account_menu();
    let (id, name) = (entry.id.clone(), shown_name(entry));
    if id == accounts::active() {
        page(|p| *p = Page::default());
        match then {
            Some("words") => crate::account_key::show_words(c),
            Some(_) => crate::account::sign_in(c.shared.clone(), false, cx),
            None => {}
        }
        return;
    }
    page(|p| (p.switching, p.ask, p.menu) = (Some(name), None, None));
    cx.spawn(async move |this, cx| {
        // One frame, so the window says what's happening before it closes.
        cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
        let Err(e) = accounts::switch(&id, then) else { return };
        let _ = this.update(cx, |c, cx| {
            page(|p| p.switching = None);
            say(c, e);
            cx.notify();
        });
    })
    .detach();
}

fn remove(c: &mut Client, entry: &Entry) {
    page(|p| p.ask = None);
    match accounts::remove(&entry.id) {
        Ok(()) => forget(),
        Err(e) => say(c, e),
    }
}

fn sign_out(c: &mut Client, id: &str) {
    if id == accounts::active() {
        return crate::account::sign_out(c.shared.clone());
    }
    match accounts::sign_out(id) {
        Ok(()) => forget(),
        Err(e) => say(c, e),
    }
}

fn shown_name(e: &Entry) -> String {
    if e.name.is_empty() { tr("Account").into() } else { e.name.clone() }
}

fn under(e: &Entry) -> String {
    match &e.mail {
        Some(mail) => mail.clone(),
        None if e.signed_out => tr("Signed out").into(),
        None => tr("Only on this PC").into(),
    }
}

fn line(text: String, size: f32, ink: u32) -> gpui::Div {
    div().w_full().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(size)).text_color(rgb(ink)).child(ui::lift(text))
}

fn row(ix: usize, known: &Known, cx: &mut Context<Client>) -> AnyElement {
    let entry = known.entry.clone();
    let (name, id) = (shown_name(&entry), entry.id.clone());
    let here = id == accounts::active();
    let pick = cx.listener(move |c, _, _, cx| {
        let then = entry.signed_out.then_some("sign-in");
        if entry.id != accounts::active() && in_call(c) {
            c.close_account_menu();
            page(|p| p.ask = Some(Ask::LeaveCall(Some((entry.clone(), then)))));
        } else {
            go(c, &entry, then, cx);
        }
        cx.notify();
    });
    let more = ui::icon_button(("account-more", ix), ui::Tone::Ghost, ui::Size::XSmall)
        .aria_label(trf!("More for {name}", name))
        .child(icons::icon(icons::DOTS_THREE_BOLD, 18.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_release(cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            page(|p| p.menu = Some((id.clone(), e.position)));
            cx.stop_propagation();
            cx.notify();
        }));
    div()
        .id(("account", ix))
        .role(gpui::Role::MenuItem)
        .aria_label(if here { trf!("{name}, in use", name) } else { name.clone() })
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.0))
        .pl(px(10.0))
        .pr_1()
        .py_2()
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(ui::avatar_for(&name, known.worn.as_deref(), known.picture.clone(), FACE).flex_none())
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .child(line(name, t::TEXT_SM, t::TEXT).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
                .child(line(under(&known.entry), t::TEXT_XS, t::MUTED)),
        )
        .children(here.then(|| icons::icon(icons::CHECK_BOLD, 16.0, t::ACCENT_11)))
        .child(more)
        .on_release(pick)
        .into_any_element()
}

fn add(cx: &mut Context<Client>) -> AnyElement {
    item_in("account-add", Some((icons::PLUS_BOLD, 14.0, 4.0)), tr("Add account").into(), t::TEXT, true, Client::close_account_menu, |c, _, _| {
        let ask = if in_call(c) { Ask::LeaveCall(None) } else { Ask::Add };
        page(|p| p.ask = Some(ask));
    }, cx)
}

fn faces(cx: &mut Context<Client>) -> Vec<AnyElement> {
    known().iter().enumerate().map(|(ix, k)| row(ix, k, cx)).collect()
}

pub fn rows(cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mut rows = faces(cx);
    rows.push(add(cx));
    rows
}

pub fn submenu(cx: &mut Context<Client>) -> AnyElement {
    let rows = faces(cx);
    let list = div().id("accounts-list").w_full().max_h(px(TALLEST)).overflow_y_scroll().flex().flex_col().children(rows).into_any_element();
    // The row sits near the bottom of the menu, so the popup grows upwards from it.
    submenu_with("account-menu-switch", crate::sidebar_menu::ACCOUNTS, Some((icons::ARROWS_LEFT_RIGHT_FILL, 14.0, 4.0)), tr("Switch account"), |d| d.bottom(px(-9.0)).ml(px(12.0)).w(px(WIDTH)), vec![list, rule(), add(cx)], cx)
}

// Up for the moment it takes Gryt to close and open again.
pub fn switching() -> Option<AnyElement> {
    let name = page(|p| p.switching.clone())?;
    let whole = div().absolute().inset_0().occlude().bg(rgb(t::NEUTRAL_1)).text_color(rgb(t::TEXT)).flex().flex_col().items_center().justify_center().gap_4();
    Some(whole.child(ui::spinner("account-switching", 28.0)).child(ui::lift(trf!("Switching to {name}\u{2026}", name))).into_any_element())
}

pub fn more_menu(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (id, at) = page(|p| p.menu.clone())?;
    let entry = accounts::all().into_iter().find(|e| e.id == id)?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| close_menu(c));
    let (one, two) = (entry.clone(), entry.clone());
    let first = if entry.mail.is_some() {
        item_in("account-sign-out", Some((icons::SIGN_OUT_FILL, 14.0, 4.0)), tr("Sign out").into(), t::TEXT, true, close_menu, move |c, _, _| sign_out(c, &one.id), cx)
    } else {
        item_in("account-sign-in", Some((icons::SIGN_IN_FILL, 14.0, 4.0)), tr("Sign in").into(), t::TEXT, true, close_menu, move |c, _, cx| go(c, &one, Some("sign-in"), cx), cx)
    };
    let gone = item_in("account-remove", Some((icons::TRASH_SIMPLE_FILL, 14.0, 4.0)), tr("Remove from this PC").into(), t::DANGER_11, true, close_menu, move |_, _, _| page(|p| p.ask = Some(Ask::Remove(two.clone()))), cx);
    let dismiss = |c: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        close_menu(c);
        cx.notify();
    };
    let popup = div()
        .id("account-more-menu")
        .child(ui::popup_mark())
        .flex()
        .flex_col()
        .min_w(px(196.0))
        .p_2()
        .rounded(px(t::radius_popup()))
        .map(ui::glass)
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(first)
        .child(gone);
    let over = ui::backdrop("account-more-backdrop")
        .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
        .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
        .child(ui::edge_padded(gpui::point(at.x, at.y + px(8.0)), gpui::Anchor::TopLeft, popup));
    // The submenu is deferred, so this has to come after it to land on top.
    Some(gpui::deferred(over).with_priority(1).into_any_element())
}

fn drop_ask(cx: &mut Context<Client>) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(|_, _, _, cx| {
        page(|p| p.ask = None);
        cx.notify();
    })
}

fn words(text: impl Into<gpui::SharedString>) -> Option<AnyElement> {
    Some(div().child(text.into()).into_any_element())
}

pub fn dialog(cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::confirm_dialog::{confirm, popup, Confirm};
    let ask = page(|p| p.ask.clone())?;
    match ask {
        Ask::LeaveCall(to) => {
            let label = if to.is_some() { tr("Leave and switch") } else { tr("Continue") };
            let yes = cx.listener(move |c, _, _, cx| {
                match &to {
                    Some((entry, then)) => go(c, entry, *then, cx),
                    None => page(|p| p.ask = Some(Ask::Add)),
                }
                cx.notify();
            });
            let mut c = Confirm::new("accounts-leave-call", tr("Leave the call?"), label, Box::new(yes), Box::new(drop_ask(cx)));
            c.description = words(tr("You leave the call when you switch to another account."));
            (c.tone, c.cancel_label, c.width) = (ui::Tone::Primary, tr("Stay").into(), 400.0);
            Some(confirm(c))
        }
        Ask::Remove(entry) => {
            let (gone, kept, name) = (entry.clone(), entry.clone(), shown_name(&entry));
            let yes = cx.listener(move |c, _, _, cx| {
                remove(c, &gone);
                cx.notify();
            });
            let mut c = Confirm::new("accounts-remove", trf!("Remove {name}?", name), tr("Remove"), Box::new(yes), Box::new(drop_ask(cx)));
            c.description = words(if entry.mail.is_some() || entry.signed_out {
                tr("Its servers and messages go from this PC. To read its private messages again you need another device with this account, or its 24 words.").to_string()
            } else {
                trf!("{name} is only on this PC. Without its 24 words, nobody can get it back.", name)
            });
            c.secondary = Some((
                tr("Show the words").into(),
                Box::new(cx.listener(move |c, _, _, cx| {
                    go(c, &kept, Some("words"), cx);
                    cx.notify();
                })),
            ));
            c.width = 460.0;
            Some(confirm(c))
        }
        Ask::Add => {
            crate::confirm_dialog::escape_closes(cx, |_, _, _| page(|p| p.ask = None));
            let browser = |register: bool| {
                move |c: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
                    page(|p| p.ask = Some(Ask::Browser));
                    crate::account::start(c.shared.clone(), crate::account::Flow::Add { register }, cx);
                    cx.notify();
                }
            };
            let guest = cx.listener(|c, _, _, cx| {
                match accounts::make().and_then(|(id, name)| accounts::add(Entry { id: id.clone(), name, ..Entry::default() }).map(|()| id)) {
                    Ok(id) => accounts::all().into_iter().filter(|e| e.id == id).for_each(|e| go(c, &e, None, cx)),
                    Err(e) => say(c, e),
                }
                cx.notify();
            });
            let wide = |id: &'static str, tone, label: &'static str| ui::button(id, tone, ui::Size::Medium).w_full().justify_center().child(ui::lift(label));
            let body = popup(400.0, tr("Add account").into())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(wide("account-add-sign-in", ui::Tone::Primary, tr("Sign in")).on_release(cx.listener(browser(false))))
                        .child(wide("account-add-create", ui::Tone::Neutral, tr("Create account")).on_release(cx.listener(browser(true))))
                        .child(wide("account-add-guest", ui::Tone::Neutral, tr("Use without an account")).on_release(guest)),
                );
            Some(ui::scrim("accounts-add").occlude().on_mouse_down(MouseButton::Left, drop_ask(cx)).child(body).into_any_element())
        }
        Ask::Browser => {
            if !crate::account::busy() {
                page(|p| p.ask = None);
                return None;
            }
            let stop = |_: &mut Client| {
                crate::account::cancel();
                page(|p| p.ask = None);
            };
            crate::confirm_dialog::escape_closes(cx, move |c, _, _| stop(c));
            let cancel = ui::button("account-browser-cancel", ui::Tone::Neutral, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(move |c, _, _, cx| {
                stop(c);
                cx.notify();
            }));
            let body = popup(400.0, tr("Finish in your browser").into())
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(24.0)).text_color(rgb(t::MUTED)).child(tr("Gryt continues here when you\u{2019}re signed in.")))
                .child(div().flex().items_center().justify_between().child(ui::spinner("account-browser", 22.0)).child(cancel));
            Some(ui::scrim("accounts-browser").occlude().child(body).into_any_element())
        }
    }
}
