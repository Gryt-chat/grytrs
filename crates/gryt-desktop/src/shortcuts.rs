use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{AnyElement, Context, Pixels, Point, div, prelude::*, px};
use gryt_core::channel_browser::Can;
use gryt_core::lang::tr;
use gryt_core::shared_input::{Action, address};
use gryt_core::tab_book::{Site, Wish};

use crate::chat::menu_item;
use crate::composer::Composer;
use crate::shared_browser::{act, may};
use crate::{Client, icons, theme as t, ui};

#[derive(Clone, PartialEq)]
enum Open {
    // A shortcut's own menu.
    Menu(Point<Pixels>, Site, bool),
    // The address it had before, or none for a new one.
    Edit(Option<String>),
    Settings,
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);
static ENTERED: AtomicBool = AtomicBool::new(false);

thread_local! {
    // Its name, and its address.
    static FIELDS: RefCell<Option<[gpui::Entity<Composer>; 2]>> = const { RefCell::new(None) };
}

pub fn keep_fields(fields: [gpui::Entity<Composer>; 2]) {
    FIELDS.with(|f| *f.borrow_mut() = Some(fields));
}

pub fn shut() -> bool {
    OPEN.lock().unwrap().take().is_some()
}

fn wish(host: u32, track: u8, w: Wish) {
    act(host, track, (0, 0), &Action::Wish(w));
}

fn edit(was: Option<&Site>, window: &mut gpui::Window, cx: &mut Context<Client>) {
    *OPEN.lock().unwrap() = Some(Open::Edit(was.map(|s| s.url.clone())));
    let Some([name, place]) = FIELDS.with(|f| f.borrow().clone()) else { return };
    let (title, url) = was.map(|s| (s.title.clone(), s.url.clone())).unwrap_or_default();
    name.update(cx, |f, cx| f.set_text_quietly(title, cx));
    place.update(cx, |f, cx| f.set_text_quietly(url, cx));
    let handle = name.read(cx).focus_handle.clone();
    window.focus(&handle, cx);
    cx.notify();
}

// The three dots on a shortcut, for whoever may do something with it.
pub fn dots(site: &Site, mark: bool, i: usize, cx: &mut Context<Client>) -> Option<AnyElement> {
    (may(Can::FAVORITES) || !mark && may(Can::CLEAR)).then(|| {
        let site = site.clone();
        div()
            .id(("browser-shortcut-more", i as u64))
            .role(gpui::Role::Button)
            .aria_label(tr("More"))
            .absolute()
            .top(px(4.0))
            .right(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.0))
            .rounded_full()
            .cursor_pointer()
            .invisible()
            .group_hover("browser-shortcut", |s| s.visible())
            .hover(|s| s.bg(t::rgb(t::NEUTRAL_6)))
            .child(icons::icon(icons::DOTS_THREE_VERTICAL_BOLD, 16.0, t::TEXT))
            .on_click(cx.listener(move |_, e: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                *OPEN.lock().unwrap() = Some(Open::Menu(e.position(), site.clone(), mark));
                cx.notify();
            }))
            .into_any_element()
    })
}

pub fn add(i: usize, k: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    may(Can::FAVORITES).then(|| {
        crate::shared_browser::tile(("browser-shortcut-add", i as u64), tr("Add shortcut").into(), icons::icon(icons::PLUS_BOLD, 20.0 * k, t::TEXT), k)
            .on_click(cx.listener(|_, _, window, cx| edit(None, window, cx)))
            .into_any_element()
    })
}

// In the corner of a new tab: what it shows.
pub fn settings_button(cx: &mut Context<Client>) -> Option<AnyElement> {
    may(Can::FAVORITES).then(|| {
        div()
            .absolute()
            .right(px(14.0))
            .bottom(px(14.0))
            .child(crate::shared_browser::round_button("browser-new-tab-settings", icons::SLIDERS_HORIZONTAL_FILL, tr("Customize")).on_click(cx.listener(|_, _, _, cx| {
                *OPEN.lock().unwrap() = Some(Open::Settings);
                cx.notify();
            })))
            .into_any_element()
    })
}

