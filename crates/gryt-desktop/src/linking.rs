use gryt_core::lang::tr;
use crate::identity_prompts::{backdrop, button, popup, title};
use crate::pairing::{alert, Severity};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::pairing::{self as p, HistoryProgress};
use gryt_core::pairing_steps::{self as ps, Linking, Step};
use std::sync::{Arc, Mutex};

pub type Emoji = Vec<(String, String)>;

#[derive(Debug, Clone)]
pub enum NewDevice {
    Warn,
    Opening,
    Showing { qr: String, code: String, renewed: bool },
    Comparing { emoji: Emoji, deadline: i64, matched: bool },
    OtherIdentity { deadline: i64 },
    SigningIn,
    Joining,
    Linked { done: bool },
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
    Sending(String),
    Done { name: String, failed: usize },
    Ended(String),
    Failure(String),
}

// What the "Still linking" question goes on to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Quit,
    Stop,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub link: Option<NewDevice>,
    pub replaces: usize,
    pub history: Option<HistoryProgress>,
    pub steps: Option<Linking>,
    pub asking: Option<Ask>,
    pub approve: Option<Approver>,
    pub inline: bool,
    pub copied: Option<String>,
}

pub fn dialog_open(s: &State) -> bool {
    match &s.link {
        None => false,
        Some(NewDevice::Opening | NewDevice::Showing { .. } | NewDevice::Ended(_)) => !s.inline,
        Some(_) => true,
    }
}

// Set from the pictures matching until the link ends, so quitting can ask first.
static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ASK_QUIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn over() {
    RUNNING.store(false, std::sync::atomic::Ordering::Relaxed);
}

// True when a link is running and the question is up instead of quitting.
pub fn holds_quit() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if !RUNNING.load(Relaxed) {
        return false;
    }
    ASK_QUIT.store(true, Relaxed);
    crate::wake();
    true
}

impl State {
    pub fn reach(&mut self, at: Step, change: impl FnOnce(&mut Linking)) {
        let l = self.steps.get_or_insert_with(|| Linking::new(at, self.link.is_some()));
        l.at = l.at.max(at);
        change(l);
        let running = l.at != Step::Done;
        RUNNING.store(running, std::sync::atomic::Ordering::Relaxed);
        if !running {
            self.asking = None;
        }
    }

    pub fn ticking(&self) -> bool {
        matches!(self.link, Some(NewDevice::Comparing { .. } | NewDevice::OtherIdentity { .. })) || matches!(self.approve, Some(Approver::Confirming { .. }))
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

fn small(id: &'static str, tone: ui::Tone, label: &'static str, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> crate::fade::Fade {
    button(id, tone, ui::Size::Small, label, on, cx)
}

pub fn copy_code(id: &'static str, size: ui::Size, code: String, view: &Shared, cx: &mut Context<Client>) -> crate::fade::Fade {
    let copied = view.linking.copied.as_deref() == Some(code.as_str());
    let (icon, label) = if copied { (icons::CHECK_BOLD, tr(p::LINK_CODE_COPIED)) } else { (icons::COPY_FILL, tr(p::LINK_COPY_CODE)) };
    ui::button(id, ui::Tone::Primary, size).child(icons::icon(icon, 18.0, t::ON_ACCENT)).child(ui::lift(label)).on_release(cx.listener(move |this, _, _, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.clone()));
        edit(this, |s| s.copied = Some(code.clone()));
        cx.notify();
    }))
}

static ON_PHONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Grey rather than Gryt's accent tabs, so Copy code is the only thing in the accent colour.
fn where_tab(id: &'static str, icon: &'static str, label: &'static str, phone: bool, cx: &mut Context<Client>) -> impl IntoElement {
    let on = ON_PHONE.load(std::sync::atomic::Ordering::Relaxed) == phone;
    let ink = if on { t::TEXT } else { t::MUTED };
    let face = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex_1()
        .min_h(px(44.0))
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(15.0))
        .text_color(rgb(ink))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .when(on, |d| d.bg(rgb(t::NEUTRAL_7)))
        .child(icons::icon(icon, 20.0, ink))
        .child(ui::lift(label));
    face.on_release(cx.listener(move |_, _, _, cx| {
        ON_PHONE.store(phone, std::sync::atomic::Ordering::Relaxed);
        cx.notify();
    }))
}

