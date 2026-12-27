use std::sync::{Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::embeds::Provider;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, images, Client, Shared};

fn trusted() -> &'static Mutex<Vec<String>> {
    static TRUSTED: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    TRUSTED.get_or_init(|| {
        let default: Vec<serde_json::Value> = gryt_core::embeds::DEFAULT_TRUSTED.iter().map(|h| (*h).into()).collect();
        let stored = crate::user_store_file::read().get(TRUSTED_KEY, default.into());
        Mutex::new(stored.as_array().into_iter().flatten().filter_map(|h| h.as_str().map(str::to_string)).collect())
    })
}

const TRUSTED_KEY: &str = "trustedEmbedHosts";

fn save_trusted(list: &[String]) {
    crate::user_store_file::set(TRUSTED_KEY, serde_json::json!(list));
}

const DISMISSED_KEY: &str = "gryt:dismissed-embeds";

fn dismissed() -> &'static Mutex<Vec<String>> {
    static DISMISSED: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    DISMISSED.get_or_init(|| {
        let saved = crate::local_store::get_item(DISMISSED_KEY).and_then(|t| serde_json::from_str(&t).ok());
        Mutex::new(saved.unwrap_or_default())
    })
}

fn save_dismissed(list: &[String]) {
    if let Ok(text) = serde_json::to_string(list) {
        crate::local_store::set_item(DISMISSED_KEY, text);
    }
}

pub fn is_dismissed(message_id: &str, url: &str) -> bool {
    dismissed().lock().expect("dismissed embeds").contains(&gryt_core::embeds::dismissal_key(message_id, url))
}

pub fn dismiss_embed(message_id: &str, url: &str) {
    let mut list = dismissed().lock().expect("dismissed embeds");
    gryt_core::embeds::dismiss(&mut list, message_id, url);
    save_dismissed(&list);
}

pub fn clear_dismissed_for(message_id: &str) {
    let mut list = dismissed().lock().expect("dismissed embeds");
    if gryt_core::embeds::clear_dismissed(&mut list, message_id) {
        save_dismissed(&list);
    }
}

pub fn trust(host: &str) {
    let mut list = trusted().lock().expect("trusted hosts");
    if !list.iter().any(|h| h == host) {
        list.push(host.to_string());
        save_trusted(&list);
    }
}

pub fn trusted_list() -> Vec<String> {
    trusted().lock().expect("trusted hosts").clone()
}

pub fn forget(host: &str) {
    let mut list = trusted().lock().expect("trusted hosts");
    let before = list.len();
    list.retain(|h| h != host);
    if list.len() != before {
        save_trusted(&list);
    }
}

pub fn is_trusted(host: &str) -> bool {
    trusted().lock().expect("trusted hosts").iter().any(|h| h == host)
}

// The server picks this URL, so plain http (a LAN or localhost address) is never fetched.
pub fn direct_picture(image: &Option<String>) -> Option<String> {
    image.clone().filter(|i| i.trim().to_ascii_lowercase().starts_with("https://"))
}

pub fn remote_images_ok(url: &str) -> bool {
    crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS) || is_trusted(&gryt_core::embeds::authority(url))
}

pub fn asked(view: &Shared, url: &str, provider: &Provider) -> bool {
    crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS) || view.loaded_embeds.contains(url) || is_trusted(&provider.host)
}

pub const EMBED_GROUP: &str = "link-embed";

