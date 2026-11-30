//! `ServerSettingsModal.tsx`: the shell its tabs live in.
//!
//! `min(1320px, 100vw - 4rem)` by `min(860px, 100vh - 4rem)`. Sized rather
//! than bounded: 1040x700 was chosen for a column of fields and then
//! inherited by the role editor, which is a table of every role against
//! every permission, so the widest thing in here decides the size.
//!
//! A 200px rail on the left, the open tab's pages listed under it, then the
//! version lines in the code font at `12px 16px`. The page takes the rest.
//!
//! `useRoomForSettingsRail` turns the rail into a drawer below a width
//! (`settings_drawer.rs`), which `narrow_layout.rs` already answers.
//!
//! Which tabs exist is `server_settings.rs` in Core. Every page inside them
//! is its own row; this draws the shell, the rail and an empty page.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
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
    view: &Shared,
    emoji: &crate::emoji_upload::Fields<'_>,
    overview: &crate::server_overview::Fields,
    scroll: &gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.server_settings_open {
        return None;
    }
    // `known = Array.isArray(list)`: whether the server sent a list at all,
    // which is not the same as sending an empty one.
    let known = view.permissions_known;
    let has = |p: &str| holds(view, p);
    // `hostedServerAt` isn't asked here, so Hosting shows for a Cloud plan or `manage_server`.
    let hosted = view.cloud_usage.is_some();

    let w = ss::width(view.window_width() as f32);
    // No height override, and the window is the one `restart.sh` opens.
    let h = ss::height(832.0);

    let drawer = !rail_fits(view.window_width());
    let title = div().text_size(px(18.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ss::TITLE);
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
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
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
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_server_settings();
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
        let page = page(view, known, open, emoji, overview, scroll, cx);
        card = card.child(if drawer {
            crate::settings_drawer::layer(view.settings_drawer_open, page, rail, w - 2.0 * 20.0, cx)
        } else {
            div().flex().gap_4().flex_1().min_h(px(0.0)).min_w(px(0.0)).child(rail).child(page).into_any_element()
        });
    }

    Some(
        div()
            .id("server-settings-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x06070ab8))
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
    let mut rail = div()
        .id("server-settings-rail")
        .flex()
        .flex_col()
        .gap_1()
        .overflow_y_scroll()
        .when(drawer, |d| d.flex_1().min_h_0())
        .when(!drawer, |d| d.flex_none().w(px(RAIL)));
    let has = |p: &str| holds(view, p);

    for tab in tabs.iter().copied() {
        let active = open.is_some_and(|(o, _)| o.value == tab.value);
        let multi = ss::pages(view.permissions_known, &has, &tab).len() > 1;
        rail = rail.child(
            div()
                .id(gpui::SharedString::from(format!("tab-{}", tab.value)))
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(t::radius_md()))
                .px_3()
                .py(px(6.0))
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(if active { t::TEXT } else { t::MUTED }))
                .when(active, |d| d.bg(rgb(t::NEUTRAL_3)))
                .hover(|d| d.text_color(rgb(t::TEXT)))
                .child(icons::icon(if tab.value == "hosting" && view.cloud_usage.is_some() { icons::CLOUD_FILL } else { glyph(tab.value) }, 16.0, if active { t::TEXT } else { t::MUTED }))
                .child(tab.label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.set_server_settings_tab(tab.value, "", cx);
                        this.shared.lock().expect("ui state").settings_drawer_open &= multi;
                        cx.notify();
                    }),
                ),
        );
        // As in user settings: the tab you're in lists its pages under it.
        if active && pages.len() > 1 {
            rail = rail.child(div().flex().flex_col().gap(px(2.0)).mt(px(2.0)).mb_1().children(pages.iter().map(|page| {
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
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.set_server_settings_tab(tab.value, value, cx);
                            this.shared.lock().expect("ui state").settings_drawer_open = false;
                            cx.notify();
                        }),
                    )
            })));
        }
    }

    // The version lines, in the code font under the rail.
    rail.child(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .py_3()
            .font_family(t::font_mono())
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .children(version_lines(view, cx)),
    )
    .into_any_element()
}

