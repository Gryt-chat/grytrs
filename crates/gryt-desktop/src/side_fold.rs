use gpui::{div, prelude::*, px, AnyElement, Context};

use gryt_core::spring::{self, Spring};

use crate::{theme as t, Client, Shared};

pub const HOVER_PX: f32 = 8.0;
const CLOSE_DELAY_MS: i64 = 1000;
pub const LEFT_KEY: &str = "pinChannelsSidebar";
pub const RIGHT_KEY: &str = "pinMembersSidebar";

#[derive(Clone, Debug)]
pub struct Fold {
    key: &'static str,
    pub pinned: bool,
    room: bool,
    hover: bool,
    held: bool,
    close_at: Option<i64>,
    spring: Spring,
    at: i64,
}

impl Default for Fold {
    fn default() -> Self {
        Self { key: LEFT_KEY, pinned: true, room: true, hover: false, held: false, close_at: None, spring: Spring::new(1.0, spring::PANEL), at: 0 }
    }
}

impl Fold {
    pub fn load(key: &'static str) -> Self {
        let pinned = crate::user_store_file::read().get(key, serde_json::json!(true)).as_bool().unwrap_or(true);
        Self { key, pinned, spring: Spring::new(if pinned { 1.0 } else { 0.0 }, spring::PANEL), ..Self::default() }
    }

    pub fn open(&self) -> bool {
        self.inline() || self.hover
    }

    // Beside the chat. Open any other way, it's a drawer over the chat.
    pub fn inline(&self) -> bool {
        self.room && self.pinned
    }

    pub fn drawer(&self, now: i64) -> f32 {
        if self.inline() { 0.0 } else { self.amount(now).0 }
    }

    pub fn set_room(&mut self, room: bool, now: i64) -> bool {
        if self.room == room {
            return false;
        }
        self.retarget(now, |s| s.room = room);
        true
    }

    pub fn amount(&self, now: i64) -> (f32, bool) {
        let (x, v) = self.spring.at((now - self.at).max(0) as f64 / 1000.0);
        (x as f32, v != 0.0 || x != self.spring.target)
    }

    fn retarget(&mut self, now: i64, change: impl FnOnce(&mut Self)) {
        self.step(now);
        change(self);
        self.spring.set_target(if self.open() { 1.0 } else { 0.0 });
    }

    fn step(&mut self, now: i64) {
        self.spring.step((now - self.at).max(0) as f64 / 1000.0);
        self.at = now;
    }

    pub fn enter(&mut self, now: i64) {
        self.close_at = None;
        if !self.held && !self.hover {
            self.retarget(now, |s| s.hover = true);
        }
    }

    pub fn leave(&mut self, now: i64) {
        self.held = false;
        if self.hover {
            self.close_at = Some(now + CLOSE_DELAY_MS);
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(CLOSE_DELAY_MS as u64 + 10));
                crate::wake();
            });
        }
    }

    pub fn tick(&mut self, now: i64) {
        self.step(now);
        if self.close_at.is_some_and(|at| now >= at) {
            self.close_at = None;
            self.retarget(now, |s| s.hover = false);
        }
    }

    pub fn toggle_pin(&mut self, now: i64) {
        self.retarget(now, |s| {
            if s.pinned {
                s.held = true;
                s.hover = false;
            }
            s.pinned = !s.pinned;
        });
    }

    pub fn save(&self) {
        crate::user_store_file::set(self.key, serde_json::json!(self.pinned));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
}

pub fn of(st: &mut Shared, side: Side) -> &mut Fold {
    match side {
        Side::Left => &mut st.left_fold,
        Side::Right => &mut st.right_fold,
    }
}

fn probe_key(side: Side) -> &'static str {
    if side == Side::Left { "left-fold" } else { "right-fold" }
}

fn hovered(side: Side, cx: &mut Context<Client>) -> impl Fn(&bool, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(move |this, hovered: &bool, _, cx| {
        let now = crate::now_ms();
        let mut st = this.shared.lock().expect("ui state");
        if *hovered {
            of(&mut st, side).enter(now);
        } else {
            of(&mut st, side).leave(now);
        }
        cx.notify();
    })
}

// The list in the row when it fits, or as a drawer to paint over the chat; the drawer goes after the row.
pub fn wrap(side: Side, fold: &Fold, width: f32, list: AnyElement, now: i64, cx: &mut Context<Client>) -> (AnyElement, Option<AnyElement>) {
    let (amount, _) = fold.amount(now);
    let open = if fold.inline() { amount } else { 0.0 };
    let (list, drawer) = if fold.inline() { (Some(list), None) } else { (None, drawer(side, amount, width, list, cx)) };
    let clip = div()
        .flex()
        .h_full()
        .overflow_hidden()
        .w(px(width * open))
        .children(list.map(|list| div().flex().flex_none().h_full().w(px(width)).when(!fold.open(), |d| d.occlude()).child(list)));
    let grip = div()
        .flex()
        .flex_none()
        .h_full()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .w(px(HOVER_PX * (1.0 - open)))
        .child(div().w(px(4.0)).h(gpui::relative(0.33)).rounded_full().bg(t::rgba(t::NEUTRAL_A4)).opacity(0.5));
    let (first, second) = if side == Side::Left { (clip.into_any_element(), grip.into_any_element()) } else { (grip.into_any_element(), clip.into_any_element()) };
    let row = div()
        .id(if side == Side::Left { "left-list" } else { "right-list" })
        .relative()
        .flex()
        .flex_none()
        .h_full()
        .on_hover(hovered(side, cx))
        .child(crate::probe::probe(probe_key(side)))
        .child(first)
        .child(second)
        .into_any_element();
    (row, drawer)
}

fn drawer(side: Side, amount: f32, width: f32, list: AnyElement, cx: &mut Context<Client>) -> Option<AnyElement> {
    if amount <= 0.0 {
        return None;
    }
    let at = crate::probe::bounds(probe_key(side))?;
    let slide = 16.0 * (1.0 - amount);
    let x = if side == Side::Left { at.left() - px(slide) } else { at.right() - px(width - slide) };
    Some(gpui::anchored().position(gpui::point(x, at.top())).child(drawer_box(at.size.height, width, amount, list).id(probe_key(side)).on_hover(hovered(side, cx))).into_any_element())
}

pub fn drawer_box(height: gpui::Pixels, width: f32, amount: f32, panel: AnyElement) -> gpui::Div {
    div().h(height).w(px(width)).flex().opacity(amount).occlude().rounded(px(t::radius_lg())).shadow_lg().child(panel)
}

#[cfg(test)]
mod tests {
    use super::Fold;

    #[test]
    fn unpinning_hides_until_the_pointer_leaves_and_comes_back() {
        let mut f = Fold::default();
        f.toggle_pin(0);
        assert!(!f.open());
        f.enter(10);
        assert!(!f.open(), "held: still under the pointer that hid it");
        f.leave(20);
        f.enter(30);
        assert!(f.open());
        f.leave(40);
        f.tick(500);
        assert!(f.open(), "a second's grace");
        f.tick(1040);
        assert!(!f.open());
        assert_eq!(f.amount(1040 + 5000), (0.0, false));
    }

    #[test]
    fn without_room_a_pinned_list_hides_and_hover_opens_it_as_a_drawer() {
        let mut f = Fold::default();
        assert!(f.set_room(false, 0));
        assert!(!f.set_room(false, 10));
        assert!(!f.open());
        f.enter(20);
        assert!(f.open() && !f.inline());
        f.set_room(true, 30);
        assert!(f.inline());
    }
}

