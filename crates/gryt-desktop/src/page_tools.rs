use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{AnyElement, Context, div, prelude::*, px};
use gryt_core::channel_browser::Can;
use gryt_core::lang::tr;
use gryt_core::page_find::{Hit, find};
use gryt_core::page_list::Page;
use gryt_core::shared_input::Action;
use gryt_core::tab_book::{Site, Wish, zoomed};

use crate::composer::Composer;
use crate::shared_browser::{act, may, round_button, site_icon};
use crate::{Client, icons, theme as t, ui};

// The colours every browser marks found words with.
const FOUND: u32 = 0xffe0_66;
const HERE: u32 = 0xff9f_43;

#[derive(Default)]
struct Finding {
    tab: u32,
    text: String,
    // The page that was searched last.
    page: Option<Arc<Page>>,
    hits: Vec<Hit>,
    at: usize,
    // Where on the page they started looking. Every new letter looks from there again.
    from: f32,
}

thread_local! {
    static FINDING: RefCell<Option<Finding>> = const { RefCell::new(None) };
    static FIELD: RefCell<Option<gpui::Entity<Composer>>> = const { RefCell::new(None) };
    // It was just opened, and then drawn once. Only a field that's drawn can take the keyboard.
    static FRESH: Cell<bool> = const { Cell::new(false) };
    static GRAB: Cell<bool> = const { Cell::new(false) };
}

pub fn keep_field(field: gpui::Entity<Composer>) {
    FIELD.with(|f| *f.borrow_mut() = Some(field));
}

pub fn open_find(tab: u32) {
    FINDING.with_borrow_mut(|f| {
        if f.as_ref().is_none_or(|f| f.tab != tab) {
            *f = Some(Finding { tab, from: crate::drawn_page::scrolled()[1], ..Default::default() });
        }
    });
    FRESH.set(true);
    crate::wake();
}

pub fn shut_find() -> bool {
    crate::wake();
    FINDING.with_borrow_mut(Option::take).is_some()
}

impl Finding {
    // Keeps to the same place when the page changes a little.
    fn look(&mut self, page: &Arc<Page>, text: &str) -> bool {
        if self.text == text && self.page.as_ref().is_some_and(|p| Arc::ptr_eq(p, page)) {
            return false;
        }
        let new = self.text != text;
        (self.text, self.page, self.hits) = (text.into(), Some(page.clone()), find(&page.items, text));
        if new {
            self.at = self.hits.iter().position(|h| spot(page, h).is_some_and(|y| y >= self.from)).unwrap_or(0);
        }
        self.at = self.at.min(self.hits.len().saturating_sub(1));
        new
    }

    fn step(&mut self, on: bool) {
        let n = self.hits.len().max(1);
        self.at = (self.at + if on { 1 } else { n - 1 }) % n;
        if let Some(y) = self.page.as_ref().and_then(|p| spot(p, self.hits.get(self.at)?)) {
            self.from = y;
        }
    }

    // Brings the one it's at into view, unless it's there.
    fn show(&self, page: &Page) {
        let Some(y) = self.hits.get(self.at).and_then(|h| spot(page, h)) else { return };
        let [x, top] = crate::drawn_page::scrolled();
        if y < top + 40.0 || y > top + page.view[1] - 60.0 {
            crate::drawn_page::go(page, [x, y - page.view[1] / 3.0]);
        }
    }
}

// How far down the page it is. None for something that stays put when the page moves.
fn spot(page: &Page, hit: &Hit) -> Option<f32> {
    let item = page.items.get(hit.first()?.0)?;
    (!item.fixed).then_some(item.at[1])
}

// What to mark on this page: the letters of each thing, and whether it's the one they're at.
pub fn lit(page: &Page) -> HashMap<usize, Vec<(Range<usize>, u32)>> {
    FINDING.with_borrow(|f| {
        let mut out: HashMap<usize, Vec<(Range<usize>, u32)>> = HashMap::new();
        let Some(f) = f.as_ref().filter(|f| f.page.as_ref().is_some_and(|p| p.items.len() == page.items.len())) else { return out };
        for (n, hit) in f.hits.iter().enumerate() {
            for (item, part) in hit {
                out.entry(*item).or_default().push((part.clone(), if n == f.at { HERE } else { FOUND }));
            }
        }
        out
    })
}

fn move_on(on: bool) {
    FINDING.with_borrow_mut(|f| {
        if let Some(f) = f {
            f.step(on);
            if let Some(p) = f.page.clone() {
                f.show(&p);
            }
        }
    });
    crate::wake();
}

