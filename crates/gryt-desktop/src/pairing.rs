use crate::identity_prompts::{backdrop, button, popup, title};
use crate::{theme as t, toasts, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::identity_prompts::short_date;
use gryt_core::key_book;
use gryt_core::pairing as p;

#[derive(Debug, Clone, Default)]
pub struct State {
    pub sign_in: Option<Option<i64>>,
    pub warning: Option<i64>,
    pub words: bool,
    pub new_key: Option<String>,
    pub not_me: bool,
    pub denied: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
    Success,
}

pub fn alert(severity: Severity, text: impl IntoElement) -> gpui::Div {
    let (border, bg, ink) = match severity {
        Severity::Info => (t::SECONDARY_6, t::SECONDARY_3, t::SECONDARY_11),
        Severity::Warning => (t::WARNING_6, t::WARNING_3, t::WARNING_11),
        Severity::Error => (t::DANGER_6, t::DANGER_3, t::DANGER_11),
        Severity::Success => (t::SUCCESS_6, t::SUCCESS_3, t::SUCCESS_11),
    };
    div()
        .px_4()
        .py_3()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .text_color(rgb(ink))
        .child(text)
}

fn row() -> gpui::Div {
    div().flex().flex_wrap().gap_2()
}

fn boxed() -> gpui::Div {
    div().flex().flex_col().p_3().rounded(px(t::radius_md())).border_1().border_color(rgb(t::BORDER))
}

fn edit(c: &Client, f: impl FnOnce(&mut State)) {
    f(&mut c.shared.lock().expect("ui state").pairing);
}

fn text_link(id: &'static str, label: &'static str, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::ACCENT_11))
        .underline()
        .text_decoration_color(gpui::Hsla::from(rgb(t::ACCENT_11)).opacity(0.42))
        .child(label)
        .on_release(
            cx.listener(move |c, _, _, cx| {
                on(c);
                cx.notify();
            }),
        )
}

fn words_panel(field: &Entity<crate::composer::Composer>, lost: bool, cx: &mut Context<Client>) -> gpui::Div {
    boxed()
        .gap_2()
        .child(div().flex().flex_col().gap_1().child(crate::create_channel::field_label(p::WORDS_LABEL, false)).child(field.clone()))
        .child(
            row()
                .items_center()
                .child({
                    let field = field.clone();
                    ui::button("pair-words-use", ui::Tone::Primary, ui::Size::Small).child(p::WORDS_USE).on_release(
                        cx.listener(move |c, _, _, cx| {
                            let typed = field.read(cx).text().to_string();
                            crate::account_key::restore(c, &typed);
                            cx.notify();
                        }),
                    )
                })
                .child(button("pair-words-cancel", ui::Tone::Neutral, ui::Size::Small, p::CANCEL, |c| {
                    edit(c, |s| s.words = false);
                }, cx))
                .children(lost.then(|| div().ml_auto().child(text_link("signin-lost", p::SIGN_IN_LOST, crate::account_key::reset, cx)))),
        )
}

fn show_code(id: &'static str, tone: ui::Tone, cx: &mut Context<Client>) -> crate::fade::Fade {
    button(id, tone, ui::Size::Medium, p::SHOW_CODE, |c| {
        let mut st = c.shared.lock().expect("ui state");
        st.linking.inline = false;
        st.linking.link = Some(crate::linking::NewDevice::Warn);
    }, cx)
}

fn guests_here() -> bool {
    crate::local_store::get_item(gryt_core::guest_claims::HISTORY_KEY)
        .and_then(|h| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&h).ok())
        .is_some_and(|m| !m.is_empty())
}

// useLinkDevice's open: guest identities would be lost, so those see the warning first.
pub fn open_link(c: &Client) {
    use crate::linking::NewDevice as N;
    let guests = guests_here();
    c.shared.lock().expect("ui state").linking.link = Some(if guests { N::Warn } else { N::Opening });
    if !guests {
        crate::pairing_run::start_link(c);
    }
}

pub fn start_inline(c: &Client) {
    {
        let mut st = c.shared.lock().expect("ui state");
        if st.pairing.sign_in.is_none() || st.linking.link.is_some() || guests_here() {
            return;
        }
        st.linking.link = Some(crate::linking::NewDevice::Opening);
    }
    crate::pairing_run::start_link(c);
    c.shared.lock().expect("ui state").linking.inline = true;
}

