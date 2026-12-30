use gryt_core::lang::tr;
use crate::embedded_server::{self as es, Source, State, Status};
use crate::theme::rgb;
use crate::composer::Composer;
use crate::{icons, theme as t, ui, Client};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use gryt_core::embedded_config::LogLevel;
use gryt_core::hosted_servers as h;
use gpui::Entity;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

struct Pane {
    open: bool,
    source: Option<Source>,
    level: LogLevel,
    seen: usize,
    ports_open: bool,
    addresses_failed: bool,
    ports_error: Option<String>,
    ports_saved: bool,
    seeded: Option<Vec<String>>,
}

static PANES: Mutex<Option<HashMap<String, Pane>>> = Mutex::new(None);

static DELETING: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone)]
struct Fields {
    addresses: Entity<Composer>,
    ports: [Entity<Composer>; 3],
}

thread_local! {
    static SCROLLS: RefCell<HashMap<String, gpui::ScrollHandle>> = RefCell::new(HashMap::new());
    static FIELDS: RefCell<HashMap<String, Fields>> = RefCell::new(HashMap::new());
    static PHRASE: RefCell<Option<Entity<Composer>>> = const { RefCell::new(None) };
}

fn fields_of(c: &Client, id: &str, cx: &mut Context<Client>) -> Fields {
    if let Some(f) = FIELDS.with(|f| f.borrow().get(id).cloned()) {
        return f;
    }
    let target = c.target.clone();
    let mut field = |placeholder: &str| {
        let target = target.clone();
        let placeholder = placeholder.to_string();
        cx.new(move |cx| Composer::field(cx, target, placeholder))
    };
    let made = Fields { addresses: field(h::ADDRESSES_PLACEHOLDER), ports: [field(""), field(""), field("")] };
    FIELDS.with(|f| f.borrow_mut().insert(id.to_string(), made.clone()));
    made
}

fn phrase_field(c: &Client, cx: &mut Context<Client>) -> Entity<Composer> {
    if let Some(f) = PHRASE.with(|p| p.borrow().clone()) {
        return f;
    }
    let target = c.target.clone();
    let made = cx.new(move |cx| Composer::field(cx, target, ""));
    PHRASE.with(|p| *p.borrow_mut() = Some(made.clone()));
    made
}

fn pane<R>(id: &str, f: impl FnOnce(&mut Pane) -> R) -> R {
    let mut all = PANES.lock().expect("log panes");
    f(all.get_or_insert_with(HashMap::new).entry(id.to_string()).or_insert(Pane { open: false, source: None, level: LogLevel::Info, seen: 0, ports_open: false, addresses_failed: false, ports_error: None, ports_saved: false, seeded: None }))
}

fn scroll_of(id: &str) -> gpui::ScrollHandle {
    SCROLLS.with(|s| s.borrow_mut().entry(id.to_string()).or_insert_with(gpui::ScrollHandle::new).clone())
}

static PENDING: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());

pub fn debug(id: &str, what: &str, value: &str) {
    pane(id, |p| match what {
        "open" => p.open = true,
        "shut" => p.open = false,
        "source" => p.source = source_of(value),
        "level" => p.level = level_of(value),
        _ => PENDING.lock().expect("pending").push((id.into(), what.into(), value.into())),
    });
    crate::wake();
}

fn apply_pending(c: &Client, cx: &mut Context<Client>) {
    let todo = std::mem::take(&mut *PENDING.lock().expect("pending"));
    for (id, what, value) in todo {
        let fields = fields_of(c, &id, cx);
        let text = |f: &Entity<Composer>, cx: &mut Context<Client>| f.update(cx, |f, cx| f.set_text_quietly(value.clone(), cx));
        match what.as_str() {
            "ports" => {
                if let Some(s) = es::states().iter().find(|s| s.id == id) {
                    for (f, port) in fields.ports.iter().zip([s.config.server_port, s.config.sfu_port, s.config.media_port]) {
                        f.update(cx, |f, cx| f.set_text_quietly(port.to_string(), cx));
                    }
                }
                pane(&id, |p| p.ports_open = true);
            }
            "addresses" => text(&fields.addresses, cx),
            "server" => text(&fields.ports[0], cx),
            "sfu" => text(&fields.ports[1], cx),
            "media" => text(&fields.ports[2], cx),
            "save-addresses" => save_addresses(&id, &fields.addresses, cx),
            "save-ports" => save_ports(&id, &fields, cx),
            "ask-delete" => ask_delete(&id, None, cx),
            "phrase" => text(&phrase_field(c, cx), cx),
            "no" => *DELETING.lock().expect("deleting") = None,
            _ => {}
        }
    }
}

