//! `HandoverRequestDialog`, `SignInApproval`, `ApproveThisDevice` and the
//! linked-device toast. What their answers do needs an account, MLS or the
//! linking relay, so those say they aren't ported.

use crate::identity_prompts::{backdrop, button, popup, title};
use crate::{theme as t, toasts, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity};
use crate::theme::{rgb};
use gryt_core::identity_prompts::short_date;
use gryt_core::pairing as p;

#[derive(Debug, Clone, Default)]
pub struct State {
    /// `handoverRequests`: device name, host and code. The first one shows.
    pub handover: Vec<(String, String, String)>,
    /// `needed`, with its `resetAt`.
    pub sign_in: Option<Option<i64>>,
    pub warning: Option<i64>,
    /// `words !== null`, the words panel open in either dialog.
    pub words: bool,
    /// A host awaiting approval, with `ownHandover` for it if there is one.
    pub this_device: Option<Option<p::OwnHandover>>,
    pub this_later: bool,
    pub fresh: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
    Success,
}

/// `Alert`: a tinted note at radius-surface, `px-4 py-3 text-sm`.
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

/// `.gryt-link`: accent-11, underlined at rest in 42% of it.
fn text_link(id: &'static str, label: &'static str, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::ACCENT_11))
        .underline()
        .text_decoration_color(gpui::Hsla::from(rgb(t::ACCENT_11)).opacity(0.42))
        .child(label)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |c, _, _, cx| {
                on(c);
                cx.notify();
            }),
        )
}

/// The words panel both dialogs open. Gryt's field is `type="password"`;
/// the port's field has no masked mode, so the words show as typed.
fn words_panel(field: &Entity<crate::composer::Composer>, lost: bool, cx: &mut Context<Client>) -> gpui::Div {
    boxed()
        .gap_2()
        .child(div().flex().flex_col().gap_1().child(crate::create_channel::field_label(p::WORDS_LABEL, false)).child(field.clone()))
        .child(
            row()
                .items_center()
                .child({
                    let field = field.clone();
                    ui::button("pair-words-use", ui::Tone::Primary, ui::Size::Small).child(p::WORDS_USE).on_mouse_down(
                        gpui::MouseButton::Left,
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

/// `open`: the link dialog, with its warning first, since guest identities here would be lost.
fn show_code(id: &'static str, tone: ui::Tone, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    button(id, tone, ui::Size::Medium, p::SHOW_CODE, |c| {
        let mut st = c.shared.lock().expect("ui state");
        st.linking.inline = false;
        st.linking.link = Some(crate::linking::NewDevice::Warn);
    }, cx)
}

/// `listGuestScopes().length > 0`: linking here would replace guest identities, so it warns first.
fn guests_here() -> bool {
    crate::local_store::get_item(gryt_core::guest_claims::HISTORY_KEY)
        .and_then(|h| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&h).ok())
        .is_some_and(|m| !m.is_empty())
}

/// `ApproveCode`'s `startInline`, once a frame: the sign-in dialog shows its code in place.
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

/// `ApproveCode`: the link code in place; once it's typed, the link dialog takes over.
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

/// Later, and closing the dialog: `stopInline` drops a code nobody scanned.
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

/// `HandoverRequestDialog`, 28rem.
pub fn handover(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (device, host, code) = view.pairing.handover.first()?.clone();
    let body = div()
        .mt_3()
        .flex()
        .flex_col()
        .gap_3()
        .text_size(px(t::TEXT_SM))
        .child(p::handover_body(&host))
        .child(
            boxed()
                .items_center()
                .gap_1()
                .child(p::HANDOVER_ASK)
                .child(
                    div()
                        .font_family(t::font_mono_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(px(24.0))
                        .line_height(px(32.0))
                        .child(code),
                ),
        )
        .child(
            row()
                .child(button("handover-yes", ui::Tone::Primary, ui::Size::Medium, p::HANDOVER_YES, |c| {
                    c.say_not_ported("Handing a server over to your key");
                }, cx))
                .child(button("handover-no", ui::Tone::Neutral, ui::Size::Medium, p::HANDOVER_NO, |c| {
                    edit(c, |s| {
                        s.handover.remove(0);
                    });
                }, cx)),
        );
    Some(backdrop("handover", popup(448.0).child(title(p::handover_title(&device))).child(body)))
}

/// `SignInApproval`'s first dialog, 28rem. Hidden while the link dialog is up.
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

/// `SignInApproval`'s second dialog: somebody else asked for a reset.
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

/// `ApproveThisDevice`, 28rem.
pub fn this_device(view: &Shared, field: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let handover = view.pairing.this_device.as_ref().filter(|_| !view.pairing.this_later)?;
    let waiting = handover.as_ref().filter(|h| !h.denied);
    let panel = waiting.map(|h| {
        let (before, after) = p::WAITING_CHECK;
        boxed()
            .gap_1()
            .child(
                div()
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(p::waiting_for(h.holder.as_deref(), h.seen_at.map(short_date).as_deref())),
            )
            .child(
                gpui::StyledText::new(format!("{before}{}{after}", h.code)).with_highlights(vec![(
                    before.len()..before.len() + h.code.len(),
                    gpui::HighlightStyle { font_weight: Some(gpui::FontWeight::SEMIBOLD), ..Default::default() },
                )])
                .with_font_family_overrides(vec![(before.len()..before.len() + h.code.len(), t::font_mono_semibold().into())]),
            )
            .children(h.at.map(|at| div().text_color(rgb(t::MUTED)).child(p::takes_over(&short_date(at)))))
    });
    let lower = if view.pairing.words {
        words_panel(field, false, cx)
    } else if view.pairing.fresh {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(alert(Severity::Warning, p::THIS_FRESH))
            .child(
                row()
                    .child(button("this-reset", ui::Tone::Danger, ui::Size::Small, p::THIS_RESET, |c| {
                        c.say_not_ported("Resetting your key");
                    }, cx))
                    .child(button("this-fresh-cancel", ui::Tone::Neutral, ui::Size::Small, p::CANCEL, |c| {
                        edit(c, |s| s.fresh = false);
                    }, cx)),
            )
    } else {
        row()
            .child(button("this-no-phone", ui::Tone::Neutral, ui::Size::Small, p::THIS_NO_PHONE, |c| {
                edit(c, |s| s.words = true);
            }, cx))
            .child(button("this-lost", ui::Tone::Ghost, ui::Size::Small, p::THIS_LOST, |c| {
                edit(c, |s| s.fresh = true);
            }, cx))
    };
    let body = div()
        .mt_3()
        .flex()
        .flex_col()
        .gap_3()
        .text_size(px(t::TEXT_SM))
        .child(p::THIS_BODY)
        .children(panel)
        .children(handover.as_ref().filter(|h| h.denied).map(|_| alert(Severity::Warning, p::THIS_DENIED)))
        .child(show_code("this-code", if waiting.is_some() { ui::Tone::Neutral } else { ui::Tone::Primary }, cx))
        .child(lower)
        .child(row().child(button("this-later", ui::Tone::Ghost, ui::Size::Small, p::THIS_LATER, |c| {
            edit(c, |s| s.this_later = true);
        }, cx)));
    Some(backdrop("approve-this-device", popup(448.0).child(title(p::THIS_TITLE)).child(body)))
}

/// `showLinkedDeviceToast`: 30 seconds, one per device, redrawn rather than
/// stacked when the same install turns up on another server.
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
        },
    );
}
