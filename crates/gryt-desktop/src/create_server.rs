use gryt_core::lang::tr;
use crate::add_server::Step;
use crate::embedded_server as es;
use crate::theme::{rgb, rgba};
use crate::{icons, theme as t, toasts, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use gryt_core::hosted_servers as h;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PortState {
    Loading,
    Free,
    Taken,
    Invalid,
}

#[derive(Debug, Clone)]
pub struct Draft {
    pub lan: bool,
    pub port: PortState,
    pub port_text: String,
    pub touched: bool,
    pub creating: bool,
    pub since: Option<std::time::Instant>,
    pub error: String,
}

impl Default for Draft {
    fn default() -> Self {
        Draft { lan: true, port: PortState::Loading, port_text: String::new(), touched: false, creating: false, since: None, error: String::new() }
    }
}

static SUGGESTED: Mutex<Option<Option<u16>>> = Mutex::new(None);
static CHECKED: Mutex<Option<(u64, bool)>> = Mutex::new(None);
static CHECKS: AtomicU64 = AtomicU64::new(0);
static CREATED: Mutex<Option<Result<es::State, String>>> = Mutex::new(None);
static PENDING_ICON: Mutex<Vec<(String, std::sync::Arc<Vec<u8>>)>> = Mutex::new(Vec::new());

pub fn enter(c: &mut Client, cx: &mut Context<Client>) {
    c.host_name.update(cx, |f, cx| f.set_text_quietly(tr(h::DEFAULT_NAME), cx));
    c.host_port.update(cx, |f, cx| f.set_text_quietly("", cx));
    if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut() {
        s.step = Step::Host;
        s.draft = Draft::default();
    }
    crate::reveal::forget("create-");
    crate::picture_crop::forget();
    crate::server_program::look_up();
    std::thread::spawn(|| {
        *SUGGESTED.lock().expect("suggested") = Some(gryt_core::embedded_config::suggest_server_port());
        crate::wake();
    });
}

pub fn sync(c: &mut Client, cx: &mut Context<Client>) {
    if let Some(made) = CREATED.lock().expect("created").take() {
        match made {
            Ok(state) => {
                let host = gryt_core::invites::normalize_host(&state.server_url());
                if let Some(p) = crate::picture_crop::picked() {
                    PENDING_ICON.lock().expect("pending icon").push((host.clone(), p.png));
                }
                crate::picture_crop::forget();
                crate::add_server::close(c);
                crate::tour::after_creating(&host);
                c.add_server(&host, None);
            }
            Err(e) => {
                if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut() {
                    s.draft.creating = false;
                    s.draft.error = e;
                }
            }
        }
    }
    upload_pending_icon(c);
    if c.shared.lock().expect("ui state").add_server.as_ref().map(|s| s.step) != Some(Step::Host) {
        return;
    }
    let suggested = SUGGESTED.lock().expect("suggested").take();
    let typed = c.host_port.read(cx).text().to_string();
    let clean = h::port_field(&typed);
    if clean != typed {
        c.host_port.update(cx, |f, cx| f.set_text_quietly(clean.clone(), cx));
    }
    let checked = CHECKED.lock().expect("checked").take();
    let mut st = c.shared.lock().expect("ui state");
    let Some(d) = st.add_server.as_mut().map(|s| &mut s.draft) else { return };
    if let Some(port) = suggested.filter(|_| !d.touched) {
        let text = port.map(|p| p.to_string()).unwrap_or_default();
        d.port = if port.is_some() { PortState::Free } else { PortState::Invalid };
        d.port_text = text.clone();
        drop(st);
        c.host_port.update(cx, |f, cx| f.set_text_quietly(text, cx));
        return;
    }
    if let Some((_, free)) = checked.filter(|(n, _)| *n == CHECKS.load(Ordering::SeqCst)) {
        d.port = if free { PortState::Free } else { PortState::Taken };
    }
    if clean == d.port_text {
        return;
    }
    d.port_text = clean.clone();
    d.touched = true;
    let n = clean.parse::<i64>().ok().filter(|n| (1..=65535).contains(n));
    let Some(port) = n else {
        d.port = PortState::Invalid;
        return;
    };
    d.port = PortState::Loading;
    let check = CHECKS.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(h::PORT_DEBOUNCE_MS));
        if CHECKS.load(Ordering::SeqCst) == check {
            *CHECKED.lock().expect("checked") = Some((check, gryt_core::embedded_config::is_port_available(port)));
            crate::wake();
        }
    });
}

