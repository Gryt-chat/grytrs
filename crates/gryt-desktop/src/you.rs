use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Window};
use gryt_core::lang::tr;
use gryt_core::trf;
use gryt_core::user_settings::{self as us, Destination};

use crate::fade::Fade;
use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, user_settings, Client, Shared};

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

pub fn show(open: bool) {
    OPEN.store(open, Relaxed);
    crate::accounts_menu::forget();
}

fn row(id: String, icon: &'static str, label: &'static str, press: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> Fade {
    crate::fade::fill(div().id(gpui::SharedString::from(id)).role(gpui::Role::Button).aria_label(label), gpui::transparent_black(), rgb(t::NEUTRAL_4))
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py(px(14.0))
        .cursor_pointer()
        .child(icons::icon(icon, 22.0, t::TEXT))
        .child(div().flex_1().min_w(px(0.0)).text_size(px(16.0)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::TEXT)).child(label))
        .child(icons::icon(icons::CARET_RIGHT_BOLD, 14.0, t::MUTED))
        .on_release(cx.listener(move |this, _, window, cx| {
            press(this, window, cx);
            cx.notify();
        }))
}

fn settings_row(d: &Destination, page: Option<&us::Page>, cx: &mut Context<Client>) -> Fade {
    let tab = page.map_or(d.value.to_string(), |p| format!("{}/{}", d.value, p.value));
    let (icon, label) = page.map_or((user_settings::glyph(d.value), d.label), |p| (user_settings::page_glyph(d.value, p.value), p.label));
    row(format!("you-{tab}"), icon, tr(label), move |c, _, _| c.open_user_settings(&tab), cx)
}

fn card(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let me = view.members.iter().find(|m| m.id == view.me);
    let picture = view.avatar_url(&view.me).and_then(|url| crate::images::cache().get(&url));
    let name = me.map_or(String::new(), |m| m.name.clone());
    let server = if view.server.is_empty() { &view.host } else { &view.server };
    let pencil = div().absolute().right_0().bottom_0().flex().size(px(30.0)).items_center().justify_center().rounded_full().border_2().border_color(rgb(t::NEUTRAL_2)).bg(rgb(t::ACCENT_9)).child(icons::icon(icons::PENCIL_SIMPLE_FILL, 14.0, t::ON_ACCENT));
    crate::fade::fill(div().id("you-card").role(gpui::Role::Button).aria_label(tr("Profile")), rgb(t::NEUTRAL_2), rgb(t::NEUTRAL_3))
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .gap_3()
        .py_6()
        .px_4()
        .rounded(px(t::radius_lg()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .child(div().relative().child(ui::avatar_for(&name, view.worn_of(&view.me), picture, 96.0)).child(pencil))
        .child(div().max_w_full().truncate().text_size(px(22.0)).line_height(px(28.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(name))
        .child(div().max_w_full().truncate().text_size(px(14.0)).text_color(rgb(t::MUTED)).child(trf!("on {name}", name = server)))
        .on_release(cx.listener(|this, _, _, cx| {
            this.open_user_settings("profile/profile");
            cx.notify();
        }))
        .into_any_element()
}

fn group(title: Option<&'static str>, rows: AnyElement) -> AnyElement {
    let title = title.map(|s| div().px_1().text_size(px(13.0)).line_height(px(18.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(s.to_uppercase()));
    div().flex().flex_none().flex_col().gap_2().children(title).child(rows).into_any_element()
}

// Under the account, where the phones have it.
const DEVICES: &str = "devices";

fn groups(cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let mut alone = Vec::new();
    for d in us::destinations() {
        if d.value == DEVICES {
            continue;
        }
        if d.pages.len() < 2 {
            alone.push(settings_row(d, None, cx));
            continue;
        }
        let mut rows: Vec<Fade> = d.pages.iter().map(|p| settings_row(d, Some(p), cx)).collect();
        if d.value == "account" {
            rows.extend(us::destinations().filter(|d| d.value == DEVICES).map(|d| settings_row(d, None, cx)));
        }
        out.push(group(Some(tr(d.label)), crate::phone_size::plate(rows)));
    }
    out.push(group(Some(tr("Switch account")), crate::phone_size::plate_of(crate::accounts_menu::rows(cx))));
    let bug = |kind| move |c: &mut Client, window: &mut Window, cx: &mut Context<Client>| c.open_bug_report(kind, "", window, cx);
    alone.push(row("you-whats-new".into(), icons::SPARKLE_FILL, tr("What\u{2019}s new"), |c, _, _| crate::whats_new::open_from_menu(c), cx));
    alone.push(row("you-feedback".into(), icons::CHAT_TEARDROP_DOTS_FILL, tr("Give feedback"), bug(gryt_core::bug_report::Kind::Feedback), cx));
    alone.push(row("you-bug".into(), icons::BUG_FILL, tr("Report a bug"), bug(gryt_core::bug_report::Kind::Bug), cx));
    alone.push(if crate::account::profile().is_some() {
        row("you-sign-out".into(), icons::SIGN_OUT_FILL, tr("Sign out"), |c, _, _| crate::account::sign_out(c.shared.clone()), cx)
    } else {
        row("you-sign-in".into(), icons::SIGN_IN_FILL, tr("Sign in"), |c, _, cx| crate::account::sign_in(c.shared.clone(), false, cx), cx)
    });
    out.push(group(None, crate::phone_size::plate(alone)));
    out
}

pub fn page(view: &Shared, search: &Entity<crate::composer::Composer>, space: f32, cx: &mut Context<Client>) -> AnyElement {
    let query = search.read(cx).text().to_string();
    let mut list = div().id("phone-you").size_full().flex().flex_col().gap_5().px_4().pt_4().pb(px(space)).overflow_y_scroll();
    list = if query.trim().is_empty() {
        list.child(card(view, cx)).child(user_settings::search_field(search, cx)).children(groups(cx))
    } else {
        list.child(user_settings::search_field(search, cx)).child(user_settings::results(&query, view.user_settings_picked, cx))
    };
    div().flex().flex_col().flex_1().min_w(px(0.0)).h_full().child(ui::with_bar("phone-you-bar", list).flex_1()).into_any_element()
}
