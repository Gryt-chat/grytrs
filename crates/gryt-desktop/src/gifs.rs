use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, Entity, Pixels, Point, Window, div, prelude::*, px};
use gryt_core::gifs::{self as g, Found, Gif};
use gryt_core::lang::tr;

use crate::composer::Composer;
use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{Client, Shared, icons, images};

const ANSWER_MAX: usize = 512 * 1024;
const PAUSE: Duration = Duration::from_millis(450);
const GAP: f32 = 8.0;
const EDGE: f32 = 6.0;
const HEADING: f32 = 28.0;

// Which side of the picker was open last.
static CHOSEN: AtomicBool = AtomicBool::new(false);
static LOOK: Mutex<Option<Look>> = Mutex::new(None);
// Each server's favorites, once it has told them.
static KEPT: Mutex<BTreeMap<String, Vec<Gif>>> = Mutex::new(BTreeMap::new());
static ASKED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static MENU: Mutex<Option<(Point<Pixels>, Gif)>> = Mutex::new(None);
static CHECK: Mutex<Option<Check>> = Mutex::new(None);

struct Look {
    base: String,
    words: String,
    typed: Instant,
    asked: bool,
    busy: bool,
    gifs: Vec<Gif>,
    next: Option<usize>,
    trouble: Option<String>,
}

struct Check {
    base: String,
    key: String,
    typed: Instant,
    state: State,
}

#[derive(Clone, PartialEq)]
enum State {
    Typing,
    Asked,
    Fine,
    Bad(String),
}

// Encrypted messages show no link pictures, so a gif would only be an address there.
pub fn offered(view: &Shared) -> bool {
    let encrypted = view.panel == crate::Panel::Messages && view.dm_open.is_some() && view.mls.is_some();
    view.gifs && !encrypted && view.may_here("use_link_previews")
}

pub fn on(view: &Shared) -> bool {
    offered(view) && CHOSEN.load(Ordering::Relaxed)
}

pub fn choose(gifs: bool) {
    CHOSEN.store(gifs, Ordering::Relaxed);
}

fn fetch(method: &'static str, address: String, token: String, done: impl FnOnce(Result<Found, String>) + Send + 'static) {
    std::thread::spawn(move || {
        let got = crate::updater::block_on(gryt_core::http::send(method, &address, ANSWER_MAX, Some(&token), None));
        done(got.map_err(|_| String::new()).and_then(|r| g::read(r.status, &r.body)));
        crate::wake();
    });
}

fn ask(look: &mut Look, token: &str, from: usize) {
    (look.asked, look.busy, look.trouble) = (true, true, None);
    let (base, words) = (look.base.clone(), look.words.clone());
    fetch("GET", g::address(&base, &words, from), token.into(), move |got| {
        let mut all = LOOK.lock().unwrap();
        let Some(look) = all.as_mut().filter(|l| l.base == base && l.words == words) else { return };
        look.busy = false;
        match got {
            Ok(found) => {
                look.next = found.next;
                look.gifs.extend(found.gifs);
            }
            Err(why) => look.trouble = Some(why),
        }
    });
}

fn ask_favorites(view: &Shared) {
    let base = view.http_base();
    ASKED.lock().unwrap().insert(base.clone());
    fetch("GET", g::favorites_address(&base, None), view.token.clone(), move |got| {
        if let Ok(found) = got {
            KEPT.lock().unwrap().insert(base, found.gifs);
        }
    });
}

// Asked again each time, as they may have changed on another device.
pub fn opened(view: &Shared) {
    *MENU.lock().unwrap() = None;
    if offered(view) {
        ask_favorites(view);
    }
}

// None while it isn't known, and for a gif or a server that can't.
pub fn is_favorite(view: &Shared, page: &str) -> Option<bool> {
    if !g::can_keep(page) || !offered(view) || view.token.is_empty() {
        return None;
    }
    let base = view.http_base();
    if !ASKED.lock().unwrap().contains(&base) {
        ask_favorites(view);
    }
    KEPT.lock().unwrap().get(&base).map(|all| all.iter().any(|g| g.page == page))
}

