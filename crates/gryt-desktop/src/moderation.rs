//! `ServerBansTab`, `ServerAuditTab` and `ServerJoinRequestsTab`: the three
//! short tabs under Moderation and General.
//!
//! Each is a `gap-3` or `gap-4` column with a header row, then a `Surface`
//! per item. The header carries the count on the left and Refresh on the
//! right, except in the audit tab, where Refresh sits alone at the end.
//!
//! One gap. Unban has no command in this POC, so that button says so
//! rather than looking as if it took.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::{actor, moderation as md, protocol};

use crate::{theme as t, ui, Client, Shared};

pub fn bans(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let mut col = column(3.0).child(header(
        md::ban_count(view.bans_loaded, view.bans.len()),
        "bans",
        cx,
    ));

    if view.bans_loaded && view.bans.is_empty() {
        col = col.child(muted(md::NO_BANS));
    }

    col.children(view.bans.iter().map(|ban| ban_row(ban, cx)).collect::<Vec<_>>())
        .into_any_element()
}

fn ban_row(ban: &protocol::Ban, cx: &mut Context<Client>) -> AnyElement {
    let who = ban
        .nickname
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| ban.gryt_user_id.clone());
    let by = actor::describe(
        Some(&ban.banned_by_server_user_id),
        ban.banned_by_nickname.as_deref(),
    );
    let which = ban.gryt_user_id.clone();

    ui::surface(false)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .text_size(px(t::TEXT_SM))
                                        .font_family(t::font_body_medium())
                                        .child(who),
                                )
                                .child(length_chip(&ban.expires_at)),
                        )
                        .children(
                            ban.reason
                                .clone()
                                .filter(|r| !r.is_empty())
                                .map(|reason| div().text_size(px(t::TEXT_XS)).child(reason)),
                        )
                        .child(
                            div()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(md::by_line(&stamp(&ban.created_at), &by.label)),
                        ),
                )
                .child(
                    ui::button("unban", ui::Tone::Neutral, ui::Size::XSmall)
                        .flex_none()
                        .child(crate::ui::lift(md::UNBAN))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.unban(&which.clone());
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

/// Permanent is drawn in danger and an end date in warning. The two are not
/// the same answer, so they are not the same colour.
fn length_chip(expires_at: &Option<serde_json::Value>) -> AnyElement {
    let raw = protocol::stamp_text(expires_at.as_ref());
    let formatted = protocol::stamp_ms(expires_at.as_ref()).map(crate::clock_at);
    match md::ban_length(Some(md::stamp(&raw, formatted).as_str()).filter(|s| !s.is_empty())) {
        md::BanLength::Until(text) => {
            chip(&text, t::WARNING_6, t::WARNING_3, t::WARNING_11)
        }
        md::BanLength::Permanent => {
            chip(md::PERMANENT, t::DANGER_6, t::DANGER_3, t::DANGER_11)
        }
    }
}

pub fn audit(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let mut col = column(4.0).child(
        // No count here: Refresh sits alone at the end of its own row.
        div().flex().justify_end().gap_2().child(
            ui::button("audit-refresh", ui::Tone::Neutral, ui::Size::Small)
                .child(crate::ui::lift(md::REFRESH))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.refresh_moderation("audit");
                        cx.notify();
                    }),
                ),
        ),
    );

    let list = div().flex().w_full().flex_col().gap_2();
    col = col.child(if view.audit.is_empty() {
        list.child(muted(md::NO_AUDIT))
    } else {
        list.children(view.audit.iter().map(audit_row).collect::<Vec<_>>())
    });
    col.into_any_element()
}

fn audit_row(entry: &protocol::AuditEntry) -> AnyElement {
    let by = actor::describe(entry.actor_server_user_id.as_deref(), None);
    ui::surface(false)
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(md::audit_title(&entry.action, entry.target.as_deref())),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(md::by_line(&stamp(&entry.created_at), &by.label)),
                )
                // `whiteSpace: pre-wrap`: the pretty-printed object keeps its
                // newlines, so the element has to as well.
                .children(md::audit_meta(entry.meta.as_ref()).map(|meta| {
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(t::TEXT_XS * 1.4))
                        .text_color(rgb(t::MUTED))
                        .child(meta)
                })),
        )
        .into_any_element()
}

