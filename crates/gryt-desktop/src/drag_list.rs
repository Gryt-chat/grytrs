//! motion's `Reorder.Group` for any list: the row you pick up follows the pointer along the list,
//! the others make room on the `LIST` spring, and on release it settles from where it was let go
//! at the speed it was moving. `on_drag` starts it and `on_drag_move` on the list follows it.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use gpui::{div, prelude::*, px, AnyElement, Context, Div, MouseButton, Render, Window};
use gryt_core::spring::{self, Spring};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Axis {
    X,
    Y,
}

/// What a row carries while it's dragged. Which list is in `LIVE`.
#[derive(Clone, Debug)]
pub struct Lift;

/// The row itself moves, so nothing follows the pointer on its own.
pub struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Where each row's slot starts along the list, and how long it is.
type Slots = Vec<(f32, f32)>;

struct Live {
    list: &'static str,
    key: String,
    axis: Axis,
    from: usize,
    over: usize,
    grab: f32,
    at: f32,
    slots: Slots,
    trail: VecDeque<(i64, f32)>,
}

impl Live {
    fn moved(&self) -> f32 {
        let (first, last) = (self.slots[0].0, self.slots.last().map_or(0.0, |s| s.0 + s.1));
        let (start, len) = self.slots[self.from];
        (self.at - self.grab).clamp(first - start, last - start - len)
    }

    /// Pointer speed over the last 100ms, which is what the release hands the spring. Nothing moved
    /// for 50ms reads as held still, since GPUI sends no event while the pointer rests.
    fn velocity(&self, now: i64) -> f32 {
        let recent: Vec<&(i64, f32)> = self.trail.iter().filter(|(t, _)| now - t <= 100).collect();
        match (recent.first(), recent.last()) {
            (Some(a), Some(b)) if b.0 > a.0 && now - b.0 <= 50 => (b.1 - a.1) / ((b.0 - a.0) as f32 / 1000.0),
            _ => 0.0,
        }
    }
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static PRESS: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    static SETTLING: RefCell<HashMap<(&'static str, String), (Spring, i64, bool)>> = RefCell::new(HashMap::new());
}

/// The row whose middle the dragged one's middle has reached: `Reorder`'s swap. Reached rather than
/// passed, since the held row is stopped at the list's ends, where the last middle is exactly.
pub fn over(slots: &Slots, from: usize, moved: f32) -> usize {
    let mid = slots[from].0 + slots[from].1 / 2.0 + moved;
    let mut to = from;
    for (j, (start, len)) in slots.iter().enumerate() {
        let theirs = start + len / 2.0;
        if (j > from && mid >= theirs) || (j < from && mid <= theirs && to == from) {
            to = j;
        }
    }
    to
}

/// How far a row steps aside while another is held over it: the held row's length and the gap.
fn room(slots: &Slots, from: usize) -> f32 {
    let gap = if slots.len() > 1 { slots[1].0 - (slots[0].0 + slots[0].1) } else { 0.0 };
    slots[from].1 + gap
}

/// Where row `j` should be drawn from its slot while `from` is held over `over`.
pub fn aside(slots: &Slots, from: usize, over: usize, j: usize) -> f32 {
    if from < j && j <= over {
        -room(slots, from)
    } else if over <= j && j < from {
        room(slots, from)
    } else {
        0.0
    }
}

/// Where the held row's new slot starts once it's dropped at `over`.
pub fn landing(slots: &Slots, from: usize, over: usize) -> f32 {
    if over > from { slots[over].0 + slots[over].1 - slots[from].1 } else { slots[over].0 }
}

fn coord(axis: Axis, p: gpui::Point<gpui::Pixels>) -> f32 {
    f32::from(if axis == Axis::X { p.x } else { p.y })
}

fn keep_drawing(now: i64) {
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
}

/// The offset to draw a row at, and whether it's drawn over the others: held, or settling from a release.
fn offset(list: &'static str, ix: usize, key: &str, now: i64) -> (f32, bool) {
    let held = LIVE.with(|l| {
        l.borrow().as_ref().filter(|l| l.list == list).map(|l| if l.from == ix { (l.moved(), true) } else { (aside(&l.slots, l.from, l.over, ix), false) })
    });
    if let Some((d, true)) = held {
        keep_drawing(now);
        return (d, true);
    }
    let target = held.map_or(0.0, |(d, _)| d);
    SETTLING.with(|s| {
        let mut s = s.borrow_mut();
        let k = (list, key.to_string());
        if target == 0.0 && !s.contains_key(&k) {
            return (0.0, false);
        }
        let (spring, at, top) = s.entry(k.clone()).or_insert((Spring::new(0.0, spring::LIST), now, false));
        let top = *top;
        spring.set_target(target as f64);
        spring.step((now - *at).max(0) as f64 / 1000.0);
        *at = now;
        let v = spring.value as f32;
        if spring.is_settled() && target == 0.0 {
            s.remove(&k);
        } else {
            keep_drawing(now);
        }
        (v, top)
    })
}

/// Row `ix` of `n` in `list`, under `key`, which stays with it through a reorder. `lift` styles the
/// held row (a shadow, `whileDrag`'s look); a row that can't move passes `movable: false`.
pub fn row<V: 'static>(
    list: &'static str,
    axis: Axis,
    ix: usize,
    n: usize,
    key: &str,
    movable: bool,
    child: AnyElement,
    lift: impl FnOnce(Div) -> Div,
    cx: &mut Context<V>,
) -> AnyElement {
    if !cx.has_active_drag() {
        release(list, false);
    }
    let (d, on_top) = offset(list, ix, key, crate::now_ms());
    publish();
    let held = LIVE.with(|l| l.borrow().as_ref().is_some_and(|l| l.list == list && l.from == ix));
    let inner = div().relative().map(|e| if axis == Axis::X { e.left(px(d)) } else { e.top(px(d)) }).child(child);
    let inner = if held { lift(inner).into_any_element() } else { inner.into_any_element() };
    let moving = if on_top { gpui::deferred(inner).with_priority(1).into_any_element() } else { inner };
    div()
        .id(gpui::SharedString::from(format!("drag-{list}-{key}")))
        .relative()
        .flex_none()
        .child(crate::probe::probe(format!("drag-{list}-{ix}")))
        .child(moving)
        .when(movable, |e| grab(e, list, axis, ix, n, key))
        .into_any_element()
}

