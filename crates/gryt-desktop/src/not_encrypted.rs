use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use gryt_core::sealed_message::{Blocked, SealDecision};

use crate::theme::{self as t, rgb};
use crate::{Client, Shared};

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs").join("unencrypted-marks-hidden.json"))
}

static HIDDEN: LazyLock<Mutex<HashMap<String, i64>>> =
    LazyLock::new(|| Mutex::new(path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));
static OPEN: Mutex<Option<String>> = Mutex::new(None);
static CLOSED: AtomicI64 = AtomicI64::new(0);
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn key(host: &str, conversation_id: &str) -> String {
    format!("{host}/{conversation_id}")
}

pub fn marks_hidden(host: &str, conversation_id: &str) -> bool {
    HIDDEN.lock().expect("marks hidden").contains_key(&key(host, conversation_id))
}

fn set_hidden(host: &str, conversation_id: &str, hidden: bool) {
    let mut all = HIDDEN.lock().expect("marks hidden");
    if hidden {
        all.insert(key(host, conversation_id), crate::now_ms());
    } else {
        all.remove(&key(host, conversation_id));
    }
    if let (Some(p), Ok(b)) = (path(), serde_json::to_vec(&*all)) {
        crate::mls_desktop::write(&p, &b);
    }
}

fn close() {
    CLOSED.store(crate::now_ms(), Relaxed);
    *OPEN.lock().expect("not encrypted") = None;
}

pub fn close_if_open() -> bool {
    let open = OPEN.lock().expect("not encrypted").is_some();
    if open {
        close();
    }
    open
}

pub fn why(changed: Option<&str>, first: Option<Blocked>, who: Option<&str>, server: &str) -> String {
    if let Some(name) = changed {
        return trf!("{name}\u{2019}s app is using a different key than last time. That\u{2019}s normal after a reinstall or a new phone. It\u{2019}s also what somebody pretending to be them would look like, so nothing is encrypted to it until you say so.", name);
    }
    let readable = trf!("Whoever runs {server} can read what you send here.", server);
    let name = who.unwrap_or(tr("Somebody here"));
    match first {
        Some(Blocked::OwnKey) => return format!("{readable} {}", tr("This device has no DM key yet.")),
        Some(Blocked::Claimed) => return format!("{readable} {}", trf!("Another member here had {name}\u{2019}s key first, so messages stay with them.", name)),
        Some(Blocked::Conflict) => return format!("{readable} {}", trf!("{name} and another member here have the same key, so neither can be used.", name)),
        _ => {}
    }
    let unusable = first == Some(Blocked::Unusable);
    match who {
        Some(name) if unusable => format!("{readable} {}", trf!("{name}\u{2019}s key didn\u{2019}t check out, which usually means their app is too old for this.", name)),
        Some(name) => format!("{readable} {}", trf!("{name}\u{2019}s app hasn\u{2019}t set up a key for this server yet.", name)),
        None => readable,
    }
}

// The header's "Not encrypted" and what clicking it says, as Gryt's `NotEncryptedPopover`.
pub fn badge(badge: gpui::Stateful<gpui::Div>, view: &Shared, c: &gryt_core::dm::Conversation, server: &str, cx: &mut Context<Client>) -> AnyElement {
    let id = c.conversation_id.clone();
    let open = OPEN.lock().expect("not encrypted").as_deref() == Some(id.as_str());
    let trigger = badge.role(gpui::Role::Button).aria_label(tr("Not encrypted. Why, and what to do")).cursor_pointer().underline().on_mouse_down(
        MouseButton::Left,
        cx.listener({
            let id = id.clone();
            move |_, _, _, cx| {
                let mut o = OPEN.lock().expect("not encrypted");
                *o = if o.is_none() && crate::now_ms() - CLOSED.load(Relaxed) >= 100 { Some(id.clone()) } else { None };
                cx.notify();
            }
        }),
    );
    div()
        .relative()
        .child(trigger)
        .when(open, |d| d.child(gpui::deferred(popover(view, c, server, cx)).with_priority(1)))
        .into_any_element()
}