fn upload_pending_icon(c: &Client) {
    let mut pending = PENDING_ICON.lock().expect("pending icon");
    let Some(ix) = pending.iter().position(|(host, _)| c.servers.iter().any(|s| &s.host == host && !s.shared.lock().expect("ui state").token.is_empty())) else { return };
    let (host, png) = pending.remove(ix);
    let Some(s) = c.servers.iter().find(|s| s.host == host) else { return };
    let (base, token) = {
        let st = s.shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    let shared = c.shared.clone();
    std::thread::spawn(move || {
        let boundary = gryt_core::http::boundary();
        let form = gryt_core::http::multipart(&[], "file", "server-icon.png", "image/png", &png, &boundary);
        let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let sent = rt.block_on(gryt_core::http::send("POST", &format!("{base}/api/server/icon"), 64 * 1024, Some(&token), Some(&body)));
        println!("icon     {host} {:?}", sent.as_ref().map(|r| r.status));
        if !sent.is_ok_and(|r| (200..300).contains(&r.status)) {
            let mut st = shared.lock().expect("ui state");
            toasts::push(&mut st, toasts::line("server-icon", tr(gryt_core::picture_crop::ICON_FAILED), toasts::Tone::Bad, crate::now_ms()));
            crate::wake();
        }
    });
}

fn name_of(c: &Client, cx: &gpui::App) -> String {
    c.host_name.read(cx).text().trim().to_string()
}

pub fn press_create(c: &mut Client, cx: &mut Context<Client>) {
    let name = name_of(c, cx);
    let port = c.host_port.read(cx).text().parse::<u16>().ok();
    let mut st = c.shared.lock().expect("ui state");
    let Some(d) = st.add_server.as_mut().map(|s| &mut s.draft) else { return };
    if d.creating {
        return;
    }
    if name.is_empty() || d.port != PortState::Free {
        let why = if name.is_empty() { tr(h::NAME_FIRST) } else { tr(h::PORT_FIRST) };
        return toasts::push(&mut st, toasts::line("create-server", why, toasts::Tone::Plain, crate::now_ms()));
    }
    d.creating = true;
    d.since = Some(std::time::Instant::now());
    d.error.clear();
    let lan = d.lan;
    std::thread::spawn(move || {
        let made = es::create(&name, lan, port);
        *CREATED.lock().expect("created") = Some(made);
        crate::wake();
    });
}

fn door(id: &'static str, icon: &'static str, (name, hint): (&'static str, &'static str), to: Step, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .w_full()
        .cursor_pointer()
        .items_center()
        .gap_4()
        .rounded(px(t::radius_lg()))
        .p_4()
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .child(div().flex().flex_none().items_center().justify_center().size(px(44.0)).rounded(px(14.0)).bg(rgba(t::ACCENT_A3)).child(icons::icon(icon, 18.0, t::ACCENT_11)))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(name))
                .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::NEUTRAL_11)).child(hint)),
        )
        .child(div().flex().ml_auto().child(icons::icon(icons::CARET_RIGHT_BOLD, 14.0, t::NEUTRAL_11)))
        .relative()
        .when(to == Step::Join, |d| d.child(crate::tour::anchor("choose-join")))
        .on_release(cx.listener(move |this, _, _, cx| {
            go(this, to, cx);
            cx.notify();
        }))
        .into_any_element()
}

pub fn go(c: &mut Client, to: Step, cx: &mut Context<Client>) {
    if to == Step::Host {
        return enter(c, cx);
    }
    if to == Step::Join {
        crate::reveal::forget("add-");
    }
    if let Some(s) = c.shared.lock().expect("ui state").add_server.as_mut() {
        s.step = to;
    }
}

pub fn entry(id: &'static str, icon: &'static str, (name, hint): (&'static str, &'static str), external: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .min_w_0()
        .cursor_pointer()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .p_4()
        .hover(|s| s.border_color(rgb(t::ACCENT_9)))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .child(div().flex().flex_none().items_center().justify_center().size(px(32.0)).rounded(px(t::radius_md())).bg(rgba(t::ACCENT_A3)).child(icons::icon(icon, 17.0, t::ACCENT_11)))
                .children(external.then(|| icons::icon(icons::ARROW_SQUARE_OUT_BOLD, 14.0, t::NEUTRAL_11))),
        )
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(name))
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::NEUTRAL_11)).child(hint))
}