pub fn favorite_item(view: &Shared, page: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let had = is_favorite(view, page)?;
    let (base, token, page) = (view.http_base(), view.token.clone(), page.to_string());
    let label = tr(if had { g::REMOVE } else { g::ADD }).to_string();
    Some(crate::chat::menu_item("menu-favorite", icons::HEART_FILL, label, t::TEXT, move |this, _, _| {
        *MENU.lock().unwrap() = None;
        let (base, shared) = (base.clone(), Arc::clone(&this.shared));
        fetch(if had { "DELETE" } else { "PUT" }, g::favorites_address(&base, Some(&page)), token.clone(), move |got| match got {
            Ok(found) => drop(KEPT.lock().unwrap().insert(base, found.gifs)),
            Err(why) => crate::toasts::push(&mut shared.lock().expect("ui state"), crate::toasts::line("gif-favorite", g::trouble(&why), crate::toasts::Tone::Bad, crate::now_ms())),
        });
    }, cx))
}

pub fn menu_open() -> bool {
    MENU.lock().unwrap().is_some()
}

fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (at, gif) = MENU.lock().unwrap().clone()?;
    let popup = crate::ui::popover("gif-menu").p(px(4.0)).min_w(px(180.0)).occlude().on_mouse_down_out(cx.listener(|_, _, _, cx| {
        *MENU.lock().unwrap() = None;
        cx.notify();
    })).child(favorite_item(view, &gif.page, cx)?);
    Some(gpui::deferred(crate::ui::edge_padded(at, gpui::Anchor::TopLeft, popup)).with_priority(2).into_any_element())
}

pub fn tabs(cx: &mut Context<Client>) -> AnyElement {
    let on = CHOSEN.load(Ordering::Relaxed);
    let tab = |id: &'static str, label: &'static str, gifs: bool, cx: &mut Context<Client>| {
        crate::ui::tab(id, label, on == gifs).on_release(cx.listener(move |this, _, window, cx| {
            choose(gifs);
            this.restart_picker(window, cx);
            cx.notify();
        }))
    };
    div().flex().flex_none().px_3().pt_3().child(crate::ui::tab_list().child(tab("picker-emoji", tr("Emoji"), false, cx)).child(tab("picker-gifs", tr("Gifs"), true, cx))).into_any_element()
}

fn middle(line: &'static str, button: Option<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .h_full()
        .items_center()
        .justify_center()
        .gap_3()
        .p_6()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .child(line)
        .children(button)
        .into_any_element()
}

