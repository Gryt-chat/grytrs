//! `ServerLoadingStates.tsx` and `UnreachableServer.tsx`: what the pane shows
//! while a server has not answered, or has answered and said no.
//!
//! The card is 380px wide at `--gryt-radius-xl` on `--gryt-neutral-2` behind
//! a `--gryt-neutral-5` border, `40px 32px`, with a 56px icon well at
//! `--gryt-radius-lg` on 7% of its own colour.
//!
//! What is not here. `ServerDoctor`, which "Check the connection" opens, is
//! its own page of network checks and has its own row. The reconnecting card
//! has a spinner, and a GPUI window that is not drawing has no animation
//! clock, so it is a still mark. And `ServerDetailsSkeleton` is the row
//! below.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, ui, Client, Shared};

/// `REFUSALS`: the server answered and said no. Retry asks the same question
/// and gets the same answer; signing in or a moderator is what changes it.
const REFUSALS: [&str; 4] = [
    "identity_tier_refused",
    "join_refused",
    "banned",
    "membership_required",
];

/// `SIGN_IN_AGAIN`: signing in again is the whole fix. They differ in the
/// heading only — "expired" is the wrong word for a session ended on
/// purpose.
fn sign_in_heading(error: &str) -> Option<&'static str> {
    match error {
        "session_expired" => Some("Your session has expired"),
        "session_ended" => Some("Your session was ended"),
        _ => None,
    }
}

/// `cardStyle`.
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

/// `iconWrapStyle`: 56px at `--gryt-radius-lg` on 7% of the colour the mark
/// is drawn in. GPUI has no colour mixing, so the tint is written as alpha.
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

/// The whole pane, centred, which is what each of these replaces the channel
/// view with.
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

/// A retry button, which every card that can usefully have one shows.
fn retry(cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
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

/// What the pane shows instead of the channel, or nothing when the server is
/// answering.
pub fn pane(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    // The DM space stays up while its server is down, as on the web: sends wait for the reconnect.
    if view.panel == crate::Panel::Messages {
        return None;
    }
    if !view.failed {
        // `!hasTimedOut`: nothing has gone wrong and nothing has arrived, so
        // the sidebar's shape stands in for the sidebar.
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

    // The session ending is not a loading failure and Retry is the wrong
    // verb. Signing in is the only thing that changes the answer.
    if let Some(title) = sign_in_heading(&error) {
        let mut inner = card()
            .child(well(icons::CLOCK_FILL, 26.0, t::WARNING_9, 0xe2a03f12))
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
        // Still signed in to Gryt and still a member: this machine only has to
        // say it's allowed back. Gryt's other button is an account sign-in, which the port lacks.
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

    // A server that never answered at all is `UnreachableServer`, not a
    // refusal: it said nothing rather than no.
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

/// `UnreachableServer.tsx`: a server that is not answering. Its name with the
/// reason under it on the left, and the two things worth doing in the middle.
///
/// The 200px column is the sidebar's width, so the pane reads as the sidebar
/// and the channel view it replaces.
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