pub fn dismiss(n: usize, message_id: &str, url: &str, cx: &mut Context<Client>) -> AnyElement {
    let key = (message_id.to_string(), url.to_string());
    div()
        .id(("embed-dismiss", n as u64))
        .absolute()
        .top(px(6.0))
        .right(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded(px(t::radius_md()))
        .bg(rgba(0x0000008c))
        .cursor_pointer()
        .occlude()
        .opacity(0.0)
        .group_hover(EMBED_GROUP, |d| d.opacity(1.0))
        .hover(|d| d.bg(rgba(0x000000cc)))
        .child(icons::icon(icons::X_BOLD, 14.0, 0xffffff))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").dismissing_embed = Some(key.clone());
                cx.notify();
            }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn player(n: usize, key: &str, url: &str, provider: &Provider, own: bool, tail: bool, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    if let Some(gryt_core::embeds::Twitch::Channel(login)) = gryt_core::embeds::twitch(url).filter(|_| !crate::theme::cupertino()) {
        return twitch_card(n, key, url, &login, provider, own, view, cx);
    }
    let data = crate::previews::cache().get(&view.http_base(), &view.token, url);
    let src = data.as_ref().and_then(|d| {
        d.image_id
            .as_deref()
            .and_then(|id| view.preview_image_url(id))
            .or_else(|| direct_picture(&d.image).filter(|_| own || asked(view, url, provider)))
    });
    let picture = src.as_deref().and_then(|src| images::cache().get(src));
    let palette = data.as_ref().map(|d| d.image_palette.clone()).unwrap_or_default();
    let sized = data.as_ref().and_then(|d| d.image_width.zip(d.image_height)).filter(|&(w, h)| w > 0 && h > 0);
    let contain = sized.is_some_and(|(w, h)| (w as f32) < h as f32 * 1.3);
    let fit = move || if contain { gpui::ObjectFit::Contain } else { gpui::ObjectFit::Cover };
    let title = data.and_then(|d| d.title.clone()).unwrap_or_else(|| provider.name.clone());
    let large = crate::chat::large(view);
    let tall = if provider.host.contains("spotify") || provider.host.contains("soundcloud") { 152.0 } else { (max_width(large) * 9.0 / 16.0).round() };
    let live = crate::webview::player(url, large).filter(|_| crate::webview::supported());
    let (width, tall) = live.as_ref().map_or((max_width(large), tall), |p| {
        let (w, h) = crate::webview::size(key, p);
        ((w.min(p.width)) as f32, h as f32)
    });
    let frame = live.clone().filter(|_| crate::webview::playing(key));
    let open = url.to_string();
    let start = key.to_string();
    let frame_key = key.to_string();
    let plays_here = live.is_some();
    if let Some(src) = frame {
        return container(large)
            .id(("embed-player", n as u64))
            .w(px(width))
            .max_w_full()
            .h(px(tall))
            .bg(rgb(t::NEUTRAL_3))
            .children(picture.map(|image| gpui::img(image).absolute().inset_0().size_full().rounded(px(t::radius_md())).object_fit(fit())))
            .child(div().absolute().inset_0().child(crate::webview::frame(frame_key, src, Default::default())))
            .into_any_element();
    }
    if crate::theme::cupertino() {
        let play = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(div().flex().items_center().justify_center().size(px(44.0)).rounded_full().bg(rgba(0x0000008c)).child(icons::icon(icons::PLAY_FILL, 20.0, 0xffffff)));
        let media = div()
            .relative()
            .h(px(crate::chat::imessage::link_media_height(sized.or(Some((16, 9))))))
            .bg(rgb(t::NEUTRAL_3))
            .children(images::revealing(src.as_deref(), picture, &palette, sized.or(Some((16, 9))), |i| i.size_full().rounded_t(px(15.0 * crate::chat::imessage::scale())).object_fit(fit())))
            .child(play);
        return crate::chat::imessage::rich_link(Some(media), Some(title), gryt_core::links::hostname_of(url), own, tail)
            .id(("embed-player", n as u64))
            .cursor_pointer()
            .on_release(cx.listener(move |_, _, _, cx| {
                if plays_here {
                    crate::webview::play(start.clone());
                    cx.notify();
                } else {
                    cx.open_url(&open);
                }
            }))
            .into_any_element();
    }
    let subtitle = format!("{} \u{b7} Opens in your browser", provider.name);
    let overlay_title = plays_here.then(|| title.clone());
    let r = if plays_here { px(t::radius_md()) } else { t::inner(t::radius_md()) };
    container(large)
        .id(("embed-player", n as u64))
        .cursor_pointer()
        .bg(rgb(t::NEUTRAL_2))
        .when(!plays_here, |d| d.border_1().border_color(rgb(t::NEUTRAL_5)))
        .child(
            div()
                .relative()
                .w(px(width))
                .max_w_full()
                .h(px(tall))
                .bg(rgb(t::NEUTRAL_3))
                .rounded_t(r)
                .when(plays_here, |d| d.rounded_b(r))
                .overflow_hidden()
                .children(images::revealing(src.as_deref(), picture, &palette, sized.or(Some((16, 9))), |i| {
                    i.absolute().inset_0().size_full().rounded_t(r).when(plays_here, |d| d.rounded_b(r)).object_fit(fit())
                }))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(48.0))
                                .rounded_full()
                                .bg(rgba(0x000000a6))
                                .child(icons::icon(icons::PLAY_FILL, 22.0, 0xffffff)),
                        ),
                )
                // Gryt shows the provider's own player here, which puts the title over the top of the picture.
                .children(overlay_title.map(|title| {
                    let fade = gpui::linear_gradient(180.0, gpui::linear_color_stop(rgba(0x000000a6), 0.0), gpui::linear_color_stop(rgba(0x00000000), 1.0));
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .px(px(14.0))
                        .pt(px(12.0))
                        .pb(px(24.0))
                        .rounded_t(r)
                        .bg(fade)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .font_family(t::font_body_semibold())
                        .text_color(rgb(0xffffff))
                        .truncate()
                        .child(crate::ui::lift(title))
                })),
        )
        .when(!plays_here, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(14.0))
                    .py(px(10.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_family(t::font_body_semibold())
                            .text_color(rgb(t::NEUTRAL_12))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(crate::ui::lift(title)),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(t::NEUTRAL_11))
                            .child(crate::ui::lift(subtitle)),
                    ),
            )
        })
        .on_release(
            cx.listener(move |_, _, _, cx| {
                if plays_here {
                    crate::webview::play(start.clone());
                    cx.notify();
                } else {
                    cx.open_url(&open);
                }
            }),
        )
        .into_any_element()
}

