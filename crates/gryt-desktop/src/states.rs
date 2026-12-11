use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, ui, Client, Shared};

const REFUSALS: [&str; 4] = [
    "identity_tier_refused",
    "join_refused",
    "banned",
    "membership_required",
];

fn sign_in_heading(error: &str) -> Option<&'static str> {
    match error {
        "session_expired" => Some("Your session has expired"),
        "session_ended" => Some("Your session was ended"),
        _ => None,
    }
}

fn card() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .max_w(px(380.0))
        .px_8()
        .py_10()
        .rounded(px(t::radius_xl()))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .shadow_sm()
}

fn well(glyph: &'static str, size: f32, colour: u32, tint: u32) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(56.0))
        .rounded(px(t::radius_lg()))
        .bg(rgba(tint))
        .child(icons::icon(glyph, size, colour))
        .into_any_element()
}

fn heading(text: String) -> AnyElement {
    div()
        .text_size(px(t::TEXT_LG))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(text)
        .into_any_element()
}

fn body(text: String) -> AnyElement {
    div()
        .text_size(px(t::TEXT_SM))
        .line_height(px(t::TEXT_SM * 1.5))
        .text_color(rgb(t::MUTED))
        .child(text)
        .into_any_element()
}

fn centred(inner: gpui::Div) -> AnyElement {
    div()
        .flex()
        .size_full()
        .items_center()
        .justify_center()
        .p_4()
        .child(inner)
        .into_any_element()
}

fn retry(cx: &mut Context<Client>) -> crate::fade::Fade {
    ui::button("state-retry", ui::Tone::Primary, ui::Size::Small)
        .mt_1()
        .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, t::ON_ACCENT))
        .child(crate::ui::lift("Retry"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.reconnect();
                cx.notify();
            }),
        )
}

pub const LOADING_TIMEOUT_MS: i64 = 10_000;

fn timed_out(cx: &mut Context<Client>) -> gpui::Div {
    card()
        .child(well(icons::CLOCK_FILL, 26.0, t::WARNING_9, (t::WARNING_9 << 8) | 0x12))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(heading("Taking longer than expected".into()))
                .child(body("The server is taking a while to respond. This could be due to network conditions or the server being under load.".into())),
        )
        .child(
            ui::button("state-retry", ui::Tone::Primary, ui::Size::Small)
                .mt_1()
                .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, t::ON_ACCENT))
                .child(crate::ui::lift("Retry"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        let _ = this.commands.send(gryt_core::session::Command::Rejoin);
                        cx.notify();
                    }),
                ),
        )
}

pub fn pane(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.panel == crate::Panel::Messages {
        return None;
    }
    if !view.failed {
        if view.server.is_empty() && view.loading_since > 0 && crate::now_ms() - view.loading_since >= LOADING_TIMEOUT_MS {
            return Some(centred(timed_out(cx)));
        }
        if view.server.is_empty() {
            return Some(
                div()
                    .flex()
                    .size_full()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .w(px(200.0))
                            .child(crate::skeletons::server_details()),
                    )
                    .into_any_element(),
            );
        }
        return crate::plan_mode::paused(view, cx);
    }
    let error = view.failure.clone().unwrap_or_default();
    let message = view.failure_message.clone();

    if let Some(title) = sign_in_heading(&error) {
        let mut inner = card()
            .child(well(icons::CLOCK_FILL, 26.0, t::WARNING_9, (t::WARNING_9 << 8) | 0x12))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(heading(title.to_string()))
                    .child(body(message.unwrap_or_else(|| {
                        "Sign in again to reconnect to this server.".into()
                    }))),
            );
        if error == "session_ended" {
            inner = inner.child(
                ui::button("state-resume", ui::Tone::Primary, ui::Size::Small)
                    .mt_1()
                    .child(crate::ui::lift("Use this server here again"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.resume_here();
                            cx.notify();
                        }),
                    ),
            );
        }
        return Some(centred(inner));
    }

    if error.is_empty() {
        return Some(unreachable(view, cx));
    }

    let was_refused = REFUSALS.contains(&error.as_str());
    let text = if error == "rate_limited" {
        "You're being rate limited. Please wait a moment and try again.".to_string()
    } else {
        message.unwrap_or_else(|| "An error occurred while loading server details.".into())
    };
    let mut body_card = card()
        .child(well(
            icons::WARNING_CIRCLE_FILL,
            28.0,
            t::DANGER_9,
            0xe5484d12,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(heading(
                    if was_refused {
                        "You can't join this server"
                    } else {
                        "Failed to load server"
                    }
                    .to_string(),
                ))
                .child(body(text)),
        );
    if !was_refused {
        body_card = body_card.child(retry(cx));
    }
    Some(centred(body_card))
}

fn unreachable(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let name = if view.server.is_empty() {
        view.host.clone()
    } else {
        view.server.clone()
    };
    if let Some(away) = crate::cloud_away::pane(view, &name, cx) {
        return away;
    }
    let host = view.host.clone();
    div()
        .flex()
        .size_full()
        .min_w(px(0.0))
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(200.0))
                .gap_3()
                .child(
                    ui::surface(false).w_full().child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.0))
                            .child(name.clone())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_size(px(t::TEXT_XS))
                                    .text_color(rgb(t::WARNING_11))
                                    .child(
                                        div()
                                            .flex_none()
                                            .size(px(7.0))
                                            .rounded(px(3.5))
                                            .bg(rgb(t::WARNING_9)),
                                    )
                                    .child("Can\u{2019}t reach it"),
                            ),
                    ),
                )
                .child(
                    div()
                        .mx_3()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(t::TEXT_SM * 1.45))
                        .text_color(rgb(t::MUTED))
                        .child("The channels show up once it answers."),
                ),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .max_w(px(420.0))
                        .pb_10()
                        .text_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(72.0))
                                .rounded(px(36.0))
                                .bg(rgb(t::NEUTRAL_3))
                                .child(icons::icon(icons::PLUGS_FILL, 30.0, t::NEUTRAL_11)),
                        )
                        .child(
                            div()
                                .mt(px(6.0))
                                .text_size(px(t::TEXT_LG))
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(format!("{name} isn\u{2019}t answering")),
                        )
                        .child(body(
                            "It might be down, or this network can\u{2019}t see it.".into(),
                        ))
                        .child(
                            div()
                                .flex()
                                .gap(px(10.0))
                                .mt_2()
                                .child(
                                    ui::button("state-try", ui::Tone::Primary, ui::Size::Small)
                                        .child(icons::icon(
                                            icons::ARROWS_CLOCKWISE_FILL,
                                            16.0,
                                            t::ON_ACCENT,
                                        ))
                                        .child(crate::ui::lift("Try now"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.reconnect();
                                                cx.notify();
                                            }),
                                        ),
                                )
                                .child(
                                    ui::button("state-doctor", ui::Tone::Neutral, ui::Size::Small)
                                        .child(icons::icon(
                                            icons::PULSE_BOLD,
                                            16.0,
                                            t::NEUTRAL_11,
                                        ))
                                        .child(crate::ui::lift("Check the connection"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.run_doctor();
                                                cx.notify();
                                            }),
                                        ),
                                ),
                        )
                        .children((name != host).then(|| {
                            div()
                                .mt_2()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(host.clone())
                        })),
                ),
        )
        .into_any_element()
}
