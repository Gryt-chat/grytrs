use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context};

use gryt_core::spring::{self, Spring};

use crate::theme::rgb;
use crate::ui::Release;
use crate::{theme as t, Client, Shared};

pub const HOVER_PX: f32 = 8.0;
const CLOSE_DELAY_MS: i64 = 1000;
// Long enough that a pointer crossing the edge to another screen doesn't open it.
const EDGE_DELAY_MS: i64 = 150;
// The window's own padding, which a folded list's handle sits in.
const PAD: f32 = 16.0;
const EDGE: f32 = 8.0;
pub const LEFT_KEY: &str = "pinChannelsSidebar";
pub const RIGHT_KEY: &str = "pinMembersSidebar";

#[derive(Clone, Debug)]
pub struct Fold {
    key: &'static str,
    pub pinned: bool,
    room: bool,
    hover: bool,
    held: bool,
    // Losing room or its pin shrinks the list in the row; only a hovered one closes as a drawer.
    shrinking: bool,
    open_at: Option<i64>,
    close_at: Option<i64>,
    spring: Spring,
    at: i64,
}

impl Default for Fold {
    fn default() -> Self {
        Self { key: LEFT_KEY, pinned: true, room: true, hover: false, held: false, shrinking: false, open_at: None, close_at: None, spring: Spring::new(1.0, spring::PANEL), at: 0 }
    }
}

impl Fold {
    pub fn load(key: &'static str) -> Self {
        let pinned = crate::user_store_file::read().get(key, serde_json::json!(true)).as_bool().unwrap_or(true);
        Self { key, pinned, spring: Spring::new(if pinned { 1.0 } else { 0.0 }, spring::PANEL), ..Self::default() }
    }

    // One that never has a place in the row.
    pub fn away() -> Self {
        Self { pinned: false, spring: Spring::new(0.0, spring::PANEL), ..Self::default() }
    }

    pub fn open(&self) -> bool {
        self.inline() || self.hover
    }

    // Beside the chat. Open any other way, it's a drawer over the chat.
    pub fn inline(&self) -> bool {
        self.room && self.pinned
    }

    pub fn in_row(&self) -> bool {
        self.inline() || self.shrinking
    }

    pub fn drawer(&self, now: i64) -> f32 {
        if self.in_row() { 0.0 } else { self.amount(now).0 }
    }

    pub fn row_share(&self, now: i64) -> f32 {
        if self.in_row() { self.amount(now).0.clamp(0.0, 1.0) } else { 0.0 }
    }

    pub fn show(&mut self, now: i64) {
        self.held = false;
        self.enter(now);
    }

    pub fn shut(&mut self, now: i64) {
        self.close_at = None;
        if self.hover {
            self.retarget(now, |s| s.hover = false);
        }
    }

    pub fn set_room(&mut self, room: bool, now: i64) -> bool {
        if self.room == room {
            return false;
        }
        // The pointer rested on it in the row, which doesn't make it a drawer over the chat.
        if !room {
            (self.open_at, self.close_at) = (None, None);
        }
        self.retarget(now, |s| (s.room, s.hover) = (room, s.hover && room));
        true
    }

    pub fn amount(&self, now: i64) -> (f32, bool) {
        let (x, v) = self.spring.at((now - self.at).max(0) as f64 / 1000.0);
        (x as f32, v != 0.0 || x != self.spring.target)
    }

    fn retarget(&mut self, now: i64, change: impl FnOnce(&mut Self)) {
        self.step(now);
        let was_inline = self.inline();
        change(self);
        self.shrinking = if self.inline() || self.hover { false } else { self.shrinking || was_inline };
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

    // The pointer rests on the window's edge, or comes back onto the open drawer.
    pub fn touch_edge(&mut self, now: i64) {
        if self.hover {
            self.close_at = None;
        } else {
            self.open_at = Some(now + EDGE_DELAY_MS);
            wake_after(EDGE_DELAY_MS);
        }
    }

    pub fn leave(&mut self, now: i64) {
        self.held = false;
        self.open_at = None;
        if self.hover {
            self.close_at = Some(now + CLOSE_DELAY_MS);
            wake_after(CLOSE_DELAY_MS);
        }
    }

    pub fn tick(&mut self, now: i64) {
        self.step(now);
        if self.open_at.is_some_and(|at| now >= at) {
            self.open_at = None;
            self.show(now);
        }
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

fn wake_after(ms: i64) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64 + 10));
        crate::wake();
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
    Info,
}

