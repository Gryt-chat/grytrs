//! `.gryt-settings-drawer`: both settings dialogs' rail as a drawer behind a menu button when the
//! window is too narrow for it. It slides on `PANEL` over a `rgba(8,9,12,.55)` scrim.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::{icons, panel_motion, theme as t, ui, Client};

/// `width: min(272px, 85%)`.
fn width(body: f32) -> f32 {
    272.0f32.min(0.85 * body)
}

/// The title row: the menu button, then the title over where you are.
pub fn header(title: gpui::Div, here: &str, cx: &mut Context<Client>) -> AnyElement {
    let button = ui::icon_button("settings-menu", ui::Tone::Ghost, ui::Size::Medium)
        .aria_label("Settings pages")
        .child(icons::icon(icons::LIST_BOLD, 18.0, t::TEXT))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.shared.lock().expect("ui state").settings_drawer_open = true;
            cx.notify();
        }));
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(button)
        .child(div().flex().flex_col().min_w_0().child(title).child(div().truncate().text_size(px(t::TEXT_XS)).text_color(gpui::rgb(t::MUTED)).child(here.to_string())))
        .into_any_element()
}

/// The page with the rail slid over it, `body_w` wide.
pub fn layer(open: bool, page: AnyElement, rail: AnyElement, body_w: f32, cx: &mut Context<Client>) -> AnyElement {
    let shut = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").settings_drawer_open = false;
        cx.notify();
    });
    let a = panel_motion::drawer(open);
    let mut layer = div().relative().flex().flex_1().min_h_0().min_w_0().overflow_hidden().child(page);
    if a > 0.001 {
        let w = width(body_w);
        let close = ui::icon_button("settings-menu-close", ui::Tone::Primary, ui::Size::Medium)
            .aria_label("Close menu")
            .child(icons::icon(icons::LIST_BOLD, 18.0, t::ACCENT_11))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.shared.lock().expect("ui state").settings_drawer_open = false;
                cx.notify();
            }));
        layer = layer
            .child(div().id("settings-scrim").absolute().inset_0().bg(gpui::rgba(0x08090c8c)).opacity(a).on_mouse_down(MouseButton::Left, shut))
            .child(
                div()
                    .id("settings-drawer")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-w * (1.0 - a)))
                    .w(px(w))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px(px(12.0))
                    .py(px(16.0))
                    .bg(gpui::rgb(t::NEUTRAL_3))
                    .border_r_1()
                    .border_color(gpui::rgba(t::NEUTRAL_A4))
                    .shadow_lg()
                    .occlude()
                    .child(div().flex().items_center().gap_2().child(close).child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child("Settings")))
                    .child(rail),
            );
    }
    layer.into_any_element()
}