fn or_rule() -> AnyElement {
    rule("or")
}

// Gryt's `OrRule`: uppercase, 0.08em apart.
pub fn rule(label: &str) -> AnyElement {
    let line = || div().h(px(1.0)).flex_1().bg(rgb(t::BORDER));
    div()
        .flex()
        .items_center()
        .gap_3()
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .letter_spacing(px(t::TEXT_XS * 0.08))
        .text_color(rgb(t::NEUTRAL_11))
        .child(line())
        .child(label.to_uppercase())
        .child(line())
        .into_any_element()
}

pub fn community_chip(cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .justify_center()
        .child(
            div()
                .id("community-chip")
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .rounded_full()
                .py(px(6.0))
                .pl(px(6.0))
                .pr(px(14.0))
                .bg(rgb(t::SURFACE_HOVER))
                .text_size(px(t::TEXT_SM))
                .child(div().flex().items_center().justify_center().size(px(26.0)).rounded_full().bg(rgba(t::ACCENT_A3)).child(icons::icon(icons::HAND_WAVING_FILL, 14.0, t::ACCENT_11)))
                .child(tr(h::COMMUNITY_CHIP))
                .on_release(cx.listener(|this, _, window, cx| {
                    go(this, Step::Join, cx);
                    this.add_address.update(cx, |f, cx| f.set_text(gryt_core::add_server::OFFICIAL_SERVER_HOST, window, cx));
                    cx.notify();
                })),
        )
        .into_any_element()
}

pub fn choose(show_official: bool, cx: &mut Context<Client>) -> AnyElement {
    let mut body = div()
        .flex()
        .flex_col()
        .gap_4()
        .mt_2()
        .child(div().flex().flex_col().gap_3().child(door("door-join", icons::SIGN_IN_FILL, h::DOOR_JOIN, Step::Join, cx)).child(door("door-create", icons::SPARKLE_FILL, h::DOOR_CREATE, Step::Create, cx)));
    if show_official {
        body = body.child(or_rule()).child(div().relative().child(community_chip(cx)).child(crate::tour::anchor("official-server")));
    }
    let running = es::states().len();
    if running > 0 {
        body = body.child(
            div()
                .flex()
                .justify_center()
                .gap_1()
                .text_size(px(t::TEXT_XS))
                .child(h::already_running(running))
                .child(div().id("manage-hosted").cursor_pointer().underline().child(tr(h::MANAGE_IN_SETTINGS)).on_release(cx.listener(|this, _, _, cx| {
                    crate::add_server::close(this);
                    this.open_user_settings("servers/my-servers");
                    cx.notify();
                }))),
        );
    }
    body.into_any_element()
}

pub fn create_step(cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .mt_2()
        .child(entry("entry-host", icons::MONITOR_FILL, h::ON_THIS_COMPUTER, false).on_release(cx.listener(|this, _, _, cx| {
            go(this, Step::Host, cx);
            cx.notify();
        })))
        .child(entry("entry-cloud", icons::CLOUD_FILL, h::GRYT_CLOUD, true).on_release(|_, _, cx| cx.open_url(h::CLOUD_URL)))
        .into_any_element()
}

fn picture_button(seed: &str, creating: bool, side: f32, cx: &mut Context<Client>) -> AnyElement {
    let image = match crate::picture_crop::picked() {
        Some(p) => gpui::ImageSource::Render(p.shown),
        None => crate::owls::for_server(seed).into(),
    };
    div()
        .id("create-picture")
        .relative()
        .flex_none()
        .size(px(side))
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label(tr("Choose a server picture"))
        .tooltip(ui::tip(gryt_core::picture_crop::best_size(&gryt_core::picture_crop::SERVER_ICON)))
        .child(gpui::img(image).size_full().rounded(px(t::radius_md())))
        .child(
            div()
                .absolute()
                .right(px(-4.0))
                .bottom(px(-4.0))
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .rounded_full()
                .bg(rgb(t::ACCENT_9))
                .shadow(vec![gpui::BoxShadow { color: gpui::Hsla::from(rgba(t::NEUTRAL_A5)), offset: gpui::point(px(0.0), px(1.0)), blur_radius: px(4.0), spread_radius: px(0.0), inset: false }])
                .child(icons::icon(icons::CAMERA_FILL, 11.0, t::ON_ACCENT)),
        )
        .when(!creating, |b| b.on_release(cx.listener(|_, _, _, cx| crate::picture_crop::choose(cx))))
        .into_any_element()
}

