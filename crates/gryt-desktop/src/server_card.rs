use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::theme::{rgb, rgba};
use crate::{icons, theme as t, ui, Client, Shared};

// What a phone-sized window has in the card beside the name.
pub struct Phone {
    pub lead: AnyElement,
    pub online: String,
    pub tail: AnyElement,
}

// The server's name over its banner. A click opens the server's menu.
pub fn card(view: &Shared, width: f32, phone: Option<Phone>, cx: &mut Context<Client>) -> AnyElement {
    let corner = if t::cupertino() { 10.0 } else { t::radius_lg() };
    let name = if view.server.is_empty() { "Gryt".to_string() } else { view.server.clone() };
    let version = view.overview.banner.clone().flatten().filter(|_| !view.host.is_empty());
    let banner = version.as_ref().and_then(|v| crate::images::cache().get(&format!("{}/banner?v={v}", view.http_base())));
    let moving = version.filter(|v| gryt_core::server_overview::art_is_video(v)).map(|v| format!("{}/banner/video?v={v}", view.http_base()));
    let on_art = banner.is_some();
    let colour = view.overview.banner_colour.as_deref().filter(|_| !on_art && !view.host.is_empty()).and_then(gryt_core::links::parse_hex);
    let (name_colour, muted_colour) = match colour {
        _ if on_art => (0xffffff, 0xffffff),
        Some(c) => {
            let ink = gryt_core::links::parse_hex(&gryt_core::theme::editor::readable_on(&format!("#{c:06x}"))).unwrap_or(0xffffff);
            (ink, ink)
        }
        None => (t::TEXT, t::MUTED),
    };
    let warning = if view.failed { Some(tr("Can\u{2019}t reach it")) } else if phone.is_some() && view.link != gryt_core::server_ring::Link::Up { Some(tr("Connecting\u{2026}")) } else { None };
    let small = t::cupertino() && phone.is_none();
    let (size, line, height) = if phone.is_some() { (24.0, 30.0, crate::phone_size::HEADER) } else if small { (15.0, 20.0, 96.0) } else { (t::TEXT_BASE, 24.0, 96.0) };
    let bold = phone.is_some();
    let caret = icons::icon(if bold { icons::CARET_DOWN_BOLD } else { icons::CARET_DOWN_FILL }, if bold { 18.0 } else { 12.0 }, muted_colour);
    let (near, far) = if bold { (Some(caret), None) } else { (None, Some(caret)) };
    let (lead, online, tail) = phone.map_or((None, None, None), |p| (Some(p.lead), Some(p.online), Some(p.tail)));
    let title = div()
        .font_family(if bold { t::font_body_bold() } else { t::font_body_semibold() })
        .font_weight(if bold { gpui::FontWeight::BOLD } else { gpui::FontWeight::SEMIBOLD })
        .text_size(px(size))
        .line_height(px(line))
        .text_color(rgb(name_colour))
        .min_w(px(0.0))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(ui::lift(name));
    let under = warning.map(|w| {
        let ink = if on_art { t::WARNING_9 } else { t::WARNING_11 };
        div().flex().items_center().gap(px(6.0)).text_size(px(t::TEXT_XS)).text_color(rgb(ink)).child(div().size(px(7.0)).rounded(px(3.5)).bg(rgb(t::WARNING_9))).child(w)
    });
    let under = under.or(online.map(|o| div().text_size(px(13.0)).line_height(px(16.0)).text_color(rgb(muted_colour)).child(o)));
    crate::fade::fill(div().id(crate::server_menu::TRIGGER).role(gpui::Role::Button).aria_label(tr("Server menu")), rgba(t::NEUTRAL_3 << 8), rgb(t::NEUTRAL_3))
        .relative()
        .flex()
        .w_full()
        .map(|d| if bold { d.p_2().h(px(height)) } else if small { d.px_2().py_2() } else { d.p_4() })
        .items_center()
        .gap_2()
        .rounded(px(corner))
        .cursor_pointer()
        .when_some(colour, |d, c| d.fills(rgb(c), rgb(t::mix(0xffffff, c, 0.12))))
        .when_some(banner, |d, art| {
            let r = px(corner);
            let shade = gpui::linear_gradient(180.0, gpui::linear_color_stop(gpui::rgba(0x0000_0010), 0.3), gpui::linear_color_stop(gpui::rgba(0x0000_00b8), 1.0));
            d.h(px(height))
                .when(!bold, |d| d.items_end())
                .child(gpui::img(art).absolute().inset_0().size_full().rounded(r).object_fit(gpui::ObjectFit::Cover))
                .children(moving.as_deref().map(|url| div().absolute().inset_0().child(crate::member_card::card_video_faded(url, width / height, "none", move |i| i.rounded(r)))))
                .child(div().absolute().inset_0().rounded(r).bg(shade))
        })
        .child(crate::probe::probe(crate::server_menu::TRIGGER))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
            this.press_server_menu(e.position);
            cx.notify();
        }))
        .children(lead)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(if bold { div().flex().items_center().gap(px(6.0)).child(title).children(near) } else { title })
                .children(under),
        )
        .children(far)
        .children(tail)
        .into_any_element()
}