// The field over the page, while somebody looks for words in this tab.
pub fn find_bar(tab: u32, page: Option<Arc<Page>>, cx: &mut Context<Client>) -> Option<AnyElement> {
    if FINDING.with_borrow(|f| f.as_ref().is_none_or(|f| f.tab != tab)) {
        return None;
    }
    let (page, field) = (page?, FIELD.with(|f| f.borrow().clone())?);
    field.update(cx, |f, _| {
        f.keys = Some((std::rc::Rc::new(|_: &str| move_on(true)), std::rc::Rc::new(|_: &str| drop(shut_find()))));
    });
    if FRESH.take() {
        GRAB.set(true);
        crate::wake();
    }
    let text = field.read(cx).text().to_string();
    let (at, many) = FINDING.with_borrow_mut(|f| {
        let f = f.as_mut()?;
        if f.look(&page, &text) {
            f.show(&page);
        }
        Some((f.at, f.hits.len()))
    })?;
    let count = match (text.trim().is_empty(), many) {
        (true, _) => String::new(),
        (_, 0) => tr("No matches").into(),
        _ => format!("{} / {many}", at + 1),
    };
    Some(
        div()
            .id("browser-find")
            .absolute()
            .top(px(10.0))
            .right(px(18.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .w(px(360.0))
            .p(px(6.0))
            .rounded(px(14.0))
            .bg(t::rgb(t::NEUTRAL_3))
            .border_1()
            .border_color(t::rgb(t::NEUTRAL_6))
            .shadow_lg()
            .occlude()
            .child(div().flex_1().min_w(px(0.0)).child(field))
            .child(div().flex_none().px(px(6.0)).text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(count))
            .child(round_button("browser-find-back", icons::CARET_UP_BOLD, tr("The one before")).on_click(|_, _, _| move_on(false)))
            .child(round_button("browser-find-on", icons::CARET_DOWN_BOLD, tr("The next one")).on_click(|_, _, _| move_on(true)))
            .child(round_button("browser-find-close", icons::X_BOLD, tr("Close")).on_click(|_, _, _| drop(shut_find())))
            .into_any_element(),
    )
}

// Puts the keyboard in the field once it's there.
pub fn follow_focus(window: &mut gpui::Window, cx: &mut gpui::App) {
    if let Some(field) = FIELD.with(|f| f.borrow().clone()).filter(|_| GRAB.take()) {
        let handle = field.read(cx).focus_handle.clone();
        window.focus(&handle, cx);
        field.update(cx, |f, cx| f.select_whole(window, cx));
    }
}

fn wish(host: u32, track: u8, w: Wish) {
    act(host, track, (0, 0), &Action::Wish(w));
}

// In percent. None where the server can't.
fn zoom_of(host: u32, tab: u32) -> Option<u16> {
    crate::tab_book::of(host)?.tabs.iter().find(|t| t.id == tab).map(|t| t.zoom).filter(|z| *z > 0)
}

// The keys every browser has for these. True when it was one of them.
pub fn key(host: u32, track: u8, tab: u32, k: &gpui::Keystroke) -> bool {
    if !(k.modifiers.control || k.modifiers.platform) || k.modifiers.alt || !crate::drawn_page::ON.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    match (k.key.as_str(), zoom_of(host, tab)) {
        ("f", _) => open_find(tab),
        ("=" | "+", Some(z)) => wish(host, track, Wish::Zoom { tab, percent: zoomed(z, true) }),
        ("-", Some(z)) => wish(host, track, Wish::Zoom { tab, percent: zoomed(z, false) }),
        ("0", Some(_)) => wish(host, track, Wish::Zoom { tab, percent: 100 }),
        ("d", Some(_)) if may(Can::FAVORITES) => wish(host, track, Wish::Mark(tab)),
        _ => return false,
    }
    true
}

// Smaller, how big it is now, and bigger. For everyone in this tab.
pub fn zoom_row(host: u32, track: u8, tab: u32) -> Option<AnyElement> {
    let now = zoom_of(host, tab)?;
    let to = move |percent: u16| move |_: &gpui::ClickEvent, _: &mut gpui::Window, _: &mut gpui::App| wish(host, track, Wish::Zoom { tab, percent });
    let middle = div().id("browser-zoom-reset").role(gpui::Role::Button).aria_label(tr("Back to 100%")).tooltip(ui::tip(tr("Back to 100%"))).w(px(56.0)).text_center().cursor_pointer().child(format!("{now}%")).on_click(to(100));
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(42.0))
            .pl(px(10.0))
            .pr(px(4.0))
            .gap_3()
            .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 17.0, t::MUTED))
            .child(div().flex_1().child(tr("Zoom")))
            .child(round_button("browser-zoom-out", icons::MINUS_BOLD, tr("Smaller")).on_click(to(zoomed(now, false))))
            .child(middle)
            .child(round_button("browser-zoom-in", icons::PLUS_BOLD, tr("Bigger")).on_click(to(zoomed(now, true))))
            .into_any_element(),
    )
}

