use gryt_core::trf;
use gryt_core::lang::{Msg, msg};
use crate::identity_prompts::title;
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::lang::tr;
use crate::language::shown;
use gryt_core::user_settings::{self as us, Destination};

const NEUTRAL_A2: u32 = 0xbed4ff0d;
const NEUTRAL_A3: u32 = 0xcdcfff12;
const ACCENT_A3: u32 = 0x968aff24;
const ACCENT_A4: u32 = 0x9184ff34;
const HIGHLIGHT_MS: f32 = 1600.0;

thread_local! {
    static JUMP: std::cell::RefCell<Option<(String, i64, bool)>> = const { std::cell::RefCell::new(None) };
    static FLASH: std::cell::RefCell<Option<(String, i64)>> = const { std::cell::RefCell::new(None) };
}

// The web's gryt-setting-hit keyframes: accent-a4 held to 55%, then ease-out to transparent.
fn flash(anchor: &str) -> f32 {
    let Some(since) = FLASH.with(|f| f.borrow().as_ref().filter(|(a, _)| a == anchor).map(|(_, at)| *at)) else { return 0.0 };
    let now = crate::now_ms();
    let p = (now - since) as f32 / HIGHLIGHT_MS;
    if p >= 1.0 {
        FLASH.with(|f| *f.borrow_mut() = None);
        return 0.0;
    }
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    if p < 0.55 { 1.0 } else { 1.0 - t::cubic_bezier(0.0, 0.0, 0.58, 1.0, (p - 0.55) / 0.45) }
}

fn follow_jump(page_scroll: &gpui::ScrollHandle) {
    let now = crate::now_ms();
    if let Some((anchor, at, nearest)) = JUMP.with(|j| j.borrow().clone()) {
        if let Some(row) = crate::probe::drawn_since(&format!("setting:{anchor}"), at) {
            if nearest {
                crate::call_motion::scroll_nearest("settings-page", page_scroll, row, 16.0);
            } else {
                crate::call_motion::scroll_centre("settings-page", page_scroll, row);
            }
            FLASH.with(|f| *f.borrow_mut() = Some((anchor, now)));
            JUMP.with(|j| *j.borrow_mut() = None);
        } else if now - at > 2000 {
            JUMP.with(|j| *j.borrow_mut() = None);
        } else {
            crate::wake();
        }
    }
    crate::call_motion::step_scroll("settings-page", page_scroll);
    crate::tour::follow(page_scroll);
}
const RAIL: f32 = 220.0;
const NEUTRAL_A6: u32 = 0xb3c8ff29;

pub fn page_glyph(tab: &str, page: &str) -> &'static str {
    match page {
        "card" => icons::PENCIL_SIMPLE_FILL,
        "privacy" => icons::LOCK_FILL,
        "notifications" => icons::BELL_FILL,
        "voice" => icons::PHONE_FILL,
        "camera" => icons::CAMERA_FILL,
        "screen" => icons::MONITOR_ARROW_UP_FILL,
        "display" | "desktop" => icons::MONITOR_FILL,
        "messages" => icons::CHAT_TEARDROP_TEXT_FILL,
        "hotkeys" => icons::KEYBOARD_FILL,
        "updates" => icons::DOWNLOAD_SIMPLE_FILL,
        "adding-servers" => icons::SIGN_IN_FILL,
        "identities" => icons::FINGERPRINT_FILL,
        "account" => icons::USER_FILL,
        _ => glyph(tab),
    }
}

pub fn glyph(value: &str) -> &'static str {
    match value {
        "profile" => icons::USER_FILL,
        "devices" => icons::DEVICES_FILL,
        "account" => icons::SHIELD_CHECK_FILL,
        "chat-notifications" => icons::CHATS_TEARDROP_FILL,
        "sound-video" => icons::MICROPHONE_FILL,
        "appearance" => icons::PALETTE_FILL,
        "behaviour" => icons::FADERS_HORIZONTAL_FILL,
        "extensions" => icons::PUZZLE_PIECE_FILL,
        "developer" => icons::FLASK_FILL,
        "about" => icons::INFO_FILL,
        "servers" => icons::HARD_DRIVES_FILL,
        _ => icons::GIFT_FILL,
    }
}

fn go(this: &Client, tab: String) {
    let mut st = this.shared.lock().expect("ui state");
    if tab.contains('/') || us::DESTINATIONS.iter().find(|d| d.value == tab).map_or(true, |d| d.pages.is_empty()) {
        st.settings_drawer_open = false;
    }
    st.user_settings = Some(tab);
}

fn nav(id: String, label: &'static str, icon: Option<&'static str>, active: bool, open: bool, cx: &mut Context<Client>, tab: String) -> AnyElement {
    let ink = if active || open { t::ACCENT_11 } else { t::TEXT };
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .px(px(10.0))
        .py_2()
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(21.0))
        .text_color(rgb(ink))
        .when(active || open, |d| d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
        .when(active, |d| d.bg(rgba(ACCENT_A3)))
        .when(!active, |d| d.hover(|h| h.bg(rgba(NEUTRAL_A3))))
        .relative()
        .children(icon.map(|i| icons::icon(i, 16.0, ink)))
        .child(label)
        .when(tab == "account", |d| d.child(crate::tour::anchor("settings-account")))
        .on_release(cx.listener(move |this, _, _, cx| {
            go(this, tab.clone());
            cx.notify();
        }))
        .into_any_element()
}

fn subnav(d: &Destination, page: &us::Page, active: bool, cx: &mut Context<Client>) -> AnyElement {
    let tab = format!("{}/{}", d.value, page.value);
    div()
        .id(gpui::SharedString::from(format!("settings-page-{tab}")))
        .ml(px(17.0))
        .pl(px(17.0))
        .pr(px(10.0))
        .py_2()
        .border_l_1()
        .border_color(if active { rgb(t::ACCENT_9).into() } else { rgba(t::NEUTRAL_A4) })
        .rounded_r(px(t::radius_md()))
        .cursor_pointer()
        .text_size(px(13.0))
        .line_height(px(19.5))
        .text_color(rgb(if active { t::ACCENT_11 } else { t::NEUTRAL_11 }))
        .when(active, |x| x.bg(rgba(ACCENT_A3)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
        .when(!active, |x| x.hover(|h| h.bg(rgba(NEUTRAL_A3))))
        .child(tr(page.label))
        .on_release(cx.listener(move |this, _, _, cx| {
            go(this, tab.clone());
            cx.notify();
        }))
        .into_any_element()
}

fn rail_list(active: &str, page: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let main: Vec<&Destination> = us::destinations().filter(|d| !d.pin_bottom).collect();
    let mut list = div().flex().flex_col().gap_1().min_h_full();
    for (i, d) in main.iter().enumerate() {
        if let Some(section) = d.section {
            if i == 0 || main[i - 1].section != Some(section) {
                list = list.child(
                    div()
                        .px_3()
                        .when(i > 0, |x| x.mt_3())
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::MUTED))
                        .child(tr(section)),
                );
            }
        }
        let here = d.value == active;
        let has_pages = !d.pages.is_empty();
        list = list.child(nav(format!("settings-{}", d.value), tr(d.label), Some(glyph(d.value)), here && !has_pages, here && has_pages, cx, d.value.to_string()));
        if has_pages {
            let pages = || div().flex().flex_col().gap_1().children(d.pages.iter().map(|p| subnav(d, p, page == Some(p.value), cx))).into_any_element();
            let ease = |p| t::cubic_bezier(0.4, 0.0, 0.2, 1.0, p);
            list = list.children(crate::reveal::reveal_tween(&format!("settings-{}", d.value), here, 180.0, ease, 4.0, pages));
        }
    }
    list.into_any_element()
}

fn pinned(active: &str, cx: &mut Context<Client>) -> AnyElement {
    let mut list = div().flex().flex_col().flex_none().pt_3();
    for d in us::DESTINATIONS.iter().filter(|d| d.pin_bottom) {
        let here = d.value == active;
        let tab = d.value.to_string();
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("settings-{}", d.value)))
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .px(px(10.0))
                .py_2()
                .rounded(px(t::radius_md()))
                .cursor_pointer()
                .bg(rgb(if here { t::ACCENT_10 } else { t::ACCENT_9 }))
                .hover(|h| h.bg(rgb(t::ACCENT_10)))
                .text_size(px(t::TEXT_SM))
                .line_height(px(21.0))
                .text_color(rgb(t::ON_ACCENT))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(icons::icon(glyph(d.value), 16.0, t::ON_ACCENT))
                .child(tr(d.label))
                .on_release(cx.listener(move |this, _, _, cx| {
                    go(this, tab.clone());
                    cx.notify();
                })),
        );
    }
    list.into_any_element()
}

pub fn results(query: &str, picked: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let hits = us::search(query);
    if hits.is_empty() {
        return div().px(px(10.0)).py_2().text_color(rgb(t::MUTED)).child(tr(us::NOTHING_MATCHES)).into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(hits.into_iter().map(|e| {
            let on = picked == Some(e.id);
            let (id, tab, query_now) = (e.id, us::hit_tab(e), query.to_string());
            div()
                .id(gpui::SharedString::from(format!("settings-hit-{}", e.id)))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(t::radius_md()))
                .cursor_pointer()
                .text_color(rgb(if on { t::ACCENT_11 } else { t::TEXT }))
                .when(on, |d| d.bg(rgba(ACCENT_A3)))
                .when(!on, |d| d.hover(|h| h.bg(rgba(NEUTRAL_A3))))
                .child(if e.id == "hardware-acceleration" { tr("Graphics troubleshooting") } else { tr(e.title) })
                .child(div().text_color(rgb(t::MUTED)).child(tr(e.section)))
                .on_release(cx.listener(move |this, _, _, cx| {
                    pick(&mut this.shared.lock().expect("ui state"), id, tab.clone(), &query_now);
                    cx.notify();
                }))
        }))
        .into_any_element()
}

