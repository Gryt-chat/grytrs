//! The user settings dialog's shell from `settings.tsx`: the frame, the
//! search, the rail with its categories and pages, and the pinned Support
//! row. Each page is its own row in PORT.md, so the pane says which.

use crate::identity_prompts::{backdrop, title};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::user_settings::{self as us, Destination};

const NEUTRAL_A2: u32 = 0xbed4ff0d;
const NEUTRAL_A3: u32 = 0xcdcfff12;
const ACCENT_A3: u32 = 0x968aff24;
const RAIL: f32 = 220.0;
const NEUTRAL_A6: u32 = 0xb3c8ff29;
/// `--gryt-neutral-a8` over the surface. An icon takes a solid colour.
const NEUTRAL_A8_SOLID: u32 = 0x4e5565;

fn glyph(value: &str) -> &'static str {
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
    st.user_settings = Some(tab);
}

/// `.gryt-settings-nav`, as a category, an open category or an active row.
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
        .children(icon.map(|i| icons::icon(i, 16.0, ink)))
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            go(this, tab.clone());
            cx.notify();
        }))
        .into_any_element()
}

/// `.gryt-settings-subnav`: indented under its category's label, with the
/// rule down the left that says it's inside it.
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
        .child(page.label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            go(this, tab.clone());
            cx.notify();
        }))
        .into_any_element()
}

fn rail_list(active: &str, page: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let main: Vec<&Destination> = us::DESTINATIONS.iter().filter(|d| !d.pin_bottom).collect();
    let mut list = div().flex().flex_col().gap_1().min_h_full();
    for (i, d) in main.iter().enumerate() {
        if let Some(section) = d.section {
            if i == 0 || main[i - 1].section != Some(section) {
                list = list.child(
                    div()
                        .px_3()
                        .when(i > 0, |x| x.mt_3())
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(18.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::MUTED))
                        .child(section),
                );
            }
        }
        let here = d.value == active;
        let has_pages = !d.pages.is_empty();
        list = list.child(nav(format!("settings-{}", d.value), d.label, Some(glyph(d.value)), here && !has_pages, here && has_pages, cx, d.value.to_string()));
        // Only the category you're in opens, on `QUICK` for its 0.18s height and opacity.
        if has_pages {
            let pages = || div().flex().flex_col().gap_1().children(d.pages.iter().map(|p| subnav(d, p, page == Some(p.value), cx))).into_any_element();
            list = list.children(crate::reveal::reveal(&format!("settings-{}", d.value), here, gryt_core::spring::QUICK, false, 4.0, pages));
        }
    }
    list.into_any_element()
}

/// The pinned rows under the rail's scroll area (`PINNED_DESTINATIONS` in a `pt-3` column), so they
/// stay in view however far the list scrolls.
fn pinned(active: &str, cx: &mut Context<Client>) -> AnyElement {
    let mut list = div().flex().flex_col().flex_none().pt_3();
    for d in us::DESTINATIONS.iter().filter(|d| d.pin_bottom) {
        let here = d.value == active;
        let tab = d.value.to_string();
        // `.gryt-settings-nav-cta`: the rail's one accent row.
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
                .child(d.label)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    go(this, tab.clone());
                    cx.notify();
                })),
        );
    }
    list.into_any_element()
}

fn results(query: &str, picked: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let hits = us::search(query);
    if hits.is_empty() {
        return div().px(px(10.0)).py_2().text_color(rgb(t::MUTED)).child(us::NOTHING_MATCHES).into_any_element();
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
                .child(e.title)
                .child(div().text_color(rgb(t::MUTED)).child(e.section))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    st.user_settings = Some(tab.clone());
                    st.user_settings_picked = Some(id);
                    st.user_settings_picked_query = Some(query_now.clone());
                    cx.notify();
                }))
        }))
        .into_any_element()
}

/// `SettingsPicker`: the rail as one select, with each category's pages
/// under its name, for a window too narrow to keep the rail beside the page.
fn picker(active: &str, page: Option<&str>, open: bool, cx: &mut Context<Client>) -> AnyElement {
    let chosen = us::picker_value(active, page);
    let trigger = div()
        .id("settings-picker")
        .flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .min_h(px(36.0))
        .px_3()
        .rounded(px(t::radius_field()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(t::ACCENT_LIGHT)))
        .text_size(px(t::TEXT_SM))
        .child(div().flex().items_center().gap_2().child(icons::icon(glyph(active), 16.0, t::TEXT)).child(us::picker_label(active, page)))
        .child(icons::icon(icons::CARET_DOWN_FILL, 12.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            this.shared.lock().expect("ui state").user_settings_picker_open = !open;
            cx.notify();
        }));
    let mut wrap = div().relative().w_full().child(trigger);
    if open {
        let mut list = div()
            .id("settings-picker-popup")
            .absolute()
            .top_full()
            .left_0()
            .right_0()
            .mt_1()
            .flex()
            .flex_col()
            .max_h(px(384.0))
            .p_1()
            .overflow_y_scroll()
            .rounded(px(t::radius_popup()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg();
        for d in us::DESTINATIONS.iter() {
            if d.pages.is_empty() {
                list = list.child(picker_row(d.value.to_string(), d.label, glyph(d.value), chosen == d.value, cx));
                continue;
            }
            list = list.child(div().px_3().pt_2().pb_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(d.label));
            for p in d.pages {
                let value = format!("{}/{}", d.value, p.value);
                let on = chosen == value;
                list = list.child(picker_row(value, p.label, glyph(d.value), on, cx));
            }
        }
        wrap = wrap.child(gpui::deferred(list));
    }
    wrap.into_any_element()
}

fn picker_row(value: String, label: &'static str, icon: &'static str, on: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(gpui::SharedString::from(format!("picker-{value}")))
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .when(on, |d| d.bg(rgb(t::SURFACE_RAISED)))
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .text_size(px(t::TEXT_SM))
        .child(icons::icon(icon, 16.0, t::TEXT))
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            st.user_settings = Some(value.clone());
            st.user_settings_picker_open = false;
            cx.notify();
        }))
        .into_any_element()
}

