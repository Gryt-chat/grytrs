//! `LinkDeviceDialog`, `ApproveDeviceDialog` and `pairingParts`. Approving runs on Core's
//! approver, and linking this device on Core's new device, both through `pairing_run`.

use crate::identity_prompts::{backdrop, button, popup, title};
use crate::pairing::{alert, Severity};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};
use gryt_core::pairing::{self as p, HistoryProgress};
use std::sync::{Arc, Mutex};

pub type Emoji = Vec<(String, String)>;

#[derive(Debug, Clone)]
pub enum NewDevice {
    /// `state === null`: this device has been used, so linking replaces it.
    Warn,
    Opening,
    Showing { qr: String, code: String, renewed: bool },
    Comparing { emoji: Emoji, deadline: i64 },
    SigningIn(String),
    Joining(usize),
    Linked { from: String, done: bool },
    Ended(String),
}

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub app: Option<String>,
    pub platform: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Approver {
    Code { wrong: bool },
    Claiming,
    Waiting,
    Confirming { device: Device, emoji: Emoji, deadline: i64, location: Option<String>, yours: Option<String>, full: Vec<String> },
    SigningIn(String),
    Browser(String),
    WaitingReady(String),
    Adding { name: String, done: u32, total: u32 },
    Sending,
    Done { name: String, failed: usize },
    Ended(String),
    Failure(String),
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub link: Option<NewDevice>,
    /// `replaces`: how many identities linking swaps out. Past zero, done
    /// means a restart.
    pub replaces: usize,
    pub history: Option<HistoryProgress>,
    pub approve: Option<Approver>,
    /// The code shows in the sign-in dialog rather than here, until it's scanned.
    pub inline: bool,
}

/// `isOpen`: an inline link moves into the dialog once somebody scans it.
pub fn dialog_open(s: &State) -> bool {
    match &s.link {
        None => false,
        Some(NewDevice::Opening | NewDevice::Showing { .. } | NewDevice::Ended(_)) => !s.inline,
        Some(_) => true,
    }
}

impl State {
    /// A countdown is on screen and has to redraw each second.
    pub fn ticking(&self) -> bool {
        matches!(self.link, Some(NewDevice::Comparing { .. })) || matches!(self.approve, Some(Approver::Confirming { .. }))
    }
}

fn edit(c: &Client, f: impl FnOnce(&mut State)) {
    f(&mut c.shared.lock().expect("ui state").linking);
}

fn row() -> gpui::Div {
    div().flex().flex_wrap().gap_2()
}

fn col(gap: f32) -> gpui::Div {
    div().flex().flex_col().gap(px(gap))
}

fn small(id: &'static str, tone: ui::Tone, label: &'static str, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    button(id, tone, ui::Size::Small, label, on, cx)
}

/// `Waiting`: a spinner and a muted line.
fn waiting(id: &'static str, text: impl Into<gpui::SharedString>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .child(ui::spinner(id, 16.0))
        .child(text.into())
        .into_any_element()
}

/// `EmojiRow`: four tiles at radius-md on surface-raised.
fn emoji_row(emoji: &Emoji) -> gpui::Div {
    div().flex().gap_2().children(emoji.iter().map(|(glyph, name)| {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .py_3()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE_RAISED))
            .child(div().text_size(px(36.0)).line_height(px(36.0)).child(glyph.clone()))
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(name.clone()))
    }))
}

/// `Progress`: a 6px track on surface-raised with the accent fill. Gryt's
/// indeterminate one slides; this one sits at a third.
fn progress(share: Option<f32>) -> gpui::Div {
    div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(t::SURFACE_RAISED))
        .child(div().h_full().rounded_full().bg(rgb(t::ACCENT_9)).w(gpui::relative(share.unwrap_or(0.33).clamp(0.0, 1.0))))
}

fn muted_xs(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text.into())
}

fn description(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text.into())
}

fn error_alert(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .px_4()
        .py_3()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(t::DANGER_6))
        .bg(rgb(t::DANGER_3))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::DANGER_11))
        .child(text.into())
}