fn pick(st: &mut crate::Shared, id: &'static str, tab: String, query: &str) {
    st.user_settings = Some(tab);
    st.user_settings_picked = Some(id);
    st.user_settings_picked_query = Some(query.to_string());
    JUMP.with(|j| *j.borrow_mut() = Some((id.to_string(), crate::now_ms(), false)));
    st.settings_drawer_open = false;
}

// Enter in the search box, as the web's: the first hit, the query kept.
pub fn pick_first(st: &mut crate::Shared, query: &str) {
    if let Some(e) = us::search(query).first() {
        pick(st, e.id, us::hit_tab(e), query);
    }
}

thread_local!(static HEADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

// On a phone-sized page the header already says it.
fn under_header() -> gpui::Div {
    div().when(HEADED.get(), |d| d.hidden())
}

pub(crate) fn container() -> gpui::Div {
    div().flex().flex_col().gap_8().pb_4()
}

pub(crate) fn heading(text: impl Into<Msg>) -> gpui::Div {
    under_header().text_size(px(t::TEXT_LG)).line_height(px(28.0)).child(ui::lift(tr(text)))
}

pub(crate) fn plain_heading(text: impl Into<Msg>) -> gpui::Div {
    under_header().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).child(ui::lift(tr(text)))
}

// The web's data-setting: where a search hit scrolls to, and what flashes when it gets there.
pub(crate) fn anchored(title: impl Into<Msg>, d: gpui::Div) -> gpui::Div {
    anchored_at(&us::anchor_id(title.into().english()), t::radius_md(), d)
}

pub(crate) fn hosted_anchor(id: &str) -> String {
    us::anchor_id(&format!("hosted-server-{id}"))
}

pub fn manage_server(st: &mut crate::Shared, id: &str) {
    st.user_settings = Some("servers/my-servers".into());
    JUMP.with(|j| *j.borrow_mut() = Some((hosted_anchor(id), crate::now_ms(), true)));
}

pub(crate) fn anchored_at(anchor: &str, radius: f32, d: gpui::Div) -> gpui::Div {
    let lit = flash(anchor);
    let glow = gpui::Rgba { a: rgba(ACCENT_A4).a * lit, ..rgba(ACCENT_A4) };
    d.relative().child(crate::probe::probe(format!("setting:{anchor}"))).when(lit > 0.0, |d| {
        // GPUI's shadow also fills under the element, so it stands in for the web's background and ring both.
        d.rounded(px(radius)).shadow(vec![gpui::BoxShadow { color: glow.into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(8.0), inset: false }])
    })
}

// Takes the English: the search finds the row by it, and it's translated here.
pub(crate) fn group(title: impl Into<Msg>, description: impl Into<gpui::SharedString>) -> gpui::Div {
    let title = title.into();
    group_with(title, tr(title), description)
}

// When the title on screen carries a value, such as "Output volume: 100%".
pub(crate) fn group_with(title: impl Into<Msg>, text: impl Into<gpui::SharedString>, description: impl Into<gpui::SharedString>) -> gpui::Div {
    let description = description.into();
    anchored(title, div().flex().flex_col().gap_2())
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(text.into())))
        .children((!description.is_empty()).then(|| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(shown(description)))))
}

pub(crate) fn toggle(id: &'static str, title: impl Into<Msg>, description: &'static str, on: bool, flip: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> gpui::Div {
    toggle_with(id, title, description, on, None, flip, cx)
}

pub(crate) fn toggle_with(id: &'static str, title: impl Into<Msg>, description: &'static str, on: bool, status: Option<&'static str>, flip: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> gpui::Div {
    let title = title.into();
    group(title, description).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .min_h(px(24.0))
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_1()
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(ui::lift(us::enable_label(tr(title)))))
                    .children(status.map(|s| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(s)))),
            )
            .child(ui::switch(id, on).flex_none().on_release(
                cx.listener(move |this, _, _, cx| {
                    flip(this, !on);
                    cx.notify();
                }),
            )),
    )
}

fn desktop(cx: &mut Context<Client>) -> AnyElement {
    let mut page = container().child(plain_heading(us::DESKTOP_TITLE));
    if crate::login_item::supported() {
        let (title, text) = if cfg!(target_os = "macos") { (tr(us::OPEN_AT_LOGIN), tr(us::OPEN_AT_LOGIN_TEXT)) } else { (tr(us::START_WITH_WINDOWS), tr(us::START_WITH_WINDOWS_TEXT)) };
        let on = crate::login_item::enabled();
        page = page.child(toggle("open-at-login", title, text, on, |_, on| crate::login_item::set(on), cx));
        if on && cfg!(windows) {
            page = page.child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER))).child(toggle(
                "start-minimized-on-login",
                us::START_MINIMIZED,
                tr(us::START_MINIMIZED_TEXT),
                crate::login_item::start_minimized(),
                |_, on| crate::login_item::set_start_minimized(on),
                cx,
            ));
        }
        page = page.child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)));
    }
    if crate::tray::running() {
        page = page.child(toggle("close-to-tray", us::CLOSE_TO_TRAY, tr(us::CLOSE_TO_TRAY_TEXT), crate::tray::close_to_tray(), |_, on| crate::tray::set_config("closeToTray", on), cx));
    }
    page.child(plain_heading(msg("Graphics")))
        .child(div().text_color(rgb(t::MUTED)).child(tr("Gryt uses the native graphics renderer. If the window flickers or stays blank, check for graphics driver and system updates, then restart Gryt. Include your operating system and GPU when reporting a display problem.")))
        .into_any_element()
}

fn chat(_view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let trusted = crate::embeds::trusted_list();
    let mut page = container()
        .child(plain_heading(us::CHAT_TITLE))
        .child(toggle("blur-profanity", us::BLUR_PROFANITY, tr(us::BLUR_PROFANITY_TEXT), crate::prefs::get(&crate::prefs::BLUR_PROFANITY), |_, on| {
            crate::prefs::set(&crate::prefs::BLUR_PROFANITY, on);
        }, cx))
        .child(toggle("auto-embeds", us::AUTO_EMBEDS, tr(us::AUTO_EMBEDS_TEXT), crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS), |_, on| {
            crate::prefs::set(&crate::prefs::AUTO_LOAD_EMBEDS, on);
        }, cx));
    if !crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS) && !trusted.is_empty() {
        page = page.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(us::TRUSTED_SITES)))
                .child(div().flex().flex_wrap().gap_2().children(trusted.into_iter().map(|host| {
                    let forget = host.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(px(t::radius_md()))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .child(host.clone())
                        .child(ui::button(gpui::SharedString::from(format!("forget-{host}")), ui::Tone::Ghost, ui::Size::XSmall).child(tr(us::FORGET)).on_release(
                            cx.listener(move |_, _, _, cx| {
                                crate::embeds::forget(&forget);
                                cx.notify();
                            }),
                        ))
                }))),
        );
    }
    page.child(toggle("dm-themes", us::DM_THEMES, tr(us::DM_THEMES_TEXT), crate::prefs::get(&crate::prefs::SHOW_DM_THEMES), |_, on| {
        crate::prefs::set(&crate::prefs::SHOW_DM_THEMES, on);
    }, cx))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(crate::smiley_prefs::section(group, cx))
        .into_any_element()
}

fn privacy(view: &Shared, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::contact_prefs::Rule;
    let global = view.contact_prefs.global;
    let row = |kind: &'static str, choices: [(Msg, &'static str); 3], current: Rule, locked: bool, cx: &mut Context<Client>| {
        ui::toggle_group().children(choices.into_iter().map(move |(label, value)| {
            let rule = Rule::parse(value).unwrap_or(Rule::Everyone);
            let disabled = locked && rule != Rule::Nobody;
            ui::toggle(gpui::SharedString::from(format!("{kind}-{value}")), tr(label), current == rule, disabled).when(!disabled, |d| {
                d.on_release(
                    cx.listener(move |this, _, _, cx| {
                        let kind = if kind == "messages" { gryt_core::contact_prefs::Kind::Messages } else { gryt_core::contact_prefs::Kind::Calls };
                        this.set_contact_global(kind, rule);
                        cx.notify();
                    }),
                )
            })
        }))
    };
    let messages_off = global.messages == Rule::Nobody;
    let calls_shown = if messages_off { Rule::Nobody } else { global.calls };
    container()
        .child(plain_heading(us::PRIVACY_TITLE))
        .child(group(us::WHO_MESSAGES, tr(us::WHO_MESSAGES_TEXT)).child(row("messages", us::MESSAGE_CHOICES, global.messages, false, cx)))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(group(us::WHO_CALLS, tr(us::WHO_CALLS_TEXT)).child(row("calls", us::CALL_CHOICES, calls_shown, messages_off, cx)))
        .children(blocked_people(view, c, cx))
        .into_any_element()
}