/// `SettingsContainer`: a page's settings, 32px apart.
pub(crate) fn container() -> gpui::Div {
    div().flex().flex_col().gap_8().pb_4()
}

/// A page's own heading, `h2 text-lg`.
pub(crate) fn heading(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_LG)).line_height(px(28.0)).child(ui::lift(text))
}

/// A plain `h2`, which some pages use instead: 16px on a 24px line.
pub(crate) fn plain_heading(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).child(ui::lift(text))
}

/// `SettingGroup`: the title, the line under it, then the control. Gryt
/// passes advanced ones `color="cyan"` on a plain span, which does nothing.
pub(crate) fn group(title: impl Into<gpui::SharedString>, description: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(title.into())))
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(description.into())))
}

/// `ToggleSetting`: the group, then "Enable {title}" on the left and the
/// switch on the right.
pub(crate) fn toggle(id: &'static str, title: &'static str, description: &'static str, on: bool, flip: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> gpui::Div {
    toggle_with(id, title, description, on, None, flip, cx)
}

/// `ToggleSetting` with its `statusText`, the line under "Enable …".
pub(crate) fn toggle_with(id: &'static str, title: &'static str, description: &'static str, on: bool, status: Option<&'static str>, flip: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> gpui::Div {
    group(title, description).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .min_h(px(24.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(ui::lift(us::enable_label(title))))
                    .children(status.map(|s| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(s)))),
            )
            .child(ui::switch(id, on).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    flip(this, !on);
                    cx.notify();
                }),
            )),
    )
}

/// `DesktopSettings`: Open at login in a packaged app, then the tray switch while the tray is up.
fn desktop(cx: &mut Context<Client>) -> AnyElement {
    let mut page = container().child(plain_heading(us::DESKTOP_TITLE));
    if crate::login_item::supported() {
        page = page
            .child(toggle("open-at-login", us::OPEN_AT_LOGIN, us::OPEN_AT_LOGIN_TEXT, crate::login_item::enabled(), |_, on| crate::login_item::set(on), cx))
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)));
    }
    if crate::tray::running() {
        page = page.child(toggle("close-to-tray", us::CLOSE_TO_TRAY, us::CLOSE_TO_TRAY_TEXT, crate::tray::close_to_tray(), |_, on| crate::tray::set_config("closeToTray", on), cx));
    }
    page.into_any_element()
}

/// `ChatSettings`, with `SmileySettings` under the divider.
fn chat(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let trusted = crate::embeds::trusted_list();
    let mut page = container()
        .child(plain_heading(us::CHAT_TITLE))
        .child(toggle("blur-profanity", us::BLUR_PROFANITY, us::BLUR_PROFANITY_TEXT, crate::prefs::get(&crate::prefs::BLUR_PROFANITY), |_, on| {
            crate::prefs::set(&crate::prefs::BLUR_PROFANITY, on);
        }, cx))
        .child(toggle("auto-embeds", us::AUTO_EMBEDS, us::AUTO_EMBEDS_TEXT, crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS), |_, on| {
            crate::prefs::set(&crate::prefs::AUTO_LOAD_EMBEDS, on);
        }, cx));
    if !crate::prefs::get(&crate::prefs::AUTO_LOAD_EMBEDS) && !trusted.is_empty() {
        page = page.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(us::TRUSTED_SITES))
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
                        .child(host.clone())
                        .child(ui::button(gpui::SharedString::from(format!("forget-{host}")), ui::Tone::Ghost, ui::Size::XSmall).child(us::FORGET).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, _, cx| {
                                crate::embeds::forget(&forget);
                                cx.notify();
                            }),
                        ))
                }))),
        );
    }
    page.child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(crate::smiley_prefs::section(group, cx))
        .into_any_element()
}

