//! `FriendButton.tsx` and `FriendRequestDialog.tsx`: the one step you can
//! take next with this person (GRYT-1471, GRYT-1573).
//!
//! A row at `gap-1.5`, or `gap-1` compact. Each step is a small button with
//! its icon at 14px; `compact` drops to a bare 16px icon button only once
//! `isTinyWindow` says so, since the header has room for a label until then.
//!
//! The caption under the row is the step's own hint, and only a single step
//! that asks first gets one — today that is outgoing's cancel. A compact row
//! has no room for it and carries the hint as a tooltip there instead; this
//! port has no tooltips, so a compact row says nothing extra.
//!
//! The dialog is 24rem: their name in the title, the server under it, their
//! card, then Accept and Decline sharing a row. A request already answered
//! still opens, and says so rather than offering the two buttons again.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::friend_button::{self as fb, Icon, Step, Tone};
use gryt_core::friend_list::State;

use crate::{icons, theme as t, ui, Client, Shared};

fn glyph(icon: Icon) -> &'static str {
    match icon {
        Icon::Add | Icon::Confirm => icons::USER_PLUS_FILL,
        Icon::Clock => icons::CLOCK_FILL,
        Icon::Check => icons::CHECK_BOLD,
        Icon::Close => icons::X_BOLD,
    }
}

/// `useFriendState(host, serverUserId)`: the book first, then what the
/// server lists.
pub fn state_of(host: &str, server_user_id: &str) -> State {
    crate::friends::store().state_of(host, server_user_id)
}

/// The step row, or nothing at all. `None` for yourself, for a friend, and
/// where there is no server to ask.
pub fn row(
    view: &Shared,
    host: &str,
    server_user_id: &str,
    compact: bool,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if host.is_empty() || server_user_id.is_empty() || server_user_id == view.me {
        return None;
    }
    let state = state_of(host, server_user_id);
    let name = crate::friends::store()
        .nickname(host, server_user_id)
        .or_else(|| {
            view.members
                .iter()
                .find(|m| m.id == server_user_id)
                .map(|m| m.name.clone())
        })
        .unwrap_or_else(|| fb::NOBODY.to_string());
    let steps = fb::steps(state, &name);
    if steps.is_empty() {
        return None;
    }

    // `isTinyWindow` only drops the label once the window is genuinely tiny.
    let icon_only = compact
        && gryt_core::narrow_layout::is_tiny_window(view.window_width(), true);
    let caption = fb::caption(&steps, compact).map(str::to_string);

    let mut out = div().flex().flex_col().gap_1().child(
        div()
            .flex()
            .items_center()
            .gap(if compact { px(4.0) } else { px(6.0) })
            .children(
                steps
                    .iter()
                    .map(|step| button(host, server_user_id, step, icon_only, cx))
                    .collect::<Vec<_>>(),
            ),
    );
    if let Some(caption) = caption {
        out = out.child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(caption),
        );
    }
    Some(out.into_any_element())
}

/// `MemberIdentityCard`'s friend steps: icon buttons, the first one plain, the rest quiet.
#[allow(clippy::too_many_arguments)]
pub fn card_buttons(
    view: &Shared,
    host: &str,
    server_user_id: &str,
    ink: gpui::Rgba,
    muted: gpui::Rgba,
    raised: gpui::Rgba,
    border: gpui::Rgba,
    hover: gpui::Rgba,
    cx: &mut Context<Client>,
) -> Vec<AnyElement> {
    if host.is_empty() || server_user_id.is_empty() || server_user_id == view.me {
        return Vec::new();
    }
    let name = view.members.iter().find(|m| m.id == server_user_id).map(|m| m.name.clone()).unwrap_or_else(|| fb::NOBODY.to_string());
    fb::steps(state_of(host, server_user_id), &name)
        .into_iter()
        .enumerate()
        .map(|(i, step)| {
            let plain = i == 0;
            let args = (host.to_string(), server_user_id.to_string(), step.clone());
            div()
                .id(gpui::SharedString::from(format!("card-friend-{}", step.action)))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(34.0))
                .rounded(px(t::RADIUS_SM))
                .border_1()
                .cursor_pointer()
                .when(plain, |d| d.bg(raised).border_color(border))
                .when(!plain, |d| d.border_color(gpui::transparent_black()))
                .hover(move |d| d.bg(hover))
                .child(icons::icon_rgba(glyph(step.icon), 17.0, if plain { ink } else { muted }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        let (host, id, step) = args.clone();
                        this.friend_step(&host, &id, &step);
                        cx.notify();
                    }),
                )
                .into_any_element()
        })
        .collect()
}