// Who you've blocked, on every server you're on.
fn blocked_people(view: &Shared, c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let mut rows = Vec::new();
    for s in &c.servers {
        let (server, blocked, faces) = {
            let st = s.shared.lock().expect("ui state");
            let faces: Vec<_> = st.blocked.iter().map(|b| st.members.iter().find(|m| Some(&m.id) == b.server_user_id.as_ref()).map(|m| (m.name.clone(), m.worn.clone(), m.avatar.clone())).unwrap_or_default()).collect();
            (if st.server.is_empty() { s.host.clone() } else { st.server.clone() }, st.blocked.clone(), faces)
        };
        for (b, (known, worn, avatar)) in blocked.into_iter().zip(faces) {
            let Some(id) = b.server_user_id else { continue };
            let name = Some(known).filter(|n| !n.is_empty()).or(b.nickname).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("Someone").into());
            let host = s.host.clone();
            let line = || div().truncate().line_height(px(20.0));
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(crate::dm_list::disc(view, &host, &name, worn.as_deref(), avatar.as_deref(), &id, 36.0))
                    .child(div().flex_1().min_w_0().child(line().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(name.clone())).child(line().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(server.clone())))
                    .child(ui::button(gpui::SharedString::from(format!("unblock-{host}-{id}")), ui::Tone::Neutral, ui::Size::Small).flex_none().aria_label(gryt_core::trf!("Unblock {name}", name = name)).child(ui::lift(tr("Unblock"))).on_release(cx.listener(move |this, _, _, cx| {
                        this.unblock_on(&host, &id);
                        cx.notify();
                    }))),
            );
        }
    }
    (!rows.is_empty()).then(|| div().flex().flex_col().gap_8().child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER))).child(group(msg("Blocked").english(), "").children(rows)).into_any_element())
}

fn link_button(id: &'static str, tone: ui::Tone, icon: Option<&'static str>, label: &'static str, url: &'static str, cx: &mut Context<Client>) -> crate::fade::Fade {
    let ink = if tone == ui::Tone::Primary { t::ON_ACCENT } else { t::TEXT };
    ui::button(id, tone, ui::Size::Small)
        .children(icon.map(|i| icons::icon(i, 16.0, ink)))
        .child(crate::ui::lift(label))
        .child(icons::icon(icons::ARROW_SQUARE_OUT_FILL, 14.0, ink))
        .on_release(cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

fn support_card(icon: &'static str, title: &'static str, text: &'static str, buttons: impl IntoElement) -> gpui::Div {
    ui::surface(false)
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icons::icon(icon, 18.0, t::TEXT))
                .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(title)),
        )
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text))
        .child(buttons)
}

fn support(cx: &mut Context<Client>) -> AnyElement {
    container()
        .child(heading(us::SUPPORT_TITLE))
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(us::SUPPORT_TEXT)))
        .child(support_card(icons::BRAND_GITHUB, tr(us::STAR), tr(us::STAR_TEXT), link_button("support-star", ui::Tone::Neutral, Some(icons::BRAND_GITHUB), tr(us::STAR), us::GITHUB_URL, cx)))
        .child(support_card(
            icons::GIFT_FILL,
            tr(us::SPONSOR),
            tr(us::SPONSOR_TEXT),
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(link_button("support-sponsor", ui::Tone::Primary, Some(icons::GIFT_FILL), tr(us::SPONSOR_BUTTON), us::SPONSORS_URL, cx))
                .child(link_button("support-pays", ui::Tone::Neutral, None, tr(us::PAYS_FOR), us::SPONSOR_PAGE_URL, cx))
                .child(link_button("support-sponsors", ui::Tone::Neutral, None, tr(us::SHOW_SPONSORS), us::SPONSORS_PAGE_URL, cx)),
        ))
        .child(support_card(icons::BRAND_KOFI, tr(us::KOFI), tr(us::KOFI_TEXT), link_button("support-kofi", ui::Tone::Neutral, Some(icons::BRAND_KOFI), tr(us::KOFI), us::KOFI_URL, cx)))
        .into_any_element()
}

fn hotkey_page(ptt: bool, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::hotkeys as hk;
    let listening = crate::hotkeys::listening();
    let mut page = container().child(heading(hk::TITLE)).child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr(hk::SHORTCUTS)))
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(hk::SHORTCUTS_TEXT)))
            .children(crate::global_hotkeys::missing_portal().then(|| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(hk::NO_PORTAL)))),
    );
    let hold_row = if ptt {
        (crate::hotkeys::PTT, gryt_core::push_to_talk::ROW_TITLE, tr(gryt_core::push_to_talk::ROW_TEXT))
    } else {
        (crate::hotkeys::PTM, gryt_core::push_to_talk::MUTE_ROW_TITLE, tr(gryt_core::push_to_talk::MUTE_ROW_TEXT))
    };
    let rows = std::iter::once(hold_row).chain(hk::ACTIONS.iter().enumerate().map(|(i, (_, title, text))| (i, *title, tr(*text))));
    for (i, title, text) in rows {
        let combo = crate::hotkeys::binding(i);
        let on = listening == Some(i);
        let chip = div()
            .min_w(px(80.0))
            .px_3()
            .py_1()
            .rounded_full()
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE_RAISED))
            .font_family(t::font_mono())
            .text_size(px(t::TEXT_XS)).line_height(px(16.0))
            .text_center()
            .child(if on { tr(hk::LISTENING).to_string() } else { hk::format_combo(&combo) });
        let mut buttons = div().flex().gap_2().child(
            ui::button(("hotkey-edit", i), ui::Tone::Primary, ui::Size::XSmall)
                .child(if on { tr(hk::CANCEL) } else { tr(hk::EDIT) })
                .on_release(cx.listener(move |_, _, _, cx| {
                    crate::hotkeys::listen(if on { None } else { Some(i) });
                    cx.notify();
                })),
        );
        if !combo.is_empty() {
            buttons = buttons.child(ui::button(("hotkey-clear", i), ui::Tone::Danger, ui::Size::XSmall).child(tr(hk::CLEAR)).on_release(
                cx.listener(move |_, _, _, cx| {
                    crate::hotkeys::set(i, String::new(), cx);
                    cx.notify();
                }),
            ));
        }
        page = page.child(group(title, text).child(div().flex().items_center().justify_between().gap_2().child(chip).child(buttons)));
    }
    page.into_any_element()
}