pub fn of(st: &mut Shared, side: Side) -> &mut Fold {
    match side {
        Side::Left => &mut st.left_fold,
        Side::Right => &mut st.right_fold,
        Side::Info => &mut st.dm_info_drawer,
    }
}

fn probe_key(side: Side) -> &'static str {
    match side {
        Side::Left => "left-fold",
        Side::Right => "right-fold",
        Side::Info => "info-fold",
    }
}

pub fn hovered(side: Side, cx: &mut Context<Client>) -> impl Fn(&bool, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(move |this, hovered: &bool, _, cx| {
        let now = crate::now_ms();
        let mut st = this.shared.lock().expect("ui state");
        if *hovered && side == Side::Left {
            st.left_fold.touch_edge(now);
        } else if *hovered {
            of(&mut st, side).enter(now);
        } else {
            of(&mut st, side).leave(now);
        }
        cx.notify();
    })
}

// What shows at a folded list's edge, where the pointer opens it.
fn handle(news: bool) -> gpui::Div {
    div().w(px(4.0)).h(gpui::relative(0.33)).rounded_full().map(|d| if news { d.bg(rgb(t::UNREAD)) } else { d.bg(t::rgba(t::NEUTRAL_A4)).opacity(0.5) })
}

// A folded list's handle in the window's padding, with the whole height to point at.
pub fn edge(side: Side, label: &'static str, news: bool, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    div().id(("fold-edge", side as usize)).role(gpui::Role::Button).aria_label(label).flex().h_full().w(px(PAD)).items_center().justify_center().child(handle(news)).on_release(cx.listener(move |this, _, _, cx| {
        of(&mut this.shared.lock().expect("ui state"), side).show(crate::now_ms());
        cx.notify();
    }))
}

// The right list in the row when it fits, or as a drawer to paint over the chat; the drawer goes after the row.
pub fn wrap(side: Side, fold: &Fold, width: f32, list: AnyElement, now: i64, cx: &mut Context<Client>) -> (AnyElement, Option<AnyElement>) {
    let (amount, _) = fold.amount(now);
    let open = if fold.in_row() { amount } else { 0.0 };
    let (list, drawer) = if fold.in_row() { (Some(list), None) } else { (None, drawer(side, amount, width, list, cx)) };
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
        .child(handle(false));
    let row = div()
        .id("right-list")
        .relative()
        .flex()
        .flex_none()
        .h_full()
        .on_hover(hovered(side, cx))
        .child(crate::probe::probe(probe_key(side)))
        .child(grip)
        .child(clip)
        .into_any_element();
    (row, drawer)
}

fn drawer(side: Side, amount: f32, width: f32, list: AnyElement, cx: &mut Context<Client>) -> Option<AnyElement> {
    if amount <= 0.0 {
        return None;
    }
    let at = crate::probe::bounds(probe_key(side))?;
    let slide = 16.0 * (1.0 - amount);
    let x = at.right() - px(width - slide);
    Some(gpui::anchored().position(gpui::point(x, at.top())).child(drawer_box(at.size.height, width, amount, list).id(probe_key(side)).on_hover(hovered(side, cx))).into_any_element())
}

pub fn drawer_box(height: gpui::Pixels, width: f32, amount: f32, panel: AnyElement) -> gpui::Div {
    div().h(height).w(px(width)).flex().opacity(amount).occlude().rounded(px(t::radius_lg())).shadow_lg().bg(rgb(t::NEUTRAL_3)).child(panel)
}

