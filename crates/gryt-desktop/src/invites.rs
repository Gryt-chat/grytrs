//! `ServerInvitesTab.tsx`: the invite form and the list under it.
//!
//! A `gap-4` column. The intro, which reads differently on a server anyone
//! can join. On such a server, the invite-link card. Then the form in one
//! Surface, and the list of codes with Copy and Revoke on each.
//!
//! Three gaps. The fields draw their text rather than taking the caret. The
//! role `Select` draws its current option, with the menu its own row. And
//! the expiry text is worked out when the tab draws rather than on its own
//! one-minute clock.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};

use gryt_core::invites as inv;
use gryt_core::server_overview::JoinPolicy;

use crate::{icons, theme as t, ui, Client, Shared};

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let open = view.overview.join == JoinPolicy::Open;
    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(text(
            if open { inv::INTRO_OPEN } else { inv::INTRO_INVITE_ONLY },
            t::TEXT_SM,
            t::TEXT,
        ));
    if open {
        page = page.child(link_card(view, cx));
    }
    page.child(form(view, cx)).child(list(view, cx)).into_any_element()
}

/// On a server anyone can join, the address is the whole invite, and the
/// codes below are for roles and limits.
fn link_card(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let body = match inv::open_server_link(&view.host, None) {
        inv::OpenLink::Ok(url) => div()
            .flex()
            .w_full()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.0)).child(field_box(&url, "", false)))
                    .child(
                        ui::button("invite-open-copy", ui::Tone::Primary, ui::Size::Small)
                            .child(icons::icon(icons::COPY_FILL, 16.0, t::ON_ACCENT))
                            .child(inv::COPY)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.copy_open_link(cx)),
                            ),
                    ),
            )
            .child(text(inv::LINK_NOTE, t::TEXT_XS, t::MUTED))
            .into_any_element(),
        inv::OpenLink::NoPublicAddress { hosted } => {
            text(&inv::no_link_text(hosted), t::TEXT_XS, t::MUTED)
        }
    };
    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_2()
                .child(label(inv::LINK_TITLE))
                .child(body),
        )
        .into_any_element()
}

fn form(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let d = &view.invite_draft;
    let roles = if view.invite_roles.is_empty() {
        // Says why there is no picker. A form with no mention of roles left
        // nobody able to tell whether the feature was missing, broken or off.
        div()
            .flex()
            .w_full()
            .flex_col()
            .gap_1()
            .min_w(px(220.0))
            .child(label(inv::GIVES_ROLE))
            .child(text(inv::NO_GRANTABLE_ROLE, t::TEXT_XS, t::MUTED))
    } else {
        let picked = view
            .invite_roles
            .iter()
            .find(|(id, _)| *id == d.grants_role)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| inv::NO_ROLE_LABEL.to_string());
        div()
            .flex()
            .w_full()
            .flex_col()
            .gap_1()
            .min_w(px(220.0))
            .child(label(inv::GIVES_ROLE))
            .child(select(&picked))
            .child(text(inv::ROLE_NOTE, t::TEXT_XS, t::MUTED))
    };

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
                        .w_full()
                        .flex_wrap()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w(px(170.0))
                                .pt(px(22.0))
                                .child(switch(d.infinite, cx))
                                .child(label(inv::INFINITE_USES)),
                        )
                        .child(labelled(
                            inv::MAX_USES,
                            if d.infinite { inv::INFINITE } else { d.max_uses.as_str() },
                            "1",
                            d.infinite,
                            140.0,
                            false,
                        ))
                        .child(labelled(
                            inv::EXPIRES,
                            &d.expires_in_hours,
                            inv::EXPIRES_PLACEHOLDER,
                            false,
                            180.0,
                            false,
                        ))
                        .child(labelled(
                            inv::CUSTOM_CODE,
                            &d.custom_code,
                            inv::CUSTOM_CODE_PLACEHOLDER,
                            false,
                            180.0,
                            false,
                        ))
                        .child(labelled(
                            inv::NOTE,
                            &d.note,
                            inv::NOTE_PLACEHOLDER,
                            false,
                            220.0,
                            true,
                        )),
                )
                .child(roles)
                .child(
                    div()
                        .flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            ui::button("invite-refresh", ui::Tone::Primary, ui::Size::Small)
                                .child(inv::REFRESH)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.refresh_invites();
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            ui::button("invite-create", ui::Tone::Primary, ui::Size::Small)
                                .child(icons::icon(icons::PLUS_REGULAR, 16.0, t::ON_ACCENT))
                                .child(inv::CREATE)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.create_invite();
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

fn list(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let now = crate::now_ms();
    let mut col = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_2()
        .child(label(inv::LIST_TITLE));
    if view.invites.is_empty() {
        return col.child(text(inv::NO_INVITES, t::TEXT_SM, t::TEXT)).into_any_element();
    }
    for invite in &view.invites {
        let expires = gryt_core::protocol::stamp_ms(invite.expires_at.as_ref());
        let copy_code = invite.code.clone();
        let revoke_code = invite.code.clone();
        let mut revoke = ui::button(
            gpui::SharedString::from(format!("invite-revoke-{}", invite.code)),
            ui::Tone::Primary,
            ui::Size::Small,
        )
        .child(inv::REVOKE);
        revoke = if invite.revoked {
            revoke.opacity(0.5)
        } else {
            revoke.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.revoke_invite(&revoke_code.clone());
                    cx.notify();
                }),
            )
        };
        col = col.child(
            ui::surface(false).child(
                div()
                    .flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(t::TEXT_SM))
                                    .font_family(t::FONT_BODY_BOLD)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(invite.code.clone()),
                            )
                            .child(text(&inv::uses_line(invite, expires, now), t::TEXT_XS, t::TEXT))
                            .children(
                                invite
                                    .note
                                    .clone()
                                    .filter(|n| !n.is_empty())
                                    .map(|n| text(&n, t::TEXT_XS, t::TEXT)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap_2()
                            .child(
                                ui::button(
                                    gpui::SharedString::from(format!("invite-copy-{}", invite.code)),
                                    ui::Tone::Primary,
                                    ui::Size::Small,
                                )
                                .child(icons::icon(icons::COPY_FILL, 16.0, t::ON_ACCENT))
                                .child(inv::COPY)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.copy_invite(&copy_code.clone(), cx);
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(revoke),
                    ),
            ),
        );
    }
    col.into_any_element()
}

