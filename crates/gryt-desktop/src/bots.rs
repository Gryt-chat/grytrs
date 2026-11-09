//! `ServerBotsTab.tsx`: bots, and what they have been allowed to do.
//!
//! A `gap-6` column. The intro, the policy switch in its own Surface, the
//! claim token when there is one, then three sections: what is waiting, the
//! register form, and what has been answered.
//!
//! One gap. The name field draws its text rather than taking the caret.

use std::collections::BTreeSet;

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};

use gryt_core::{bots as b, permission_labels, protocol};

use crate::{icons, theme as t, ui, Client, Shared};

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let Some(bots) = view.bots.as_ref() else {
        return div()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::MUTED))
            .child(b::LOADING)
            .into_any_element();
    };

    let pending: Vec<&protocol::BotEntry> = bots
        .iter()
        .filter(|bot| b::Status::parse(&bot.status) == b::Status::Pending)
        .collect();
    // Approved and still asking. It is in the answered list below as well,
    // with what it already holds.
    let wants_more: Vec<&protocol::BotEntry> = bots
        .iter()
        .filter(|bot| {
            b::Status::parse(&bot.status) == b::Status::Approved && !bot.more.is_empty()
        })
        .collect();
    let settled: Vec<&protocol::BotEntry> = bots
        .iter()
        .filter(|bot| b::Status::parse(&bot.status) != b::Status::Pending)
        .collect();

    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_6()
        .child(body(b::INTRO, t::TEXT_SM, t::MUTED))
        .child(policy_card(view, cx));

    if let Some((nickname, token)) = view.bot_token.as_ref() {
        page = page.child(token_card(nickname, token, cx));
    }

    let mut waiting = section(b::WAITING_TITLE, Some(b::WAITING_BODY));
    for bot in &wants_more {
        waiting = waiting.child(more_card(view, bot, cx));
    }
    if pending.is_empty() && wants_more.is_empty() {
        waiting = waiting.child(body(b::NOTHING_WAITING, t::TEXT_SM, t::MUTED));
    }
    for bot in &pending {
        waiting = waiting.child(pending_card(view, bot, cx));
    }

    let mut answered = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_3()
        .child(heading(b::ANSWERED));
    if settled.is_empty() {
        answered = answered.child(body(b::NO_BOTS, t::TEXT_SM, t::MUTED));
    }
    for bot in &settled {
        answered = answered.child(settled_card(view, bot, cx));
    }

    page.child(waiting)
        .child(section(b::AHEAD_TITLE, Some(b::AHEAD_BODY)).child(register(view, cx)))
        .child(answered)
        .into_any_element()
}

fn policy_card(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let on = view.bot_policy.is_on();
    let busy = view.bots_busy;
    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .max_w(px(544.0))
                        .child(heading(b::POLICY_TITLE))
                        .child(body(b::POLICY_BODY, t::TEXT_XS, t::MUTED)),
                )
                .child(switch(on, busy, cx)),
        )
        .into_any_element()
}

/// `Switch`: 36 by 20, the knob 16 and shifted by 16 when on.
fn switch(on: bool, busy: bool, cx: &mut Context<Client>) -> AnyElement {
    let mut track = div()
        .id("bot-policy")
        .flex()
        .flex_none()
        .items_center()
        .w(px(36.0))
        .h(px(20.0))
        .rounded(px(10.0))
        .p(px(2.0))
        .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
        .child(
            div()
                .size(px(16.0))
                .rounded(px(8.0))
                .bg(rgb(t::NEUTRAL_12))
                .when(on, |d| d.ml(px(16.0))),
        );
    if busy {
        return track.opacity(0.5).into_any_element();
    }
    track = track.cursor_pointer().on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            this.set_bot_policy(!on);
            cx.notify();
        }),
    );
    track.into_any_element()
}

/// The claim token. Shown once: the server leaves it out of the list, so
/// there is nowhere to go back and read it.
fn token_card(nickname: &str, token: &str, cx: &mut Context<Client>) -> AnyElement {
    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_2()
                .child(heading(&format!("{nickname}{}", b::TOKEN_READY)))
                .child(body(&b::token_body(), t::TEXT_XS, t::MUTED))
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(
                            // `wordBreak: break-all`: a token is one long
                            // word and still has to fit the card.
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(t::TEXT_XS))
                                .font_family(t::FONT_MONO)
                                .child(token.to_string()),
                        )
                        .child(
                            div()
                                .id("bot-token-copy")
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(28.0))
                                .rounded(px(t::RADIUS_CONTROL))
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                                .child(icons::icon(icons::COPY_BOLD, 14.0, t::TEXT))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.copy_bot_token(cx);
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            ui::button("bot-token-ok", ui::Tone::Ghost, ui::Size::XSmall)
                                .flex_none()
                                .child(b::TOKEN_DISMISS)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.dismiss_bot_token();
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

