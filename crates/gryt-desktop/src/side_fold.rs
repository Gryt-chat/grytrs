use gpui::{div, prelude::*, px, AnyElement, Context};

use gryt_core::spring::{self, Spring};

use crate::theme::rgb;
use crate::ui::Release;
use crate::{theme as t, Client, Shared};

pub const HOVER_PX: f32 = 8.0;
const CLOSE_DELAY_MS: i64 = 1000;
// Long enough that a pointer crossing the edge to another screen doesn't open it.
const EDGE_DELAY_MS: i64 = 150;
const EDGE_HOVER_PX: f32 = 10.0;
const RAIL_WIDTH: f32 = 64.0;
// The gap at every step in: the drawer from the window, the card from the drawer, the rows from the card.
pub const EDGE: f32 = 8.0;
pub const DRAWER_LIST_WIDTH: f32 = 240.0;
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
        self.retarget(now, |s| s.room = room);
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
        .child(div().w(px(4.0)).h(gpui::relative(0.33)).rounded_full().bg(t::rgba(t::NEUTRAL_A4)).opacity(0.5));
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

// The drawer's floor, a step under the window so the list reads as a card on it.
pub fn well() -> u32 {
    t::mix(0x000000, t::NEUTRAL_1, if t::is_light() { 0.05 } else { 0.35 })
}

pub fn left_drawer(view: &Shared, top: f32, width: f32, rail: Option<AnyElement>, list: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let amount = view.left_fold.drawer(crate::now_ms());
    let open = view.left_fold.open();
    let full = RAIL_WIDTH + width + EDGE;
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
        .w(px(if open { EDGE + full } else { EDGE_HOVER_PX }))
        .on_hover(hovered(Side::Left, cx))
        .when(open, |d| d.occlude().on_mouse_down_out(shut))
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
                .bg(rgb(well()))
                .child(div().flex().flex_none().justify_center().w(px(RAIL_WIDTH - 1.0)).h_full().children(rail))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(width))
                        .my(px(EDGE - 1.0))
                        .overflow_hidden()
                        .rounded(px(t::radius_lg()))
                        .bg(rgb(t::NEUTRAL_2))
                        .child(div().flex().flex_1().min_h(px(0.0)).child(list))
                        .children(me(view, cx)),
                )
        }))
        .into_any_element()
}

fn me(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let me = view.members.iter().find(|m| m.id == view.me)?;
    Some(
        crate::fade::fill(div().id("drawer-me").role(gpui::Role::Button).aria_label("Settings and account"), t::rgba(t::NEUTRAL_4 << 8), rgb(t::NEUTRAL_4))
            .flex()
            .flex_none()
            .flex_col()
            .justify_center()
            .m(px(EDGE))
            .h(px(52.0))
            .px_3()
            .rounded(px(t::radius_md()))
            .cursor_pointer()
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(15.0))
                    .line_height(px(18.0))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(t::TEXT))
                    .child(crate::ui::lift(me.name.clone())),
            )
            .child(div().text_size(px(13.0)).line_height(px(18.0)).text_color(rgb(t::MUTED)).child(t::presence_label(&me.presence).to_string()))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.press_account(e.position);
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

thread_local! {
    static WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CALL: std::cell::Cell<Option<(bool, bool)>> = const { std::cell::Cell::new(None) };
}

pub fn set_waiting(on: bool) {
    WAITING.set(on);
}

pub fn set_call(call: Option<(bool, bool)>) {
    CALL.set(call);
}

// A call that isn't on screen keeps its buttons in the header while the rail that holds them is folded away.
pub fn call_controls(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (muted, deafened) = CALL.get().filter(|_| !view.tiny() && !view.left_fold.inline())?;
    let mut buttons = crate::voice_rail_controls(true, muted, deafened, (true, true), cx);
    let leave = buttons.pop();
    buttons.truncate(2);
    let line = div().flex_none().w(px(1.0)).h(px(18.0)).mx_1().bg(rgb(t::NEUTRAL_6));
    Some(div().flex().flex_none().items_center().gap_1().children(buttons).children(leave).child(line).into_any_element())
}

// Beside a page's name while the servers and channels are folded away.
pub fn opener(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.tiny() || view.left_fold.inline() {
        return None;
    }
    let waiting = WAITING.get();
    Some(
        crate::ui::icon_button("open-left", crate::ui::Tone::Ghost, crate::ui::Size::Small)
            .aria_label(if waiting { "Servers and channels, something new" } else { "Servers and channels" })
            .relative()
            .ml(px(-6.0))
            .child(crate::icons::icon(crate::icons::SIDEBAR_SIMPLE_FILL, 18.0, t::NEUTRAL_11))
            .children(waiting.then(|| div().absolute().top(px(0.0)).right(px(0.0)).size(px(8.0)).rounded_full().bg(rgb(t::UNREAD))))
            .on_release(cx.listener(|this, _, _, cx| {
                this.shared.lock().expect("ui state").left_fold.show(crate::now_ms());
                cx.notify();
            }))
            .into_any_element(),
    )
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
    fn losing_room_shrinks_the_list_in_the_row() {
        let mut f = Fold::default();
        f.set_room(false, 0);
        assert!(f.amount(10).0 > 0.0);
        assert_eq!(f.drawer(10), 0.0);
        f.enter(20);
        assert!(f.drawer(30) > 0.0, "hovered, it opens as a drawer");
    }
}