fn code_path() -> gpui::Div {
    let last = p::CODE_PATH.len() - 1;
    let parts = p::CODE_PATH.iter().enumerate().flat_map(|(i, part)| {
        let caret = (i > 0).then(|| icons::icon(icons::CARET_RIGHT_BOLD, 10.0, t::NEUTRAL_10).into_any_element());
        let ink = if i == last { t::TEXT } else { t::MUTED };
        let word = div().text_color(rgb(ink)).when(i == last, |d| d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)).child(tr(*part));
        caret.into_iter().chain([word.into_any_element()])
    });
    div().flex().items_center().justify_center().gap_2().text_size(px(15.0)).children(parts)
}

// The one screen that shows a link code, for signing in and for linking: one device at a time, one thing to press.
pub fn code_screen(link: Option<&NewDevice>, again: impl Fn(&mut Client) + 'static, other_ways: Option<AnyElement>, view: &Shared, cx: &mut Context<Client>) -> gpui::Div {
    let phone = ON_PHONE.load(std::sync::atomic::Ordering::Relaxed);
    let tabs = div()
        .flex()
        .gap_1()
        .p_1()
        .rounded_full()
        .bg(rgb(t::BG))
        .child(where_tab("code-computer", icons::MONITOR_FILL, tr(p::ON_COMPUTER), false, cx))
        .child(where_tab("code-phone", icons::DEVICE_MOBILE_FILL, tr(p::ON_PHONE), true, cx));
    let middle: AnyElement = match link {
        Some(NewDevice::Showing { qr, .. }) if phone => col(16.0)
            .items_center()
            .child(qr_code_sized(&p::link_url(qr), 232.0))
            .child(div().text_size(px(15.0)).text_color(rgb(t::MUTED)).child(tr(p::SCAN)))
            .into_any_element(),
        Some(NewDevice::Showing { code, .. }) => {
            let halves = code.split('-').map(|half| div().child(half.to_string())).collect::<Vec<_>>();
            col(24.0)
                .child(code_path())
                .child(div().flex().justify_center().gap_4().font_family(t::font_mono()).text_size(px(44.0)).line_height(px(44.0)).letter_spacing(px(5.0)).text_color(rgb(t::TEXT)).children(halves))
                .child(copy_code("code-copy", ui::Size::Large, code.clone(), view, cx).w_full())
                .into_any_element()
        }
        Some(NewDevice::Ended(_)) => div().flex().justify_center().py_6().child(button("code-again", ui::Tone::Primary, ui::Size::Large, tr(p::SIGN_IN_NEW_CODE), again, cx)).into_any_element(),
        _ => div().flex().justify_center().py_6().child(ui::spinner("code-spinner", 24.0)).into_any_element(),
    };
    let renewed = matches!(link, Some(NewDevice::Showing { renewed: true, .. }));
    let side = || div().flex_1().flex();
    let foot = div()
        .flex()
        .items_center()
        .min_h(px(32.0))
        .child(side())
        .child(div().flex().items_center().gap_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ui::spinner("code-waiting", 14.0)).child(tr(p::CODE_WAITING)))
        .child(side().justify_end().children(other_ways));
    col(24.0).child(tabs).child(middle).children(renewed.then(|| muted_xs(tr(p::LINK_RENEWED)).text_center())).child(foot)
}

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

fn progress(share: Option<f32>) -> gpui::Div {
    div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(t::SURFACE_RAISED))
        .child(div().h_full().rounded_full().bg(rgb(t::ACCENT_9)).w(gpui::relative(share.unwrap_or(0.33).clamp(0.0, 1.0))))
}

