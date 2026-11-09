//! `ServerOverviewTab.tsx`: the server's name, picture and description, and
//! the switches under them.
//!
//! A column at `gap-4`: the heading, then the host, the name and the
//! description, the icon, then the sections — Uploads, Emoji from other
//! servers, Limits, Profanity, Spam, System messages, Who can join, LAN and
//! Discoverability. Each is `flex-col gap-2` with a 14px medium label, a
//! 12px note at 1.4 line height, and a switch row at `gap-2`.
//!
//! Every field saves on blur and only where it differs, so there is no Save
//! button. `Saving…` sits at the end of the column while one is out.
//!
//! Three sections are conditional. Uploads only where the server said what
//! it can do with them, Emoji from other servers only where the setting
//! exists at all, and the replacement-style picker only while the mode
//! replaces anything.
//!
//! Two gaps. Every field draws its value rather than taking the caret, as
//! the rest of this port's inputs do, and the icon is an upload with no
//! file picker here.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};

use gryt_core::server_overview as so;

use crate::{icons, theme as t, ui, Client, Shared};

/// `max-w-80` on the pickers.
const PICKER: f32 = 320.0;

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.overview;
    let can_edit = view.permissions.iter().any(|p| p == so::NEEDS);

    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(if can_edit { so::HEADING_EDITABLE } else { so::HEADING_READONLY }),
        )
        .child(read_only(so::SERVER, &view.host))
        .child(field(so::DISPLAY_NAME, &s.display_name, so::DISPLAY_NAME_PLACEHOLDER, can_edit, 40.0))
        .child(field(so::DESCRIPTION, &s.description, so::DESCRIPTION_PLACEHOLDER, can_edit, 90.0))
        .child(icon_row(s, can_edit, cx));

    // `media` is absent from an older server, and the section with it.
    if let Some((checked, video)) = s.media {
        page = page.child(
            section(so::UPLOADS)
                .child(note(if checked { so::UPLOADS_SANDBOXED } else { so::UPLOADS_BARE }, t::TEXT))
                .child(switch_row(
                    "ov-video",
                    so::video_switch(video, s.video_profiles),
                    so::VIDEO_SWITCH,
                    can_edit && video,
                    cx,
                ))
                .child(note(if video { so::VIDEO_YES } else { so::VIDEO_NO }, t::MUTED)),
        );
    }

    // Absent on a server from before the setting, which then shows no switch.
    if let Some(on) = s.external_emojis {
        page = page.child(
            section(so::EXTERNAL_EMOJI)
                .child(switch_row("ov-emoji", on, so::EXTERNAL_EMOJI_SWITCH, can_edit, cx))
                .child(note(so::EXTERNAL_EMOJI_NOTE, t::MUTED)),
        );
    }

    page = page
        .child(
            section(so::LIMITS)
                .child(note(so::LIMITS_NOTE, t::TEXT))
                .child(field(so::AVATAR_MAX, &s.avatar_max_mb, "e.g. 5", can_edit, 40.0))
                .child(field(so::UPLOAD_MAX, &s.upload_max_mb, "e.g. 25", can_edit, 40.0))
                .child(field(so::EMOJI_MAX, &s.emoji_max_mb, "e.g. 5", can_edit, 40.0)),
        )
        .child({
            let mut profanity = section(so::PROFANITY)
                .child(note(so::PROFANITY_NOTE, t::TEXT))
                .child(picker(
                    "ov-profanity",
                    s.profanity.label(),
                    can_edit,
                    f32::MAX,
                    cx,
                ));
            if so::shows_censor_style(s.profanity) {
                profanity =
                    profanity.child(picker("ov-censor", s.censor.label(), can_edit, f32::MAX, cx));
            }
            profanity
        })
        .child({
            let mut spam = section(so::SPAM)
                .child(note(so::SPAM_NOTE, t::TEXT))
                .child(switch_row("ov-spam", s.spam_filter, so::SPAM_SWITCH, can_edit, cx));
            if s.spam_filter {
                spam = spam.child(picker(
                    "ov-sensitivity",
                    s.sensitivity.label(),
                    can_edit,
                    PICKER,
                    cx,
                ));
            }
            spam
        })
        .child(
            section(so::SYSTEM_CHANNEL)
                .child(note(so::SYSTEM_CHANNEL_NOTE, t::TEXT))
                .child(picker(
                    "ov-system",
                    &system_channel_label(view),
                    can_edit,
                    PICKER,
                    cx,
                )),
        )
        .child({
            let mut join = section(so::WHO_CAN_JOIN)
                .child(note(so::WHO_CAN_JOIN_NOTE, t::TEXT))
                .child(picker("ov-join", s.join.label(), can_edit, PICKER, cx));
            if so::shows_requests_note(s.join) {
                join = join.child(note(so::REQUESTS_NOTE, t::TEXT));
            }
            join
        })
        .child(
            section(so::LAN)
                .child(note(so::LAN_NOTE, t::TEXT))
                .child(switch_row("ov-lan", s.lan_open, so::LAN_SWITCH, can_edit, cx)),
        )
        .child(
            section(so::DISCOVERABILITY)
                .child(note(so::DISCOVERABILITY_NOTE, t::TEXT))
                .child(switch_row(
                    "ov-discoverable",
                    s.discoverable,
                    so::DISCOVERABILITY_SWITCH,
                    can_edit,
                    cx,
                )),
        );

    if s.saving {
        page = page.child(
            div()
                .flex()
                .justify_end()
                .text_size(px(t::TEXT_SM))
                .child(so::SAVING),
        );
    }
    page.into_any_element()
}