fn source_of(v: &str) -> Option<Source> {
    match v {
        "server" => Some(Source::Server),
        "sfu" => Some(Source::Sfu),
        "worker" => Some(Source::Worker),
        _ => None,
    }
}

fn level_of(v: &str) -> LogLevel {
    match v {
        "debug" => LogLevel::Debug,
        "warn" => LogLevel::Warn,
        "error" => LogLevel::Error,
        _ => LogLevel::Info,
    }
}

fn chip(text: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .px_3()
        .py_1()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(text)
}

fn code(text: String) -> gpui::Div {
    div().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text)
}

fn open_add_dialog(c: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    c.shared.lock().expect("ui state").user_settings = None;
    crate::add_server::open(c, window, cx);
}

pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    apply_pending(c, cx);
    let servers = es::states();
    let lan_ip = gryt_core::embedded_config::lan_ip();
    let mut list = div().flex().flex_col().gap_3().child(div().text_size(px(t::TEXT_XS)).child(tr(h::MY_SERVERS_INTRO)));
    let host_button = |id: &'static str, icon: &'static str, size: f32, label: &'static str, cx: &mut Context<Client>| {
        ui::button(id, ui::Tone::Primary, ui::Size::Small)
            .child(icons::icon(icon, size, t::ON_ACCENT))
            .child(label)
            .on_release(cx.listener(|this, _, window, cx| {
                open_add_dialog(this, window, cx);
                cx.notify();
            }))
    };
    if servers.is_empty() {
        list = list.child(
            div().flex().flex_col().gap_3().items_start().child(div().text_size(px(t::TEXT_SM)).child(tr(h::NONE_YET))).child(host_button("host-a-server", icons::HARD_DRIVES_FILL, 16.0, tr(h::HOST_A_SERVER), cx)),
        );
    } else {
        for s in &servers {
            list = list.child(card(c, s, &lan_ip, cx));
        }
        list = list.child(div().flex().child(host_button("host-another", icons::PLUS_BOLD, 14.0, tr(h::HOST_ANOTHER), cx)));
    }
    if crate::server_program::there() || crate::server_program::percent().is_some() {
        list = list.child(program_section(cx));
    }
    crate::user_settings::container().child(crate::user_settings::heading(gryt_core::user_settings::MY_SERVERS_TITLE)).child(list).into_any_element()
}

// One program runs them all, so this is said once and not on every card.
fn program_section(cx: &mut Context<Client>) -> AnyElement {
    let host = es::host_state();
    let version = host.version.clone().or_else(crate::server_program::version);
    let percent = crate::server_program::percent();
    let (line, button) = match (percent, es::update_available()) {
        (Some(p), _) => (Some(h::downloading(p)), None),
        _ if host.updating => (Some(tr(h::UPDATING).into()), None),
        _ if host.waits_for_calls => (Some(h::waits_line(host.in_calls)), (host.in_calls > 0).then_some(tr(h::UPDATE_NOW))),
        (_, Some(v)) => (Some(h::update_line(&v)), Some(tr(h::UPDATE))),
        _ => (host.update_error.clone(), None),
    };
    let on = es::at_sign_in();
    let small = |text: String| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text);
    let update = button.map(|label| {
        ui::button("server-program-update", ui::Tone::Primary, ui::Size::Small).child(label).on_release(cx.listener(|_, _, _, cx| {
            es::update_now();
            cx.notify();
        }))
    });
    let body = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr(h::PROGRAM_TITLE)))
                        .child(small(h::version_line(version.as_deref())))
                        .children(line.map(small)),
                )
                .child(div().ml_auto().flex_none().children(update)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id("server-program-sign-in")
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .child(ui::checkbox("server-program-sign-in-box", on))
                        .child(div().text_size(px(t::TEXT_XS)).child(tr(h::SIGN_IN)))
                        .on_release(move |_, _, _| es::set_at_sign_in(!on)),
                )
                .child(
                    ui::button("server-program-remove", ui::Tone::Ghost, ui::Size::XSmall)
                        .ml_auto()
                        .child(icons::icon(icons::TRASH_SIMPLE_FILL, 12.0, t::MUTED))
                        .child(tr(h::REMOVE_PROGRAM))
                        .on_release(|_, _, _| es::remove_program()),
                ),
        );
    ui::surface(false).p_4().child(body).into_any_element()
}