const LIVE_RED: u32 = 0xeb0400;
const STRIP_MAX: f32 = 180.0;

fn tag(text: &'static str) -> gpui::Div {
    div().flex_none().px(px(7.0)).rounded(px(4.0)).bg(rgb(t::NEUTRAL_4)).text_size(px(11.5)).line_height(px(18.0)).text_color(rgb(t::NEUTRAL_11)).child(text)
}

fn pill(text: String, bg: gpui::Rgba) -> gpui::Div {
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_size(px(11.5))
        .line_height(px(16.0))
        .font_family(t::font_body_semibold())
        .text_color(rgb(0xffffff))
        .child(text)
}

fn one_line(text: String, size: f32, colour: u32) -> gpui::Div {
    div().text_size(px(size)).text_color(rgb(colour)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(crate::ui::lift(text))
}

struct Stream {
    name: String,
    live: bool,
    missing: bool,
    title: Option<String>,
    game: Option<String>,
    viewers: Option<String>,
    uptime: Option<String>,
    bio: Option<String>,
    colour: Option<u32>,
    offline: Option<String>,
    avatar: Option<String>,
    banner: Option<String>,
    thumb: Option<String>,
}

fn capitalised(s: String) -> Option<String> {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect())
}

fn stream_of(login: &str, data: Option<&gryt_core::links::Preview>, ok: bool, view: &Shared) -> Stream {
    use gryt_core::embeds::{compact_count, twitch_last_streamed, twitch_uptime};
    let served = |id: Option<&str>| id.and_then(|id| view.preview_image_url(id));
    let now = crate::now_ms();
    if let Some(info) = data.and_then(|d| d.twitch.as_ref()) {
        let followers = info.followers.map(|f| format!("{} {}", compact_count(f), if f == 1 { "follower" } else { "followers" }));
        let last = twitch_last_streamed(info.last_game.as_deref(), info.last_streamed_at.as_deref(), now);
        return Stream {
            name: Some(info.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| login.to_string()),
            live: info.live,
            missing: info.missing,
            title: info.title.clone(),
            game: info.game.clone(),
            viewers: info.viewers.map(compact_count),
            uptime: info.started_at.as_deref().and_then(|at| twitch_uptime(at, now)),
            bio: info.bio.clone(),
            colour: info.colour.as_deref().and_then(|c| u32::from_str_radix(c, 16).ok()),
            offline: capitalised([followers, last].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")),
            avatar: served(info.avatar_id.as_deref()),
            banner: served(info.banner_id.as_deref()),
            thumb: served(info.thumbnail_id.as_deref()),
        };
    }
    let channel = gryt_core::embeds::twitch_channel(login, data.and_then(|d| d.title.as_deref()), data.and_then(|d| d.description.as_deref()));
    let direct = data.and_then(|d| direct_picture(&d.image)).filter(|_| ok);
    Stream {
        live: channel.live,
        missing: false,
        title: channel.line.clone().filter(|_| channel.live),
        bio: channel.line.clone().filter(|_| !channel.live),
        game: channel.game,
        viewers: channel.viewers,
        uptime: None,
        colour: None,
        offline: None,
        avatar: served(data.and_then(|d| d.image_id.as_deref())).or(direct),
        banner: None,
        thumb: gryt_core::embeds::twitch_live_thumbnail(login).filter(|_| channel.live && ok),
        name: channel.name,
    }
}

#[allow(clippy::too_many_arguments)]
fn twitch_card(n: usize, key: &str, url: &str, login: &str, provider: &Provider, own: bool, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let data = crate::previews::cache().get(&view.http_base(), &view.token, url);
    let large = crate::chat::large(view);
    if data.is_none() && !view.token.is_empty() && !crate::previews::cache().refused(&view.http_base(), url) {
        return twitch_loading(n, max_width(large), large);
    }
    let ok = own || asked(view, url, provider);
    let s = stream_of(login, data.as_ref(), ok, view);
    let picture = |src: &Option<String>| src.as_deref().and_then(|src| images::cache().get(src));
    let avatar = picture(&s.avatar);
    let face = |side: f32| crate::ui::avatar_for(&s.name, None, avatar.clone(), side);
    let width = max_width(large);
    let player = crate::webview::player(url, large).filter(|_| crate::webview::supported());
    let playing = player.clone().filter(|_| crate::webview::playing(key));
    let plays_here = player.is_some() && s.live;
    let name = div().min_w(px(0.0)).text_size(px(14.0)).font_family(t::font_body_semibold()).text_color(rgb(t::NEUTRAL_12)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(crate::ui::lift(s.name.clone()));
    let body = if s.missing {
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .p(px(12.0))
            .child(div().flex_none().child(face(40.0)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.0))
                    .child(div().flex().items_center().gap(px(6.0)).min_w(px(0.0)).child(name).child(tag("Not found")))
                    .child(one_line("There's no Twitch channel with this name.".into(), 12.0, t::NEUTRAL_11).mt(px(2.0))),
            )
    } else if s.live || playing.is_some() {
        let r = t::inner(t::radius_md());
        let mut media = div().relative().w_full().h(px((width * 9.0 / 16.0).round())).bg(rgb(t::NEUTRAL_4)).rounded_t(r).overflow_hidden();
        if let Some(src) = playing.clone() {
            let backdrop = crate::webview::Backdrop { image: s.thumb.clone(), cover: true, square_bottom: true };
            media = media.child(div().absolute().inset_0().child(crate::webview::frame(key.to_string(), src, backdrop)));
        } else {
            let watching = s.viewers.clone().map(|v| format!("{v} watching"));
            media = media
                .children(images::revealing(s.thumb.as_deref(), picture(&s.thumb), &[], Some((16, 9)), |i| i.absolute().inset_0().size_full().rounded_t(r).object_fit(gpui::ObjectFit::Cover)))
                .child(div().absolute().top(px(8.0)).left(px(8.0)).flex().gap(px(6.0)).child(pill("LIVE".into(), rgb(LIVE_RED))).children(watching.map(|w| pill(w, rgba(0x111318b8)))))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().flex().items_center().justify_center().size(px(48.0)).rounded_full().bg(rgba(0x111318b8)).child(icons::icon(icons::PLAY_FILL, 22.0, 0xffffff))),
                );
        }
        let pace = if playing.is_some() { s.viewers.clone().map(|v| format!("{v} watching")) } else { s.uptime.clone() };
        let meta = [s.game.clone(), pace].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
        div().flex().flex_col().child(media).child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .pt(px(10.0))
                .pb(px(12.0))
                .child(div().flex_none().child(face(40.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(name)
                        .children(s.title.clone().map(|l| one_line(l, 13.0, t::NEUTRAL_12).mt(px(2.0))))
                        .when(!meta.is_empty(), |d| d.child(one_line(meta, 12.0, t::NEUTRAL_11).mt(px(2.0)))),
                ),
        )
    } else {
        let has_strip = s.banner.is_some() || s.colour.is_some();
        let r = t::inner(t::radius_md());
        let strip = div()
            .relative()
            .w_full()
            .h(px((width * 2.0 / 5.0).round().min(STRIP_MAX)))
            .bg(rgb(s.colour.unwrap_or(t::NEUTRAL_4)))
            .rounded_t(r)
            .overflow_hidden()
            .children(images::revealing(s.banner.as_deref(), picture(&s.banner), &[], Some((5, 2)), |i| i.absolute().inset_0().size_full().rounded_t(r).object_fit(gpui::ObjectFit::Cover)));
        div().flex().flex_col().when(has_strip, |d| d.child(strip)).child(
            div()
                .px(px(12.0))
                .pb(px(12.0))
                .when(!has_strip, |d| d.pt(px(12.0)))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(10.0))
                        .when(has_strip, |d| d.mt(px(-22.0)))
                        .child(div().flex_none().p(px(3.0)).rounded_full().bg(rgb(t::NEUTRAL_2)).child(face(if has_strip { 52.0 } else { 44.0 })))
                        .child(div().flex().items_center().gap(px(6.0)).min_w(px(0.0)).pb(px(4.0)).child(name).child(tag("Offline"))),
                )
                .children(s.bio.clone().map(|b| div().mt(px(8.0)).text_size(px(13.0)).line_height(px(18.0)).text_color(rgb(t::NEUTRAL_12)).line_clamp(2).child(crate::ui::lift(b))))
                .children(s.offline.clone().map(|m| one_line(m, 12.0, t::NEUTRAL_11).mt(px(6.0)))),
        )
    };
    let open = url.to_string();
    let start = key.to_string();
    container(large)
        .id(("embed-player", n as u64))
        .w(px(width))
        .max_w_full()
        .when(playing.is_none(), |d| d.cursor_pointer())
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .hover(|d| d.border_color(rgb(t::NEUTRAL_7)))
        .child(body)
        .on_release(cx.listener(move |_, _, _, cx| {
            if plays_here {
                crate::webview::play(start.clone());
                cx.notify();
            } else {
                cx.open_url(&open);
            }
        }))
        .into_any_element()
}