fn ended_alert(reason: &str, text: String) -> gpui::Div {
    if reason == "mismatch" || reason == "tampered" { error_alert(text) } else { alert(Severity::Info, text) }
}

/// `QrCode`: black on white whatever the theme, 208px at radius-md.
pub(crate) fn qr_code(text: &str) -> AnyElement {
    static CACHE: Mutex<Option<(String, Arc<gpui::Image>)>> = Mutex::new(None);
    let mut held = CACHE.lock().expect("qr cache");
    let image = match held.as_ref() {
        Some((key, image)) if key == text => image.clone(),
        _ => {
            let svg = gryt_core::qr::encode(text, gryt_core::qr::Ecc::Medium).map(|qr| gryt_core::qr::svg(&qr)).unwrap_or_default();
            let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
            *held = Some((text.to_string(), image.clone()));
            image
        }
    };
    gpui::img(image).size(px(208.0)).rounded(px(t::radius_md())).into_any_element()
}

fn frame(id: &'static str, width: f32, heading: String, close: impl Fn(&mut Client) + 'static, body: impl IntoElement, cx: &mut Context<Client>) -> AnyElement {
    let x = ui::icon_button(gpui::SharedString::from(format!("{id}-x")), ui::Tone::Ghost, ui::Size::Small)
        .aria_label("Close")
        .absolute()
        .top_3()
        .right_3()
        .child(icons::icon(icons::X_REGULAR, 16.0, t::TEXT))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                close(this);
                cx.notify();
            }),
        );
    backdrop(id, popup(width).relative().child(x).child(title(heading).pr(px(40.0))).child(div().mt_3().child(body)))
}

fn close_link(c: &mut Client) {
    crate::pairing_run::stop_link("cancelled");
    edit(c, |s| s.link = None);
}

fn close_approve(c: &mut Client) {
    crate::pairing_run::stop("cancelled");
    edit(c, |s| s.approve = None);
}