static QR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static BIG_QR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SCAN_SEEN: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static SCAN_OWNS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn unscanned(st: &Shared) -> bool {
    use crate::linking::NewDevice as N;
    st.linking.inline && matches!(st.linking.link, None | Some(N::Opening | N::Showing { .. } | N::Ended(_)))
}

fn start_scan(c: &Client) {
    {
        let mut st = c.shared.lock().expect("ui state");
        if st.linking.link.is_some() || guests_here() {
            return;
        }
        st.linking.link = Some(crate::linking::NewDevice::Opening);
    }
    SCAN_OWNS.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::pairing_run::start_link(c);
    c.shared.lock().expect("ui state").linking.inline = true;
}

// ScanToSignIn's stopInline: a code nobody scanned goes once the account page isn't drawn.
pub fn drop_unseen_scan(c: &Client) {
    use std::sync::atomic::Ordering::Relaxed;
    if !SCAN_OWNS.load(Relaxed) || crate::now_ms() - SCAN_SEEN.load(Relaxed) < 1000 {
        return;
    }
    SCAN_OWNS.store(false, Relaxed);
    let mut st = c.shared.lock().expect("ui state");
    if unscanned(&st) && st.pairing.sign_in.is_none() {
        crate::pairing_run::stop_link("cancelled");
        st.linking.link = None;
        st.linking.inline = false;
        drop(st);
        crate::wake();
    }
}

pub fn scan_to_sign_in(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    use crate::linking::NewDevice as N;
    use gryt_core::user_settings as us;
    let st = c.shared.lock().expect("ui state").clone();
    if guests_here() {
        return button("account-sign-in-phone", ui::Tone::Neutral, ui::Size::Small, us::SIGN_IN_PHONE, |c| {
            c.shared.lock().expect("ui state").linking.link = Some(N::Warn);
        }, cx)
        .self_start()
        .into_any_element();
    }
    SCAN_SEEN.store(crate::now_ms(), std::sync::atomic::Ordering::Relaxed);
    if st.linking.link.is_none() {
        let me = cx.entity();
        cx.defer(move |cx| me.update(cx, |c, cx| {
            start_scan(c);
            cx.notify();
        }));
    }
    let link = st.linking.link.as_ref().filter(|_| st.linking.inline);
    if let Some(N::Ended(_)) = link {
        return div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_size(px(t::TEXT_SM)).child(us::SCAN_FAILED))
            .child(div().child(button("account-scan-retry", ui::Tone::Neutral, ui::Size::Small, "Try again", |c| {
                let mut st = c.shared.lock().expect("ui state");
                st.linking.link = None;
                st.linking.inline = false;
            }, cx)))
            .into_any_element();
    }
    let showing = match link {
        Some(N::Showing { qr, code, .. }) => Some((qr.clone(), code.clone())),
        _ => None,
    };
    let big = BIG_QR.load(std::sync::atomic::Ordering::Relaxed);
    let side = if big { 320.0 } else { 176.0 };
    let code_box = match &showing {
        Some((qr, _)) => div()
            .id("account-scan-qr")
            .flex_none()
            .size(px(side))
            .cursor_pointer()
            .child(crate::linking::qr_code_sized(&p::link_url(qr), side))
            .on_release(cx.listener(|_, _, _, cx| {
                BIG_QR.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                cx.notify();
            }))
            .into_any_element(),
        None => div()
            .flex_none()
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE_RAISED))
            .child(ui::spinner("account-scan-spinner", 16.0))
            .into_any_element(),
    };
    let copy = showing.as_ref().map(|(_, code)| div().mt_1().child(crate::linking::copy_code("account-scan-copy", ui::Size::Small, code.clone(), &st, cx)));
    let no_camera = showing.map(|(_, code)| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.0))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .child(us::SCAN_NO_CAMERA.0)
            .child(div().font_family(t::font_mono()).text_color(rgb(t::TEXT)).child(code))
            .child(us::SCAN_NO_CAMERA.1)
    });
    div()
        .flex()
        .when(big, |d| d.flex_col().items_start())
        .when(!big, |d| d.items_center())
        .gap_4()
        .child(code_box)
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(us::SIGN_IN_PHONE))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(us::SCAN_TEXT))
                .children(no_camera)
                .children(copy),
        )
        .into_any_element()
}

