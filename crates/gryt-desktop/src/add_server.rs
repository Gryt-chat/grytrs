use gryt_core::lang::tr;
use crate::identity_prompts::{backdrop, popup};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, App, Context, Entity, Window};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::add_server::{self as a, Join};
use gryt_core::hosted_servers as h;
use gryt_core::invite_dialog::Lookup;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AddServer {
    pub host: String,
    pub code: String,
    pub lookup: Option<Lookup>,
    pub invite_required: bool,
    pub opened: Instant,
    pub joining: bool,
    pub join_error: String,
    pub awaiting: bool,
    pub typed_code: String,
    pub step: Step,
    pub draft: crate::create_server::Draft,
    pub inline: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Choose,
    Create,
    Host,
    Join,
}

type Field = Entity<crate::composer::Composer>;

static OFFICIAL: Mutex<Option<Option<gryt_core::invite_dialog::Info>>> = Mutex::new(None);
static PROBING: AtomicBool = AtomicBool::new(false);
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
    open_as(c, false, window, cx);
    // After the event: a focus taken inside the + button's mouse-down is lost again.
    let handle = c.add_address.read(cx).focus_handle.clone();
    window.defer(cx, move |window, cx| window.focus(&handle, cx));
}

// The empty Gryt's Welcome page runs the join step in the page, with no dialog over it.
pub fn open_inline(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    open_as(c, true, window, cx);
}

fn open_as(c: &mut Client, inline: bool, window: &mut Window, cx: &mut Context<Client>) {
    for f in [&c.add_address, &c.add_note, &c.invite_code] {
        f.update(cx, |f, cx| f.clear(window, cx));
    }
    c.add_address.update(cx, |f, _| f.set_placeholder(a::EXAMPLES[0]));
    for blocks in ["add-", "welcome-", "create-"] {
        crate::reveal::forget(blocks);
    }
    let opened = Instant::now();
    c.shared.lock().expect("ui state").add_server = Some(AddServer {
        host: String::new(),
        code: String::new(),
        lookup: None,
        invite_required: false,
        opened,
        joining: false,
        join_error: String::new(),
        awaiting: false,
        typed_code: String::new(),
        step: if inline || !crate::embedded_server::available() { Step::Join } else { Step::Choose },
        draft: Default::default(),
        inline,
    });
    probe_official();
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

#[derive(Debug, Clone)]
pub enum Origin {
    Dialog,
    Invite,
    Discovery(String),
}

pub struct Answer {
    origin: Origin,
    host: String,
    code: Option<String>,
    result: Result<(), (a::Refused, String)>,
}

static ANSWERS: Mutex<Vec<Answer>> = Mutex::new(Vec::new());

pub fn start_join(c: &mut Client, origin: Origin, host: String, code: Option<String>, note: String) {
    let key = c.join_key();
    let (secure, nickname) = (c.session.secure, c.session.nickname.clone());
    std::thread::spawn(move || {
        let looked_up = match &origin {
            Origin::Discovery(_) => match crate::invite_accept::fetch_info(&host) {
                Lookup::Error(message) => Err((a::Refused::Error, message)),
                _ => Ok(()),
            },
            _ => Ok(()),
        };
        let result = looked_up.and_then(|()| join_once(&host, secure, &nickname, key.as_deref(), code.clone(), &note));
        ANSWERS.lock().expect("answers").push(Answer { origin, host, code, result });
        crate::wake();
    });
}

fn wait_for_approval(shared: &Arc<Mutex<Shared>>, commands: tokio::sync::mpsc::UnboundedSender<crate::Command>) {
    shared.lock().expect("ui state").awaiting_approval = true;
    let shared = shared.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(a::REJOIN_EVERY_MS));
        if !shared.lock().expect("ui state").awaiting_approval || commands.send(crate::Command::Rejoin).is_err() {
            return;
        }
    });
}

