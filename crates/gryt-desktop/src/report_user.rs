//! `ReportUserDialog`: reporting a person, drawn as `ConfirmDialog` with a
//! reason field and the offer to block.

use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{
    div, prelude::*, px, AnyElement, Context, MouseButton,
};
use crate::theme::{rgb, rgba};
use gryt_core::report_user as ru;

pub fn dialog(
    view: &Shared,
    field: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let draft = view.report_user.as_ref()?;
    let reason = field.read(cx).text().to_string();
    let can_submit = ru::can_submit(&reason);
    let already = ru::is_blocked(&view.blocked, &draft.target.server_user_id);
    let nick = draft.target.nickname.clone();
    let also_block = draft.also_block;

    let reason_col = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(t::TEXT_XS)).child(ru::FIELD_LABEL))
        .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(field.clone()))
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(ru::counter(&reason)),
        );

    let block_row = (!already).then(|| {
        div()
            .id("report-user-block")
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(t::TEXT_SM))
            .cursor_pointer()
            .child(checkbox(also_block))
            .child(ru::BLOCK_LABEL)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.toggle_report_user_block();
                    cx.notify();
                }),
            )
    });

    Some(
        div()
            .id("report-user")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(512.0))
                    .max_w_full()
                    .p(px(20.0))
                    .rounded(px(t::radius_surface()))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(
                        div()
                            .text_size(px(t::TEXT_LG))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(ru::title(&nick)),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(t::TEXT_SM))
                            .line_height(px(24.0))
                            .text_color(rgb(t::MUTED))
                            .child(ru::description(&nick)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .mt_4()
                            .child(reason_col)
                            .children(block_row),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_3()
                            .mt_4()
                            .child(
                                ui::button("report-user-no", ui::Tone::Neutral, ui::Size::Small)
                                    .child(crate::ui::lift("Cancel"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            this.close_report_user(window, cx);
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .child(
                                ui::button("report-user-yes", ui::Tone::Primary, ui::Size::Small)
                                    .when(!can_submit, |d| d.opacity(0.4))
                                    .child(crate::ui::lift(ru::CONFIRM))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, window, cx| {
                                            if can_submit {
                                                this.submit_report_user(window, cx);
                                            }
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

/// `Checkbox`: an 18px box going accent when ticked.
fn checkbox(checked: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(rgb(if checked { t::ACCENT_9 } else { t::NEUTRAL_7 }))
        .when(checked, |d| d.bg(rgb(t::ACCENT_9)))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}
