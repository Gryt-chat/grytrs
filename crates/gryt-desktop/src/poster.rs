use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, App, Rgba};
use gryt_core::channel_poster::{Layout, Poster};

use crate::theme::{self as t, rgb, rgba};
use crate::{ChannelRow, Shared};

const MIN_H: f32 = 220.0;
// `.chat-poster-pat` sits at `-top-16`, `.chat-strip-pat` at `-bottom-6`.
const PAT_OVER: f32 = 64.0;
const STRIP_OVER: f32 = 24.0;

static PROGRESS: AtomicU32 = AtomicU32::new(0);

pub fn here(view: &Shared) -> Option<&ChannelRow> {
    if crate::chat::open_dm_title(view).is_some() {
        return None;
    }
    view.channels.iter().find(|c| Some(c.id.as_str()) == view.open.as_deref()).filter(|c| c.poster.is_some())
}

pub fn tint(c: &ChannelRow) -> Option<u32> {
    c.colour.as_deref().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok())
}

pub fn has_strip(c: &ChannelRow) -> bool {
    c.poster.as_ref().is_some_and(|p| p.layout != Layout::Quiet)
}

// Gryt's `exit` range of the poster's view timeline: 0 with its top at the top of history, 1 once its bottom has gone past.
pub fn track(view: &Shared, list: Option<&gpui::ListState>, empty: bool) {
    let p = match (here(view), list) {
        (Some(_), Some(_)) if empty => 0.0,
        (Some(c), Some(list)) if view.exhausted => {
            let h = crate::probe::bounds(&format!("poster:{}", c.id)).map_or(MIN_H, |b| f32::from(b.size.height)).max(1.0);
            let top = list.logical_scroll_top();
            let scrolled = if top.item_ix == 0 {
                f32::from(top.offset_in_item)
            } else if top.item_ix < list.item_count() {
                h
            } else {
                f32::from(list.max_offset_for_scrollbar().y)
            };
            (scrolled / h).clamp(0.0, 1.0)
        }
        _ => 1.0,
    };
    PROGRESS.store(p.to_bits(), Ordering::Relaxed);
}

fn progress() -> f32 {
    f32::from_bits(PROGRESS.load(Ordering::Relaxed))
}

fn span(p: f32, from: f32, to: f32) -> f32 {
    ((p - from) / (to - from)).clamp(0.0, 1.0)
}

fn radius() -> f32 {
    t::radius_xl() - 12.0
}

struct Look {
    fill: String,
    pattern: Option<String>,
    ink: Rgba,
}

fn look(p: &Poster, seed: &str) -> Look {
    type Key = (Poster, String, bool);
    static HELD: Mutex<Vec<(Key, (String, Option<String>, Option<String>))>> = Mutex::new(Vec::new());
    let key = (p.clone(), seed.to_string(), t::is_light());
    let mut last = HELD.lock().unwrap();
    let held = match last.iter().find(|(k, _)| *k == key) {
        Some((_, held)) => held.clone(),
        None => {
            let made = gryt_core::channel_poster::look(p, seed, t::is_light());
            let held = (made.fill, made.pattern, made.ink);
            if last.len() >= 128 {
                last.remove(0);
            }
            last.push((key, held.clone()));
            held
        }
    };
    let ink = held.2.as_deref().and_then(crate::member_card::css_colour).unwrap_or(gpui::white().into());
    Look { fill: held.0, pattern: held.1, ink }
}

// `background-size: cover` on a pattern svg with no size of its own: it fills the box it's given.
pub fn pattern_image(url: &str, w: f32, h: f32) -> Option<Arc<gpui::Image>> {
    static HELD: Mutex<Vec<(String, Arc<gpui::Image>)>> = Mutex::new(Vec::new());
    let key = format!("{w}x{h}:{url}");
    let mut held = HELD.lock().ok()?;
    if let Some((_, image)) = held.iter().find(|(k, _)| *k == key) {
        return Some(image.clone());
    }
    let inner = gryt_core::card_pattern::svg_from_url(url)?;
    let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'>{inner}</svg>");
    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
    if held.len() >= 128 {
        crate::images::retire(held.remove(0).1);
    }
    held.push((key, image.clone()));
    Some(image)
}