/// One set of lines for both layouts. A server without a media worker is a
/// normal deployment, so that line is absent rather than dashed — a
/// permanent "—" would read as something being broken.
fn version_lines(view: &Shared, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let status = view.version_status.as_ref();
    let line = |label: String, chip: Option<String>| div().flex().items_center().gap_2().child(div().opacity(0.5).child(label)).children(chip.map(warning_chip));
    let mut out = Vec::new();
    if let Some(version) = view.version.as_deref().filter(|v| !v.is_empty()) {
        let server = status.filter(|s| s.server.update_available).map(|s| gryt_core::whats_new::chip(&s.server.latest));
        let mut row = div().flex().items_center().gap_2().child(div().opacity(0.5).child(format!("Server v{version}")));
        if let Some(chip) = server {
            row = row.child(
                div()
                    .id("server-version-chip")
                    .cursor_pointer()
                    .child(warning_chip(chip))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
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

/// `Chip tone="warning"`: `px-3 py-1 text-xs font-medium` in the warning
/// steps, at `--gryt-radius-control`.
fn warning_chip(text: String) -> gpui::Div {
    div()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::WARNING_6))
        .bg(rgb(t::WARNING_3))
        .text_color(rgb(t::WARNING_11))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_size(px(t::TEXT_XS))
        .child(text)
}

fn page(
    view: &Shared,
    known: bool,
    open: Option<(ss::Tab, ss::Page)>,
    emoji: &crate::emoji_upload::Fields<'_>,
    overview: &crate::server_overview::Fields,
    scroll: &gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> AnyElement {
    let mut page = div()
        .id("server-settings-page")
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .gap_3()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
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
        Some("storage") => return page.child(crate::cloud_usage::hosting(view, cx)).into_any_element(),
        Some("discord") => return page.child(crate::discord_bridge::tab(view, cx)).into_any_element(),
        Some(shows) if shows.starts_with("settings-") => {
            return page.child(crate::server_overview::tab(view, overview, &shows["settings-".len()..], cx)).into_any_element()
        }
        Some("roles") => {
            return page.child(crate::server_roles::tab(view, cx)).into_any_element()
        }
        Some("role-editor") => {
            return page.child(crate::role_editor::tab(view, &overview.role_name, cx)).into_any_element()
        }
        Some("reports") => {
            return page.child(crate::reports::tab(view, cx)).into_any_element()
        }
        Some("permission-templates") => {
            return page.child(crate::templates::tab(view, cx)).into_any_element()
        }
        Some("invites") => {
            return page.child(crate::invites::tab(view, cx)).into_any_element()
        }
        Some("emojis") => {
            return page.child(crate::emoji_upload::tab(view, emoji, cx)).into_any_element()
        }
        Some("webhooks") => {
            return page.child(crate::webhooks::tab(view, cx)).into_any_element()
        }
        Some("bots") => {
            return page.child(crate::bots::tab(view, cx)).into_any_element()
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
    // Every other page is its own row. The shell says which one it would
    // draw rather than drawing a blank.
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

/// A permission this role holds, and `DISCORD_OWNER` for the owner where the bridge is offered.
fn holds(view: &Shared, p: &str) -> bool {
    view.permissions.iter().any(|held| held == p) || (p == ss::DISCORD_OWNER && view.role == "owner" && view.discord_bridge)
}

/// The page on screen, as the id this crate draws it under.
pub fn shown(view: &Shared) -> Option<&'static str> {
    let has = |p: &str| holds(view, p);
    let tabs = ss::visible(view.permissions_known, &has, view.cloud_usage.is_some());
    ss::settle(&tabs, &view.server_settings_tab, &view.server_settings_page, view.permissions_known, &has).map(|(_, p)| p.shows)
}

/// How wide the page beside the rail is: the dialog, less its padding, the
/// rail and the gap between them.
pub fn page_width(view: &Shared) -> f32 {
    ss::width(view.window_width() as f32) - 2.0 * 20.0 - RAIL - 16.0
}

/// The rail becomes a drawer below this width.
pub fn rail_fits(window_width: i64) -> bool {
    gryt_core::narrow_layout::has_room_for_settings_rail(
        window_width,
        gryt_core::narrow_layout::SERVER_SETTINGS_CHROME,
    )
}

/// The one button that opens it, for anywhere that wants one.
#[allow(dead_code)]
pub fn open_button(cx: &mut Context<Client>) -> AnyElement {
    ui::button("open-server-settings", ui::Tone::Neutral, ui::Size::Small)
        .flex_none()
        .child(icons::icon(icons::GEAR_FILL, 14.0, t::TEXT))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.open_server_settings("overview");
                cx.notify();
            }),
        )
        .into_any_element()
}