/// `LinkDeviceDialog`, 26rem.
pub fn link(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !dialog_open(&view.linking) {
        return None;
    }
    let state = view.linking.link.clone()?;
    let replaces = view.linking.replaces;
    let heading = match state {
        NewDevice::Showing { .. } => p::LINK_SHOWING_TITLE,
        NewDevice::Comparing { .. } => p::LINK_COMPARING_TITLE,
        _ => p::LINK_TITLE,
    };
    let start = |c: &mut Client| crate::pairing_run::start_link(c);
    let body: AnyElement = match state {
        NewDevice::Warn => col(12.0)
            .child(alert(Severity::Warning, p::LINK_WARN))
            .child(row().child(small("link-anyway", ui::Tone::Primary, p::LINK_ANYWAY, start, cx)).child(small("link-cancel", ui::Tone::Neutral, p::CANCEL, close_link, cx)))
            .into_any_element(),
        NewDevice::Opening => waiting("link-opening", p::LINK_GETTING),
        NewDevice::Showing { qr, code, renewed } => col(16.0)
            .items_center()
            .child(description(p::LINK_SHOWING).self_stretch())
            .child(qr_code(&p::link_url(&qr)))
            .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(p::LINK_OR_TYPE))
            .child(div().font_family(t::font_mono()).text_size(px(24.0)).line_height(px(32.0)).text_color(rgb(t::TEXT)).child(code))
            .children(renewed.then(|| muted_xs(p::LINK_RENEWED)))
            .child(waiting("link-waiting", p::LINK_WAITING))
            .into_any_element(),
        NewDevice::Comparing { emoji, deadline } => col(16.0)
            .child(description(p::LINK_COMPARE))
            .child(emoji_row(&emoji))
            .child(muted_xs(p::seconds_left_text(p::seconds_left(Some(deadline), crate::now_ms()))))
            .child(
                row()
                    .child(small("link-mismatch", ui::Tone::Danger, p::LINK_MISMATCH, |_| crate::pairing_run::stop_link("mismatch"), cx))
                    .child(small("link-cancel", ui::Tone::Neutral, p::CANCEL, close_link, cx)),
            )
            .into_any_element(),
        NewDevice::SigningIn(user) => waiting("link-signing", p::signing_in_as(&user)),
        NewDevice::Joining(n) => waiting("link-joining", p::joining(n)),
        NewDevice::Linked { from, done } => {
            let lines = p::history_lines(view.linking.history.as_ref(), crate::short_month_date);
            let history = view.linking.history.as_ref().filter(|_| !lines.is_empty()).map(|h| {
                let share = h.total.filter(|&t| t > 0).map(|t| h.messages.min(t) as f32 / t as f32);
                col(8.0)
                    .children(lines.into_iter().map(|l| div().text_size(px(t::TEXT_SM)).child(l)))
                    .children((!h.complete).then(|| progress(share)))
            });
            let action = if replaces > 0 {
                let restart = small("link-restart", ui::Tone::Primary, p::RESTART, |_| crate::crash::relaunch(), cx);
                if done { restart } else { restart.opacity(0.5) }
            } else {
                small("link-done", ui::Tone::Primary, p::DONE, close_link, cx)
            };
            col(12.0).child(description(p::linked_to(&from, !done))).children(history).child(row().child(action)).into_any_element()
        }
        NewDevice::Ended(reason) => col(12.0)
            .child(ended_alert(&reason, p::new_device_end_text(&reason).into()))
            .child(
                row()
                    .children(if reason == "history_failed" {
                        (replaces > 0).then(|| small("link-restart", ui::Tone::Primary, p::RESTART, |_| crate::crash::relaunch(), cx))
                    } else {
                        Some(small("link-again", ui::Tone::Primary, p::TRY_AGAIN_BUTTON, start, cx))
                    })
                    .child(small("link-close", ui::Tone::Neutral, p::CLOSE, close_link, cx)),
            )
            .into_any_element(),
    };
    Some(frame("link-device", 416.0, heading.into(), close_link, body, cx))
}

