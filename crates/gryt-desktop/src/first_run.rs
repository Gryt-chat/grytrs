//! `AuthLoadingOverlay` and `Welcome`. The port has no account sign-in to
//! wait for and no stored settings to remember the welcome in, so both open
//! from the debug socket.

use crate::identity_prompts::{backdrop, popup};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Animation, AnimationExt, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::first_run as fr;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Default)]
pub struct State {
    /// When the splash opened, and what the accounts check found.
    pub splash: Option<(i64, Option<fr::Reach>)>,
    pub welcome: bool,
}

fn logo() -> Arc<gpui::Image> {
    static LOGO: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    LOGO.get_or_init(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, include_bytes!("../assets/logo.svg").to_vec())))
        .clone()
}

const RAIL: f32 = 168.0;
const RUNNER: f32 = RAIL * 0.4;

/// `AuthLoadingOverlay`: the whole window on `--gryt-bg`, the logo, a hairline
/// with a runner crossing it, and one line under it.
pub fn splash(view: &Shared) -> Option<AnyElement> {
    let (since, reach) = view.first_run.splash?;
    let slow = crate::now_ms() - since >= fr::SLOW_AFTER_MS;
    let runner = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(RUNNER))
        .rounded_full()
        .bg(rgb(t::ACCENT))
        .with_animation(
            "splash-runner",
            Animation::new(std::time::Duration::from_millis(1400)).repeat().with_easing(gpui::ease_in_out),
            |d, delta| d.left(px(-RUNNER + delta * RUNNER * 3.5)),
        );
    Some(
        div()
            .id("auth-loading-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(t::BG))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().text_size(px(36.0)).line_height(px(40.0)).text_color(rgb(t::TEXT)).child("Gryt"))
                            .child(gpui::img(logo()).size(px(48.0))),
                    )
                    .child(div().relative().w(px(RAIL)).h(px(2.0)).overflow_hidden().rounded_full().bg(rgb(t::BORDER)).child(runner))
                    .child(
                        div()
                            .min_h(px(40.0))
                            .max_w(px(352.0))
                            .text_size(px(t::TEXT_SM))
                            .line_height(px(t::TEXT_SM * 1.5))
                            .text_color(rgb(t::MUTED))
                            .text_center()
                            .child(fr::splash_line(reach, slow)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(12.0))
                    .left(px(16.0))
                    .font_family(t::font_mono())
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .opacity(0.5)
                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
            )
            .into_any_element(),
    )
}

fn close(c: &Client) {
    c.shared.lock().expect("ui state").first_run.welcome = false;
}

/// `Welcome`, 27rem: a message from Sivert rather than a dialog with a title.
pub fn welcome(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.first_run.welcome {
        return None;
    }
    let x = ui::icon_button("welcome-x", ui::Tone::Ghost, ui::Size::Small)
        .aria_label("Close")
        .absolute()
        .top_3()
        .right_3()
        .child(icons::icon(icons::X_REGULAR, 16.0, t::TEXT))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            close(this);
            cx.notify();
        }));
    let header = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .pr(px(40.0))
        .child(ui::avatar(fr::WELCOME_FROM, Some(logo()), 40.0))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(fr::WELCOME_FROM))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(fr::WELCOME_ROLE)),
        );
    let bubble = div()
        .px_4()
        .py_3()
        .rounded(px(t::radius_xl()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_size(px(t::TEXT_SM))
        .line_height(px(24.0))
        .text_color(rgb(t::TEXT))
        .children(fr::WELCOME.iter().enumerate().map(|(i, p)| div().when(i > 0, |d| d.mt(px(10.0))).child(*p)));
    let buttons = div()
        .flex()
        .gap_2()
        .child(
            ui::button("welcome-tour", ui::Tone::Primary, ui::Size::Medium)
                .gap_2()
                .child(icons::icon(icons::SIGNPOST_REGULAR, 18.0, t::ON_ACCENT))
                .child(crate::ui::lift(fr::SHOW_ME))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    close(this);
                    let size = window.viewport_size();
                    crate::tour::start(&mut this.shared.lock().expect("ui state"), (f32::from(size.width), f32::from(size.height)));
                    cx.notify();
                })),
        )
        .child(ui::button("welcome-skip", ui::Tone::Ghost, ui::Size::Medium).child(fr::LOOK_MYSELF).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                close(this);
                cx.notify();
            }),
        ));
    // `isSignedIn === false`, which is always the case here: the port has no
    // account sign-in.
    let link = div()
        .flex()
        .flex_wrap()
        .gap_1()
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::MUTED))
        .child(fr::OTHER_DEVICE)
        .child(
            div()
                .id("welcome-link")
                .cursor_pointer()
                .text_color(rgb(t::ACCENT))
                .underline()
                .child(fr::LINK_OTHER)
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    st.first_run.welcome = false;
                    st.linking.link = Some(crate::linking::NewDevice::Warn);
                    drop(st);
                    cx.notify();
                })),
        );
    Some(backdrop("welcome", popup(432.0).relative().child(x).child(header).child(bubble).child(buttons).child(link)))
}
