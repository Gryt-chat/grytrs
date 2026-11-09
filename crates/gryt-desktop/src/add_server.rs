//! `AddNewServer`. Gryt goes straight to its join step on a build with no
//! server bundled, which this port is, so there's no choose or create step.

use crate::identity_prompts::{backdrop, popup};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, App, Context, Entity, MouseButton, Window};
use gryt_core::add_server::{self as a, Join};
use gryt_core::invite_dialog::Lookup;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AddServer {
    /// What the address field last parsed to.
    pub host: String,
    pub code: String,
    /// None while the field is empty.
    pub lookup: Option<Lookup>,
    pub invite_required: bool,
    pub opened: Instant,
    pub joining: bool,
    /// The code the join went out with, for the session that follows it.
    pub join_code: Option<String>,
    pub outcome: Option<Result<(), (a::Refused, String)>>,
    pub join_error: String,
    pub awaiting: bool,
    /// The code field as last drawn, so typing in it clears the error.
    pub typed_code: String,
}

type Field = Entity<crate::composer::Composer>;

/// `useOfficialServer`'s cache: only a server that answered is kept, so one
/// bad minute doesn't hide the offer until a restart.
static OFFICIAL: Mutex<Option<Option<gryt_core::invite_dialog::Info>>> = Mutex::new(None);
static PROBING: AtomicBool = AtomicBool::new(false);
/// `officialServerHidden`. Gryt keeps it in local storage; this is memory.
pub static OFFICIAL_HIDDEN: AtomicBool = AtomicBool::new(false);

fn probe_official() {
    if OFFICIAL.lock().expect("official").is_some() || PROBING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let found = match crate::invite_accept::fetch_info(a::OFFICIAL_SERVER_HOST) {
            Lookup::Info(i) => Some(Some(i)),
            Lookup::Private => Some(None),
            _ => None,
        };
        if found.is_some() {
            *OFFICIAL.lock().expect("official") = found;
            crate::wake();
        }
        PROBING.store(false, Ordering::SeqCst);
    });
}

pub fn open(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    for f in [&c.add_address, &c.add_note, &c.invite_code] {
        f.update(cx, |f, cx| f.clear(window, cx));
    }
    c.add_address.update(cx, |f, _| f.set_placeholder(a::EXAMPLES[0]));
    let opened = Instant::now();
    c.shared.lock().expect("ui state").add_server = Some(AddServer {
        host: String::new(),
        code: String::new(),
        lookup: None,
        invite_required: false,
        opened,
        joining: false,
        join_code: None,
        outcome: None,
        join_error: String::new(),
        awaiting: false,
        typed_code: String::new(),
    });
    window.focus(&c.add_address.read(cx).focus_handle.clone(), cx);
    probe_official();
    // `PLACEHOLDER_ROTATE_MS`: a redraw every 3 seconds while it's open.
    let shared = c.shared.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(a::PLACEHOLDER_ROTATE_MS));
        if shared.lock().expect("ui state").add_server.as_ref().map(|s| s.opened) != Some(opened) {
            return;
        }
        crate::wake();
    });
}

pub fn close(c: &Client) {
    c.shared.lock().expect("ui state").add_server = None;
}

