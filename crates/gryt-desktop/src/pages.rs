use gpui::{div, prelude::*, px, relative, AnyElement, Context};
use gryt_core::lang::{tr, Msg};

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client};

const SLIDE_MS: f32 = 250.0;

// How far in a page is, 0 to 1. It eases as the phone's pages do.
pub fn slide(name: &str, open: bool) -> f32 {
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
        .child(layer().left(relative(1.0 - p)).occlude().child(page(cx)))
        .into_any_element()
}

pub fn header(id: &'static str, title: impl Into<Msg>, back: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(6.0))
        .pt(px(6.0))
        .pb(px(2.0))
        .child(ui::icon_button(id, ui::Tone::Neutral, ui::Size::Small).aria_label(tr("Back")).bg(rgb(t::SURFACE_RAISED)).child(icons::icon(icons::CARET_LEFT_BOLD, 16.0, t::TEXT)).on_release(cx.listener(move |this, _, _, cx| {
            back(this);
            cx.notify();
        })))
        .child(div().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(tr(title)))
        .into_any_element()
}