fn port_line(state: PortState) -> AnyElement {
    let line = |text: &'static str, ink: u32| div().text_size(px(t::TEXT_XS)).text_color(rgb(ink)).child(text);
    match state {
        PortState::Free => div().flex().items_center().gap_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::SUCCESS_11)).child(icons::icon(icons::CHECK_CIRCLE_FILL, 13.0, t::SUCCESS_11)).child(tr(h::PORT_AVAILABLE)).into_any_element(),
        PortState::Taken => line(tr(h::PORT_TAKEN), t::DANGER_11).into_any_element(),
        PortState::Invalid => line(tr(h::PORT_INVALID), t::DANGER_11).into_any_element(),
        PortState::Loading => line(tr(h::PORT_CHECKING), t::NEUTRAL_11).into_any_element(),
    }
}

pub fn host_step(view: &Shared, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let Some(d) = view.add_server.as_ref().map(|s| s.draft.clone()) else { return div().into_any_element() };
    let name = name_of(c, cx);
    let seed = if name.is_empty() { tr(h::DEFAULT_NAME).to_string() } else { name.clone() };
    let progress = es::progress();
    let col = 40.0;
    let mut body = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex().items_center().gap_3().child(picture_button(&seed, d.creating, col, cx)).child(div().flex_1().min_w_0().child(c.host_name.clone())))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().w(px(col)).flex_none().text_right().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr(h::PORT_LABEL)))
                        .child(div().flex().items_center().gap_3().child(div().w(px(112.0)).flex_none().child(c.host_port.clone())).child(port_line(d.port))),
                ),
        )
        .child(
            div()
                .id("create-lan")
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .child(crate::ui::checkbox("create-lan-box", d.lan))
                .child(div().text_size(px(t::TEXT_SM)).child(tr(h::LAN_CHECKBOX)))
                .on_release(cx.listener(|this, _, _, cx| {
                    if let Some(s) = this.shared.lock().expect("ui state").add_server.as_mut().filter(|s| !s.draft.creating) {
                        s.draft.lan = !s.draft.lan;
                    }
                    cx.notify();
                })),
        );
    thread_local! {
        static LAST_ERROR: std::cell::RefCell<String> = Default::default();
    }
    if !d.error.is_empty() {
        LAST_ERROR.with(|e| *e.borrow_mut() = d.error.clone());
    }
    let error = LAST_ERROR.with(|e| e.borrow().clone());
    body = body.children(crate::reveal::reveal_default("create-error", !d.error.is_empty(), 16.0, || {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(crate::pairing::alert(crate::pairing::Severity::Info, div().flex().items_start().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::SECONDARY_11)).child(div().flex_1().min_w_0().child(error))))
            .child(
                div().flex().justify_end().child(
                    ui::button("create-dismiss", ui::Tone::Ghost, ui::Size::XSmall)
                        .child(icons::icon(icons::X_REGULAR, 14.0, t::MUTED))
                        .child(tr(h::DISMISS))
                        .on_release(cx.listener(|this, _, _, cx| {
                            if let Some(s) = this.shared.lock().expect("ui state").add_server.as_mut() {
                                s.draft.error.clear();
                            }
                            cx.notify();
                        })),
                ),
            )
            .into_any_element()
    }));
    if cfg!(windows) && d.creating && d.since.is_some_and(|s| s.elapsed() >= Duration::from_secs(5)) {
        body = body.child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::NEUTRAL_11)).child(tr(h::WINDOWS_NETWORK)));
    }
    let label = if d.creating { progress.unwrap_or_else(|| tr(h::CREATING).into()) } else { tr(h::CREATE).into() };
    let size = crate::server_program::download_mb().filter(|_| !d.creating).map(|mb| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(h::downloads(mb)));
    body.child(
        div().flex().items_center().justify_end().gap_3().children(size).child(
            ui::button("create-server", ui::Tone::Primary, ui::Size::Small)
                .when(d.creating, |b| b.child(ui::spinner("create-spinner", 16.0)))
                .child(label)
                .on_release(cx.listener(|this, _, _, cx| {
                    press_create(this, cx);
                    cx.notify();
                })),
        ),
    )
    .into_any_element()
}