/// Makes `e` the handle that picks row `ix` up, for a row that isn't a handle all over.
pub fn grab<E: StatefulInteractiveElement>(e: E, list: &'static str, axis: Axis, ix: usize, n: usize, key: &str) -> E {
    let key = key.to_string();
    // From the press, not from where GPUI's threshold started the drag, so the row keeps under the pointer.
    e.on_mouse_down(MouseButton::Left, move |ev, _, _| PRESS.with(|p| p.set(coord(axis, ev.position))))
        .on_drag(Lift, move |_, _, window, cx| {
            let at = coord(axis, window.mouse_position());
            start(list, axis, &key, ix, n, PRESS.with(|p| p.get()), at);
            cx.new(|_| NoGhost)
        })
}

fn start(list: &'static str, axis: Axis, key: &str, from: usize, n: usize, grab: f32, at: f32) {
    let slots: Option<Slots> = (0..n)
        .map(|i| {
            crate::probe::bounds(&format!("drag-{list}-{i}"))
                .map(|b| if axis == Axis::X { (f32::from(b.origin.x), f32::from(b.size.width)) } else { (f32::from(b.origin.y), f32::from(b.size.height)) })
        })
        .collect();
    let Some(slots) = slots.filter(|s| from < s.len()) else { return };
    let trail = VecDeque::from([(crate::now_ms(), at)]);
    LIVE.with(|l| *l.borrow_mut() = Some(Live { list, axis, key: key.to_string(), from, over: from, grab, at, slots, trail }));
}

fn follow(list: &'static str, p: gpui::Point<gpui::Pixels>) {
    LIVE.with(|l| {
        if let Some(l) = l.borrow_mut().as_mut().filter(|l| l.list == list) {
            let now = crate::now_ms();
            l.at = coord(l.axis, p);
            l.trail.push_back((now, l.at));
            while l.trail.front().is_some_and(|(t, _)| now - t > 100) {
                l.trail.pop_front();
            }
            l.over = over(&l.slots, l.from, l.moved());
        }
    });
}

/// Lets go. With `commit` the rows that stepped aside carry on from where they are drawn into their
/// new slots; either way the held one springs from where it was let go, at the pointer's speed.
fn release(list: &'static str, commit: bool) -> Option<(usize, usize)> {
    release_at(list, commit, crate::now_ms())
}

