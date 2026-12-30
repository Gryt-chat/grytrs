use gryt_core::lang::{Msg, msg, tr};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnimationExt, AnyElement, Context};
use gryt_core::theme::document::GrytTheme;
use gryt_core::theme::library::{name_of, same, shared_line, theme_in, APPLIED, APPLY, IN_USE, NO_THEME, NO_THEME_TITLE, SAVE, SAVED};

use crate::theme::rgb;
use crate::ui::Release;
use crate::{icons, theme as t, ui, Client};

const COPIED_MS: i64 = 1_500;

pub const PREVIEWING: Msg = msg("Previewing");
pub const REVERT: Msg = msg("Revert");
pub const REVERT_TIP: Msg = msg("Revert (Esc)");
pub const PREVIEW: Msg = msg("Preview");

struct Trial {
    url: String,
    name: String,
    theme: GrytTheme,
}

static TRIAL: Mutex<Option<Trial>> = Mutex::new(None);
static COPIED: Mutex<Option<(String, i64)>> = Mutex::new(None);

pub fn trial() -> Option<GrytTheme> {
    TRIAL.lock().expect("theme trial").as_ref().map(|t| t.theme.clone())
}

pub fn previewing() -> bool {
    TRIAL.lock().expect("theme trial").is_some()
}

pub fn preview(url: &str, theme: GrytTheme) {
    *TRIAL.lock().expect("theme trial") = Some(Trial { url: url.into(), name: name_of(&theme), theme });
    crate::appearance::refresh();
}

pub fn revert() {
    if TRIAL.lock().expect("theme trial").take().is_some() {
        crate::appearance::refresh();
    }
}

fn save(theme: &GrytTheme) {
    let now = crate::now_ms() as u64;
    let id = gryt_core::theme::saved::new_id(now, (now % 9973) as f64 / 9973.0);
    let mut saved = crate::theme_library::saved();
    saved.save(id, &name_of(theme), theme, now as f64);
    crate::theme_library::store(&saved);
}

pub fn keep() {
    let Some(trial) = TRIAL.lock().expect("theme trial").take() else { return };
    match saved_id(&trial.theme) {
        Some(id) => crate::theme_library::use_theme(Some(&id)),
        None => save(&trial.theme),
    }
}

fn saved_id(theme: &GrytTheme) -> Option<String> {
    gryt_core::theme::library::saved_id(&crate::theme_library::saved(), theme)
}

fn in_use(theme: &GrytTheme) -> bool {
    crate::theme_library::saved().active_theme().is_some_and(|a| same(a, theme))
}

// The strip across the top of the window while a shared theme is on trial.
pub fn bar(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (name, url) = TRIAL.lock().expect("theme trial").as_ref().map(|t| (t.name.clone(), t.url.clone()))?;
    let button = |id: &'static str, tone, label: &'static str| ui::button(id, tone, ui::Size::XSmall).flex_none().min_h(px(28.0)).px(px(12.0)).text_size(px(13.0)).child(ui::lift(label));
    let enter = gpui::Animation::new(t::once(std::time::Duration::from_millis(t::DUR_SPRING_MS))).with_easing(t::ease_spring);
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(crate::service_banner::HEIGHT))
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .pl_4()
            .pr(px(6.0))
            .py(px(6.0))
            .bg(rgb(t::SURFACE_RAISED))
            .border_b_1()
            .border_color(rgb(t::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w(px(0.0))
                    .text_size(px(t::TEXT_SM))
                    .text_color(rgb(t::MUTED))
                    .child(icons::icon(icons::PALETTE_FILL, 16.0, t::ACCENT))
                    .child(tr(PREVIEWING))
                    .child(div().truncate().text_color(rgb(t::TEXT)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(name)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap_1p5()
                    .child(button("theme-trial-revert", ui::Tone::Neutral, tr(REVERT)).tooltip(ui::tip(tr(REVERT_TIP))).on_release(cx.listener(|_, _, _, cx| {
                        revert();
                        cx.refresh_windows();
                    })))
                    .child(button("theme-trial-keep", ui::Tone::Primary, tr(SAVE)).on_release(cx.listener(|_, _, _, cx| {
                        keep();
                        cx.refresh_windows();
                    }))),
            )
            .with_animation(gpui::ElementId::Name(format!("theme-trial-{url}").into()), enter, |d, v| d.opacity(v.clamp(0.0, 1.0)).top(px(-6.0 * (1.0 - v))))
            .into_any_element(),
    )
}

fn copy(key: String, url: String, cx: &mut Context<Client>) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
    *COPIED.lock().expect("copied") = Some((key, crate::now_ms()));
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(COPIED_MS as u64)).await;
        crate::wake();
    })
    .detach();
    cx.notify();
}