/// Runs before the frame's snapshot. A changed address clears what the last
/// one found and looks the new one up after `LOOKUP_DEBOUNCE_MS`.
pub fn sync(c: &mut Client, cx: &mut Context<Client>) {
    let Some(opened) = c.shared.lock().expect("ui state").add_server.as_ref().map(|s| s.opened) else { return };
    let typed = c.invite_code.read(cx).text().to_string();
    let answered = {
        let mut st = c.shared.lock().expect("ui state");
        let s = st.add_server.as_mut().expect("checked above");
        if s.typed_code != typed {
            s.typed_code = typed;
            s.join_error.clear();
        }
        s.outcome.take().map(|o| (o, s.host.clone(), s.join_code.clone()))
    };
    match answered {
        Some((Ok(()), host, code)) => {
            close(c);
            c.add_server(&host, code);
            return;
        }
        // On the list and waiting, the way Gryt keeps it, with the window left here.
        Some((Err((a::Refused::ApprovalPending, _)), host, code)) => {
            c.add_server_quietly(&host, code);
            if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut() {
                s.awaiting = true;
            }
        }
        Some((Err((kind, message)), _, _)) => {
            if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut() {
                s.invite_required |= kind == a::Refused::InviteRequired;
                s.join_error = message;
            }
        }
        None => {}
    }
    let text = c.add_address.read(cx).text().to_string();
    if text.is_empty() {
        let ix = (opened.elapsed().as_millis() / a::PLACEHOLDER_ROTATE_MS as u128) as usize % a::EXAMPLES.len();
        if c.add_address.read(cx).placeholder() != a::EXAMPLES[ix] {
            c.add_address.update(cx, |f, _| f.set_placeholder(a::EXAMPLES[ix]));
        }
    }
    let parsed = a::parse_server_input(&text);
    let mut st = c.shared.lock().expect("ui state");
    let Some(s) = st.add_server.as_mut() else { return };
    if s.host == parsed.host {
        return;
    }
    s.host = parsed.host.clone();
    s.code = parsed.code;
    s.invite_required = false;
    s.join_error.clear();
    s.awaiting = false;
    s.lookup = (!s.host.is_empty()).then_some(Lookup::Loading);
    if s.host.is_empty() {
        return;
    }
    let (host, shared) = (parsed.host, c.shared.clone());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(a::LOOKUP_DEBOUNCE_MS));
        let current = |shared: &Arc<Mutex<Shared>>| shared.lock().expect("ui state").add_server.as_ref().is_some_and(|s| s.host == host);
        if !current(&shared) {
            return;
        }
        let lookup = crate::invite_accept::fetch_info(&host);
        if let Some(s) = shared.lock().expect("ui state").add_server.as_mut().filter(|s| s.host == host) {
            s.lookup = Some(lookup);
        }
        crate::wake();
    });
}

fn bar(w: f32, h: f32) -> gpui::Div {
    div().w(px(w)).h(px(h)).rounded(px(t::RADIUS_SM)).bg(rgba(0xffffff17))
}

fn chip(icon: Option<&'static str>, text: &'static str, green: bool) -> gpui::Div {
    let (border, fill, ink) = if green { (t::SUCCESS_6, t::SUCCESS_3, t::SUCCESS_11) } else { (t::BORDER, t::SURFACE_RAISED, t::TEXT) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .rounded(px(t::RADIUS_CONTROL))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .px_2()
        .text_size(px(t::TEXT_XS))
        .font_family(t::FONT_BODY_MEDIUM)
        .text_color(rgb(ink))
        .children(icon.map(|i| icons::icon(i, 12.0, ink)))
        .child(text)
}

/// `ServerPreview`: the server's icon once `/info` answers and the generated
/// one until then, its name, its own description, and the account chip.
fn preview(s: &AddServer, already_member: bool) -> AnyElement {
    let loading = s.lookup == Some(Lookup::Loading);
    let info = match &s.lookup {
        Some(Lookup::Info(i)) => Some(i.clone()),
        _ => None,
    };
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| s.host.clone());
    let picture = info.as_ref().and_then(|_| crate::images::cache().get(&format!("http://{}/icon", s.host))).unwrap_or_else(|| crate::owls::for_server(&name));
    let line: AnyElement = match &s.lookup {
        Some(Lookup::Loading) => bar(80.0, 12.0).into_any_element(),
        Some(Lookup::Error(e)) => div().text_size(px(t::TEXT_XS)).child(e.clone()).into_any_element(),
        Some(Lookup::Private) => div().text_size(px(t::TEXT_XS)).child(a::PRIVATE_INFO).into_any_element(),
        _ => div()
            .text_size(px(t::TEXT_XS))
            .line_clamp(2)
            .child(info.as_ref().and_then(|i| i.description.clone()).unwrap_or_else(|| s.host.clone()))
            .into_any_element(),
    };
    let mut facts = div().flex().flex_col().gap_1().items_end().ml_auto().flex_none().pl_2();
    if already_member {
        facts = facts.child(chip(Some(icons::INFO_FILL), a::JOINED, false));
    } else if let Some((text, green)) = a::account_chip(s.lookup.as_ref()) {
        facts = facts.child(chip(None, text, green));
    }
    if let (Some(m), false) = (info.as_ref().and_then(|i| i.members.clone()), loading) {
        facts = facts.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(a::members_line(&m)));
    }
    ui::surface(false)
        .p_3()
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(gpui::img(picture).size(px(32.0)).flex_none().rounded(px(t::RADIUS_MD)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(if loading {
                            bar(128.0, 16.0).into_any_element()
                        } else {
                            div().text_size(px(t::TEXT_SM)).font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD).truncate().child(name).into_any_element()
                        })
                        .child(line),
                )
                .child(facts),
        )
        .into_any_element()
}

