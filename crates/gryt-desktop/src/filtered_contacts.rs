//! `FilteredContacts.tsx`: what the app held back against your contact
//! settings (GRYT-1470).
//!
//! Quiet on purpose. No badge, closed until opened, and gone once nothing is
//! in it, so somebody who never gets held-back mail never sees this at all.
//!
//! `px-2 pb-2` around a toggle at `mt-2 px-2 py-1` in `--gryt-radius-md`:
//! "Filtered", a hairline rule taking the room, the count in tabular figures
//! at 70%, then the caret. Open, a note at `px-2` and one ghost button per
//! row — the name at 14px over what they did and which server, at 12px in
//! `--gryt-muted` — then Clear on its own.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::contact_filter::{self as filter, Item};

use crate::{icons, theme as t, ui, Client, Shared};

pub fn strip(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.filtered.is_empty() {
        return None;
    }
    let expanded = view.filtered_expanded;
    let n = view.filtered.len();

    let mut body = div().flex().flex_col().px_2().pb_2().child(
        div()
            .id("dm-filtered")
            .mt_2()
            .flex()
            .w_full()
            .items_center()
            .gap_2()
            .rounded(px(t::radius_md()))
            .px_2()
            .py_1()
            .cursor_pointer()
            .text_size(px(t::TEXT_XS))
            .font_family(t::font_body_semibold())
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(t::MUTED))
            .hover(|d| d.text_color(rgb(t::TEXT)))
            .child(div().flex_none().child("Filtered"))
            .child(
                div()
                    .h(px(1.0))
                    .min_w(px(8.0))
                    .flex_1()
                    .bg(rgb(t::BORDER)),
            )
            .child(div().flex_none().opacity(0.7).child(n.to_string()))
            .child(icons::icon(
                if expanded { icons::CARET_DOWN_FILL } else { icons::CARET_RIGHT_FILL },
                10.0,
                t::MUTED,
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.toggle_filtered();
                    cx.notify();
                }),
            ),
    );

    if expanded {
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .pt_1()
                .child(
                    div()
                        .px_2()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(filter::FILTERED_NOTE),
                )
                .children(
                    view.filtered
                        .iter()
                        .map(|item| row(item, cx))
                        .collect::<Vec<_>>(),
                )
                .child(
                    ui::button("dm-filtered-clear", ui::Tone::Ghost, ui::Size::Small)
                        .flex_none()
                        .self_start()
                        .child(crate::ui::lift("Clear"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.clear_filtered();
                                cx.notify();
                            }),
                        ),
                ),
        );
    }

    Some(body.into_any_element())
}

fn row(item: &Item, cx: &mut Context<Client>) -> AnyElement {
    let id = format!("{}|{}|{}", item.host, item.conversation_id, item.kind.as_str());
    let name = item
        .from_name
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| filter::SOMEBODY.to_string());
    // `servers[item.host]?.name || item.host`, which the feeds store answers
    // for any server rather than only the one on screen.
    let server = crate::dm_feeds::store().name(&item.host);
    let under = format!("{} · {}", filter::summary(item), server);
    let open = (item.host.clone(), item.conversation_id.clone());

    ui::button(
        gpui::SharedString::from(format!("dm-filtered-{id}")),
        ui::Tone::Ghost,
        ui::Size::Medium,
    )
    .w_full()
    .justify_start()
    .overflow_hidden()
    .child(
        div()
            .flex()
            .min_w(px(0.0))
            .flex_col()
            .items_start()
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(t::TEXT_SM))
                    .child(name),
            )
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(under),
            ),
    )
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            // `admitConversation` then open it: letting one in is what tells
            // the guard this conversation is wanted.
            this.admit_filtered(&open.0, &open.1);
            cx.notify();
        }),
    )
    .into_any_element()
}
