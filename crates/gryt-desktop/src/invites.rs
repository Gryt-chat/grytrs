use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};

use gryt_core::invites as inv;
use gryt_core::server_overview::JoinPolicy;

use crate::composer::Composer;
use crate::select::Pick;
use crate::server_overview::Fields;
use crate::{icons, theme as t, ui, Client, Shared};

pub fn tab(view: &Shared, fields: &Fields, cx: &mut Context<Client>) -> AnyElement {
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
    page.child(form(view, fields, cx)).child(list(view, cx)).into_any_element()
}

pub fn hosted(host: &str) -> Option<inv::AdvertisedServer> {
    let port: u16 = host.rsplit(':').next()?.parse().ok().filter(|_| inv::is_loopback_host(host))?;
    let state = crate::embedded_server::states().into_iter().find(|s| s.config.server_port == port)?;
    Some(inv::AdvertisedServer {
        server_port: port,
        advertised_addresses: state.config.advertised_addresses,
        custom_advertised_addresses: state.config.custom_advertised_addresses,
    })
}

fn link_card(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let body = match inv::open_server_link(&view.host, hosted(&view.host).as_ref()) {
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
                            .child(crate::ui::lift(inv::COPY))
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

fn form(view: &Shared, fields: &Fields, cx: &mut Context<Client>) -> AnyElement {
    let d = &view.invite_draft;
    let roles = if view.invite_roles.is_empty() {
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
        let mut options: Vec<(String, bool, Pick)> = vec![(
            inv::NO_ROLE_LABEL.to_string(),
            d.grants_role.is_empty(),
            Rc::new(|this: &mut Client| this.pick_invite_role(String::new())) as Pick,
        )];
        options.extend(view.invite_roles.iter().map(|(id, name)| {
            let id = id.clone();
            (name.clone(), id == d.grants_role, Rc::new(move |this: &mut Client| this.pick_invite_role(id.clone())) as Pick)
        }));
        div()
            .flex()
            .w_full()
            .flex_col()
            .gap_1()
            .min_w(px(220.0))
            .child(label(inv::GIVES_ROLE))
            .child(crate::select::select("invite-role", picked, options, cx))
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
                            if d.infinite {
                                field_box(inv::INFINITE, "1", true)
                            } else {
                                typed_box(&fields.invite_max, &d.max_uses, cx)
                            },
                            140.0,
                            false,
                        ))
                        .child(labelled(inv::EXPIRES, typed_box(&fields.invite_hours, &d.expires_in_hours, cx), 180.0, false))
                        .child(labelled(inv::CUSTOM_CODE, typed_box(&fields.invite_code, &d.custom_code, cx), 180.0, false))
                        .child(labelled(inv::NOTE, typed_box(&fields.invite_note, &d.note, cx), 220.0, true)),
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
                                .child(crate::ui::lift(inv::REFRESH))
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
                                .child(crate::ui::lift(inv::CREATE))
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
        .child(crate::ui::lift(inv::REVOKE));
        revoke = if invite.revoked {
            ui::off(revoke)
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
                                    .font_family(t::font_body_bold())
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
                                .child(crate::ui::lift(inv::COPY))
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

fn switch(on: bool, cx: &mut Context<Client>) -> AnyElement {
    ui::switch("invite-infinite", on)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.toggle_infinite_uses();
                cx.notify();
            }),
        )
        .into_any_element()
}

// Gryt's fields don't stretch: a 20-character input in its font, measured at 185px.
const INPUT_W: f32 = 185.0;

fn labelled(name: &str, body: AnyElement, min_w: f32, grow: bool) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .min_w(px(min_w))
        .map(|d| if grow { d.flex_1() } else { d.w(px(min_w.max(INPUT_W))) })
        .child(label(name))
        .child(body)
        .into_any_element()
}

fn typed_box(field: &Entity<Composer>, value: &str, cx: &mut Context<Client>) -> AnyElement {
    Composer::sync(field, value, cx);
    let focus = field.read(cx).focus_handle.clone();
    div()
        .flex()
        .w_full()
        .items_center()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .cursor(gpui::CursorStyle::IBeam)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            let focus = focus.clone();
            window.defer(cx, move |w, cx| w.focus(&focus, cx));
        })
        .child(div().flex_1().min_w(px(0.0)).child(field.clone()))
        .into_any_element()
}

fn field_box(value: &str, placeholder: &str, disabled: bool) -> AnyElement {
    let empty = value.is_empty();
    div()
        .flex()
        .w_full()
        .items_center()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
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

fn label(content: &str) -> AnyElement {
    div()
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_medium())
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
