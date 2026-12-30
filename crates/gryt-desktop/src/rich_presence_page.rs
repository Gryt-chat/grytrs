use gryt_core::lang::tr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use gpui::{AnyElement, Context, div, prelude::*, px};
use crate::ui::Release;
use gryt_core::rich_presence::SeenApp;
use gryt_core::rich_presence_page as copy;

use crate::theme::rgb;
use crate::{Client, game_detect, icons, rich_presence as rp, theme as t, ui};

static HOW_OPEN: AtomicBool = AtomicBool::new(false);
static DETECT_HOW_OPEN: AtomicBool = AtomicBool::new(false);
static HELPER_HOW_OPEN: AtomicBool = AtomicBool::new(false);
static LOG_OPEN: AtomicBool = AtomicBool::new(false);
static LOG_REFRESHED: AtomicI64 = AtomicI64::new(0);
const LOG_REFRESH_MS: i64 = 2_000;
static EDITING: Mutex<Option<String>> = Mutex::new(None);

fn muted(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(text.into()))
}

fn disclosure(id: &'static str, label: &'static str, open: &'static AtomicBool, body: Vec<&'static str>, cx: &mut Context<Client>) -> AnyElement {
    let on = open.load(Ordering::Relaxed);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .text_color(rgb(t::MUTED))
                .child(icons::icon(if on { icons::CARET_DOWN_FILL } else { icons::CARET_RIGHT_FILL }, 10.0, t::MUTED))
                .child(label)
                .on_release(cx.listener(move |_, _, _, cx| {
                    open.fetch_xor(true, Ordering::Relaxed);
                    cx.notify();
                })),
        )
        .children(on.then(|| div().flex().flex_col().gap_1().mt_1().children(body.into_iter().map(muted))))
        .into_any_element()
}

fn heading(text: &'static str, medium: bool) -> gpui::Div {
    let d = div().text_size(px(t::TEXT_SM)).line_height(px(20.0));
    if medium {
        d.font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(text))
    } else {
        d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift(text))
    }
}

fn small_button(id: impl Into<gpui::ElementId>, label: &'static str, tone: ui::Tone, cx: &mut Context<Client>, on: impl Fn(&mut Client, &mut Context<Client>) + 'static) -> crate::fade::Fade {
    ui::button(id, tone, ui::Size::XSmall).child(label).on_release(cx.listener(move |this, _, _, cx| {
        on(this, cx);
        cx.notify();
    }))
}

fn toggle_hidden(app: &SeenApp, hidden: &[SeenApp]) {
    let next: Vec<SeenApp> = if hidden.iter().any(|h| h.id == app.id) { hidden.iter().filter(|h| h.id != app.id).cloned().collect() } else { hidden.iter().cloned().chain([app.clone()]).collect() };
    rp::set_hidden(&next);
}

fn start_naming(c: &Client, id: &str, current: &str, cx: &mut Context<Client>) {
    *EDITING.lock().expect("presence page") = Some(id.to_string());
    let current = current.to_string();
    c.rp_name.update(cx, |f, cx| f.set_text_quietly(current, cx));
}

fn save_naming(c: &mut Client, cx: &mut Context<Client>) {
    let Some(id) = EDITING.lock().expect("presence page").take() else { return };
    let name = c.rp_name.read(cx).text().to_string();
    rp::set_name(&id, &name);
}

fn app_row(c: &Client, i: usize, app: &SeenApp, hidden: &[SeenApp], names: &std::collections::BTreeMap<String, String>, cx: &mut Context<Client>) -> AnyElement {
    let is_hidden = hidden.iter().any(|h| h.id == app.id);
    let own = names.get(&app.id).cloned();
    let label = own.clone().or_else(|| app.name.clone()).unwrap_or_else(|| copy::unknown_app(&app.id));
    let editing = EDITING.lock().expect("presence page").as_deref() == Some(app.id.as_str());
    let can_name = app.name.is_none() || own.is_some();
    let mut row = div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_3))
        .child(div().flex_1().min_w_0().truncate().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(label));
    if is_hidden {
        row = row.child(muted(copy::HIDDEN));
    }
    if editing {
        row = row.child(div().w(px(160.0)).child(c.rp_name.clone())).child(small_button(("rp-name-save", i), tr("Save"), ui::Tone::Primary, cx, save_naming));
    } else if can_name {
        let (id, current) = (app.id.clone(), own.clone().unwrap_or_default());
        row = row.child(small_button(("rp-name", i), if own.is_some() { tr(copy::RENAME) } else { tr(copy::NAME_IT) }, ui::Tone::Neutral, cx, move |c, cx| start_naming(c, &id, &current, cx)));
        if let Some(name) = own {
            let id = app.id.clone();
            row = row.child(small_button(("rp-suggest", i), tr(copy::SUGGEST), ui::Tone::Neutral, cx, move |_, cx| cx.open_url(&copy::suggest_url(&id, &name))));
        }
    }
    let (app, all) = (app.clone(), hidden.to_vec());
    row.child(small_button(("rp-hide", i), if is_hidden { tr(copy::SHOW) } else { tr(copy::HIDE) }, ui::Tone::Neutral, cx, move |_, _| toggle_hidden(&app, &all))).into_any_element()
}

