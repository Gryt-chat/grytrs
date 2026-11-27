//! `UpdatesSettings` and `UpdateControls` from `aboutSettings.tsx`: the running version, the
//! automatic updates and beta switches, what the updater last said, and the one button.
//! Gryt's Built-in server switch is left out, since GrytRS has no slim build.

use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::theme::{rgb, rgba};
use crate::updater::{self, State};
use crate::{icons, theme as t, ui, Client};

/// The beta switch asks first: `Some(true)` while asking to turn it on.
static PENDING: Mutex<Option<bool>> = Mutex::new(None);

fn chip(text: impl Into<gpui::SharedString>, warning: bool) -> gpui::Div {
    let base = div().px_2().py(px(2.0)).rounded_full().border_1().text_size(px(t::TEXT_XS)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM);
    if warning {
        base.border_color(rgb(t::WARNING_6)).bg(rgb(t::WARNING_3)).text_color(rgb(t::WARNING_11)).child(text.into())
    } else {
        base.border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE_RAISED)).font_family(t::font_mono()).child(text.into())
    }
}

fn medium(text: &'static str) -> gpui::Div {
    div().font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(text)
}

fn switch_row(id: &'static str, title: &'static str, line: &'static str, on: bool, flip: fn(bool), cx: &mut Context<Client>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().flex().flex_col().gap_1().child(medium(title)).child(div().text_color(rgb(t::MUTED)).child(line)))
        .child(ui::switch(id, on).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _, _, cx| {
                flip(!on);
                cx.notify();
            }),
        ))
}

/// The line under the switches and its glyph.
fn status_line(state: &State) -> (String, Option<(&'static str, u32)>) {
    match state {
        State::Checking => ("Checking for updates\u{2026}".into(), None),
        State::Available(v) => (format!("Update v{v} is available"), None),
        State::Downloading(v) => (format!("Downloading v{v}\u{2026} "), None),
        State::Ready(v) => (format!("v{v} is ready to install"), Some((icons::CLOCK_CLOCKWISE_FILL, t::SUCCESS_9))),
        State::UpToDate => ("Gryt is up to date".into(), Some((icons::CHECK_CIRCLE_FILL, t::SUCCESS_9))),
        State::Failed(e) => (format!("Update error: {e}"), Some((icons::XCIRCLE_FILL, t::DANGER_9))),
    }
}

/// `Button` with Gryt's `bg-gryt-success text-gryt-bg` over it, which `ui::button`'s hover can't take.
fn success_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    let size = ui::Size::Small;
    div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .min_h(px(size.min_h()))
        .px(px(size.px()))
        .rounded(px(t::radius_control()))
        .text_size(px(size.text()))
        .line_height(px(size.line()))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .bg(rgb(t::SUCCESS_9))
        .text_color(rgb(t::BG))
        .cursor_pointer()
        .hover(|s| s.bg(rgba((t::SUCCESS_9 << 8) | 0xd9)))
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let auto = updater::auto_update();
    let beta = updater::beta();
    let state = updater::state();
    let version = updater::current();
    let running = div()
        .flex()
        .items_center()
        .gap_3()
        .child(medium("Running"))
        .child(chip(format!("v{version}"), false))
        .child(ui::button("updates-whats-new", ui::Tone::Ghost, ui::Size::XSmall).child("What\u{2019}s new").on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                st.user_settings = None;
                if let Err(e) = crate::whats_new::open(&mut st, Some(version), None) {
                    eprintln!("whatsnew {e}");
                }
                cx.notify();
            }),
        ))
        .when(beta, |d| d.child(chip("Beta", true)));
    let auto_line = if auto {
        "Gryt downloads new versions in the background and installs them when you quit."
    } else {
        "Gryt tells you about a new version and waits for you to start it."
    };
    let beta_line = if beta { "You get new versions early. They break more often." } else { "Get new versions early, before they have been tested as much." };
    let status = match &state {
        None => div().text_color(rgb(t::MUTED)).child("Updates install while Gryt starts, so the version above only changes after a restart."),
        Some(s) => {
            let (text, glyph) = status_line(s);
            div().flex().items_center().gap_2().children(glyph.map(|(i, c)| icons::icon(i, 16.0, c))).child(text)
        }
    };
    let offer = match &state {
        Some(State::Available(v) | State::Ready(v)) => Some(v.clone()),
        _ => None,
    };
    let button = match offer {
        Some(v) => success_button("updates-restart")
            .child(icons::icon(icons::CLOCK_CLOCKWISE_FILL, 16.0, t::BG))
            .child(format!("Restart and update to v{v}"))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                updater::restart_now();
                cx.notify();
            })),
        None => {
            let checking = state == Some(State::Checking);
            let b = ui::button("updates-check", ui::Tone::Neutral, ui::Size::Small)
                .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 16.0, t::TEXT))
                .child(if checking { "Checking\u{2026}" } else { "Check for Updates" });
            if checking {
                b.opacity(0.5).cursor_default()
            } else {
                b.on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    updater::check_now();
                    cx.notify();
                }))
            }
        }
    };
    crate::user_settings::container()
        .child(div().w_full().h(px(1.0)).bg(rgb(t::BORDER)))
        .child(crate::user_settings::plain_heading("Updates"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .text_size(px(t::TEXT_SM))
                .child(running)
                .child(switch_row("updates-auto", "Automatic updates", auto_line, auto, updater::set_auto_update, cx))
                .child(switch_row("updates-beta", "Beta releases", beta_line, beta, ask_beta, cx))
                .child(status)
                .child(div().flex().flex_wrap().gap_2().child(button)),
        )
        .into_any_element()
}

/// The switch, and the debug socket's `update beta on|off`: asks before switching.
pub fn ask_beta(on: bool) {
    *PENDING.lock().expect("pending") = Some(on);
    crate::wake();
}

/// The debug socket's `update confirm`, the same as pressing the dialog's button.
pub fn confirm_beta() {
    if let Some(on) = PENDING.lock().expect("pending").take() {
        updater::switch_channel(on);
    }
}

/// `ConfirmDialog` for the beta switch, over the settings dialog.
pub fn switch_dialog(cx: &mut Context<Client>) -> Option<AnyElement> {
    let on = (*PENDING.lock().expect("pending"))?;
    let yes = cx.listener(|_, _, _, cx| {
        confirm_beta();
        cx.notify();
    });
    let no = cx.listener(|_, _, _, cx| {
        *PENDING.lock().expect("pending") = None;
        cx.notify();
    });
    let (title, label, text) = if on {
        ("Turn on beta releases?", "Turn on beta", "Gryt will close and reopen to install the latest beta. Beta builds can have bugs and unfinished features. Voice calls there use our new, experimental voice connection.")
    } else {
        ("Turn off beta releases?", "Turn off beta", "Gryt will close and reopen to install the latest stable version. That is older than the beta you are on now, so anything added since will be gone until it reaches stable.")
    };
    let mut d = crate::confirm_dialog::Confirm::new("updates-beta-confirm", title, label, Box::new(yes), Box::new(no));
    d.tone = ui::Tone::Primary;
    d.description = Some(text.into_any_element());
    Some(crate::confirm_dialog::confirm(d))
}