fn twitch_loading(n: usize, width: f32, large: bool) -> AnyElement {
    use gpui::{linear_color_stop as stop, linear_gradient as ramp, AnimationExt};
    let shape = rgb(t::NEUTRAL_4);
    let bar = |w: f32, h: f32| div().w(gpui::relative(w)).h(px(h)).rounded(px(t::radius_sm())).bg(shape);
    let (clear, lit) = (rgba(0xffffff00), rgba(0xffffff1f));
    let sweep = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w_full()
        .flex()
        .child(div().h_full().w(gpui::relative(0.5)).bg(ramp(90.0, stop(clear, 0.0), stop(lit, 1.0))))
        .child(div().h_full().w(gpui::relative(0.5)).bg(ramp(90.0, stop(lit, 0.0), stop(clear, 1.0))))
        .with_animation(
            ("twitch-loading-sweep", n as u64),
            gpui::Animation::new(std::time::Duration::from_millis(1600)).repeat().with_easing(|x| t::cubic_bezier(0.42, 0.0, 0.58, 1.0, x)),
            |d, v| d.left(gpui::relative(2.0 * v - 1.0)),
        );
    container(large)
        .id(("twitch-loading", n as u64))
        .w(px(width))
        .max_w_full()
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .child(div().w_full().h(px((width * 2.0 / 5.0).round().min(STRIP_MAX))).bg(shape))
        .child(
            div()
                .px(px(12.0))
                .pb(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(10.0))
                        .mt(px(-22.0))
                        .child(div().flex_none().p(px(3.0)).rounded_full().bg(rgb(t::NEUTRAL_2)).child(div().size(px(52.0)).rounded_full().bg(shape)))
                        .child(div().flex_1().pb(px(8.0)).child(bar(0.35, 14.0))),
                )
                .child(div().mt(px(10.0)).flex().flex_col().gap(px(6.0)).child(bar(0.9, 12.0)).child(bar(0.6, 12.0))),
        )
        .when(!gryt_core::spring::reduced(), |d| d.child(sweep))
        .into_any_element()
}

