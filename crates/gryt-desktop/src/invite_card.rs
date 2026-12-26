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

pub fn only(body: &str) -> bool {
    crate::chat::imessage::link_only(body) && gryt_core::links::extract_urls(body).first().is_some_and(|u| gryt_core::add_server::posted_invite(u).is_some())
}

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

// The colour most of the picture has. Greys count for little, so a dark edge doesn't win over the logo.
fn common_colour(pixels: impl Iterator<Item = [u8; 4]>) -> Option<u32> {
    let mut bins: HashMap<[u8; 3], (f32, [f32; 3])> = HashMap::new();
    for [r, g, b, a] in pixels.filter(|p| p[3] > 127) {
        let (hi, lo) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
        let weight = 0.05 + (hi - lo) / 255.0;
        let bin = bins.entry([r >> 5, g >> 5, b >> 5]).or_default();
        bin.0 += weight * a as f32;
        for (sum, c) in bin.1.iter_mut().zip([r, g, b]) {
            *sum += weight * a as f32 * c as f32;
        }
    }
    let (total, sums) = bins.into_values().max_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(sums.iter().fold(0, |rgb, c| rgb << 8 | (c / total).round() as u32))
}

fn colour_of(image: &gpui::Image) -> Option<u32> {
    if image.format == gpui::ImageFormat::Svg {
        let svg = String::from_utf8_lossy(&image.bytes);
        let hex = |s: &str| s.get(..6).and_then(|h| u32::from_str_radix(h, 16).ok());
        return common_colour(svg.split('#').skip(1).filter_map(hex).map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]));
    }
    let picture = image::load_from_memory(&image.bytes).ok()?.thumbnail(48, 48).into_rgba8();
    common_colour(picture.pixels().map(|p| p.0))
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
    let gone = held.as_ref().and_then(|h| if let Sent::Gone(g) = h.sent { Some(g) } else { None }).filter(|_| !member);
    let loading = held.as_ref().is_some_and(|h| h.lookup == Lookup::Loading);
    let sent_name = held.as_ref().and_then(|h| if let Sent::Valid { server_name, .. } = &h.sent { server_name.clone() } else { None });
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).or(sent_name).unwrap_or_else(|| host.to_string());
    let (strip, face) = art(info.as_ref(), host, &name, gone.is_some(), 120.0);

    let line = match &held {
        _ if member => id::ALREADY_IN.into(),
        _ if mine => id::YOUR_INVITE.into(),
        Some(Held { sent: Sent::Valid { inviter: Some(who), .. }, .. }) => id::who_invited(who),
        Some(Held { lookup: Lookup::Error(why), .. }) => why.clone(),
        Some(_) => id::INVITED.into(),
        None => id::NEVER_SEEN.into(),
    };
    let expires = held.as_ref().and_then(|h| if let Sent::Valid { expires_at_ms: Some(at), .. } = h.sent { Some(at) } else { None }).filter(|_| !member);
    let fact = |icon: &'static str, s: String| div().flex().items_center().gap_1().child(icons::icon(icon, 14.0, t::MUTED)).child(s);
    let facts: Vec<_> = info
        .as_ref()
        .filter(|_| gone.is_none() && !member)
        .and_then(|i| i.members.clone())
        .map(|m| fact(icons::USERS_THREE_FILL, id::members_line(&m)))
        .into_iter()
        .chain(expires.map(|at| fact(icons::CLOCK_FILL, id::expires_line(Some(at), crate::now_ms()))))
        .collect();

    let key = format!("{ix}:{n}:{url}");
    let copied = COPIED.lock().expect("copied").as_ref().is_some_and(|(k, at)| *k == key && crate::now_ms() - at < COPIED_MS);
    let nth = (ix * 8 + n) as u64;
    let copy_button = {
        let url = url.to_string();
        ui::button(("invite-copy", nth), ui::Tone::Neutral, ui::Size::Medium)
            .gap_2()
            .when(mine && !member, |d| d.flex_1())
            .child(icons::icon(icons::COPY_FILL, 16.0, t::TEXT))
            .child(ui::lift(if copied { "Copied" } else { "Copy link" }))
            .on_release(cx.listener(move |_, _, _, cx| copy(key.clone(), url.clone(), cx)))
    };
    let main = |label: &'static str, tone| ui::button(("invite-main", nth), tone, ui::Size::Medium).flex_1().child(ui::lift(label));
    let (at, with) = (host.to_string(), code.to_string());
    let main_button = if member {
        Some(main(id::GO_TO, ui::Tone::Primary).on_release(cx.listener(move |this, _, _, cx| {
            this.go_to_host(&at);
            cx.notify();
        })))
    } else if mine {
        None
    } else if held.is_none() || info.is_none() {
        Some(main(id::OPEN_INVITE, ui::Tone::Primary).on_release(cx.listener(move |this, _, window, cx| {
            this.offer_invite(&at, &with, false, false, false, window, cx);
            cx.notify();
        })))
    } else {
        Some(main(id::ACCEPT, ui::Tone::Primary).on_release(cx.listener(move |this, _, window, cx| {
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
                .children(info.as_ref().filter(|_| gone.is_none()).and_then(|i| i.description.clone()).map(|d| div().text_size(px(t::TEXT_SM)).child(d)))
                .when(!facts.is_empty(), |d| d.child(div().flex().flex_wrap().gap_x_4().gap_y_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).children(facts)))
                .when(gone.is_none(), |d| d.child(div().mt_1().flex().gap_2().children(main_button).child(copy_button))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_takes_the_logo_colour_over_a_dark_edge() {
        let dark = std::iter::repeat_n([20, 18, 24, 255], 60);
        let purple = std::iter::repeat_n([140, 60, 250, 255], 40);
        assert_eq!(common_colour(dark.chain(purple)), Some(0x8c3cfa));
        assert_eq!(common_colour(std::iter::repeat_n([80, 80, 80, 255], 4)), Some(0x505050));
        assert_eq!(common_colour(std::iter::repeat_n([255, 0, 0, 0], 4)), None);
    }

    #[test]
    fn only_gryts_own_page_makes_a_card() {
        assert!(only("https://gryt.chat/invite?host=a.gryt.host&code=x"));
        assert!(!only("come here https://gryt.chat/invite?host=a.gryt.host&code=x"));
        assert!(!only("https://evil.example/invite?host=a.gryt.host&code=x"));
        assert!(!only("https://gryt.chat/invite"));
    }
}