fn keep_open() -> gpui::Div {
    div()
        .flex()
        .gap_3()
        .p(px(14.0))
        .rounded(px(t::radius_surface()))
        .bg(gpui::Hsla::from(rgb(t::WARNING_9)).opacity(0.14))
        .child(icons::icon(icons::WARNING_FILL, 24.0, t::WARNING_11))
        .child(
            col(2.0)
                .min_w(px(0.0))
                .child(div().text_size(px(16.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(ps::KEEP_OPEN_TITLE)))
                .child(div().text_size(px(t::TEXT_SM)).child(tr(ps::KEEP_OPEN))),
        )
}

fn step_rows(rows: Vec<ps::Row>) -> gpui::Div {
    col(0.0).children(rows.into_iter().map(|r| {
        let mark = match r.state {
            ps::State::Done => icons::icon(icons::CHECK_CIRCLE_FILL, 22.0, t::SUCCESS_9).into_any_element(),
            ps::State::Now => ui::spinner("link-step", 18.0).into_any_element(),
            ps::State::Next => div().size(px(18.0)).rounded_full().border_2().border_color(rgb(t::BORDER)).into_any_element(),
        };
        let ink = if r.state == ps::State::Next { t::MUTED } else { t::TEXT };
        let title = div().flex_1().text_size(px(15.0)).text_color(rgb(ink)).when(r.state == ps::State::Now, |d| d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)).child(r.title);
        div()
            .flex()
            .gap_3()
            .py(px(9.0))
            .child(div().flex_none().size(px(22.0)).flex().items_center().justify_center().child(mark))
            .child(
                col(6.0)
                    .flex_1()
                    .child(div().flex().items_center().min_h(px(22.0)).child(title).children(r.detail.map(|d| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(d))))
                    .children(r.share.map(|s| progress(Some(s)))),
            )
    }))
}

// The same list on both devices, from the pictures matching until the link is done.
fn steps(view: &Shared) -> gpui::Div {
    let l = view.linking.steps.clone().unwrap_or(Linking::new(Step::SigningIn, true));
    let running = l.at != Step::Done;
    col(12.0).children(running.then(keep_open)).child(step_rows(l.rows()))
}

pub fn still_linking(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let ask = view.linking.asking?;
    let go = if ask == Ask::Quit { tr(ps::QUIT_ANYWAY) } else { tr(ps::STOP) };
    let body = col(16.0).mt_3().child(div().text_size(px(t::TEXT_SM)).child(tr(ps::STOP_BODY))).child(
        row()
            .child(button("still-linking-stay", ui::Tone::Primary, ui::Size::Medium, tr(ps::QUIT_STAY), |c| edit(c, |s| s.asking = None), cx))
            .child(ui::button("still-linking-go", ui::Tone::Neutral, ui::Size::Medium).child(ui::lift(go)).on_release(cx.listener(move |c, _, _, cx| {
                if ask == Ask::Quit {
                    crate::tray::stop();
                    return cx.quit();
                }
                edit(c, |s| s.asking = None);
                close_link(c);
                close_approve(c);
                cx.notify();
            }))),
    );
    Some(backdrop("still-linking", popup(400.0).child(title(tr(ps::QUIT_TITLE))).child(body)))
}

