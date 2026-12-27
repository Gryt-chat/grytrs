use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::dm_theme::{self as dt, Mode, Pattern};

use crate::theme as t;

pub const OPACITY: i64 = 28;

fn mode() -> Mode {
    if t::is_light() { Mode::Light } else { Mode::Dark }
}

// The ink and strength a pattern gets on this surface, held down so muted text on the pill stays readable.
pub fn ink_and_alpha(p: &Pattern, surface: &str, mode: Mode) -> (String, f64) {
    let ink = dt::pattern_ink(Some(p), mode);
    let alpha = dt::pattern_alpha(surface, &ink, &t::hex(t::MUTED), mode, p.opacity.unwrap_or(OPACITY) as f64 / 100.0);
    (ink, alpha)
}

pub fn image(p: &Pattern, ink: &str, alpha: f64, seed: u32, (w, h, density): (f32, f32, f32)) -> Option<Arc<gpui::Image>> {
    use gryt_core::card_pattern as cp;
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
    let style = gryt_core::card_style::CardStyle { pattern: p.id.clone(), p_icon: p.icon.clone(), p_emoji: p.emoji.clone(), ..Default::default() };
    let (tile, mark) = gryt_core::card_marks::pattern_assets_with(&style, "", None, &|_| None);
    let fade = dt::PATTERN_FADES.into_iter().find(|f| Some(*f) == p.fade.as_deref()).unwrap_or("none");
    let d = cp::Draw {
        ink: ink.into(),
        alpha,
        scale: p.scale.unwrap_or(100) as f64 / 100.0,
        rotate: p.rotate.unwrap_or(0) as f64,
        fade,
        seed: p.seed.map_or(seed, |s| s as u32),
        stroke: Some(p.stroke.unwrap_or(100) as f64 / 100.0),
        tile,
        mark: mark.as_ref(),
    };
    let svg = cp::svg_from_url(&cp::pattern_layers(&p.id, &d, ink, ink, ink).image?)?;
    let svg = cp::banner_svg(&svg, w.into(), h.into(), density.into(), None);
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
pub fn picture(url: &str, palette: &[gryt_core::links::PalettePoint]) -> AnyElement {
    let surface: gpui::Hsla = t::rgb(t::SURFACE).into();
    let clear = surface.opacity(0.0);
    let edge = |angle: f32| gpui::linear_gradient(angle, gpui::linear_color_stop(surface, 0.0), gpui::linear_color_stop(clear, 1.0));
    let side = px(72.0);
    let cover = |i: gpui::Img| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover);
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children(crate::images::revealing(Some(url), crate::images::cache().get(url), palette, Some((16, 9)), cover))
        .child(div().absolute().inset_0().bg(surface.opacity(if t::is_light() { 0.62 } else { 0.5 })))
        .child(div().absolute().top_0().left_0().right_0().h(side).bg(edge(180.0)))
        .child(div().absolute().bottom_0().left_0().right_0().h(side).bg(edge(0.0)))
        .child(div().absolute().top_0().bottom_0().left_0().w(side).bg(edge(90.0)))
        .child(div().absolute().top_0().bottom_0().right_0().w(side).bg(edge(270.0)))
        .into_any_element()
}

// The open DM's picture or pattern behind its messages, if it has one.
pub fn behind_messages() -> Option<AnyElement> {
    let theme = crate::appearance::dm_theme()?;
    if let Some(p) = &theme.image {
        return crate::appearance::dm_picture().map(|url| picture(&url, &crate::dm_theme_sheet::palette_of(&p.file)));
    }
    let p = theme.pattern.as_ref()?;
    let seed = gryt_core::card_pattern::seed_from_id(&theme.id);
    Some(fill("dm-messages", p, &t::hex(t::SURFACE), mode(), seed))
}

// The pill behind bare text on the chat background, only while a pattern is on.
pub fn pill() -> Option<gpui::Rgba> {
    let theme = crate::appearance::dm_theme()?;
    if theme.pattern.is_none() && theme.image.is_none() {
        return None;
    }
    let b = dt::backdrop(&t::hex(t::SURFACE), mode());
    let c = crate::member_card::css_colour(&b.color)?;
    Some(gpui::Rgba { a: b.alpha as f32, ..c })
}

pub fn pill_on(d: gpui::Div) -> gpui::Div {
    match pill() {
        Some(bg) => d.px(px(10.0)).py(px(2.0)).rounded_full().bg(bg),
        None => d,
    }
}