pub(crate) fn card(c: &Client, s: &State, lan_ip: &str, cx: &mut Context<Client>) -> AnyElement {
    let id = s.id.clone();
    let fields = fields_of(c, &id, cx);
    let up = matches!(s.status, Status::Running | Status::Starting);
    let label = match s.status {
        Status::Running => tr(h::RUNNING),
        Status::Starting => tr(h::STARTING),
        _ => tr(h::STOPPED),
    };
    let name = s.config.server_name.clone();
    let port = s.config.server_port;
    let mut addresses = div().flex().flex_col().gap_1().child(code(format!("127.0.0.1:{port}")));
    if s.config.lan_discoverable {
        addresses = addresses.child(div().flex().gap_1().text_size(px(t::TEXT_XS)).child(tr(h::ON_YOUR_NETWORK)).child(code(format!("{lan_ip}:{port}"))));
    }
    let toggle = {
        let id = id.clone();
        ui::button(gpui::SharedString::from(format!("hosted-run-{id}")), ui::Tone::Primary, ui::Size::Small)
            .child(icons::icon(if up { icons::STOP_FILL } else { icons::PLAY_FILL }, 16.0, t::ON_ACCENT))
            .child(if up { tr(h::STOP) } else { tr(h::START) })
            .on_release(move |_, _, _| {
                let id = id.clone();
                if up {
                    es::stop(&id);
                } else {
                    std::thread::spawn(move || es::start(&id));
                }
            })
    };
    let url = s.server_url();
    let open = ui::button(gpui::SharedString::from(format!("hosted-open-{id}")), ui::Tone::Primary, ui::Size::Small)
        .child(tr(h::OPEN))
        .when(s.status != Status::Running, ui::off)
        .on_release(cx.listener(move |this, _, _, cx| {
            if es::states().iter().any(|x| x.server_url() == url && x.status == Status::Running) {
                this.shared.lock().expect("ui state").user_settings = None;
                this.add_server(&gryt_core::invites::normalize_host(&url), None);
            }
            cx.notify();
        }));
    let auto = es::auto_start(&id);
    let auto_id = id.clone();
    let mut body = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(gpui::img(crate::owls::for_server(&name)).size(px(40.0)).flex_none().rounded_full())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(div().flex().items_center().gap_2().child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).truncate().child(name)).child(chip(tr(label))))
                        .child(addresses),
                )
                .child(div().flex().gap_2().items_center().ml_auto().child(toggle).child(open)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("hosted-auto-{id}")))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .child(crate::ui::checkbox(gpui::SharedString::from(format!("hosted-auto-{id}-box")), auto))
                        .child(div().text_size(px(t::TEXT_XS)).child(tr(h::AUTO_START)))
                        .on_release(move |_, _, _| es::set_auto_start(&auto_id, !auto)),
                )
                .child(delete_button(&id, cx)),
        )
        .child(addresses_section(s, &fields, up, cx))
        .child(ports_accordion(s, &fields, up, cx))
        .child(logs_accordion(&id, cx));
    if let (Status::Error, Some(error)) = (s.status, s.error.clone()) {
        let id = id.clone();
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(crate::pairing::alert(crate::pairing::Severity::Error, div().flex().items_start().gap_2().child(icons::icon(icons::WARNING_FILL, 16.0, t::DANGER_11)).child(div().flex_1().min_w_0().child(error))))
                .child(
                    div().flex().justify_end().child(
                        ui::button(gpui::SharedString::from(format!("hosted-dismiss-{id}")), ui::Tone::Ghost, ui::Size::XSmall)
                            .child(icons::icon(icons::X_REGULAR, 14.0, t::MUTED))
                            .child(tr(h::DISMISS))
                            .on_release(move |_, _, _| es::dismiss_error(&id)),
                    ),
                ),
        );
    }
    crate::user_settings::anchored_at(&crate::user_settings::hosted_anchor(&s.id), t::radius_surface(), ui::surface(false).p_4().child(body)).into_any_element()
}

