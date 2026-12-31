use gryt_core::trf;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::lang::tr;
use gryt_core::server_settings as ss;

use crate::{icons, theme as t, ui, Client, Shared};

const RAIL: f32 = 200.0;

fn glyph(value: &str) -> &'static str {
    match value {
        "overview" => icons::HOUSE_FILL,
        "settings" => icons::GEAR_FILL,
        "members" => icons::USERS_THREE_FILL,
        "invites" => icons::LINK_FILL,
        "roles" => icons::SHIELD_CHECK_FILL,
        "emoji" => icons::SMILEY_WINK_FILL,
        "moderation" => icons::FLAG_FILL,
        "integrations" => icons::ROBOT_FILL,
        _ => icons::HARD_DRIVES_FILL,
    }
}

fn content(c: &Client, view: &Shared, open: Option<(ss::Tab, ss::Page)>, emoji: &crate::emoji_upload::Fields<'_>, overview: &crate::server_overview::Fields, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> gpui::Div {
    let page = page(c, view, open, emoji, overview, scroll, cx);
    let page = div().relative().flex().flex_col().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(page).children(crate::ui::scrollbar("server-settings-page-bar", scroll));
    let footer = (open.is_some_and(|(_, p)| p.shows.starts_with("settings-")) && holds(view, gryt_core::server_overview::NEEDS)).then(|| crate::server_details::footer(view, overview, cx));
    let roles_footer = open.is_some_and(|(_, p)| p.shows == "role-editor").then(|| crate::server_details::roles_footer(view, overview, cx));
    div().flex().flex_col().gap_3().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(page).children(footer).children(roles_footer)
}

const PAGE: &str = "server-settings";
const SUB: &str = "server-settings-sub";

fn to_list(c: &mut Client) {
    c.shared.lock().expect("ui state").server_settings_tab.clear();
}

// In a phone-sized window the settings are a page with a list, and each part slides in over it.
pub fn phone_page(c: &Client, view: &Shared, emoji: &crate::emoji_upload::Fields<'_>, overview: &crate::server_overview::Fields, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    thread_local!(static SHOWN: crate::chat_motion::Ghost<Shared> = const { crate::chat_motion::Ghost::new() });
    thread_local!(static LAST: std::cell::RefCell<(String, String)> = Default::default());
    let live = view.server_settings_open;
    let p = crate::pages::slide(PAGE, live);
    let view = &SHOWN.with(|g| g.hold(live.then(|| view.clone()), p)).filter(|_| p > 0.0)?;
    let inside = !view.server_settings_tab.is_empty();
    let q = crate::pages::slide(SUB, inside);
    if inside {
        let at = (view.server_settings_tab.clone(), view.server_settings_page.clone());
        if LAST.replace(at.clone()) != at {
            scroll.set_offset(gpui::Point::default());
        }
    }
    if live {
        crate::confirm_dialog::escape_closes(cx, move |c, _, cx| if inside { to_list(c) } else { c.ask_close_server_settings(cx) });
    }
    let has = |p: &str| holds(view, p);
    let hosted = view.cloud_usage.is_some() || crate::embedded_server::hosted_at(&view.host).is_some();
    let tabs = ss::visible(view.permissions_known, &has, hosted);
    let sheet = || div().flex().flex_col().flex_1().min_w(px(0.0)).h_full().bg(rgb(t::BG)).text_color(rgb(t::TEXT));
    let list = |cx: &mut Context<Client>| {
        let may = ss::can_manage(view.permissions_known, has, hosted);
        let none = (!may).then(|| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(ss::NO_PERMISSIONS)));
        let rows = div().id("server-settings-list").size_full().flex().flex_col().gap_5().px_4().pt_3().pb_6().overflow_y_scroll().children(none).children(may.then(|| groups(view, &tabs, cx)).unwrap_or_default()).child(versions(view, cx));
        let back = |c: &mut Client, _: &mut gpui::Window, cx: &mut Context<Client>| c.ask_close_server_settings(cx);
        sheet().child(crate::pages::header("server-settings-back", tr(ss::TITLE), back, cx)).child(ui::with_bar("server-settings-list-bar", rows).flex_1()).into_any_element()
    };
    let part = |cx: &mut Context<Client>| {
        let (tab, page) = LAST.with_borrow(Clone::clone);
        let open = ss::settle(&tabs, &tab, &page, view.permissions_known, &has);
        let label = open.map_or(tr(ss::TITLE), |(_, p)| tr(p.label));
        sheet().child(crate::pages::header("server-settings-sub-back", label, |c, _, _| to_list(c), cx)).child(content(c, view, open, emoji, overview, scroll, cx).pr_4().pt_3().pb_4()).into_any_element()
    };
    let page = crate::pages::over(q, list, part, cx);
    Some(if inside {
        crate::pages::cover(SUB, p, page, |c, _, _| to_list(c), cx)
    } else {
        crate::pages::cover(PAGE, p, page, |c, _, cx| c.ask_close_server_settings(cx), cx)
    })
}

