use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, MouseButton, Window};
use gryt_core::lang::download::{self, Offer, State};
use gryt_core::lang::{msg, tr, Msg};
use gryt_core::trf;

use crate::theme::{self as t, rgb, rgba};
use crate::ui::{self, Release};
use crate::{icons, language, Client};

pub const TITLE: Msg = msg("Add a language");
pub const SEARCH: Msg = msg("Search languages");
const HELP: Msg = msg("Help translate Gryt");
const GUIDE: &str = "https://github.com/Gryt-chat/languages";

const ROW: f32 = 64.0;
// Six and a half rows, so it shows that there are more.
const LIST: f32 = (ROW + GAP) * 6.5;
const GAP: f32 = 2.0;
const HELLO_W: f32 = 72.0;

static OPEN: AtomicBool = AtomicBool::new(false);
static FRESH: AtomicBool = AtomicBool::new(false);
thread_local!(static SCROLL: std::cell::RefCell<(gpui::ScrollHandle, String)> = Default::default());

pub fn open() {
    OPEN.store(true, Ordering::Relaxed);
    FRESH.store(true, Ordering::Relaxed);
}

fn close() {
    OPEN.store(false, Ordering::Relaxed);
}

pub fn ready(c: &Client, window: &mut Window, cx: &mut Context<Client>) {
    if FRESH.swap(false, Ordering::Relaxed) {
        SCROLL.with_borrow(|(handle, _)| handle.set_offset(gpui::point(px(0.0), px(0.0))));
        c.language_search.update(cx, |f, cx| f.clear(window, cx));
        let field = c.language_search.read(cx).focus_handle.clone();
        window.on_next_frame(move |window, cx| window.focus(&field, cx));
    }
}

// The computer's own language first, then by name.
fn found(typed: &str) -> Vec<Offer> {
    let spoken = language::spoken();
    let mut offers: Vec<Offer> = download::offers().into_iter().filter(|o| download::found(o.language, typed)).collect();
    offers.sort_by_key(|o| (o.state == State::Wanted, o.language.code != spoken, o.language.english.to_lowercase()));
    offers
}

pub fn pick_first(typed: &str) {
    if let Some(offer) = found(typed).iter().find(|o| o.state != State::Wanted) {
        language::set(&offer.language.code);
    }
}

// A chat bubble from the language itself. It's yours, and coloured like yours, once you use it.
fn hello(text: &str, mine: bool, quiet: bool) -> gpui::Div {
    let (tight, round) = (px(4.0), px(16.0));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(HELLO_W))
        .h(px(36.0))
        .rounded(round)
        .map(|d| if mine { d.rounded_br(tight).bg(rgb(t::ACCENT)).text_color(rgb(t::ON_ACCENT)) } else { d.rounded_bl(tight).bg(rgb(if quiet { t::NEUTRAL_5 } else { t::NEUTRAL_7 })).text_color(rgb(if quiet { t::MUTED } else { t::TEXT })) })
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .font_family(t::font_body_semibold())
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_string())
}

fn bar(percent: u8) -> gpui::Div {
    div()
        .h(px(6.0))
        .my(px(7.0))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_8))
        .child(div().h_full().rounded_full().bg(rgb(t::ACCENT)).w(gpui::relative(f32::from(percent.max(3)) / 100.0)))
}

fn row(offer: &Offer, chosen: &str, cx: &mut Context<Client>) -> AnyElement {
    let l = offer.language;
    let (code, name) = (l.code.as_str(), l.name.as_str());
    let used = gryt_core::lang::code() == code;
    let wanted = offer.state == State::Wanted;
    let greeting = if l.hello.is_empty() { code } else { &l.hello };
    let small = |text: String, colour: u32| div().text_size(px(13.0)).line_height(px(20.0)).text_color(rgb(colour)).truncate().child(text);
    let under = match offer.state {
        State::Getting(percent) => bar(percent),
        State::Failed => small(tr("Couldn't download it. Try again.").into(), t::DANGER_11),
        _ if used => small(trf!("{language} \u{b7} In use", language = l.english), t::ACCENT_11),
        _ if l.percent < 100 => small(trf!("{language} \u{b7} {percent}% translated", language = l.english, percent = l.percent), t::MUTED),
        _ => small(l.english.clone(), t::MUTED),
    };
    let amount = match offer.state {
        State::Getting(percent) => trf!("{percent}%", percent),
        State::Here | State::Wanted => String::new(),
        _ => download::size_text(l),
    };
    let glyph = match offer.state {
        State::Here => icons::icon(icons::CHECK_CIRCLE_FILL, 24.0, t::SUCCESS_11),
        State::Getting(_) => icons::icon(icons::ARROW_CIRCLE_DOWN_FILL, 24.0, t::ACCENT_11),
        State::Failed => icons::icon(icons::WARNING_CIRCLE_FILL, 24.0, t::DANGER_11),
        State::Wanted => icons::icon(icons::ARROW_CIRCLE_UP_RIGHT_FILL, 24.0, t::MUTED),
        State::Away => icons::icon(icons::ARROW_CIRCLE_DOWN_FILL, 24.0, t::MUTED),
    };
    let says = match offer.state {
        State::Here => trf!("Use {language}", language = name),
        State::Wanted => trf!("Help translate Gryt into {language}", language = l.english),
        _ => trf!("Download {language}, {size}", language = name, size = download::size_text(l)),
    };
    let remove = (offer.state == State::Here).then(|| {
        ui::icon_button(gpui::SharedString::from(format!("language-remove-{code}")), ui::Tone::Danger, ui::Size::Small)
            .aria_label(trf!("Delete {language}", language = name))
            .tooltip(ui::tip(tr("Delete")))
            .child(icons::icon(icons::TRASH_FILL, 20.0, t::MUTED))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_release(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                language::remove(code);
                cx.notify();
            }))
    });
    let face = div()
        .id(gpui::SharedString::from(format!("language-{code}")))
        .role(gpui::Role::Button)
        .aria_label(says)
        .flex()
        .items_center()
        .gap_4()
        .flex_none()
        .h(px(ROW))
        .pl_3()
        .pr(px(6.0))
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .child(hello(greeting, used || (chosen == code && matches!(offer.state, State::Getting(_))), wanted))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(div().text_size(px(t::TEXT_BASE)).line_height(px(22.0)).font_family(t::font_body_semibold()).font_weight(FontWeight::SEMIBOLD).truncate().child(name))
                .child(under),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap_3()
                .child(div().text_size(px(13.0)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(amount))
                .children(remove)
                .child(glyph),
        );
    crate::fade::over(face, rgba(t::NEUTRAL_A3), None)
        .on_release(cx.listener(move |_, _, _, cx| {
            if wanted {
                return cx.open_url(GUIDE);
            }
            language::set(code);
            cx.notify();
        }))
        .into_any_element()
}

