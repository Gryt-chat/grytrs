use gryt_core::lang::tr;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::invite_dialog::{self as id, Lookup, Sent};

use crate::theme::rgb;
use crate::ui::Release;
use crate::{icons, theme as t, ui, Client};

const FRESH_MS: i64 = 5 * 60_000;
const COPIED_MS: i64 = 1_500;
pub const WIDTH: f32 = 420.0;
const FACE: f32 = 64.0;

#[derive(Clone)]
struct Held {
    lookup: Lookup,
    sent: Sent,
    at: i64,
}

static HELD: LazyLock<Mutex<HashMap<(String, String), Held>>> = LazyLock::new(Default::default);
static COLOURS: LazyLock<Mutex<HashMap<String, Option<u32>>>> = LazyLock::new(Default::default);
static COPIED: Mutex<Option<(String, i64)>> = Mutex::new(None);

// Asking shows whoever runs that address this person's IP, so only Gryt Cloud and servers they're on already.
fn may_ask(host: &str) -> bool {
    gryt_core::cloud::is_cloud_host(host) || crate::knows_server(host)
}

fn look_up(host: &str, code: &str) -> Held {
    let key = (host.to_string(), code.to_string());
    let now = crate::now_ms();
    let mut held = HELD.lock().expect("invite cards");
    if let Some(h) = held.get(&key).filter(|h| now - h.at < FRESH_MS) {
        return h.clone();
    }
    let shown = held.get(&key).map(|h| Held { at: now, ..h.clone() }).unwrap_or(Held { lookup: Lookup::Loading, sent: Sent::Unknown, at: now });
    held.insert(key.clone(), shown.clone());
    std::thread::spawn(move || {
        let (lookup, sent) = crate::invite_accept::look_up_now(&key.0, &key.1);
        HELD.lock().expect("invite cards").insert(key, Held { lookup, sent, at: crate::now_ms() });
        crate::wake();
    });
    shown
}

fn colour_of(image: &gpui::Image) -> Option<u32> {
    if image.format == gpui::ImageFormat::Svg {
        let svg = String::from_utf8_lossy(&image.bytes);
        return gryt_core::picture_colour::of_svg(&svg);
    }
    let picture = image::load_from_memory(&image.bytes).ok()?.thumbnail(48, 48).into_rgba8();
    gryt_core::picture_colour::common(picture.pixels().map(|p| p.0))
}

pub fn strip_colour(key: &str, image: &std::sync::Arc<gpui::Image>) -> Option<u32> {
    if let Some(c) = COLOURS.lock().expect("colours").get(key) {
        return *c;
    }
    COLOURS.lock().expect("colours").insert(key.into(), None);
    let (key, image) = (key.to_string(), image.clone());
    std::thread::spawn(move || {
        let colour = colour_of(&image);
        COLOURS.lock().expect("colours").insert(key, colour);
        crate::wake();
    });
    None
}

fn accept(c: &mut Client, host: &str, code: &str, window: &mut gpui::Window, cx: &mut Context<Client>) {
    c.offer_invite(host, code, false, false, false, window, cx);
    let held = HELD.lock().expect("invite cards").get(&(host.to_string(), code.to_string())).cloned();
    if let (Some(h), Some(i)) = (held, c.shared.lock().expect("ui state").invite.as_mut()) {
        (i.lookup, i.sent) = (h.lookup, h.sent);
    }
    crate::invite_accept::press_join(c, cx);
}

fn copy(key: String, url: String, cx: &mut Context<Client>) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
    *COPIED.lock().expect("copied") = Some((key, crate::now_ms()));
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(COPIED_MS as u64)).await;
        crate::wake();
    })
    .detach();
    cx.notify();
}

// The banner strip and the face over its edge, for the card in chat and the invite dialog.
pub fn art(info: Option<&id::Info>, host: &str, name: &str, faded: bool, tall: f32) -> (gpui::Div, gpui::Div) {
    let base = info.map(|i| format!("{}://{host}", if i.secure { "https" } else { "http" }));
    let icon = base.as_ref().map(|b| format!("{b}/icon"));
    let own = icon.as_ref().and_then(|u| crate::images::cache().get(u));
    let face = own.clone().unwrap_or_else(|| crate::owls::for_server(name));
    let banner = info.zip(base.as_ref()).and_then(|(i, b)| Some(format!("{b}/banner?v={}", i.banner.as_ref()?)));
    let moving = info.and_then(|i| i.banner.as_deref()).filter(|v| gryt_core::server_overview::art_is_video(v)).zip(base.as_ref()).map(|(v, b)| format!("{b}/banner/video?v={v}"));
    let picture = banner.as_ref().and_then(|u| crate::images::cache().get(u));
    let colour = info.and_then(|i| i.banner_colour.or_else(|| strip_colour(own.as_ref().and(icon.as_deref()).unwrap_or(name), &face)));
    let strip = div()
        .h(px(if moving.is_some() || picture.is_some() { tall } else { 64.0 }))
        .rounded_t(px(t::radius_md()))
        .w_full()
        .bg(rgb(colour.unwrap_or(t::NEUTRAL_4)))
        .when(faded, |d| d.opacity(0.35))
        .children(moving.as_ref().map(|url| crate::member_card::card_video_faded(url, WIDTH / tall, "none", |i| i.rounded_t(px(t::radius_md())))))
        .children(picture.filter(|_| moving.is_none()).map(|p| gpui::img(p).size_full().rounded_t(px(t::radius_md())).object_fit(gpui::ObjectFit::Cover)));
    let face = div()
        .mt(px(-28.0))
        .size(px(FACE + 8.0))
        .ml(px(-4.0))
        .p(px(4.0))
        .rounded_full()
        .bg(rgb(t::SURFACE))
        .child(gpui::img(face).size(px(FACE)).rounded_full().when(faded, |d| d.opacity(0.5)));
    (strip, face)
}