/// A bot that is in and asking for more. What it holds is ticked and dead;
/// only the new ask can be answered.
fn more_card(view: &Shared, bot: &protocol::BotEntry, cx: &mut Context<Client>) -> AnyElement {
    let empty = BTreeSet::new();
    let chosen = view.bot_ticked.get(&bot.registration_id).unwrap_or(&empty);

    let mut rows = div().flex().w_full().flex_col().gap_1();
    for permission in &bot.granted {
        rows = rows.child(permission_row(permission, true, true, None, cx));
    }
    for permission in &bot.more {
        rows = rows.child(permission_row(
            permission,
            chosen.contains(permission),
            false,
            Some(bot.registration_id.clone()),
            cx,
        ));
    }

    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(heading(&format!("{}{}", bot.nickname, b::WANTS_MORE)))
                        .children(bot.bot_id.clone().filter(|id| !id.is_empty()).map(|id| {
                            div()
                                .w_full()
                                .text_size(px(t::TEXT_XS))
                                .font_family(t::FONT_MONO)
                                .text_color(rgb(t::MUTED))
                                .child(id)
                        })),
                )
                .child(rows)
                .child(answer_buttons(view, &bot.registration_id, "more", cx)),
        )
        .into_any_element()
}

fn pending_card(view: &Shared, bot: &protocol::BotEntry, cx: &mut Context<Client>) -> AnyElement {
    let empty = BTreeSet::new();
    let chosen = view.bot_ticked.get(&bot.registration_id).unwrap_or(&empty);

    let mut asks = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_1()
        .child(body(&b::asking_for(bot.requested.len()), t::TEXT_XS, t::MUTED));
    if bot.requested.is_empty() {
        asks = asks.child(body(b::NOTHING_AT_ALL, t::TEXT_SM, t::MUTED));
    }
    for permission in &bot.requested {
        asks = asks.child(permission_row(
            permission,
            chosen.contains(permission),
            false,
            Some(bot.registration_id.clone()),
            cx,
        ));
    }

    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(heading(&bot.nickname))
                        .children(
                            bot.description
                                .clone()
                                .filter(|d| !d.is_empty())
                                .map(|text| body(&text, t::TEXT_XS, t::MUTED)),
                        )
                        .children(
                            bot.bot_id
                                .clone()
                                .filter(|id| !id.is_empty())
                                .map(|id| body(&id, t::TEXT_XS, t::MUTED)),
                        ),
                )
                .child(asks)
                .child(answer_buttons(view, &bot.registration_id, "pending", cx)),
        )
        .into_any_element()
}

fn answer_buttons(
    view: &Shared,
    registration_id: &str,
    which: &'static str,
    cx: &mut Context<Client>,
) -> AnyElement {
    let busy = view.bots_busy;
    let no = registration_id.to_string();
    let yes = registration_id.to_string();
    let id = |suffix: &str| {
        gpui::SharedString::from(format!("bot-{which}-{suffix}-{registration_id}"))
    };

    div()
        .flex()
        .w_full()
        .justify_end()
        .gap_2()
        .child(decide(
            id("no"),
            b::DECLINE,
            ui::Tone::Neutral,
            busy,
            no,
            false,
            cx,
        ))
        .child(decide(
            id("yes"),
            b::APPROVE,
            ui::Tone::Primary,
            busy,
            yes,
            true,
            cx,
        ))
        .into_any_element()
}

fn decide(
    id: gpui::SharedString,
    label: &'static str,
    tone: ui::Tone,
    busy: bool,
    registration_id: String,
    approved: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let mut button = ui::button(id, tone, ui::Size::Small).child(label);
    if busy {
        return button.opacity(0.5).into_any_element();
    }
    button = button.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            this.decide_bot(&registration_id.clone(), approved);
            cx.notify();
        }),
    );
    button.into_any_element()
}

