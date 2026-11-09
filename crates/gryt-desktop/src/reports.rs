//! `ReportsPanel.tsx`: the Reports page of server settings.
//!
//! The heading with a count, a line under it, then one of four states:
//! loading, why it couldn't load, nothing pending, or the queue. In the
//! queue, people come first and messages second, one card each. The two
//! confirmations are mounted over the dialog by `confirms`.
//!
//! Two gaps. A video attachment draws as a file card, because the media
//! player is a blocked row of its own. And the tooltips on the icon buttons
//! aren't drawn, because GPUI here has none.

use gpui::{div, img, prelude::*, px, rgb, rgba, AnyElement, Context, MouseButton};

use gryt_core::reports::{self as rp, MessageAction, UserAction};

use crate::{icons, images, theme as t, ui, Client, Shared};

fn members(view: &Shared) -> Vec<(String, String)> {
    view.members.iter().map(|m| (m.id.clone(), m.name.clone())).collect()
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let total = view.reports.len() + view.user_reports.len();
    let mut col = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(18.0))
                .child(rp::TITLE)
                .children((total > 0).then(|| chip(&total.to_string(), true))),
        )
        .child(
            div()
                .w_full()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(rp::INTRO),
        );

    if view.reports_loading {
        return col
            .child(div().flex().w_full().justify_center().py_12().child(ui::spinner("reports-spin", 24.0)))
            .into_any_element();
    }
    if let Some(error) = view.reports_error.clone() {
        // Not the empty state. An empty queue is good news; this is the panel
        // saying it doesn't know.
        return col
            .child(
                div()
                    .flex()
                    .w_full()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .py_12()
                    .gap_3()
                    .child(icons::icon(icons::WARNING_CIRCLE_REGULAR, 32.0, t::WARNING_9))
                    .child(div().text_size(px(16.0)).text_color(rgb(t::MUTED)).child(error))
                    .child(
                        ui::button("reports-retry", ui::Tone::Neutral, ui::Size::Small)
                            .child(rp::TRY_AGAIN)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.fetch_reports();
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .into_any_element();
    }
    if total == 0 {
        return col
            .child(
                div()
                    .flex()
                    .w_full()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .py_12()
                    .gap_2()
                    .child(icons::icon(icons::CHECK_REGULAR, 32.0, t::SUCCESS_9))
                    .child(div().text_size(px(16.0)).text_color(rgb(t::MUTED)).child(rp::NONE_PENDING)),
            )
            .into_any_element();
    }

    let people = members(view);
    let can_kick = view.permissions.iter().any(|p| p == "kick_members");
    let can_ban = view.permissions.iter().any(|p| p == "ban_members");
    let mut queue = div().flex().w_full().min_w(px(0.0)).flex_col().gap_3();
    // People first: a report about a person has a reader waiting on it, with
    // no message sitting in a channel doing the work of being the evidence.
    if !view.user_reports.is_empty() {
        queue = queue.child(section(&rp::section_label(true, view.user_reports.len()), false));
        for report in &view.user_reports {
            queue = queue.child(user_card(report, &people, can_kick, can_ban, cx));
        }
    }
    if !view.reports.is_empty() {
        queue = queue.child(section(&rp::section_label(false, view.reports.len()), !view.user_reports.is_empty()));
        for (ix, report) in view.reports.iter().enumerate() {
            queue = queue.child(message_card(view, ix, report, &people, cx));
        }
    }
    col = col.child(queue);
    col.into_any_element()
}

fn section(text: &str, gap_above: bool) -> AnyElement {
    div()
        .when(gap_above, |d| d.mt_2())
        .text_size(px(t::TEXT_XS))
        .font_family(t::FONT_BODY_BOLD)
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}

fn card() -> gpui::Div {
    div()
        .w_full()
        .rounded(px(t::RADIUS_LG))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .bg(rgb(t::NEUTRAL_2))
        .p(px(14.0))
}

/// The quoted block: neutral-3 behind a 3px danger stripe on the left.
fn quote() -> gpui::Div {
    div()
        .relative()
        .w_full()
        .rounded(px(t::RADIUS_MD))
        .bg(rgb(t::NEUTRAL_3))
        .pl(px(12.0))
        .pr(px(12.0))
        .py(px(10.0))
        .child(div().absolute().left_0().top_0().bottom_0().w(px(3.0)).bg(rgb(t::DANGER_8)))
}

fn header(name: &str, count: i64, unverified: bool) -> AnyElement {
    div()
        .flex()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .font_family(t::FONT_BODY_BOLD)
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::NEUTRAL_12))
                .child(name.to_string()),
        )
        .child(chip(&rp::count_chip(count), true))
        .children(unverified.then(|| chip(rp::UNVERIFIED_CHIP, false)))
        .into_any_element()
}

