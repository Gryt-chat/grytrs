use gpui::{div, prelude::*, px, AnyElement, App, Rgba};
use gryt_core::card_vars::{card_vars, Appearance, VarsOptions};
use gryt_core::channel_poster::{Layout, Poster, OWL_FALLBACK};

use crate::theme::{self as t, rgb};
use crate::{ChannelRow, Shared};

const MIN_H: f32 = 220.0;
// `.chat-poster-pat` sits at `-top-16`: the pattern runs 64px above the poster.
const PAT_OVER: f32 = 64.0;

pub fn here(view: &Shared) -> Option<&ChannelRow> {
    if crate::chat::open_dm_title(view).is_some() {
        return None;
    }
    view.channels.iter().find(|c| Some(c.id.as_str()) == view.open.as_deref()).filter(|c| c.poster.is_some())
}

pub fn tint(c: &ChannelRow) -> Option<u32> {
    c.colour.as_deref().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok())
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
    static LAST: std::sync::Mutex<Option<(Key, (String, Option<String>, Option<String>))>> = std::sync::Mutex::new(None);
    let key = (p.clone(), seed.to_string(), t::is_light());
    let mut last = LAST.lock().unwrap();
    let held = match last.as_ref().filter(|(k, _)| *k == key) {
        Some((_, held)) => held.clone(),
        None => {
            let (tile, mark) = gryt_core::card_marks::pattern_assets_with(&p.style, "", None, &|_| None);
            let appearance = if t::is_light() { Appearance::Light } else { Appearance::Dark };
            let owl = p.c1.as_deref().unwrap_or(OWL_FALLBACK);
            let vars = card_vars(&p.style, owl, &VarsOptions { appearance, seed: gryt_core::card_pattern::seed_from_id(seed), tile, mark: mark.as_ref() }).vars;
            let fill = ["--fc-bg", "--band-bg", "--base"].iter().find_map(|k| vars.get(*k)).cloned().unwrap_or_else(|| owl.to_string());
            let held = (fill, vars.get("--pat-img").cloned(), vars.get("--gryt-text").cloned());
            *last = Some((key, held.clone()));
            held
        }
    };
    let ink = held.2.as_deref().and_then(crate::member_card::css_colour).unwrap_or(gpui::white().into());
    Look { fill: held.0, pattern: held.1, ink }
}

// `background-size: cover` on a pattern svg with no size of its own: it fills the box, 64px taller.
fn pattern(url: &str, w: f32, h: f32, over: f32) -> Option<AnyElement> {
    use std::sync::{Arc, Mutex};
    static LAST: Mutex<Option<(String, Arc<gpui::Image>)>> = Mutex::new(None);
    let key = format!("{w}x{h}+{over}:{url}");
    let mut last = LAST.lock().ok()?;
    let image = match last.as_ref().filter(|(k, _)| *k == key) {
        Some((_, image)) => image.clone(),
        None => {
            let inner = gryt_core::card_pattern::svg_from_url(url)?;
            let svg = format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'><svg y='{}' width='{w}' height='{}'>{inner}</svg></svg>",
                -over,
                h + over
            );
            let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
            *last = Some((key, image.clone()));
            image
        }
    };
    Some(gpui::img(image).absolute().inset_0().size_full().rounded(px(radius())).into_any_element())
}

fn ch(cx: &App) -> f32 {
    let ts = cx.text_system();
    let id = ts.resolve_font(&gpui::font(t::font_body()));
    ts.ch_advance(id, px(t::TEXT_BASE)).map(f32::from).unwrap_or(t::TEXT_BASE * 0.55)
}

pub fn draw(view: &Shared, c: &ChannelRow, cx: &App) -> Option<AnyElement> {
    let p = c.poster.as_ref()?;
    let name = crate::emoji::shortcodes(&c.name).into_owned();
    let topic = (!c.description.is_empty()).then(|| c.description.clone());
    if p.layout == Layout::Quiet {
        return Some(quiet(p, name, topic));
    }
    let centred = p.layout == Layout::Centred;
    let look = look(p, &c.name);
    let size = crate::probe::bounds(&format!("poster:{}", c.id)).map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
    let title = (view.window_width() as f32 * 0.06).clamp(36.0, 64.0);
    let words = div()
        .relative()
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
            .child(crate::probe::probe(format!("poster:{}", c.id)))
            .children(crate::member_card::fill_layer(&look.fill, gpui::Corners::all(px(radius()))))
            .children(look.pattern.as_deref().zip(size).and_then(|(url, (w, h))| pattern(url, w, h, PAT_OVER)))
            .child(words)
            .into_any_element(),
    )
}

fn quiet(p: &Poster, name: String, topic: Option<String>) -> AnyElement {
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
