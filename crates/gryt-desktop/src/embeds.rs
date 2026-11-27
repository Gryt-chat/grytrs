//! `EmbedRenderers`, `EmbedConsent` and the gate in `LinkEmbed` that holds
//! one back until the reader says yes.
//!
//! What is here: `ImageEmbed`, the consent card, and the per-site trust the
//! card's second button writes down.
//!
//! What is not, and why: every other renderer is an `<iframe>`, and GPUI has
//! no web view, so `player` draws its frame with a play button and opens the
//! page in the browser. `VideoEmbed` and `AudioEmbed` need a decoder and an
//! output device, which is the same block as `ChatMediaPlayer`.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::embeds::Provider;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, images, Client, Shared};

/// `trustedEmbedHosts`: sites the reader chose to always load from, on this
/// device. Asked per site, since trusting YouTube is not trusting whatever
/// else gets linked.
///
/// The web client keeps it in the user's settings, which sync. Nothing here
/// syncs yet, so this is the window's own memory and goes with it.
fn trusted() -> &'static Mutex<HashSet<String>> {
    static TRUSTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    TRUSTED.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn trust(host: &str) {
    trusted().lock().expect("trusted hosts").insert(host.to_string());
}

/// `useTrustedEmbedHosts`, sorted so the list doesn't shuffle.
pub fn trusted_list() -> Vec<String> {
    let mut list: Vec<String> = trusted().lock().expect("trusted hosts").iter().cloned().collect();
    list.sort();
    list
}

/// `forgetEmbedHost`.
pub fn forget(host: &str) {
    trusted().lock().expect("trusted hosts").remove(host);
}

pub fn is_trusted(host: &str) -> bool {
    trusted().lock().expect("trusted hosts").contains(host)
}

/// `AskFirst`: nothing to ask about, the reader has said yes to this one, the
/// site is trusted, or the setting is off everywhere.
pub fn asked(view: &Shared, url: &str, provider: &Provider) -> bool {
    crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS) || view.loaded_embeds.contains(url) || is_trusted(&provider.host)
}

/// `DismissButton`: 24px at radius-md in the corner, black at 55%, and only
/// while the container is hovered.
///
/// It is drawn at full opacity here. GPUI has no `:hover` on an ancestor, and
/// a per-container hover state would be one entry per URL per message.
pub fn dismiss(n: usize, url: &str, cx: &mut Context<Client>) -> AnyElement {
    let url = url.to_string();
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
        .hover(|d| d.bg(rgba(0x000000cc)))
        .child(icons::icon(icons::X_BOLD, 14.0, 0xffffff))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").dismissing_embed = Some(url.clone());
                cx.notify();
            }),
        )
        .into_any_element()
}

/// What stands where the iframe player is. GPUI has no web view, so this is the
/// player's frame without the player: the page's picture, a play button and the
/// name, and a click opens the page in the browser. Nothing is loaded from the
/// provider unless the reader would have been asked and said yes, which is why the
/// picture is the server's own copy.
pub fn player(n: usize, url: &str, provider: &Provider, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let data = crate::previews::cache().get(&view.http_base(), &view.token, url);
    let picture = data
        .as_ref()
        .and_then(|d| {
            d.image_id
                .as_deref()
                .and_then(|id| view.preview_image_url(id))
                .or_else(|| d.image.clone().filter(|_| asked(view, url, provider)))
        })
        .and_then(|src| images::cache().get(&src));
    let title = data.and_then(|d| d.title.clone()).unwrap_or_else(|| provider.name.clone());
    let tall = if provider.host.contains("spotify") || provider.host.contains("soundcloud") { 152.0 } else { 236.0 };
    let open = url.to_string();
    container()
        .id(("embed-player", n as u64))
        .cursor_pointer()
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(tall))
                .bg(rgb(t::NEUTRAL_3))
                .overflow_hidden()
                .children(picture.map(|image| gpui::img(image).size_full().object_fit(gpui::ObjectFit::Cover)))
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
                ),
        )
        .child(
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
                        .child(crate::ui::lift(format!("{} \u{b7} Opens in your browser", provider.name))),
                ),
        )
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(&open)))
        .child(dismiss(n, url, cx))
        .into_any_element()
}

/// `.link-embed-container`: 420 wide at most, clipped, radius-md.
///
/// The dismiss button goes on last rather than first, even though the markup
/// has it first: a later child paints over an earlier one in GPUI, and
/// `z-index: 2` is what puts it on top there.
fn container() -> gpui::Div {
    div()
        .relative()
        .max_w(px(420.0))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
}

/// `ImageEmbed`: the picture itself, 350 tall at most, cropped to fill, on
/// `--gryt-neutral-3` until it arrives. Clicking it opens the URL, which is
/// `window.open(url, "_blank")` there.
pub fn image(n: usize, url: &str, cx: &mut Context<Client>) -> AnyElement {
    let picture = images::cache().get(url);
    let open = url.to_string();
    container()
        .child(
            div()
                .id(("embed-image", n as u64))
                .w_full()
                // `max-height: 350px` with `height: auto`. Until the picture
                // is here the box is the neutral-3 the CSS puts behind it, at
                // a height picked so a row of them does not jump.
                .max_h(px(350.0))
                .when(picture.is_none(), |d| d.h(px(160.0)))
                .bg(rgb(t::NEUTRAL_3))
                .rounded(px(t::radius_md()))
                .cursor_pointer()
                .overflow_hidden()
                .children(picture.map(|image| {
                    gpui::img(image)
                        .w_full()
                        .max_h(px(350.0))
                        .object_fit(gpui::ObjectFit::Cover)
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _, _, cx| cx.open_url(&open)),
                ),
        )
        .child(dismiss(n, url, cx))
        .into_any_element()
}

/// `EmbedConsent`. A button rather than a sandbox, and its own comment says
/// why: sandboxing costs full-track Spotify.
pub fn consent(n: usize, url: &str, provider: &Provider, cx: &mut Context<Client>) -> AnyElement {
    let load = url.to_string();
    let host = provider.host.clone();
    let trusting = provider.host.clone();
    container()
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
                                .on_mouse_down(
                                    MouseButton::Left,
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
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_, _, _, cx| {
                                        trust(&trusting);
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        )
        .child(dismiss(n, url, cx))
        .into_any_element()
}

/// The confirmation the dismiss button opens. `width="25rem"` there, which is
/// the one place `ConfirmDialog` narrows from `AlertDialog`'s own 32rem.
pub fn dismiss_dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let url = view.dismissing_embed.clone()?;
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
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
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
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.shared.lock().expect("ui state").dismissing_embed = None;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("embed-remove", Tone::Danger, Size::Small)
                        .child(crate::ui::lift("Remove"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let mut st = this.shared.lock().expect("ui state");
                                st.dismissed_embeds.insert(url.clone());
                                st.dismissing_embed = None;
                                drop(st);
                                cx.notify();
                            }),
                        ),
                ),
        );

    Some(
        div()
            .id("embed-dismiss-confirm")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .child(card)
            .into_any_element(),
    )
}
