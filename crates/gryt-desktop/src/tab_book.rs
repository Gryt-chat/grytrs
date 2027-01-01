use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Pixels, Point, div, prelude::*, px};
use gryt_core::http::get_with;
use gryt_core::lang::tr;
use gryt_core::shared_input::Action;
use gryt_core::tab_book::{Book, Leaf, PAGE, Wish};

use crate::chat::{menu_item, menu_rule};
use crate::composer::Composer;
use crate::shared_browser::{act, me_there, looks_in, show_tab, site_icon};
use crate::ui::Release;
use crate::{Client, icons, theme as t, ui};

const MOST: usize = 16 << 20;
const UNSEEN: Duration = Duration::from_secs(3);

// The server's address and what to show it.
type Site = (String, String);

struct Line {
    host: u32,
    site: Site,
    seen: Instant,
    book: Option<Arc<Book>>,
}

static LINE: Mutex<Option<Line>> = Mutex::new(None);

// None until it has arrived, and from a server too old to have one.
pub fn of(host: u32) -> Option<Arc<Book>> {
    LINE.lock().unwrap().as_ref().filter(|l| l.host == host).and_then(|l| l.book.clone())
}

// Called every frame while this person is in the browser.
pub fn keep(host: u32, site: Site) {
    let mut line = LINE.lock().unwrap();
    if let Some(l) = line.as_mut().filter(|l| l.host == host && l.site.0 == site.0) {
        (l.seen, l.site) = (Instant::now(), site);
        return;
    }
    *line = Some(Line { host, site, seen: Instant::now(), book: None });
    std::thread::spawn(move || crate::updater::block_on(follow(host)));
}

async fn follow(host: u32) {
    let mut after = 0;
    loop {
        let site = {
            let mut line = LINE.lock().unwrap();
            let Some(l) = line.as_ref().filter(|l| l.host == host) else { return };
            if l.seen.elapsed() > UNSEEN {
                *line = None;
                return;
            }
            l.site.clone()
        };
        let again = tokio::time::sleep(Duration::from_secs(1));
        match get_with(&crate::shared_browser::page_url(&site.0, &format!("?tab={PAGE}&after={after}")), MOST, Some(&site.1)).await {
            Ok(r) if r.status == 204 => {}
            Ok(r) if r.status == 200 => match read(&r.body) {
                Some((last, book)) => {
                    after = last;
                    if let Some(l) = LINE.lock().unwrap().as_mut().filter(|l| l.host == host) {
                        l.book = Some(Arc::new(book));
                    }
                    crate::wake();
                }
                None => again.await,
            },
            _ => again.await,
        }
    }
}

// Its number, its length, and then the book itself.
fn read(b: &[u8]) -> Option<(u64, Book)> {
    let (last, rest) = b.split_first_chunk::<8>()?;
    let (len, rest) = rest.split_first_chunk::<4>()?;
    let mut text = vec![];
    flate2::read::GzDecoder::new(rest.get(..u32::from_be_bytes(*len) as usize)?).take(MOST as u64).read_to_end(&mut text).ok()?;
    Some((u64::from_be_bytes(*last), serde_json::from_slice(&text).ok()?))
}

fn wish(host: u32, track: u8, w: Wish) {
    act(host, track, (0, 0), &Action::Wish(w));
}

// Closes it for this person. With an older server, or a page that's a picture, there's only one row of tabs for everyone.
pub fn close(host: u32, track: u8, tab: u32) {
    if of(host).is_some() { wish(host, track, Wish::Leave(tab)) } else { act(host, track, (0, 0), &Action::CloseTab(tab)) }
}

pub fn decides(host: u32) -> bool {
    of(host).is_none_or(|b| b.decides(&me_there()))
}

// The tab somebody last looked at in each group, to go back to.
static LAST: Mutex<Option<HashMap<(u32, u32), u32>>> = Mutex::new(None);

pub fn seen(host: u32, group: u32, tab: u32) {
    LAST.lock().unwrap().get_or_insert_default().insert((host, group), tab);
}

// The group this person is in. The book hears of a new tab a little late, and until then it's the one they were in.
static IN: Mutex<Option<(u32, u32)>> = Mutex::new(None);

pub fn group_at(host: u32, b: &Book, tab: u32) -> Option<u32> {
    let mut last = IN.lock().unwrap();
    let group = b.group_of(tab).or(last.filter(|(h, g)| *h == host && b.groups.iter().any(|x| x.id == *g)).map(|(_, g)| g))?;
    *last = Some((host, group));
    Some(group)
}

pub fn go(host: u32, track: u8, group: u32) {
    let Some(b) = of(host) else { return };
    let last = LAST.lock().unwrap().as_ref().and_then(|l| l.get(&(host, group)).copied()).filter(|t| b.group_of(*t) == Some(group));
    if let Some(tab) = last.or(b.front(group, &looks_in(host)).map(|t| t.id)) {
        show_tab(host, track, tab);
    }
}