fn groups(view: &Shared, tabs: &[ss::Tab], cx: &mut Context<Client>) -> Vec<AnyElement> {
    let has = |p: &str| holds(view, p);
    let mut out = Vec::new();
    let mut alone = Vec::new();
    for tab in tabs {
        let pages = ss::pages(view.permissions_known, &has, tab);
        let mut row = |icon: &'static str, page: &ss::Page| {
            let (tab, page, label) = (tab.value, page.value, page.label);
            crate::you::row(format!("server-settings-{tab}-{page}"), icon, tr(label), move |c, _, cx| c.set_server_settings_tab(tab, page, cx), cx)
        };
        if let [only] = pages[..] {
            alone.push(row(glyph(tab.value), &only));
            continue;
        }
        let rows = pages.iter().map(|p| row(page_glyph(tab.value, p.value), p)).collect();
        out.push(crate::you::group(Some(tr(tab.label)), crate::phone_size::plate(rows)));
    }
    out.insert(0, crate::you::group(None, crate::phone_size::plate(alone)));
    out
}

fn page_glyph(tab: &str, page: &str) -> &'static str {
    match page {
        "uploads" => icons::CLOUD_ARROW_UP_FILL,
        "chat" => icons::CHATS_TEARDROP_FILL,
        "joining" => icons::SIGN_IN_FILL,
        "browser" => icons::GLOBE_BOLD,
        "waiting" => icons::CLOCK_FILL,
        "channels" => icons::LOCK_FILL,
        "bans" => icons::PROHIBIT_FILL,
        "audit" => icons::LIST_CHECKS_FILL,
        "webhooks" => icons::PLUGS_FILL,
        "discord" => icons::DISCORD_LOGO,
        _ => glyph(tab),
    }
}