/// `ApproveDeviceDialog`, 28rem.
pub fn approve(view: &Shared, code: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let state = view.linking.approve.clone()?;
    let heading = if matches!(state, Approver::Confirming { .. }) { p::APPROVE_CONFIRM_TITLE } else { p::APPROVE_TITLE };
    let history = view.linking.history.clone();
    let again = |c: &mut Client| edit(c, |s| s.approve = Some(Approver::Code { wrong: false }));
    let body: AnyElement = match state {
        Approver::Failure(why) => col(12.0)
            .child(error_alert(p::nothing_sent(&why)))
            .child(row().child(small("approve-close", ui::Tone::Neutral, p::CLOSE, close_approve, cx)))
            .into_any_element(),
        Approver::Code { wrong } => {
            let field = code.clone();
            col(12.0)
                .child(description(p::CODE_INTRO))
                .child(
                    col(4.0)
                        .child(crate::create_channel::field_label(p::CODE_LABEL, false))
                        .child(code.clone())
                        .children(wrong.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).child(p::CODE_WRONG))),
                )
                .child(
                    row()
                        .child(
                            ui::button("approve-continue", ui::Tone::Primary, ui::Size::Small).child(p::CONTINUE).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    let typed = field.read(cx).text().to_string();
                                    if typed.trim().is_empty() {
                                        return;
                                    }
                                    if p::parse_pairing_code(&typed).is_some() {
                                        crate::pairing_run::start(this, gryt_core::pairing_approver::Claim::Code(typed));
                                    } else {
                                        edit(this, |s| s.approve = Some(Approver::Code { wrong: true }));
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(small("approve-cancel", ui::Tone::Neutral, p::CANCEL, close_approve, cx)),
                )
                .into_any_element()
        }
        Approver::Claiming => waiting("approve-claiming", p::FINDING),
        Approver::Waiting => waiting("approve-waiting", p::WAITING_NEW),
        Approver::Confirming { device, emoji, deadline, location, yours, full } => {
            let seconds = p::seconds_left(Some(deadline), crate::now_ms());
            let (name, rest) = p::device_parts(&device.name, device.app.as_deref(), device.platform.as_deref());
            let line = ui::with_bold("", &name, &rest, t::TEXT);
            let caps = (!full.is_empty()).then(|| {
                alert(
                    Severity::Info,
                    col(8.0)
                        .children(full.iter().map(|s| div().child(p::device_cap_line(s))))
                        .child(row().child(button("approve-devices", ui::Tone::Neutral, ui::Size::XSmall, p::LINKED_YOUR_DEVICES, |c| {
                            c.shared.lock().expect("ui state").linking.approve = None;
                            c.open_user_settings("security");
                        }, cx))),
                )
            });
            let approve = ui::button("approve-yes", ui::Tone::Primary, ui::Size::Small)
                .child(crate::ui::lift(p::approve_button(seconds)))
                .when(seconds == 0, |b| b.opacity(0.5))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if seconds > 0 {
                            crate::pairing_run::approve(this);
                        }
                        cx.notify();
                    }),
                );
            col(16.0)
                .child(col(4.0).child(div().text_size(px(t::TEXT_SM)).child(line)).child(muted_xs(p::near(location.as_deref(), yours.as_deref()))))
                .child(emoji_row(&emoji))
                .children(caps)
                .child(alert(Severity::Warning, p::approve_warning(false)))
                .child(
                    row()
                        .child(approve)
                        .child(small("approve-deny", ui::Tone::Neutral, p::DENY, |_| crate::pairing_run::stop("cancelled"), cx))
                        .child(small("approve-mismatch", ui::Tone::Ghost, p::LINK_MISMATCH, |_| crate::pairing_run::stop("mismatch"), cx)),
                )
                .into_any_element()
        }
        Approver::SigningIn(name) => waiting("approve-signing", p::signing_in_device(&name)),
        Approver::Browser(name) => col(12.0).child(description(p::BROWSER)).child(waiting("approve-browser", p::waiting_sign_in(&name))).into_any_element(),
        Approver::WaitingReady(name) => waiting("approve-ready", p::waiting_ready(&name)),
        Approver::Adding { name, done, total } => col(8.0)
            .child(div().text_size(px(t::TEXT_SM)).child(p::adding(&name, done, total)))
            .child(progress((total > 0).then(|| done as f32 / total as f32)))
            .into_any_element(),
        Approver::Sending => {
            let share = history.as_ref().and_then(|h| h.total.filter(|&t| t > 0).map(|t| h.messages.min(t) as f32 / t as f32));
            col(8.0)
                .child(div().text_size(px(t::TEXT_SM)).child(p::sending_history_text(history.as_ref())))
                .child(progress(share))
                .into_any_element()
        }
        Approver::Done { name, failed } => col(12.0)
            .child(description(p::approver_done(&name, p::sent_history_text(history.as_ref()).as_deref(), failed)))
            .child(row().child(small("approve-done", ui::Tone::Primary, p::DONE, close_approve, cx)))
            .into_any_element(),
        Approver::Ended(reason) => col(12.0)
            .child(ended_alert(&reason, p::approver_end_text(&reason)))
            .child(row().child(small("approve-again", ui::Tone::Primary, p::TRY_AGAIN_BUTTON, again, cx)).child(small("approve-close", ui::Tone::Neutral, p::CLOSE, close_approve, cx)))
            .into_any_element(),
    };
    Some(frame("approve-device", 448.0, heading.into(), close_approve, body, cx))
}

/// The four the debug socket shows: Dog, Fire, Robot and Cake from the
/// SAS list in `@gryt/crypto`.
pub fn sample_emoji() -> Emoji {
    [("\u{1f436}", "Dog"), ("\u{1f525}", "Fire"), ("\u{1f916}", "Robot"), ("\u{1f382}", "Cake")]
        .into_iter()
        .map(|(e, n)| (e.to_string(), n.to_string()))
        .collect()
}