fn text_link(id: &'static str, label: &'static str, url: &'static str, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(rgb(t::ACCENT_11))
        .underline()
        .child(label)
        .on_release(cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

fn about(cx: &mut Context<Client>) -> AnyElement {
    let muted = || div().flex().flex_wrap().text_color(rgb(t::MUTED));
    let neutral = |id: &'static str, icon: &'static str, label: &'static str| {
        ui::button(id, ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icon, 16.0, t::TEXT)).child(label)
    };
    container()
        .child(plain_heading(us::ABOUT_TITLE))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(20.0)).line_height(px(28.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift("Gryt")))
                .child(div().font_family(t::font_mono()).text_color(rgb(t::MUTED)).child(ui::lift(concat!("v", env!("CARGO_PKG_VERSION"))))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(ui::lift(muted().child(tr(us::COPYRIGHT))))
                .child(ui::lift(muted().child(ui::line_with(gryt_core::spans!(us::LICENSED_UNDER, license = us::LICENSE), [text_link("about-license", us::LICENSE, us::LICENSE_URL, cx).into_any_element()]))))
                .child(ui::lift(
                    muted()
                        .child(text_link("about-terms", tr(us::TERMS_OF_USE), us::TERMS_OF_USE_URL, cx))
                        .child("\u{a0}\u{b7}\u{a0}")
                        .child(text_link("about-privacy", tr(us::PRIVACY_POLICY), us::PRIVACY_POLICY_URL, cx)),
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(neutral("about-github", icons::BRAND_GITHUB, us::GITHUB).on_release(cx.listener(|_, _, _, cx| cx.open_url(us::GITHUB_URL))))
                .child(neutral("about-feedback", icons::CHAT_TEARDROP_DOTS_FILL, tr(us::GIVE_FEEDBACK)).on_release(
                    cx.listener(|this, _, window, cx| {
                        this.shared.lock().expect("ui state").user_settings = None;
                        this.open_bug_report(gryt_core::bug_report::Kind::Feedback, "", window, cx);
                        cx.notify();
                    }),
                ))
                .child(neutral("about-bug", icons::BUG_FILL, tr(us::REPORT_BUG)).on_release(
                    cx.listener(|this, _, window, cx| {
                        this.shared.lock().expect("ui state").user_settings = None;
                        this.open_bug_report(gryt_core::bug_report::Kind::Bug, "", window, cx);
                        cx.notify();
                    }),
                ))
                .child(ui::button("about-tour", ui::Tone::Neutral, ui::Size::Small).child(gpui::img(crate::first_run::logo()).flex_none().size(px(16.0))).child(tr(us::GET_A_TOUR)).on_release(
                    cx.listener(|this, _, _, cx| {
                        crate::tour::start(&mut this.shared.lock().expect("ui state"));
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

fn your_devices(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::own_devices as od;
    let servers: Vec<gpui::Div> = c.servers.iter().enumerate().map(|(ix, server)| {
        let mut st = server.shared.lock().expect("ui state");
        let up = st.link == gryt_core::server_ring::Link::Up;
        if st.own_devices.is_none() && up && let Some(mls) = st.mls.clone() {
            st.own_devices = Some(Ok(Vec::new()));
            let _ = mls.send(crate::mls_desktop::Job::OwnDevices);
        }
        let name = if st.server.is_empty() { server.host.clone() } else { st.server.clone() };
        let icon = crate::server_icon_image(&server.host, st.secure, st.server_icon.as_deref()).unwrap_or_else(|| crate::owls::for_server(&name));
        let video = crate::server_icon_video(&server.host, st.secure, st.server_icon.as_deref());
        let body: AnyElement = match (&st.own_devices, st.mls.is_some(), up) {
            (_, false, _) => muted_xs(tr(od::NO_MLS)).into_any_element(),
            (_, _, false) => muted_xs(tr(od::NOT_CONNECTED)).into_any_element(),
            (Some(Err(_)), _, _) => {
                let shared = server.shared.clone();
                div().flex().items_center().gap_2().child(muted_xs(tr(od::FAILED))).child(ui::button(("own-devices-retry", ix), ui::Tone::Neutral, ui::Size::XSmall).child(tr("Retry")).on_release(cx.listener(move |_, _, _, cx| {
                    shared.lock().expect("ui state").own_devices = None;
                    cx.notify();
                }))).into_any_element()
            }
            (Some(Ok(list)), _, _) if !list.is_empty() => div().flex().flex_col().gap_2().children(od::order(list).into_iter().enumerate().map(|(i, d)| own_device_row(ix, i, &d, server.shared.clone(), cx))).into_any_element(),
            _ => muted_xs(tr("Loading\u{2026}")).into_any_element(),
        };
        let head = div().flex().items_center().gap_3()
            .child(div().flex_none().size(px(32.0)).child(crate::server_face(icon, video.as_deref(), true, |i| i.rounded(px(t::radius_md())))))
            .child(div().min_w(px(0.0)).truncate().text_size(px(t::TEXT_SM)).child(name));
        div().flex().flex_col().gap_2().child(head).child(body)
    }).collect();
    let needs_key = c.servers.iter().any(|s| s.shared.lock().expect("ui state").awaiting_link);
    let approve = ui::button("settings-link-device", if needs_key { ui::Tone::Ghost } else { ui::Tone::Primary }, ui::Size::Small)
        .child(if needs_key { tr(us::ANOTHER_DEVICE) } else { tr(us::LINK_DEVICE) })
        .on_release(cx.listener(|this, _, _, cx| {
            this.shared.lock().expect("ui state").linking.approve = Some(crate::linking::Approver::Code { wrong: false });
            cx.notify();
        }));
    let new_device = ui::button("settings-new-device", if needs_key { ui::Tone::Primary } else { ui::Tone::Ghost }, ui::Size::Small)
        .child(if needs_key { tr(us::LINK_THIS) } else { tr(us::NEW_DEVICE) })
        .on_release(cx.listener(|this, _, _, cx| {
            crate::pairing::open_link(this);
            cx.notify();
        }));
    let (title, text, link) = if needs_key {
        (us::LINK_THIS, tr(us::LINK_THIS_TEXT), div().flex().flex_wrap().gap_2().child(new_device).child(approve))
    } else {
        (us::LINK_DEVICE, tr(us::LINK_DEVICE_TEXT), div().flex().flex_wrap().gap_2().child(approve).child(new_device))
    };
    container()
        .child(heading(us::DEVICES_TITLE))
        .child(group(title, text).child(link))
        .child(group(od::TITLE, tr(od::DESCRIPTION)).children(linked_notice_rows(c, cx)).children((!servers.is_empty()).then(|| {
            ui::button("remove-unused-devices", ui::Tone::Neutral, ui::Size::XSmall).self_start().child(tr(od::REMOVE_UNUSED)).on_release(cx.listener(|this, _, _, cx| {
                let now = crate::now_ms();
                let found: Vec<(usize, String)> = this.servers.iter().enumerate().flat_map(|(ix, s)| {
                    let st = s.shared.lock().expect("ui state");
                    let list = st.own_devices.clone().and_then(Result::ok).unwrap_or_default();
                    list.into_iter().filter(|d| od::is_unused(d, d.last_seen_at.as_deref().and_then(gryt_core::protocol::iso_to_ms), now)).map(|d| (ix, d.device_id)).collect::<Vec<_>>()
                }).collect();
                if found.is_empty() {
                    let mut st = this.shared.lock().expect("ui state");
                    crate::toasts::push(&mut st, crate::toasts::line("own-device", tr(od::NONE_UNUSED), crate::toasts::Tone::Plain, now));
                } else {
                    *UNUSED_CONFIRM.lock().expect("unused") = Some(found);
                }
                cx.notify();
            })).into_any_element()
        })).child(if servers.is_empty() {
            muted_xs(tr(od::NO_SERVERS)).into_any_element()
        } else {
            div().flex().flex_col().gap_4().children(servers).into_any_element()
        }))
        .children(crate::account::stored().is_some().then(|| message_key(c, !needs_key, cx)))
        .into_any_element()
}

struct KeyView {
    words: us::WordsStep,
    shown: Option<String>,
    reset: bool,
    reset_words: bool,
}

const FRESH: KeyView = KeyView { words: us::WordsStep::Hidden, shown: None, reset: false, reset_words: false };
static KEY: std::sync::Mutex<KeyView> = std::sync::Mutex::new(FRESH);

thread_local! {
    static RESET_FIELD: std::cell::RefCell<Option<Entity<crate::composer::Composer>>> = const { std::cell::RefCell::new(None) };
}

fn forget_key_view() {
    *KEY.lock().expect("message key") = FRESH;
}

fn reset_field(c: &Client, cx: &mut Context<Client>) -> Entity<crate::composer::Composer> {
    if let Some(f) = RESET_FIELD.with(|f| f.borrow().clone()) {
        return f;
    }
    let target = c.target.clone();
    let made = cx.new(move |cx| crate::composer::Composer::field(cx, target, ""));
    RESET_FIELD.with(|f| *f.borrow_mut() = Some(made.clone()));
    made
}

fn key_toast(c: &Client, text: impl Into<String>, tone: crate::toasts::Tone) {
    crate::toasts::push(&mut c.shared.lock().expect("ui state"), crate::toasts::line("message-key", text, tone, crate::now_ms()));
}

fn words_act(c: &mut Client, action: us::WordsAction, key_here: bool) {
    let mut k = KEY.lock().expect("message key");
    let next = us::next_words(k.words, action, key_here);
    if next == us::WordsStep::Shown && k.words != us::WordsStep::Shown {
        match crate::seed_store::seed().and_then(|s| gryt_core::seed::seed_to_words(&s)) {
            Ok(w) => k.shown = Some(w),
            Err(e) => return key_toast(c, e, crate::toasts::Tone::Bad),
        }
    }
    if next != us::WordsStep::Shown {
        k.shown = None;
    }
    k.words = next;
}

fn words_reveal(key_here: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::identity_prompts::button;
    use us::WordsAction as A;
    if !key_here {
        let mut k = KEY.lock().expect("message key");
        (k.words, k.shown) = (us::WordsStep::Hidden, None);
        return None;
    }
    let (step, shown) = {
        let k = KEY.lock().expect("message key");
        (k.words, k.shown.clone())
    };
    Some(match (step, shown) {
        (us::WordsStep::Shown, Some(w)) => crate::identity_prompts::words_panel(&w, w.clone(), tr(us::WORDS_NOTE), tr(us::COPY_WORDS), move |c| words_act(c, A::Hide, key_here), cx).into_any_element(),
        (us::WordsStep::Confirming, _) => div()
            .flex()
            .flex_col()
            .gap_3()
            .child(crate::pairing::alert(
                crate::pairing::Severity::Warning,
                div().flex().items_start().gap_2().child(div().flex_none().mt(px(2.0)).child(icons::icon(icons::WARNING_FILL, 15.0, t::WARNING_11))).child(div().flex_1().min_w(px(0.0)).child(tr(us::WORDS_WARNING))),
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("message-key-show-them", ui::Tone::Primary, ui::Size::Small, tr(us::SHOW_THEM), move |c| words_act(c, A::Confirm, key_here), cx))
                    .child(button("message-key-words-cancel", ui::Tone::Neutral, ui::Size::Small, tr("Cancel"), move |c| words_act(c, A::Hide, key_here), cx)),
            )
            .into_any_element(),
        _ => div()
            .child(ui::button("message-key-show", ui::Tone::Neutral, ui::Size::Small).gap(px(6.0)).child(icons::icon(icons::EYE_FILL, 16.0, t::TEXT)).child(tr(us::SHOW_WORDS)).on_release(
                cx.listener(move |this, _, _, cx| {
                    words_act(this, A::Show, key_here);
                    cx.notify();
                }),
            ))
            .into_any_element(),
    })
}

fn close_reset(field: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) {
    forget_key_view();
    field.update(cx, |f, cx| f.set_text_quietly("", cx));
}

fn start_again(c: &mut Client, field: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) {
    if !gryt_core::confirm_phrase::phrase_matches(field.read(cx).text(), Some(us::RESET_PHRASE)) {
        return key_toast(c, tr(us::RESET_MISMATCH), crate::toasts::Tone::Bad);
    }
    match crate::recovery_key::become_seed(&gryt_core::seed::generate_seed()) {
        Ok(()) => {
            close_reset(field, cx);
            let mut toast = crate::toasts::line("message-key", tr(us::RESET_DONE), crate::toasts::Tone::Good, crate::now_ms());
            toast.action = Some((tr(us::RESTART_NOW).into(), crate::toasts::Action::Restart));
            toast.until = crate::now_ms() + 30_000;
            crate::toasts::push(&mut c.shared.lock().expect("ui state"), toast);
        }
        Err(e) => key_toast(c, if e.is_empty() { tr(us::RESET_FAILED).to_string() } else { e }, crate::toasts::Tone::Bad),
    }
}

fn reset_panel(c: &Client, key_here: bool, cx: &mut Context<Client>) -> AnyElement {
    let field = reset_field(c, cx);
    let (bold, rest) = us::reset_guests(gryt_core::guest_claims::count(crate::local_store::get_item(gryt_core::guest_claims::HISTORY_KEY).as_deref()));
    let (save, at) = gryt_core::spans!(us::SAVE_WORDS, save = tr(us::SAVE_WORDS_FIRST));
    let mut text = format!("{bold} {rest} ");
    let strong = 0..bold.len();
    let link = text.len() + at[0].start..text.len() + at[0].end;
    text.push_str(&save);
    let mut marks = vec![(strong.clone(), gpui::HighlightStyle { font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() })];
    if key_here {
        marks.push((link.clone(), gpui::HighlightStyle { underline: Some(gpui::UnderlineStyle { thickness: px(1.0), color: None, wavy: false }), ..Default::default() }));
    }
    let styled = gpui::StyledText::new(text).with_highlights(marks).with_font_family_overrides(vec![(strong, t::font_body_bold().into())]);
    let me = cx.entity();
    let guests = gpui::InteractiveText::new("message-key-guests", styled).on_click(if key_here { vec![link] } else { Vec::new() }, move |_, _, cx| {
        let mut k = KEY.lock().expect("message key");
        if !k.reset_words {
            k.reset_words = true;
            k.words = us::WordsStep::Confirming;
        }
        drop(k);
        me.update(cx, |_, cx| cx.notify());
    });
    let reset_words = KEY.lock().expect("message key").reset_words;
    let (yes, no) = (field.clone(), field.clone());
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(crate::pairing::alert(crate::pairing::Severity::Error, div().flex().flex_col().gap_2().child(tr(us::RESET_WARNING)).child(guests)))
        .children(reset_words.then(|| words_reveal(key_here, cx)).flatten())
        .child(div().flex().flex_col().gap_1().text_size(px(t::TEXT_XS)).child(tr(us::RESET_LABEL)).child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(field)))
        .child(
            div()
                .flex()
                .gap_2()
                .child(ui::button("message-key-start-again", ui::Tone::Danger, ui::Size::Small).child(tr(us::START_AGAIN)).on_release(cx.listener(move |this, _, _, cx| {
                    start_again(this, &yes, cx);
                    cx.notify();
                })))
                .child(ui::button("message-key-reset-cancel", ui::Tone::Neutral, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(move |_, _, _, cx| {
                    close_reset(&no, cx);
                    cx.notify();
                }))),
        )
        .into_any_element()
}

fn message_key(c: &Client, key_here: bool, cx: &mut Context<Client>) -> AnyElement {
    use crate::identity_prompts::button;
    let reset = KEY.lock().expect("message key").reset;
    let mut g = group(us::MESSAGE_KEY_TITLE, tr(us::MESSAGE_KEY_TEXT));
    if key_here && !reset {
        let title = div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr(us::WORDS_TITLE));
        g = g
            .child(div().flex().flex_col().gap_2().child(div().flex().flex_col().gap_1().child(title).child(muted_xs(tr(us::WORDS_TEXT)))).children(words_reveal(key_here, cx)))
            .child(div().flex().flex_col().items_start().gap_1().child(muted_xs(tr(us::BRING_TEXT))).child(button("message-key-bring", ui::Tone::Neutral, ui::Size::Small, tr(us::BRING), |c| crate::pairing::open_link(c), cx)));
    }
    if reset {
        g.child(reset_panel(c, key_here, cx)).into_any_element()
    } else {
        let field = reset_field(c, cx);
        g.child(div().child(ui::button("message-key-reset", ui::Tone::Ghost, ui::Size::Small).child(tr(us::NEW_KEY)).on_release(cx.listener(move |_, _, _, cx| {
            close_reset(&field, cx);
            KEY.lock().expect("message key").reset = true;
            cx.notify();
        }))))
        .into_any_element()
    }
}

fn own_device_row(server: usize, i: usize, d: &gryt_core::mls_driver::OwnDevice, shared: std::sync::Arc<std::sync::Mutex<Shared>>, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::own_devices as od;
    let when = |at: &Option<String>, what: &str| at.as_deref().and_then(gryt_core::protocol::iso_to_ms).map(|ms| format!("{what} {}", date(ms)));
    let added = [when(&d.added_at, tr("Added")), when(&d.last_seen_at, tr("Last used")).filter(|_| !d.this_device)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    let remove = (!d.this_device).then(|| {
        let target = (d.device_id.clone(), d.name.clone());
        ui::icon_button(("own-device-remove", server * 64 + i), ui::Tone::Ghost, ui::Size::XSmall)
            .aria_label(tr("Remove device"))
            .tooltip(ui::tip(tr("Remove device")))
            .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::MUTED))
            .on_release(cx.listener(move |_, _, _, cx| {
                shared.lock().expect("ui state").own_device_remove = Some(target.clone());
                cx.notify();
            }))
    });
    div()
        .flex()
        .items_center()
        .gap_3()
        .py_2()
        .px_3()
        .rounded(px(t::radius_sm()))
        .bg(rgba(t::NEUTRAL_A3))
        .child(icons::icon(icons::DEVICES_FILL, 18.0, t::NEUTRAL_11))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(div().flex().items_center().gap_2().child(div().text_size(px(t::TEXT_SM)).truncate().child(od::label(d).to_string())).children(d.this_device.then(|| chip(tr(od::THIS_DEVICE), false))))
                .children((!added.is_empty()).then(|| muted_xs(added))),
        )
        .children(remove)
        .into_any_element()
}

fn where_on(c: &Client, notices: &[gryt_core::pairing::LinkedDeviceNotice]) -> String {
    let names: Vec<String> = notices.iter().map(|n| {
        c.servers.iter().find(|s| s.host == n.host).map(|s| s.shared.lock().expect("ui state").server.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| n.host.clone())
    }).collect();
    gryt_core::lang::list(&names)
}

fn linked_notice_rows(c: &Client, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::pairing as p;
    p::group_linked_device_notices(&crate::linked_devices::all()).into_iter().enumerate().map(|(i, g)| {
        let when = Some(crate::at_pattern(g.at, tr("{mon} {day}, {hour}:{minute} {ampm}"))).filter(|w| !w.is_empty());
        let text = format!("{} {}", p::linked_device_line(g.name.as_deref(), when.as_deref()), trf!("It\u{2019}s on {servers}.", servers = where_on(c, &g.notices)));
        let ids: Vec<String> = g.notices.iter().map(|n| n.device_id.clone()).collect();
        let key = g.key.clone();
        let remove = ui::button(("linked-remove", i), ui::Tone::Danger, ui::Size::XSmall).child(tr("Remove")).on_release(cx.listener(move |_, _, _, cx| {
            *LINKED_CONFIRM.lock().expect("linked") = Some(key.clone());
            cx.notify();
        }));
        let mine = ui::button(("linked-mine", i), ui::Tone::Neutral, ui::Size::XSmall).child(tr("It was me")).on_release(cx.listener(move |_, _, _, cx| {
            crate::linked_devices::dismiss(&ids);
            cx.notify();
        }));
        crate::pairing::alert(crate::pairing::Severity::Warning, div().flex().flex_col().gap_2().child(text).child(div().flex().flex_wrap().gap_2().child(remove).child(mine))).into_any_element()
    }).collect()
}

static LINKED_CONFIRM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn linked_device_confirm(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let key = LINKED_CONFIRM.lock().expect("linked").clone()?;
    let group = gryt_core::pairing::group_linked_device_notices(&crate::linked_devices::all()).into_iter().find(|g| g.key == key)?;
    let text = gryt_core::own_devices::remove_warning(group.name.as_deref(), &where_on(c, &group.notices));
    let notices = group.notices.clone();
    let on_confirm = cx.listener(move |this, _, _, cx| {
        *LINKED_CONFIRM.lock().expect("linked") = None;
        for n in &notices {
            if let Some(mls) = this.servers.iter().find(|s| s.host == n.host).and_then(|s| s.shared.lock().expect("ui state").mls.clone()) {
                let _ = mls.send(crate::mls_desktop::Job::RemoveOwnDevices(vec![n.device_id.clone()]));
            }
        }
        crate::linked_devices::dismiss(&notices.iter().map(|n| n.device_id.clone()).collect::<Vec<_>>());
        cx.notify();
    });
    let on_cancel = cx.listener(|_, _, _, cx| {
        *LINKED_CONFIRM.lock().expect("linked") = None;
        cx.notify();
    });
    let mut confirm = crate::confirm_dialog::Confirm::new("linked-device-confirm", tr("Remove device?"), tr("Remove"), Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(text).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

static UNUSED_CONFIRM: std::sync::Mutex<Option<Vec<(usize, String)>>> = std::sync::Mutex::new(None);

pub fn unused_devices_confirm(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let found = UNUSED_CONFIRM.lock().expect("unused").clone()?;
    let mut names: Vec<String> = Vec::new();
    for (ix, _) in &found {
        if let Some(s) = c.servers.get(*ix) {
            let st = s.shared.lock().expect("ui state");
            let name = if st.server.is_empty() { s.host.clone() } else { st.server.clone() };
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let on_confirm = cx.listener(move |this, _, _, cx| {
        let Some(found) = UNUSED_CONFIRM.lock().expect("unused").take() else { return };
        for (ix, s) in this.servers.iter().enumerate() {
            let ids: Vec<String> = found.iter().filter(|(i, _)| *i == ix).map(|(_, id)| id.clone()).collect();
            if let (false, Some(mls)) = (ids.is_empty(), s.shared.lock().expect("ui state").mls.clone()) {
                let _ = mls.send(crate::mls_desktop::Job::RemoveOwnDevices(ids));
            }
        }
        cx.notify();
    });
    let on_cancel = cx.listener(|_, _, _, cx| {
        *UNUSED_CONFIRM.lock().expect("unused") = None;
        cx.notify();
    });
    let (title, text) = gryt_core::own_devices::unused_confirm(found.len(), &names);
    let mut confirm = crate::confirm_dialog::Confirm::new("unused-devices-confirm", title, tr("Remove"), Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(text).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

pub fn own_device_confirm(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (shared, (id, name), server) = c.servers.iter().find_map(|s| {
        let st = s.shared.lock().expect("ui state");
        st.own_device_remove.clone().map(|t| (s.shared.clone(), t, if st.server.is_empty() { s.host.clone() } else { st.server.clone() }))
    })?;
    let (yes, no) = (shared.clone(), shared);
    let on_confirm = cx.listener(move |_, _, _, cx| {
        let mut st = yes.lock().expect("ui state");
        st.own_device_remove = None;
        if let Some(mls) = st.mls.clone() {
            let _ = mls.send(crate::mls_desktop::Job::RemoveOwnDevices(vec![id.clone()]));
        }
        cx.notify();
    });
    let on_cancel = cx.listener(move |_, _, _, cx| {
        no.lock().expect("ui state").own_device_remove = None;
        cx.notify();
    });
    let mut confirm = crate::confirm_dialog::Confirm::new("own-device-confirm", tr("Remove device?"), tr("Remove"), Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(gryt_core::own_devices::remove_warning(name.as_deref(), &server)).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

#[derive(Clone, PartialEq)]
pub enum IdentityConfirm {
    Unblock(gryt_core::server_pins::BlockedServer),
    Forget { key_id: String, host: String },
}

fn date(ms: i64) -> String {
    crate::at_pattern(ms, tr("{mon} {day}, {year}"))
}

fn muted_xs(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(text.into()))
}

fn chip(text: impl Into<gpui::SharedString>, danger: bool) -> gpui::Div {
    let base = div().px_3().py_1().rounded_full().border_1().text_size(px(t::TEXT_XS)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM);
    if danger {
        base.border_color(rgb(t::DANGER_6)).bg(rgb(t::DANGER_3)).text_color(rgb(t::DANGER_11)).child(text.into())
    } else {
        base.border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE_RAISED)).child(text.into())
    }
}

fn label_row(label: &'static str, count: usize, danger: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(label))
        .child(chip(count.to_string(), danger))
}

fn fingerprint(id: String, key_id: &str, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let value = key_id.to_string();
    div()
        .id(gpui::SharedString::from(id))
        .tooltip(ui::tip(tr(us::CLICK_TO_COPY)))
        .cursor_pointer()
        .font_family(t::font_mono())
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::MUTED))
        .child(us::fingerprint(key_id))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                let mut st = this.shared.lock().expect("ui state");
                crate::toasts::push(&mut st, crate::toasts::line("fingerprint-copied", tr(us::FINGERPRINT_COPIED), crate::toasts::Tone::Good, crate::now_ms()));
                cx.notify();
            }),
        )
}

fn blocked_row(i: usize, entry: &gryt_core::server_pins::BlockedServer, first_seen: Option<i64>, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::server_pins::BlockReason;
    let e = entry.clone();
    let mut fingerprints = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().flex().flex_col().gap_1().child(muted_xs(us::expected(first_seen.map(date).as_deref()))).child(fingerprint(format!("blocked-expected-{i}"), &entry.expected_key_id, cx)));
    fingerprints = match &entry.key_id {
        Some(k) => fingerprints.child(div().flex().flex_col().gap_1().child(muted_xs(tr(us::GOT_INSTEAD))).child(fingerprint(format!("blocked-got-{i}"), k, cx))),
        None => fingerprints.child(muted_xs(tr(us::NO_IDENTITY_OFFERED))),
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded(px(t::radius_sm()))
        .bg(rgba((t::DANGER_9 << 8) | 0x0d))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icons::icon(icons::WARNING_FILL, 18.0, t::DANGER_11))
                .child(div().flex_1().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(entry.host.clone()))
                .child(chip(us::blocked_on(&date(entry.blocked_at)), true)),
        )
        .child(muted_xs(if entry.reason == BlockReason::KeyMismatch { tr(us::KEY_MISMATCH_TEXT) } else { tr(us::PROOF_WITHDRAWN_TEXT) }))
        .child(fingerprints)
        .child(crate::pairing::alert(crate::pairing::Severity::Info, if entry.key_id.is_some() { tr(us::REBUILT_ALERT) } else { tr(us::DOWNGRADED_ALERT) }))
        .child(div().flex().child(ui::button(gpui::SharedString::from(format!("unblock-{i}")), ui::Tone::Danger, ui::Size::XSmall).child(tr(us::UNBLOCK)).on_release(
            cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").identity_confirm = Some(IdentityConfirm::Unblock(e.clone()));
                cx.notify();
            }),
        )))
        .into_any_element()
}