/// `OfficialServerOffer`: "Hide forever" above the card rather than a cross
/// inside it, which would put hiding and joining a few pixels apart.
fn official_offer(info: Option<gryt_core::invite_dialog::Info>, cx: &mut Context<Client>) -> AnyElement {
    let host = a::OFFICIAL_SERVER_HOST;
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| a::OFFICIAL_FALLBACK_NAME.into());
    let line = a::official_line(host, info.as_ref().and_then(|i| i.members.as_deref()), info.is_some());
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div().flex().justify_end().child(
                div()
                    .id("official-hide")
                    .cursor_pointer()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .underline()
                    .child(a::HIDE_FOREVER)
                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                        OFFICIAL_HIDDEN.store(true, Ordering::Relaxed);
                        cx.notify();
                    })),
            ),
        )
        .child(
            div()
                .id("official-pick")
                .flex()
                .w_full()
                .cursor_pointer()
                .items_center()
                .gap_3()
                .rounded(px(t::RADIUS_MD))
                .p_3()
                .border_1()
                .border_color(rgb(t::ACCENT_9))
                .bg(rgba(t::ACCENT_A3))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(36.0))
                        .rounded(px(t::RADIUS_MD))
                        .bg(rgb(t::SURFACE))
                        .child(icons::icon(icons::USERS_THREE_FILL, 18.0, t::ACCENT_11)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(div().text_size(px(t::TEXT_BASE)).font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD).child(name))
                        .child(div().text_size(px(t::TEXT_SM)).truncate().child(line)),
                )
                .child(div().flex().ml_auto().child(icons::icon(icons::CARET_RIGHT_BOLD, 14.0, t::MUTED)))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    this.add_address.update(cx, |f, cx| f.set_text(a::OFFICIAL_SERVER_HOST, window, cx));
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn labelled(label: &'static str, field: &Field, gap: f32) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(gap))
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD).child(label))
        .child(field.clone())
}

fn action(s: &AddServer, c: &Client, cx: &App) -> (Join, Option<String>) {
    let already_member = c.servers.iter().any(|x| x.host == s.host);
    let code = gryt_core::invites::normalize_code(c.invite_code.read(cx).text());
    let code = if code.is_empty() { s.code.clone() } else { code };
    (a::join_action(&s.host, s.lookup.as_ref(), already_member, s.invite_required, &code, Some(false)), (!code.is_empty()).then_some(code))
}

/// `joinServerOnce`: one join on the key the session will use, for the
/// server's answer, before anything goes in the rail.
fn join_once(host: &str, secure: bool, nickname: &str, key: &str, code: Option<String>, note: &str) -> Result<(), (a::Refused, String)> {
    use base64::Engine as _;
    use gryt_core::session::Event;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(key).map_err(|_| a::describe_join_error("connect_error", None))?;
    let identity = gryt_core::identity::Identity::from_secret(&bytes, gryt_core::identity::SELF_ISSUER)
        .map_err(|_| a::describe_join_error("connect_error", None))?;
    let mut session = gryt_core::session::Session::new(identity, nickname).with_note(note);
    if let Some(code) = code {
        session = session.with_invite(code);
    }
    let (_keep, mut commands) = tokio::sync::mpsc::unbounded_channel();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let mut outcome = None;
    let ran = rt.block_on(async {
        tokio::time::timeout(
        Duration::from_secs(15),
        gryt_core::transport::run(host, secure, &mut session, &mut commands, |_, event| match event {
            Event::Ready => {
                outcome = Some(Ok(()));
                false
            }
            Event::Refused(_, r) => {
                let error = r.error.as_deref().or(r.code.as_deref()).unwrap_or("unknown");
                outcome = Some(Err(a::describe_join_error(error, r.message.as_deref())));
                false
            }
            _ => true,
        }),
        )
        .await
    });
    match (outcome, ran) {
        (Some(o), _) => o,
        (None, Err(_)) => Err(a::describe_join_error("timeout", None)),
        (None, Ok(_)) => Err(a::describe_join_error("connect_error", None)),
    }
}