fn button(
    host: &str,
    server_user_id: &str,
    step: &Step,
    icon_only: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let tone = match step.tone {
        Tone::Primary => ui::Tone::Primary,
        Tone::Ghost => ui::Tone::Ghost,
    };
    let ink = if step.tone == Tone::Primary { t::ON_ACCENT } else { t::TEXT };
    let id = gpui::SharedString::from(format!("friend-step-{}-{server_user_id}", step.action));
    let args = (host.to_string(), server_user_id.to_string(), step.clone());

    let base = if icon_only {
        ui::button(id, tone, ui::Size::XSmall)
            .flex_none()
            .child(icons::icon(glyph(step.icon), 16.0, ink))
    } else {
        ui::button(id, tone, ui::Size::Small)
            .flex_none()
            .gap(px(6.0))
            .child(icons::icon(glyph(step.icon), 14.0, ink))
            .child(crate::ui::lift(step.label))
    };
    base.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            let (host, id, step) = args.clone();
            this.friend_step(&host, &id, &step);
            cx.notify();
        }),
    )
    .into_any_element()
}

/// `ConfirmDialog`: the step that asks first, held until it is answered.
pub fn confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, server_user_id, step) = view.friend_pending.clone()?;
    let ask = step.confirm.clone()?;
    let yes = (host.clone(), server_user_id.clone(), step.clone());

    Some(
        div()
            .id("friend-confirm-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x06070ab8))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(400.0))
                    .max_w_full()
                    .gap_3()
                    .p(px(20.0))
                    .rounded(px(t::RADIUS_POPUP))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_family(t::FONT_BODY_BOLD)
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(ask.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(t::TEXT_SM))
                            .text_color(rgb(t::MUTED))
                            .child(ask.description.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                ui::button("friend-confirm-no", ui::Tone::Neutral, ui::Size::Small)
                                    .flex_none()
                                    .child(ask.cancel_label.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.clear_friend_pending();
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .child(
                                ui::button("friend-confirm-yes", ui::Tone::Primary, ui::Size::Small)
                                    .flex_none()
                                    .child(ask.confirm_label.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            let (host, id, step) = yes.clone();
                                            this.run_friend_step(&host, &id, &step);
                                            this.clear_friend_pending();
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

/// `FriendRequestDialog`: their whole card, the server it came through, and
/// Accept / Decline right there.
pub fn request_dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, server_user_id) = view.friend_request_open.clone()?;
    let member = view.members.iter().find(|m| m.id == server_user_id);
    let server = crate::dm_feeds::store().name(&host);
    let answerable = fb::can_answer(Some(state_of(&host, &server_user_id)));
    let accept = (host.clone(), server_user_id.clone());
    let decline = (host.clone(), server_user_id.clone());

    let mut card = div()
        .flex()
        .flex_col()
        // `w-[24rem]`.
        .w(px(384.0))
        .max_w_full()
        .gap_3()
        .p(px(20.0))
        .rounded(px(t::RADIUS_POPUP))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(18.0))
                .font_family(t::FONT_BODY_BOLD)
                .font_weight(gpui::FontWeight::BOLD)
                .child(fb::request_title(member.map(|m| m.name.as_str()))),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(fb::request_server_line(&server)),
        );

    if let Some(m) = member {
        // `MemberIdentityCard inline`. The card this client draws is the
        // popover's, so this is the same face and name at the card's size.
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(t::RADIUS_LG))
                .bg(rgb(t::NEUTRAL_3))
                .p_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_none()
                        .size(px(48.0))
                        .rounded(px(24.0))
                        .bg(rgb(t::tile_colour(&m.id)))
                        .text_size(px(19.0))
                        .text_color(rgb(t::ON_ACCENT))
                        .child(crate::ui::owl_fill_for(&m.name, m.worn.as_deref())),
                )
                .child(
                    div()
                        .flex()
                        .min_w(px(0.0))
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(17.0))
                                .font_family(t::FONT_BODY_BOLD)
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(crate::emoji::shortcodes(&m.name).to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgb(t::presence_colour(&m.presence)))
                                .child(t::presence_label(&m.presence).to_string()),
                        ),
                ),
        );
    }

    card = if answerable {
        card.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    ui::button("friend-req-accept", ui::Tone::Primary, ui::Size::Medium)
                        .flex_1()
                        .child(crate::ui::lift(fb::ACCEPT))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let (host, id) = accept.clone();
                                this.answer_friend_request(&host, &id, "accept");
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    ui::button("friend-req-decline", ui::Tone::Neutral, ui::Size::Medium)
                        .flex_1()
                        .child(crate::ui::lift(fb::DECLINE))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let (host, id) = decline.clone();
                                this.answer_friend_request(&host, &id, "decline");
                                cx.notify();
                            }),
                        ),
                ),
        )
    } else {
        card.child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(fb::ALREADY_ANSWERED),
        )
    };

    Some(
        div()
            .id("friend-request-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}
