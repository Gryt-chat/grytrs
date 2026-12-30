use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::dm_theme::{self as dt, Mode, Pattern};

use crate::theme as t;

pub use dt::PATTERN_OPACITY as OPACITY;

fn mode() -> Mode {
    if t::is_light() { Mode::Light } else { Mode::Dark }
}

pub fn ink_and_alpha(p: &Pattern, surface: &str, mode: Mode) -> (String, f64) {
    dt::pattern_ink_and_alpha(p, surface, &t::hex(t::MUTED), mode)
}

pub fn image(p: &Pattern, ink: &str, alpha: f64, seed: u32, (w, h, density): (f32, f32, f32)) -> Option<Arc<gpui::Image>> {
    static CACHE: Mutex<Option<HashMap<String, Arc<gpui::Image>>>> = Mutex::new(None);
    if alpha <= 0.0 {
        return None;
    }
    let key = format!("{p:?}|{ink}|{alpha}|{seed}|{w}x{h}@{density}");
    let mut held = CACHE.lock().expect("dm patterns");
    let cache = held.get_or_insert_with(HashMap::new);
    if let Some(img) = cache.get(&key) {
        return Some(img.clone());
    }
    let svg = dt::pattern_svg(p, ink, alpha, seed, (w.into(), h.into(), density.into()))?;
    let img = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
    if cache.len() > 64 {
        cache.drain().for_each(|(_, img)| crate::images::retire(img));
    }
    cache.insert(key, img.clone());
    Some(img)
}