/// The Join button.
pub fn press_join(c: &mut Client, cx: &mut Context<Client>) {
    let Some(s) = c.shared.lock().expect("ui state").add_server.clone() else { return };
    if s.joining || s.awaiting {
        return;
    }
    match action(&s, c, cx) {
        (Join::SignIn, _) => c.say_not_ported("Signing in to a Gryt account"),
        (Join::Join { disabled: false, .. }, invite) => {
            let note = c.add_note.read(cx).text().to_string();
            let key = c.join_key();
            let (host, secure, nickname, shared) = (s.host.clone(), c.session.secure, c.session.nickname.clone(), c.shared.clone());
            if let Some(s) = shared.lock().expect("ui state").add_server.as_mut() {
                s.joining = true;
                s.join_error.clear();
                s.join_code = invite.clone();
            }
            std::thread::spawn(move || {
                let outcome = join_once(&host, secure, &nickname, &key, invite, &note);
                if let Some(s) = shared.lock().expect("ui state").add_server.as_mut().filter(|s| s.host == host) {
                    s.joining = false;
                    s.outcome = Some(outcome);
                }
                crate::wake();
            });
        }
        _ => {}
    }
}

/// `AddNewServer`, 30rem.
pub fn dialog(view: &Shared, c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let s = view.add_server.as_ref()?;
    let already_member = c.servers.iter().any(|x| x.host == s.host);
    let (action, _) = action(s, c, cx);
    let asks = matches!(&s.lookup, Some(Lookup::Info(i)) if i.join_policy.as_deref() == Some("request"));

    let mut body = div().flex().flex_col().gap_4().child(c.add_address.clone());
    // Only while the field is empty: after that the preview answers the same
    // question about the server they picked.
    let official = OFFICIAL.lock().expect("official").clone();
    if let Some(info) = official.filter(|_| s.host.is_empty() && !OFFICIAL_HIDDEN.load(Ordering::Relaxed)) {
        if !c.servers.iter().any(|x| x.host == a::OFFICIAL_SERVER_HOST) {
            body = body.child(official_offer(info, cx));
        }
    }
    if !s.host.is_empty() {
        body = body.child(preview(s, already_member));
    }
    if s.invite_required {
        body = body.child(labelled(a::CODE_LABEL, &c.invite_code, 8.0));
    }
    if asks && !s.awaiting {
        body = body.child(labelled(a::NOTE_LABEL, &c.add_note, 4.0));
    }
    if s.awaiting {
        body = body.child(crate::pairing::alert(crate::pairing::Severity::Info, a::ASKED));
    }
    if !s.join_error.is_empty() {
        body = body.child(crate::pairing::alert(
            crate::pairing::Severity::Error,
            div().flex().items_center().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::DANGER_11)).child(s.join_error.clone()),
        ));
    }
    let tone = if action == Join::AlreadyJoined { ui::Tone::Neutral } else { ui::Tone::Primary };
    let disabled = s.joining || s.awaiting || matches!(action, Join::AlreadyJoined | Join::Join { disabled: true, .. });
    let label: AnyElement = if s.joining {
        div().flex().items_center().gap_2().child(bar(16.0, 16.0).rounded_full()).child(a::JOINING).into_any_element()
    } else {
        a::join_label(action).into_any_element()
    };
    body = body.child(
        div().flex().flex_wrap().justify_end().child(
            ui::button("add-server-join", tone, ui::Size::Medium)
                .child(label)
                .when(disabled, |b| b.opacity(0.5))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    press_join(this, cx);
                    cx.notify();
                })),
        ),
    );

    let p = popup(480.0)
        .relative()
        .child(
            div().absolute().top_2().right_2().child(
                ui::icon_button("add-server-x", ui::Tone::Ghost, ui::Size::Medium)
                    .child(icons::icon(icons::X_REGULAR, 16.0, t::MUTED))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        close(this);
                        cx.notify();
                    })),
            ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .items_center()
                .child(div().text_size(px(t::TEXT_XL)).font_family(t::FONT_BODY_BOLD).font_weight(gpui::FontWeight::BOLD).child(a::TITLE))
                .child(div().text_size(px(t::TEXT_SM)).text_center().child(a::DESCRIPTION)),
        )
        .child(body);
    Some(backdrop("add-server", p))
}

/// The debug verb's `refused`: what a join turned away for want of a code
/// leaves behind.
pub fn require_code(shared: &Arc<Mutex<Shared>>) {
    if let Some(s) = shared.lock().expect("ui state").add_server.as_mut() {
        s.invite_required = true;
    }
}

