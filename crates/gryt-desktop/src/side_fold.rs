//! `useSidebarHover` and `SIDEBAR_SPRING`: the left list (channels or conversations) and the member
//! list, each pinned open or folded to a grip that opens while the pointer is over it.

use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::{theme as t, Client, Shared};

/// `SIDEBAR_HOVER_PX`, `SIDEBAR_CLOSE_DELAY` and `SIDEBAR_SPRING`.
pub const HOVER_PX: f32 = 8.0;
const CLOSE_DELAY_MS: i64 = 1000;
const STIFFNESS: f32 = 380.0;
const DAMPING: f32 = 34.0;
/// The user-store keys Gryt keeps them under, true unless somebody unpinned them.
pub const LEFT_KEY: &str = "pinChannelsSidebar";
pub const RIGHT_KEY: &str = "pinMembersSidebar";

#[derive(Clone, Debug)]
pub struct Fold {
    key: &'static str,
    pub pinned: bool,
    /// `roomForMembers`: with none, the list stays on its grip, hover or not.
    room: bool,
    hover: bool,
    /// Hidden from inside the list: hovering mustn't reopen it until the pointer has left.
    held: bool,
    close_at: Option<i64>,
    from: f32,
    since: i64,
}

impl Default for Fold {
    fn default() -> Self {
        Self { key: LEFT_KEY, pinned: true, room: true, hover: false, held: false, close_at: None, from: 1.0, since: 0 }
    }
}

impl Fold {
    pub fn load(key: &'static str) -> Self {
        let pinned = crate::user_store_file::read().get(key, serde_json::json!(true)).as_bool().unwrap_or(true);
        Self { key, pinned, from: if pinned { 1.0 } else { 0.0 }, ..Self::default() }
    }

    pub fn open(&self) -> bool {
        self.room && (self.pinned || self.hover)
    }

    /// Whether the window has room for it; a change springs it open or shut. True when it changed.
    pub fn set_room(&mut self, room: bool, now: i64) -> bool {
        if self.room == room {
            return false;
        }
        self.retarget(now, |s| s.room = room);
        true
    }

    /// How open it is, 0 to 1, and whether the spring is still moving.
    pub fn amount(&self, now: i64) -> (f32, bool) {
        let to = if self.open() { 1.0 } else { 0.0 };
        let (x, rest) = t::spring(STIFFNESS, DAMPING, (now - self.since).max(0) as f32 / 1000.0);
        if rest {
            (to, false)
        } else {
            (self.from + (to - self.from) * x, true)
        }
    }

    // shortcut: restarts the spring from rest where it is; motion keeps its velocity, which only shows on a reversal mid-flight.
    fn retarget(&mut self, now: i64, change: impl FnOnce(&mut Self)) {
        let (at, _) = self.amount(now);
        change(self);
        self.from = at;
        self.since = now;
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

    /// The close timer, run each frame.
    pub fn tick(&mut self, now: i64) {
        if self.close_at.is_some_and(|at| now >= at) {
            self.close_at = None;
            self.retarget(now, |s| s.hover = false);
        }
    }

    /// The list's toggle: unpinning hides it at once, with the pointer still on it.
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

/// Which list, so the hover reaches the right one.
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

/// The list at `width`, clipped to how open it is, and the grip that takes its place while folded:
/// after the left list, before the member list.
pub fn wrap(side: Side, fold: &Fold, width: f32, list: AnyElement, now: i64, cx: &mut Context<Client>) -> AnyElement {
    let (open, _) = fold.amount(now);
    let clip = div()
        .flex()
        .h_full()
        .overflow_hidden()
        .w(px(width * open))
        // Holds its width while the parent folds, or everything wraps on the way out.
        .child(div().flex().flex_none().h_full().w(px(width)).when(!fold.open(), |d| d.occlude()).child(list));
    let grip = div()
        .flex()
        .flex_none()
        .h_full()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .w(px(HOVER_PX * (1.0 - open)))
        .child(div().w(px(4.0)).h(gpui::relative(0.33)).rounded_full().bg(gpui::rgba(t::NEUTRAL_A4)).opacity(0.5));
    let (first, second) = if side == Side::Left { (clip.into_any_element(), grip.into_any_element()) } else { (grip.into_any_element(), clip.into_any_element()) };
    div()
        .id(if side == Side::Left { "left-list" } else { "right-list" })
        .flex()
        .flex_none()
        .h_full()
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            let now = crate::now_ms();
            let mut st = this.shared.lock().expect("ui state");
            if *hovered {
                of(&mut st, side).enter(now);
            } else {
                of(&mut st, side).leave(now);
            }
            cx.notify();
        }))
        .child(first)
        .child(second)
        .into_any_element()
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
    fn no_room_keeps_it_on_the_grip_even_pinned_or_hovered() {
        let mut f = Fold::default();
        assert!(f.set_room(false, 0));
        assert!(!f.set_room(false, 10));
        f.enter(20);
        assert!(!f.open());
        f.set_room(true, 30);
        assert!(f.open());
    }
}