fn known_row(i: usize, pin: &gryt_core::server_pins::ServerPin, cx: &mut Context<Client>) -> AnyElement {
    let (key_id, host) = (pin.key_id.clone(), pin.last_host.clone());
    div()
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(px(t::radius_sm()))
        .bg(rgba(NEUTRAL_A2))
        .child(div().flex().flex_none().items_center().justify_center().size(px(36.0)).rounded(px(t::radius_sm())).bg(rgba(t::ACCENT_A3)).child(icons::icon(icons::SHIELD_CHECK_FILL, 18.0, t::ACCENT_11)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w(px(0.0))
                .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(pin.last_host.clone()))
                .child(muted_xs(us::trusted_since(&date(pin.first_seen_at))))
                .child(fingerprint(format!("known-{i}"), &pin.key_id, cx)),
        )
        .child(
            ui::icon_button(gpui::SharedString::from(format!("forget-{i}")), ui::Tone::Danger, ui::Size::XSmall)
                .aria_label(tr(us::FORGET_SERVER))
                .tooltip(ui::tip(tr(us::FORGET_SERVER)))
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::DANGER_11))
                .on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").identity_confirm = Some(IdentityConfirm::Forget { key_id: key_id.clone(), host: host.clone() });
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn server_identities(cx: &mut Context<Client>) -> AnyElement {
    let pins = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).clone();
    let known = pins.pins_by_last_seen();
    let blocked = pins.blocked_by_date();
    let mut body = div().flex().flex_col().gap_3().child(muted_xs(tr(us::IDENTITIES_TEXT)));
    if !blocked.is_empty() {
        let mut list = div().flex().flex_col().gap_2().child(label_row(tr(us::BLOCKED), blocked.len(), true));
        for (i, entry) in blocked.iter().enumerate() {
            let first_seen = pins.pin(&entry.expected_key_id).map(|p| p.first_seen_at);
            list = list.child(blocked_row(i, entry, first_seen, cx));
        }
        body = body.child(list);
    }
    body = body.child(label_row(tr(us::KNOWN_SERVERS), known.len(), false));
    if known.is_empty() {
        body = body.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .py_8()
                .rounded(px(t::radius_sm()))
                .border_1()
                .border_dashed()
                .border_color(rgba(NEUTRAL_A6))
                .child(icons::icon(icons::HARD_DRIVES_FILL, 32.0, t::MUTED))
                .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(us::NO_IDENTITIES))),
        );
    }
    for (i, pin) in known.iter().enumerate() {
        body = body.child(known_row(i, pin, cx));
    }
    container().child(heading(us::IDENTITIES_TITLE)).child(body).into_any_element()
}