pub fn card(ix: usize, n: usize, url: &str, host: &str, code: &str, mine: bool, cx: &mut Context<Client>) -> AnyElement {
    let member = crate::knows_server(host);
    let held = may_ask(host).then(|| look_up(host, code));
    let info = held.as_ref().and_then(|h| if let Lookup::Info(i) = &h.lookup { Some(i.clone()) } else { None });
    let c = id::card(host, held.as_ref().map(|h| (&h.lookup, &h.sent)), member, mine, crate::now_ms());
    let (gone, loading, name, line) = (c.gone, c.loading, c.name, c.line);
    let (strip, face) = art(info.as_ref(), host, &name, gone.is_some(), 120.0);

    let fact = |icon: &'static str, s: String| div().flex().items_center().gap_1().child(icons::icon(icon, 14.0, t::MUTED)).child(s);
    let facts: Vec<_> = c.members.map(|m| fact(icons::USERS_THREE_FILL, m)).into_iter().chain(c.expires.map(|at| fact(icons::CLOCK_FILL, at))).collect();

    let key = format!("{ix}:{n}:{url}");
    let copied = COPIED.lock().expect("copied").as_ref().is_some_and(|(k, at)| *k == key && crate::now_ms() - at < COPIED_MS);
    let nth = (ix * 8 + n) as u64;
    let narrow = crate::chat::room(WIDTH) < 320.0;
    let copy_button = {
        let url = url.to_string();
        ui::button(("invite-copy", nth), ui::Tone::Neutral, ui::Size::Medium)
            .gap_2()
            .when(narrow || mine && !member, |d| d.flex_1())
            .child(icons::icon(icons::COPY_FILL, 16.0, t::TEXT))
            .child(ui::lift(if copied { tr("Copied") } else { tr("Copy link") }))
            .on_release(cx.listener(move |_, _, _, cx| copy(key.clone(), url.clone(), cx)))
    };
    let main = |label: &'static str, tone| ui::button(("invite-main", nth), tone, ui::Size::Medium).flex_1().child(ui::lift(label));
    let (at, with) = (host.to_string(), code.to_string());
    let main_button = if member {
        Some(main(tr(id::GO_TO), ui::Tone::Primary).on_release(cx.listener(move |this, _, _, cx| {
            this.go_to_host(&at);
            cx.notify();
        })))
    } else if mine {
        None
    } else if c.main == Some(tr(id::OPEN_INVITE)) {
        Some(main(tr(id::OPEN_INVITE), ui::Tone::Primary).on_release(cx.listener(move |this, _, window, cx| {
            this.offer_invite(&at, &with, false, false, false, window, cx);
            cx.notify();
        })))
    } else {
        Some(main(tr(id::ACCEPT), ui::Tone::Primary).on_release(cx.listener(move |this, _, window, cx| {
            accept(this, &at, &with, window, cx);
            cx.notify();
        })))
    };

    div()
        .id(("invite-card", nth))
        .w_full()
        .max_w(px(WIDTH))
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .bg(rgb(t::SURFACE))
        .text_color(rgb(t::TEXT))
        .child(strip)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .px_4()
                .pb_4()
                .child(face)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).truncate().child(name))
                        .when(gone.is_none(), |d| d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(t::TEXT_SM))
                                .text_color(rgb(t::MUTED))
                                .when(loading, |d| d.child(ui::spinner("invite-card-loading", 14.0)))
                                .when(!loading, |d| d.child(line)),
                        )),
                )
                .children(gone.map(|g| crate::pairing::alert(crate::pairing::Severity::Error, id::gone_text(g))))
                .children(c.description.map(|d| div().text_size(px(t::TEXT_SM)).child(d)))
                .when(!facts.is_empty(), |d| d.child(div().flex().flex_wrap().gap_x_4().gap_y_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).children(facts)))
                .when(gone.is_none(), |d| d.child(div().mt_1().flex().when(narrow, |d| d.flex_wrap()).gap_2().children(main_button).child(copy_button))),
        )
        .into_any_element()
}
