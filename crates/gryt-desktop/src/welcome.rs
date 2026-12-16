use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::add_server as a;
use gryt_core::hosted_servers as h;

use crate::add_server::{self, Step};
use crate::{icons, theme as t, theme::rgb, ui, Client, Shared};

const GLIDE_MS: f32 = 1000.0;
const FADE_MS: f32 = 600.0;
const GLIDE: (f32, f32, f32, f32) = (0.2, 0.0, 0.0, 1.0);

fn ease(p: f32) -> f32 {
    t::cubic_bezier(GLIDE.0, GLIDE.1, GLIDE.2, GLIDE.3, p)
}

#[derive(Clone, Copy)]
struct Flip {
    laid: Option<f32>,
    typing: bool,
    from: f32,
    start: i64,
}

impl Flip {
    fn offset(&self, now: i64) -> f32 {
        let ms = if gryt_core::spring::reduced() { 0.0 } else { GLIDE_MS };
        let p = if ms <= 0.0 { 1.0 } else { ((now - self.start) as f32 / ms).clamp(0.0, 1.0) };
        if p >= 1.0 { 0.0 } else { self.from * (1.0 - ease(p)) }
    }

    // A flip measures from where it was shown, so turning round mid-glide doesn't jump.
    fn place(&mut self, y: f32, typing: bool, now: i64) -> f32 {
        if self.typing != typing {
            if let Some(old) = self.laid {
                self.from = old + self.offset(now) - y;
                self.start = now;
            }
            self.typing = typing;
        }
        self.laid = Some(y);
        self.offset(now)
    }
}

thread_local! {
    static FLIPS: RefCell<HashMap<&'static str, Flip>> = RefCell::new(HashMap::new());
}

fn gliding() -> bool {
    let now = crate::now_ms();
    FLIPS.with(|f| f.borrow().values().any(|f| f.offset(now) != 0.0))
}

// Motion's `layout="position"` with `layoutDependency`: only a flip of `typing` glides.
struct Glide {
    key: &'static str,
    typing: bool,
    child: AnyElement,
}

impl IntoElement for Glide {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Glide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, bounds: gpui::Bounds<gpui::Pixels>, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        let now = crate::now_ms();
        let y = f32::from(bounds.origin.y);
        let off = FLIPS.with(|f| f.borrow_mut().entry(self.key).or_insert(Flip { laid: None, typing: self.typing, from: 0.0, start: 0 }).place(y, self.typing, now));
        if off != 0.0 {
            crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
        }
        window.with_element_offset(gpui::point(px(0.0), px(off)), |window| self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.child.paint(window, cx);
    }
}

fn glide(key: &'static str, typing: bool, child: impl IntoElement) -> Glide {
    Glide { key, typing, child: child.into_any_element() }
}

fn header() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .pb_2()
        .text_center()
        .child(gpui::img(crate::first_run::logo()).size(px(72.0)))
        .child(div().text_size(px(30.0)).line_height(px(36.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(a::WELCOME_TITLE))
        .child(div().max_w(px(448.0)).text_size(px(t::TEXT_BASE)).text_color(rgb(t::NEUTRAL_11)).child(ui::lift(a::WELCOME_BODY)))
        .into_any_element()
}

fn form(s: &add_server::AddServer, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let already_member = add_server::joined(c, &s.host);
    div()
        .flex()
        .flex_col()
        .gap_3()
        .rounded(px(t::radius_lg()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .p_5()
        .on_action(cx.listener(|this, _: &crate::composer::Submit, _, cx| {
            add_server::press_join(this, cx);
            cx.notify();
        }))
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(a::WELCOME_JOIN))
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(div().relative().flex_1().min_w_0().child(c.add_address.clone()).child(crate::tour::anchor("join-address")).children(clear(s, cx)))
                .child(add_server::join_button(s, c, cx)),
        )
        .children(add_server::details(s, already_member, "welcome", 12.0, c))
        .into_any_element()
}

fn clear(s: &add_server::AddServer, cx: &mut Context<Client>) -> Option<AnyElement> {
    (!s.host.is_empty()).then(|| {
        let x = ui::icon_button("welcome-clear", ui::Tone::Ghost, ui::Size::XSmall)
            .aria_label("Clear")
            .child(icons::icon(icons::X_BOLD, 12.0, t::MUTED))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.add_address.update(cx, |f, cx| f.set_text("", window, cx));
                let focus = this.add_address.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                cx.notify();
            }));
        div().absolute().top_0().bottom_0().right(px(6.0)).flex().items_center().child(x).into_any_element()
    })
}

pub fn desktop_note(centered: bool) -> AnyElement {
    let (before, link, after) = a::WELCOME_NO_HOST;
    div()
        .flex()
        .when(centered, |d| d.justify_center())
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .text_color(rgb(t::NEUTRAL_11))
        .child(before)
        .child(
            div()
                .id("welcome-download")
                .cursor_pointer()
                .text_color(rgb(t::ACCENT_11))
                .underline()
                .text_decoration_color(gpui::Hsla::from(rgb(t::ACCENT_11)).opacity(0.42))
                .hover(|d| d.text_decoration_color(rgb(t::ACCENT_11)))
                .child(link)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.open_url(a::DOWNLOAD_URL)),
        )
        .child(after)
        .into_any_element()
}