fn user_card(
    report: &rp::UserReport,
    people: &[(String, String)],
    can_kick: bool,
    can_ban: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let name = report
        .reported_nickname
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| rp::live_name(&report.reported_server_user_id, people));
    let id = report.reported_server_user_id.clone();

    // Every reason, each with who wrote it. Two people describing the same
    // evening differently is what a moderator most needs to see.
    let mut reasons = div().flex().w_full().flex_col().gap_2();
    for entry in &report.reasons {
        reasons = reasons.child(
            quote()
                .child(
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(entry.reason.clone()),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(rp::reporter_name(entry.reporter_nickname.as_deref(), &entry.reporter_server_user_id, people)),
                ),
        );
    }

    let mut buttons = div().flex().flex_none().flex_col().items_center().gap_2().child(icon_button(
        format!("ur-dismiss-{id}"),
        icons::CHECK_REGULAR,
        false,
        {
            let id = id.clone();
            cx.listener(move |this, _, _, cx| {
                this.user_report_action(&id.clone(), UserAction::Dismiss);
                cx.notify();
            })
        },
    ));
    if can_kick {
        let id = id.clone();
        buttons = buttons.child(icon_button(
            format!("ur-kick-{id}"),
            icons::BOOT_FILL,
            true,
            cx.listener(move |this, _, _, cx| {
                this.user_report_action(&id.clone(), UserAction::Kick);
                cx.notify();
            }),
        ));
    }
    if can_ban {
        let id = id.clone();
        buttons = buttons.child(icon_button(
            format!("ur-ban-{id}"),
            icons::PROHIBIT_FILL,
            true,
            cx.listener(move |this, _, _, cx| {
                this.user_report_action(&id.clone(), UserAction::Ban);
                cx.notify();
            }),
        ));
    }

    card()
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap_2()
                        .child(header(&name, report.report_count, false))
                        .child(reasons),
                )
                .child(buttons),
        )
        .into_any_element()
}

fn message_card(
    view: &Shared,
    ix: usize,
    report: &rp::MessageReport,
    people: &[(String, String)],
    cx: &mut Context<Client>,
) -> AnyElement {
    let name = report
        .sender_nickname
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| rp::live_name(&report.sender_server_user_id, people));

    let text = report.message_text.clone().filter(|t| !t.is_empty());
    let mut body = quote();
    if let Some(text) = text.clone() {
        body = body.child(
            div()
                .w_full()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::NEUTRAL_11))
                .child(text),
        );
    }
    let files = report.attachments.clone().unwrap_or_default();
    if !files.is_empty() {
        let mut list = div().flex().w_full().flex_col().gap_2().when(text.is_some(), |d| d.mt_2());
        for (a, file_id) in files.iter().enumerate() {
            let meta = report
                .enriched_attachments
                .as_ref()
                .and_then(|m| m.get(a).cloned().flatten())
                .unwrap_or_else(|| gryt_core::protocol::Attachment { file_id: file_id.clone(), ..Default::default() });
            list = list.child(attachment(view, ix, a, &meta, cx));
        }
        body = body.child(list);
    }
    if rp::is_empty_message(report) {
        body = body.child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .font_family(t::FONT_BODY_ITALIC)
                .italic()
                .child(rp::EMPTY_MESSAGE),
        );
    }

    let id = report.message_id.clone();
    let action_button = |suffix: &str, glyph: &'static str, danger: bool, action: MessageAction, cx: &mut Context<Client>| {
        let id = id.clone();
        icon_button(
            format!("mr-{suffix}-{id}"),
            glyph,
            danger,
            cx.listener(move |this, _, _, cx| {
                this.report_action(&id.clone(), action);
                cx.notify();
            }),
        )
    };

    card()
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap_2()
                        .child(header(&name, report.report_count, report.unverified))
                        .child(body)
                        .child(
                            div()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(rp::reported_by(&report.reporters, people)),
                        ),
                )
                // No permission check on these three, unlike the person card.
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(action_button("approve", icons::CHECK_REGULAR, false, MessageAction::Approve, cx))
                        .child(action_button("delete", icons::TRASH_SIMPLE_FILL, true, MessageAction::Delete, cx))
                        .child(action_button("ban", icons::PROHIBIT_FILL, true, MessageAction::DeleteAllAndBan, cx)),
                ),
        )
        .into_any_element()
}

/// An image at up to 200px high, or the file card for anything else.
fn attachment(
    view: &Shared,
    ix: usize,
    a: usize,
    meta: &gryt_core::protocol::Attachment,
    cx: &mut Context<Client>,
) -> AnyElement {
    if meta.is_image() {
        if let Some(image) = view.file_url(&meta.file_id, false).and_then(|url| images::cache().get(&url)) {
            return img(image)
                .max_h(px(200.0))
                .max_w_full()
                .rounded(px(t::RADIUS_MD))
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element();
        }
    }
    crate::chat::file_card(10_000 + ix, a, meta, view, cx)
}