fn log_view(cx: &mut Context<Client>) -> AnyElement {
    let (log, _) = rp::log_and_seen();
    let open = LOG_OPEN.load(Ordering::Relaxed);
    let body = if log.is_empty() {
        muted(tr(copy::LOG_EMPTY)).into_any_element()
    } else {
        crate::ui::with_bar("rp-log", div()
            .id("rp-log")
            .flex()
            .flex_col()
            .gap_0p5()
            .p_2()
            .max_h(px(220.0))
            .overflow_y_scroll()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::NEUTRAL_3))
            .font_family(t::font_mono())
            .children(log.iter().rev().map(|e| {
                let name = e.app_id.as_ref().map(|id| e.name.clone().unwrap_or_else(|| copy::unknown_app(id)));
                let line = format!("{} {}{}", clock(e.at), name.map(|n| format!("{n} ")).unwrap_or_default(), e.text);
                div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(line)
            })))
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id("rp-log-toggle")
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .text_color(rgb(t::MUTED))
                .child(icons::icon(if open { icons::CARET_DOWN_FILL } else { icons::CARET_RIGHT_FILL }, 10.0, t::MUTED))
                .child(tr(copy::RECEIVES))
                .on_release(cx.listener(|_, _, _, cx| {
                    LOG_OPEN.fetch_xor(true, Ordering::Relaxed);
                    cx.notify();
                })),
        )
        .children(open.then(|| div().mt_1().child(body)))
        .into_any_element()
}

fn clock(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at).map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string()).unwrap_or_default()
}

fn detection(cx: &mut Context<Client>) -> AnyElement {
    let on = game_detect::enabled();
    let rows = game_detect::answer_rows();
    div()
        .flex()
        .flex_col()
        .gap_1()
        .px_2()
        .py_2()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_3))
        .child(heading(tr(copy::DETECT_TITLE), true))
        .child(muted(tr(copy::DETECT_TEXT)))
        .child(disclosure("rp-detect-how", tr(gryt_core::watched_programs::HOW_IT_WORKS), &DETECT_HOW_OPEN, vec![tr(copy::DETECT_HOW_1), tr(copy::DETECT_HOW_2)], cx))
        .child(div().flex().items_center().gap_2().mt_1().child(small_button("rp-detect", if on { tr(copy::TURN_OFF) } else { tr(copy::TURN_ON) }, if on { ui::Tone::Neutral } else { ui::Tone::Primary }, cx, move |_, _| game_detect::set_enabled(!on))))
        .children((!rows.is_empty()).then(|| {
            div().flex().flex_col().gap_1().mt_1().children(rows.into_iter().enumerate().map(|(i, (id, name, shown))| {
                let (a, b, label) = (id.clone(), id.clone(), name.unwrap_or_else(|| copy::unknown_app(&id)));
                let icon = match gryt_core::activity::game_icon_url(Some(&id), None).and_then(|url| crate::images::cache().get(&url)) {
                    Some(image) => gpui::img(image).flex_none().size(px(20.0)).rounded(px(4.0)).into_any_element(),
                    None => icons::icon(icons::GAME_CONTROLLER_FILL, 20.0, t::MUTED),
                };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(px(t::radius_md()))
                    .bg(rgb(t::NEUTRAL_4))
                    .child(icon)
                    .child(div().flex_1().min_w_0().truncate().text_size(px(t::TEXT_SM)).line_height(px(20.0)).child(label))
                    .child(muted(tr(if shown { copy::SHOWN } else { copy::NEVER_SHOWN })))
                    .child(small_button(("rp-answer", i), if shown { tr(copy::DONT_SHOW) } else { tr(copy::SHOW) }, ui::Tone::Neutral, cx, move |_, _| game_detect::answer(&a, Some(if shown { "hide" } else { "show" }))))
                    .child(small_button(("rp-forget", i), tr(copy::REMOVE), ui::Tone::Neutral, cx, move |_, _| game_detect::answer(&b, None)))
            }))
        }))
        .into_any_element()
}

fn helper_box(cx: &mut Context<Client>) -> AnyElement {
    let enabled = rp::helper_enabled_at().is_some();
    let line = copy::helper_state_line(enabled, enabled && rp::helper_needs_approval(), rp::helper_error().as_deref());
    div()
        .flex()
        .flex_col()
        .gap_1()
        .px_2()
        .py_2()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_3))
        .child(heading(tr(copy::HELPER_TITLE), true))
        .child(disclosure("rp-helper-how", tr("How it works"), &HELPER_HOW_OPEN, vec![tr(copy::HELPER_ABOUT), tr(copy::HELPER_COST)], cx))
        .children(line.map(|(text, warn)| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(if warn { t::WARNING_11 } else { t::MUTED })).child(ui::lift(text))))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .mt_1()
                .child(small_button("rp-helper", if enabled { tr(copy::HELPER_TURN_OFF) } else { tr(copy::HELPER_TURN_ON) }, if enabled { ui::Tone::Neutral } else { ui::Tone::Primary }, cx, move |_, _| rp::turn_helper(!enabled)))
                .children(enabled.then(|| muted(tr(copy::HELPER_OFF_NOTE)))),
        )
        .into_any_element()
}