fn land_answers(c: &mut Client) {
    let answers: Vec<Answer> = std::mem::take(&mut *ANSWERS.lock().expect("answers"));
    for Answer { origin, host, code, result } in answers {
        let error = match &result {
            Ok(()) => None,
            Err((kind, message)) => Some((*kind, message.clone())),
        };
        match &result {
            Ok(()) => {}
            Err((a::Refused::ApprovalPending, _)) => {
                let ix = c.add_server_quietly(&host, code.clone());
                wait_for_approval(&c.servers[ix].shared, c.servers[ix].commands.clone());
            }
            Err(_) => {}
        }
        let mut st = c.shared.lock().expect("ui state");
        match origin {
            Origin::Dialog => {
                let Some(s) = st.add_server.as_mut().filter(|s| s.host == host) else { continue };
                s.joining = false;
                match error {
                    None => st.add_server = None,
                    Some((a::Refused::ApprovalPending, _)) => s.awaiting = true,
                    Some((kind, message)) => {
                        s.invite_required |= kind == a::Refused::InviteRequired;
                        s.join_error = message;
                    }
                }
            }
            Origin::Invite => {
                let Some(i) = st.invite.as_mut().filter(|i| i.host == host) else { continue };
                i.joining = false;
                match error {
                    None => st.invite = None,
                    Some((a::Refused::ApprovalPending, _)) => i.awaiting = true,
                    Some((kind, message)) => {
                        i.invite_required |= kind == a::Refused::InviteRequired;
                        i.account_required |= kind == a::Refused::AccountRequired;
                        i.join_error = message;
                    }
                }
            }
            Origin::Discovery(key) => {
                if error.is_none() {
                    st.discovery_opened = None;
                }
                crate::discovery::joined(&key, error.map(|(_, m)| m));
            }
        }
        drop(st);
        if result.is_ok() {
            if let Some(x) = c.servers.iter().find(|x| x.host == host && refused_for_code(&x.shared)) {
                let _ = x.commands.send(crate::Command::Rejoin);
            }
            c.add_server(&host, code);
        }
    }
}

pub fn sync(c: &mut Client, cx: &mut Context<Client>) {
    land_answers(c);
    crate::create_server::sync(c, cx);
    let Some(opened) = c.shared.lock().expect("ui state").add_server.as_ref().map(|s| s.opened) else { return };
    let typed = c.invite_code.read(cx).text().to_string();
    if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut().filter(|s| s.typed_code != typed) {
        s.typed_code = typed;
        s.join_error.clear();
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
    div().w(px(w)).h(px(h)).rounded(px(t::radius_sm())).bg(rgba(t::NEUTRAL_A4))
}

fn chip(icon: Option<&'static str>, text: &'static str, green: bool) -> gpui::Div {
    let (border, fill, ink) = if green { (t::SUCCESS_6, t::SUCCESS_3, t::SUCCESS_11) } else { (t::BORDER, t::SURFACE_RAISED, t::TEXT) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .px_2()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .text_color(rgb(ink))
        .children(icon.map(|i| icons::icon(i, 12.0, ink)))
        .child(text)
}

fn preview(s: &AddServer, already_member: bool) -> AnyElement {
    let loading = s.lookup == Some(Lookup::Loading);
    let info = match &s.lookup {
        Some(Lookup::Info(i)) => Some(i.clone()),
        _ => None,
    };
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| s.host.clone());
    let picture = info.as_ref().and_then(|i| crate::images::cache().get(&crate::invite_accept::icon_url(&s.host, i))).unwrap_or_else(|| crate::owls::for_server(&name));
    let line: AnyElement = match &s.lookup {
        Some(Lookup::Loading) => bar(80.0, 12.0).into_any_element(),
        Some(Lookup::Error(e)) => div().text_size(px(t::TEXT_XS)).child(e.clone()).into_any_element(),
        Some(Lookup::Private) => div().text_size(px(t::TEXT_XS)).child(tr(a::PRIVATE_INFO)).into_any_element(),
        _ => div()
            .text_size(px(t::TEXT_XS))
            .line_clamp(2)
            .child(info.as_ref().and_then(|i| i.description.clone()).unwrap_or_else(|| s.host.clone()))
            .into_any_element(),
    };
    let mut facts = div().flex().flex_col().gap_1().items_end().ml_auto().flex_none().pl_2();
    if already_member {
        facts = facts.child(chip(Some(icons::INFO_FILL), tr(a::JOINED), false));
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
                .child(gpui::img(picture).size(px(32.0)).flex_none().rounded(px(t::radius_md())))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(if loading {
                            bar(128.0, 16.0).into_any_element()
                        } else {
                            div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).truncate().child(name).into_any_element()
                        })
                        .child(line),
                )
                .child(facts),
        )
        .into_any_element()
}

