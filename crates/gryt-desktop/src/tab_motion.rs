use gryt_core::lang::{Msg, msg, tr};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::{select, theme as t, ui, Client};

pub const OPENING: [Msg; 5] = [msg("Grow"), msg("Rise"), msg("Slide out of +"), msg("Pop"), msg("None")];
pub const CLOSING: [Msg; 4] = [msg("Shrink"), msg("Drop"), msg("Fade, then close"), msg("None")];
pub const PAGE: [Msg; 3] = [msg("Fade"), msg("Zoom in"), msg("None")];
const SAVED: &str = "browserMotion";
const EASE: (f32, f32, f32, f32) = (0.2, 0.8, 0.2, 1.0);
const PAGE_MS: f32 = 220.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Motion {
    opening: usize,
    closing: usize,
    page: usize,
    reduced: bool,
}

static MOTION: Mutex<Option<Motion>> = Mutex::new(None);

impl Motion {
    fn read(v: &serde_json::Value) -> Motion {
        let pick = |key: &str, of: usize| v[key].as_u64().map_or(0, |n| n as usize).min(of - 1);
        Motion { opening: pick("opening", OPENING.len()), closing: pick("closing", CLOSING.len()), page: pick("page", PAGE.len()), reduced: v["reduced"].as_bool().unwrap_or(false) }
    }

    // Off here or in the system, everything lands at once.
    fn shown(self) -> Motion {
        if self.reduced || gryt_core::spring::reduced() { Motion { opening: OPENING.len() - 1, closing: CLOSING.len() - 1, page: PAGE.len() - 1, ..self } } else { self }
    }
}

fn motion() -> Motion {
    *MOTION.lock().unwrap().get_or_insert_with(|| Motion::read(&crate::user_store_file::read().get(SAVED, serde_json::Value::Null)))
}

fn change(f: impl FnOnce(&mut Motion)) {
    let mut m = motion();
    f(&mut m);
    *MOTION.lock().unwrap() = Some(m);
    crate::user_store_file::set(SAVED, serde_json::json!({ "opening": m.opening, "closing": m.closing, "page": m.page, "reduced": m.reduced }));
}

// How a tab looks part of the way in or out. `room` is its share of the width it has when it's still.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub room: f32,
    pub opacity: f32,
    pub aside: f32,
    pub down: f32,
    pub scale: f32,
}

const STILL: Pose = Pose { room: 1.0, opacity: 1.0, aside: 0.0, down: 0.0, scale: 1.0 };

fn part(now: f32, from: f32, ms: f32, ease: (f32, f32, f32, f32)) -> f32 {
    match (now - from) / ms {
        p if p <= 0.0 => 0.0,
        p if p >= 1.0 => 1.0,
        p => t::cubic_bezier(ease.0, ease.1, ease.2, ease.3, p),
    }
}

// None once it's over.
fn opening(kind: usize, at: f32) -> Option<Pose> {
    let k = |ms: f32| part(at, 0.0, ms, EASE);
    let (ms, pose) = match kind {
        0 => (300.0, Pose { room: k(300.0), opacity: k(240.0), ..STILL }),
        1 => (360.0, Pose { room: k(300.0), down: 1.0 - k(360.0), ..STILL }),
        2 => (330.0, Pose { room: k(330.0), opacity: k(330.0), aside: 0.5 * (1.0 - k(330.0)), ..STILL }),
        3 => (390.0, Pose { room: k(270.0), opacity: k(390.0), scale: 0.7 + 0.3 * part(at, 0.0, 390.0, (0.3, 1.35, 0.5, 1.0)), ..STILL }),
        _ => return None,
    };
    (at < ms).then_some(pose)
}

fn closing(kind: usize, at: f32) -> Option<Pose> {
    let left = |from: f32, ms: f32| 1.0 - part(at, from, ms, EASE);
    let (ms, pose) = match kind {
        0 => (260.0, Pose { room: left(0.0, 260.0), opacity: left(0.0, 200.0), ..STILL }),
        1 => (400.0, Pose { room: left(100.0, 300.0), down: 1.1 * part(at, 0.0, 225.0, (0.42, 0.0, 1.0, 1.0)), ..STILL }),
        2 => (420.0, Pose { room: left(150.0, 270.0), opacity: left(0.0, 150.0), ..STILL }),
        _ => return None,
    };
    (at < ms).then_some(pose)
}