fn accordion(dom_id: String, title: &'static str, open: bool, toggle: impl Fn(&mut Client, &mut gpui::Window, &mut Context<Client>) + 'static, body: Option<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    let trigger = div()
        .id(gpui::SharedString::from(dom_id))
        .flex()
        .w_full()
        .cursor_pointer()
        .items_center()
        .justify_between()
        .gap_3()
        .rounded(px(t::radius_lg()))
        .px_3()
        .py(px(10.0))
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .hover(|s| s.bg(rgb(t::SURFACE_RAISED)))
        .child(title)
        .child(
            gpui::svg()
                .path(icons::CARET_DOWN_REGULAR)
                .size(px(16.0))
                .flex_none()
                .text_color(rgb(t::TEXT))
                .with_transformation(gpui::Transformation::rotate(gpui::percentage(if open { 0.5 } else { 0.0 }))),
        )
        .on_release(cx.listener(move |this, _, window, cx| {
            toggle(this, window, cx);
            cx.notify();
        }));
    div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .p_2()
        .child(trigger)
        .children(open.then(|| div().px_3().pt_1().pb_3().children(body)))
        .into_any_element()
}

fn logs_accordion(id: &str, cx: &mut Context<Client>) -> AnyElement {
    let open = pane(id, |p| p.open);
    let flip = id.to_string();
    let body = open.then(|| logs(id, cx));
    accordion(format!("hosted-logs-{id}"), tr(h::SERVER_LOGS), open, move |_, _, _| pane(&flip, |p| p.open = !p.open), body, cx)
}

fn labelled(label: &'static str, field: &Entity<Composer>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .flex_1()
        .child(div().text_size(px(t::TEXT_XS)).child(label))
        .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(field.clone()))
}

fn save_button(id: String, cx: &mut Context<Client>, locked: bool, press: impl Fn(&mut Client, &mut Context<Client>) + 'static) -> crate::fade::Fade {
    let b = ui::button(gpui::SharedString::from(id), ui::Tone::Primary, ui::Size::Small).child(tr(h::SAVE));
    if locked {
        return ui::off(b);
    }
    b.on_release(cx.listener(move |this, _, _, cx| {
        press(this, cx);
        cx.notify();
    }))
}

fn muted(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text)
}

fn delete_button(id: &str, cx: &mut Context<Client>) -> crate::fade::Fade {
    let id = id.to_string();
    ui::button(gpui::SharedString::from(format!("hosted-delete-{id}")), ui::Tone::Ghost, ui::Size::XSmall)
        .ml_auto()
        .child(icons::icon(icons::TRASH_SIMPLE_FILL, 12.0, t::MUTED))
        .child(tr(h::DELETE))
        .on_release(cx.listener(move |this, _, window, cx| {
            phrase_field(this, cx);
            ask_delete(&id, Some(window), cx);
            cx.notify();
        }))
}

fn ask_delete(id: &str, window: Option<&mut gpui::Window>, cx: &mut gpui::App) {
    let phrase = PHRASE.with(|p| p.borrow().clone());
    if let Some(f) = phrase {
        f.update(cx, |f, cx| f.set_text_quietly("", cx));
        if let Some(window) = window {
            let handle = f.read(cx).focus_handle.clone();
            window.focus(&handle, cx);
        }
    }
    *DELETING.lock().expect("deleting") = Some(id.to_string());
}

fn addresses_section(s: &State, fields: &Fields, locked: bool, cx: &mut Context<Client>) -> AnyElement {
    let id = s.id.clone();
    let custom = s.config.custom_advertised_addresses.clone();
    if pane(&id, |p| p.seeded.as_ref() != Some(&custom)) {
        pane(&id, |p| {
            p.seeded = Some(custom.clone());
            p.addresses_failed = false;
        });
        fields.addresses.update(cx, |f, cx| f.set_text_quietly(custom.join(", "), cx));
    }
    fields.addresses.update(cx, |f, _| f.set_disabled(locked));
    let mut current = div().flex().flex_wrap().items_center().gap_x(px(4.0)).text_size(px(t::TEXT_XS)).child(tr("Voice currently advertises"));
    if s.config.advertised_addresses.is_empty() {
        current = current.child(format!("{}.", h::NO_EXTERNAL_ADDRESS));
    }
    let last = s.config.advertised_addresses.len().saturating_sub(1);
    for (i, a) in s.config.advertised_addresses.iter().enumerate() {
        let end = if i == last { "." } else { "," };
        current = current.child(div().flex().child(code(a.clone())).child(end));
    }
    for word in h::ADDRESSES_AUTO.trim_start_matches(". ").split(' ') {
        current = current.child(word);
    }
    let failed = pane(&id, |p| p.addresses_failed);
    let field = fields.addresses.clone();
    let save_id = id.clone();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .pt_3()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr(h::ADDRESSES_TITLE)))
        .child(current)
        .child(muted(tr(h::ADDRESSES_NOTE)))
        .child(
            div()
                .flex()
                .gap_2()
                .items_end()
                .child(labelled(tr(h::ADDRESSES_LABEL), &fields.addresses))
                .child(save_button(format!("hosted-addresses-save-{id}"), cx, locked, move |_, cx| save_addresses(&save_id, &field, cx))),
        )
        .children(locked.then(|| muted(tr(h::ADDRESSES_STOP_FIRST))))
        .children(failed.then(|| crate::pairing::alert(crate::pairing::Severity::Info, tr(h::ADDRESSES_FAILED))))
        .into_any_element()
}

