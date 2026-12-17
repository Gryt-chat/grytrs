use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::rgb;

use gryt_core::friend_button::{self as fb, Icon};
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

pub fn state_of(host: &str, server_user_id: &str) -> State {
    crate::friends::store().state_of(host, server_user_id)
}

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
                .rounded(px(t::radius_sm()))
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

pub fn confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, server_user_id, step) = view.friend_pending.clone()?;
    let ask = step.confirm.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.clear_friend_pending());
    let yes = (host.clone(), server_user_id.clone(), step.clone());

    Some(
        crate::ui::backdrop("friend-confirm-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(400.0))
                    .max_w_full()
                    .gap_3()
                    .p(px(20.0))
                    .rounded(px(t::radius_popup()))
                    .map(|d| t::glass_bg(d, "menu", t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_family(t::font_body_bold())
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

pub fn request_dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, server_user_id) = view.friend_request_open.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_friend_request());
    let member = view.members.iter().find(|m| m.id == server_user_id);
    let server = crate::dm_feeds::store().name(&host);
    let answerable = fb::can_answer(Some(state_of(&host, &server_user_id)));
    let accept = (host.clone(), server_user_id.clone());
    let decline = (host.clone(), server_user_id.clone());

    let mut card = div()
        .flex()
        .flex_col()
        .w(px(384.0))
        .max_w_full()
        .gap_3()
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .map(|d| t::glass_bg(d, "menu", t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(18.0))
                .font_family(t::font_body_bold())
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
        card = card.children(crate::member_card::draw_inline(view, m, cx));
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
        crate::ui::backdrop("friend-request-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}
