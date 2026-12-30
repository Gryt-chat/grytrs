use gryt_core::lang::{Msg, tr};
use crate::owl::{self, Line, Props};
use crate::{theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Bounds, Context, Pixels, Window};
use crate::ui::Release;
use crate::theme::rgb;
use gryt_core::guide_owl::Mood;
use gryt_core::tour::{self as tr, Enter, Rect};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone)]
enum Phase {
    Hello(i64),
    Ask,
    Fade(i64),
    Hops(Vec<&'static str>, i64),
    Settle(i64),
    Point(Vec<(&'static str, Msg)>, i64),
    Seek(i64),
    Fly(i64),
    Shown,
}

#[derive(Debug, Clone)]
pub struct State {
    pub index: usize,
    phase: Phase,
    greeted: bool,
    waving: bool,
    focusing: bool,
    focus_shown: bool,
    shown: usize,
    rect: Option<Rect>,
    hop: Option<Rect>,
    pointing: Option<(Rect, &'static str, &'static str)>,
    bye_at: Option<i64>,
    gone: bool,
    entered_at: i64,
    acted: bool,
    walking: bool,
    welcomed: Option<i64>,
    pub owner: bool,
    pub press: Option<(f32, f32)>,
}

static ANCHORS: Mutex<Option<HashMap<&'static str, (Bounds<Pixels>, u64)>>> = Mutex::new(None);
// Counted in frames, not ms: a window macOS isn't showing gets no frames, so every anchor would look stale.
static FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn anchor(name: &'static str) -> AnyElement {
    gpui::canvas(
        move |bounds, _, _| {
            ANCHORS.lock().expect("tour anchors").get_or_insert_with(HashMap::new).insert(name, (bounds, FRAME.load(std::sync::atomic::Ordering::Relaxed)));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

static PASSWORD_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn note_password_focused() {
    PASSWORD_AT.store(FRAME.load(std::sync::atomic::Ordering::Relaxed) + 1, std::sync::atomic::Ordering::Relaxed);
}

fn password_focused() -> bool {
    let at = PASSWORD_AT.load(std::sync::atomic::Ordering::Relaxed);
    at > 0 && (FRAME.load(std::sync::atomic::Ordering::Relaxed) + 1).saturating_sub(at) <= 1
}

thread_local! {
    static PANES: std::cell::RefCell<HashMap<&'static str, gpui::ScrollHandle>> = std::cell::RefCell::new(HashMap::new());
}

// One scroll handle per dialog that can hold a target, kept across frames so `follow` can reach it.
pub fn pane(key: &'static str) -> gpui::ScrollHandle {
    PANES.with(|p| p.borrow_mut().entry(key).or_insert_with(gpui::ScrollHandle::new).clone())
}

static WANT_VISIBLE: Mutex<Option<&'static str>> = Mutex::new(None);

// Called where a page scrolls: brings the step's target into the pane once, as `scrollIntoView` does.
pub fn follow(pane: &gpui::ScrollHandle) {
    let want = *WANT_VISIBLE.lock().expect("tour scroll");
    if let Some(b) = want.and_then(drawn) {
        let view = pane.bounds();
        let x = b.origin.x + b.size.width / 2.0;
        if x >= view.origin.x && x <= view.origin.x + view.size.width {
            crate::call_motion::scroll_nearest("tour-scroll", pane, b, 0.0);
            *WANT_VISIBLE.lock().expect("tour scroll") = None;
        }
    }
    crate::call_motion::step_scroll("tour-scroll", pane);
}

fn drawn(name: &str) -> Option<Bounds<Pixels>> {
    let held = ANCHORS.lock().expect("tour anchors");
    let (b, at) = held.as_ref()?.get(name)?;
    (FRAME.load(std::sync::atomic::Ordering::Relaxed) - at <= 1 && b.size.width + b.size.height > px(0.0)).then_some(*b)
}

fn rect(name: &str) -> Option<Rect> {
    drawn(name).map(|b| Rect { left: f32::from(b.origin.x), top: f32::from(b.origin.y) - crate::titlebar::height(), width: f32::from(b.size.width), height: f32::from(b.size.height) })
}

fn pause(ms: i64) -> i64 {
    if gryt_core::spring::reduced() { 0 } else { ms }
}

impl State {
    fn steps(&self) -> &'static [tr::Step] {
        tr::steps(self.owner)
    }
}

pub fn start(st: &mut Shared) {
    begin_tour(st, false, None);
}

pub fn start_owner(st: &mut Shared) {
    begin_tour(st, true, None);
}

pub fn welcome_owner(st: &mut Shared) {
    begin_tour(st, true, Some(Phase::Ask));
}

static TOUR_FOR: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

pub fn after_creating(host: &str) {
    crate::local_store::set_item(tr::OWNER_TOUR_FOR_KEY, host.to_string());
    *TOUR_FOR.lock().unwrap() = Some(Some(host.to_string()));
}

fn just_created(host: &str) -> bool {
    let mut held = TOUR_FOR.lock().unwrap();
    let pending = held.get_or_insert_with(|| crate::local_store::get_item(tr::OWNER_TOUR_FOR_KEY));
    if pending.as_deref() != Some(host) {
        return false;
    }
    *pending = None;
    crate::local_store::remove_item(tr::OWNER_TOUR_FOR_KEY);
    true
}

static TELL_SERVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// True once after the tour was seen, so the server can keep it from the owner's other devices.
pub fn take_owner_seen() -> bool {
    TELL_SERVER.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub fn owner_seen_here() -> bool {
    crate::local_store::get_item(tr::OWNER_SEEN_KEY).as_deref() == Some("true")
}

fn mark_owner_seen() {
    TELL_SERVER.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::local_store::set_item(tr::OWNER_SEEN_KEY, "true".into());
}

fn begin_tour(st: &mut Shared, owner: bool, phase: Option<Phase>) {
    owl::reset();
    st.user_settings = None;
    st.add_server = None;
    let now = crate::now_ms();
    let welcomed = matches!(phase, Some(Phase::Ask)).then_some(now);
    st.tour = Some(State {
        index: 0,
        phase: phase.unwrap_or(Phase::Hello(now + pause(tr::HELLO_MS))),
        greeted: false,
        waving: true,
        focusing: false,
        focus_shown: false,
        shown: 0,
        rect: None,
        hop: None,
        pointing: None,
        bye_at: None,
        gone: false,
        entered_at: now,
        acted: false,
        walking: true,
        welcomed,
        owner,
        press: None,
    });
}

pub fn go_to(tour: &mut State, index: usize) {
    let now = crate::now_ms();
    tour.index = index.min(tour.steps().len() - 1);
    tour.entered_at = now;
    tour.acted = false;
    tour.walking = true;
    tour.focusing = false;
    tour.pointing = None;
    tour.phase = if tour.greeted { begin(tour, now) } else { Phase::Hello(now + pause(tr::HELLO_MS)) };
}

fn begin(tour: &mut State, now: i64) -> Phase {
    tour.waving = false;
    tour.focus_shown = false;
    Phase::Fade(now + pause(tr::FADE_MS))
}

fn show_around(tour: &mut State) {
    tour.greeted = true;
    tour.entered_at = crate::now_ms();
    tour.phase = begin(tour, tour.entered_at);
}

fn goodbye(tour: &mut State) {
    tour.bye_at.get_or_insert(crate::now_ms());
    if tour.owner {
        mark_owner_seen();
    }
}

fn forward(tour: &mut State) {
    if tour.index + 1 >= tour.steps().len() {
        goodbye(tour);
    } else {
        let next = tour.index + 1;
        go_to(tour, next);
    }
}

pub fn escape(st: &mut Shared) {
    let Some(tour) = st.tour.as_mut() else { return };
    // A second Escape doesn't wait for the goodbye.
    if tour.bye_at.is_some() {
        if tour.owner {
            mark_owner_seen();
        }
        st.tour = None;
    } else {
        goodbye(tour);
    }
}

fn enter(st: &mut Shared, what: Enter) {
    match what {
        Enter::Reset => {
            st.user_settings = None;
            st.add_server = None;
        }
        Enter::Settings(tab) => st.user_settings = Some(tab.to_string()),
        Enter::CloseAddServer => st.add_server = None,
        Enter::ServerSettings(tab, page) => st.tour_settings = Some((tab.to_string(), page.to_string())),
    }
}

pub fn tick(st: &mut Shared) {
    FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = crate::now_ms();
    if st.tour.is_none() && !st.host.is_empty() && st.is_owner && tr::welcomes_owner(just_created(&st.host), crate::local_store::get_item(tr::OWNER_SEEN_KEY).as_deref()) {
        welcome_owner(st);
    }
    let Some(mut tour) = st.tour.take() else { return };
    if let Some(at) = tour.bye_at {
        let wait = if gryt_core::spring::reduced() { 1500 } else { tr::BYE_MS };
        tour.gone = now >= at + wait;
        if now >= at + wait + 450 {
            if tour.owner {
                mark_owner_seen();
            }
            return;
        }
    }
    let step = tour.steps()[tour.index];
    if matches!(tour.phase, Phase::Ask) && now >= tour.entered_at + tr::HELLO_MS {
        tour.waving = false;
    }
    if matches!(tour.phase, Phase::Fly(_)) {
        tour.hop = rect(step.target).or(tour.hop);
    }
    loop {
        let next = match tour.phase.clone() {
            Phase::Hello(until) if now >= until => {
                tour.greeted = true;
                Some(begin(&mut tour, now))
            }
            Phase::Fade(until) if now >= until => {
                tour.rect = None;
                tour.shown = tour.index;
                // Before the route, so a Back into this step presses from the same place.
                if step.enter == Some(Enter::Reset) {
                    enter(st, Enter::Reset);
                }
                let route = if step.via_if_hidden && rect(step.target).is_some() { vec![] } else { step.via.to_vec() };
                // What opens without a click, Gryt opens with the force, as in the film.
                let force = !step.via.is_empty() || step.enter.is_some();
                tour.focusing |= force;
                Some(Phase::Hops(route, if force { now + pause(tr::FORCE_MS) } else { now }))
            }
            Phase::Hops(mut route, at) if now >= at => {
                if route.is_empty() {
                    tour.walking = false;
                    if let Some(e) = step.enter {
                        enter(st, e);
                    }
                    tour.entered_at = now;
                    tour.acted = true;
                    Some(Phase::Settle(now + pause(tr::SETTLE_MS)))
                } else {
                    let anchor = route.remove(0);
                    // The previous step can leave a menu open, and pressing its trigger again would shut it.
                    let ahead = route.first().is_some_and(|next| drawn(next).is_some());
                    match drawn(anchor).filter(|_| !ahead) {
                        Some(b) => {
                            tour.press = Some((f32::from(b.origin.x + b.size.width / 2.0), f32::from(b.origin.y + b.size.height / 2.0)));
                            Some(Phase::Hops(route, now + pause(tr::HOP_MS)))
                        }
                        None => Some(Phase::Hops(route, at)),
                    }
                }
            }
            Phase::Settle(until) if now >= until => {
                tour.focusing = false;
                Some(Phase::Point(step.points.to_vec(), now))
            }
            Phase::Point(mut points, at) if now >= at => {
                if points.is_empty() {
                    tour.pointing = None;
                    tour.entered_at = now;
                    Some(Phase::Seek(now + tr::TARGET_WAIT_MS))
                } else {
                    let (target, said) = points.remove(0);
                    match rect(target) {
                        Some(r) => {
                            tour.pointing = Some((r, target, tr(said)));
                            tour.hop = Some(r);
                            Some(Phase::Point(points, now + tr::POINT_MS))
                        }
                        None => Some(Phase::Point(points, now)),
                    }
                }
            }
            Phase::Seek(deadline) => match rect(step.target) {
                Some(r) => {
                    tour.hop = Some(r);
                    *WANT_VISIBLE.lock().expect("tour scroll") = Some(step.target);
                    Some(Phase::Fly(now + pause(tr::FLY_MS)))
                }
                None if now >= deadline => Some(Phase::Fly(now)),
                None => None,
            },
            Phase::Fly(until) if now >= until => {
                tour.hop = None;
                *WANT_VISIBLE.lock().expect("tour scroll") = None;
                tour.focus_shown = true;
                tour.welcomed = None;
                Some(Phase::Shown)
            }
            _ => None,
        };
        match next {
            Some(p) => tour.phase = p,
            None => break,
        }
    }
    // An absent or zero-sized target is waited for and then skipped.
    if !tour.walking && !matches!(tour.phase, Phase::Point(..)) {
        match rect(step.target) {
            Some(r) => tour.rect = Some(r),
            None if tour.acted && now - tour.entered_at >= tr::TARGET_WAIT_MS => forward(&mut tour),
            None => {}
        }
    }
    st.tour = Some(tour);
}

thread_local! {
    static GLIDE: std::cell::Cell<Option<(Rect, Rect, i64)>> = const { std::cell::Cell::new(None) };
}

fn mix(a: Rect, b: Rect, k: f32) -> Rect {
    let m = |x: f32, y: f32| x + (y - x) * k;
    Rect { left: m(a.left, b.left), top: m(a.top, b.top), width: m(a.width, b.width), height: m(a.height, b.height) }
}

fn gliding(to: Rect, now: i64) -> Rect {
    let along = |since: i64| t::ease_spring(((now - since) as f32 / t::DUR_SPRING_MS as f32).min(1.0));
    GLIDE.with(|g| {
        let (from, aim, since) = g.get().unwrap_or((to, to, now));
        let (from, since) = if aim == to { (from, since) } else { (mix(from, aim, along(since)), now) };
        g.set(Some((from, to, since)));
        mix(from, to, along(since))
    })
}

fn paint_scrim(bounds: Bounds<Pixels>, c: Rect, window: &mut Window) {
    let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (l, t0) = (c.left.max(0.0), c.top.max(0.0));
    let (r, b0) = ((c.left + c.width).min(w), (c.top + c.height).min(h));
    let pt = |x: f32, y: f32| gpui::point(px(ox + x), px(oy + y));
    let mut b = gpui::PathBuilder::fill();
    b.add_polygon(&[pt(0.0, 0.0), pt(w, 0.0), pt(w, h), pt(0.0, h)], true);
    if r > l && b0 > t0 {
        let rad = t::radius_lg().min((r - l) / 2.0).min((b0 - t0) / 2.0);
        let mut hole = Vec::new();
        for (cx, cy, from) in [(r - rad, t0 + rad, -90.0f32), (r - rad, b0 - rad, 0.0), (l + rad, b0 - rad, 90.0), (l + rad, t0 + rad, 180.0)] {
            for i in 0..=8 {
                let a = (from + 90.0 * i as f32 / 8.0).to_radians();
                hole.push(pt(cx + rad * a.cos(), cy + rad * a.sin()));
            }
        }
        b.add_polygon(&hole, true);
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.5 });
    }
}

fn act(cx: &mut Context<Client>, f: fn(&mut State)) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |this, _, _, cx| {
        if let Some(tour) = this.shared.lock().expect("ui state").tour.as_mut() {
            f(tour);
        }
        cx.notify();
    })
}

fn controls() -> gpui::Stateful<gpui::Div> {
    div()
        .id("tour-controls")
        .occlude()
        .flex()
        .items_center()
        .gap_2()
        .rounded_full()
        .map(|d| if crate::ui::glassy() { crate::ui::bar_glass(d) } else { d.bg(rgb(t::SURFACE)) })
        .py_1()
        .pr_1()
        .pl_3()
        .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.35), offset: gpui::point(px(0.0), px(10.0)), blur_radius: px(30.0), spread_radius: px(0.0), inset: false }])
}