// GPUI clips to rectangles only, so the pattern is drawn in 1px rows that follow the rounded corners.
fn pattern_layer(url: &str, w: f32, h: f32, y: f32, ph: f32, from: f32, r: f32) -> Option<AnyElement> {
    let image = pattern_image(url, w, ph)?;
    let r = r.min(h / 2.0);
    let rows = r.ceil() as usize;
    let inset = |i: usize| {
        let d = r - (i as f32 + 0.5);
        r - (r * r - d * d).max(0.0).sqrt()
    };
    let bands = (0..rows)
        .map(|i| (i as f32, 1.0, inset(i)))
        .chain(std::iter::once((r, h - 2.0 * r, 0.0)))
        .chain((0..rows).rev().map(|i| (h - i as f32 - 1.0, 1.0, inset(i))));
    let slices = bands.filter_map(|(top, tall, x)| {
        let start = top.max(from);
        let tall = top + tall - start;
        (tall > 0.0).then(|| {
            div()
                .absolute()
                .left(px(x))
                .top(px(start))
                .w(px(w - 2.0 * x))
                .h(px(tall))
                .overflow_hidden()
                .child(gpui::img(image.clone()).absolute().left(px(-x)).top(px(y - start)).w(px(w)).h(px(ph)))
        })
    });
    Some(div().absolute().inset_0().children(slices).into_any_element())
}

// The size comes from the last frame's probe, so with none yet, draw once more.
fn until_sized<T>(size: Option<T>) -> Option<AnyElement> {
    size.is_none().then(|| gpui::canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).into_any_element())
}

fn ch(cx: &App) -> f32 {
    let ts = cx.text_system();
    let id = ts.resolve_font(&gpui::font(t::font_body()));
    ts.ch_advance(id, px(t::TEXT_BASE)).map(f32::from).unwrap_or(t::TEXT_BASE * 0.55)
}

pub fn draw(view: &Shared, c: &ChannelRow, cx: &App) -> Option<AnyElement> {
    let gone = if gryt_core::spring::reduced() { 0.0 } else { progress() };
    draw_as(view, c, "poster", gone, cx)
}

// The Look page's copy: its own probe, and at rest however far the chat is scrolled.
pub fn preview(view: &Shared, c: &ChannelRow, cx: &App) -> Option<AnyElement> {
    draw_as(view, c, "look", 0.0, cx)
}

// The channel's own picture or video, filling the box, with a shade that keeps white words readable.
// Its colours show until it loads. The strip shows a saved frame of a video, so scrolling opens no player.
fn media_layer(view: &Shared, p: &Poster, size: Option<(f32, f32)>, shade: (f32, f32), strip: bool) -> Option<AnyElement> {
    let (m, (w, h), r) = (p.media.as_ref()?, size?, radius());
    let wash = crate::images::mesh_image(&format!("poster:{}:{:.1}", m.file_id, w / h.max(1.0)), &m.palette, w as u32, h as u32)
        .map(|mesh| gpui::img(gpui::ImageSource::Render(mesh)).object_fit(gpui::ObjectFit::Fill).absolute().inset_0().size_full().rounded(px(r)));
    // Cut to the box first: GPUI rounds the picture's own corners, and a covering picture's lie outside the box.
    let drawn = match view.file_url(&m.file_id, false) {
        Some(url) if m.video && strip => crate::media_player::still_for(&url, w / h.max(1.0))
            .map(|f| gpui::img(gpui::ImageSource::Render(f)).object_fit(gpui::ObjectFit::Cover).size_full().rounded(px(r)).into_any_element()),
        Some(url) if m.video => Some(crate::member_card::card_video_faded(&url, w / h.max(1.0), "none", move |i| i.rounded(px(r)))),
        _ => crate::banner::picture(&m.file_id, || Some((view.file_url(&m.file_id, false)?, view.token.clone()))).map(|picture| {
            let at = |v: f32| (v * 2.0).round().max(1.0) as u32;
            gpui::img(gpui::ImageSource::Render(crate::banner::drawn(&m.file_id, &picture, at(w), at(h), None))).size_full().rounded(px(r)).into_any_element()
        }),
    };
    if wash.is_none() && drawn.is_none() {
        return None;
    }
    let dark = |a: f32| gpui::black().opacity(a);
    let over = div().absolute().inset_0().rounded(px(r)).bg(gpui::linear_gradient(0.0, gpui::linear_color_stop(dark(shade.0), 0.0), gpui::linear_color_stop(dark(shade.1), 1.0)));
    Some(div().absolute().inset_0().children(wash).children(drawn).child(over).into_any_element())
}

