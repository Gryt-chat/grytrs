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
    pub sent: id::Sent,
    pub already_member: bool,
    pub invite_required: bool,
    pub account_required: bool,
    pub awaiting: bool,
    pub joining: bool,
    pub join_error: String,
}

pub fn look_up(host: String, code: String, into: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        let lookup = fetch_info(&host);
        let sent = match &lookup {
            _ if code.is_empty() => id::Sent::Unknown,
            Lookup::Error(_) => id::Sent::Unknown,
            Lookup::Info(i) => fetch_sent(&host, &code, Some(i.secure)),
            _ => fetch_sent(&host, &code, None),
        };
        if let Some(invite) = into.lock().expect("ui state").invite.as_mut().filter(|i| i.host == host && i.code == code) {
            invite.lookup = lookup;
            invite.sent = sent;
        }
        crate::wake();
    });
}

pub fn fetch_info(host: &str) -> Lookup {
    use gryt_core::server_scheme as ss;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let remembered = ss::remembered(crate::local_store::get_item(ss::KEY).as_deref(), host);
    let (lookup, served) = rt.block_on(id::fetch_info_from(host, remembered));
    if let Some(secure) = served.filter(|s| Some(*s) != remembered) {
        crate::local_store::set_item(ss::KEY, ss::remember(crate::local_store::get_item(ss::KEY).as_deref(), host, secure));
    }
    lookup
}

fn fetch_sent(host: &str, code: &str, secure: Option<bool>) -> id::Sent {
    use gryt_core::server_scheme as ss;
    let secure = secure.or_else(|| ss::remembered(crate::local_store::get_item(ss::KEY).as_deref(), host)).unwrap_or(true);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(id::fetch_sent(host, code, secure))
}

pub fn icon_url(host: &str, info: &id::Info) -> String {
    format!("{}://{host}/icon", if info.secure { "https" } else { "http" })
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
        signed_in: Some(crate::account::stored().is_some()),
        already_member: invite.already_member,
        invite_required: invite.invite_required,
        account_required: invite.account_required,
        awaiting_approval: invite.awaiting,
    }
}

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

pub fn dialog(view: &Shared, code: &Entity<crate::composer::Composer>, note: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let invite = view.invite.as_ref()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| close(c));
    let typed = gryt_core::invites::normalize_code(code.read(cx).text());
    let v = id::view(&input(invite, &typed));
    let info = match &invite.lookup {
        Lookup::Info(i) => Some(i.clone()),
        _ => None,
    };
    let sent_name = match &invite.sent {
        id::Sent::Valid { server_name, .. } => server_name.clone(),
        _ => None,
    };
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).or(sent_name).unwrap_or_else(|| invite.host.clone());
    let muted = |s: String| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).text_center().child(s);
    let fact = |icon: &'static str, s: String| {
        div().flex().items_center().gap_1().child(icons::icon(icon, 14.0, t::NEUTRAL_9)).child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(s))
    };
    let expires = match &invite.sent {
        id::Sent::Valid { expires_at_ms, .. } if v.message == id::Message::Invited => Some(*expires_at_ms),
        _ => None,
    };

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
        let icon_url = info.as_ref().map(|i| icon_url(&invite.host, i));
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
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_4()
                        .children(info.as_ref().and_then(|i| i.members.clone()).map(|m| fact(icons::USERS_THREE_FILL, id::members_line(&m))))
                        .children(expires.map(|e| fact(icons::CLOCK_FILL, id::expires_line(e, crate::now_ms())))),
                ),
        );
    }
    if let Lookup::Error(message) = &invite.lookup {
        if !invite.already_member {
            p = p.child(muted(message.clone()));
        }
    }
    let message = match (&invite.sent, v.message) {
        (id::Sent::Valid { inviter, .. }, id::Message::Invited) => id::invited_by(&name, inviter.as_deref()),
        (id::Sent::Gone(gone), id::Message::Invited) => id::gone_text(*gone).to_string(),
        _ => id::message_text(v.message).to_string(),
    };
    if !message.is_empty() && invite.lookup != Lookup::Loading {
        p = p.child(muted(message));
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
            div().flex().items_start().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::DANGER_11)).child(div().flex_1().min_w_0().child(invite.join_error.clone())),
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
                .when(disabled || invite.joining, ui::off)
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    press_join(this, cx);
                    cx.notify();
                })),
        ),
        Action::None => buttons,
    };
    Some(backdrop("invite-accept", p.child(buttons)))
}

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
                                    this.leave_server(&host);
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