/// `PrivacySettings`: the global rule for messages and for calls. Nobody for
/// messages pins calls to Nobody and greys the rest out.
fn privacy(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::contact_prefs::Rule;
    let global = view.contact_prefs.global;
    let row = |kind: &'static str, choices: [(&'static str, &'static str); 3], current: Rule, locked: bool, cx: &mut Context<Client>| {
        ui::toggle_group().children(choices.into_iter().map(move |(label, value)| {
            let rule = Rule::parse(value).unwrap_or(Rule::Everyone);
            let disabled = locked && rule != Rule::Nobody;
            ui::toggle(gpui::SharedString::from(format!("{kind}-{value}")), label, current == rule, disabled).when(!disabled, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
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
        .child(group(us::WHO_MESSAGES, us::WHO_MESSAGES_TEXT).child(row("messages", us::MESSAGE_CHOICES, global.messages, false, cx)))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(group(us::WHO_CALLS, us::WHO_CALLS_TEXT).child(row("calls", us::CALL_CHOICES, calls_shown, messages_off, cx)))
        .into_any_element()
}

/// A button that opens a page in the browser, with the out-arrow after its
/// label the way Gryt's `render={<a target="_blank">}` buttons have it.
fn link_button(id: &'static str, tone: ui::Tone, icon: Option<&'static str>, label: &'static str, url: &'static str, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let ink = if tone == ui::Tone::Primary { t::ON_ACCENT } else { t::TEXT };
    ui::button(id, tone, ui::Size::Small)
        .children(icon.map(|i| icons::icon(i, 16.0, ink)))
        .child(crate::ui::lift(label))
        .child(icons::icon(icons::ARROW_SQUARE_OUT_FILL, 14.0, ink))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

/// One of the support page's cards: `Surface p-4` with the mark and title,
/// the line, then its buttons.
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

/// `SupportSettings`: GitHub, GitHub Sponsors and Ko-fi, each opening in the
/// browser.
fn support(cx: &mut Context<Client>) -> AnyElement {
    container()
        .child(heading(us::SUPPORT_TITLE))
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(us::SUPPORT_TEXT))
        .child(support_card(icons::BRAND_GITHUB, us::STAR, us::STAR_TEXT, link_button("support-star", ui::Tone::Neutral, Some(icons::BRAND_GITHUB), us::STAR, us::GITHUB_URL, cx)))
        .child(support_card(
            icons::GIFT_FILL,
            us::SPONSOR,
            us::SPONSOR_TEXT,
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(link_button("support-sponsor", ui::Tone::Primary, Some(icons::GIFT_FILL), us::SPONSOR_BUTTON, us::SPONSORS_URL, cx))
                .child(link_button("support-pays", ui::Tone::Neutral, None, us::PAYS_FOR, us::SPONSORS_PAGE_URL, cx)),
        ))
        .child(support_card(icons::BRAND_KOFI, us::KOFI, us::KOFI_TEXT, link_button("support-kofi", ui::Tone::Neutral, Some(icons::BRAND_KOFI), us::KOFI, us::KOFI_URL, cx)))
        .into_any_element()
}

/// `HotkeySettings`: each action's combo in a mono chip, with Edit and Clear.
/// While one listens, the next key press is caught by `hotkeys::intercept`.
fn hotkey_page(ptt: bool, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::hotkeys as hk;
    let listening = crate::hotkeys::listening();
    let mut page = container().child(heading(hk::TITLE)).child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(hk::SHORTCUTS))
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(hk::SHORTCUTS_TEXT)),
    );
    let ptt_row = ptt.then_some((crate::hotkeys::PTT, gryt_core::push_to_talk::ROW_TITLE, gryt_core::push_to_talk::ROW_TEXT));
    let rows = ptt_row.into_iter().chain(hk::ACTIONS.iter().enumerate().map(|(i, (_, title, text))| (i, *title, *text)));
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
            .text_size(px(t::TEXT_XS))
            .text_center()
            .child(if on { hk::LISTENING.to_string() } else { hk::format_combo(&combo) });
        let mut buttons = div().flex().gap_2().child(
            ui::button(("hotkey-edit", i), ui::Tone::Primary, ui::Size::XSmall)
                .child(if on { hk::CANCEL } else { hk::EDIT })
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    crate::hotkeys::listen(if on { None } else { Some(i) });
                    cx.notify();
                })),
        );
        if !combo.is_empty() {
            buttons = buttons.child(ui::button(("hotkey-clear", i), ui::Tone::Danger, ui::Size::XSmall).child(hk::CLEAR).on_mouse_down(
                MouseButton::Left,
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

/// A link in running text: `--gryt-accent-11`, underlined at rest.
fn text_link(id: &'static str, label: &'static str, url: &'static str, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(rgb(t::ACCENT_11))
        .underline()
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

/// `AboutSettings`: the wordmark and version, the licence and terms, and the
/// four buttons. The version is this port's own.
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
                .child(ui::lift(muted().child(us::COPYRIGHT)))
                .child(ui::lift(muted().child(us::LICENSED_UNDER).child(text_link("about-license", us::LICENSE, us::LICENSE_URL, cx))))
                .child(ui::lift(
                    muted()
                        .child(text_link("about-terms", us::TERMS_OF_USE, us::TERMS_OF_USE_URL, cx))
                        .child("\u{a0}\u{b7}\u{a0}")
                        .child(text_link("about-privacy", us::PRIVACY_POLICY, us::PRIVACY_POLICY_URL, cx)),
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(neutral("about-github", icons::BRAND_GITHUB, us::GITHUB).on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.open_url(us::GITHUB_URL))))
                .child(neutral("about-feedback", icons::CHAT_TEARDROP_DOTS_FILL, us::GIVE_FEEDBACK).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.shared.lock().expect("ui state").user_settings = None;
                        this.open_bug_report(gryt_core::bug_report::Kind::Feedback, "", window, cx);
                        cx.notify();
                    }),
                ))
                .child(neutral("about-bug", icons::BUG_FILL, us::REPORT_BUG).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.shared.lock().expect("ui state").user_settings = None;
                        this.open_bug_report(gryt_core::bug_report::Kind::Bug, "", window, cx);
                        cx.notify();
                    }),
                ))
                .child(neutral("about-tour", icons::SIGNPOST_REGULAR, us::SHOW_ME_AROUND).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        let size = window.viewport_size();
                        let mut st = this.shared.lock().expect("ui state");
                        st.user_settings = None;
                        crate::tour::start(&mut st, (f32::from(size.width), f32::from(size.height)));
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

/// `YourDevicesSettings`. The device list is `OwnDevicesSection`, which reads
/// MLS, and `MessageKeySection` is only for a signed-in account.
fn your_devices(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::own_devices as od;
    let servers: Vec<gpui::Div> = c.servers.iter().enumerate().map(|(ix, server)| {
        let mut st = server.shared.lock().expect("ui state");
        let up = st.link == gryt_core::server_ring::Link::Up;
        // Asked for the first time the page draws it; a removal or Retry asks again.
        if st.own_devices.is_none() && up && let Some(mls) = st.mls.clone() {
            st.own_devices = Some(Ok(Vec::new()));
            let _ = mls.send(crate::mls_desktop::Job::OwnDevices);
        }
        let name = if st.server.is_empty() { server.host.clone() } else { st.server.clone() };
        let body: AnyElement = match (&st.own_devices, st.mls.is_some(), up) {
            (_, false, _) => muted_xs(od::NO_MLS).into_any_element(),
            (_, _, false) => muted_xs(od::NOT_CONNECTED).into_any_element(),
            (Some(Err(_)), _, _) => {
                let shared = server.shared.clone();
                div().flex().items_center().gap_2().child(muted_xs(od::FAILED)).child(ui::button(("own-devices-retry", ix), ui::Tone::Neutral, ui::Size::XSmall).child("Retry").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                    shared.lock().expect("ui state").own_devices = None;
                    cx.notify();
                }))).into_any_element()
            }
            (Some(Ok(list)), _, _) if !list.is_empty() => div().flex().flex_col().gap_2().children(od::order(list).into_iter().enumerate().map(|(i, d)| own_device_row(ix, i, &d, server.shared.clone(), cx))).into_any_element(),
            _ => muted_xs("Loading\u{2026}").into_any_element(),
        };
        div().flex().flex_col().gap_2().child(div().text_size(px(t::TEXT_SM)).child(name)).child(body)
    }).collect();
    container()
        .child(heading(us::DEVICES_TITLE))
        .child(group(od::TITLE, od::DESCRIPTION).children(linked_notice_rows(c, cx)).children((!servers.is_empty()).then(|| {
            ui::button("remove-unused-devices", ui::Tone::Neutral, ui::Size::XSmall).child(od::REMOVE_UNUSED).on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                let now = crate::now_ms();
                let found: Vec<(usize, String)> = this.servers.iter().enumerate().flat_map(|(ix, s)| {
                    let st = s.shared.lock().expect("ui state");
                    let list = st.own_devices.clone().and_then(Result::ok).unwrap_or_default();
                    list.into_iter().filter(|d| od::is_unused(d, d.last_seen_at.as_deref().and_then(gryt_core::protocol::iso_to_ms), now)).map(|d| (ix, d.device_id)).collect::<Vec<_>>()
                }).collect();
                if found.is_empty() {
                    let mut st = this.shared.lock().expect("ui state");
                    crate::toasts::push(&mut st, crate::toasts::line("own-device", od::NONE_UNUSED, crate::toasts::Tone::Plain, now));
                } else {
                    *UNUSED_CONFIRM.lock().expect("unused") = Some(found);
                }
                cx.notify();
            })).into_any_element()
        })).child(if servers.is_empty() {
            muted_xs(od::NO_SERVERS).into_any_element()
        } else {
            div().flex().flex_col().gap_4().children(servers).into_any_element()
        }))
        .child(group(us::ADD_DEVICE, us::ADD_DEVICE_TEXT).child(div().flex().child(
            ui::button("settings-link-device", ui::Tone::Primary, ui::Size::Small).child(us::LINK_DEVICE).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").linking.approve = Some(crate::linking::Approver::Code { wrong: false });
                    cx.notify();
                }),
            ),
        )))
        .into_any_element()
}