struct Slot<T> {
    id: u32,
    tab: T,
    born: Option<i64>,
    gone: Option<i64>,
}

// The tabs on screen: the browser's own, and those still on their way out.
struct Row<T>(Vec<Slot<T>>);

impl<T> Row<T> {
    fn step(&mut self, tabs: Vec<(u32, T)>, now: i64, m: Motion) {
        let first = self.0.is_empty();
        let mut old: Vec<Slot<T>> = std::mem::take(&mut self.0);
        let ids: Vec<u32> = tabs.iter().map(|(id, _)| *id).collect();
        let born_of: HashMap<u32, Option<i64>> = old.iter().filter(|s| s.gone.is_none()).map(|s| (s.id, s.born)).collect();
        self.0 = tabs.into_iter().map(|(id, tab)| Slot { id, tab, born: born_of.get(&id).copied().unwrap_or((!first).then_some(now)), gone: None }).collect();
        old.retain(|s| s.gone.is_none() || !ids.contains(&s.id));
        // One that's leaving stays right of the tab it was right of.
        let mut before = None;
        for mut s in old {
            if ids.contains(&s.id) {
                before = Some(s.id);
                continue;
            }
            let gone = *s.gone.get_or_insert(now);
            if closing(m.closing, (now - gone) as f32).is_some() {
                let at = before.and_then(|b| self.0.iter().position(|x| x.id == b)).map_or(0, |i| i + 1);
                before = Some(s.id);
                self.0.insert(at, s);
            }
        }
    }

    fn pose(s: &Slot<T>, now: i64, m: Motion) -> Pose {
        match (s.gone, s.born) {
            (Some(at), _) => closing(m.closing, (now - at) as f32),
            (_, Some(at)) => opening(m.opening, (now - at) as f32),
            _ => None,
        }
        .unwrap_or(STILL)
    }
}

type Rows = HashMap<u32, Row<crate::shared_browser::Tab>>;

thread_local! {
    static MET: RefCell<HashSet<(u32, u32)>> = RefCell::new(HashSet::new());
    static ROWS: RefCell<Rows> = RefCell::new(HashMap::new());
    // Which tab's page is up in each browser, and since when.
    static UP: RefCell<HashMap<u32, (u32, i64)>> = RefCell::new(HashMap::new());
}

fn keep_drawing(until: i64) {
    crate::ANIMATE_UNTIL.fetch_max(until, std::sync::atomic::Ordering::Relaxed);
}

pub fn row(host: u32, tabs: &[crate::shared_browser::Tab]) -> Vec<(crate::shared_browser::Tab, Pose)> {
    let (now, m) = (crate::now_ms(), motion().shown());
    ROWS.with(|rows| {
        let mut rows = rows.borrow_mut();
        let row = rows.entry(host).or_insert(Row(vec![]));
        row.step(tabs.iter().map(|t| (t.id, t.clone())).collect(), now, m);
        let out: Vec<_> = row.0.iter().map(|s| (s.tab.clone(), Row::pose(s, now, m))).collect();
        if row.0.iter().any(|s| s.gone.is_some()) || out.iter().any(|(_, p)| *p != STILL) {
            keep_drawing(now + 50);
        }
        out
    })
}

pub fn slot(pose: Pose, tab: impl IntoElement) -> gpui::Div {
    let mut slot = div().flex_none().h(px(38.0)).mr(px(2.0 * pose.room)).min_w(px(44.0 * pose.room)).max_w(px(220.0 * pose.room)).when(pose != STILL, |d| d.overflow_hidden());
    let style = slot.style();
    (style.flex_grow, style.flex_shrink, style.flex_basis) = (Some(pose.room), Some(1.0), Some(px(0.0).into()));
    slot.child(div().relative().w_full().opacity(pose.opacity).left(gpui::relative(pose.aside)).top(px(38.0 * pose.down)).child(ui::scaled_from(pose.scale, (0.0, 1.0), tab)))
}