pub fn section(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    if rp::consent().is_none() {
        return Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading(tr(copy::TITLE), false))
                .child(muted(tr(copy::ASK)))
                .child(disclosure("rp-how", tr(gryt_core::watched_programs::HOW_IT_WORKS), &HOW_OPEN, vec![tr(copy::HOW_1), tr(copy::HOW_2)], cx))
                .child(div().flex().items_center().gap_2().mt_1().child(small_button("rp-on", tr(copy::TURN_ON), ui::Tone::Primary, cx, |_, _| rp::set_consent(true))))
                .into_any_element(),
        );
    }
    let (state, holder) = rp::socket();
    let line = copy::socket_line(state, holder.as_ref().map(|h| (h.name.as_str(), h.is_discord)));
    let hidden = rp::hidden();
    let names = rp::names();
    let (_, seen) = rp::log_and_seen();
    let apps: Vec<SeenApp> = seen.iter().cloned().chain(hidden.iter().filter(|h| !seen.iter().any(|s| s.id == h.id)).cloned()).collect();
    let current = rp::card();
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading(tr(copy::TITLE), false))
            .children((!line.text.is_empty()).then(|| {
                let mut d = div().flex().flex_col().gap_1().rounded(px(t::radius_md())).px_2().py_1();
                if line.warn {
                    d = d.bg(rgb(t::WARNING_3)).text_color(rgb(t::WARNING_11));
                }
                d.child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(if line.warn { t::WARNING_11 } else { t::MUTED })).child(ui::lift(line.text.clone())))
                    .children(line.fix.clone().map(|fix| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(fix))))
                    .children((holder.as_ref().is_some_and(|h| h.is_discord) && rp::helper_offered() && rp::helper_enabled_at().is_none()).then(|| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mt_1()
                            .child(small_button("rp-helper-hint", tr(copy::HELPER_TURN_ON), ui::Tone::Primary, cx, |_, _| rp::turn_helper(true)))
                            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(ui::lift(tr(copy::HELPER_WARNING_HINT))))
                    }))
            }))
            .children(current.map(|card| muted(format!("{} {}{}", tr(copy::SHOWING_NOW), card.name, card.details.as_deref().map(|d| format!(", {d}")).unwrap_or_default()))))
            .children((!apps.is_empty()).then(|| div().flex().flex_col().gap_1().children(apps.iter().enumerate().map(|(i, app)| app_row(c, i, app, &hidden, &names, cx)))))
            .child(log_view(cx))
            .child(detection(cx))
            .children(rp::helper_offered().then(|| helper_box(cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mt_2()
                    .child(small_button("rp-off", tr(copy::TURN_OFF), ui::Tone::Neutral, cx, |_, _| rp::set_consent(false)))
                    .child(muted(tr(copy::TURN_OFF_TEXT))),
            )
            .into_any_element(),
    )
}

pub fn tick_log() {
    let now = rp::now_ms();
    if LOG_OPEN.load(Ordering::Relaxed) && now - LOG_REFRESHED.load(Ordering::Relaxed) >= LOG_REFRESH_MS {
        LOG_REFRESHED.store(now, Ordering::Relaxed);
        crate::wake();
    }
}

pub fn sync(c: &Client) {
    let (state, holder) = rp::socket();
    let Some(holder) = holder.filter(|h| h.is_discord && state == gryt_core::rich_presence_page::Socket::Yielded) else { return };
    let Some(stamp) = rp::consent() else { return };
    if crate::local_store::get_item(copy::HELD_NOTICE_KEY).as_deref() == Some(stamp.as_str()) {
        return;
    }
    crate::local_store::set_item(copy::HELD_NOTICE_KEY, stamp);
    let mut toast = crate::toasts::line("rich-presence-held", copy::held_notice(&holder.name), crate::toasts::Tone::Plain, rp::now_ms());
    toast.until += 12_000 - crate::toasts::DEFAULT_MS;
    crate::toasts::push(&mut c.shared.lock().expect("ui state"), toast);
}

pub fn verb(c: &mut Client, rest: &str, window: &mut gpui::Window, cx: &mut Context<Client>) {
    match rest.split_once(' ').unwrap_or((rest, "")) {
        ("how", _) => drop(HOW_OPEN.fetch_xor(true, Ordering::Relaxed)),
        ("log", _) => drop(LOG_OPEN.fetch_xor(true, Ordering::Relaxed)),
        ("detect-how", _) => drop(DETECT_HOW_OPEN.fetch_xor(true, Ordering::Relaxed)),
        ("edit", id) => {
            let current = rp::names().remove(id.trim()).unwrap_or_default();
            start_naming(c, id.trim(), &current, cx);
        }
        ("type", text) => {
            let text = text.to_string();
            c.rp_name.update(cx, |f, cx| f.set_text(text, window, cx));
        }
        ("save", _) => save_naming(c, cx),
        _ => {}
    }
    cx.notify();
}