// A column of the row giving up its width, and the row's gap after it.
pub fn shrink(width: f32, share: f32, gap: f32, column: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .h_full()
        .w(px(width * share))
        .mr(px(-gap * (1.0 - share)))
        .when(share < 1.0, |d| d.overflow_hidden().occlude())
        .child(div().flex().flex_none().h_full().w(px(width)).child(column))
        .into_any_element()
}

// The same rail and list as in the row, with the window's own gaps, on a card over the chat.
pub fn left_drawer(view: &Shared, top: f32, width: f32, rail: Option<AnyElement>, list: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let amount = view.left_fold.drawer(crate::now_ms());
    let open = view.left_fold.open();
    let full = PAD + crate::voice_view::RAIL + PAD + width + PAD;
    let news = WAITING.get();
    let edge = (amount < 1.0).then(|| edge(Side::Left, if news { tr("Servers and channels, something new") } else { tr("Servers and channels") }, news, cx).opacity(1.0 - amount));
    let shut = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
        let mut st = this.shared.lock().expect("ui state");
        if !st.holds_drawer() {
            st.left_fold.shut(crate::now_ms());
            cx.notify();
        }
    });
    // One element is both the window's edge and the drawer, so moving from one onto the other never counts as leaving.
    div()
        .id(probe_key(Side::Left))
        .absolute()
        .left_0()
        .top(px(top))
        .bottom_0()
        .w(px(if open { EDGE + full } else { PAD }))
        .on_hover(hovered(Side::Left, cx))
        .when(open, |d| d.occlude().on_mouse_down_out(shut))
        .children(edge)
        .children((amount > 0.0).then(|| {
            div()
                .absolute()
                .top(px(EDGE))
                .bottom(px(EDGE))
                .left(px(EDGE - (full + 24.0) * (1.0 - amount)))
                .w(px(full))
                .flex()
                .opacity(amount.clamp(0.0, 1.0))
                .rounded(px(t::radius_xl()))
                .border_1()
                .border_color(rgb(t::NEUTRAL_4))
                .shadow_lg()
                .bg(rgb(t::BG))
                .p(px(PAD - 1.0))
                .gap(px(PAD))
                .children(rail)
                .child(div().flex().flex_none().w(px(width)).h_full().child(list))
        }))
        .into_any_element()
}

// Both drawers share one layer, so what's behind dims by the most open of them, never twice.
pub fn scrim_shade(view: &Shared, now: i64) -> f32 {
    if view.tiny() {
        return 0.0;
    }
    view.left_fold.drawer(now).max(view.right_fold.drawer(now)).max(crate::dm_info::drawer_amount(view)).clamp(0.0, 1.0)
}

fn drawer_open(view: &Shared) -> bool {
    [&view.left_fold, &view.right_fold, &view.dm_info_drawer].iter().any(|f| f.open() && !f.in_row())
}

// The modal backdrop under the drawers, fading with their spring; a press on it shuts them.
pub fn scrim(view: &Shared, top: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shade = scrim_shade(view, crate::now_ms());
    (shade > 0.0).then(|| {
        div()
            .id("drawer-scrim")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(px(top))
            .bg(gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: t::backdrop_opacity() * shade })
            .backdrop_blur(px(t::backdrop_blur() * shade))
            .when(drawer_open(view), |d| {
                d.occlude().on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                        if this.shared.lock().expect("ui state").shut_drawers(crate::now_ms()) {
                            cx.notify();
                        }
                    }),
                )
            })
            .into_any_element()
    })
}