pub fn resolve_identity_confirm(st: &mut Shared) {
    let Some(which) = st.identity_confirm.take() else { return };
    let pins = crate::pins_store::shared();
    let mut pins = pins.lock().unwrap_or_else(|e| e.into_inner());
    let toast = match &which {
        IdentityConfirm::Unblock(e) => {
            pins.unblock_and_retire(e);
            us::unblocked(&e.host)
        }
        IdentityConfirm::Forget { key_id, .. } => {
            pins.forget_pin(key_id);
            tr(us::SERVER_FORGOTTEN).to_string()
        }
    };
    crate::pins_store::save(&pins);
    crate::toasts::push(st, crate::toasts::line("server-identity-change", toast, crate::toasts::Tone::Good, crate::now_ms()));
}

pub fn identity_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let which = view.identity_confirm.clone()?;
    let (title, text, label) = match &which {
        IdentityConfirm::Unblock(e) => (us::unblock_title(&e.host), tr(us::UNBLOCK_TEXT), tr(us::UNBLOCK)),
        IdentityConfirm::Forget { host, .. } => (us::forget_title(host), tr(us::FORGET_SERVER_TEXT), tr(us::FORGET)),
    };
    let on_confirm = cx.listener(move |this, _, _, cx| {
        resolve_identity_confirm(&mut this.shared.lock().expect("ui state"));
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").identity_confirm = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("identity-confirm", title, label, Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(text).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

static REVEALED: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

fn revealable(id: &'static str, value: String, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let shown = REVEALED.lock().unwrap().contains(&id);
    let text = if shown { value } else { "\u{2022}".repeat(value.chars().count().clamp(8, 24)) };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .child(div().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text))
        .children((!shown).then(|| div().opacity(0.5).child(icons::icon(icons::EYE_FILL, 13.0, t::MUTED))))
        .on_release(cx.listener(move |_, _, _, cx| {
            let mut r = REVEALED.lock().unwrap();
            if let Some(at) = r.iter().position(|x| *x == id) {
                r.remove(at);
            } else {
                r.push(id);
            }
            cx.notify();
        }))
}

fn save_auth(c: &mut Client, cx: &mut Context<Client>) {
    let issuer = c.auth_issuer_input.read(cx).text().trim().trim_end_matches('/').to_string();
    let identity = c.auth_identity_input.read(cx).text().trim().trim_end_matches('/').to_string();
    let say = |c: &mut Client, text: &str, tone| {
        let mut st = c.shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("auth-server", text, tone, crate::now_ms()));
    };
    if !issuer.is_empty() && identity.is_empty() {
        return say(c, tr("Set the identity service too. Your auth server needs the one that signs for it, or signing in is rejected."), crate::toasts::Tone::Bad);
    }
    for (key, value) in [(crate::account::CUSTOM_AUTH_KEY, &issuer), (crate::account::CUSTOM_IDENTITY_KEY, &identity)] {
        if value.is_empty() {
            crate::local_store::remove_item(key);
        } else {
            crate::local_store::set_item(key, value.clone());
        }
    }
    let text = if issuer.is_empty() { tr("Back to the Gryt auth server.") } else { tr("Using your own auth server. Sign in to check it works.") };
    say(c, text, crate::toasts::Tone::Good);
}