fn release_at(list: &'static str, commit: bool, now: i64) -> Option<(usize, usize)> {
    let l = LIVE.with(|l| l.borrow_mut().take_if(|l| l.list == list))?;
    let to = if commit { l.over } else { l.from };
    let shift = room(&l.slots, l.from) as f64;
    SETTLING.with(|s| {
        let mut s = s.borrow_mut();
        for ((_, key), (spring, at, _)) in s.iter_mut().filter(|((name, _), _)| *name == list) {
            spring.step((now - *at).max(0) as f64 / 1000.0);
            *at = now;
            if commit && spring.target != 0.0 && *key != l.key {
                spring.value -= spring.target.signum() * shift;
            }
            spring.set_target(0.0);
        }
        let mut held = Spring::new((l.slots[l.from].0 + l.moved() - landing(&l.slots, l.from, to)) as f64, spring::LIST);
        held.velocity = l.velocity(now) as f64;
        held.set_target(0.0);
        s.insert((list, l.key.clone()), (held, now, true));
    });
    keep_drawing(now);
    (to != l.from).then_some((l.from, to))
}

/// The list the rows sit in: it follows the pointer and hands `commit` the move on release.
pub fn list<V: 'static, E: InteractiveElement>(
    list: &'static str,
    e: E,
    commit: impl Fn(&mut V, usize, usize, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> E {
    let commit = std::rc::Rc::new(commit);
    let other = commit.clone();
    e.on_drag_move::<Lift>(move |ev, _, _| follow(list, ev.event.position))
        .capture_any_mouse_up(cx.listener(move |this, _, _, cx| {
            if let Some((from, to)) = release(list, true) {
                commit(this, from, to, cx);
            }
            cx.notify();
        }))
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if let Some((from, to)) = release(list, true) {
                    other(this, from, to, cx);
                }
                cx.notify();
            }),
        )
}

static SNAPSHOT: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);

fn publish() {
    let live = LIVE.with(|l| {
        l.borrow().as_ref().map(|l| serde_json::json!({ "list": l.list, "from": l.from, "over": l.over, "moved": l.moved(), "velocity": l.velocity(crate::now_ms()) }))
    });
    let settling = SETTLING.with(|s| s.borrow().len());
    *SNAPSHOT.lock().expect("drag snapshot") = Some(serde_json::json!({ "lifted": live, "settling": settling }));
}

/// The drag going on and how many rows are still settling, for the debug socket's `state`.
pub fn snapshot() -> serde_json::Value {
    SNAPSHOT.lock().expect("drag snapshot").clone().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots() -> Slots {
        (0..4).map(|i| (i as f32 * 50.0, 40.0)).collect()
    }

    #[test]
    fn it_swaps_once_the_middle_passes_the_next_middle() {
        let s = slots();
        assert_eq!(over(&s, 0, 49.0), 0);
        assert_eq!(over(&s, 0, 51.0), 1);
        assert_eq!(over(&s, 0, 101.0), 2);
        assert_eq!(over(&s, 3, -51.0), 2);
        assert_eq!(over(&s, 3, -151.0), 0);
        assert_eq!(over(&s, 0, 150.0), 3, "held at the end, it takes the last place");
    }

    #[test]
    fn the_rows_in_between_step_aside_by_its_length_and_the_gap() {
        let s = slots();
        assert_eq!((aside(&s, 0, 2, 1), aside(&s, 0, 2, 2), aside(&s, 0, 2, 3)), (-50.0, -50.0, 0.0));
        assert_eq!((aside(&s, 3, 1, 0), aside(&s, 3, 1, 1), aside(&s, 3, 1, 2)), (0.0, 50.0, 50.0));
    }

    #[test]
    fn it_lands_in_the_slot_it_was_held_over() {
        let s: Slots = vec![(0.0, 40.0), (50.0, 60.0), (120.0, 40.0)];
        assert_eq!(landing(&s, 0, 2), 120.0);
        assert_eq!(landing(&s, 2, 0), 0.0);
        assert_eq!(landing(&s, 1, 1), 50.0);
    }

    #[test]
    fn a_release_settles_the_held_row_from_where_it_was_with_its_speed() {
        let key = |k: &str| ("t", k.to_string());
        let now = crate::now_ms();
        LIVE.with(|l| {
            *l.borrow_mut() = Some(Live {
                list: "t", axis: Axis::Y, key: "a".into(), from: 0, over: 1, grab: 0.0, at: 60.0, slots: slots(),
                trail: VecDeque::from([(now - 100, 0.0), (now, 60.0)]),
            })
        });
        SETTLING.with(|s| s.borrow_mut().insert(key("b"), (Spring::new(-50.0, spring::LIST), now, false)));
        assert_eq!(release_at("t", true, now), Some((0, 1)));
        SETTLING.with(|s| {
            let s = s.borrow();
            let (a, b) = (&s[&key("a")].0, &s[&key("b")].0);
            assert_eq!((a.value, a.velocity, a.target), (10.0, 600.0, 0.0), "60px down, its slot 50px down");
            assert_eq!((b.value, b.target), (0.0, 0.0), "already where its new slot is");
        });
    }
}