fn draw_as(view: &Shared, c: &ChannelRow, key: &str, gone: f32, cx: &App) -> Option<AnyElement> {
    let p = c.poster.as_ref()?;
    let name = crate::chat::channel_name(&c.name, &view.http_base(), true);
    let topic = (!c.description.is_empty()).then(|| c.description.clone());
    if p.layout == Layout::Quiet {
        return Some(quiet(p, name, topic));
    }
    let centred = p.layout == Layout::Centred;
    let mut look = look(p, &c.name);
    let size = crate::probe::bounds(&format!("{key}:{}", c.id)).map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
    let dark = if p.words { f32::from(p.shade) / 100.0 } else { 0.0 };
    let media = media_layer(view, p, size, if centred { (0.45 * dark, 0.45 * dark) } else { (0.7 * dark, 0.15 * dark) }, false);
    if media.is_some() {
        (look.ink, look.pattern) = (gpui::white().into(), None);
    }
    let lift = span(gone, 0.0, 0.7);
    let title = (view.window_width() as f32 * 0.06).clamp(36.0, 64.0);
    let words = div()
        .relative()
        .top(px(-40.0 * lift))
        .opacity(1.0 - lift)
        .flex()
        .flex_col()
        .gap_3()
        .px_8()
        .py_8()
        .min_h(px(MIN_H))
        .text_color(look.ink)
        .map(|d| if centred { d.items_center().justify_center().text_center() } else { d.justify_end() })
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .letter_spacing(px(t::TEXT_XS * 0.08))
                .opacity(0.85)
                .child(gryt_core::channel_poster::label(Some(view.server.as_str())).to_uppercase()),
        )
        .child(
            div()
                .text_size(px(title))
                .line_height(px(title))
                .font_family(t::font_body_extrabold())
                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                .letter_spacing(px(title * -0.03))
                .child(name),
        )
        .when(centred, |d| d.child(div().h(px(3.0)).w(px(40.0)).rounded_full().bg(look.ink).opacity(0.6)))
        .children(topic.map(|topic| {
            div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).opacity(0.88).max_w(px(52.0 * ch(cx))).child(topic)
        }));
    Some(
        div()
            .relative()
            .mb_6()
            .w_full()
            .min_h(px(MIN_H))
            .rounded(px(radius()))
            .overflow_hidden()
            .child(crate::probe::probe(format!("{key}:{}", c.id)))
            .children(until_sized(size))
            .children(crate::member_card::fill_layer(&look.fill, gpui::Corners::all(px(radius()))))
            .children(look.pattern.as_deref().zip(size).and_then(|(url, (w, h))| pattern_layer(url, w, h, PAT_OVER * (gone - 1.0), h + PAT_OVER, 0.0, radius())))
            .children(media)
            .children(p.words.then_some(words))
            .into_any_element(),
    )
}