pub fn dialog(
    c: &Client,
    view: &Shared,
    emoji: &crate::emoji_upload::Fields<'_>,
    overview: &crate::server_overview::Fields,
    scroll: &gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.server_settings_open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, _, cx| c.ask_close_server_settings(cx));
    let known = view.permissions_known;
    let has = |p: &str| holds(view, p);
    let hosted = view.cloud_usage.is_some() || crate::embedded_server::hosted_at(&view.host).is_some();

    let w = ss::width(view.window_width() as f32);
    let window_h = Some(view.real_height).filter(|h| *h > 0.0).unwrap_or(900.0);
    let h = ss::height(window_h).min(window_h - crate::titlebar::height() - 48.0);

    let drawer = !rail_fits(view.window_width());
    let title = div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(ss::TITLE));
    let tabs = ss::visible(known, &has, hosted);
    let open = ss::settle(&tabs, &view.server_settings_tab, &view.server_settings_page, known, &has);
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(w))
        .h(px(h))
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .map(crate::ui::sheet_dialog)
        .text_color(rgb(t::TEXT))
        .child(if drawer && ss::can_manage(known, has, hosted) {
            let here = open.map(|(t, p)| if p.label != t.label { format!("{} \u{203a} {}", tr(t.label), tr(p.label)) } else { tr(t.label).to_string() }).unwrap_or_default();
            crate::settings_drawer::header(title, &here, cx)
        } else {
            title.into_any_element()
        })
        .child(
            div()
                .id("server-settings-close")
                .absolute()
                .top(px(8.0))
                .right(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.0))
                .rounded(px(t::radius_control()))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                .on_release(
                    cx.listener(|this, _, _, cx| {
                        this.ask_close_server_settings(cx);
                        cx.notify();
                    }),
                ),
        );

    if !ss::can_manage(known, has, hosted) {
        card = card.child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(tr(ss::NO_PERMISSIONS)),
        );
    } else {
        let pages = open.map(|(tab, _)| ss::pages(known, &has, &tab)).unwrap_or_default();
        let rail = rail(view, &tabs, open, &pages, drawer, cx);
        let page = content(c, view, open, emoji, overview, scroll, cx).into_any_element();
        card = card.child(if drawer {
            crate::settings_drawer::layer(view.settings_drawer_open, page, rail, w - 2.0 * 20.0, cx)
        } else {
            div().flex().gap_4().flex_1().min_h(px(0.0)).min_w(px(0.0)).child(rail).child(page).into_any_element()
        });
    }

    Some(
        crate::ui::scrim("server-settings-backdrop")
            .child(card)
            .into_any_element(),
    )
}

fn rail(
    view: &Shared,
    tabs: &[ss::Tab],
    open: Option<(ss::Tab, ss::Page)>,
    pages: &[ss::Page],
    drawer: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let rail = div()
        .id("server-settings-rail")
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .when(drawer, |d| d.flex_1().min_h_0())
        .when(!drawer, |d| d.flex_none().min_w(px(RAIL)));
    let mut list = div().flex().flex_col().gap_1().p_1().rounded(px(t::radius_lg())).bg(rgb(t::NEUTRAL_3));
    let has = |p: &str| holds(view, p);

    for tab in tabs.iter().copied() {
        let active = open.is_some_and(|(o, _)| o.value == tab.value);
        let multi = ss::pages(view.permissions_known, &has, &tab).len() > 1;
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("tab-{}", tab.value)))
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(t::radius_md()))
                .px_3()
                .min_h(px(36.0))
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(if active { t::ON_ACCENT } else { t::MUTED }))
                .when(active, |d| d.bg(rgb(t::ACCENT_9)))
                .when(tab.value == "roles", |d| d.relative().child(crate::tour::anchor("server-settings-roles")))
                .when(!active, |d| d.hover(|d| d.text_color(rgb(t::TEXT))))
                .child(icons::icon(if tab.value == "hosting" && view.cloud_usage.is_some() { icons::CLOUD_FILL } else { glyph(tab.value) }, 16.0, if active { t::ON_ACCENT } else { t::MUTED }))
                .child(tr(tab.label))
                .on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.set_server_settings_tab(tab.value, "", cx);
                        this.shared.lock().expect("ui state").settings_drawer_open &= multi;
                        cx.notify();
                    }),
                ),
        );
        if active && pages.len() > 1 {
            list = list.child(div().flex().flex_col().gap(px(2.0)).mt(px(2.0)).mb_1().children(pages.iter().map(|page| {
                let on = open.is_some_and(|(_, p)| p.value == page.value);
                let value = page.value;
                div()
                    .id(gpui::SharedString::from(format!("page-{}-{}", tab.value, page.value)))
                    .ml(px(17.0))
                    .py(px(7.0))
                    .pl(px(17.0))
                    .pr(px(10.0))
                    .border_l_1()
                    .border_color(if on { rgb(t::ACCENT_9) } else { rgba(t::NEUTRAL_A4) })
                    .rounded_r(px(t::radius_md()))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .text_color(rgb(if on { t::ACCENT_11 } else { t::NEUTRAL_11 }))
                    .when(on, |d| d.bg(rgba(t::ACCENT_A3)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
                    .when(!on, |d| d.hover(|d| d.bg(rgba(t::NEUTRAL_A3))))
                    .child(tr(page.label))
                    .on_release(
                        cx.listener(move |this, _, _, cx| {
                            this.set_server_settings_tab(tab.value, value, cx);
                            this.shared.lock().expect("ui state").settings_drawer_open = false;
                            cx.notify();
                        }),
                    )
            })));
        }
    }

    rail.child(list).child(versions(view, cx)).into_any_element()
}