fn system_channel_label(view: &Shared) -> String {
    match view.overview.system_channel.as_deref() {
        None => so::SYSTEM_CHANNEL_AUTO_LABEL.to_string(),
        Some(id) => view
            .channels
            .iter()
            .find(|c| c.id == id)
            .map(|c| format!("#{}", c.name))
            .unwrap_or_else(|| so::SYSTEM_CHANNEL_AUTO_LABEL.to_string()),
    }
}

fn section(label: &str) -> gpui::Div {
    div()
        .flex()
        .w_full()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .font_family(t::FONT_BODY_SEMIBOLD)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::TEXT))
                .child(label.to_string()),
        )
}

fn note(text: &str, colour: u32) -> AnyElement {
    div()
        // A text run wraps at its container's width, and a flex column child
        // is as wide as its content without this.
        .w_full()
        .text_size(px(t::TEXT_XS))
        .line_height(px(t::TEXT_XS * 1.4))
        .text_color(rgb(colour))
        .child(text.to_string())
        .into_any_element()
}

fn read_only(label: &str, value: &str) -> AnyElement {
    section(label)
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::TEXT))
                .child(value.to_string()),
        )
        .into_any_element()
}

/// `TextField`, drawing its value rather than taking the caret.
fn field(label: &str, value: &str, placeholder: &str, can_edit: bool, height: f32) -> AnyElement {
    let empty = value.trim().is_empty();
    section(label)
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .min_h(px(height))
                .px_3()
                .py_2()
                .rounded(px(t::RADIUS_CONTROL))
                .bg(rgb(t::NEUTRAL_3))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .when(!can_edit, |d| d.opacity(0.5))
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                .child(if empty { placeholder.to_string() } else { value.to_string() }),
        )
        .into_any_element()
}

/// `Switch` with its label beside it. Locked reads at 50% rather than
/// vanishing, so you can see what the server decided.
fn switch_row(
    id: &'static str,
    on: bool,
    label: &str,
    can_edit: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .when(!can_edit, |d| d.opacity(0.5))
        .child(
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .w(px(36.0))
                .h(px(20.0))
                .rounded(px(10.0))
                .p(px(2.0))
                .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_6 }))
                .when(can_edit, |d| d.cursor_pointer())
                .child(
                    div()
                        .size(px(16.0))
                        .rounded(px(8.0))
                        .bg(rgb(t::NEUTRAL_12))
                        .when(on, |d| d.ml(px(16.0))),
                )
                .when(can_edit, |d| {
                    d.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_overview(id);
                            cx.notify();
                        }),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::TEXT))
                .child(label.to_string()),
        )
        .into_any_element()
}

/// `Select`, drawing its current option. The menu is its own row.
fn picker(
    id: &'static str,
    label: &str,
    can_edit: bool,
    max_w: f32,
    cx: &mut Context<Client>,
) -> AnyElement {
    let _ = cx;
    div()
        .id(id)
        .flex()
        .w_full()
        .items_center()
        .justify_between()
        .when(max_w.is_finite(), |d| d.max_w(px(max_w)))
        .h(px(40.0))
        .px_3()
        .rounded(px(t::RADIUS_CONTROL))
        .bg(rgb(t::NEUTRAL_3))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .when(!can_edit, |d| d.opacity(0.5))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::TEXT))
        .child(label.to_string())
        .child(icons::icon(icons::CARET_DOWN_FILL, 10.0, t::MUTED))
        .into_any_element()
}

fn icon_row(s: &crate::Overview, can_edit: bool, cx: &mut Context<Client>) -> AnyElement {
    let hint = so::icon_hint(s.uploading_icon, s.clearing_icon, can_edit);
    section("Icon")
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_none()
                        .size(px(64.0))
                        .rounded(px(t::RADIUS_MD))
                        .bg(rgb(t::tile_colour(&s.display_name)))
                        .child(icons::icon(icons::CAMERA_FILL, 20.0, t::ON_ACCENT)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(hint),
                        )
                        .children(can_edit.then(|| {
                            ui::button("ov-icon-clear", ui::Tone::Ghost, ui::Size::Small)
                                .flex_none()
                                .gap_1()
                                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 12.0, t::DANGER))
                                .child("Clear")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.say_not_ported("Clear server icon");
                                        cx.notify();
                                    }),
                                )
                        })),
                ),
        )
        .into_any_element()
}