thread_local! {
    static WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_waiting(on: bool) {
    WAITING.set(on);
}

#[cfg(test)]
mod tests {
    use super::{scrim_shade, Fold};

    const T: i64 = 10_000;

    fn narrow() -> crate::Shared {
        let mut st = crate::Shared { real_width: Some(900), ..Default::default() };
        st.left_fold.set_room(false, 0);
        st.right_fold.set_room(false, 0);
        assert_eq!(scrim_shade(&st, T), 0.0, "settled shut before the test opens anything");
        st
    }

    #[test]
    fn an_open_drawer_dims_what_is_behind_it_along_its_spring() {
        let mut st = narrow();
        st.left_fold.show(T);
        for t in (T..=T + 1000).step_by(25) {
            assert_eq!(scrim_shade(&st, t), st.left_fold.drawer(t).clamp(0.0, 1.0), "at {t} ms");
        }
        let early = scrim_shade(&st, T + 25);
        assert!(early > 0.0 && early < 1.0, "fades in rather than at once: {early}");
        assert_eq!(scrim_shade(&st, T + 5000), 1.0);
        st.left_fold.shut(T + 5000);
        let leaving = scrim_shade(&st, T + 5025);
        assert!(leaving > 0.0 && leaving < 1.0, "fades out with the drawer: {leaving}");
        assert_eq!(scrim_shade(&st, T + 10_000), 0.0);
    }

    #[test]
    fn two_open_drawers_dim_as_much_as_one() {
        let mut st = narrow();
        st.left_fold.show(T);
        st.right_fold.show(T + 100);
        for t in (T..=T + 1000).step_by(25) {
            let one = st.left_fold.drawer(t).max(st.right_fold.drawer(t)).clamp(0.0, 1.0);
            assert_eq!(scrim_shade(&st, t), one, "at {t} ms");
        }
        assert_eq!(scrim_shade(&st, T + 5000), 1.0);
    }

    #[test]
    fn a_list_in_the_row_or_the_phone_layout_draws_no_scrim() {
        let mut st = crate::Shared { real_width: Some(1800), ..Default::default() };
        st.left_fold.show(0);
        assert_eq!(scrim_shade(&st, 5000), 0.0, "in the row the list is no drawer");
        let mut tiny = narrow();
        tiny.real_width = Some(500);
        tiny.left_fold.show(T);
        assert_eq!(scrim_shade(&tiny, T + 5000), 0.0);
    }

    #[test]
    fn a_press_on_the_scrim_shuts_both_drawers() {
        let mut st = narrow();
        assert!(!st.shut_drawers(T), "nothing to shut");
        st.left_fold.show(T);
        st.right_fold.show(T);
        assert!(st.shut_drawers(T + 100));
        assert!(!st.left_fold.open() && !st.right_fold.open());
        assert_eq!(scrim_shade(&st, T + 10_000), 0.0);
    }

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

    #[test]
    fn the_button_opens_the_drawer_and_a_pick_shuts_it() {
        let mut f = Fold::default();
        f.toggle_pin(0);
        f.show(10);
        assert!(f.open() && !f.in_row(), "opens at once, even right after hiding it");
        f.shut(20);
        assert!(!f.open());
        assert_eq!(f.row_share(5000), 0.0);
    }

    #[test]
    fn crossing_the_edge_leaves_it_shut_and_resting_there_opens_it() {
        let mut f = Fold::default();
        f.toggle_pin(0);
        f.touch_edge(1000);
        f.leave(1100);
        f.tick(1200);
        assert!(!f.open());
        f.touch_edge(2000);
        f.tick(2150);
        assert!(f.open(), "even right after hiding it");
    }

    #[test]
    fn a_list_pointed_at_when_it_loses_room_doesnt_stay_as_a_drawer() {
        let mut f = Fold::default();
        f.enter(0);
        f.set_room(false, 100);
        assert!(!f.open());
        assert_eq!((f.amount(5_000).0, f.drawer(5_000)), (0.0, 0.0));
    }

    #[test]
    fn losing_room_shrinks_the_list_in_the_row() {
        let mut f = Fold::default();
        f.set_room(false, 0);
        assert!(f.amount(10).0 > 0.0);
        assert_eq!(f.drawer(10), 0.0);
        f.enter(20);
        assert!(f.drawer(30) > 0.0, "hovered, it opens as a drawer");
    }
}