fn save_addresses(id: &str, field: &Entity<Composer>, cx: &mut gpui::App) {
    let typed = field.read(cx).text().to_string();
    let failed = es::update_addresses(id, &h::split_addresses(&typed)).is_err();
    pane(id, |p| p.addresses_failed = failed);
    crate::wake();
}

fn ports_accordion(s: &State, fields: &Fields, locked: bool, cx: &mut Context<Client>) -> AnyElement {
    let id = s.id.clone();
    let open = pane(&id, |p| p.ports_open);
    let (error, saved) = pane(&id, |p| (p.ports_error.clone(), p.ports_saved));
    for f in &fields.ports {
        f.update(cx, |f, _| f.set_disabled(locked));
    }
    let flip = id.clone();
    let flip_fields = fields.clone();
    let ports = [s.config.server_port, s.config.sfu_port, s.config.media_port];
    let toggle = move |_: &mut Client, _: &mut gpui::Window, cx: &mut Context<Client>| {
        let now = pane(&flip, |p| {
            p.ports_open = !p.ports_open;
            p.ports_open
        });
        if now {
            for (f, port) in flip_fields.ports.iter().zip(ports) {
                f.update(cx, |f, cx| f.set_text_quietly(port.to_string(), cx));
            }
            pane(&flip, |p| {
                p.ports_error = None;
                p.ports_saved = false;
            });
        }
    };
    let body = open.then(|| {
        let save_id = id.clone();
        let save_fields = fields.clone();
        let mut row = div().flex().gap_2().items_end();
        for (label, f) in h::PORT_FIELDS.iter().zip(&fields.ports) {
            row = row.child(labelled(tr(*label), f));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_2()
            .child(muted(tr(h::PORTS_NOTE)))
            .child(row.child(save_button(format!("hosted-ports-save-{id}"), cx, locked, move |_, cx| save_ports(&save_id, &save_fields, cx))))
            .children(locked.then(|| muted(tr(h::PORTS_STOP_FIRST))))
            .children(error.map(|e| crate::pairing::alert(crate::pairing::Severity::Info, e)))
            .children(saved.then(|| crate::pairing::alert(crate::pairing::Severity::Success, tr(h::PORTS_SAVED))))
            .child(muted(tr(h::PORTS_SHARED)))
            .into_any_element()
    });
    accordion(format!("hosted-ports-{id}"), tr(h::PORTS_TITLE), open, toggle, body, cx)
}

fn save_ports(id: &str, fields: &Fields, cx: &mut gpui::App) {
    let [server, sfu, media] = [0, 1, 2].map(|i| h::port_value(fields.ports[i].read(cx).text()));
    let result = es::update_ports(id, server, sfu, media);
    pane(id, |p| {
        p.ports_saved = result.is_ok();
        p.ports_error = result.err();
    });
    crate::wake();
}

pub fn delete_dialog(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = DELETING.lock().expect("deleting").clone()?;
    let Some(state) = es::states().into_iter().find(|s| s.id == id) else {
        *DELETING.lock().expect("deleting") = None;
        return None;
    };
    let name = state.config.server_name.clone();
    let field = phrase_field(c, cx);
    let typed = field.read(cx).text().to_string();
    let [before, bold, after] = gryt_core::server_confirm::phrase_label(&name);
    let labelled_field = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(t::TEXT_XS)).child(ui::with_bold(&before, &bold, &after, t::TEXT)))
        .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(field))
        .into_any_element();
    let ok = gryt_core::confirm_phrase::phrase_matches(&typed, Some(&name));
    let yes = cx.listener(move |this, _, _, cx| {
        confirm_delete(this, &id);
        cx.notify();
    });
    let no = cx.listener(|_, _, _, cx| {
        *DELETING.lock().expect("deleting") = None;
        cx.notify();
    });
    let mut d = crate::confirm_dialog::Confirm::new("hosted_delete", h::delete_title(&name), tr(h::DELETE_CONFIRM), Box::new(yes), Box::new(no));
    d.description = Some(tr(h::DELETE_DESCRIPTION).into_any_element());
    d.children.push(div().text_size(px(t::TEXT_SM)).child(tr(h::DELETE_REJOIN)).into_any_element());
    d.phrase = Some((labelled_field, ok));
    Some(crate::confirm_dialog::confirm(d))
}