pub fn max_width(large: bool) -> f32 {
    if large { gryt_core::embeds::LARGE_WIDTH as f32 } else { 420.0 }
}

fn container(large: bool) -> gpui::Div {
    div()
        .relative()
        .max_w(px(max_width(large)))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
}

pub fn image(n: usize, url: &str, large: bool, cx: &mut Context<Client>) -> AnyElement {
    let picture = images::cache().get(url);
    let open = url.to_string();
    let tallest = if large { 500.0 } else { 350.0 };
    container(large)
        .child(
            div()
                .id(("embed-image", n as u64))
                .w_full()
                .max_h(px(tallest))
                .when(picture.is_none(), |d| d.h(px(160.0)))
                .bg(rgb(t::NEUTRAL_3))
                .rounded(px(t::radius_md()))
                .cursor_pointer()
                .overflow_hidden()
                .children(picture.map(|image| {
                    gpui::img(image)
                        .w_full()
                        .max_h(px(tallest))
                        .rounded(px(t::radius_md()))
                        .object_fit(gpui::ObjectFit::Cover)
                }))
                .on_release(
                    cx.listener(move |_, _, _, cx| cx.open_url(&open)),
                ),
        )
        .into_any_element()
}

pub fn consent(n: usize, url: &str, provider: &Provider, large: bool, cx: &mut Context<Client>) -> AnyElement {
    let load = url.to_string();
    let host = provider.host.clone();
    let trusting = provider.host.clone();
    container(large)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(14.0))
                .py(px(12.0))
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .bg(rgb(t::NEUTRAL_2))
                .child(
                    div()
                        .flex_none()
                        .child(icons::icon(icons::PLAY_FILL, 20.0, t::NEUTRAL_11)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_family(t::font_body_semibold())
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(t::TEXT))
                                .child(provider.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgb(t::NEUTRAL_11))
                                .child(format!(
                                    "Loads from {}, which can see that you opened it.",
                                    provider.host
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            ui::button(("embed-load", n as u64), Tone::Neutral, Size::Small)
                                .child(crate::ui::lift("Load"))
                                .on_release(
                                    cx.listener(move |this, _, _, cx| {
                                        this.shared
                                            .lock()
                                            .expect("ui state")
                                            .loaded_embeds
                                            .insert(load.clone());
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            ui::button(("embed-trust", n as u64), Tone::Ghost, Size::Small)
                                .child(format!("Always load from {host}"))
                                .on_release(
                                    cx.listener(move |_, _, _, cx| {
                                        trust(&trusting);
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

pub fn dismiss_dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (message_id, url) = view.dismissing_embed.clone()?;
    let weak = cx.entity().downgrade();
    crate::confirm_dialog::on_escape(move |_, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.shared.lock().expect("ui state").dismissing_embed = None;
            cx.notify();
        });
    });
    let card = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(400.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(crate::ui::glass)
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(t::TEXT_LG))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child("Remove embed?"),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .line_height(px(24.0))
                .text_color(rgb(t::MUTED))
                .child("This hides the embed for you. Edit the message to bring it back."),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(
                    ui::button("embed-keep", Tone::Neutral, Size::Small)
                        .child(crate::ui::lift("Cancel"))
                        .on_release(
                            cx.listener(|this, _, _, cx| {
                                this.shared.lock().expect("ui state").dismissing_embed = None;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("embed-remove", Tone::Danger, Size::Small)
                        .child(crate::ui::lift("Remove"))
                        .on_release(
                            cx.listener(move |this, _, _, cx| {
                                dismiss_embed(&message_id, &url);
                                this.shared.lock().expect("ui state").dismissing_embed = None;
                                cx.notify();
                            }),
                        ),
                ),
        );

    Some(
        crate::ui::scrim("embed-dismiss-confirm")
            .child(card)
            .into_any_element(),
    )
}