pub fn card(ix: usize, n: usize, url: &str, who: Option<&str>, mine: bool, cx: &mut Context<Client>) -> AnyElement {
    let width = crate::chat::room(crate::invite_card::WIDTH);
    let shell = || {
        div()
            .id(("theme-card", (ix * 8 + n) as u64))
            .w(px(width + 2.0))
            .flex_none()
            .rounded(px(t::radius_md()))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(t::NEUTRAL_5))
            .bg(rgb(t::SURFACE))
            .text_color(rgb(t::TEXT))
    };
    let title = |s: String| div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).truncate().child(s);
    let muted = || div().flex().items_center().gap_1p5().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED));

    let Some(theme) = theme_in(url) else {
        return shell()
            .child(div().h(px(64.0)).w_full().bg(rgb(t::NEUTRAL_4)).opacity(0.5))
            .child(div().flex().flex_col().px_4().pt(px(14.0)).pb_4().child(title(tr(NO_THEME_TITLE).into())).child(muted().child(tr(NO_THEME))))
            .into_any_element();
    };
    let trying = TRIAL.lock().expect("theme trial").as_ref().is_some_and(|t| t.url == url);
    let using = !trying && in_use(&theme);
    let saved = !trying && !using && saved_id(&theme).is_some();
    let state = if using { tr(IN_USE) } else if saved { tr(SAVED) } else { "" };
    let status = if trying { muted().child(div().size(px(8.0)).rounded_full().bg(rgb(t::ACCENT))).child(tr(PREVIEWING)) } else { muted().child(shared_line(who, mine, state)) };

    let key = format!("{ix}:{n}:{url}");
    let copied = COPIED.lock().expect("copied").as_ref().is_some_and(|(k, at)| *k == key && crate::now_ms() - at < COPIED_MS);
    let nth = (ix * 8 + n) as u64;
    let copy_button = {
        let url = url.to_string();
        ui::button(("theme-copy", nth), ui::Tone::Neutral, ui::Size::Medium)
            .gap_2()
            .child(icons::icon(icons::COPY_FILL, 16.0, t::TEXT))
            .child(ui::lift(if copied { tr("Copied") } else { tr("Copy link") }))
            .on_release(cx.listener(move |_, _, _, cx| copy(key.clone(), url.clone(), cx)))
    };
    let label = if using { tr(APPLIED) } else if saved { tr(APPLY) } else { tr(PREVIEW) };
    let main = ui::button(("theme-main", nth), ui::Tone::Primary, ui::Size::Medium).flex_1().child(ui::lift(label));
    let main_button = if trying || using {
        ui::off(main)
    } else {
        let (url, theme) = (url.to_string(), theme.clone());
        main.on_release(cx.listener(move |_, _, _, cx| {
            if saved {
                if let Some(id) = saved_id(&theme) {
                    crate::theme_library::use_theme(Some(&id));
                }
            } else {
                preview(&url, theme.clone());
            }
            cx.refresh_windows();
        }))
    };

    shell()
        .child(crate::theme_library::card_preview(&theme, width + 2.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .px_4()
                .pt(px(14.0))
                .pb_4()
                .child(div().flex().flex_col().min_w(px(0.0)).child(title(name_of(&theme))).child(status))
                .child(div().flex().gap_2().child(main_button).child(copy_button)),
        )
        .into_any_element()
}