fn heading(after: bool) -> AnyElement {
    div()
        .flex_none()
        .px_3()
        .pb_1()
        .pt(px(if after { 16.0 } else { 4.0 }))
        .text_size(px(13.0))
        .line_height(px(20.0))
        .font_family(t::font_body_semibold())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(t::MUTED))
        .child(tr("Needs translators"))
        .into_any_element()
}

fn help(id: &'static str, label: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .text_color(rgb(t::ACCENT_11))
        .underline()
        .cursor_pointer()
        .child(label)
        .on_release(|_, _, cx| cx.open_url(GUIDE))
}

fn nothing(height: f32) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .flex_none()
        .h(px(height))
        .child(gpui::img(crate::first_run::logo()).size(px(72.0)).rounded_full())
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(div().text_size(px(t::TEXT_BASE)).line_height(px(22.0)).font_family(t::font_body_semibold()).font_weight(FontWeight::SEMIBOLD).child(tr("Not translated yet")))
                .child(help("language-help-missing", tr("Be the one who translates it"))),
        )
        .into_any_element()
}

pub fn dialog(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !OPEN.load(Ordering::Relaxed) {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |_, _, _| close());
    let typed = c.language_search.read(cx).text().to_string();
    // A new search starts at the top of its list.
    let scroll = SCROLL.with_borrow_mut(|(handle, last)| {
        if *last != typed {
            handle.set_offset(gpui::point(px(0.0), px(0.0)));
            last.clone_from(&typed);
        }
        handle.clone()
    });
    let chosen = language::choice();
    let offers = found(&typed);
    // As tall as the whole list, so the window stays put while you search.
    let height = (download::offers().len() as f32 * (ROW + GAP)).clamp(ROW * 3.5, LIST);
    let list = if offers.is_empty() { vec![nothing(height)] } else {
        let first = offers.iter().position(|o| o.state == State::Wanted);
        let mut rows: Vec<AnyElement> = offers.iter().map(|o| row(o, &chosen, cx)).collect();
        if let Some(first) = first {
            rows.insert(first, heading(first > 0));
        }
        rows
    };
    let popup = div()
        .id("language-add")
        .flex()
        .flex_col()
        .w(px(480.0))
        .max_w_full()
        .pt_5()
        .pb_4()
        .rounded(px(t::radius_surface()))
        .map(ui::dialog)
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_5()
                .child(div().text_size(px(t::TEXT_XL)).line_height(px(28.0)).font_family(t::font_body_bold()).font_weight(FontWeight::BOLD).child(tr(TITLE)))
                .child(ui::icon_button("language-close", ui::Tone::Ghost, ui::Size::Small).mr(px(-8.0)).aria_label(tr("Close")).child(icons::icon(icons::X_BOLD, 16.0, t::MUTED)).on_release(cx.listener(|_, _, _, cx| {
                    close();
                    cx.notify();
                }))),
        )
        .child(div().px_5().pt_4().pb_3().child(c.language_search.clone()))
        .child(div().relative().flex().flex_col().min_h_0().child(div().id("language-add-list").flex().flex_col().gap(px(GAP)).pl_2().pr(px(14.0)).h(px(height)).overflow_y_scroll().children(list).track_scroll(&scroll)).children(ui::scrollbar_inset("language-add-list", &scroll, t::radius_surface())))
        .children((!offers.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .mx_5()
                .mt_3()
                .pt_4()
                .border_t_1()
                .border_color(rgb(t::BORDER))
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .child(div().text_color(rgb(t::MUTED)).child(tr("Yours isn't here?")))
                .child(help("language-help", tr(HELP)))
        }));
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