pub fn grid(on: &str, view: &Shared, search: &Entity<Composer>, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> AnyElement {
    let words = search.read(cx).text().trim().to_string();
    let wide = if view.tiny() { (view.window_width() as f32 - 60.0).min(440.0) } else { 440.0 };
    let column = ((wide - 2.0 * 12.0 - GAP) / 2.0).floor();
    let (gifs, busy, trouble) = {
        let mut all = LOOK.lock().unwrap();
        let base = view.http_base();
        if all.as_ref().is_none_or(|l| l.base != base || l.words != words) {
            *all = Some(Look { base, words: words.clone(), typed: Instant::now(), asked: false, busy: false, gifs: vec![], next: None, trouble: None });
        }
        let look = all.as_mut().expect("just made");
        if !look.asked && (words.is_empty() || look.typed.elapsed() >= PAUSE) {
            ask(look, &view.token, 0);
        }
        let left = f32::from(scroll.max_offset().y + scroll.offset().y);
        if let Some(from) = look.next.filter(|_| !look.busy && look.trouble.is_none() && !look.gifs.is_empty() && f32::from(scroll.offset().y) < 0.0 && left < 300.0) {
            look.next = None;
            ask(look, &view.token, from);
        }
        (look.gifs.clone(), look.busy || !look.asked, look.trouble.clone())
    };
    let retry = |cx: &mut Context<Client>| {
        crate::ui::button("gifs-again", crate::ui::Tone::Neutral, crate::ui::Size::Small).child(tr("Try again")).on_release(cx.listener(|_, _, _, cx| {
            *LOOK.lock().unwrap() = None;
            cx.notify();
        })).into_any_element()
    };
    let kept = if words.is_empty() { KEPT.lock().unwrap().get(&view.http_base()).cloned().unwrap_or_default() } else { vec![] };
    let (top, tall) = (-f32::from(scroll.offset().y), f32::from(scroll.bounds().size.height));
    let kept = (!kept.is_empty()).then(|| rows("gif-kept", &kept, column, (top - HEADING, tall), on, view, cx));
    let above = kept.as_ref().map_or(0.0, |(_, height)| height + 2.0 * HEADING);
    let inside = if let Some(why) = trouble.filter(|_| gifs.is_empty()) {
        let button = retry(cx);
        middle(g::trouble(&why), Some(button))
    } else if gifs.is_empty() && !busy {
        middle(tr("No gifs found"), None)
    } else if gifs.is_empty() {
        let bones = |tall: [f32; 3]| div().flex().flex_col().gap(px(GAP)).children(tall.map(|h| div().w(px(column)).h(px(h)).rounded(px(t::radius_md())).bg(rgb(t::NEUTRAL_5)).opacity(crate::skeletons::pulse(crate::now_ms()))));
        div().flex().gap(px(GAP)).child(bones([150.0, 110.0, 170.0])).child(bones([110.0, 170.0, 150.0])).into_any_element()
    } else {
        rows("gif", &gifs, column, (top - above, tall), on, view, cx).0
    };
    let inside = match kept {
        Some((kept, _)) => div().flex().flex_col().child(heading(tr(g::FAVORITES))).child(kept).child(heading(tr(g::TRENDING))).child(inside).into_any_element(),
        None => inside,
    };
    let ideas = words.is_empty().then(|| {
        div().id("gif-ideas").flex().flex_none().gap(px(6.0)).px_3().pb_2().overflow_x_scroll().children(g::IDEAS.iter().enumerate().map(|(n, (words, label))| {
            let search = search.clone();
            div()
                .id(("gif-idea", n as u64))
                .role(gpui::Role::Button)
                .flex()
                .flex_none()
                .items_center()
                .h(px(30.0))
                .px(px(12.0))
                .rounded_full()
                .cursor_pointer()
                .bg(rgb(t::NEUTRAL_4))
                .hover(|d| d.bg(rgb(t::NEUTRAL_6)))
                .text_size(px(t::TEXT_SM))
                .child(tr(*label))
                .on_release(move |_, window, cx| search.update(cx, |f, cx| f.set_text(*words, window, cx)))
        }))
    });
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .children(ideas)
        .child(div().relative().flex().flex_1().min_h(px(0.0)).child(div().id("gif-grid").flex().flex_col().flex_1().px_3().pb_2().overflow_y_scroll().track_scroll(scroll).child(inside)).children(crate::ui::scrollbar("gif-bar", scroll)))
        .children(menu(view, cx))
        .into_any_element()
}

fn heading(label: &str) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(HEADING))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(t::MUTED))
        .child(crate::ui::lift(label.to_uppercase()))
}

// The gifs in two columns, and how tall they are together.
fn rows(id: &'static str, gifs: &[Gif], column: f32, shown: (f32, f32), on: &str, view: &Shared, cx: &mut Context<Client>) -> (AnyElement, f32) {
    // Asked for in the order they're in, or one side would be done before the other has begun.
    gifs.iter().filter_map(|g| view.preview_image_url(&g.picture)).for_each(|src| drop(images::cache().get(&src)));
    let mut height = 0.0f32;
    let columns = g::columns(gifs, 2, column, GAP).into_iter().map(|each| {
        let mut y = 0.0;
        let tiles: Vec<_> = each.into_iter().map(|(n, tall)| {
            let at = y;
            y += tall + GAP;
            if seen((at, tall), shown) { tile(id, n, &gifs[n], (column, tall), on, view, cx) } else { div().w(px(column)).h(px(tall)).into_any_element() }
        }).collect();
        height = height.max(y - GAP);
        div().flex().flex_col().gap(px(GAP)).children(tiles)
    }).collect::<Vec<_>>();
    (div().flex().gap(px(GAP)).children(columns).into_any_element(), height)
}