/// `DeviceRow`: a device, when it was added and last used, and its remove button.
fn own_device_row(server: usize, i: usize, d: &gryt_core::mls_driver::OwnDevice, shared: std::sync::Arc<std::sync::Mutex<Shared>>, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::own_devices as od;
    let when = |at: &Option<String>, what: &str| at.as_deref().and_then(gryt_core::protocol::iso_to_ms).map(|ms| format!("{what} {}", date(ms)));
    let added = [when(&d.added_at, "Added"), when(&d.last_seen_at, "Last used").filter(|_| !d.this_device)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    let remove = (!d.this_device).then(|| {
        let target = (d.device_id.clone(), d.name.clone());
        ui::icon_button(("own-device-remove", server * 64 + i), ui::Tone::Ghost, ui::Size::XSmall)
            .aria_label("Remove device")
            .tooltip(ui::tip("Remove device"))
            .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::MUTED))
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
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
        .bg(rgba(0xffffff0a))
        .child(icons::icon(icons::DEVICES_FILL, 18.0, t::NEUTRAL_11))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(div().flex().items_center().gap_2().child(div().text_size(px(t::TEXT_SM)).truncate().child(od::label(d).to_string())).children(d.this_device.then(|| chip(od::THIS_DEVICE, false))))
                .children((!added.is_empty()).then(|| muted_xs(added))),
        )
        .children(remove)
        .into_any_element()
}