fn start_your_own(show_official: bool, cx: &mut Context<Client>) -> AnyElement {
    let can_host = crate::embedded_server::available();
    let card = |e: gpui::Stateful<gpui::Div>| div().flex_1().min_w(px(240.0)).child(e);
    let mut cards = div().flex().flex_wrap().gap(px(14.0));
    if can_host {
        cards = cards.child(card(crate::create_server::entry("welcome-host", icons::MONITOR_FILL, h::ON_THIS_COMPUTER, false).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if let Some(s) = this.shared.lock().expect("ui state").add_server.as_mut() {
                    s.inline = false;
                }
                crate::create_server::go(this, Step::Host, cx);
                cx.notify();
            }),
        )));
    }
    cards = cards.child(card(crate::create_server::entry("welcome-cloud", icons::CLOUD_FILL, h::GRYT_CLOUD, true).on_mouse_down(MouseButton::Left, |_, _, cx| cx.open_url(h::CLOUD_URL))));
    div()
        .flex()
        .flex_col()
        .gap_7()
        .child(crate::create_server::rule(a::WELCOME_OR))
        .child(cards)
        .children((!can_host).then(|| desktop_note(true)))
        .children(show_official.then(|| div().relative().child(crate::create_server::community_chip(cx)).child(crate::tour::anchor("official-server"))))
        .into_any_element()
}

// Gryt's `Welcome`: an empty Gryt shows the dialog's join and create on the page itself.
pub fn page(view: &Shared, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let Some(s) = view.add_server.as_ref() else {
        return div().flex_1().into_any_element();
    };
    let typing = !s.host.is_empty();
    let show_official = add_server::official().flatten().is_some()
        && !add_server::OFFICIAL_HIDDEN.load(std::sync::atomic::Ordering::Relaxed)
        && !c.servers.iter().any(|x| x.host == a::OFFICIAL_SERVER_HOST);

    let shown = crate::transition::css("welcome-own", if typing { 0.0 } else { 1.0 }, FADE_MS, GLIDE);
    let own = (!typing || shown > 0.0).then(|| {
        let block = div().relative().w_full().opacity(shown).top(px(12.0 * (1.0 - shown))).child(start_your_own(show_official, cx));
        if typing {
            let top = OWN_TOP.with(|t| *t.borrow());
            div().absolute().left_0().right_0().top(px(top)).child(block).into_any_element()
        } else {
            if let (Some(own), Some(col)) = (crate::probe::bounds("welcome-own"), crate::probe::bounds("welcome-col")) {
                OWN_TOP.with(|t| *t.borrow_mut() = f32::from(own.origin.y - col.origin.y));
            }
            div().relative().w_full().child(crate::probe::probe("welcome-own")).child(block).into_any_element()
        }
    });

    let column = div()
        .relative()
        .flex()
        .flex_col()
        .gap_7()
        .w_full()
        .max_w(px(640.0))
        .child(crate::probe::probe("welcome-col"))
        .child(glide("welcome-header", typing, header()))
        .child(glide("welcome-form", typing, form(s, c, cx)))
        .children(own);
    let page = div().id("welcome").flex().flex_1().min_w_0().items_center().justify_center().p_4().child(column);
    let pane = crate::tour::pane("welcome");
    crate::tour::follow(&pane);
    if gliding() { page.overflow_hidden() } else { page.overflow_y_scroll().track_scroll(&pane) }.into_any_element()
}

thread_local! {
    static OWN_TOP: RefCell<f32> = const { RefCell::new(0.0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flip_glides_from_where_it_was_and_settles() {
        let mut f = Flip { laid: None, typing: false, from: 0.0, start: 0 };
        assert_eq!(f.place(300.0, false, 0), 0.0);
        assert_eq!(f.place(420.0, true, 1000), -120.0);
        assert!(f.place(420.0, true, 1500).abs() < 120.0);
        assert_eq!(f.place(420.0, true, 2000), 0.0);
    }

    #[test]
    fn a_move_without_a_flip_does_not_glide() {
        let mut f = Flip { laid: None, typing: false, from: 0.0, start: 0 };
        f.place(300.0, false, 0);
        assert_eq!(f.place(340.0, false, 100), 0.0);
    }

    #[test]
    fn turning_round_mid_glide_starts_from_the_shown_place() {
        let mut f = Flip { laid: None, typing: false, from: 0.0, start: 0 };
        f.place(300.0, false, 0);
        f.place(420.0, true, 1000);
        let shown = 420.0 + f.offset(1300);
        assert!((f.place(300.0, false, 1300) - (shown - 300.0)).abs() < 0.01);
    }
}
