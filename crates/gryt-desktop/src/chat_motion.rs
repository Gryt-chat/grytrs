use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use gryt_core::protocol::Reaction;
use gryt_core::spring::{Preset, Spring};

pub const ROOM: Preset = Preset { stiffness: 500.0, damping: 30.0, mass: 1.0 };

pub const ENTER_MS: f32 = 160.0;
const ENTER_HOLD_MS: i64 = 600;
pub const GLIDE_MS: f32 = 220.0;

#[derive(Default)]
struct Entering {
    conversation: String,
    seen: HashSet<String>,
    since: HashMap<String, i64>,
    last: (usize, String),
}

thread_local! {
    static ENTERING: RefCell<Entering> = RefCell::new(Entering::default());
    static GLIDE: Cell<Option<(f32, i64, f32)>> = const { Cell::new(None) };
    static POPS: RefCell<HashMap<String, (Spring, i64)>> = RefCell::new(HashMap::new());
    static CHIPS: RefCell<HashMap<String, Vec<(Reaction, Spring, i64)>>> = RefCell::new(HashMap::new());
    static HOVERED: RefCell<Option<(String, u8)>> = const { RefCell::new(None) };
}

fn step(spring: &mut Spring, at: &mut i64, now: i64) {
    spring.step((now - *at).max(0) as f64 / 1000.0);
    *at = now;
    if !spring.is_settled() {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
}

fn spring_to(key: &str, open: bool, preset: Preset, mount_open: bool) -> f32 {
    let now = crate::now_ms();
    POPS.with(|pops| {
        let mut pops = pops.borrow_mut();
        let start = if mount_open && open { 1.0 } else { 0.0 };
        let (spring, at) = pops.entry(key.to_string()).or_insert((Spring::new(start, preset), now));
        spring.preset = crate::theme::timed(preset);
        spring.set_target(if open { 1.0 } else { 0.0 });
        step(spring, at, now);
        let v = spring.value as f32;
        if !mount_open && v == 0.0 && spring.is_settled() {
            pops.remove(key);
        }
        v
    })
}

pub fn amount(key: &str, open: bool, preset: Preset) -> f32 {
    spring_to(key, open, preset, false)
}

pub fn follow(key: &str, open: bool, preset: Preset) -> f32 {
    spring_to(key, open, preset, true)
}

pub fn set_hovered(id: &str, part: u8, on: bool) {
    HOVERED.with(|h| {
        let mut h = h.borrow_mut();
        let mut parts = match h.as_ref() {
            Some((held, p)) if held == id => *p,
            _ if on => 0,
            _ => return,
        };
        parts = if on { parts | part } else { parts & !part };
        *h = (parts != 0).then(|| (id.to_string(), parts));
    });
    crate::wake();
}

pub fn hovered(id: &str) -> bool {
    HOVERED.with(|h| h.borrow().as_ref().is_some_and(|(held, _)| held == id))
}

pub fn on_bar(id: &str) -> bool {
    HOVERED.with(|h| h.borrow().as_ref().is_some_and(|(held, parts)| held == id && parts & 2 != 0))
}

pub fn chips(message: &str, now_live: &[Reaction]) -> Vec<(Reaction, f32, bool)> {
    let now = crate::now_ms();
    CHIPS.with(|all| {
        let mut all = all.borrow_mut();
        let first = !all.contains_key(message);
        let held = all.entry(message.to_string()).or_default();
        let mut next: Vec<(Reaction, Spring, i64)> = Vec::with_capacity(now_live.len());
        for r in now_live {
            let (spring, at) = match held.iter().position(|(h, ..)| h.src == r.src) {
                Some(i) => {
                    let (_, s, at) = held.remove(i);
                    (s, at)
                }
                None => (Spring::new(if first { 1.0 } else { 0.0 }, gryt_core::spring::BOUNCY), now),
            };
            next.push((r.clone(), spring, at));
        }
        for (i, gone) in held.drain(..).enumerate() {
            next.insert(i.min(next.len()), gone);
        }
        let mut out = Vec::with_capacity(next.len());
        next.retain_mut(|(r, spring, at)| {
            let on = now_live.iter().any(|l| l.src == r.src);
            spring.set_target(if on { 1.0 } else { 0.0 });
            step(spring, at, now);
            let keep = on || !spring.is_settled();
            if keep {
                out.push((r.clone(), spring.value as f32, on));
            }
            keep
        });
        *all.get_mut(message).expect("just held") = next;
        out
    })
}

pub struct Ghost<T>(RefCell<Option<T>>);

impl<T: Clone> Ghost<T> {
    pub const fn new() -> Self {
        Self(RefCell::new(None))
    }

    pub fn hold(&self, now: Option<T>, amount: f32) -> Option<T> {
        let mut last = self.0.borrow_mut();
        if now.is_some() {
            *last = now;
        } else if amount <= 0.0 {
            *last = None;
        }
        last.clone()
    }
}

fn row_key(m: &gryt_core::protocol::Message) -> &str {
    m.nonce.as_deref().unwrap_or(&m.message_id)
}

// As in Gryt: rows there when a conversation loads count as seen; a later one among the last ten fades in.
pub fn note_rows(messages: &[gryt_core::protocol::Message]) {
    let conversation = messages.first().map_or("", |m| m.conversation_id.as_str());
    let last = (messages.len(), messages.last().map_or("", |m| row_key(m)).to_string());
    let now = crate::now_ms();
    ENTERING.with(|e| {
        let mut e = e.borrow_mut();
        let fresh = e.conversation != conversation;
        if fresh {
            e.conversation = conversation.to_string();
            e.seen.clear();
            e.since.clear();
        } else if e.last == last {
            e.since.retain(|_, at| now - *at < ENTER_HOLD_MS);
            return;
        }
        let near = messages.len().saturating_sub(10);
        for (i, m) in messages.iter().enumerate() {
            let key = row_key(m);
            if !e.seen.contains(key) {
                e.seen.insert(key.to_string());
                if !fresh && i >= near {
                    e.since.insert(key.to_string(), now);
                }
            }
        }
        e.last = last;
        e.since.retain(|_, at| now - *at < ENTER_HOLD_MS);
    });
}

pub fn entered(m: &gryt_core::protocol::Message) -> f32 {
    if gryt_core::spring::reduced() {
        return 1.0;
    }
    let Some(at) = ENTERING.with(|e| e.borrow().since.get(row_key(m)).copied()) else { return 1.0 };
    let now = crate::now_ms();
    let p = ((now - at) as f32 / ENTER_MS).clamp(0.0, 1.0);
    if p < 1.0 {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
    crate::theme::cubic_bezier(0.2, 0.8, 0.2, 1.0, p)
}

// As in Gryt: a message landing at the bottom glides into view rather than jumping there. Scrolling up ends it.
pub fn start_glide(list: &gpui::ListState) {
    let from = f32::from(list.max_offset_for_scrollbar().y);
    if from <= 0.0 || gryt_core::spring::reduced() {
        list.scroll_to_end();
        return;
    }
    list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.0) });
    list.scroll_by(gpui::px(from));
    GLIDE.with(|g| g.set(Some((from, crate::now_ms(), from))));
    crate::ANIMATE_UNTIL.fetch_max(crate::now_ms() + 50, std::sync::atomic::Ordering::Relaxed);
}

