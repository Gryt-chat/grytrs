//! `DmSpaceList.tsx`: one row per conversation.
//!
//! Never grouped by person — the client is not told whether the same nickname
//! on another server is the same person (GRYT-1134), which is also why a name
//! on two rows says which server each one is on.
//!
//! A row is `gap: 12, padding: "10px 12px"` at `--gryt-radius-lg`, on
//! `--gryt-accent` with `--gryt-on-accent` text when it is the open one and
//! transparent otherwise, hovering to `--gryt-neutral-3`. A hidden row is the
//! same row at 55%, named rather than dimmed for a screen reader. The face is
//! 40px with a presence dot cut out of its bottom-right corner by the row's
//! own colour — absent rather than grey when there is no data (GRYT-1467).
//!
//! The name is 15px, weight 700 while unread and 500 otherwise, with the
//! server after it when the name clashes, then the pin and the stamp on the
//! right at 12px in tabular figures. Under it, the preview at 13px and the
//! unread pill.
//!
//! Two things are not here. `GroupFace` is its own component and draws a grid
//! of up to four faces; a group gets the same disc as a person for now. And
//! the pinned group is a `Reorder.Group` there — the pins store keeps the
//! order and `Pins::reorder` is ready, but no row is draggable yet.

use gpui::{div, img, prelude::*, px, rgb, rgba, AnyElement, Context, MouseButton};

use gryt_core::dm::{conversation_title, Entry};
use gryt_core::dm_rows::{self, Stamp};

use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

const FACE: f32 = 40.0;

/// `when`: a time today, a weekday, then a date.
fn stamp(last_message_at: Option<&str>, now_ms: i64) -> String {
    let Some(at) = last_message_at else { return String::new() };
    let Some(ms) = gryt_core::protocol::iso_to_ms(at) else {
        return String::new();
    };
    match dm_rows::stamp_kind(last_message_at, now_ms) {
        Stamp::Time => crate::at_format(ms, "%H:%M"),
        Stamp::Weekday => crate::at_format(ms, "%a"),
        Stamp::Date => crate::at_format(ms, "%-d %b"),
        Stamp::None => String::new(),
    }
}

pub fn list(
    view: &Shared,
    entries: &[Entry],
    hidden: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let clashes = gryt_core::dm_rows::clashes(entries);
    let now = crate::now_ms();
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .children(
            entries
                .iter()
                .map(|e| row(view, e, hidden, clashes.contains(&conversation_title(&e.conversation)), now, cx))
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

fn row(
    view: &Shared,
    entry: &Entry,
    hidden: bool,
    clash: bool,
    now: i64,
    cx: &mut Context<Client>,
) -> AnyElement {
    let c = &entry.conversation;
    let title = conversation_title(c);
    let id = c.conversation_id.clone();
    let selected = view.dm_open.as_deref() == Some(id.as_str());
    let unread = view.unread.get(&id).copied().unwrap_or(0);
    let pinned = view
        .dm_pins
        .is_pinned(&dm_rows::pin_for(entry, &view.me));

    // `unselectedMuted`: a row with something waiting reads a step brighter.
    let muted = if selected {
        rgba(0x0c0a20b3)
    } else if unread > 0 {
        rgba((t::NEUTRAL_11 << 8) | 0xff)
    } else {
        rgba((t::NEUTRAL_10 << 8) | 0xff)
    };
    let ink = if selected { t::ON_ACCENT } else { t::TEXT };

    let preview = view
        .dm_previews
        .get(&dm_rows::preview_key(&entry.host, &id))
        .cloned()
        .unwrap_or_else(|| dm_rows::no_preview_line(entry));

    let open_id = id.clone();
    ui::button(
        gpui::SharedString::from(format!("dm-{}-{id}", entry.host)),
        if selected { ui::Tone::Primary } else { ui::Tone::Ghost },
        ui::Size::Small,
    )
    .w_full()
    .h_auto()
    .items_center()
    .justify_start()
    .gap_3()
    .px_3()
    .py(px(10.0))
    .rounded(px(t::RADIUS_LG))
    // Named rather than dimmed for a screen reader, which has no opacity —
    // there is no screen reader here, so this is the dim half only.
    .when(hidden && !selected, |d| d.opacity(0.55))
    .child(face(view, entry, selected, cx))
    .child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(15.0))
                            .font_family(if unread > 0 {
                                t::FONT_BODY_SEMIBOLD
                            } else {
                                t::FONT_BODY_MEDIUM
                            })
                            .font_weight(if unread > 0 {
                                gpui::FontWeight::BOLD
                            } else {
                                gpui::FontWeight::MEDIUM
                            })
                            .text_color(rgb(ink))
                            .child(emoji::shortcodes(&title).into_owned()),
                    )
                    // A 1:1 whose name is on another row names its server.
                    .children(clash.then(|| {
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child(format!("\u{b7} {}", server_name(view, &entry.host)))
                    }))
                    .child(
                        div()
                            .ml_auto()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .children(pinned.then(|| {
                                icons::icon(icons::PUSH_PIN_FILL, 12.0, t::MUTED)
                            }))
                            .child(stamp(c.last_message_at.as_deref(), now)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(13.0))
                            .text_color(muted)
                            .child(emoji::shortcodes(&preview).into_owned()),
                    )
                    .children((unread > 0).then(|| ui::badge(unread, false))),
            ),
    )
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            this.open_dm(&open_id);
            cx.notify();
        }),
    )
    .into_any_element()
}

fn server_name(view: &Shared, host: &str) -> String {
    if view.host == host && !view.server.is_empty() {
        view.server.clone()
    } else {
        host.to_string()
    }
}

/// The 40px face, with the other party's presence cut out of its corner.
fn face(view: &Shared, entry: &Entry, selected: bool, cx: &mut Context<Client>) -> AnyElement {
    let _ = cx;
    let c = &entry.conversation;
    let who = c.other.clone().unwrap_or_default();
    // `GroupFace` is its own component, a grid of up to four. A group takes
    // the same disc as a person until that row lands.
    let seed = if c.is_group() { &c.conversation_id } else { &who.server_user_id };
    let named = conversation_title(c);
    let initial = t::initial(if c.is_group() { &named } else { &who.nickname });

    let disc = match view
        .avatar_url(&who.server_user_id)
        .and_then(|url| images::cache().get(&url))
    {
        Some(image) => img(image)
            .flex_none()
            .size(px(FACE))
            .rounded(px(FACE / 2.0))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(FACE))
            .rounded(px(FACE / 2.0))
            .bg(rgb(t::tile_colour(seed)))
            .text_size(px(FACE * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(initial)
            .into_any_element(),
    };

    // `PresenceDot`, only for a 1:1 and only with data. Absent rather than
    // grey when there is none (GRYT-1467).
    let presence = (!c.is_group())
        .then(|| {
            view.members
                .iter()
                .find(|m| m.id == who.server_user_id)
                .map(|m| m.presence.clone())
        })
        .flatten();

    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc)
        .children(presence.map(|p| {
            div()
                .absolute()
                .right(px(-1.0))
                .bottom(px(-1.0))
                .p(px(3.0))
                .rounded_full()
                // Cut out of the face by the row's own colour.
                .bg(rgb(if selected { t::ACCENT_9 } else { t::NEUTRAL_2 }))
                .child(
                    div()
                        .size(px(10.0))
                        .rounded(px(5.0))
                        .bg(rgb(t::presence_colour(&p))),
                )
        }))
        .into_any_element()
}