pub fn name(b: &Book, host: u32, group: u32) -> String {
    Some(b.name_of(group, &looks_in(host))).filter(|n| !n.is_empty()).map_or_else(|| tr("New tab").into(), String::from)
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Groups,
    Others,
}

static OPEN: Mutex<Option<(Point<Pixels>, Menu)>> = Mutex::new(None);
static NAMING: Mutex<Option<u32>> = Mutex::new(None);

thread_local! {
    static FIELD: RefCell<Option<gpui::Entity<Composer>>> = const { RefCell::new(None) };
}

pub fn keep_field(field: gpui::Entity<Composer>) {
    FIELD.with(|f| *f.borrow_mut() = Some(field));
}

// Whether a menu or a name being written was open.
pub fn shut() -> bool {
    OPEN.lock().unwrap().take().is_some() | NAMING.lock().unwrap().take().is_some()
}

fn open(at: Point<Pixels>, menu: Menu, cx: &mut Context<Client>) {
    let mut now = OPEN.lock().unwrap();
    *now = if now.is_some_and(|(_, m)| m == menu) { None } else { Some((at, menu)) };
    cx.notify();
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div().id(id).role(gpui::Role::Button).aria_label(label).flex().flex_none().items_center().gap(px(6.0)).h(px(30.0)).px(px(10.0)).mb(px(4.0)).rounded(px(10.0)).cursor_pointer().text_size(px(t::TEXT_SM)).hover(|s| s.bg(t::rgb(t::NEUTRAL_5)))
}

// The group this person is in, first in the row of tabs. It opens the others.
pub fn chip(host: u32, track: u8, group: u32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let b = of(host)?;
    if *NAMING.lock().unwrap() == Some(group) {
        let field = FIELD.with(|f| f.borrow().clone())?;
        field.update(cx, |f, _| {
            f.on_enter = Some(std::rc::Rc::new(move |typed: &str| {
                *NAMING.lock().unwrap() = None;
                wish(host, track, Wish::Rename { group, name: typed.into() });
                crate::wake();
            }));
        });
        let out = cx.listener(|_, _: &gpui::MouseDownEvent, _, cx| {
            *NAMING.lock().unwrap() = None;
            cx.notify();
        });
        return Some(div().id("browser-group-name").flex_none().w(px(170.0)).mb(px(4.0)).mr(px(4.0)).on_mouse_down_out(out).child(field).into_any_element());
    }
    let own = b.groups.iter().find(|g| g.id == group).map(|g| g.name.clone()).unwrap_or_default();
    let label = if own.is_empty() { tr("Tab groups").to_string() } else { own };
    let pill = button("browser-groups", tr("Tab groups")).max_w(px(180.0)).mr(px(4.0)).bg(t::rgb(t::NEUTRAL_4)).child(div().min_w(px(0.0)).truncate().child(label)).child(icons::icon(icons::CARET_DOWN_BOLD, 10.0, t::MUTED));
    Some(pill.on_click(cx.listener(|_, e: &gpui::ClickEvent, _, cx| open(e.position(), Menu::Groups, cx))).into_any_element())
}

// The tabs others have open here and this person closed.
pub fn others(host: u32, group: u32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let b = of(host)?;
    let more = b.others(&me_there(), group);
    let first = more.first()?;
    let count = if more.len() > 1 { format!("+{}", more.len()) } else { String::new() };
    let pill = button("browser-others", tr("Tabs others have open")).ml_auto().tooltip(ui::tip(tr("Tabs others have open"))).child(site_icon(first.icon, 14.0)).child(count).child(icons::icon(icons::CARET_DOWN_BOLD, 10.0, t::MUTED));
    Some(pill.on_click(cx.listener(|_, e: &gpui::ClickEvent, _, cx| open(e.position(), Menu::Others, cx))).into_any_element())
}