pub fn popup(host: u32, track: u8, only_marks: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = OPEN.lock().unwrap().clone()?;
    let out = cx.listener(|_, _: &gpui::MouseDownEvent, _, cx| {
        shut();
        cx.notify();
    });
    match open {
        Open::Menu(at, site, mark) => {
            let mut rows = vec![];
            if may(Can::FAVORITES) {
                let site = site.clone();
                rows.push(menu_item("browser-shortcut-edit", icons::PENCIL_SIMPLE_FILL, tr("Edit shortcut").into(), t::TEXT, move |_, window, cx| edit(Some(&site), window, cx), cx));
            }
            if mark || may(Can::CLEAR) {
                rows.push(menu_item("browser-shortcut-remove", icons::X_BOLD, tr("Remove").into(), t::TEXT, move |_, _, _| {
                    shut();
                    wish(host, track, if mark { Wish::Unmark(site.url.clone()) } else { Wish::Drop(site.url.clone()) });
                }, cx));
            }
            let menu = ui::popover("browser-shortcut-menu").p(px(4.0)).min_w(px(180.0)).occlude().on_mouse_down_out(out).children(rows);
            Some(gpui::deferred(ui::edge_padded(at, gpui::Anchor::TopLeft, menu)).with_priority(2).into_any_element())
        }
        Open::Edit(was) => {
            let [name, place] = FIELDS.with(|f| f.borrow().clone())?;
            let title = if was.is_some() { tr("Edit shortcut") } else { tr("Add shortcut") };
            let (n, p) = (name.clone(), place.clone());
            let save = std::rc::Rc::new(move |cx: &mut gpui::App| {
                let (title, url) = (n.read(cx).text().trim().to_string(), p.read(cx).text().trim().to_string());
                // Words alone would become a search, which nobody means here.
                let Some(url) = address(&url).filter(|_| url.contains('.') && !url.contains(char::is_whitespace)) else {
                    return crate::shared_browser::say(tr("Write an address, like gryt.chat."));
                };
                shut();
                wish(host, track, Wish::Keep { was: was.clone(), url, title });
                crate::wake();
            });
            // A field can't read the other one while it's being written in, so Enter is answered here.
            for f in [&name, &place] {
                f.update(cx, |f, _| f.on_enter = Some(std::rc::Rc::new(|_: &str| {
                    ENTERED.store(true, Relaxed);
                    crate::wake();
                })));
            }
            if ENTERED.swap(false, Relaxed) {
                save(cx);
            }
            let label = |text: &'static str| div().mt_3().mb_1().text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(text);
            let panel = ui::popover("browser-shortcut-edit-panel")
                .w(px(360.0))
                .occlude()
                .on_mouse_down_out(out)
                .child(ui::popover_title(title))
                .child(label(tr("Name")))
                .child(name)
                .child(label(tr("Address")))
                .child(place)
                .child(
                    div()
                        .mt_4()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(ui::button("browser-shortcut-cancel", ui::Tone::Ghost, ui::Size::Small).child(tr("Cancel")).on_click(|_, _, cx| {
                            shut();
                            cx.refresh_windows();
                        }))
                        .child(ui::button("browser-shortcut-save", ui::Tone::Primary, ui::Size::Small).child(tr("Save")).on_click(move |_, _, cx| save(cx))),
                );
            Some(gpui::deferred(div().absolute().inset_0().flex().items_center().justify_center().child(panel)).with_priority(2).into_any_element())
        }
        Open::Settings => {
            let row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .text_size(px(t::TEXT_SM))
                .child(tr("Most visited sites"))
                .child(ui::switch("browser-most-visited", !only_marks).cursor_pointer().on_click(move |_, _, _| wish(host, track, Wish::OnlyMarks(!only_marks))));
            let panel = ui::popover("browser-new-tab-panel").occlude().on_mouse_down_out(out).child(row);
            Some(gpui::deferred(div().absolute().right(px(14.0)).bottom(px(60.0)).child(panel)).with_priority(2).into_any_element())
        }
    }
}