fn approve_code(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    use crate::linking::NewDevice as N;
    let link = view.linking.link.as_ref().filter(|_| view.linking.inline);
    if link.is_none() && guests_here() {
        return show_code("signin-code", ui::Tone::Primary, cx).into_any_element();
    }
    let showing = match link {
        Some(N::Showing { qr, code, .. }) => Some((qr.clone(), code.clone())),
        _ => None,
    };
    let middle = match (link, &showing) {
        (_, Some((_, code))) => div().font_family(t::font_mono()).text_size(px(34.0)).line_height(px(40.0)).text_color(rgb(t::TEXT)).child(code.clone()).into_any_element(),
        (Some(N::Ended(_)), _) => button("signin-new-code", ui::Tone::Neutral, ui::Size::Small, p::SIGN_IN_NEW_CODE, |c| {
            let mut st = c.shared.lock().expect("ui state");
            st.linking.link = None;
            st.linking.inline = false;
        }, cx)
        .into_any_element(),
        _ => ui::spinner("signin-code-spinner", 16.0),
    };
    let copy = showing.as_ref().map(|(_, code)| crate::linking::copy_code("signin-copy-code", ui::Size::Medium, code.clone(), view, cx));
    let qr_open = QR.load(std::sync::atomic::Ordering::Relaxed);
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_5()
                .rounded(px(t::radius_md()))
                .bg(rgb(t::BG))
                .child(middle)
                .children(copy)
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(p::SIGN_IN_WAITING)),
        )
        .children(showing.map(|(qr, _)| {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(text_link("signin-qr", p::SIGN_IN_QR, |_| {
                    QR.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                }, cx))
                .children(qr_open.then(|| div().flex().justify_center().child(crate::linking::qr_code(&p::link_url(&qr)))))
        }))
        .into_any_element()
}

fn later(c: &mut Client) {
    use crate::linking::NewDevice as N;
    let mut st = c.shared.lock().expect("ui state");
    st.pairing.sign_in = None;
    if st.linking.inline && matches!(st.linking.link, None | Some(N::Opening | N::Showing { .. } | N::Ended(_))) {
        crate::pairing_run::stop_link("cancelled");
        st.linking.link = None;
        st.linking.inline = false;
    }
}

pub fn sign_in(view: &Shared, field: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let reset_at = view.pairing.sign_in?;
    if crate::linking::dialog_open(&view.linking) {
        return None;
    }
    let steps = p::SIGN_IN_STEPS.iter().enumerate().map(|(i, step)| div().flex().child(div().flex_none().w(px(20.0)).child(format!("{}.", i + 1))).child(*step));
    let intro = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_color(rgb(t::MUTED)).child(p::SIGN_IN_INTRO))
        .child(div().flex().flex_col().pl(px(4.0)).line_height(px(t::TEXT_SM * 1.7)).children(steps));
    let foot = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(if view.pairing.words {
            div().into_any_element()
        } else {
            text_link("signin-words", p::SIGN_IN_WORDS, |c| edit(c, |s| s.words = true), cx).into_any_element()
        })
        .child(button("signin-later", ui::Tone::Neutral, ui::Size::Medium, p::SIGN_IN_LATER, later, cx));
    let body = div()
        .mt_3()
        .flex()
        .flex_col()
        .gap_4()
        .text_size(px(t::TEXT_SM))
        .child(intro)
        .child(approve_code(view, cx))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(p::SIGN_IN_NOTE))
        .children(reset_at.map(|at| alert(Severity::Info, p::sign_in_reset_note(&short_date(at)))))
        .children(view.pairing.words.then(|| words_panel(field, reset_at.is_none(), cx)))
        .child(foot);
    Some(backdrop("sign-in-approval", popup(448.0).child(title(p::SIGN_IN_TITLE)).child(body)))
}