/// The server names a set of notices are on, Gryt's way: "A, B and C".
fn where_on(c: &Client, notices: &[gryt_core::pairing::LinkedDeviceNotice]) -> String {
    let names: Vec<String> = notices.iter().map(|n| {
        c.servers.iter().find(|s| s.host == n.host).map(|s| s.shared.lock().expect("ui state").server.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| n.host.clone())
    }).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.join(""),
    }
}

/// `LinkedDeviceNoticeRow`: one per install, until it's dismissed or removed.
fn linked_notice_rows(c: &Client, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::pairing as p;
    p::group_linked_device_notices(&crate::linked_devices::all()).into_iter().enumerate().map(|(i, g)| {
        let when = crate::local(g.at).map(|d| d.format("%b %-d, %-I:%M %p").to_string());
        let text = format!("{} It\u{2019}s on {}.", p::linked_device_line(g.name.as_deref(), when.as_deref()), where_on(c, &g.notices));
        let ids: Vec<String> = g.notices.iter().map(|n| n.device_id.clone()).collect();
        let key = g.key.clone();
        let remove = ui::button(("linked-remove", i), ui::Tone::Danger, ui::Size::XSmall).child("Remove").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            *LINKED_CONFIRM.lock().expect("linked") = Some(key.clone());
            cx.notify();
        }));
        let mine = ui::button(("linked-mine", i), ui::Tone::Neutral, ui::Size::XSmall).child("It was me").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            crate::linked_devices::dismiss(&ids);
            cx.notify();
        }));
        crate::pairing::alert(crate::pairing::Severity::Warning, div().flex().flex_col().gap_2().child(text).child(div().flex().flex_wrap().gap_2().child(remove).child(mine))).into_any_element()
    }).collect()
}

/// The new-device notice whose Remove is being confirmed, by its group's key.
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
    let mut confirm = crate::confirm_dialog::Confirm::new("linked-device-confirm", "Remove device?", "Remove", Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(text).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

/// "Remove devices not used in 30 days": what was found, by server, until it's answered.
static UNUSED_CONFIRM: std::sync::Mutex<Option<Vec<(usize, String)>>> = std::sync::Mutex::new(None);

/// `RemoveUnusedDevices`' confirm: every server's unused devices, removed in one go.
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
    let mut confirm = crate::confirm_dialog::Confirm::new("unused-devices-confirm", title, "Remove", Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(text).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

/// The remove confirmation, for whichever server's device is being removed.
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
    let mut confirm = crate::confirm_dialog::Confirm::new("own-device-confirm", "Remove device?", "Remove", Box::new(on_confirm), Box::new(on_cancel));
    confirm.description = Some(div().child(gryt_core::own_devices::remove_warning(name.as_deref(), &server)).into_any_element());
    Some(crate::confirm_dialog::confirm(confirm))
}

/// Which of the page's two confirmations is open.
#[derive(Clone, PartialEq)]
pub enum IdentityConfirm {
    Unblock(gryt_core::server_pins::BlockedServer),
    Forget { key_id: String, host: String },
}

/// `formatDate`: `toLocaleDateString` with a short month, on the local day.
fn date(ms: i64) -> String {
    crate::local(ms).map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default()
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

/// `Fingerprint`: grouped by eight, and a click copies the whole id.
fn fingerprint(id: String, key_id: &str, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let value = key_id.to_string();
    div()
        .id(gpui::SharedString::from(id))
        .tooltip(ui::tip(us::CLICK_TO_COPY))
        .cursor_pointer()
        .font_family(t::font_mono())
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::MUTED))
        .child(us::fingerprint(key_id))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                let mut st = this.shared.lock().expect("ui state");
                crate::toasts::push(&mut st, crate::toasts::line("fingerprint-copied", us::FINGERPRINT_COPIED, crate::toasts::Tone::Good, crate::now_ms()));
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
        Some(k) => fingerprints.child(div().flex().flex_col().gap_1().child(muted_xs(us::GOT_INSTEAD)).child(fingerprint(format!("blocked-got-{i}"), k, cx))),
        None => fingerprints.child(muted_xs(us::NO_IDENTITY_OFFERED)),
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
        .child(muted_xs(if entry.reason == BlockReason::KeyMismatch { us::KEY_MISMATCH_TEXT } else { us::PROOF_WITHDRAWN_TEXT }))
        .child(fingerprints)
        .child(crate::pairing::alert(crate::pairing::Severity::Info, if entry.key_id.is_some() { us::REBUILT_ALERT } else { us::DOWNGRADED_ALERT }))
        .child(div().flex().child(ui::button(gpui::SharedString::from(format!("unblock-{i}")), ui::Tone::Danger, ui::Size::XSmall).child(us::UNBLOCK).on_mouse_down(
            MouseButton::Left,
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
                .aria_label(us::FORGET_SERVER)
                .tooltip(ui::tip(us::FORGET_SERVER))
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::DANGER_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").identity_confirm = Some(IdentityConfirm::Forget { key_id: key_id.clone(), host: host.clone() });
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// `ServerIdentitySettings`, from the pins every connection shares.
fn server_identities(cx: &mut Context<Client>) -> AnyElement {
    let pins = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).clone();
    let known = pins.pins_by_last_seen();
    let blocked = pins.blocked_by_date();
    let mut body = div().flex().flex_col().gap_3().child(muted_xs(us::IDENTITIES_TEXT));
    if !blocked.is_empty() {
        let mut list = div().flex().flex_col().gap_2().child(label_row(us::BLOCKED, blocked.len(), true));
        for (i, entry) in blocked.iter().enumerate() {
            let first_seen = pins.pin(&entry.expected_key_id).map(|p| p.first_seen_at);
            list = list.child(blocked_row(i, entry, first_seen, cx));
        }
        body = body.child(list);
    }
    body = body.child(label_row(us::KNOWN_SERVERS, known.len(), false));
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
                .child(icons::icon(icons::HARD_DRIVES_FILL, 32.0, NEUTRAL_A8_SOLID))
                .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(us::NO_IDENTITIES)),
        );
    }
    for (i, pin) in known.iter().enumerate() {
        body = body.child(known_row(i, pin, cx));
    }
    container().child(heading(us::IDENTITIES_TITLE)).child(body).into_any_element()
}