fn line(id: (&'static str, u64), icon: u16, text: String, on: bool, go: impl Fn(&mut gpui::App) + 'static) -> AnyElement {
    div()
        .id(id)
        .role(gpui::Role::MenuItem)
        .aria_label(text.clone())
        .flex()
        .items_center()
        .gap(px(10.0))
        .h(px(36.0))
        .px(px(12.0))
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .when(on, |d| d.bg(t::rgb(t::NEUTRAL_5)))
        .hover(|d| d.bg(t::rgb(t::SURFACE_RAISED)))
        .child(site_icon(icon, 16.0))
        .child(div().flex_1().min_w(px(0.0)).truncate().child(text))
        .on_click(move |_, _, cx| {
            *OPEN.lock().unwrap() = None;
            go(cx);
            cx.refresh_windows();
        })
        .into_any_element()
}

fn title(t: &Leaf) -> String {
    if t.title.is_empty() { tr("New tab").into() } else { t.title.clone() }
}

pub fn menu(host: u32, track: u8, group: u32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (at, menu) = (*OPEN.lock().unwrap())?;
    let b = of(host)?;
    let me = me_there();
    let looks = looks_in(host);
    let shut = || *OPEN.lock().unwrap() = None;
    let mut rows: Vec<AnyElement> = vec![];
    if menu == Menu::Others {
        rows.extend(b.others(&me, group).into_iter().map(|t| {
            let id = t.id;
            line(("browser-other", u64::from(id)), t.icon, title(t), false, move |_| show_tab(host, track, id))
        }));
    } else {
        rows.extend(b.groups.iter().map(|g| {
            let id = g.id;
            line(("browser-group", u64::from(id)), b.front(id, &looks).map_or(0, |t| t.icon), name(&b, host, id), id == group, move |_| go(host, track, id))
        }));
        if b.decides(&me) {
            if !b.closed.is_empty() {
                rows.push(menu_rule());
                rows.push(div().px(px(12.0)).py(px(4.0)).text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(tr("Closed groups")).into_any_element());
                rows.extend(b.closed.iter().take(10).map(|c| {
                    let id = c.id;
                    let text = if c.name.is_empty() { c.tabs.first().map(|t| t.0.clone()).unwrap_or_default() } else { c.name.clone() };
                    line(("browser-closed-group", u64::from(id)), c.tabs.first().map_or(0, |t| t.1), text, false, move |_| wish(host, track, Wish::Reopen(id)))
                }));
            }
            rows.push(menu_rule());
            rows.push(menu_item("browser-group-new", icons::PLUS_BOLD, tr("New group").into(), t::TEXT, move |_, _, _| {
                shut();
                wish(host, track, Wish::NewGroup);
            }, cx));
            let own = b.groups.iter().find(|g| g.id == group).map(|g| g.name.clone()).unwrap_or_default();
            rows.push(menu_item("browser-group-rename", icons::PENCIL_SIMPLE_FILL, tr("Rename group").into(), t::TEXT, move |_, window, cx| {
                shut();
                *NAMING.lock().unwrap() = Some(group);
                if let Some(field) = FIELD.with(|f| f.borrow().clone()) {
                    field.update(cx, |f, cx| {
                        f.set_text_quietly(own.clone(), cx);
                        f.select_whole(window, cx);
                    });
                    let handle = field.read(cx).focus_handle.clone();
                    window.focus(&handle, cx);
                }
                cx.notify();
            }, cx));
            if b.groups.len() > 1 {
                rows.push(menu_item("browser-group-close", icons::X_BOLD, tr("Close group").into(), t::TEXT, move |_, _, _| {
                    shut();
                    wish(host, track, Wish::LeaveGroup(group));
                }, cx));
            }
        }
    }
    if rows.is_empty() {
        shut();
        return None;
    }
    let popup = ui::popover("browser-groups-menu").p(px(4.0)).w(px(270.0)).occlude().on_mouse_down_out(cx.listener(|_, _, _, cx| {
        *OPEN.lock().unwrap() = None;
        cx.notify();
    })).children(rows);
    Some(gpui::deferred(ui::edge_padded(at, gpui::Anchor::TopLeft, popup)).with_priority(2).into_any_element())
}

// The groups under the browser in the channel list.
pub fn rows(host: u32, track: u8, show: impl Fn(&mut Client) + Clone + 'static, fills: bool, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let Some(b) = of(host).filter(|b| b.groups.len() > 1) else { return vec![] };
    let looks = looks_in(host);
    let here = looks.get(&crate::shared_browser::me()).and_then(|t| b.group_of(*t));
    b.groups
        .iter()
        .map(|g| {
            let (id, text, show) = (g.id, name(&b, host, g.id), show.clone());
            div()
                .id(("browser-group-row", u64::from(id)))
                .role(gpui::Role::Button)
                .aria_label(text.clone())
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .h(px(34.0))
                .pl(px(36.0))
                .pr_3()
                .rounded(px(12.0))
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .map(|d| if let Some((fill, ink)) = crate::browser_tile::picked(fills && here == Some(id)) { d.bg(fill).text_color(ink) } else if here == Some(id) { d.bg(t::rgb(t::NEUTRAL_4)) } else { d.text_color(t::rgb(t::MUTED)).hover(|s| s.bg(t::rgb(t::NEUTRAL_4))) })
                .child(crate::shared_browser::site_icon_in(b.front(id, &looks).map_or(0, |t| t.icon), 16.0, if fills && here == Some(id) && !t::cupertino() { t::ON_ACCENT } else { t::MUTED }))
                .child(div().flex_1().min_w(px(0.0)).truncate().child(text))
                .on_release(cx.listener(move |this, _, _, cx| {
                    show(this);
                    go(host, track, id);
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_book_is_read_as_the_server_sends_it() {
        let book = Book { tabs: vec![Leaf { id: 4, title: "Owl".into(), ..Default::default() }], ..Default::default() };
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&serde_json::to_vec(&book).unwrap()).unwrap();
        let z = z.finish().unwrap();
        let sent = [&7u64.to_be_bytes()[..], &(z.len() as u32).to_be_bytes(), &z].concat();
        assert_eq!(read(&sent), Some((7, book)));
        assert_eq!((read(&sent[..sent.len() - 1]), read(b"")), (None, None));
    }
}