fn ask(cx: &mut Context<Client>) -> AnyElement {
    controls()
        .pl_1()
        .child(ui::button("tour-not-now", ui::Tone::Ghost, ui::Size::Small).child(tr(tr::NOT_NOW)).on_release(act(cx, goodbye)))
        .child(ui::button("tour-show-around", ui::Tone::Primary, ui::Size::Small).child(tr(tr::SHOW_ME_AROUND)).on_release(act(cx, show_around)))
        .into_any_element()
}

fn pill(index: usize, of: usize, cx: &mut Context<Client>) -> AnyElement {
    let last = index + 1 == of;
    controls()
        .child(div().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr::step_label(index, of)))
        .child(ui::button("tour-skip", ui::Tone::Ghost, ui::Size::Small).child(tr(tr::SKIP)).on_release(act(cx, goodbye)))
        .when(index > 0, |d| {
            d.child(ui::button("tour-back", ui::Tone::Neutral, ui::Size::Small).child(tr(tr::BACK)).on_release(
                act(cx, |tour| {
                    let back = tour.index.saturating_sub(1);
                    go_to(tour, back);
                }),
            ))
        })
        .child(ui::button("tour-next", ui::Tone::Primary, ui::Size::Small).child(if last { tr(tr::DONE) } else { tr(tr::NEXT) }).on_release(act(cx, forward)))
        .into_any_element()
}

