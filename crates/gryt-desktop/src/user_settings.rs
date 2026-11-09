//! The user settings dialog's shell from `settings.tsx`: the frame, the
//! search, the rail with its categories and pages, and the pinned Support
//! row. Each page is its own row in PORT.md, so the pane says which.

use crate::identity_prompts::{backdrop, title};
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, Context, Entity, MouseButton};
use gryt_core::user_settings::{self as us, Destination};

const NEUTRAL_A3: u32 = 0xcdcfff12;
const ACCENT_A3: u32 = 0x968aff24;
const RAIL: f32 = 220.0;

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
        .rounded(px(t::RADIUS_MD))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(21.0))
        .text_color(rgb(ink))
        .when(active || open, |d| d.font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD))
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
        .rounded_r(px(t::RADIUS_MD))
        .cursor_pointer()
        .text_size(px(13.0))
        .line_height(px(19.5))
        .text_color(rgb(if active { t::ACCENT_11 } else { t::NEUTRAL_11 }))
        .when(active, |x| x.bg(rgba(ACCENT_A3)).font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD))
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
                        .font_family(t::FONT_BODY_BOLD)
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::MUTED))
                        .child(section),
                );
            }
        }
        let here = d.value == active;
        let has_pages = !d.pages.is_empty();
        list = list.child(nav(format!("settings-{}", d.value), d.label, Some(glyph(d.value)), here && !has_pages, here && has_pages, cx, d.value.to_string()));
        if here && has_pages {
            list = list.child(div().flex().flex_col().gap_1().children(d.pages.iter().map(|p| subnav(d, p, page == Some(p.value), cx))));
        }
    }
    list = list.child(div().flex_1().min_h(px(12.0)));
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
                .rounded(px(t::RADIUS_MD))
                .cursor_pointer()
                .bg(rgb(if here { t::ACCENT_10 } else { t::ACCENT_9 }))
                .hover(|h| h.bg(rgb(t::ACCENT_10)))
                .text_size(px(t::TEXT_SM))
                .line_height(px(21.0))
                .text_color(rgb(t::ON_ACCENT))
                .font_family(t::FONT_BODY_SEMIBOLD)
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
            let (id, tab) = (e.id, us::hit_tab(e));
            div()
                .id(gpui::SharedString::from(format!("settings-hit-{}", e.id)))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(t::RADIUS_MD))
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
                    cx.notify();
                }))
        }))
        .into_any_element()
}

/// The page pane. Every page is a row of its own, so it names the page and
/// says it isn't ported yet rather than drawing a guess at it.
fn page(active: &str, page: Option<&str>) -> AnyElement {
    let d = us::DESTINATIONS.iter().find(|d| d.value == active);
    let label = d
        .and_then(|d| page.and_then(|p| d.pages.iter().find(|x| x.value == p)).map(|p| p.label).or(Some(d.label)))
        .unwrap_or("");
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_BASE)).font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD).child(label))
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(format!("{label} is its own row in PORT.md, not ported yet.")))
        .into_any_element()
}

/// `Settings`: 60rem wide, at most 700px tall, with the rail at 220px.
pub fn dialog(view: &Shared, search: &Entity<crate::composer::Composer>, window_h: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    let tab = view.user_settings.as_ref()?;
    let (active, active_page) = us::resolve(tab);
    let query = search.read(cx).text().to_string();
    let searching = !query.trim().is_empty();
    let close = ui::icon_button("settings-x", ui::Tone::Ghost, ui::Size::Medium)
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
    let rail = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(RAIL))
        .gap_2()
        .min_h_0()
        .child(field)
        .child(
            div()
                .id("settings-rail")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(if searching { results(&query, view.user_settings_picked, cx) } else { rail_list(active, active_page, cx) }),
        );
    let body = div()
        .flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .gap_4()
        .child(rail)
        .child(div().id("settings-page").flex_1().min_w_0().min_h_0().overflow_y_scroll().child(page(active, active_page)));
    let popup = div()
        .relative()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(960.0))
        .max_w_full()
        .h(px(700.0f32.min(window_h - 48.0)))
        .p(px(20.0))
        .rounded(px(t::RADIUS_SURFACE))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(close)
        .child(title(us::TITLE))
        .child(body);
    Some(backdrop("user-settings", popup))
}