/// The yes to an open Unblock or Forget, then its toast.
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
            us::SERVER_FORGOTTEN.to_string()
        }
    };
    crate::pins_store::save(&pins);
    crate::toasts::push(st, crate::toasts::line("server-identity-change", toast, crate::toasts::Tone::Good, crate::now_ms()));
}

/// The page's confirmations, over the settings dialog.
pub fn identity_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let which = view.identity_confirm.clone()?;
    let (title, text, label) = match &which {
        IdentityConfirm::Unblock(e) => (us::unblock_title(&e.host), us::UNBLOCK_TEXT, us::UNBLOCK),
        IdentityConfirm::Forget { host, .. } => (us::forget_title(host), us::FORGET_SERVER_TEXT, us::FORGET),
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

/// `SecuritySettings` for a device with no account. The 24 words and the local history are
/// blocked, on the seed identity and on MLS, so the page is the warning switch.
/// `AccountSettings`, signed out. `ScanToSignIn` on a device that has been used is its button,
/// which opens Link a device with the warning first.
/// `Revealable`: hidden until clicked, since Settings gets opened while sharing a screen.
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
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            let mut r = REVEALED.lock().unwrap();
            if let Some(at) = r.iter().position(|x| *x == id) {
                r.remove(at);
            } else {
                r.push(id);
            }
            cx.notify();
        }))
}

/// `accountSettings`, signed in: who, the note about servers joined before, and Sign out.
/// `handleSaveIssuer`: the two go together, since an issuer alone sends one Keycloak's token to another's CA.
fn save_auth(c: &mut Client, cx: &mut Context<Client>) {
    let issuer = c.auth_issuer_input.read(cx).text().trim().trim_end_matches('/').to_string();
    let identity = c.auth_identity_input.read(cx).text().trim().trim_end_matches('/').to_string();
    let say = |c: &mut Client, text: &str, tone| {
        let mut st = c.shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("auth-server", text, tone, crate::now_ms()));
    };
    if !issuer.is_empty() && identity.is_empty() {
        return say(c, "Set the identity service too. Your auth server needs the one that signs for it, or signing in is rejected.", crate::toasts::Tone::Bad);
    }
    for (key, value) in [(crate::account::CUSTOM_AUTH_KEY, &issuer), (crate::account::CUSTOM_IDENTITY_KEY, &identity)] {
        if value.is_empty() {
            crate::local_store::remove_item(key);
        } else {
            crate::local_store::set_item(key, value.clone());
        }
    }
    let text = if issuer.is_empty() { "Back to the Gryt auth server." } else { "Using your own auth server. Sign in to check it works." };
    say(c, text, crate::toasts::Tone::Good);
}

