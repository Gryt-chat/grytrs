//! `ServerGone.tsx` (`ServerGone`, `ServerAway`) and `CloudWelcome.tsx`.
//! A Gryt Cloud server that doesn't answer says why, from its own address
//! (410) or from the console, in place of "isn't answering". A brand-new one
//! greets its owner once, in place of the empty channel's welcome.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use gryt_core::cloud as cl;

use crate::theme::{rgb, rgba};
use crate::{icons, theme as t, ui, Client, Shared};

/// Per host: asked yet, and what came back.
fn answers() -> &'static Mutex<HashMap<String, Option<cl::Away>>> {
    static A: OnceLock<Mutex<HashMap<String, Option<cl::Away>>>> = OnceLock::new();
    A.get_or_init(Default::default)
}

fn ask(host: &str, server: &str, base: String) {
    let (host, server) = (host.to_string(), server.to_string());
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        let away = rt.block_on(async {
            let gone_on = gryt_core::http::send("GET", &format!("{base}/info"), 16 * 1024, None, None).await.ok().and_then(|r| cl::deleted_on(r.status, &r.body));
            let status = if cl::is_cloud_host(&host) {
                gryt_core::http::send("GET", &cl::status_url(&host), 16 * 1024, None, None)
                    .await
                    .ok()
                    .filter(|r| (200..300).contains(&r.status) || r.status == 404)
                    .and_then(|r| serde_json::from_slice::<cl::Status>(&r.body).ok())
            } else {
                None
            };
            let name = status.as_ref().and_then(|s| s.name.clone()).unwrap_or(server);
            cl::away(&name, status.as_ref(), gone_on.as_deref())
        });
        answers().lock().expect("cloud away").insert(host, away);
        crate::wake();
    });
}

/// In place of `UnreachableServer` when the server's gone, paused or down on Cloud's side.
pub fn pane(view: &Shared, server: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let away = {
        let mut held = answers().lock().expect("cloud away");
        match held.get(&view.host) {
            Some(a) => a.clone(),
            None => {
                held.insert(view.host.clone(), None);
                drop(held);
                ask(&view.host, server, view.http_base());
                None
            }
        }
    }?;
    let host = view.host.clone();
    let leave = |id: &'static str, host: String, cx: &mut Context<Client>| {
        ui::button(id, ui::Tone::Neutral, ui::Size::Medium).child(cl::LEAVE).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.remove_servers(std::slice::from_ref(&host));
                cx.notify();
            }),
        )
    };
    let (glyph, bg, fg, title, text, buttons) = match away {
        cl::Away::Gone { title, line } => (
            icons::XCIRCLE_FILL,
            t::NEUTRAL_4,
            t::NEUTRAL_11,
            title,
            line,
            div().flex().flex_wrap().justify_center().gap(px(10.0)).child(leave("gone-leave", host, cx)).child(
                ui::button("gone-new", ui::Tone::Primary, ui::Size::Medium).child(cl::START_NEW).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        crate::add_server::open(this, window, cx);
                        cx.notify();
                    }),
                ),
            ),
        ),
        cl::Away::Paused { title, text } => (icons::PAUSE_FILL, t::DANGER_3, t::DANGER_11, title, text, div().flex().justify_center().child(leave("away-leave", host, cx))),
        cl::Away::Down { title, text } => (
            icons::WARNING_FILL,
            t::WARNING_3,
            t::WARNING_11,
            title,
            text,
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(10.0))
                .child(ui::button("away-status", ui::Tone::Neutral, ui::Size::Medium).child("Status page").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.open_url(cl::STATUS_PAGE)),
                ))
                .child(ui::button("away-try", ui::Tone::Primary, ui::Size::Medium).child("Try again").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.reconnect();
                        cx.notify();
                    }),
                )),
        ),
    };
    Some(
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .w(px(440.0))
                    .max_w_full()
                    .child(div().flex().items_center().justify_center().size(px(56.0)).rounded(px(16.0)).bg(rgb(bg)).child(icons::icon(glyph, 26.0, fg)))
                    .child(div().text_size(px(24.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_center().child(title))
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(21.0)).text_color(rgb(t::MUTED)).text_center().child(text))
                    .child(buttons.pt(px(6.0))),
            )
            .into_any_element(),
    )
}

