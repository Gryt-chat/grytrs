use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use gryt_core::lang::download::{self, Offer, State};
use gryt_core::lang::{msg, tr, Msg};
use gryt_core::trf;

use crate::theme::{self as t, rgb};
use crate::ui::{self, Release};
use crate::{icons, language, Client};

pub const TITLE: Msg = msg("Add a language");
pub const SEARCH: Msg = msg("Search languages");
const HELP: Msg = msg("Help translate Gryt");
const GUIDE: &str = "https://github.com/Gryt-chat/languages";

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn open() {
    OPEN.store(true, Ordering::Relaxed);
}

fn close() {
    OPEN.store(false, Ordering::Relaxed);
}

pub fn clear_search(c: &Client, window: &mut Window, cx: &mut Context<Client>) {
    if !OPEN.load(Ordering::Relaxed) && !c.language_search.read(cx).text().is_empty() {
        c.language_search.update(cx, |f, cx| f.clear(window, cx));
    }
}

fn row(offer: &Offer, cx: &mut Context<Client>) -> AnyElement {
    let l = offer.language;
    let code = l.code.as_str();
    let name = l.name.as_str();
    let size = download::size_text(l);
    let under = match offer.state {
        State::Failed => tr("Couldn't download it. Check your connection and try again.").to_string(),
        _ if l.english.is_empty() || l.english == l.name => size,
        _ => format!("{} \u{b7} {size}", l.english),
    };
    let get = |label: Msg| {
        ui::button(gpui::SharedString::from(format!("language-get-{code}")), ui::Tone::Primary, ui::Size::Small).child(tr(label)).aria_label(trf!("Download {language}", language = name)).on_release(cx.listener(move |_, _, _, cx| {
            language::set(code);
            cx.notify();
        })).into_any_element()
    };
    let end = match offer.state {
        State::Away => get(msg("Download")),
        State::Failed => get(msg("Try again")),
        State::Getting(percent) => div()
            .w(px(96.0))
            .h(px(6.0))
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(t::NEUTRAL_6))
            .child(div().h_full().rounded_full().bg(rgb(t::ACCENT_9)).w(gpui::relative(f32::from(percent.max(4)) / 100.0)))
            .into_any_element(),
        State::Here => div()
            .flex()
            .items_center()
            .gap_2()
            .child(icons::icon(icons::CHECK_CIRCLE_FILL, 20.0, t::SUCCESS_11))
            .child(
                ui::icon_button(gpui::SharedString::from(format!("language-remove-{code}")), ui::Tone::Ghost, ui::Size::Small)
                    .aria_label(trf!("Delete {language}", language = name))
                    .tooltip(ui::tip(tr("Delete")))
                    .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::MUTED))
                    .on_release(cx.listener(move |_, _, _, cx| {
                        language::remove(code);
                        cx.notify();
                    })),
            )
            .into_any_element(),
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .min_h(px(56.0))
        .px_3()
        .py_2()
        .rounded(px(t::radius_sm()))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).truncate().child(name))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(under)),
        )
        .child(div().flex_none().child(end))
        .into_any_element()
}

pub fn dialog(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !OPEN.load(Ordering::Relaxed) {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |_, _, _| close());
    let typed = c.language_search.read(cx).text().to_string();
    let rows: Vec<AnyElement> = download::offers().iter().filter(|o| download::found(o.language, &typed)).map(|o| row(o, cx)).collect();
    let nothing = rows.is_empty().then(|| div().px_3().py_4().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr("Nobody has translated Gryt into that language yet.")));
    let popup = div()
        .id("language-add")
        .flex()
        .flex_col()
        .gap_4()
        .w(px(440.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(ui::dialog)
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(TITLE)))
        .child(c.language_search.clone())
        .child(ui::with_bar("language-add-list", div().id("language-add-list").flex().flex_col().min_h(px(160.0)).max_h(px(360.0)).overflow_y_scroll().children(rows).children(nothing)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().id("language-help").text_size(px(t::TEXT_XS)).text_color(rgb(t::ACCENT_11)).underline().cursor_pointer().child(tr(HELP)).on_release(|_, _, cx| cx.open_url(GUIDE)))
                .child(ui::button("language-done", ui::Tone::Neutral, ui::Size::Small).child(tr("Done")).on_release(cx.listener(|_, _, _, cx| {
                    close();
                    cx.notify();
                }))),
        );
    Some(
        ui::scrim_layer("language-add-backdrop")
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                close();
                cx.notify();
            }))
            .child(popup)
            .into_any_element(),
    )
}