/// Advanced: your own Keycloak and the identity service that signs for it, only with advanced settings on.
fn auth_server(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !crate::debug_overlay::SHOW_ADVANCED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let typed = c.auth_issuer_input.read(cx).text().trim().trim_end_matches('/').to_string();
    let custom = crate::local_store::get_item(crate::account::CUSTOM_AUTH_KEY).is_some() || crate::local_store::get_item(crate::account::CUSTOM_IDENTITY_KEY).is_some();
    let field = |f: &gpui::Entity<crate::composer::Composer>| div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(f.clone());
    let back = custom.then(|| {
        ui::button("auth-back", ui::Tone::Primary, ui::Size::Small).child("Back to Gryt").on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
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
            .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("Auth server"))
            .child(div().text_size(px(t::TEXT_XS)).child("Where accounts come from. Leave this alone unless you run your own Keycloak \u{2014} the address of its realm, not the server root."))
            .child(field(&c.auth_issuer_input))
            .child(div().text_size(px(t::TEXT_XS)).child("And the identity service that signs certificates for it. It is a separate service, so it cannot be worked out from the address above."))
            .child(field(&c.auth_identity_input))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(ui::button("auth-use", ui::Tone::Primary, ui::Size::Small).child("Use these").on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        save_auth(this, cx);
                        cx.notify();
                    })))
                    .children(back),
            )
            .children((!typed.is_empty() && typed != gryt_core::oidc::DEFAULT_ISSUER).then(|| div().text_size(px(t::TEXT_XS)).child("A server also has to trust certificates from your identity service, or it will refuse the join.")))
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
        .child("Gryt account");
    let row = |label: &'static str, value: AnyElement| div().flex().flex_col().gap(px(2.0)).child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(label)).child(value);
    let action = |id: &'static str, label: &'static str, kc: &'static str, tone: ui::Tone, cx: &mut Context<Client>| {
        ui::button(id, tone, ui::Size::Small).child(label).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            crate::account::start(this.shared.clone(), crate::account::Flow::Action(kc), cx);
            cx.notify();
        }))
    };
    let manage = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("Manage your account"))
        .child(div().text_size(px(t::TEXT_XS)).child("These open auth.gryt.chat and bring you back when you are done."))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(action("account-password", "Change password", "UPDATE_PASSWORD", ui::Tone::Primary, cx))
                .child(action("account-email", "Change email", "UPDATE_EMAIL", ui::Tone::Primary, cx))
                .child(action("account-recovery-codes", "Recovery codes", "CONFIGURE_RECOVERY_AUTHN_CODES", ui::Tone::Primary, cx)),
        );
    // Last, and on its own: Keycloak asks for confirmation on its own page before anything happens.
    let delete = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("Delete your account"))
        .child(div().text_size(px(t::TEXT_XS)).child("Permanent, and it cannot be undone. It removes your Gryt account. Messages you sent live on the servers that received them, and deleting this does not reach them."))
        .child(action("account-delete", "Delete account", "delete_account", ui::Tone::Neutral, cx).self_start());
    let sign_out = ui::button("account-sign-out", ui::Tone::Primary, ui::Size::Small)
        .self_start()
        .gap(px(6.0))
        .child(icons::icon(icons::SIGN_OUT_FILL, 16.0, t::ON_ACCENT))
        .child("Sign out")
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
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
                .child(div().flex().items_center().gap_2().child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("Signed in")).child(chip))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .children(email.map(|e| row("Email", revealable("account-email", e, cx).into_any_element())))
                        .child(row("Gryt ID", revealable("account-id", sub, cx).into_any_element()))
                        .children(created_at.map(|at| row("Registered", div().text_size(px(t::TEXT_SM)).child(gryt_core::oidc::registered(at)).into_any_element()))),
                )
                .child(div().text_size(px(t::TEXT_XS)).child("Servers you joined before signing in came with you \u{2014} your roles and anything you own moved to this account the next time you connected."))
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
        .child(ui::lift(us::NO_ACCOUNT_CHIP));
    let status = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(us::NOT_SIGNED_IN)))
                .child(chip),
        )
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(us::NO_ACCOUNT_TEXT)));
    let note = crate::pairing::alert(
        crate::pairing::Severity::Info,
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(div().flex_none().mt(px(2.0)).child(icons::icon(icons::INFO_FILL, 15.0, t::SECONDARY_11)))
            .child(div().flex_1().min_w(px(0.0)).child(ui::lift(us::SIGN_IN_KEEPS))),
    );
    let sign_in = ui::button("account-sign-in", ui::Tone::Primary, ui::Size::Small)
        .self_start()
        .child(ui::lift(if crate::account::busy() { "Waiting for sign in\u{2026}" } else if custom { "Sign in with your own auth" } else { us::SIGN_IN }))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            crate::account::sign_in(this.shared.clone(), false, cx);
            cx.notify();
        }));
    let phone = ui::button("account-sign-in-phone", ui::Tone::Neutral, ui::Size::Small)
        .self_start()
        .child(ui::lift(us::SIGN_IN_PHONE))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.shared.lock().expect("ui state").linking.link = Some(crate::linking::NewDevice::Warn);
            cx.notify();
        }));
    container()
        .child(heading(us::ACCOUNT_TITLE))
        .child(div().flex().flex_col().gap_3().child(status).child(note).child(sign_in).child(phone))
        .children(advanced)
        .into_any_element()
}

fn security(view: &Shared, c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let on = !view.dm_key_warnings_off;
    container()
        .child(heading(us::SECURITY_TITLE))
        .child(crate::recovery_key::section(c, cx))
        .child(group(us::KEY_WARNINGS.0, us::KEY_WARNINGS.1).child(
            div()
                .id("key-warnings")
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .child(ui::switch("key-warnings-switch", on))
                .child(us::KEY_WARNINGS_SWITCH)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    for s in this.servers.iter() {
                        s.shared.lock().expect("ui state").dm_key_warnings_off = on;
                    }
                    this.shared.lock().expect("ui state").dm_key_warnings_off = on;
                    if on {
                        crate::local_store::set_item(us::KEY_WARNINGS_OFF_KEY, "1".into());
                    } else {
                        crate::local_store::remove_item(us::KEY_WARNINGS_OFF_KEY);
                    }
                    cx.notify();
                })),
        ))
        .into_any_element()
}