fn cheer_owl() -> Arc<gpui::Image> {
    static OWL: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    OWL.get_or_init(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, include_bytes!("../assets/cheer-owl.svg").to_vec()))).clone()
}

/// Hosts greeted this run. The flag is cleared on the first look, as `CloudWelcome` clears it on mount.
fn greeted() -> &'static Mutex<HashSet<String>> {
    static G: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    G.get_or_init(Default::default)
}

fn tile(glyph: &'static str) -> gpui::Div {
    div().flex().flex_none().items_center().justify_center().size(px(36.0)).rounded(px(t::radius_md())).bg(rgba(t::ACCENT_A3)).child(icons::icon(glyph, 18.0, t::ACCENT_11))
}

/// 3.5: the owner's first open of a brand-new Cloud server, in an empty channel.
pub fn welcome(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.role != "owner" {
        return None;
    }
    let key = cl::welcome_key(&view.host);
    let mut seen = greeted().lock().expect("greeted");
    if crate::local_store::get_item(&key).as_deref() == Some("1") {
        crate::local_store::remove_item(&key);
        seen.insert(view.host.clone());
    }
    if !seen.contains(&view.host) {
        return None;
    }
    drop(seen);
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let open_link = view.overview.join == gryt_core::server_overview::JoinPolicy::Open;
    let copied = view.cloud_welcome_copied;
    let url = cl::server_url(&view.host);
    let row = || div().flex().items_center().gap_3().px_4().py_3();
    Some(
        div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .max_w(px(480.0))
            .px_5()
            // shortcut: the owl stands still and there's no confetti; Gryt's hop and burst aren't ported.
            .child(div().flex().justify_center().child(gpui::img(cheer_owl()).size(px(132.0))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().text_size(px(24.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_center().child(cl::WELCOME_TITLE))
                    .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).text_center().child(cl::welcome_line(&server))),
            )
            .child(
                ui::surface(false)
                    .p_0()
                    .flex()
                    .flex_col()
                    .child(
                        row()
                            .child(tile(icons::USERS_THREE_FILL))
                            .child(div().flex_1().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(cl::WELCOME_INVITE))
                            .child(ui::button("welcome-copy", ui::Tone::Primary, ui::Size::Medium).child(if copied { cl::WELCOME_COPIED } else { cl::WELCOME_COPY }).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if open_link {
                                        this.copy_open_link(cx);
                                        this.shared.lock().expect("ui state").cloud_welcome_copied = true;
                                    } else {
                                        this.open_server_settings("invites");
                                        this.load_settings_tab("invites", cx);
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        row()
                            .id("welcome-settings")
                            .cursor_pointer()
                            .border_t_1()
                            .border_color(rgb(t::BORDER))
                            .child(tile(icons::HASH_BOLD))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(cl::WELCOME_SETTINGS))
                                    .child(div().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(cl::WELCOME_SETTINGS_LINE)),
                            )
                            .child(icons::icon(icons::CARET_RIGHT_BOLD, 14.0, t::MUTED))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.open_server_settings("");
                                cx.notify();
                            })),
                    )
                    .child(
                        row()
                            .id("welcome-cloud")
                            .cursor_pointer()
                            .border_t_1()
                            .border_color(rgb(t::BORDER))
                            .child(tile(icons::CLOUD_FILL))
                            .child(div().flex_1().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(gryt_core::cloud::MANAGE))
                            .child(icons::icon(icons::ARROW_SQUARE_OUT_BOLD, 14.0, t::MUTED))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(&url))),
                    ),
            )
            .into_any_element(),
    )
}
