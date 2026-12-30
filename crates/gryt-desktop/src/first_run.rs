use gryt_core::lang::tr;
use crate::identity_prompts::{backdrop, popup};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Animation, AnimationExt, Context};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::first_run as fr;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Default)]
pub struct State {
    pub splash: Option<(i64, Option<fr::Reach>)>,
    pub settled: Option<i64>,
    pub welcome: bool,
}

const SEEN_KEY: &str = "gryt.hasSeenWelcome";
const FADE_MS: f32 = 450.0;

pub fn launched(st: &mut Shared, now: i64) {
    st.first_run.splash = Some((now, None));
    st.first_run.welcome = crate::local_store::get_item(SEEN_KEY).as_deref() != Some("true");
    st.first_run.settled = (!st.first_run.welcome).then_some(now);
}

// The first launch stays on the splash until it can greet you in your own language, or five seconds.
pub fn tick(st: &mut Shared, now: i64) {
    if !st.first_run.welcome {
        return;
    }
    if let (Some((since, _)), None) = (st.first_run.splash, st.first_run.settled) {
        if !gryt_core::lang::download::settling() || now - since >= fr::SLOW_AFTER_MS {
            st.first_run.settled = Some(now);
        }
    }
}

pub fn complete_welcome(st: &mut Shared) {
    st.first_run.welcome = false;
    crate::local_store::set_item(SEEN_KEY, "true".into());
}

pub fn logo() -> Arc<gpui::Image> {
    static LOGO: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    LOGO.get_or_init(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, include_bytes!("../assets/logo.svg").to_vec())))
        .clone()
}

const RAIL: f32 = 168.0;
const RUNNER: f32 = RAIL * 0.4;

pub fn splash(view: &Shared) -> Option<AnyElement> {
    let (since, reach) = view.first_run.splash?;
    let now = crate::now_ms();
    let slow = now - since >= fr::SLOW_AFTER_MS;
    let opacity = match view.first_run.settled {
        Some(at) => {
            let ms = if gryt_core::spring::reduced() { 150.0 } else { FADE_MS };
            if (now - at) as f32 >= ms {
                return None;
            }
            1.0 - crate::call_motion::tween(at, ms, now, t::motion_ease_in_out)
        }
        None => 1.0,
    };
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
            .opacity(opacity)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(t::BG))
            .when(view.first_run.settled.is_none(), |d| d.occlude())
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
                            .children((!view.first_run.welcome).then(|| fr::splash_line(reach, slow))),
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
                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
            )
            .into_any_element(),
    )
}

fn close(c: &Client) {
    complete_welcome(&mut c.shared.lock().expect("ui state"));
}

pub fn welcome(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.first_run.welcome {
        return None;
    }
    let x = ui::icon_button("welcome-x", ui::Tone::Ghost, ui::Size::Small)
        .aria_label(tr("Close"))
        .absolute()
        .top_3()
        .right_3()
        .child(icons::icon(icons::X_REGULAR, 16.0, t::TEXT))
        .on_release(cx.listener(|this, _, _, cx| {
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
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr(fr::WELCOME_ROLE))),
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
        .children(fr::WELCOME.iter().enumerate().map(|(i, p)| div().when(i > 0, |d| d.mt(px(10.0))).child(crate::chat::with_emoji(tr(*p)))));
    let buttons = div()
        .flex()
        .gap_2()
        .child(
            ui::button("welcome-tour", ui::Tone::Primary, ui::Size::Medium)
                .gap_2()
                .child(gpui::img(logo()).flex_none().size(px(18.0)))
                .child(crate::ui::lift(tr(fr::GET_A_TOUR)))
                .on_release(cx.listener(|this, _, _, cx| {
                    close(this);
                    crate::tour::start(&mut this.shared.lock().expect("ui state"));
                    cx.notify();
                })),
        )
        .child(ui::button("welcome-skip", ui::Tone::Ghost, ui::Size::Medium).child(tr(fr::LOOK_MYSELF)).on_release(
            cx.listener(|this, _, _, cx| {
                close(this);
                cx.notify();
            }),
        ));
    Some(backdrop("welcome", popup(432.0).relative().child(x).child(header).child(bubble).child(buttons)))
}
