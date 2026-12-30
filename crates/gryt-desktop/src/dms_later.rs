use gryt_core::lang::{Msg, msg, tr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{div, prelude::*, px, AnimationExt, AnyElement, Context, MouseButton};

use crate::theme as t;
use crate::Client;

const TEXT: Msg = msg("Direct messages open once you\u{2019}ve joined a server. That\u{2019}s where you\u{2019}ll meet people to talk to.");

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

pub fn close_if_open() -> bool {
    OPEN.swap(false, Relaxed)
}

// The rail's DM spot before any server is joined. A click opens the popover, and another click keeps it open.
pub fn trigger(cx: &mut Context<Client>) -> AnyElement {
    div()
        .id("dms-later")
        .flex()
        .items_center()
        .justify_center()
        .size(px(t::ICON_MD))
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label(tr("Direct messages"))
        .aria_expanded(is_open())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _, _, cx| {
                OPEN.store(true, Relaxed);
                cx.notify();
            }),
        )
        .child(crate::icons::icon(crate::icons::CHATS_TEARDROP_FILL, 20.0, t::MUTED))
        .into_any_element()
}

// Drawn beside the cached rail rather than in it, level with the trigger below the rail's pt_2.
pub fn popover(cx: &mut Context<Client>) -> Option<AnyElement> {
    if !is_open() {
        return None;
    }
    let spring = gpui::Animation::new(t::once(std::time::Duration::from_millis(t::DUR_SPRING_MS))).with_easing(t::ease_spring);
    let card = crate::ui::popover("dms-later-popover")
        .w(px(320.0))
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            OPEN.store(false, Relaxed);
            cx.notify();
        }))
        .child(crate::ui::popover_title(tr("Direct messages")))
        .child(crate::ui::popover_description(tr(TEXT)))
        .with_animation("dms-later-in", spring, |d, v| d.opacity(v.clamp(0.0, 1.0)));
    Some(
        gpui::deferred(div().absolute().top(px(8.0)).left(gpui::relative(1.0)).pl(px(8.0)).child(card))
            .with_priority(1)
            .into_any_element(),
    )
}
