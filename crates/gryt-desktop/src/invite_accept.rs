//! `InviteAcceptModal` and `LeaveServer`. The invite looks the server up for
//! real. Joining, signing in and leaving aren't ported: this port's server
//! list is fixed at start, it has no accounts, and a leave is a real emit.

use crate::identity_prompts::{backdrop, popup, title};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};
use gryt_core::invite_dialog::{self as id, Action, Lookup};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct Invite {
    pub host: String,
    pub code: String,
    pub lookup: Lookup,
    pub already_member: bool,
    pub invite_required: bool,
    pub account_required: bool,
    pub awaiting: bool,
    pub joining: bool,
    pub join_error: String,
}

/// `fetchServerInfo`: plain first, the other scheme only when nothing
/// answered, and an 8 second ceiling.
pub fn look_up(host: String, into: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        let lookup = fetch_info(&host);
        if let Some(invite) = into.lock().expect("ui state").invite.as_mut().filter(|i| i.host == host) {
            invite.lookup = lookup;
        }
        crate::wake();
    });
}

/// Blocks for up to 8 seconds a scheme.
pub fn fetch_info(host: &str) -> Lookup {
    {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let get = |scheme: &str| {
            let url = format!("{scheme}://{host}/info");
            rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(8), gryt_core::http::get(&url, 64 * 1024)).await })
        };
        let lookup = match get("http") {
            // A redirect is a server that only speaks https: `fetch` would follow it.
            Ok(Ok(r)) if !(300..400).contains(&r.status) => Ok(r),
            Ok(_) => match get("https") {
                Ok(r) => r.map_err(|_| id::NOTHING_ANSWERED.to_string()),
                Err(_) => Err("No response from this server. It may be advertising an address it is not reachable on.".to_string()),
            },
            Err(_) => Err("No response from this server. It may be advertising an address it is not reachable on.".to_string()),
        };
        let lookup = match lookup {
            Ok(r) if r.status == 404 => Lookup::Private,
            Ok(r) if r.status >= 400 => Lookup::Error(id::responded_with(r.status)),
            Ok(r) => match serde_json::from_slice::<serde_json::Value>(&r.body) {
                Ok(v) => Lookup::Info(id::Info::from_json(&v)),
                Err(_) => Lookup::Error("Server is not responding".into()),
            },
            Err(message) => Lookup::Error(message),
        };
        lookup
    }
}

fn close(c: &Client) {
    let mut st = c.shared.lock().expect("ui state");
    if !st.invite.as_ref().is_some_and(|i| i.joining) {
        st.invite = None;
    }
}

fn input<'a>(invite: &'a Invite, typed: &'a str) -> id::Input<'a> {
    id::Input {
        link_code: &invite.code,
        typed_code: typed,
        lookup: &invite.lookup,
        signed_in: Some(false),
        already_member: invite.already_member,
        invite_required: invite.invite_required,
        account_required: invite.account_required,
        awaiting_approval: invite.awaiting,
    }
}

/// The Join button: `onJoin` with the view's code and the note.
pub fn press_join(c: &mut Client, cx: &mut Context<Client>) {
    let Some(invite) = c.shared.lock().expect("ui state").invite.clone() else { return };
    let typed = gryt_core::invites::normalize_code(c.invite_code.read(cx).text());
    let v = id::view(&input(&invite, &typed));
    if !matches!(v.action, Action::Join { disabled: false, .. }) || invite.joining {
        return;
    }
    let note = c.invite_note.read(cx).text().to_string();
    if let Some(i) = c.shared.lock().expect("ui state").invite.as_mut() {
        i.joining = true;
        i.join_error.clear();
    }
    let code = (!v.code.is_empty()).then_some(v.code);
    crate::add_server::start_join(c, crate::add_server::Origin::Invite, invite.host, code, note);
}

