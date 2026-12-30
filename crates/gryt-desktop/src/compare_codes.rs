use gryt_core::lang::tr;
use gryt_core::trf;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;

use crate::theme::rgb;
use crate::{theme as t, ui, Client, Shared};

#[derive(Clone, Debug, PartialEq)]
pub struct Compare {
    pub peer: String,
    pub name: String,
    pub different: bool,
    pub offer: bool,
}

pub fn open(this: &Client, peer: &str, name: &str) {
    this.shared.lock().expect("ui state").compare = Some(Compare { peer: peer.into(), name: name.into(), different: false, offer: false });
}

pub fn shown_key(decision: &gryt_core::peer_pins::Decision) -> Option<(String, String)> {
    use gryt_core::peer_pins::Decision;
    match decision {
        Decision::Known { pin, .. } => Some((pin.thumbprint.clone(), pin.dm_public_key.clone())),
        Decision::Changed { verified, .. } => Some((verified.identity_thumbprint.clone(), gryt_core::identity::b64url(&verified.dm_public_key))),
        _ => None,
    }
}

fn theirs(view: &Shared, peer: &str) -> Option<(String, String, Option<i64>)> {
    let decision = &view.key_states.get(peer)?.decision;
    let (thumb, dm) = shown_key(decision)?;
    let at = match decision {
        gryt_core::peer_pins::Decision::Known { pin, .. } => pin.compared_at,
        _ => None,
    };
    Some((thumb, dm, at))
}

pub fn code(view: &Shared, peer: &str) -> Option<(String, Option<i64>)> {
    use gryt_core::comparison_code::{comparison_code, Side};
    let (own_thumb, own_dm) = view.own_compare.as_ref()?;
    let (thumb, dm, at) = theirs(view, peer)?;
    let mine = Side { thumbprint: own_thumb, dm_public_key: own_dm, person_public_key: None };
    let them = Side { thumbprint: &thumb, dm_public_key: &dm, person_public_key: None };
    Some((comparison_code(&mine, &them), at))
}

fn set(this: &Client, f: impl FnOnce(&mut Compare)) {
    if let Some(c) = this.shared.lock().expect("ui state").compare.as_mut() {
        f(c);
    }
}

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let c = view.compare.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.shared.lock().expect("ui state").compare = None);
    let (peer, name) = (c.peer.clone(), c.name.clone());
    let code = code(view, &peer);
    let button = |id: &'static str, tone, label: String| ui::button(id, tone, ui::Size::Small).child(label);
    let text = |s: String| div().text_size(px(t::TEXT_SM)).line_height(px(21.0)).text_color(rgb(t::NEUTRAL_11)).child(s);
    let mut body = crate::confirm_dialog::popup(448.0, trf!("Compare codes with {name}", name).into()).child(match &code {
        None => text(trf!("There\u{2019}s no key from {name} on this device yet, so there\u{2019}s nothing to compare.", name)).into_any_element(),
        Some((code, compared)) => div()
            .flex()
            .flex_col()
            .gap_3()
            .child(text(trf!("Read these numbers to each other on a call, show them with a screen share, or compare in person. If {name} sees the same ones, nobody is in between.", name)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .p_4()
                    .gap_y(px(10.0))
                    .rounded(px(t::radius_md()))
                    .bg(rgb(t::NEUTRAL_1))
                    .font_family(t::font_mono())
                    .text_size(px(t::TEXT_LG))
                    .text_color(rgb(t::ACCENT_12))
                    .children(code.split_whitespace().map(|g| div().w(px(416.0 / 4.0 - 8.0)).flex().justify_center().child(g.to_string()))),
            )
            .children(c.different.then(|| crate::pairing::alert(crate::pairing::Severity::Warning, trf!("Don\u{2019}t trust this key. Somebody may be between you and {name}. Check again on another app or in person.", name))))
            .children(compared.filter(|_| !c.different).map(|at| text(gryt_core::trf!("You compared codes on {date}.", date = crate::at_pattern(at, gryt_core::lang::tr("{mon} {day}, {year}"))))))
            .into_any_element(),
    });
    let compared = code.as_ref().and_then(|(_, at)| *at).is_some();
    let mut row = div().flex().flex_wrap().justify_end().gap_2();
    if c.offer {
        body = body.child(text(trf!("A new key usually means {name}\u{2019}s old messages are gone from their side. You can send them your copy of this conversation.", name)));
        row = row.child(button("compare-not-now", ui::Tone::Neutral, tr("Not now").into()).on_release(close(cx)));
        row = row.child(button("compare-send", ui::Tone::Primary, tr("Send them your copy").into()).on_release(send_copy(&peer, &name, cx)));
    } else {
        if let (Some(_), Some(conversation)) = (&code, view.dm_open.clone().filter(|_| crate::chat::dm_peer(view).as_deref() == Some(peer.as_str()))) {
            row = row.child(button("compare-call", ui::Tone::Neutral, trf!("Call {name}", name)).on_release(cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").compare = None;
                this.start_call(&conversation);
                cx.notify();
            })));
        }
        if code.is_some() && !compared {
            row = row.child(button("compare-different", ui::Tone::Neutral, tr("Not the same").into()).on_release(cx.listener(|this, _, _, cx| {
                set(this, |c| c.different = true);
                cx.notify();
            })));
            let (p, n) = (peer.clone(), name.clone());
            let (thumbprint, dm_public_key) = theirs(view, &peer).map(|(t, d, _)| (t, d)).unwrap_or_default();
            row = row.child(button("compare-match", ui::Tone::Primary, tr("They match").into()).on_release(cx.listener(move |this, _, _, cx| {
                if let Some(mls) = this.shared.lock().expect("ui state").mls.clone() {
                    let _ = mls.send(crate::mls_desktop::Job::MarkCompared { peer: p.clone(), name: n.clone(), thumbprint: thumbprint.clone(), dm_public_key: dm_public_key.clone() });
                }
                cx.notify();
            })));
        }
        if compared && view.mls.is_some() {
            row = row.child(button("compare-offer", ui::Tone::Neutral, tr("Send them your copy").into()).on_release(cx.listener(|this, _, _, cx| {
                set(this, |c| c.offer = true);
                cx.notify();
            })));
        }
        if code.is_none() || compared {
            row = row.child(button("compare-close", ui::Tone::Neutral, tr("Close").into()).on_release(close(cx)));
        }
    }
    Some(crate::confirm_dialog::backdrop("compare-codes", body.child(row)))
}

fn close(cx: &mut Context<Client>) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").compare = None;
        cx.notify();
    })
}

fn send_copy(peer: &str, name: &str, cx: &mut Context<Client>) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let (peer, name) = (peer.to_string(), name.to_string());
    cx.listener(move |this, _, _, cx| {
        let mut st = this.shared.lock().expect("ui state");
        if let (Some(mls), Some(conversation_id)) = (st.mls.clone(), st.dm_open.clone()) {
            let _ = mls.send(crate::mls_desktop::Job::ShareHistory { conversation_id, to: peer.clone(), name: name.clone() });
        }
        st.compare = None;
        cx.notify();
    })
}