fn versions(view: &Shared, cx: &mut Context<Client>) -> gpui::Div {
    div().flex().flex_col().gap_1().px_4().py_3().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).children(version_lines(view, cx))
}

fn version_lines(view: &Shared, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let status = view.version_status.as_ref();
    let chip = |text: String| warning_chip(text).font_family(t::font_mono());
    let line = |label: String, version: Option<String>| div().flex().items_center().gap_2().child(div().child(label)).children(version.map(chip));
    let mut out = Vec::new();
    if let Some(version) = view.version.as_deref().filter(|v| !v.is_empty()) {
        let server = status.filter(|s| s.server.update_available).map(|s| gryt_core::whats_new::chip(&s.server.latest));
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().child(trf!("Server v{version}", version)))
            .when(view.version_checking, |d| d.child(ui::spinner("server-version-spinner", 16.0)));
        if let Some(chip) = server {
            row = row.child(
                div()
                    .id("server-version-chip")
                    .flex_none()
                    .cursor_pointer()
                    .child(warning_chip(chip).font_family(t::font_mono()))
                    .on_release(cx.listener(|this, _, _, cx| {
                        this.open_server_notes();
                        cx.notify();
                    })),
            );
        }
        out.push(row.into_any_element());
    }
    let other = |name: &str, c: &gryt_core::protocol::ComponentVersion| {
        let current = c.current.as_deref().map(|v| format!("v{v}")).unwrap_or_else(|| "\u{2014}".into());
        line(format!("{name} {current}"), c.update_available.then(|| gryt_core::whats_new::chip(&c.latest))).into_any_element()
    };
    if let Some(sfu) = status.and_then(|s| s.sfu.as_ref()) {
        out.push(other("SFU", sfu));
    }
    if let Some(worker) = status.and_then(|s| s.worker.as_ref()) {
        out.push(other(tr("Media worker"), worker));
    }
    out
}

pub(crate) fn warning_chip(text: String) -> gpui::Div {
    tone_chip(text, t::WARNING_6, t::WARNING_3, t::WARNING_11)
}

pub(crate) fn neutral_chip(text: String) -> gpui::Div {
    tone_chip(text, t::BORDER, t::SURFACE_RAISED, t::TEXT)
}

pub(crate) fn danger_chip(text: String) -> gpui::Div {
    tone_chip(text, t::DANGER_6, t::DANGER_3, t::DANGER_11)
}

fn tone_chip(text: String, border: u32, fill: u32, ink: u32) -> gpui::Div {
    div()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .text_color(rgb(ink))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .child(text)
}