/// `Chip`: three steps of one scale, danger for counts and neutral for the
/// unverified note.
fn chip(text: &str, danger: bool) -> AnyElement {
    let (border, fill, ink) = if danger {
        (t::DANGER_6, t::DANGER_3, t::DANGER_11)
    } else {
        (t::BORDER, t::SURFACE_RAISED, t::TEXT)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(t::RADIUS_CONTROL))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .px_3()
        .py_1()
        .text_size(px(t::TEXT_XS))
        .font_family(t::FONT_BODY_MEDIUM)
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(ink))
        .child(text.to_string())
        .into_any_element()
}

/// `IconButton size="medium"`: 40px, no fill, the tone in the glyph.
fn icon_button(
    id: String,
    glyph: &'static str,
    danger: bool,
    on_click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(40.0))
        .rounded(px(t::RADIUS_CONTROL))
        .cursor_pointer()
        .hover(move |d| d.bg(if danger { rgb(t::DANGER_3) } else { rgba(0xffffff14) }))
        .child(icons::icon(glyph, 18.0, if danger { t::DANGER_11 } else { t::MUTED }))
        .on_mouse_down(MouseButton::Left, on_click)
        .into_any_element()
}

/// The two confirmations, over the settings dialog.
pub fn confirms(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if let Some((message_id, action)) = view.report_confirm.clone() {
        let report = view.reports.iter().find(|r| r.message_id == message_id)?;
        let kind = rp::confirm_kind(action, report.unverified);
        let description: AnyElement = if kind == rp::Confirm::Ban {
            let parts = rp::ban_description(report.sender_nickname.as_deref());
            two_bold(&parts).into_any_element()
        } else {
            div().child(kind.description()).into_any_element()
        };
        let id = message_id.clone();
        return Some(dialog(
            kind.title().to_string(),
            description,
            kind.label(),
            cx.listener(move |this, _, _, cx| {
                this.resolve_report(&id.clone(), action);
                cx.notify();
            }),
            cx,
        ));
    }
    if let Some((reported, action)) = view.user_report_confirm.clone() {
        let report = view.user_reports.iter().find(|r| r.reported_server_user_id == reported)?;
        let name = report
            .reported_nickname
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| rp::live_name(&reported, &members(view)));
        let id = reported.clone();
        return Some(dialog(
            rp::user_confirm_title(action, &name),
            div().child(rp::user_confirm_description(action)).into_any_element(),
            if action == UserAction::Ban { "Ban" } else { "Kick" },
            cx.listener(move |this, _, _, cx| {
                this.resolve_user_report(&id.clone(), action);
                cx.notify();
            }),
            cx,
        ));
    }
    None
}

/// The ban's sentence: "all messages" and the name in bold, in one run.
fn two_bold(parts: &[String; 5]) -> gpui::StyledText {
    let text = parts.concat();
    let first = parts[0].len()..parts[0].len() + parts[1].len();
    let start = parts[0].len() + parts[1].len() + parts[2].len();
    let second = start..start + parts[3].len();
    let bold = gpui::HighlightStyle {
        color: Some(rgb(t::TEXT).into()),
        font_weight: Some(gpui::FontWeight::BOLD),
        ..Default::default()
    };
    gpui::StyledText::new(text)
        .with_highlights(vec![(first.clone(), bold), (second.clone(), bold)])
        .with_font_family_overrides(vec![
            (first, gpui::SharedString::from(t::FONT_BODY_BOLD)),
            (second, gpui::SharedString::from(t::FONT_BODY_BOLD)),
        ])
}

fn dialog(
    title: String,
    description: AnyElement,
    label: &'static str,
    on_confirm: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .id("report-confirm")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000099))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .w(px(512.0))
                .max_w_full()
                .p(px(20.0))
                .rounded(px(t::RADIUS_SURFACE))
                .bg(rgb(t::SURFACE))
                .border_1()
                .border_color(rgb(t::BORDER))
                .text_color(rgb(t::TEXT))
                .child(
                    div()
                        .text_size(px(t::TEXT_LG))
                        .font_family(t::FONT_BODY_SEMIBOLD)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(24.0))
                        .text_color(rgb(t::MUTED))
                        .child(description),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(
                            ui::button("report-confirm-no", ui::Tone::Neutral, ui::Size::Small)
                                .child("Cancel")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.close_report_confirms();
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            ui::button("report-confirm-yes", ui::Tone::Danger, ui::Size::Small)
                                .child(label)
                                .on_mouse_down(MouseButton::Left, on_confirm),
                        ),
                ),
        )
        .into_any_element()
}