/// `Switch`: 36 by 20, the knob 16 and shifted by 16 when on.
fn switch(on: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id("invite-infinite")
        .flex()
        .flex_none()
        .items_center()
        .w(px(36.0))
        .h(px(20.0))
        .rounded(px(10.0))
        .p(px(2.0))
        .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
        .cursor_pointer()
        .child(
            div()
                .size(px(16.0))
                .rounded(px(8.0))
                .bg(rgb(t::NEUTRAL_12))
                .when(on, |d| d.ml(px(16.0))),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.toggle_infinite_uses();
                cx.notify();
            }),
        )
        .into_any_element()
}

fn labelled(
    name: &str,
    value: &str,
    placeholder: &str,
    disabled: bool,
    min_w: f32,
    grow: bool,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .min_w(px(min_w))
        .when(grow, |d| d.flex_1())
        .child(label(name))
        .child(field_box(value, placeholder, disabled))
        .into_any_element()
}

/// `TextField`, drawing its value or its placeholder.
fn field_box(value: &str, placeholder: &str, disabled: bool) -> AnyElement {
    let empty = value.is_empty();
    div()
        .flex()
        .w_full()
        .items_center()
        .h(px(36.0))
        .px_3()
        .rounded(px(t::RADIUS_MD))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
        .when(disabled, |d| d.opacity(0.5))
        .child(if empty { placeholder.to_string() } else { value.to_string() })
        .into_any_element()
}

/// `Select size="small"`, drawing its current option.
fn select(current: &str) -> AnyElement {
    div()
        .flex()
        .w_full()
        .items_center()
        .justify_between()
        .h(px(32.0))
        .px_3()
        .rounded(px(t::RADIUS_MD))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_size(px(t::TEXT_SM))
        .child(current.to_string())
        .child(icons::icon(icons::CARET_DOWN_FILL, 10.0, t::MUTED))
        .into_any_element()
}

fn label(content: &str) -> AnyElement {
    div()
        .text_size(px(t::TEXT_SM))
        .font_family(t::FONT_BODY_MEDIUM)
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(content.to_string())
        .into_any_element()
}

fn text(content: &str, size: f32, colour: u32) -> AnyElement {
    div()
        .w_full()
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .text_color(rgb(colour))
        .child(content.to_string())
        .into_any_element()
}