/// One permission with its sentence. A ticked, dead one is something the
/// bot already has.
fn permission_row(
    permission: &str,
    checked: bool,
    disabled: bool,
    registration_id: Option<String>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let (label, description) = permission_labels::describe(permission);
    let mut row = div()
        .id(gpui::SharedString::from(format!("perm-{permission}")))
        .flex()
        .w_full()
        .items_start()
        .gap_2()
        .child(div().mt(px(4.0)).child(checkbox(checked, disabled)))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::TEXT))
                        .child(label.to_string()),
                )
                .children((!description.is_empty()).then(|| {
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(t::TEXT_XS * 1.4))
                        .text_color(rgb(t::MUTED))
                        .child(description.to_string())
                })),
        );

    if let Some(registration_id) = registration_id.filter(|_| !disabled) {
        let which = permission.to_string();
        row = row.cursor_pointer().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.toggle_bot_permission(&registration_id.clone(), &which.clone());
                cx.notify();
            }),
        );
    }
    row.into_any_element()
}

/// `Checkbox`: an 18px box going accent when ticked.
fn checkbox(checked: bool, disabled: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(rgb(if checked { t::ACCENT_9 } else { t::NEUTRAL_7 }))
        .when(checked, |d| d.bg(rgb(t::ACCENT_9)))
        .when(disabled, |d| d.opacity(0.5))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}

/// Naming a bot that does not exist yet. No permissions on purpose: a
/// half-filled form would leave one that can do nothing.
fn register(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let name = view.bot_name.clone();
    let ready = b::can_create(&name, view.bots_busy);

    let mut button = ui::button("bot-create", ui::Tone::Primary, ui::Size::Small)
        .flex_none()
        .child(b::CREATE);
    if ready {
        button = button.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.register_bot();
                cx.notify();
            }),
        );
    } else {
        button = button.opacity(0.5);
    }

    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .items_end()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(192.0))
                        .flex_col()
                        .gap_1()
                        .child(body(b::NAME_LABEL, t::TEXT_XS, t::MUTED))
                        .child(
                            div()
                                .w_full()
                                .border_b_1()
                                .border_color(rgb(t::BORDER))
                                .text_size(px(t::TEXT_SM))
                                .text_color(rgb(if name.is_empty() { t::MUTED } else { t::TEXT }))
                                .child(if name.is_empty() {
                                    b::NAME_PLACEHOLDER.to_string()
                                } else {
                                    name
                                }),
                        ),
                )
                .child(button),
        )
        .into_any_element()
}

fn settled_card(view: &Shared, bot: &protocol::BotEntry, cx: &mut Context<Client>) -> AnyElement {
    let status = b::Status::parse(&bot.status);
    let busy = view.bots_busy;
    let which = bot.registration_id.clone();
    let knocked = crate::moderation::stamp(&bot.created_at);
    let decided = crate::moderation::stamp(&bot.decided_at);

    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .w_full()
                                .items_baseline()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(t::TEXT_SM))
                                        .font_family(t::FONT_BODY_BOLD)
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(bot.nickname.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(t::TEXT_XS))
                                        .text_color(rgb(t::MUTED))
                                        .child(b::settled_state(status, bot.awaiting_claim)),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(format!(
                                    "{}{}",
                                    b::short_id(bot.bot_id.as_deref()).unwrap_or_default(),
                                    b::settled_when(&knocked, status, Some(decided.as_str())),
                                )),
                        )
                        .child(body(&b::granted_line(&bot.granted), t::TEXT_XS, t::MUTED)),
                )
                .child(revoke(busy, which, cx)),
        )
        .into_any_element()
}

fn revoke(busy: bool, registration_id: String, cx: &mut Context<Client>) -> AnyElement {
    let mut button = div()
        .id(gpui::SharedString::from(format!("bot-revoke-{registration_id}")))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(px(t::RADIUS_CONTROL))
        .child(icons::icon(icons::TRASH_SIMPLE_BOLD, 14.0, t::DANGER));
    if busy {
        return button.opacity(0.5).into_any_element();
    }
    button = button
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.revoke_bot(&registration_id.clone());
                cx.notify();
            }),
        );
    button.into_any_element()
}

fn section(title: &str, note: Option<&str>) -> gpui::Div {
    div()
        .flex()
        .w_full()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .child(heading(title))
                .children(note.map(|text| body(text, t::TEXT_XS, t::MUTED))),
        )
}

fn heading(text: &str) -> AnyElement {
    div()
        .w_full()
        .text_size(px(t::TEXT_SM))
        .font_family(t::FONT_BODY_BOLD)
        .font_weight(gpui::FontWeight::BOLD)
        .child(text.to_string())
        .into_any_element()
}

fn body(text: &str, size: f32, colour: u32) -> AnyElement {
    div()
        .w_full()
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .text_color(rgb(colour))
        .child(text.to_string())
        .into_any_element()
}