pub fn requests(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let mut col = column(3.0)
        .child(header(
            md::waiting_count(view.join_requests_loaded, view.join_requests.len()),
            "requests",
            cx,
        ))
        .child(
            div()
                .w_full()
                .text_size(px(t::TEXT_XS))
                .line_height(px(t::TEXT_XS * 1.4))
                .text_color(rgb(t::MUTED))
                // `<strong>` in a muted span: the weight changes, the colour doesn't.
                .child(ui::with_bold(
                    md::REQUESTS_NOTE_BEFORE,
                    md::REQUESTS_NOTE_BOLD,
                    md::REQUESTS_NOTE_AFTER,
                    t::MUTED,
                )),
        );

    if view.join_requests_loaded && view.join_requests.is_empty() {
        col = col.child(muted(md::NOBODY_WAITING));
    }

    col.children(
        view.join_requests
            .iter()
            .map(|r| request_row(r, view.deciding.as_deref(), cx))
            .collect::<Vec<_>>(),
    )
    .into_any_element()
}

fn request_row(
    request: &protocol::JoinRequest,
    deciding: Option<&str>,
    cx: &mut Context<Client>,
) -> AnyElement {
    // Only this row goes dead, and only while it is the one being decided.
    let waiting = md::row_is_waiting(deciding, &request.gryt_user_id);
    let no = request.gryt_user_id.clone();
    let yes = request.gryt_user_id.clone();

    ui::surface(false)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(t::TEXT_SM))
                                .font_family(t::font_body_medium())
                                .child(request.nickname.clone()),
                        )
                        // `overflowWrap: anywhere`: a note is whatever they
                        // typed, so one long word still has to fit.
                        .children(request.note.clone().filter(|n| !n.is_empty()).map(|note| {
                            div()
                                .w_full()
                                .text_size(px(t::TEXT_XS))
                                .line_height(px(t::TEXT_XS * 1.4))
                                .child(note)
                        }))
                        .child(
                            div()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(stamp(&request.created_at)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap_2()
                        .child(decide_button("turn-down", md::TURN_DOWN, waiting, no, false, cx))
                        .child(decide_button("let-in", md::LET_IN, waiting, yes, true, cx)),
                ),
        )
        .into_any_element()
}

fn decide_button(
    id: &'static str,
    label: &'static str,
    waiting: bool,
    gryt_user_id: String,
    approved: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let mut b = ui::button(id, ui::Tone::Neutral, ui::Size::XSmall)
        .flex_none()
        .child(crate::ui::lift(label));
    if waiting {
        return b.opacity(0.5).into_any_element();
    }
    b = b.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            this.decide_join_request(&gryt_user_id.clone(), approved);
            cx.notify();
        }),
    );
    b.into_any_element()
}

fn column(gap: f32) -> gpui::Div {
    div().flex().w_full().flex_col().gap(px(gap * 4.0))
}

/// The count on the left, Refresh on the right.
fn header(count: String, which: &'static str, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(count),
        )
        .child(
            ui::button(which, ui::Tone::Neutral, ui::Size::XSmall)
                .child(crate::ui::lift(md::REFRESH))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.refresh_moderation(which);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn muted(text: &str) -> AnyElement {
    div()
        .w_full()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}

fn chip(label: &str, border: u32, fill: u32, text: u32) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .px_3()
        .py_1()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .text_color(rgb(text))
        .child(label.to_string())
        .into_any_element()
}

/// A date that will not parse is shown as it came, rather than as the
/// "Invalid Date" `toLocaleString` would give.
pub fn stamp(value: &Option<serde_json::Value>) -> String {
    let raw = protocol::stamp_text(value.as_ref());
    md::stamp(&raw, protocol::stamp_ms(value.as_ref()).map(crate::clock_at))
}