// A pattern filling its parent; the parent's size is measured on one frame and drawn on the next.
pub fn fill(key: &'static str, p: &Pattern, surface: &str, mode: Mode, seed: u32) -> AnyElement {
    static SIZES: Mutex<Option<HashMap<&'static str, (f32, f32, f32)>>> = Mutex::new(None);
    let size = SIZES.lock().expect("dm pattern sizes").get_or_insert_with(HashMap::new).get(key).copied();
    let (ink, alpha) = ink_and_alpha(p, surface, mode);
    div()
        .absolute()
        .inset_0()
        .children(size.and_then(|s| image(p, &ink, alpha, seed, s)).map(|img| gpui::img(img).absolute().inset_0().size_full()))
        .child(
            gpui::canvas(
                move |bounds, window, _| {
                    let now = (f32::from(bounds.size.width).round(), f32::from(bounds.size.height).round(), window.scale_factor());
                    let mut held = SIZES.lock().expect("dm pattern sizes");
                    if held.get_or_insert_with(HashMap::new).insert(key, now) != Some(now) {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

// The picture under a scrim of the surface, faded into it at every edge so it works in both modes.
pub fn picture(url: &str) -> AnyElement {
    let surface: gpui::Hsla = t::rgb(t::SURFACE_RAISED).into();
    let clear = surface.opacity(0.0);
    let edge = |angle: f32| gpui::linear_gradient(angle, gpui::linear_color_stop(surface, 0.0), gpui::linear_color_stop(clear, 1.0));
    let side = px(72.0);
    let cover = |i: gpui::Img| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover);
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children(crate::images::revealing(Some(url), crate::images::cache().get(url), &[], Some((16, 9)), cover))
        .child(div().absolute().inset_0().bg(surface.opacity(if t::is_light() { 0.62 } else { 0.5 })))
        .child(div().absolute().top_0().left_0().right_0().h(side).bg(edge(180.0)))
        .child(div().absolute().bottom_0().left_0().right_0().h(side).bg(edge(0.0)))
        .child(div().absolute().top_0().bottom_0().left_0().w(side).bg(edge(90.0)))
        .child(div().absolute().top_0().bottom_0().right_0().w(side).bg(edge(270.0)))
        .into_any_element()
}

// The open DM's gradient over the whole message area, when its theme has one.
pub fn screen() -> Option<Vec<String>> {
    match crate::appearance::dm_look()?.sent {
        dt::Fill::Screen { colors } => Some(colors),
        _ => None,
    }
}

// Where b sits in the message area as last laid out, 0 at its top and 1 at its bottom.
fn place(b: gpui::Bounds<gpui::Pixels>) -> (f32, f32) {
    let area = crate::probe::bounds(crate::chat::MESSAGES_PROBE).unwrap_or(b);
    let at = |y: gpui::Pixels| f32::from(y - area.top()) / f32::from(area.size.height).max(1.0);
    (at(b.top()), at(b.bottom()))
}

pub fn slice(colors: &[String], b: gpui::Bounds<gpui::Pixels>) -> gpui::Background {
    let (top, bottom) = place(b);
    let at = |t: f32| crate::dm_theme_sheet::colour(&dt::screen_at(colors, t.into()));
    gpui::linear_gradient(180.0, gpui::linear_color_stop(at(top), 0.0), gpui::linear_color_stop(at(bottom), 1.0))
}

// A bubble's fill: GPUI blends two colours at a time, so each pair of stops paints its own band of the same rounded box.
pub fn window_onto(colors: Vec<String>, corners: gpui::Corners<gpui::Pixels>) -> AnyElement {
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (top, bottom) = place(b);
            let (n, height, scale) = ((colors.len().max(2) - 1) as f32, (bottom - top).max(f32::EPSILON), window.scale_factor());
            // On whole pixels, so two bands neither overlap nor leave a line.
            let edge = |t: f32| px(((f32::from(b.top()) + (t - top) / height * f32::from(b.size.height)) * scale).round() / scale);
            for i in 0..n as usize {
                let (from, to) = (i as f32 / n, (i + 1) as f32 / n);
                let y0 = if i == 0 { b.top() } else { edge(from).clamp(b.top(), b.bottom()) };
                let y1 = if i + 1 == n as usize { b.bottom() } else { edge(to).clamp(b.top(), b.bottom()) };
                if y1 <= y0 {
                    continue;
                }
                let stop = |t: f32| gpui::linear_color_stop(crate::dm_theme_sheet::colour(&dt::screen_at(&colors, t.into())), (t - top) / height);
                let band = gpui::Bounds::from_corners(gpui::point(b.left(), y0), gpui::point(b.right(), y1));
                window.with_content_mask(Some(gpui::ContentMask { bounds: band }), |w| w.paint_quad(gpui::fill(b, gpui::linear_gradient(180.0, stop(from), stop(to))).corner_radii(corners)));
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

// Half the message box and the card's padding under it: solid, so the picture ends where messages do.
const DOCK_GROUND: f32 = crate::composer::PLUS_SIZE / 2.0 + 12.0;

// A painted theme's surface is the colour at the bottom of its picture, and its background the one at the top.
fn ground() -> u32 {
    if over_art() { t::SURFACE } else { t::NEUTRAL_3 }
}

// Solid from the middle of the message box down. While replying or editing it covers the line above too.
pub fn dock_ground(flush: bool, tall: bool) -> AnyElement {
    let radius = px(if flush { 0.0 } else { t::radius_lg() });
    let ground = div().absolute().left(px(-12.0)).right(px(-12.0)).bottom(px(-12.0)).rounded_b(radius).bg(t::rgb(ground()));
    if tall { ground.top_0() } else { ground.h(px(DOCK_GROUND)) }.into_any_element()
}

// It fits between the header and the middle of the message box, and melts into both.
pub fn behind_card(flush: bool, header: f32) -> Option<AnyElement> {
    let path = crate::appearance::dm_look()?.art?;
    let (above, surface) = (gpui::Hsla::from(t::rgb(t::BG)), gpui::Hsla::from(t::rgb(ground())));
    let melt = |angle: f32, from: gpui::Hsla| gpui::linear_gradient(angle, gpui::linear_color_stop(from, 0.0), gpui::linear_color_stop(from.opacity(0.0), 1.0));
    let radius = px(if flush { 0.0 } else { t::radius_lg() });
    let cover = |i: gpui::Img| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover);
    // Bubbles carry their own fill. Cozy and Compact write straight on the picture, so there it stays faint.
    let bubbles = t::cupertino() || crate::message_style::style() == gryt_core::message_style::Style::Bubbles;
    let veil = if bubbles { crate::appearance::dm_veil() } else { 0.85 };
    // Until the whole picture has faded in, its preview fills the card.
    let small = Some(gryt_core::dm_theme_art::thumb(&path)).filter(|_| path.starts_with(crate::theme_art::PREFIX) && crate::images::revealed(&path) < 1.0);
    Some(
        div().absolute().inset_0().rounded(radius).bg(surface).child(div().absolute().top_0().left_0().right_0().h(px(header)).rounded_t(radius).bg(above)).child(div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(header))
            .bottom(px(DOCK_GROUND))
            .overflow_hidden()
            .children(small.into_iter().flat_map(|s| crate::images::revealing(Some(&s), crate::images::cache().get(&s), &[], None, cover)))
            .children(crate::images::revealing(Some(&path), crate::images::cache().get(&path), &[], None, cover))
            .when(veil > 0.0, |d| d.child(div().absolute().inset_0().bg(surface.opacity(veil))))
            .child(div().absolute().top_0().left_0().right_0().h(px(56.0)).bg(melt(180.0, above)))
            .child(div().absolute().bottom_0().left_0().right_0().h(px(96.0)).bg(melt(0.0, surface))))
            .into_any_element(),
    )
}

// Behind the header, as on the phone: the messages blur through it, and there's no line under it.
pub fn header_bar(flush: bool) -> AnyElement {
    // Glass rounds all four corners alike, so the lower two are drawn below the clip.
    let radius = if flush { 0.0 } else { t::radius_lg() };
    let bar = div().absolute().top_0().left_0().right_0().bottom(px(-radius)).rounded(px(radius));
    // The glass's own tint also lightens what's behind it, and then the header isn't the colour the picture melts into.
    let tint = div().absolute().inset_0().rounded_t(px(radius)).bg(gpui::Hsla::from(t::rgb(t::BG)).opacity(0.95));
    div().absolute().inset_0().overflow_hidden().child(crate::ui::frosted(bar, t::BG, 0.0)).child(tint).into_any_element()
}

// The open DM's picture or pattern behind its messages, if it has one.
pub fn behind_messages() -> Option<AnyElement> {
    let theme = crate::appearance::dm_theme()?;
    if over_art() {
        return None;
    }
    if theme.image.is_some() {
        return crate::appearance::dm_picture().map(|url| picture(&url));
    }
    let p = theme.pattern.as_ref()?;
    let seed = gryt_core::card_pattern::seed_from_id(&theme.id);
    Some(fill("dm-messages", p, &t::hex(t::SURFACE), mode(), seed))
}

pub fn over_art() -> bool {
    crate::appearance::dm_look().is_some_and(|l| l.art.is_some())
}

// The pill behind bare text on the chat background, only while a pattern is on.
pub fn pill() -> Option<gpui::Rgba> {
    let theme = crate::appearance::dm_theme()?;
    let art = over_art();
    if theme.pattern.is_none() && theme.image.is_none() && !art {
        return None;
    }
    let b = dt::backdrop(&t::hex(t::SURFACE), mode());
    let c = crate::member_card::css_colour(&b.color)?;
    // Full-strength art shows through more than a pattern does, so its pills are nearly solid.
    Some(gpui::Rgba { a: if art { 0.96 } else { b.alpha as f32 }, ..c })
}

pub fn pill_on(d: gpui::Div) -> gpui::Div {
    match pill() {
        Some(bg) => d.px(px(10.0)).py(px(2.0)).rounded_full().bg(bg),
        None => d,
    }
}