/// `InviteAcceptModal`, 26.25rem.
pub fn dialog(view: &Shared, code: &Entity<crate::composer::Composer>, note: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let invite = view.invite.as_ref()?;
    let typed = gryt_core::invites::normalize_code(code.read(cx).text());
    let v = id::view(&input(invite, &typed));
    let info = match &invite.lookup {
        Lookup::Info(i) => Some(i.clone()),
        _ => None,
    };
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| invite.host.clone());
    let muted = |s: String| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).text_center().child(s);

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(div().flex().items_center().gap_2().child(icons::icon(icons::ENVELOPE_FILL, 16.0, t::TEXT)).child(title(id::TITLE)))
        .child(
            ui::icon_button("invite-x", ui::Tone::Ghost, ui::Size::XSmall)
                .aria_label("Close")
                .child(icons::icon(icons::X_REGULAR, 16.0, t::MUTED))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    close(this);
                    cx.notify();
                })),
        );

    let mut p = popup(420.0).child(header);
    if invite.lookup == Lookup::Loading {
        p = p.child(div().flex().items_center().justify_center().py_8().child(ui::spinner("invite-loading", 24.0)));
    } else {
        // The server's own icon once `/info` answered, its generated one until then.
        let icon_url = info.as_ref().map(|_| format!("http://{}/icon", invite.host));
        let picture = icon_url.and_then(|u| crate::images::cache().get(&u)).unwrap_or_else(|| crate::owls::for_server(&name));
        p = p.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(gpui::img(picture).size(px(96.0)).rounded_full())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(name.clone()))
                        .children(info.as_ref().and_then(|i| i.description.clone()).map(muted)),
                )
                .child(div().font_family(t::font_mono()).text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(invite.host.clone()))
                .children(info.as_ref().and_then(|i| i.members.clone()).map(|m| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(icons::icon(icons::USERS_THREE_FILL, 14.0, t::NEUTRAL_9))
                        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(id::members_line(&m)))
                })),
        );
    }
    if let Lookup::Error(message) = &invite.lookup {
        if !invite.already_member {
            p = p.child(muted(message.clone()));
        }
    }
    let message = id::message_text(v.message);
    if !message.is_empty() && invite.lookup != Lookup::Loading {
        p = p.child(muted(message.to_string()));
    }
    if v.needs_account && !invite.already_member {
        p = p.child(div().text_size(px(t::TEXT_SM)).text_center().child(id::NEEDS_ACCOUNT));
    }
    if v.show_code_field && !invite.awaiting {
        p = p.child(code.clone());
    }
    if v.show_note {
        p = p.child(note.clone());
    }
    if invite.awaiting {
        p = p.child(crate::pairing::alert(crate::pairing::Severity::Info, id::ASKED));
    }
    if !invite.already_member && !invite.join_error.is_empty() && !v.needs_account {
        p = p.child(crate::pairing::alert(
            crate::pairing::Severity::Error,
            div().flex().items_start().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::DANGER_11)).child(invite.join_error.clone()),
        ));
    }

    let mut buttons = div().flex().flex_wrap().justify_end().gap_2().child(
        ui::button("invite-cancel", ui::Tone::Neutral, ui::Size::Small)
            .child(if invite.already_member || invite.awaiting { "Close" } else { "Cancel" })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                close(this);
                cx.notify();
            })),
    );
    let host = invite.host.clone();
    buttons = match v.action {
        Action::GoToServer => buttons.child(ui::button("invite-go", ui::Tone::Primary, ui::Size::Small).child(id::GO_TO).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                close(this);
                this.go_to_host(&host);
                cx.notify();
            }),
        )),
        Action::SignIn => buttons.child(
            ui::button("invite-sign-in", ui::Tone::Primary, ui::Size::Small)
                .child(icons::icon(icons::SIGN_IN_FILL, 16.0, t::ON_ACCENT))
                .child(crate::ui::lift(id::SIGN_IN))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    crate::account::sign_in(this.shared.clone(), false, cx);
                    cx.notify();
                })),
        ),
        Action::Join { label, disabled } => buttons.child(
            ui::button("invite-join", ui::Tone::Primary, ui::Size::Small)
                .child(crate::ui::lift(label))
                .when(disabled || invite.joining, |b| b.opacity(0.5))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    press_join(this, cx);
                    cx.notify();
                })),
        ),
        Action::None => buttons,
    };
    Some(backdrop("invite-accept", p.child(buttons)))
}

/// `LeaveServer`, 28rem: leaving ends the membership, removing only takes it
/// off the sidebar.
pub fn leave(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (host, leaving) = view.leave_server.clone()?;
    let name = if view.host == host && !view.server.is_empty() { view.server.clone() } else { host.clone() };
    let verb = id::leave_title_verb(leaving);
    let heading = div()
        .text_size(px(t::TEXT_BASE))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(ui::with_bold(&format!("{verb} "), &name, "", t::TEXT));
    let p = popup(448.0)
        .child(heading)
        .child(div().mt_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(id::leave_body(&name, leaving)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(ui::button("leave-cancel", ui::Tone::Ghost, ui::Size::Medium).child("Cancel").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.shared.lock().expect("ui state").leave_server = None;
                        cx.notify();
                    }),
                ))
                .child(
                    ui::button("leave-confirm", if leaving { ui::Tone::Danger } else { ui::Tone::Primary }, ui::Size::Medium)
                        .child(crate::ui::lift(id::leave_confirm(leaving)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.shared.lock().expect("ui state").leave_server = None;
                                if leaving {
                                    this.say_not_ported("Leaving a server");
                                } else {
                                    this.remove_servers(std::slice::from_ref(&host));
                                }
                                cx.notify();
                            }),
                        ),
                ),
        );
    Some(backdrop("leave-server", p))
}
