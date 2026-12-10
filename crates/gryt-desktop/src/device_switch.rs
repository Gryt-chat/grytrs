use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::{icons, theme as t, ui, Client, Shared};

pub use gryt_session::state::DeviceSwitch as Switch;

pub const TITLE: &str = "Device Switch Detected";
pub const BODY: &str =
    "You\u{2019}ve been disconnected because you joined from another device.";
pub const NOTE: &str =
    "Only one device can be connected to voice at a time. You can rejoin from any device.";

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let switch = view.device_switch.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_device_switch());

    let card = div()
        .relative()
        .flex()
        .flex_col()
        .w(px(450.0))
        .max_w_full()
        .items_center()
        .gap_4()
        .p_4()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .mb_2()
                .child(icons::icon(icons::WARNING_FILL, 24.0, 0xffa500))
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::WARNING_9))
                        .child(TITLE),
                ),
        )
        .child(
            div()
                .text_size(px(16.0))
                .text_align(gpui::TextAlign::Center)
                .text_color(rgb(t::MUTED))
                .child(BODY),
        )
        .children(switch.new_device.as_ref().map(|who| {
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(t::radius_md()))
                .bg(rgb(t::NEUTRAL_3))
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_medium())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::MUTED))
                        .child("New connection from:"),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_family(t::font_body_medium())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(who.clone()),
                )
        }))
        .child(
            div()
                .mt_2()
                .text_size(px(t::TEXT_SM))
                .text_align(gpui::TextAlign::Center)
                .text_color(rgb(t::MUTED))
                .child(NOTE),
        )
        .child(
            ui::button("device-switch-ok", ui::Tone::Primary, ui::Size::Small)
                .mt_2()
                .child(crate::ui::lift("Got it"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_device_switch();
                        cx.notify();
                    }),
                ),
        )
        .child(
            ui::icon_button("device-switch-close", ui::Tone::Ghost, ui::Size::XSmall)
                .aria_label("Close")
                .absolute()
                .top(px(12.0))
                .right(px(12.0))
                .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_device_switch();
                        cx.notify();
                    }),
                ),
        );

    Some(
        div()
            .id("device-switch-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(crate::theme::rgba(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}
