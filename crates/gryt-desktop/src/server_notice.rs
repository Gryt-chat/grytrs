use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::server_notice as sn;

const KEY: &str = "gryt.dismissedNotices";

pub fn restore(shared: &std::sync::Arc<std::sync::Mutex<Shared>>) {
    let saved: Vec<String> = crate::local_store::get_item(KEY).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    shared.lock().expect("ui state").server_notices.restore(saved);
}

pub fn save(st: &Shared) {
    if let Ok(text) = serde_json::to_string(&st.server_notices.dismissed_keys()) {
        crate::local_store::set_item(KEY, text);
    }
}

pub fn panel(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.host.is_empty() {
        return None;
    }
    let notice = view.server_notices.get(&view.host)?.clone();
    let copy = sn::copy(&notice);
    let (before, name, after) = sn::from_line(&sn::server_label(&view.server, &view.host));
    let (action_label, action_href) = copy.action;
    let (more_label, more_href) = copy.more;
    let kind = notice.kind();

    Some(
        div()
            .relative()
            .flex()
            .items_start()
            .gap_3()
            .mx_3()
            .mt_2()
            .pl(px(16.0 + 2.0))
            .pr_4()
            .py_3()
            .rounded(px(t::radius_md()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::WARNING_3))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.0))
                    .bg(rgb(t::WARNING_11)),
            )
            .child(div().flex_none().mt(px(2.0)).child(icons::icon(icons::WARNING_FILL, 16.0, t::WARNING_11)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::NEUTRAL_11))
                            .child(ui::with_bold(before, &name, after, t::TEXT)),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(t::TEXT_SM))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(copy.title),
                    )
                    .child(div().mt(px(2.0)).text_size(px(t::TEXT_SM)).child(copy.body))
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::NEUTRAL_11))
                            .child(copy.detail),
                    )
                    .child(
                        div()
                            .mt(px(10.0))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                ui::button("notice-action", ui::Tone::Primary, ui::Size::XSmall)
                                    .child(action_label)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_, _, _, cx| cx.open_url(action_href)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("notice-more")
                                    .cursor_pointer()
                                    .text_size(px(t::TEXT_XS))
                                    .text_color(rgb(t::NEUTRAL_11))
                                    .underline()
                                    .child(more_label)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_, _, _, cx| cx.open_url(more_href)),
                                    ),
                            ),
                    ),
            )
            .child(
                ui::icon_button("notice-dismiss", ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label("Dismiss")
                    .flex_none()
                    .child(icons::icon(icons::X_REGULAR, 14.0, t::MUTED))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_server_notice(kind);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}