// The bubble springs from 0.6 to full size; GPUI can't scale an element, so its measures scale instead.
fn bubble(line: &Line, pop: f32, above: bool) -> gpui::Stateful<gpui::Div> {
    let k = 0.6 + 0.4 * pop;
    div()
        .id("tour-bubble")
        .absolute()
        .max_w(px(280.0 * k))
        .px(px(13.0 * k))
        .py(px(9.0 * k))
        .rounded(px(16.0 * k))
        .bg(rgb(t::NEUTRAL_12))
        .text_color(rgb(t::NEUTRAL_1))
        .opacity((pop * 1.5).min(1.0))
        .shadow(vec![gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.4), offset: gpui::point(px(0.0), px(18.0 * k)), blur_radius: px(50.0 * k), spread_radius: px(0.0), inset: false }])
        .child(crate::probe::probe(if above { "tour-bubble-above" } else { "tour-bubble-below" }))
        .child(
            div()
                .text_size(px(17.0 * k))
                .line_height(px(17.0 * 1.3 * k))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(line.title.clone()),
        )
        .children(line.body.clone().map(|b| div().mt(px(4.0 * k)).text_size(px(14.0 * k)).line_height(px(20.0 * k)).opacity(0.8).child(b)))
}

pub fn overlay(view: &Shared, size: (f32, f32), window: &Window, cx: &mut Context<Client>) -> Option<AnyElement> {
    let tour = view.tour.as_ref()?;
    let now = crate::now_ms();
    let (w, h) = size;
    let bye = tour.bye_at.is_some();
    let reduced = gryt_core::spring::reduced();
    let shown = tour.steps()[tour.shown];
    let asking = matches!(tour.phase, Phase::Ask);
    let goodbye_line = if asking { tr(tr::OWNER_LATER) } else if tour.owner { tr(tr::OWNER_BYE) } else { tr(tr::BYE) };
    let lit = if tour.focus_shown && !bye { tour.rect } else { None };
    let line = |id: &str, title: &str, body: Option<&str>| Line { id: id.into(), title: title.into(), body: body.map(str::to_string) };
    let said = if bye {
        Some(line("bye", tr(goodbye_line), None))
    } else if asking {
        Some(line("ask", tr(tr::OWNER_HELLO), Some(tr(tr::OWNER_ASK))))
    } else if tour.waving {
        Some(line("hello", tr(tr::HELLO), None))
    } else if let Some((_, id, said)) = tour.pointing {
        Some(line(id, said, None))
    } else {
        lit.map(|_| line(shown.id, tr(shown.title), Some(tr(shown.body))))
    };
    let spot = lit.or(tour.pointing.filter(|_| !bye).map(|p| p.0));
    let props = Props {
        target: tour.hop.or(lit),
        line: said,
        mood: if tour.waving || bye || asking { Mood::Happy } else { shown.mood },
        waving: (tour.waving || bye) && !reduced,
        point: shown.point,
        focusing: tour.focusing && !bye,
        gone: tour.gone,
        hiding: password_focused(),
    };
    let props_hiding = props.hiding;
    let mouse = window.mouse_position();
    let cursor = (f32::from(mouse.x), f32::from(mouse.y) - crate::titlebar::height());
    let f = owl::frame(&props, size, cursor, now);

    let mut layer = div().absolute().inset_0();
    let dim = match (tour.welcomed.filter(|_| spot.is_none()), tour.bye_at) {
        (None, _) => 0.0,
        (Some(_), Some(at)) => {
            let leaves = at + if reduced { 1500 } else { tr::BYE_MS };
            1.0 - ((now - leaves) as f32 / pause(450).max(1) as f32).clamp(0.0, 1.0)
        }
        (Some(since), None) => ((now - since) as f32 / pause(tr::FADE_MS).max(1) as f32).clamp(0.0, 1.0),
    };
    if dim > 0.0 {
        // Same darkness as the spotlight scrim, so the first step's cut takes over without a jump.
        let d = div().id("owner-welcome-dim").absolute().inset_0().bg(gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.5 * dim });
        layer = layer.child(if asking && !bye { d.occlude() } else { d });
    }
    if let Some(target) = spot {
        let c = if reduced { tr::cut(target) } else { gliding(tr::cut(target), now) };
        layer = layer
            .child(gpui::canvas(|_, _, _| {}, move |bounds, _, window, _| paint_scrim(bounds, c, window)).absolute().inset_0())
            .child(div().absolute().left(px(c.left)).top(px(c.top)).w(px(c.width)).h(px(c.height)).rounded(px(t::radius_lg())).border_2().border_color(rgb(t::ACCENT)));
    }
    layer = layer.child(gpui::canvas(|_, _, _| {}, move |bounds, _, window, _| owl::paint(&props, bounds, now, window)).absolute().inset_0());

    // Laid out from where it's going, not where it is mid-flight, so nothing flips sides on the way.
    let half = tr::OWL_SIZE / 2.0;
    let home = f.home;
    let controls_below = home.y + half + tr::OWL_GAP + 40.0 < h;
    let asks = asking && !bye;
    let row = if lit.is_some() || asks { 48.0 } else { 0.0 };
    let k = 0.6 + 0.4 * f.pop;
    let measured = ["tour-bubble-above", "tour-bubble-below"].iter().filter_map(|n| crate::probe::drawn_since(n, now - 100)).map(|b| f32::from(b.size.height) / k).next();
    let bubble_h = measured.unwrap_or(120.0);
    let above = home.y - half - tr::OWL_GAP - bubble_h - if controls_below { 0.0 } else { row } >= tr::OWL_EDGE;
    let left = (home.x - half).max(tr::OWL_EDGE).min(w - 280.0 - tr::OWL_EDGE) - home.x + f.pos.0;
    if let (Some(said), true) = (&f.said, f.pop > 0.01) {
        let b = bubble(said, f.pop, above).left(px(left));
        layer = layer.child(if above {
            b.bottom(px(h - (f.pos.1 - half - tr::OWL_GAP - if controls_below { 0.0 } else { row })))
        } else {
            b.top(px(f.pos.1 + half + tr::OWL_GAP + if controls_below { row } else { 0.0 }))
        });
    }
    if (lit.is_some() || asks) && !props_hiding {
        let p = div().absolute().left(px(left)).child(if asks { ask(cx) } else { pill(tour.index, tour.steps().len(), cx) });
        layer = layer.child(if controls_below { p.top(px(f.pos.1 + half + tr::OWL_GAP)) } else { p.bottom(px(h - (f.pos.1 - half - tr::OWL_GAP))) });
    }
    Some(layer.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spotlight_glides_to_the_next_cut_and_turns_from_where_it_is() {
        let r = |left: f32| Rect { left, top: 0.0, width: 10.0, height: 10.0 };
        let ms = t::DUR_SPRING_MS as i64;
        assert_eq!(gliding(r(0.0), 0), r(0.0));
        assert_eq!(gliding(r(100.0), 0), r(0.0), "starts where it was");
        assert_eq!(gliding(r(100.0), ms), r(100.0));
        gliding(r(200.0), ms);
        let mid = gliding(r(0.0), ms + ms / 4).left;
        assert!(mid > 100.0, "a retarget carries on from {mid}, not from the start");
        assert_eq!(gliding(r(0.0), 3 * ms).left, 0.0);
    }

    #[test]
    fn the_owner_welcome_waits_for_an_answer_before_opening_anything() {
        let mut st = Shared::default();
        welcome_owner(&mut st);
        tick(&mut st);
        assert!(st.tour_settings.is_none());
        let tour = st.tour.as_mut().expect("asking");
        assert!(matches!(tour.phase, Phase::Ask) && tour.owner);
        show_around(tour);
        assert!(matches!(tour.phase, Phase::Fade(_)) && tour.greeted);
        welcome_owner(&mut st);
        goodbye(st.tour.as_mut().expect("asking"));
        assert!(matches!(st.tour.as_ref().map(|t| &t.phase), Some(Phase::Ask)));
        assert_eq!(crate::local_store::get_item(tr::OWNER_SEEN_KEY).as_deref(), Some("true"));
    }

    #[test]
    fn a_new_step_fades_the_old_line_and_clamps_to_the_last() {
        let mut st = Shared::default();
        start(&mut st);
        let tour = st.tour.as_mut().expect("started");
        tour.greeted = true;
        tour.waving = true;
        go_to(tour, 1);
        assert!(matches!(tour.phase, Phase::Fade(_)) && !tour.waving && tour.walking);
        go_to(tour, 99);
        assert_eq!(tour.index, tr::STEPS.len() - 1);
        tour.owner = true;
        go_to(tour, 99);
        assert_eq!(tour.index, tr::OWNER_STEPS.len() - 1);
    }
}