pub fn gliding() -> bool {
    GLIDE.with(|g| g.get().is_some())
}

pub fn stop_glide() {
    GLIDE.with(|g| g.set(None));
}

pub fn glide(list: &gpui::ListState) {
    let Some((from, since, last)) = GLIDE.with(|g| g.get()) else { return };
    let now = crate::now_ms();
    let at = -f32::from(list.scroll_px_offset_for_scrollbar().y);
    if at < last - 1.0 {
        stop_glide();
        return;
    }
    let p = ((now - since) as f32 / GLIDE_MS).clamp(0.0, 1.0);
    if p >= 1.0 {
        list.scroll_to_end();
        stop_glide();
        return;
    }
    let to = f32::from(list.max_offset_for_scrollbar().y);
    let want = from + (to - from) * (1.0 - (1.0 - p).powi(3));
    list.scroll_by(gpui::px(want - at));
    GLIDE.with(|g| g.set(Some((from, since, want))));
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(src: &str) -> Reaction {
        Reaction { src: src.into(), amount: 1, users: vec![] }
    }

    #[test]
    fn chips_there_at_first_stay_put_and_new_ones_pop_in_and_out_in_place() {
        let first = chips("m1", &[r("a"), r("b")]);
        assert_eq!(first.iter().map(|(c, a, _)| (c.src.as_str(), *a)).collect::<Vec<_>>(), [("a", 1.0), ("b", 1.0)]);
        let added = chips("m1", &[r("a"), r("b"), r("c")]);
        assert_eq!(added[2].0.src, "c");
        assert!(added[2].1 < 0.5);
        let gone = chips("m1", &[r("b"), r("c")]);
        assert_eq!(gone.iter().map(|(c, ..)| c.src.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert!(!gone[0].2 && gone[1].2);
    }

    #[test]
    fn moving_from_the_row_onto_its_bar_keeps_it_hovered_in_either_order() {
        set_hovered("m", 1, true);
        set_hovered("m", 1, false);
        set_hovered("m", 2, true);
        assert!(hovered("m"));
        set_hovered("m", 1, true);
        set_hovered("m", 2, true);
        set_hovered("m", 1, false);
        assert!(hovered("m"));
        set_hovered("m", 2, false);
        assert!(!hovered("m"));
    }

    #[test]
    fn a_ghost_outlives_its_value_until_the_spring_shuts() {
        let g = Ghost::new();
        assert_eq!(g.hold(Some(1), 0.0), Some(1));
        assert_eq!(g.hold(None, 0.4), Some(1));
        assert_eq!(g.hold(None, 0.0), None);
    }

    fn m(id: &str) -> gryt_core::protocol::Message {
        serde_json::from_value(serde_json::json!({ "conversationId": "c", "messageId": id })).unwrap()
    }

    #[test]
    fn only_a_message_that_lands_after_the_load_fades_in() {
        let mut rows: Vec<_> = (1..=12).map(|i| m(&format!("old{i}"))).collect();
        note_rows(&rows);
        assert_eq!(entered(&m("old12")), 1.0);
        rows.insert(0, m("older"));
        note_rows(&rows);
        assert_eq!(entered(&m("older")), 1.0, "a page of older history is not new");
        rows.push(m("new"));
        note_rows(&rows);
        assert!(entered(&m("new")) < 0.5);
        assert_eq!(entered(&m("old12")), 1.0);
    }
}