fn auth_server(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !crate::debug_overlay::SHOW_ADVANCED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let typed = c.auth_issuer_input.read(cx).text().trim().trim_end_matches('/').to_string();
    let custom = crate::local_store::get_item(crate::account::CUSTOM_AUTH_KEY).is_some() || crate::local_store::get_item(crate::account::CUSTOM_IDENTITY_KEY).is_some();
    let field = |f: &gpui::Entity<crate::composer::Composer>| div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(f.clone());
    let back = custom.then(|| {
        ui::button("auth-back", ui::Tone::Primary, ui::Size::Small).child(tr("Back to Gryt")).on_release(cx.listener(|this, _, window, cx| {
            for f in [this.auth_issuer_input.clone(), this.auth_identity_input.clone()] {
                f.update(cx, |f, cx| f.set_text(String::new(), window, cx));
            }
            save_auth(this, cx);
            cx.notify();
        }))
    });
    Some(
        div()
            .id("auth-server")
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("Auth server")))
            .child(div().text_size(px(t::TEXT_XS)).child(tr("Where accounts come from. Leave this alone unless you run your own Keycloak \u{2014} the address of its realm, not the server root.")))
            .child(field(&c.auth_issuer_input))
            .child(div().text_size(px(t::TEXT_XS)).child(tr("And the identity service that signs certificates for it. It is a separate service, so it cannot be worked out from the address above.")))
            .child(field(&c.auth_identity_input))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(ui::button("auth-use", ui::Tone::Primary, ui::Size::Small).child(tr("Use these")).on_release(cx.listener(|this, _, _, cx| {
                        save_auth(this, cx);
                        cx.notify();
                    })))
                    .children(back),
            )
            .children((!typed.is_empty() && typed != gryt_core::oidc::DEFAULT_ISSUER).then(|| div().text_size(px(t::TEXT_XS)).child(tr("A server also has to trust certificates from your identity service, or it will refuse the join."))))
            .into_any_element(),
    )
}

fn signed_in(profile: crate::account::Profile, advanced: Option<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    let crate::account::Profile { sub, email, created_at } = profile;
    let chip = div()
        .flex_none()
        .px_3()
        .py_1()
        .rounded_full()
        .border_1()
        .border_color(rgb(t::SUCCESS_6))
        .bg(rgb(t::SUCCESS_3))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::SUCCESS_11))
        .child(tr("Gryt account"));
    let row = |label: &'static str, value: AnyElement| div().flex().flex_col().gap(px(2.0)).child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(label)).child(value);
    let action = |id: &'static str, label: &'static str, kc: &'static str, tone: ui::Tone, cx: &mut Context<Client>| {
        ui::button(id, tone, ui::Size::Small).child(label).on_release(cx.listener(move |this, _, _, cx| {
            crate::account::start(this.shared.clone(), crate::account::Flow::Action(kc), cx);
            cx.notify();
        }))
    };
    let manage = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("Manage your account")))
        .child(div().text_size(px(t::TEXT_XS)).child(tr("These open auth.gryt.chat and bring you back when you are done.")))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(action("account-password", tr("Change password"), "UPDATE_PASSWORD", ui::Tone::Primary, cx))
                .child(action("account-email", tr("Change email"), "UPDATE_EMAIL", ui::Tone::Primary, cx))
                .child(action("account-recovery-codes", tr("Recovery codes"), "CONFIGURE_RECOVERY_AUTHN_CODES", ui::Tone::Primary, cx)),
        );
    let delete = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("Delete your account")))
        .child(div().text_size(px(t::TEXT_XS)).child(tr("Permanent, and it cannot be undone. It removes your Gryt account. Messages you sent live on the servers that received them, and deleting this does not reach them.")))
        .child(action("account-delete", tr("Delete account"), "delete_account", ui::Tone::Danger, cx).self_start());
    let sign_out = ui::button("account-sign-out", ui::Tone::Primary, ui::Size::Small)
        .self_start()
        .gap(px(6.0))
        .child(icons::icon(icons::SIGN_OUT_FILL, 16.0, t::ON_ACCENT))
        .child(tr("Sign out"))
        .on_release(cx.listener(|this, _, _, cx| {
            crate::account::sign_out(this.shared.clone());
            cx.notify();
        }));
    container()
        .child(heading(us::ACCOUNT_TITLE))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex().items_center().gap_2().child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("Signed in"))).child(chip))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .children(email.map(|e| row(tr("Email"), revealable("account-email", e, cx).into_any_element())))
                        .child(row(tr("Gryt ID"), revealable("account-id", sub, cx).into_any_element()))
                        .children(created_at.map(|at| row(tr("Registered"), div().text_size(px(t::TEXT_SM)).child(gryt_core::oidc::registered(at)).into_any_element()))),
                )
                .child(div().text_size(px(t::TEXT_XS)).child(tr("Servers you joined before signing in came with you \u{2014} your roles and anything you own moved to this account the next time you connected.")))
                .child(manage)
                .child(sign_out)
                .child(delete),
        )
        .children(advanced)
        .into_any_element()
}

fn account(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let advanced = auth_server(c, cx);
    if let Some(profile) = crate::account::profile() {
        return signed_in(profile, advanced, cx);
    }
    let custom = crate::account::issuer() != gryt_core::oidc::DEFAULT_ISSUER;
    let chip = div()
        .flex_none()
        .px_3()
        .py_1()
        .rounded_full()
        .border_1()
        .border_color(rgb(t::WARNING_6))
        .bg(rgb(t::WARNING_3))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::WARNING_11))
        .child(ui::lift(tr(us::NO_ACCOUNT_CHIP)));
    let status = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(tr(us::NOT_SIGNED_IN))))
                .child(chip),
        )
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(tr(us::NO_ACCOUNT_TEXT))));
    let note = crate::pairing::alert(
        crate::pairing::Severity::Info,
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(div().flex_none().mt(px(2.0)).child(icons::icon(icons::INFO_FILL, 15.0, t::SECONDARY_11)))
            .child(div().flex_1().min_w(px(0.0)).child(ui::lift(tr(us::SIGN_IN_KEEPS)))),
    );
    let sign_in = ui::button("account-sign-in", ui::Tone::Primary, ui::Size::Small)
        .self_start()
        .relative()
        .child(crate::tour::anchor("account-signin"))
        .child(ui::lift(if crate::account::busy() { tr("Waiting for sign in\u{2026}") } else if custom { tr("Sign in with your own auth") } else { tr(us::SIGN_IN) }))
        .on_release(cx.listener(|this, _, _, cx| {
            crate::account::sign_in(this.shared.clone(), false, cx);
            cx.notify();
        }));
    let phone = crate::pairing::scan_to_sign_in(c, cx);
    container()
        .child(heading(us::ACCOUNT_TITLE))
        .child(div().flex().flex_col().gap_3().child(status).child(note).child(sign_in).child(phone))
        .children(advanced)
        .into_any_element()
}