// How far the page of the tab that was just opened or picked has come in, and how large it's drawn.
pub fn page(host: u32, tab: u32, empty: bool) -> (f32, f32) {
    let (now, kind) = (crate::now_ms(), motion().shown().page);
    let since = UP.with(|up| {
        let mut up = up.borrow_mut();
        let at = up.entry(host).or_insert((tab, 0));
        if at.0 != tab {
            // A new tab comes in once. Going back to it, it's just there.
            let met = MET.with(|m| {
                let mut met = m.borrow_mut();
                met.insert((host, at.0));
                !met.insert((host, tab))
            });
            *at = (tab, if empty && met { 0 } else { now });
        }
        at.1
    });
    let k = if kind == PAGE.len() - 1 { 1.0 } else { part((now - since) as f32, 0.0, PAGE_MS, EASE) };
    if k < 1.0 {
        keep_drawing(now + 50);
    }
    (k, if kind == 1 { 0.96 + 0.04 * k } else { 1.0 })
}

pub fn panel(shut: fn(), cx: &mut Context<Client>) -> AnyElement {
    let m = motion();
    let pick = |id: &'static str, label: &'static str, all: &'static [Msg], at: usize, set: fn(&mut Motion, usize), cx: &mut Context<Client>| {
        let options = all.iter().enumerate().map(|(i, name)| (tr(*name).to_string(), i == at, std::rc::Rc::new(move |_: &mut Client| change(|m| set(m, i))) as select::Pick)).collect();
        div().mt_4().flex().items_center().justify_between().text_size(px(t::TEXT_SM)).child(label).child(div().w(px(170.0)).child(select::select_small(id, tr(all[at]), options, cx)))
    };
    ui::popover("browser-motion")
        .w(px(320.0))
        .occlude()
        .on_mouse_down_out(cx.listener(move |_, _, _, cx| {
            if !select::any_open() {
                shut();
                cx.notify();
            }
        }))
        .child(ui::popover_title(tr("Animations")))
        .when(!m.reduced, |d| {
            d.child(pick("browser-motion-opening", tr("Opening a tab"), &OPENING, m.opening, |m, i| m.opening = i, cx))
                .child(pick("browser-motion-closing", tr("Closing a tab"), &CLOSING, m.closing, |m, i| m.closing = i, cx))
                .child(pick("browser-motion-page", tr("The page"), &PAGE, m.page, |m, i| m.page = i, cx))
        })
        .child(div().mt_4().flex().items_center().justify_between().text_size(px(t::TEXT_SM)).child(tr("Reduced motion")).child(ui::switch("browser-motion-reduced", m.reduced).on_click(cx.listener(|_, _, _, cx| {
            change(|m| m.reduced = !m.reduced);
            cx.notify();
        }))))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(r: &Row<()>) -> Vec<u32> {
        r.0.iter().map(|s| s.id).collect()
    }

    #[test]
    fn a_closed_tab_leaves_from_where_it_was() {
        let m = Motion::default();
        let tabs = |ids: &[u32]| ids.iter().map(|i| (*i, ())).collect::<Vec<_>>();
        let mut row = Row(vec![]);
        row.step(tabs(&[1, 2, 3]), 0, m);
        assert!(row.0.iter().all(|s| Row::pose(s, 0, m) == STILL), "tabs that were already open just stand there");
        row.step(tabs(&[1, 3, 4]), 1000, m);
        assert_eq!(ids(&row), [1, 2, 3, 4]);
        assert_eq!(Row::pose(&row.0[3], 1000, m).room, 0.0);
        let half = Row::pose(&row.0[1], 1100, m).room;
        assert!(half > 0.0 && half < 1.0);
        row.step(tabs(&[1, 3, 4]), 1400, m);
        assert_eq!(ids(&row), [1, 3, 4]);
        assert!(row.0.iter().all(|s| Row::pose(s, 1400, m) == STILL));
        row.step(tabs(&[1, 3]), 2000, Motion { reduced: true, ..m }.shown());
        assert_eq!(ids(&row), [1, 3], "with reduced motion it's gone at once");
    }

    #[test]
    fn a_saved_choice_from_another_version_still_reads() {
        let m = Motion::read(&serde_json::json!({ "opening": 99, "page": 1, "reduced": true }));
        assert_eq!(m, Motion { opening: OPENING.len() - 1, closing: 0, page: 1, reduced: true });
    }
}
