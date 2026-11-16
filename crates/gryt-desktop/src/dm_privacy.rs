//! `DirectMessagePrivacyNotice.tsx` and `dmKeyWarningToast.tsx`.
//!
//! The notice is `items-start gap-2` with `margin-bottom: 12px` and
//! `padding-inline: 2px`: a 14px shield nudged down 2px, then the sentence
//! at 12px in `--gryt-neutral-11` on 1.5 line height, ending in an
//! underlined Read more in `--gryt-neutral-12`.
//!
//! Quiet, and not dismissible. It is a standing property of the
//! conversation rather than an alert, so nothing here closes it.
//!
//! Where it sits is the one thing this port cannot copy. There it is above
//! the composer in the conversation, which has no body here yet, so it draws
//! under the card in the info panel instead — the same conversation, a
//! different place on screen.

use gpui::{div, prelude::*, px, AnyElement};
use crate::theme::{rgb};

use gryt_core::dm_privacy as dp;

use crate::{icons, theme as t, Shared};

/// What the keys came out as for the open conversation. Nothing computes a
/// real decision here: `packages/crypto` is out of this port's scope, so the
/// debug socket sets it and the default is the honest one.
pub fn notice(view: &Shared) -> AnyElement {
    let shape = dp::shape(view.dm_seal, view.dm_peer_in_clear.as_deref());
    let reason = dp::plaintext_reason(view.dm_seal, &view.dm_blocked);
    let text = dp::notice(shape, view.dm_peer_in_clear.as_deref(), reason);
    let glyph = if dp::shield_is_checked(shape) {
        icons::SHIELD_CHECK_FILL
    } else {
        icons::SHIELD_SLASH_FILL
    };

    div()
        .flex()
        .items_start()
        .gap_2()
        .mb_3()
        .px(px(2.0))
        .child(
            div()
                .flex_none()
                .mt(px(2.0))
                .child(icons::icon(glyph, 14.0, t::NEUTRAL_10)),
        )
        .child(
            // One `<p>` there, with the link inline at the end of the
            // sentence. GPUI styles a text run whole, so the link goes under
            // it rather than after it.
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .text_size(px(t::TEXT_XS))
                .line_height(px(t::TEXT_XS * 1.5))
                .text_color(rgb(t::NEUTRAL_11))
                .child(div().w_full().child(text))
                .child(
                    div()
                        .underline()
                        .text_color(rgb(t::NEUTRAL_12))
                        .child(dp::READ_MORE),
                ),
        )
        .into_any_element()
}