// The header over the poster's colours: it wipes in from the bottom as the poster scrolls away.
pub fn strip(view: &Shared, c: &ChannelRow, lead: AnyElement, buttons: AnyElement) -> AnyElement {
    let Some(p) = c.poster.as_ref() else { return lead };
    let look = look(p, &c.name);
    let gone = progress();
    let shown = span(gone, 0.1, 0.9);
    let size = crate::probe::bounds(&format!("strip:{}", c.id)).map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
    let media = media_layer(view, p, size.filter(|_| shown > 0.0), (0.0, 0.0), true);
    let pill = |child: AnyElement| {
        div()
            .relative()
            .flex()
            .min_w(px(0.0))
            .items_center()
            .px(px(14.0))
            .py(px(2.0))
            .rounded(px(t::radius_xl() - 16.0))
            .bg(rgba((t::NEUTRAL_3 << 8) | (0.82 * shown * 255.0).round() as u32))
            .when(shown > 0.0, |d| d.backdrop_blur(px(8.0 * shown)))
            .child(child)
    };
    // As tall as the plain header: its 28px line, 12px under it and the 1px rule.
    div()
        .relative()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap_2()
        .mb_4()
        .min_h(px(41.0))
        .p_1()
        .rounded(px(radius()))
        .child(crate::probe::probe(format!("strip:{}", c.id)))
        .children(until_sized(size))
        .children(size.filter(|_| media.is_none()).and_then(|(w, h)| strip_back(&look, w, h, gone)))
        .children(media.map(|m| div().absolute().inset_0().opacity(shown).child(m)))
        .child(pill(lead))
        .child(pill(buttons).flex_none().ml_auto())
        .into_any_element()
}

fn strip_back(look: &Look, w: f32, h: f32, gone: f32) -> Option<AnyElement> {
    let (from, alpha, drift) = if gryt_core::spring::reduced() {
        (0.0, span(gone, 0.3, 0.7), 0.0)
    } else {
        ((1.0 - span(gone, 0.1, 0.9)) * h, 1.0, STRIP_OVER * (1.0 - gone))
    };
    if from >= h || alpha <= 0.0 {
        return None;
    }
    let fill = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .top(px(from))
        .overflow_hidden()
        .child(div().absolute().left_0().right_0().bottom_0().h(px(h)).children(crate::member_card::fill_layer(&look.fill, gpui::Corners::all(px(radius())))));
    Some(
        div()
            .absolute()
            .inset_0()
            .opacity(alpha)
            .child(fill)
            .children(look.pattern.as_deref().and_then(|url| pattern_layer(url, w, h, drift, h + STRIP_OVER, from, radius())))
            .into_any_element(),
    )
}

// `PatternSwatch`: the pattern over a solid fill of the poster's first colour.
pub fn swatch(c1: &str, pattern: Option<&str>, w: f32, h: f32) -> gpui::Div {
    let style = gryt_core::card_style::normalize(&serde_json::json!({ "fill": "solid", "c1": c1, "pattern": pattern }));
    let p = Poster { layout: Layout::Classic, c1: Some(c1.to_string()), style, media: None, words: true, shade: 100 };
    let look = look(&p, pattern.unwrap_or("none"));
    let r = t::radius_md();
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(h))
        .text_color(look.ink)
        .children(crate::member_card::fill_layer(&look.fill, gpui::Corners::all(px(r))))
        .children(look.pattern.as_deref().and_then(|url| pattern_image(url, w, h)).map(|i| gpui::img(i).absolute().inset_0().size_full().rounded(px(r))))
}

fn quiet(p: &Poster, name: AnyElement, topic: Option<String>) -> AnyElement {
    let mark = p.c1.as_deref().and_then(crate::member_card::css_colour).unwrap_or(rgb(t::ACCENT_9));
    div()
        .mb_6()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .rounded(px(radius()))
        .bg(rgb(t::NEUTRAL_2))
        .border_l(px(6.0))
        .border_color(mark)
        .px_6()
        .py_8()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .text_size(px(30.0))
                .line_height(px(36.0))
                .font_family(t::font_body_extrabold())
                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                .letter_spacing(px(30.0 * -0.025))
                .child(gpui::svg().path(crate::icons::CHAT_TEARDROP_TEXT_FILL).size(px(28.0)).flex_none().text_color(mark))
                .child(div().min_w_0().child(name)),
        )
        .children(topic.map(|topic| div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).text_color(rgb(t::MUTED)).child(topic)))
        .into_any_element()
}