// A few pixels of one at the edge would only be a line of its colours.
fn seen((y, h): (f32, f32), (top, tall): (f32, f32)) -> bool {
    tall <= 0.0 || y + h > top + EDGE && y < top + tall - EDGE
}

fn tile(id: &'static str, n: usize, gif: &Gif, size: (f32, f32), on: &str, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let src = view.preview_image_url(&gif.picture);
    let picture = src.as_deref().and_then(|s| images::cache().get(s));
    let keeps = is_favorite(view, &gif.page).is_some();
    let (gif_now, gif_menu, on, r) = (gif.clone(), gif.clone(), on.to_string(), px(t::radius_md()));
    div()
        .id((id, n as u64))
        .role(gpui::Role::Button)
        .aria_label(if gif.alt.is_empty() { tr("Gifs").to_string() } else { gif.alt.clone() })
        .relative()
        .w(px(size.0))
        .h(px(size.1))
        .rounded(r)
        .overflow_hidden()
        .cursor_pointer()
        .bg(rgb(t::NEUTRAL_4))
        .hover(|d| d.opacity(0.85))
        .children(images::revealing(src.as_deref(), picture, &[], Some((gif.width, gif.height)), |i| i.size_full().rounded(r).object_fit(gpui::ObjectFit::Cover)))
        .on_release(cx.listener(move |this, _, window, cx| this.post_gif(&on, &gif_now, window, cx)))
        .when(keeps, |d| d.on_mouse_down(gpui::MouseButton::Right, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            *MENU.lock().unwrap() = Some((e.position, gif_menu.clone()));
            cx.notify();
        })))
        .into_any_element()
}

pub fn foot() -> AnyElement {
    div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(g::BY).into_any_element()
}

impl Client {
    // A gif goes out by itself. With something already written it's added to that instead.
    fn post_gif(&mut self, on: &str, gif: &Gif, window: &mut Window, cx: &mut Context<Client>) {
        {
            // All that's needed to show it is here already.
            let view = self.shared.lock().expect("ui state");
            if let Some((big, small)) = view.preview_image_url(&gif.big).filter(|_| !gif.big.is_empty()).zip(view.preview_image_url(&gif.picture)) {
                drop(images::cache().get(&big));
                crate::embeds::stand_in(big, small);
                let data = gryt_core::links::Preview { url: gif.page.clone(), image_id: Some(gif.big.clone()), image_width: Some(gif.big_width), image_height: Some(gif.big_height), status: Some(200), ..Default::default() };
                crate::previews::cache().put(&view.http_base(), &gif.page, data);
            }
        }
        self.toggle_picker("", window, cx);
        let field = if on == crate::chat::THREAD_EMOJI { &self.thread_composer } else { &self.composer };
        field.clone().update(cx, |f, cx| f.post(&gif.page, window, cx));
        cx.notify();
    }
}

