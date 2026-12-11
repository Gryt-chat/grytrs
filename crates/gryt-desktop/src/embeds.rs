use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::embeds::Provider;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, images, Client, Shared};

fn trusted() -> &'static Mutex<HashSet<String>> {
    static TRUSTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    TRUSTED.get_or_init(|| {
        let default: Vec<serde_json::Value> = gryt_core::embeds::DEFAULT_TRUSTED.iter().map(|h| (*h).into()).collect();
        let stored = crate::user_store_file::read().get(TRUSTED_KEY, default.into());
        Mutex::new(stored.as_array().into_iter().flatten().filter_map(|h| h.as_str().map(str::to_string)).collect())
    })
}

const TRUSTED_KEY: &str = "trustedEmbedHosts";

fn save_trusted(list: &HashSet<String>) {
    let mut sorted: Vec<&String> = list.iter().collect();
    sorted.sort();
    crate::user_store_file::set(TRUSTED_KEY, serde_json::json!(sorted));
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
    if list.insert(host.to_string()) {
        save_trusted(&list);
    }
}

pub fn trusted_list() -> Vec<String> {
    let mut list: Vec<String> = trusted().lock().expect("trusted hosts").iter().cloned().collect();
    list.sort();
    list
}

pub fn forget(host: &str) {
    let mut list = trusted().lock().expect("trusted hosts");
    if list.remove(host) {
        save_trusted(&list);
    }
}

pub fn is_trusted(host: &str) -> bool {
    trusted().lock().expect("trusted hosts").contains(host)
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
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").dismissing_embed = Some(key.clone());
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn player(n: usize, key: &str, url: &str, provider: &Provider, own: bool, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let data = crate::previews::cache().get(&view.http_base(), &view.token, url);
    let picture = data
        .as_ref()
        .and_then(|d| {
            d.image_id
                .as_deref()
                .and_then(|id| view.preview_image_url(id))
                .or_else(|| d.image.clone().filter(|_| own || asked(view, url, provider)))
        })
        .and_then(|src| images::cache().get(&src));
    let title = data.and_then(|d| d.title.clone()).unwrap_or_else(|| provider.name.clone());
    let tall = if provider.host.contains("spotify") || provider.host.contains("soundcloud") { 152.0 } else { 236.0 };
    let live = crate::webview::player(url).filter(|_| crate::webview::supported());
    let (width, tall) = live.as_ref().map_or((420.0, tall), |p| {
        let (w, h) = crate::webview::size(key, p);
        (w as f32, h as f32)
    });
    let frame = live.clone().filter(|_| crate::webview::playing(key));
    let open = url.to_string();
    let start = key.to_string();
    let frame_key = key.to_string();
    let plays_here = live.is_some();
    if let Some(src) = frame {
        return container()
            .id(("embed-player", n as u64))
            .w(px(width))
            .max_w_full()
            .h(px(tall))
            .bg(rgb(t::NEUTRAL_3))
            .children(picture.map(|image| gpui::img(image).size_full().object_fit(gpui::ObjectFit::Cover)))
            .child(div().absolute().inset_0().child(crate::webview::frame(frame_key, src)))
            .into_any_element();
    }
    let subtitle = if plays_here { provider.name.clone() } else { format!("{} \u{b7} Opens in your browser", provider.name) };
    container()
        .id(("embed-player", n as u64))
        .cursor_pointer()
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .child(
            div()
                .relative()
                .w(px(width))
                .max_w_full()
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
                        .child(crate::ui::lift(subtitle)),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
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

fn container() -> gpui::Div {
    div()
        .relative()
        .max_w(px(420.0))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
}

pub fn image(n: usize, url: &str, cx: &mut Context<Client>) -> AnyElement {
    let picture = images::cache().get(url);
    let open = url.to_string();
    container()
        .child(
            div()
                .id(("embed-image", n as u64))
                .w_full()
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
        .into_any_element()
}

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