fn official_offer(info: Option<gryt_core::invite_dialog::Info>, cx: &mut Context<Client>) -> AnyElement {
    let host = a::OFFICIAL_SERVER_HOST;
    let name = info.as_ref().map(|i| i.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| tr(a::OFFICIAL_FALLBACK_NAME).into());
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
                    .child(tr(a::HIDE_FOREVER))
                    .on_release(cx.listener(|_, _, _, cx| {
                        crate::prefs::set(&OFFICIAL_HIDDEN, true);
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
                .rounded(px(t::radius_md()))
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
                        .rounded(px(t::radius_md()))
                        .bg(rgb(t::SURFACE))
                        .child(icons::icon(icons::USERS_THREE_FILL, 18.0, t::ACCENT_11)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(name))
                        .child(div().text_size(px(t::TEXT_SM)).truncate().child(line)),
                )
                .child(div().flex().ml_auto().child(icons::icon(icons::CARET_RIGHT_BOLD, 14.0, t::MUTED)))
                .on_release(cx.listener(|this, _, window, cx| {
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
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(label))
        .child(field.clone())
}

fn refused_for_code(shared: &Arc<Mutex<Shared>>) -> bool {
    let st = shared.lock().expect("ui state");
    st.failed && matches!(st.failure.as_deref(), Some("invite_required" | "invalid_invite"))
}

pub fn joined(c: &Client, host: &str) -> bool {
    c.servers.iter().any(|x| x.host == host && !refused_for_code(&x.shared))
}

fn action(s: &AddServer, c: &Client, cx: &App) -> (Join, Option<String>) {
    let already_member = joined(c, &s.host);
    let code = gryt_core::invites::normalize_code(c.invite_code.read(cx).text());
    let code = if code.is_empty() { s.code.clone() } else { code };
    (a::join_action(&s.host, s.lookup.as_ref(), already_member, s.invite_required, &code, Some(crate::account::stored().is_some())), (!code.is_empty()).then_some(code))
}

fn join_once(host: &str, secure: bool, nickname: &str, key: Option<&str>, code: Option<String>, note: &str) -> Result<(), (a::Refused, String)> {
    use base64::Engine as _;
    use gryt_core::session::Event;
    let (identity, seed) = match key {
        Some(key) => {
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(key).map_err(|_| a::describe_join_error("connect_error", None))?;
            (gryt_core::identity::Identity::from_secret(&bytes, gryt_core::identity::SELF_ISSUER).map_err(|_| a::describe_join_error("connect_error", None))?, None)
        }
        None => {
            let seed = crate::seed_store::seed().map_err(|e| (a::Refused::Error, e))?;
            (crate::seed_store::identity_for(&seed, host).map_err(|e| (a::Refused::Error, e))?, Some(seed))
        }
    };
    let mut session = gryt_core::session::Session::new(identity, nickname, host).with_note(note).with_pins(crate::pins_store::shared());
    if let Some(seed) = seed {
        session = session.with_seed(seed);
        match crate::account::for_session() {
            Ok(Some((key, certificate, sub))) => session = session.with_account(key, certificate, sub).with_claim_link(crate::guest_claim::signs_link(host)),
            Ok(None) => {}
            Err(_) => session = session.with_account_unreadable(true),
        }
    }
    if let Some(code) = code {
        session = session.with_invite(code);
    }
    let (_keep, mut commands) = tokio::sync::mpsc::unbounded_channel();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let secure = secure || {
        use gryt_core::server_scheme as ss;
        rt.block_on(ss::pick(host, || crate::local_store::get_item(ss::KEY), |v| crate::local_store::set_item(ss::KEY, v)))
    };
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
                let mut refused = a::describe_join_error(error, r.message.as_deref());
                if refused.0 == a::Refused::AccountRequired && matches!(crate::account::for_session(), Ok(Some(_))) {
                    refused.1 = tr("This server didn't accept your Gryt account. Sign in again from the menu at the bottom left, then try again.").into();
                }
                outcome = Some(Err(refused));
                false
            }
            Event::WrongHost { claimed } => {
                let message = gryt_core::add_server::wrong_host_message(claimed.as_deref(), host);
                outcome = Some(Err(a::describe_join_error("identity_error", Some(&message))));
                false
            }
            Event::PinsChanged(pins) => {
                crate::pins_store::save(&pins);
                true
            }
            Event::IdentityRefused { message, .. } => {
                outcome = Some(Err(a::describe_join_error("identity_error", Some(&message))));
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

pub fn press_join(c: &mut Client, cx: &mut Context<Client>) {
    let Some(s) = c.shared.lock().expect("ui state").add_server.clone() else { return };
    if s.joining || s.awaiting {
        return;
    }
    match action(&s, c, cx) {
        (Join::SignIn, _) => crate::account::sign_in(c.shared.clone(), false, cx),
        (Join::Join { disabled: false, .. }, invite) => {
            let note = c.add_note.read(cx).text().to_string();
            if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut() {
                s.joining = true;
                s.join_error.clear();
            }
            start_join(c, Origin::Dialog, s.host.clone(), invite, note);
        }
        _ => {}
    }
}

pub fn official() -> Option<Option<gryt_core::invite_dialog::Info>> {
    OFFICIAL.lock().expect("official").clone()
}

pub fn dialog(view: &Shared, c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let s = view.add_server.as_ref().filter(|s| !s.inline)?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| {
        if !c.shared.lock().expect("ui state").add_server.as_ref().is_some_and(|s| s.joining || s.draft.creating) {
            close(c);
        }
    });
    let official = OFFICIAL.lock().expect("official").clone();
    let show_official = official.is_some() && !OFFICIAL_HIDDEN.load(Ordering::Relaxed) && !c.servers.iter().any(|x| x.host == a::OFFICIAL_SERVER_HOST);
    let (title, description, body) = match s.step {
        Step::Choose => (tr(h::CHOOSE_TITLE), tr(h::CHOOSE_DESCRIPTION), crate::create_server::choose(show_official, cx)),
        Step::Create => (tr(h::CREATE_TITLE), tr(h::CREATE_DESCRIPTION), crate::create_server::create_step(cx)),
        Step::Host => (tr(h::HOST_TITLE), tr(h::HOST_DESCRIPTION), crate::create_server::host_step(view, c, cx)),
        Step::Join => (tr(a::TITLE), tr(a::DESCRIPTION), join_step(s, official.filter(|_| show_official), c, cx)),
    };
    let back = match s.step {
        Step::Choose => None,
        Step::Host => Some(Step::Create),
        _ if crate::embedded_server::available() => Some(Step::Choose),
        _ => None,
    };
    let busy = s.joining || s.draft.creating;
    let mut p = popup(480.0).relative();
    if let Some(to) = back {
        p = p.child(
            div().absolute().top_2().left_2().child(
                ui::icon_button("add-server-back", ui::Tone::Ghost, ui::Size::Medium)
                    .aria_label(tr("Back"))
                    .child(icons::icon(icons::CARET_LEFT_BOLD, 16.0, t::MUTED))
                    .when(busy, |b| b.opacity(0.5))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        if !busy {
                            crate::create_server::go(this, to, cx);
                        }
                        cx.notify();
                    })),
            ),
        );
    }
    let p = p
        .child(
            div().absolute().top_2().right_2().child(
                ui::icon_button("add-server-x", ui::Tone::Ghost, ui::Size::Medium)
                    .aria_label(tr("Close"))
                    .child(icons::icon(icons::X_REGULAR, 16.0, t::MUTED))
                    .on_release(cx.listener(|this, _, _, cx| {
                        let busy = this.shared.lock().expect("ui state").add_server.as_ref().is_some_and(|s| s.joining || s.draft.creating);
                        if !busy {
                            close(this);
                        }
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
                .child(div().text_size(px(t::TEXT_XL)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(title))
                .child(div().text_size(px(t::TEXT_SM)).text_center().child(description)),
        )
        .child(scrolling(view, body));
    Some(backdrop("add-server", p))
}

// A window too short for the step scrolls it, so the tour can bring a target into view.
fn scrolling(view: &Shared, body: AnyElement) -> AnyElement {
    let pane = crate::tour::pane("add-server");
    crate::tour::follow(&pane);
    let room = view.real_height - 220.0;
    let area = div().id("add-server-body").when(view.real_height > 0.0, |d| d.max_h(px(room.max(160.0)))).overflow_y_scroll().track_scroll(&pane).child(body);
    div().relative().flex().flex_col().min_h_0().child(area).children(crate::ui::scrollbar("add-server-bar", &pane)).into_any_element()
}

fn join_step(s: &AddServer, official: Option<Option<gryt_core::invite_dialog::Info>>, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let already_member = joined(c, &s.host);
    let mut body = div().flex().flex_col().gap_4().child(div().relative().child(c.add_address.clone()).child(crate::tour::anchor("join-address")));
    if let Some(info) = official.filter(|_| s.host.is_empty() && (s.inline || !crate::embedded_server::available())) {
        body = body.child(div().relative().child(official_offer(info, cx)).child(crate::tour::anchor("official-server")));
    }
    // A build with no server bundled has no Create step, so the join step offers the other ways.
    if s.host.is_empty() && !crate::embedded_server::available() {
        body = body.child(crate::create_server::rule(tr(a::WELCOME_OR))).child(cloud_card()).child(crate::welcome::desktop_note(false));
    }
    body = body.children(details(s, already_member, "add", 16.0, c));
    body.child(div().flex().flex_wrap().justify_end().child(join_button(s, c, cx))).into_any_element()
}

fn cloud_card() -> AnyElement {
    let soon = div()
        .px_3()
        .py_1()
        .rounded_full()
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(tr(a::SOON));
    div()
        .id("add-cloud")
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .p_4()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(t::ACCENT_9)))
        .child(div().flex().flex_none().items_center().justify_center().size(px(32.0)).rounded(px(t::radius_md())).bg(rgba(t::ACCENT_A3)).child(icons::icon(icons::CLOUD_FILL, 17.0, t::ACCENT_11)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(div().flex().items_center().gap_2().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr(h::GRYT_CLOUD.0)).child(soon))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::NEUTRAL_11)).child(tr(a::CLOUD_HINT))),
        )
        .child(icons::icon(icons::ARROW_SQUARE_OUT_BOLD, 14.0, t::NEUTRAL_11))
        .on_release(|_, _, cx| cx.open_url(h::CLOUD_URL))
        .into_any_element()
}

// Gryt's `JoinDetails`, which the dialog's join step and the Welcome page share.
pub fn details(s: &AddServer, already_member: bool, key: &str, gap: f32, c: &Client) -> Vec<AnyElement> {
    let asks = matches!(&s.lookup, Some(Lookup::Info(i)) if i.join_policy.as_deref() == Some("request"));
    let shown = |name: &str, open: bool, content: &mut dyn FnMut() -> AnyElement| crate::reveal::reveal_default(&format!("{key}-{name}"), open, gap, content);
    [
        shown("preview", !s.host.is_empty(), &mut || preview(s, already_member)),
        shown("code", s.invite_required, &mut || labelled(tr(a::CODE_LABEL), &c.invite_code, 8.0).into_any_element()),
        shown("note", asks && !s.awaiting, &mut || labelled(tr(a::NOTE_LABEL), &c.add_note, 4.0).into_any_element()),
        shown("asked", s.awaiting, &mut || crate::pairing::alert(crate::pairing::Severity::Info, tr(a::ASKED)).into_any_element()),
        shown("error", !s.join_error.is_empty(), &mut || {
            crate::pairing::alert(
                crate::pairing::Severity::Error,
                div().flex().items_center().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::DANGER_11)).child(s.join_error.clone()),
            )
            .into_any_element()
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn join_button(s: &AddServer, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let (action, _) = action(s, c, cx);
    let tone = if action == Join::AlreadyJoined { ui::Tone::Neutral } else { ui::Tone::Primary };
    let disabled = s.joining || s.awaiting || matches!(action, Join::AlreadyJoined | Join::Join { disabled: true, .. });
    let label: AnyElement = if s.joining {
        div().flex().items_center().gap_2().child(bar(16.0, 16.0).rounded_full()).child(tr(a::JOINING)).into_any_element()
    } else {
        a::join_label(action).into_any_element()
    };
    ui::button("add-server-join", tone, ui::Size::Medium)
        .child(crate::ui::lift(label))
        .when(disabled, ui::off)
        .on_release(cx.listener(|this, _, _, cx| {
            press_join(this, cx);
            cx.notify();
        }))
        .into_any_element()
}

pub fn require_code(shared: &Arc<Mutex<Shared>>) {
    if let Some(s) = shared.lock().expect("ui state").add_server.as_mut() {
        s.invite_required = true;
    }
}