fn page(
    c: &Client,
    view: &Shared,
    open: Option<(ss::Tab, ss::Page)>,
    emoji: &crate::emoji_upload::Fields<'_>,
    overview: &crate::server_overview::Fields,
    scroll: &gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> AnyElement {
    let known = view.permissions_known;
    crate::tour::follow(scroll);
    let mut page = div()
        .id("server-settings-page")
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .gap_3()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .pl_4()
        .pr(px(if crate::ui::overflows(scroll) { crate::ui::SCROLLBAR } else { 0.0 }))
        .overflow_y_scroll();

    if !known {
        page = page.child(
            div()
                .mb_3()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(tr(ss::LOADING_PERMISSIONS)),
        );
    }
    match open.map(|(_, p)| p.shows) {
        Some("home") => return page.child(crate::server_home::tab(view, cx)).into_any_element(),
        Some("storage") => return page.child(crate::cloud_usage::hosting(c, view, cx)).into_any_element(),
        Some("discord") => return page.child(crate::discord_bridge::tab(view, cx)).into_any_element(),
        Some(shows) if shows.starts_with("settings-") => {
            return page.child(crate::server_overview::tab(view, overview, &shows["settings-".len()..], cx)).into_any_element()
        }
        Some("roles") => {
            return page.child(crate::server_roles::tab(view, &overview.roles_query, cx)).into_any_element()
        }
        Some("role-editor") => {
            return page.child(crate::role_editor::tab(view, &overview.role_name, &overview.grid_query, &overview.role_auto, cx)).into_any_element()
        }
        Some("reports") => {
            return page.child(crate::reports::tab(view, cx)).into_any_element()
        }
        Some("permission-templates") => {
            return page.child(crate::templates::tab(view, &overview.tpl_name, cx)).into_any_element()
        }
        Some("invites") => {
            return page.child(crate::invites::tab(view, overview, cx)).into_any_element()
        }
        Some("browser-backgrounds") => return page.child(crate::browser_backgrounds::tab(view, cx)).into_any_element(),
        Some("emojis") => {
            return page.child(crate::emoji_upload::tab(view, emoji, cx)).into_any_element()
        }
        Some("webhooks") => {
            return page.child(crate::webhooks::tab(view, &overview.webhook_name, cx)).into_any_element()
        }
        Some("bots") => {
            return page.child(crate::bots::tab(view, &overview.bot_name, cx)).into_any_element()
        }
        Some("bans") => {
            return page.child(crate::moderation::bans(view, cx)).into_any_element()
        }
        Some("audit") => {
            return page.child(crate::moderation::audit(view, cx)).into_any_element()
        }
        Some("requests") => {
            return page.child(crate::moderation::requests(view, cx)).into_any_element()
        }
        _ => {}
    }
    page.children(open.map(|(tab, _)| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .flex_1()
            .gap_2()
            .child(icons::icon(glyph(tab.value), 24.0, t::NEUTRAL_10))
            .child(
                div()
                    .text_size(px(t::TEXT_SM))
                    .text_color(rgb(t::NEUTRAL_10))
                    .child(format!("{} is its own row.", tr(tab.label))),
            )
    }))
    .into_any_element()
}

fn holds(view: &Shared, p: &str) -> bool {
    view.permissions.iter().any(|held| held == p) || (p == ss::DISCORD_OWNER && view.role == "owner" && view.discord_bridge)
}

pub fn shown(view: &Shared) -> Option<&'static str> {
    let has = |p: &str| holds(view, p);
    let tabs = ss::visible(view.permissions_known, &has, view.cloud_usage.is_some() || crate::embedded_server::hosted_at(&view.host).is_some());
    ss::settle(&tabs, &view.server_settings_tab, &view.server_settings_page, view.permissions_known, &has).map(|(_, p)| p.shows)
}

pub fn page_width(view: &Shared) -> f32 {
    if view.tiny() {
        return view.window_width() as f32 - 2.0 * 16.0;
    }
    ss::width(view.window_width() as f32) - 2.0 * 20.0 - RAIL - 2.0 * 16.0
}

pub fn rail_fits(window_width: i64) -> bool {
    gryt_core::narrow_layout::has_room_for_settings_rail(
        window_width,
        gryt_core::narrow_layout::SERVER_SETTINGS_CHROME,
    )
}

#[allow(dead_code)]
pub fn open_button(cx: &mut Context<Client>) -> AnyElement {
    ui::button("open-server-settings", ui::Tone::Neutral, ui::Size::Small)
        .flex_none()
        .child(icons::icon(icons::GEAR_FILL, 14.0, t::TEXT))
        .on_release(
            cx.listener(|this, _, _, cx| {
                this.open_server_settings("overview", cx);
                cx.notify();
            }),
        )
        .into_any_element()
}