// The key saves itself once it's whole, and is then tried.
pub fn setting(view: &Shared, field: &Entity<Composer>, can_edit: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let has = view.overview.giphy_key?;
    let from_host = view.overview.gifs_from_host;
    let base = view.http_base();
    let typed = field.read(cx).text().trim().to_string();
    let mut all = CHECK.lock().unwrap();
    if all.as_ref().is_none_or(|c| c.base != base || !typed.is_empty() && c.key != typed) {
        *all = Some(Check { base: base.clone(), key: typed.clone(), typed: Instant::now(), state: State::Typing });
    }
    let check = all.as_mut().expect("just made");
    if check.state == State::Typing && can_edit && g::looks_right(&typed) {
        if check.typed.elapsed() >= PAUSE {
            check.state = State::Asked;
            save(serde_json::json!(typed), view, cx);
            let (token, key) = (view.token.clone(), typed.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(600));
                fetch("GET", g::address(&base, "", 0), token, move |got| {
                    if let Some(c) = CHECK.lock().unwrap().as_mut().filter(|c| c.base == base && c.key == key) {
                        c.state = got.map_or_else(State::Bad, |_| State::Fine);
                    }
                });
            });
        } else {
            crate::ANIMATE_UNTIL.fetch_max(crate::now_ms() + 100, Ordering::Relaxed);
        }
    }
    let state = check.state.clone();
    drop(all);
    let line = |text: String, colour: u32| div().text_size(px(t::TEXT_SM)).text_color(rgb(colour)).child(text);
    let status = match &state {
        State::Asked => Some(line(tr("Checking\u{2026}").into(), t::MUTED)),
        State::Bad(why) => Some(line(g::trouble(why).into(), t::DANGER_11)),
        _ if has => Some(line(tr(g::ON).into(), t::SUCCESS_11)),
        _ if from_host => Some(line(tr(g::BY_HOST).into(), t::MUTED)),
        _ if !typed.is_empty() && !g::looks_right(&typed) => Some(line(tr("That isn\u{2019}t a whole key.").into(), t::DANGER_11)),
        _ => None,
    };
    let steps = (!has && !from_host).then(|| {
        div().flex().flex_col().gap_1().text_size(px(t::TEXT_SM)).line_height(px(20.0)).children(g::STEPS.iter().enumerate().map(|(n, step)| {
            let text = div().child(format!("{}. {}", n + 1, tr(*step)));
            if n > 0 { return text.into_any_element(); }
            text.id("giphy-open").cursor_pointer().underline().text_color(rgb(t::ACCENT_11)).on_release(cx.listener(|_, _, _, cx| cx.open_url(g::DEVELOPERS))).into_any_element()
        }).collect::<Vec<_>>())
    });
    let remove = (has && can_edit).then(|| {
        let field = field.clone();
        crate::ui::button("giphy-remove", crate::ui::Tone::Neutral, crate::ui::Size::Small).child(tr("Remove the key")).on_release(cx.listener(move |this, _, _, cx| {
            *CHECK.lock().unwrap() = None;
            field.update(cx, |f, cx| f.set_text_quietly("", cx));
            let view = this.shared.clone();
            let view = view.lock().expect("ui state").clone();
            save(serde_json::Value::Null, &view, cx);
            cx.notify();
        }))
    });
    Some(
        crate::server_overview::section(tr(g::SETTING))
            .child(div().w_full().text_size(px(t::TEXT_XS)).line_height(px(t::TEXT_XS * 1.4)).child(tr(g::SETTING_NOTE)))
            .children(steps)
            .when(can_edit && !has, |d| d.child(div().w_full().max_w(px(420.0)).min_h(px(40.0)).child(field.clone())))
            .children(status)
            .when(!from_host, |d| d.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr(g::LIMIT))))
            .children(remove.map(|b| div().flex().child(b)))
            .into_any_element(),
    )
}

fn save(key: serde_json::Value, _view: &Shared, cx: &mut Context<Client>) {
    cx.spawn(async move |this, cx| {
        let _ = this.update(cx, |c, _| {
            let _ = c.commands.send(gryt_core::session::Command::UpdateServerSettings(serde_json::Map::from_iter([("giphyKey".to_string(), key)])));
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gif_that_only_touches_the_edge_isnt_drawn() {
        let at = |y| seen((y, 100.0), (200.0, 300.0));
        assert_eq!([at(0.0), at(105.0), at(107.0), at(493.0), at(495.0), at(600.0)], [false, false, true, true, false, false]);
        assert!(seen((900.0, 100.0), (0.0, 0.0)), "before it's been laid out");
    }
}
