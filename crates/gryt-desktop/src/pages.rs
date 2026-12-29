use gpui::{div, prelude::*, px, relative, AnyElement, Context, Window};
use gryt_core::lang::{tr, Msg};

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client};

const SLIDE_MS: f32 = 250.0;
// How close to its left edge a page is taken hold of, as on the phone.
const EDGE: f32 = 24.0;
// Less than this is a click on what's under the edge, such as the back button.
const SLOP: f32 = 4.0;

struct Drag {
    name: &'static str,
    from: f32,
    width: f32,
    x: f32,
    at: i64,
    speed: f32,
}

impl Drag {
    // Never quite out: a page that isn't drawn can't hear the mouse let go.
    fn shown(&self) -> f32 {
        1.0 - (self.x / self.width).clamp(0.0, 0.999)
    }
}

thread_local!(static DRAG: std::cell::RefCell<Option<Drag>> = const { std::cell::RefCell::new(None) });

// Past the middle, or on its way there when it's let go.
fn leaves(x: f32, speed: f32, width: f32) -> bool {
    x + speed * 0.2 > width / 2.0
}

// How far in a page is, 0 to 1. It eases as the phone's pages do.
pub fn slide(name: &'static str, open: bool) -> f32 {
    if let Some(p) = DRAG.with_borrow(|d| d.as_ref().filter(|d| open && d.name == name).map(Drag::shown)) {
        return p;
    }
    let ms = if gryt_core::spring::reduced() { 1.0 } else { SLIDE_MS };
    crate::call_motion::fade(&format!("page-{name}"), open, ms, crate::now_ms(), |p| t::cubic_bezier(0.0, 0.0, 0.58, 1.0, p))
}

// The page comes in from the right over the one it came from, which stays put. Only what shows is built.
pub fn over(p: f32, under: impl FnOnce(&mut Context<Client>) -> AnyElement, page: impl FnOnce(&mut Context<Client>) -> AnyElement, cx: &mut Context<Client>) -> AnyElement {
    if p <= 0.0 {
        return under(cx);
    }
    if p >= 1.0 {
        return page(cx);
    }
    let layer = || div().absolute().top_0().bottom_0().w_full().flex();
    div()
        .relative()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .child(layer().left_0().child(under(cx)))
        .children(DRAG.with_borrow(Option::is_some).then(|| div().absolute().inset_0().bg(gpui::black().opacity(0.2 * p))))
        .child(layer().left(relative(1.0 - p)).occlude().child(page(cx)))
        .into_any_element()
}

// In a phone-sized window a page is dragged off from its left edge, with the one it came from behind it.
pub fn pulled(name: &'static str, page: AnyElement, back: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> AnyElement {
    let client = cx.entity().downgrade();
    let back = std::rc::Rc::new(back);
    let hold = gpui::canvas(
        |b, window, _| (b, window.insert_hitbox(gpui::Bounds::new(b.origin, gpui::size(px(EDGE), b.size.height)), gpui::HitboxBehavior::Normal)),
        move |_, (page, edge), window, _| {
            window.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, window, _| {
                if phase == gpui::DispatchPhase::Capture && e.button == gpui::MouseButton::Left && edge.is_hovered(window) {
                    DRAG.set(Some(Drag { name, from: f32::from(e.position.x), width: f32::from(page.size.width).max(1.0), x: 0.0, at: crate::now_ms(), speed: 0.0 }));
                }
            });
            window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
                // Let go outside the window, where nobody said so.
                if e.pressed_button.is_none() && let Some(d) = DRAG.with_borrow_mut(|d| d.take_if(|d| d.name == name)) {
                    crate::call_motion::set_fade(&format!("page-{name}"), d.shown(), crate::now_ms());
                }
                let held = phase == gpui::DispatchPhase::Capture
                    && DRAG.with_borrow_mut(|d| {
                        let Some(d) = d.as_mut().filter(|d| d.name == name) else { return false };
                        let (x, now) = ((f32::from(e.position.x) - d.from).max(0.0), crate::now_ms());
                        if now > d.at {
                            d.speed = (x - d.x) * 1000.0 / (now - d.at) as f32;
                        }
                        (d.x, d.at) = (x, now);
                        d.x > SLOP
                    });
                if held {
                    cx.stop_propagation();
                    window.refresh();
                }
            });
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture {
                    return;
                }
                let Some(d) = DRAG.with_borrow_mut(|d| d.take_if(|d| d.name == name)) else { return };
                let now = crate::now_ms();
                let speed = if now - d.at < 100 { d.speed } else { 0.0 };
                crate::call_motion::set_fade(&format!("page-{name}"), d.shown(), now);
                if d.x > SLOP && leaves(d.x, speed, d.width) {
                    let back = back.clone();
                    let _ = client.update(cx, |c, cx| {
                        back(c, window, cx);
                        cx.notify();
                    });
                }
                window.refresh();
            });
        },
    );
    div().relative().flex().flex_1().min_w(px(0.0)).h_full().child(page).child(hold.absolute().inset_0()).into_any_element()
}

pub fn header(id: &'static str, title: impl Into<Msg>, back: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(6.0))
        .pt(px(6.0))
        .pb(px(2.0))
        .child(ui::icon_button(id, ui::Tone::Neutral, ui::Size::Small).aria_label(tr("Back")).bg(rgb(t::SURFACE_RAISED)).child(icons::icon(icons::CARET_LEFT_BOLD, 16.0, t::TEXT)).on_release(cx.listener(move |this, _, window, cx| {
            back(this, window, cx);
            cx.notify();
        })))
        .child(div().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(tr(title)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_page_leaves_past_the_middle_or_on_its_way_there() {
        assert!(super::leaves(210.0, 0.0, 400.0));
        assert!(!super::leaves(190.0, 0.0, 400.0));
        assert!(super::leaves(80.0, 900.0, 400.0));
        assert!(!super::leaves(210.0, -300.0, 400.0));
    }
}