fn message_history(view: &Shared, cx: &mut Context<Client>) -> gpui::Div {
    use gryt_core::mls_notice as mn;
    let line = |text: &'static str| div().text_size(px(t::TEXT_SM)).child(text);
    let body = if view.dm_archive_failed {
        let retry = ui::button("history-retry", ui::Tone::Neutral, ui::Size::XSmall).child(tr("Try again")).on_release(
            cx.listener(|this, _, _, _| {
                if let Some(mls) = this.shared.lock().expect("ui state").mls.clone() {
                    let _ = mls.send(crate::mls_desktop::Job::RetryArchive);
                }
            }),
        );
        let clear = ui::button("history-clear", ui::Tone::Danger, ui::Size::XSmall).child(tr(mn::CLEAR_LOCAL_HISTORY)).on_release(
            cx.listener(|this, _, _, cx| {
                this.shared.lock().expect("ui state").clear_history_confirm = true;
                cx.notify();
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_size(px(t::TEXT_SM)).child(tr(mn::LOCAL_HISTORY_PROBLEM)))
            .child(div().flex().flex_wrap().gap_2().child(retry).child(clear))
    } else {
        div().child(line(if view.mls.is_some() { tr(us::HISTORY_KEPT) } else { tr(us::HISTORY_OPENING) }))
    };
    group(us::HISTORY_TITLE, tr(us::HISTORY_TEXT)).child(body)
}

fn security(view: &Shared, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    container()
        .child(heading(us::SECURITY_TITLE))
        .children(crate::account::stored().is_none().then(|| crate::recovery_key::section(c, cx)))
        .children(crate::passkeys::section(c, cx))
        .children(crate::account::stored().is_some().then(|| {
            group(msg("Legacy message backup").english(), msg("Check whether your account still reports an older password-protected message key. This check leaves the backup untouched.").english())
                .child(ui::button("legacy-check", ui::Tone::Neutral, ui::Size::Small).child(tr("Check backup status"))
                    .on_release(cx.listener(|this, _, _, _| crate::account::check_legacy_copy(this.shared.clone()))))
        }))
        .child(message_history(view, cx))
        .into_any_element()
}

fn page(view: &Shared, c: &Client, active: &str, page: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    match (active, page) {
        ("chat-notifications", Some("chat")) => return chat(view, cx),
        ("appearance", Some("theme")) => return crate::appearance::page(cx),
        ("appearance", Some("display")) => return crate::display::page(cx),
        ("appearance", Some("messages")) => return crate::message_style::page(cx),
        ("developer", _) => return crate::developer::page(cx),
        ("profile", Some("profile") | None) => return crate::profile::page(c, cx),
        ("profile", Some("card")) => return crate::card_page::page(c, cx),
        ("sound-video", Some("audio")) => return crate::audio_settings::page(c, cx),
        ("sound-video", Some("voice")) => return crate::tile_picker::page(c, group, cx),
        ("sound-video", Some("screen")) => return crate::screen_share_settings::page(cx),
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        ("sound-video", Some("camera")) => return crate::camera_settings::page(cx),
        ("chat-notifications", Some("notifications")) => return crate::notify_prefs::page(view, group, cx),
        ("account", Some("privacy")) => return privacy(view, c, cx),
        ("account", Some("security")) => return security(view, c, cx),
        ("account", Some("account")) => return account(c, cx),
        ("extensions", _) => return crate::addons_page::page(cx),
        ("support", _) => return support(cx),
        ("about", Some("about")) => return about(cx),
        ("behaviour", Some("advanced")) => return crate::debug_overlay::advanced_page(c, cx),
        ("behaviour", Some("hotkeys")) => return hotkey_page(c.push_to_talk_now(), cx),
        ("behaviour", Some("desktop")) => return desktop(cx),
        ("devices", _) => return your_devices(c, cx),
        ("servers", Some("identities")) => return server_identities(cx),
        ("servers", Some("adding-servers")) => {
            let on = !crate::add_server::OFFICIAL_HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
            return container()
                .child(heading(gryt_core::add_server::PREFS_TITLE))
                .child(group(gryt_core::add_server::PREFS_GROUP, tr(gryt_core::add_server::PREFS_TEXT)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_size(px(t::TEXT_SM))
                        .child(ui::switch("offer-official", on).on_release(
                            cx.listener(move |_, _, _, cx| {
                                crate::prefs::set(&crate::add_server::OFFICIAL_HIDDEN, on);
                                cx.notify();
                            }),
                        ))
                        .child(tr(gryt_core::add_server::PREFS_SWITCH)),
                ))
                .into_any_element()
        }
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        ("about", Some("updates")) => return crate::updates_page::page(cx),
        ("servers", Some("my-servers")) if crate::embedded_server::available() => return crate::my_servers::page(c, cx),
        ("servers", Some("my-servers")) => {
            return container()
                .child(heading(us::MY_SERVERS_TITLE))
                .child(div().text_size(px(t::TEXT_SM)).child(tr(us::NO_BUNDLED_SERVER)))
                .into_any_element()
        }
        _ => {}
    }
    let d = us::DESTINATIONS.iter().find(|d| d.value == active);
    let label = d
        .and_then(|d| page.and_then(|p| d.pages.iter().find(|x| x.value == p)).map(|p| p.label).or(Some(d.label)))
        .map_or("", tr);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(label))
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(format!("{label} is its own row in PORT.md, not ported yet.")))
        .into_any_element()
}

pub fn search_field(search: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> gpui::Div {
    let searching = !search.read(cx).text().trim().is_empty();
    div().relative().child(search.clone()).children(searching.then(|| {
        ui::icon_button("settings-clear", ui::Tone::Ghost, ui::Size::Small)
            .aria_label(tr("Clear search"))
            .absolute()
            .top(px(4.0))
            .right_2()
            .child(icons::icon(icons::X_REGULAR, 14.0, t::MUTED))
            .on_release(cx.listener(|this, _, window, cx| {
                this.shared.lock().expect("ui state").user_settings_picked = None;
                this.clear_settings_search(window, cx);
                cx.notify();
            }))
    }))
}

fn content(view: &Shared, c: &Client, active: &str, active_page: Option<&str>, footer: bool, cx: &mut Context<Client>) -> gpui::Div {
    let scroll = &c.settings_page_scroll;
    let room = if ui::overflows(scroll) { ui::SCROLLBAR } else { 0.0 };
    let page = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(div().id("settings-page").flex_1().min_h_0().pr(px(room)).overflow_y_scroll().track_scroll(scroll).child(page(view, c, active, active_page, cx)))
        .children(ui::scrollbar("settings-page-bar", scroll));
    div().flex().flex_col().flex_1().min_w_0().min_h_0().gap_3().child(page).children((active == "profile" && footer).then(|| crate::profile::footer(c, cx)))
}

// In a phone-sized window a page of the settings slides in over whatever it was opened from.
pub fn phone_page(view: &Shared, c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    thread_local!(static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    const NAME: &str = "user-settings";
    let p = crate::pages::slide(NAME, view.user_settings.is_some());
    if p <= 0.0 {
        forget_key_view();
        LAST.set(String::new());
        return None;
    }
    if let Some(tab) = &view.user_settings {
        if LAST.replace(tab.clone()) != *tab {
            c.settings_page_scroll.set_offset(gpui::Point::default());
        }
        crate::confirm_dialog::escape_closes(cx, crate::profile::ask_close);
    }
    let (active, active_page) = us::resolve(&LAST.with_borrow(String::clone));
    if active != "devices" {
        forget_key_view();
    }
    follow_jump(&c.settings_page_scroll);
    let d = us::DESTINATIONS.iter().find(|d| d.value == active)?;
    let label = active_page.and_then(|v| d.pages.iter().find(|p| p.value == v)).map_or(d.label, |p| p.label);
    HEADED.set(true);
    let body = content(view, c, active, active_page, true, cx);
    HEADED.set(false);
    let page = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(rgb(t::BG))
        .text_color(rgb(t::TEXT))
        .child(crate::pages::header("settings-back", label, crate::profile::ask_close, cx))
        .child(body.px_4().pt_3().pb_4())
        .into_any_element();
    Some(crate::pages::cover(NAME, p, page, crate::profile::ask_close, cx))
}

pub fn dialog(view: &Shared, c: &Client, search: &Entity<crate::composer::Composer>, window_h: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.user_settings.as_deref().map(|t| us::resolve(t).0) != Some("devices") {
        forget_key_view();
    }
    let tab = view.user_settings.as_ref()?;
    let (active, active_page) = us::resolve(tab);
    crate::confirm_dialog::escape_closes(cx, crate::profile::ask_close);
    let query = search.read(cx).text().to_string();
    let searching = !query.trim().is_empty();
    let close = ui::icon_button("settings-x", ui::Tone::Ghost, ui::Size::Medium)
        .aria_label(tr("Close"))
        .absolute()
        .top_2()
        .right_2()
        .child(icons::icon(icons::X_REGULAR, 16.0, t::TEXT))
        .child(crate::tour::anchor("settings-close"))
        .on_release(cx.listener(|this, _, window, cx| {
            crate::profile::ask_close(this, window, cx);
            cx.notify();
        }));
    let field = search_field(search, cx);
    let fits = gryt_core::narrow_layout::has_room_for_settings_rail(view.window_width(), gryt_core::narrow_layout::USER_SETTINGS_CHROME);
    let mut rail = div().flex().flex_col().min_h_0().gap_2().child(field);
    rail = if fits { rail.flex_none().w(px(RAIL)) } else { rail.flex_1() };
    let bar_room = |h: &gpui::ScrollHandle| if ui::overflows(h) { ui::SCROLLBAR } else { 0.0 };
    let (rail_scroll, page_scroll) = (&c.settings_rail_scroll, &c.settings_page_scroll);
    follow_jump(page_scroll);
    {
        rail = rail.child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("settings-rail")
                        .flex_1()
                        .min_h_0()
                        .pr(px(bar_room(rail_scroll)))
                        .overflow_y_scroll()
                        .track_scroll(rail_scroll)
                        .child(if searching { results(&query, view.user_settings_picked, cx) } else { rail_list(active, active_page, cx) }),
                )
                .children(ui::scrollbar("settings-rail-bar", rail_scroll)),
        );
        if !searching {
            rail = rail.child(pinned(active, cx));
        }
    }
    let content = content(view, c, active, active_page, !searching, cx);
    let body = if fits {
        div().flex().flex_1().min_h_0().min_w_0().gap_4().child(rail).child(content).into_any_element()
    } else {
        crate::settings_drawer::layer(view.settings_drawer_open, content.into_any_element(), rail.into_any_element(), 960.0f32.min(view.window_width() as f32) - 40.0, cx)
    };
    let head = if fits { title(tr(us::TITLE)).into_any_element() } else { crate::settings_drawer::header(title(tr(us::TITLE)), us::picker_label(active, active_page), cx) };
    let popup = div()
        .relative()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(960.0))
        .max_w_full()
        .h(px(700.0f32.min(window_h - 48.0)))
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(crate::ui::sheet)
        .text_color(rgb(t::TEXT))
        .child(close)
        .child(head)
        .child(body);
    Some(crate::ui::scrim("user-settings").child(popup).into_any_element())
}

const LAST_KEY: &str = "settings.last";

// The page settings were closed on, or the profile the first time.
pub fn last() -> String {
    crate::local_store::get_item(LAST_KEY).unwrap_or_else(|| "profile".into())
}

pub fn close(this: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    {
        let mut st = this.shared.lock().expect("ui state");
        if let Some(page) = st.user_settings.take() {
            crate::local_store::set_item(LAST_KEY, page);
        }
        st.settings_drawer_open = false;
    }
    this.clear_settings_search(window, cx);
}