// Whether the page in this tab is bookmarked. None when there's nothing to bookmark, or it isn't theirs to do.
pub fn marked(host: u32, tab: u32) -> Option<bool> {
    let b = crate::tab_book::of(host).filter(|_| may(Can::FAVORITES))?;
    let url = b.tabs.iter().find(|t| t.id == tab).map(|t| t.url.clone()).filter(|u| !u.is_empty())?;
    Some(b.marks.iter().any(|m| m.url == url))
}

pub fn mark(host: u32, track: u8, tab: u32) {
    wish(host, track, Wish::Mark(tab));
}

fn place(site: &str) -> &str {
    site.split("://").nth(1).unwrap_or(site).trim_start_matches("www.").split('/').next().unwrap_or(site)
}

fn when(at: i64) -> String {
    let day = |ms| chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).date_naive());
    if day(at) == day(crate::now_ms()) { crate::locale_skeleton(at, "jmm", tr("{hour}:{minute} {ampm}")) } else { crate::locale_skeleton(at, "MMMMd", tr("{month} {day}")) }
}

// Where the browser has been. A click goes there in this tab.
pub fn history(host: u32, track: u8, shut: fn(), cx: &mut Context<Client>) -> AnyElement {
    let past = crate::tab_book::of(host).map(|b| b.past.clone()).unwrap_or_default();
    let line = |(i, s): (usize, &Site)| {
        let url = s.url.clone();
        div()
            .id(("browser-past", i as u64))
            .role(gpui::Role::Button)
            .aria_label(s.title.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.0))
            .h(px(44.0))
            .px(px(10.0))
            .rounded(px(t::radius_md()))
            .cursor_pointer()
            .hover(|d| d.bg(t::rgb(t::NEUTRAL_5)))
            .child(site_icon(s.icon, 16.0))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(s.title.clone()))
            .child(div().flex_none().max_w(px(130.0)).truncate().text_color(t::rgb(t::MUTED)).child(place(&s.url).to_string()))
            .child(div().flex_none().text_color(t::rgb(t::MUTED)).child(when(s.at)))
            .on_click(move |_, _, cx| {
                shut();
                act(host, track, (0, 0), &Action::Goto(url.clone()));
                cx.refresh_windows();
            })
    };
    let clear = (!past.is_empty() && may(Can::CLEAR)).then(|| ui::button("browser-past-clear", ui::Tone::Ghost, ui::Size::Small).child(tr("Clear")).on_click(move |_, _, _| wish(host, track, Wish::ClearPast)));
    let list = div().id("browser-past-list").flex().flex_col().max_h(px((crate::voice_view::panel_height() - 200.0).clamp(160.0, 560.0))).overflow_y_scroll().children(past.iter().enumerate().map(line));
    let nothing = past.is_empty().then(|| div().px(px(10.0)).py(px(12.0)).text_color(t::rgb(t::MUTED)).child(tr("Nothing here yet.")));
    ui::popover("browser-history")
        .w(px(520.0))
        .max_w(px(520.0))
        .p(px(8.0))
        .text_size(px(t::TEXT_SM))
        .occlude()
        .on_mouse_down_out(cx.listener(move |_, _, _, cx| {
            shut();
            cx.notify();
        }))
        .child(div().flex().flex_none().items_center().h(px(40.0)).pl(px(10.0)).child(div().flex_1().child(ui::popover_title(tr("History")))).children(clear))
        .children(nothing)
        .child(list)
        .children(may(Can::CLEAR).then(|| ui::button("browser-clear-data", ui::Tone::Ghost, ui::Size::Small).mt_1().child(tr("Clear browsing data")).on_click(|_, _, cx| {
            crate::shared_browser::ask_to_clear();
            cx.refresh_windows();
        })))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_goes_by_its_name() {
        assert_eq!([place("https://www.example.com/a/b?c"), place("http://b.example"), place("odd")], ["example.com", "b.example", "odd"]);
    }

    #[test]
    fn going_past_the_last_one_starts_over() {
        let mut f = Finding { hits: vec![vec![(0, 0..1)], vec![(1, 0..1)]], ..Default::default() };
        f.step(true);
        f.step(true);
        assert_eq!(f.at, 0);
        f.step(false);
        assert_eq!(f.at, 1);
        f.hits.clear();
        f.step(true);
        assert_eq!(f.at, 0);
    }
}
