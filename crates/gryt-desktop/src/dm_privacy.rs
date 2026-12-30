use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::dm_privacy as dp;

use crate::{icons, theme as t, Shared};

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
                        .id("dm-privacy-read-more")
                        .underline()
                        .cursor_pointer()
                        .text_color(rgb(t::NEUTRAL_12))
                        .on_release(move |_, _, cx| cx.open_url(dp::doc_link(shape)))
                        .child(tr(dp::READ_MORE)),
                ),
        )
        .into_any_element()
}