// Brings the question up in the window once something tried to quit.
pub fn take_quit(st: &mut Shared) {
    if ASK_QUIT.swap(false, std::sync::atomic::Ordering::Relaxed) {
        st.linking.asking = Some(Ask::Quit);
    }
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

pub(crate) fn qr_code(text: &str) -> AnyElement {
    qr_code_sized(text, 208.0)
}

pub(crate) fn qr_code_sized(text: &str, size: f32) -> AnyElement {
    // Two, since the account page can show its own under a dialog's.
    static CACHE: Mutex<Vec<(String, Arc<gpui::Image>)>> = Mutex::new(Vec::new());
    let mut held = CACHE.lock().expect("qr cache");
    let key = format!("{size}{text}");
    let image = match held.iter().find(|(k, _)| *k == key) {
        Some((_, image)) => image.clone(),
        None => {
            let logo = include_str!("../assets/logo.svg");
            let logo = logo.split_once('>').and_then(|(_, rest)| rest.rsplit_once("</svg>")).map_or("", |(inner, _)| inner);
            let svg = gryt_core::qr::encode(text, gryt_core::qr::Ecc::High).map(|qr| gryt_core::qr::svg(&gryt_core::qr::art(&qr, true), logo)).unwrap_or_default();
            // Rasterised at its own viewBox size otherwise, which scales up grey.
            let px = (size * 2.0).round();
            let svg = svg.replacen("<svg ", &format!(r#"<svg width="{px}" height="{px}" "#), 1).replacen("<path ", r#"<path shape-rendering="crispEdges" "#, 1);
            let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
            if held.len() > 1 {
                held.remove(0);
            }
            held.push((key, image.clone()));
            image
        }
    };
    gpui::img(image).size(px(size)).rounded(px(t::radius_md())).into_any_element()
}

pub fn frame(id: &'static str, width: f32, heading: String, close: impl Fn(&mut Client) + 'static, body: impl IntoElement, cx: &mut Context<Client>) -> AnyElement {
    let close = std::rc::Rc::new(close);
    let on_escape = close.clone();
    crate::confirm_dialog::escape_closes(cx, move |c, _, _| on_escape(c));
    let x = ui::icon_button(gpui::SharedString::from(format!("{id}-x")), ui::Tone::Ghost, ui::Size::Small)
        .aria_label(tr("Close"))
        .absolute()
        .top_3()
        .right_3()
        .child(icons::icon(icons::X_REGULAR, 16.0, t::TEXT))
        .on_release(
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

static CLEAR_CODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn close_approve(c: &mut Client) {
    crate::pairing_run::stop("cancelled");
    CLEAR_CODE.store(true, std::sync::atomic::Ordering::Relaxed);
    edit(c, |s| s.approve = None);
}

pub fn link(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !dialog_open(&view.linking) {
        return None;
    }
    let state = view.linking.link.clone()?;
    let replaces = view.linking.replaces;
    let heading = match state {
        NewDevice::Showing { .. } => tr(p::CODE_TITLE).to_string(),
        NewDevice::Comparing { .. } => tr(p::LINK_COMPARING_TITLE).to_string(),
        NewDevice::SigningIn | NewDevice::Joining | NewDevice::Linked { done: false } => ps::heading(None, false),
        NewDevice::Linked { done: true } => ps::heading(None, true),
        _ => tr(p::LINK_TITLE).to_string(),
    };
    let running = matches!(state, NewDevice::SigningIn | NewDevice::Joining | NewDevice::Linked { done: false });
    let start = |c: &mut Client| crate::pairing_run::start_link(c);
    let body: AnyElement = match state {
        NewDevice::Warn => col(12.0)
            .child(alert(Severity::Warning, tr(p::LINK_WARN)))
            .child(row().child(small("link-anyway", ui::Tone::Primary, tr(p::LINK_ANYWAY), start, cx)).child(small("link-cancel", ui::Tone::Neutral, tr(p::CANCEL), close_link, cx)))
            .into_any_element(),
        NewDevice::Opening => waiting("link-opening", tr(p::LINK_GETTING)),
        showing @ NewDevice::Showing { .. } => code_screen(Some(&showing), start, None, view, cx).into_any_element(),
        NewDevice::Comparing { emoji, deadline, matched } => col(16.0)
            .child(description(tr(p::LINK_COMPARE)))
            .child(emoji_row(&emoji))
            .child(muted_xs(p::seconds_left_text(p::seconds_left(Some(deadline), crate::now_ms()))))
            .children(matched.then(|| waiting("link-matched", tr(p::LINK_WAITING))))
            .child(
                row()
                    .children((!matched).then(|| small("link-match", ui::Tone::Primary, tr(p::LINK_MATCH), crate::pairing_run::link_matched, cx)))
                    .child(small("link-mismatch", ui::Tone::Danger, tr(p::LINK_MISMATCH), |_| crate::pairing_run::stop_link("mismatch"), cx))
                    .child(small("link-cancel", ui::Tone::Neutral, tr(p::CANCEL), close_link, cx)),
            )
            .into_any_element(),
        NewDevice::OtherIdentity { deadline } => col(12.0)
            .child(alert(Severity::Warning, tr(p::LINK_OTHER_IDENTITY)))
            .child(muted_xs(p::seconds_left_text(p::seconds_left(Some(deadline), crate::now_ms()))))
            .child(row().child(small("link-other-anyway", ui::Tone::Primary, tr(p::LINK_ANYWAY), crate::pairing_run::link_anyway, cx)).child(small("link-cancel", ui::Tone::Neutral, tr(p::CANCEL), close_link, cx)))
            .into_any_element(),
        NewDevice::SigningIn | NewDevice::Joining | NewDevice::Linked { done: false } => steps(view).into_any_element(),
        NewDevice::Linked { done: true } => {
            let lost = view.linking.history.as_ref().filter(|h| h.truncated || h.missing + h.refused > 0);
            let notes = lost.map(|h| col(4.0).children(p::history_lines(Some(h), crate::short_month_date).into_iter().map(description)));
            let action = if replaces > 0 {
                small("link-restart", ui::Tone::Primary, tr(p::RESTART), |_| crate::crash::relaunch(), cx)
            } else {
                small("link-done", ui::Tone::Primary, tr(p::DONE), close_link, cx)
            };
            steps(view).children(notes).child(row().child(action)).into_any_element()
        }
        NewDevice::Ended(reason) => col(12.0)
            .child(ended_alert(&reason, p::new_device_end_text(&reason).into()))
            .child(
                row()
                    .children(if reason == "history_failed" {
                        (replaces > 0).then(|| small("link-restart", ui::Tone::Primary, tr(p::RESTART), |_| crate::crash::relaunch(), cx))
                    } else {
                        Some(small("link-again", ui::Tone::Primary, tr(p::TRY_AGAIN_BUTTON), start, cx))
                    })
                    .child(small("link-close", ui::Tone::Neutral, tr(p::CLOSE), close_link, cx)),
            )
            .into_any_element(),
    };
    if running {
        return Some(frame("link-device", 448.0, heading, |c| edit(c, |s| s.asking = Some(Ask::Stop)), body, cx));
    }
    Some(frame("link-device", 448.0, heading, close_link, body, cx))
}

const CODE_LENGTH: usize = 8;

// The real input sits invisibly over the boxes, so typing and pasting still go to one field.
fn code_boxes(code: &Entity<crate::composer::Composer>, wrong: bool, cx: &Context<Client>) -> gpui::Div {
    let chars: Vec<char> = code.read(cx).text().chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).take(CODE_LENGTH).collect();
    let next = chars.len().min(CODE_LENGTH - 1);
    let boxes = (0..CODE_LENGTH).flat_map(|i| {
        let border = if wrong { t::DANGER_9 } else if i == next { t::ACCENT } else { t::BORDER };
        let dash = (i == CODE_LENGTH / 2).then(|| div().text_color(rgb(t::MUTED)).child("\u{2013}").into_any_element());
        let cell = div()
            .w(px(40.0))
            .h(px(48.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(t::SURFACE))
            .font_family(t::font_mono())
            .text_size(px(20.0))
            .text_color(rgb(t::TEXT))
            .child(chars.get(i).map(char::to_string).unwrap_or_default())
            .into_any_element();
        dash.into_iter().chain([cell])
    });
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(6.0))
        .children(boxes)
        .child(div().absolute().inset_0().opacity(0.0).child(code.clone()))
}

pub fn approve(view: &Shared, code: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let state = view.linking.approve.clone()?;
    if CLEAR_CODE.swap(false, std::sync::atomic::Ordering::Relaxed) {
        code.update(cx, |f, cx| f.set_text_quietly("", cx));
    }
    let (heading, running) = match &state {
        Approver::Confirming { .. } => (tr(p::APPROVE_CONFIRM_TITLE).to_string(), false),
        Approver::SigningIn(name) | Approver::Browser(name) | Approver::WaitingReady(name) | Approver::Adding { name, .. } | Approver::Sending(name) => (ps::heading(Some(name), false), true),
        Approver::Done { name, .. } => (ps::heading(Some(name), true), false),
        _ => (tr(p::APPROVE_TITLE).to_string(), false),
    };
    let history = view.linking.history.clone();
    let again = |c: &mut Client| edit(c, |s| s.approve = Some(Approver::Code { wrong: false }));
    let body: AnyElement = match state {
        Approver::Failure(why) => col(12.0)
            .child(error_alert(p::nothing_sent(&why)))
            .child(row().child(small("approve-close", ui::Tone::Neutral, tr(p::CLOSE), close_approve, cx)))
            .into_any_element(),
        Approver::Code { wrong } => {
            let field = code.clone();
            col(12.0)
                .child(description(tr(p::CODE_INTRO)))
                .child(
                    col(4.0)
                        .child(crate::create_channel::field_label(tr(p::CODE_LABEL), false))
                        .child(code_boxes(code, wrong, cx))
                        .children(wrong.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).child(tr(p::CODE_WRONG)))),
                )
                .child(
                    row()
                        .child(
                            ui::button("approve-continue", ui::Tone::Primary, ui::Size::Small).child(tr(p::CONTINUE)).on_release(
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
                        .child(small("approve-cancel", ui::Tone::Neutral, tr(p::CANCEL), close_approve, cx)),
                )
                .into_any_element()
        }
        Approver::Claiming => waiting("approve-claiming", tr(p::FINDING)),
        Approver::Waiting => waiting("approve-waiting", tr(p::WAITING_NEW)),
        Approver::Confirming { device, emoji, deadline, location, yours, full } => {
            let seconds = p::seconds_left(Some(deadline), crate::now_ms());
            let (text, at) = p::device_parts(&device.name, device.app.as_deref(), device.platform.as_deref());
            let line = ui::bold_in((text, vec![at[0].clone()]), t::TEXT);
            let caps = (!full.is_empty()).then(|| {
                alert(
                    Severity::Info,
                    col(8.0)
                        .children(full.iter().map(|s| div().child(p::device_cap_line(s))))
                        .child(row().child(button("approve-devices", ui::Tone::Neutral, ui::Size::XSmall, tr(p::LINKED_YOUR_DEVICES), |c| {
                            CLEAR_CODE.store(true, std::sync::atomic::Ordering::Relaxed);
                            c.shared.lock().expect("ui state").linking.approve = None;
                            c.open_user_settings("security");
                        }, cx))),
                )
            });
            let approve = ui::button("approve-yes", ui::Tone::Primary, ui::Size::Small)
                .child(crate::ui::lift(p::approve_button(seconds)))
                .when(seconds == 0, ui::off)
                .on_release(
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
                        .child(small("approve-deny", ui::Tone::Neutral, tr(p::DENY), |_| crate::pairing_run::stop("cancelled"), cx))
                        .child(small("approve-mismatch", ui::Tone::Ghost, tr(p::LINK_MISMATCH), |_| crate::pairing_run::stop("mismatch"), cx)),
                )
                .into_any_element()
        }
        Approver::Browser(_) => steps(view).child(description(tr(p::BROWSER))).into_any_element(),
        Approver::SigningIn(_) | Approver::WaitingReady(_) | Approver::Adding { .. } | Approver::Sending(_) => steps(view).into_any_element(),
        Approver::Done { name, failed } => steps(view)
            .children((failed > 0).then(|| description(p::approver_done(&name, p::sent_history_text(history.as_ref()).as_deref(), failed))))
            .child(row().child(small("approve-done", ui::Tone::Primary, tr(p::DONE), close_approve, cx)))
            .into_any_element(),
        Approver::Ended(reason) => col(12.0)
            .child(ended_alert(&reason, p::approver_end_text(&reason)))
            .child(row().child(small("approve-again", ui::Tone::Primary, tr(p::TRY_AGAIN_BUTTON), again, cx)).child(small("approve-close", ui::Tone::Neutral, tr(p::CLOSE), close_approve, cx)))
            .into_any_element(),
    };
    if running {
        return Some(frame("approve-device", 448.0, heading, |c| edit(c, |s| s.asking = Some(Ask::Stop)), body, cx));
    }
    Some(frame("approve-device", 448.0, heading, close_approve, body, cx))
}

pub fn sample_emoji() -> Emoji {
    [("\u{1f436}", tr("Dog")), ("\u{1f525}", tr("Fire")), ("\u{1f916}", tr("Robot")), ("\u{1f382}", tr("Cake"))]
        .into_iter()
        .map(|(e, n)| (e.to_string(), n.to_string()))
        .collect()
}
