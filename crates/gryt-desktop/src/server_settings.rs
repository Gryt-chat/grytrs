use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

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
    let title = div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(ss::TITLE);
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
        .map(crate::ui::sheet)
        .text_color(rgb(t::TEXT))
        .child(if drawer && ss::can_manage(known, has, hosted) {
            let here = open.map(|(t, p)| if p.label != t.label { format!("{} \u{203a} {}", t.label, p.label) } else { t.label.to_string() }).unwrap_or_default();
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
                .child(ss::NO_PERMISSIONS),
        );
    } else {
        let pages = open.map(|(tab, _)| ss::pages(known, &has, &tab)).unwrap_or_default();
        let rail = rail(view, &tabs, open, &pages, drawer, cx);
        let page = page(c, view, open, emoji, overview, scroll, cx);
        let page = div().relative().flex().flex_col().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(page).children(crate::ui::scrollbar("server-settings-page-bar", scroll));
        let footer = (open.is_some_and(|(_, p)| p.shows.starts_with("settings-")) && holds(view, gryt_core::server_overview::NEEDS)).then(|| crate::server_details::footer(view, overview, cx));
        let roles_footer = open.is_some_and(|(_, p)| p.shows == "role-editor").then(|| crate::server_details::roles_footer(view, overview, cx));
        let page = div().flex().flex_col().gap_3().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(page).children(footer).children(roles_footer).into_any_element();
        card = card.child(if drawer {
            crate::settings_drawer::layer(view.settings_drawer_open, page, rail, w - 2.0 * 20.0, cx)
        } else {
            div().flex().gap_4().flex_1().min_h(px(0.0)).min_w(px(0.0)).child(rail).child(page).into_any_element()
        });
    }

    Some(
        crate::ui::scrim_layer("server-settings-backdrop")
            .occlude()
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
                .child(tab.label)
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
                    .child(page.label)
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

    rail.child(list).child(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .py_3()
            .font_family(t::font_mono())
            .text_size(px(t::TEXT_XS))
            .line_height(px(16.0))
            .text_color(rgb(t::MUTED))
            .children(version_lines(view, cx)),
    )
    .into_any_element()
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
            .child(div().child(format!("Server v{version}")))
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
        out.push(other("Media worker", worker));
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
                .child(ss::LOADING_PERMISSIONS),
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
                    .child(format!("{} is its own row.", tab.label)),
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
