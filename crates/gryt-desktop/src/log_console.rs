use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, MouseButton};

use crate::theme::rgb;
use crate::{theme as t, ui, Client};

static OPEN: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicU32 = AtomicU32::new(0);

pub fn toggle(cx: &mut Context<Client>) {
    let open = !OPEN.fetch_xor(true, Ordering::Relaxed);
    let run = OPENED.fetch_add(1, Ordering::Relaxed) + 1;
    cx.notify();
    if open {
        cx.spawn(async move |this, cx| {
            while OPENED.load(Ordering::Relaxed) == run && this.update(cx, |_, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
    }
}

pub fn panel(cx: &mut Context<Client>) -> Option<AnyElement> {
    if !OPEN.load(Ordering::Relaxed) {
        return None;
    }
    let mut lines = crate::log_capture::recent();
    lines.reverse();
    let all = lines.join("\n");
    let button = |id: &'static str, label: &'static str| ui::button(id, ui::Tone::Neutral, ui::Size::XSmall).flex_none().child(label);
    let header = div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().flex_1().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).child("Log"))
        .child(button("log-console-copy", "Copy").on_mouse_down(MouseButton::Left, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(all.clone()))))
        .child(button("log-console-close", "Close").on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| toggle(cx))));
    let body = div()
        .id("log-console-lines")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px_3()
        .py_2()
        .font_family(t::font_mono())
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::TEXT))
        .children(lines.into_iter().map(|l| div().line_height(px(16.0)).child(l)));
    Some(
        div()
            .id("log-console")
            .occlude()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(320.0))
            .flex()
            .flex_col()
            .bg(rgb(t::SURFACE))
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .child(header)
            .child(body)
            .into_any_element(),
    )
}