fn popover(view: &Shared, c: &gryt_core::dm::Conversation, server: &str, cx: &mut Context<Client>) -> AnyElement {
    let blocked = match crate::group_dm::decision(view, c) {
        SealDecision::Plaintext(b) => b,
        SealDecision::Seal(_) => Vec::new(),
    };
    let name = |id: &str| view.members.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_else(|| tr("Somebody here").into());
    let who = blocked.first().map(|(id, _)| name(id));
    let changed = blocked.iter().find(|(_, r)| *r == Blocked::Changed).map(|(id, _)| (id.clone(), name(id)));
    let first = blocked.first().map(|(_, r)| *r);
    let id = c.conversation_id.clone();
    let host = view.host.clone();
    let hidden = marks_hidden(&host, &id);
    let asked = ASKED.lock().expect("not encrypted").contains(&id);
    let para = |text: String| div().text_size(px(13.0)).line_height(px(19.5)).text_color(rgb(t::NEUTRAL_11)).child(text);
    let note = |text: &'static str| div().text_size(px(11.0)).line_height(px(15.4)).text_color(rgb(t::NEUTRAL_10)).child(text);
    let title = match &changed {
        Some((_, n)) => trf!("Not encrypted: {name}\u{2019}s key changed", name = n),
        None => tr("Not encrypted").to_string(),
    };

    let help = (!blocked.is_empty() && !matches!(first, Some(Blocked::OwnKey | Blocked::Conflict | Blocked::Claimed))).then(|| {
        let mut col = div().flex().flex_col().gap(px(10.0)).child(div().mt_1().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr("What can I do?")));
        match changed.clone() {
            Some((peer, n)) => {
                col = col.child(para(trf!("Compare codes with {name} on a call or in person. If they match, the key is theirs.", name = n))).child(
                    div().flex().child(crate::ui::button("not-encrypted-compare", crate::ui::Tone::Primary, crate::ui::Size::Small).child(tr("Compare codes")).on_release(
                        cx.listener(move |this, _, _, cx| {
                            close();
                            crate::compare_codes::open(this, &peer, &n);
                            cx.notify();
                        }),
                    )),
                );
            }
            None => {
                let who = who.clone().unwrap_or_default();
                let label = if asked { tr("Asked").to_string() } else { trf!("Ask {who} to update", who) };
                let (conversation_id, ask_id) = (id.clone(), id.clone());
                col = col
                    .child(para(trf!("Nothing on your side. {who}\u{2019}s app sets up a key by itself the next time they open an up-to-date Gryt. When it does, this conversation switches to encrypted on its own, and a line in it says so.", who)))
                    .child(div().flex().items_center().child(crate::ui::button("not-encrypted-ask", crate::ui::Tone::Primary, crate::ui::Size::Small).when(asked, |b| b.opacity(0.5)).child(label).on_release(
                        cx.listener(move |this, _, _, cx| {
                            let mut a = ASKED.lock().expect("not encrypted");
                            if a.contains(&ask_id) {
                                return;
                            }
                            a.push(ask_id.clone());
                            drop(a);
                            let text = tr("Could you update Gryt when you get a chance? Our messages here can\u{2019}t be encrypted until your app sets up a key.").to_string();
                            let held = crate::group_dm::Held { conversation_id: conversation_id.clone(), text, reply_to: None, files: Vec::new(), edit: None, edit_files: false, asked_for: None };
                            crate::group_dm::send(&this.shared, this.commands.clone(), held, false);
                            cx.notify();
                        }),
                    )))
                    .child(note(tr("Sends them one short message saying why. It isn\u{2019}t encrypted either.")));
            }
        }
        col
    });

    div()
        .id("not-encrypted-popover")
        .absolute()
        .top(px(24.0))
        .left_0()
        .w(px(384.0))
        .p_4()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .rounded(px(t::radius_popup()))
        .map(crate::ui::glass)
        .text_color(rgb(t::TEXT))
        .cursor_default()
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            close();
            cx.notify();
        }))
        .child(div().text_size(px(15.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::DANGER_11)).child(title))
        .child(para(why(changed.as_ref().map(|(_, n)| n.as_str()), first, who.as_deref(), server)))
        .children(help)
        .child(div().my_1().h(px(1.0)).bg(rgb(t::NEUTRAL_6)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(crate::ui::button("not-encrypted-marks", crate::ui::Tone::Ghost, crate::ui::Size::XSmall).flex_none().child(if hidden { tr("Mark messages here again") } else { tr("Stop marking messages here") }).on_release(
                    cx.listener(move |_, _, _, cx| {
                        set_hidden(&host, &id, !hidden);
                        cx.notify();
                    }),
                ))
                .child(note(tr("The header keeps saying it."))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{why, Blocked};

    #[test]
    fn says_why_as_gryt_does() {
        assert_eq!(why(None, None, None, "Parity"), "Whoever runs Parity can read what you send here.");
        assert!(why(None, Some(Blocked::NoKey), Some("Ivy"), "Parity").ends_with("Ivy\u{2019}s app hasn\u{2019}t set up a key for this server yet."));
        assert!(why(None, Some(Blocked::Unusable), Some("Ivy"), "Parity").contains("Ivy\u{2019}s key didn\u{2019}t check out"));
        assert!(why(Some("Ivy"), Some(Blocked::Changed), Some("Ivy"), "Parity").starts_with("Ivy\u{2019}s app is using a different key than last time."));
        assert!(why(None, Some(Blocked::OwnKey), Some("Ivy"), "Parity").ends_with("This device has no DM key yet."));
        assert!(why(None, Some(Blocked::Claimed), Some("Ivy"), "Parity").ends_with("Another member here had Ivy\u{2019}s key first, so messages stay with them."));
        assert!(why(None, Some(Blocked::Conflict), Some("Ivy"), "Parity").ends_with("Ivy and another member here have the same key, so neither can be used."));
    }
}