/// The page pane. A page that isn't ported names itself and says so rather
/// than drawing a guess at it.
fn page(view: &Shared, c: &Client, active: &str, page: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    match (active, page) {
        ("chat-notifications", Some("chat")) => return chat(view, cx),
        ("appearance", Some("theme")) => return crate::appearance::page(cx),
        ("appearance", Some("display")) => return crate::display::page(cx),
        ("appearance", Some("messages")) => return crate::message_style::page(cx),
        ("developer", _) => return crate::developer::page(cx),
        ("profile", Some("profile")) => return crate::profile::page(c, cx),
        ("profile", Some("card")) => return crate::card_page::page(c, cx),
        ("sound-video", Some("audio")) => return crate::audio_settings::page(c, cx),
        ("sound-video", Some("voice")) => return crate::tile_picker::page(view, c, group, cx),
        ("sound-video", Some("screen")) => return crate::screen_share_settings::page(cx),
        #[cfg(target_os = "macos")]
        ("sound-video", Some("camera")) => return crate::camera_settings::page(cx),
        ("chat-notifications", Some("notifications")) => return crate::notify_prefs::page(view, group, cx),
        ("account", Some("privacy")) => return privacy(view, cx),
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
                .child(group(gryt_core::add_server::PREFS_GROUP, gryt_core::add_server::PREFS_TEXT).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_size(px(t::TEXT_SM))
                        .child(ui::switch("offer-official", on).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, _, cx| {
                                crate::prefs::set(&crate::add_server::OFFICIAL_HIDDEN, on);
                                cx.notify();
                            }),
                        ))
                        .child(gryt_core::add_server::PREFS_SWITCH),
                ))
                .into_any_element()
        }
        #[cfg(target_os = "macos")]
        ("about", Some("updates")) => return crate::updates_page::page(cx),
        ("servers", Some("my-servers")) if crate::embedded_server::available() => return crate::my_servers::page(c, cx),
        ("servers", Some("my-servers")) => {
            return container()
                .child(heading(us::MY_SERVERS_TITLE))
                .child(div().text_size(px(t::TEXT_SM)).child(us::NO_BUNDLED_SERVER))
                .into_any_element()
        }
        _ => {}
    }
    let d = us::DESTINATIONS.iter().find(|d| d.value == active);
    let label = d
        .and_then(|d| page.and_then(|p| d.pages.iter().find(|x| x.value == p)).map(|p| p.label).or(Some(d.label)))
        .unwrap_or("");
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(label))
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(format!("{label} is its own row in PORT.md, not ported yet.")))
        .into_any_element()
}

/// `Settings`: 60rem wide, at most 700px tall, with the rail at 220px.
pub fn dialog(view: &Shared, c: &Client, search: &Entity<crate::composer::Composer>, window_h: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let tab = view.user_settings.as_ref()?;
    let (active, active_page) = us::resolve(tab);
    let query = search.read(cx).text().to_string();
    let searching = !query.trim().is_empty();
    let close = ui::icon_button("settings-x", ui::Tone::Ghost, ui::Size::Medium)
        .aria_label("Close")
        .absolute()
        .top_2()
        .right_2()
        .child(icons::icon(icons::X_REGULAR, 16.0, t::TEXT))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
            this.shared.lock().expect("ui state").user_settings = None;
            this.clear_settings_search(window, cx);
            cx.notify();
        }));
    let field = div()
        .relative()
        .child(search.clone())
        .children(searching.then(|| {
            ui::icon_button("settings-clear", ui::Tone::Ghost, ui::Size::Small)
                .aria_label("Clear search")
                .absolute()
                .top(px(4.0))
                .right_2()
                .child(icons::icon(icons::X_REGULAR, 14.0, t::MUTED))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    this.shared.lock().expect("ui state").user_settings_picked = None;
                    this.clear_settings_search(window, cx);
                    cx.notify();
                }))
        }));
    // `useRoomForSettingsRail`: below it the rail is a picker, and search
    // results take the page's place until one is picked.
    let fits = gryt_core::narrow_layout::has_room_for_settings_rail(view.window_width(), gryt_core::narrow_layout::USER_SETTINGS_CHROME);
    let results_in_page = searching && !fits && view.user_settings_picked_query.as_deref() != Some(query.as_str());
    let mut rail = div().flex().flex_col().flex_none().when(fits, |d| d.w(px(RAIL)).min_h_0()).gap_2().child(field);
    if !fits && !results_in_page {
        rail = rail.child(picker(active, active_page, view.user_settings_picker_open, cx));
    }
    // `::-webkit-scrollbar` takes its 6px from the box once there's something to scroll.
    let bar_room = |h: &gpui::ScrollHandle| if ui::overflows(h) { ui::SCROLLBAR } else { 0.0 };
    let (rail_scroll, page_scroll) = (&c.settings_rail_scroll, &c.settings_page_scroll);
    if fits {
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
                .children(ui::scrollbar(rail_scroll)),
        );
        if !searching {
            rail = rail.child(pinned(active, cx));
        }
    }
    let scrolling = |id: &'static str, inner: AnyElement| {
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(div().id(id).flex_1().min_h_0().pr(px(bar_room(page_scroll))).overflow_y_scroll().track_scroll(page_scroll).child(inner))
            .children(ui::scrollbar(page_scroll))
    };
    let content = if results_in_page {
        scrolling("settings-results", results(&query, view.user_settings_picked, cx))
    } else {
        scrolling("settings-page", page(view, c, active, active_page, cx))
    };
    let body = div().flex().when(!fits, |d| d.flex_col()).flex_1().min_h_0().min_w_0().gap_4().child(rail).child(content);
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
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(close)
        .child(title(us::TITLE))
        .child(body);
    Some(backdrop("user-settings", popup))
}