fn confirm_delete(c: &mut Client, id: &str) {
    *DELETING.lock().expect("deleting") = None;
    let Some(state) = es::states().into_iter().find(|s| s.id == id) else { return };
    let loopback = gryt_core::invites::normalize_host(&state.server_url());
    let socket_id = format!("{}_{}_{}", state.config.server_name.split_whitespace().collect::<Vec<_>>().join("_").to_lowercase(), state.config.server_port, id);
    let hosts: Vec<String> = c.servers.iter().filter(|e| e.host == loopback || e.shared.lock().expect("ui state").server_id == socket_id).map(|e| e.host.clone()).collect();
    c.remove_servers(&hosts);
    let id = id.to_string();
    FIELDS.with(|f| f.borrow_mut().remove(&id));
    std::thread::spawn(move || es::delete(&id));
}

fn logs(id: &str, cx: &mut Context<Client>) -> AnyElement {
    let all = es::logs(id);
    let (source, level) = pane(id, |p| (p.source, p.level));
    let scroll = scroll_of(id);
    let visible = es::visible(&all, source, level);
    let at_bottom = scroll.max_offset().y - (-scroll.offset().y) < px(24.0);
    let grew = pane(id, |p| std::mem::replace(&mut p.seen, visible.len()) != visible.len());
    if grew && at_bottom {
        scroll.scroll_to_bottom();
    }
    let mut sources = ui::tab_list();
    for (key, label) in h::LOG_SOURCES {
        let id2 = id.to_string();
        sources = sources.child(ui::tab(gpui::SharedString::from(format!("log-source-{key}-{id}")), tr(label), source_of(key) == source).on_release(cx.listener(move |_, _, _, cx| {
            pane(&id2, |p| p.source = source_of(key));
            cx.notify();
        })));
    }
    let mut levels = ui::tab_list();
    for (key, label) in h::LOG_LEVELS {
        let id2 = id.to_string();
        levels = levels.child(ui::tab(gpui::SharedString::from(format!("log-level-{key}-{id}")), tr(label), level_of(key) == level).on_release(cx.listener(move |_, _, _, cx| {
            pane(&id2, |p| p.level = level_of(key));
            cx.notify();
        })));
    }
    let clear_id = id.to_string();
    let clear = ui::button(gpui::SharedString::from(format!("log-clear-{id}")), ui::Tone::Neutral, ui::Size::XSmall)
        .child(icons::icon(icons::TRASH_SIMPLE_FILL, 14.0, t::TEXT))
        .child(tr(h::CLEAR))
        .on_release(move |_, _, _| es::clear_logs(&clear_id));
    let mut lines = div()
        .id(gpui::SharedString::from(format!("log-lines-{id}")))
        .h(px(320.0))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .rounded(px(t::radius_md()))
        .py(px(8.0))
        .px(px(10.0))
        .font_family(t::font_mono())
        .text_size(px(11.0))
        .line_height(px(11.0 * 1.55));
    if visible.is_empty() {
        let text = if all.is_empty() { tr(h::LOGS_EMPTY) } else { tr(h::LOGS_FILTERED) };
        lines = lines.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text));
    }
    for l in visible {
        let source = match l.source {
            Source::Server => "server",
            Source::Sfu => "sfu",
            Source::Worker => "worker",
        };
        let ink = match l.level {
            LogLevel::Error => t::DANGER_11,
            LogLevel::Warn => t::WARNING_11,
            _ => t::NEUTRAL_12,
        };
        lines = lines.child(div().flex().gap_2().items_start().child(chip(h::source_label(source)).min_w(px(62.0))).child(div().flex_1().min_w_0().text_color(rgb(ink)).child(l.text)));
    }
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().flex_wrap().items_center().gap_3().child(sources).child(levels).child(clear))
        .child(lines)
        .into_any_element()
}
