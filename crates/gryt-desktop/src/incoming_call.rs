//! `IncomingCallCard.tsx`: somebody is ringing.
//!
//! A card rather than a dialog, and it has no dismiss: the server withdraws
//! every ring it starts, and a closed ring still rings.
//!
//! `fixed bottom-4 right-4`, 288px wide, `--gryt-radius-lg` on
//! `--gryt-surface-raised` behind a `--gryt-border` border at `p-4` with
//! `gap-3`. A medium avatar, the conversation's title over "N is calling",
//! then Answer and Decline splitting the row. It sits one step above the
//! toasts, which share this corner — one covered Decline in testing
//! (GRYT-1759).

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::{icons, images, theme as t, ui, Client, Shared};

/// `IncomingCall` plus what the card needs resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ringing {
    pub conversation_id: String,
    pub from_id: String,
    pub from_nickname: String,
    /// What the conversation is called, so a group says its name rather than
    /// one member's.
    pub title: String,
}

const AVATAR: f32 = 36.0;

pub fn card(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let call = view.ringing.clone()?;
    Some(
        div()
            .absolute()
            .right_4()
            .bottom_4()
            .flex()
            .w(px(288.0))
            .flex_col()
            .gap_3()
            .rounded(px(t::radius_lg()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE_RAISED))
            .p_4()
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        match crate::owls::designed_for(&call.from_nickname, view.worn_of(&call.from_id))
                            .or_else(|| view.avatar_url(&call.from_id).and_then(|url| images::cache().get(&url)))
                        {
                            Some(image) => img(image)
                                .flex_none()
                                .size(px(AVATAR))
                                .rounded(px(AVATAR / 2.0))
                                .into_any_element(),
                            None => div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .size(px(AVATAR))
                                .rounded(px(AVATAR / 2.0))
                                .bg(rgb(t::tile_colour(&call.from_id)))
                                .text_size(px(AVATAR * 0.4))
                                .text_color(rgb(t::ON_ACCENT))
                                .child(crate::ui::owl_fill(&call.from_nickname))
                                .into_any_element(),
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .font_family(t::font_body_medium())
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(t::TEXT))
                                    .child(call.title.clone()),
                            )
                            // Says who, because in a group the title is the
                            // group's name and "somebody is calling" is not
                            // enough to decide whether to pick up.
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(t::TEXT_XS))
                                    .text_color(rgb(t::MUTED))
                                    .child(format!("{} is calling", call.from_nickname)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        ui::button("call-answer", ui::Tone::Primary, ui::Size::Small)
                            .flex_1()
                            .justify_center()
                            .gap_2()
                            .child(icons::icon(icons::PHONE_FILL, 14.0, t::ON_ACCENT))
                            .child(crate::ui::lift("Answer"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.answer_call();
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        ui::button("call-decline", ui::Tone::Ghost, ui::Size::Small)
                            .flex_1()
                            .justify_center()
                            .gap_2()
                            .child(icons::icon(icons::PHONE_X_FILL, 14.0, t::MUTED))
                            .child(crate::ui::lift("Decline"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.decline_call();
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .into_any_element(),
    )
}