pub fn warning(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let at = view.pairing.warning?;
    let body = div()
        .mt_3()
        .flex()
        .flex_col()
        .gap_3()
        .text_size(px(t::TEXT_SM))
        .child(p::warning_body(&short_date(at)))
        .child(
            row()
                .child(button("warning-stop", ui::Tone::Danger, ui::Size::Medium, p::WARNING_STOP, crate::account_key::stop, cx))
                .child(button("warning-me", ui::Tone::Neutral, ui::Size::Medium, p::WARNING_ME, |c| {
                    edit(c, |s| s.warning = None);
                }, cx)),
        );
    Some(backdrop("sign-in-warning", popup(448.0).child(title(p::WARNING_TITLE)).child(body)))
}

pub fn new_key(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let day = view.pairing.new_key.clone()?;
    let date = key_book::day_ms(&day).map_or(day, |ms| crate::locale_skeleton(ms, "MMMd", "%b %-d"));
    let change = ui::button("new-key-password", ui::Tone::Neutral, ui::Size::Medium).child(key_book::CHANGE_PASSWORD).on_release(
        cx.listener(|c, _, _, cx| {
            edit(c, |s| s.new_key = None);
            cx.open_url(&gryt_core::oidc::account_url(&crate::account::issuer()));
            cx.notify();
        }),
    );
    let body = div()
        .flex()
        .flex_col()
        .gap_4()
        .text_size(px(t::TEXT_SM))
        .child(div().text_color(rgb(t::MUTED)).child(key_book::body(&date)))
        .child(row().justify_end().child(change).child(button("new-key-me", ui::Tone::Primary, ui::Size::Medium, key_book::I_RESET_IT, |c| {
            edit(c, |s| s.new_key = None);
        }, cx)));
    Some(backdrop("key-book-new-key", popup(448.0).child(title(key_book::TITLE)).child(body)))
}

pub fn not_me(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::approve_ticket as at;
    if !view.pairing.not_me {
        return None;
    }
    let change = ui::button("not-me-password", ui::Tone::Primary, ui::Size::Medium).child(at::CHANGE_PASSWORD).on_release(
        cx.listener(|c, _, _, cx| {
            edit(c, |s| s.not_me = false);
            cx.open_url(&gryt_core::oidc::account_url(&crate::account::issuer()));
            cx.notify();
        }),
    );
    let body = div()
        .flex()
        .flex_col()
        .gap_4()
        .text_size(px(t::TEXT_SM))
        .child(div().text_color(rgb(t::MUTED)).child(at::NOT_ME_BODY))
        .child(row().justify_end().child(button("not-me-later", ui::Tone::Neutral, ui::Size::Medium, at::LATER, |c| edit(c, |s| s.not_me = false), cx)).child(change));
    Some(backdrop("approve-not-me", popup(448.0).child(title(at::NOT_ME_TITLE)).child(body)))
}

pub fn denied(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::approve_ticket as at;
    if !view.pairing.denied {
        return None;
    }
    let words = text_link("denied-words", at::USE_WORDS, |c| {
        edit(c, |s| {
            s.denied = false;
            s.sign_in = Some(None);
            s.words = true;
        })
    }, cx);
    let again = button("denied-again", ui::Tone::Primary, ui::Size::Medium, at::ASK_AGAIN, |c| {
        edit(c, |s| s.denied = false);
        crate::account::resume_pending(c.shared.clone());
    }, cx);
    let body = div()
        .mt(px(6.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .child(at::DENIED_BODY)
        .child(at::DENIED_MISTAKE)
        .child(
            div()
                .mt_4()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(words)
                .child(row().child(button("denied-close", ui::Tone::Neutral, ui::Size::Medium, at::CLOSE, |c| edit(c, |s| s.denied = false), cx)).child(again)),
        );
    Some(backdrop("approve-denied", popup(448.0).child(title(at::DENIED_TITLE)).child(body)))
}

pub fn linked_toast(st: &mut Shared, device_id: &str, name: Option<&str>, servers: usize, now: i64) {
    toasts::push(
        st,
        toasts::Toast {
            id: format!("linked-device-{device_id}"),
            text: p::linked_device_toast_text(name, servers),
            action: Some((p::LINKED_YOUR_DEVICES.into(), toasts::Action::YourDevices)),
            until: now + p::LINKED_TOAST_MS,
            tone: toasts::Tone::Plain,
            stacked: true,
            close: true,
            second: None,
            place: None,
            icon: None,
        },
    );
}
