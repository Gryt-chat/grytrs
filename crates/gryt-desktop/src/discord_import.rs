use gryt_core::lang::msg;
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::discord_import as di;
use gryt_core::lang::tr;

#[derive(Debug, Clone, Default)]
pub struct Dialog {
    pub step: u8,
    pub dms: Vec<di::Dm>,
    pub picked: Option<String>,
    pub error: Option<String>,
    pub plan: Option<di::Plan>,
    pub links_until: Option<i64>,
}

const DESKTOP: bool = true;

struct Local;

impl di::Dates for Local {
    fn when(&self, ms: i64) -> String {
        crate::locale_skeleton(ms, "EEEMMMdjjmm", tr("{wday}, {mon} {day}, {hh}:{minute} {ampm}"))
    }
    fn time(&self, ms: i64) -> String {
        crate::locale_skeleton(ms, "jjmm", tr("{hh}:{minute} {ampm}"))
    }
    fn month_year(&self, ms: i64) -> String {
        crate::locale_skeleton(ms, "yMMM", tr("{mon} {year}"))
    }
    fn day_month_year(&self, ms: i64) -> String {
        crate::locale_skeleton(ms, "yMMMd", tr("{mon} {day}, {year}"))
    }
}

fn hint(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(13.0)).line_height(px(13.0 * 1.45)).text_color(rgb(t::NEUTRAL_11)).child(text.into())
}

fn error_hint(text: impl Into<gpui::SharedString>) -> gpui::Div {
    hint(text).text_color(rgb(t::DANGER_11))
}

fn text(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(14.0)).line_height(px(14.0 * 1.45)).text_color(rgb(t::NEUTRAL_12)).child(text.into())
}

fn title(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .mt(px(4.0))
        .text_size(px(22.0))
        .font_family(t::font_body_extrabold())
        .font_weight(gpui::FontWeight::EXTRA_BOLD)
        .child(text.into())
}

fn rich((text, bold): &di::Rich) -> gpui::StyledText {
    let mut bold = bold.clone();
    bold.sort_by_key(|r| r.start);
    let weight = gpui::HighlightStyle { font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() };
    gpui::StyledText::new(text.clone())
        .with_highlights(bold.iter().map(|r| (r.clone(), weight)).collect::<Vec<_>>())
        .with_font_family_overrides(bold.into_iter().map(|r| (r, t::font_body_bold().into())).collect::<Vec<_>>())
}

// The bold parts bold, and something quieter after them.
pub fn rich_and<S: AsRef<str>>(parts: &[(S, bool)], quiet: &str) -> gpui::StyledText {
    let mut s = String::new();
    let mut bold = Vec::new();
    for (piece, is_bold) in parts {
        let start = s.len();
        s.push_str(piece.as_ref());
        if *is_bold {
            bold.push((start..s.len(), t::font_body_bold().into()));
        }
    }
    let weights = bold
        .iter()
        .map(|(r, _)| {
            (r.clone(), gpui::HighlightStyle { font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() })
        })
        .chain((!quiet.is_empty()).then(|| (s.len()..s.len() + quiet.len(), gpui::HighlightStyle { color: Some(rgb(t::MUTED).into()), ..Default::default() })))
        .collect::<Vec<_>>();
    s.push_str(quiet);
    gpui::StyledText::new(s).with_highlights(weights).with_font_family_overrides(bold)
}

fn steps(list: Vec<di::Rich>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .text_size(px(14.0))
        .line_height(px(21.0))
        .text_color(rgb(t::NEUTRAL_12))
        .children(list.iter().enumerate().map(|(i, parts)| {
            div()
                .flex()
                .items_start()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(24.0))
                        .rounded(px(999.0))
                        .bg(rgb(t::ACCENT_3))
                        .text_color(rgb(t::ACCENT_11))
                        .text_size(px(13.0))
                        .font_family(t::font_body_extrabold())
                        .child(format!("{}", i + 1)),
                )
                .child(div().flex_1().min_w_0().child(rich(parts)))
        }))
}

fn letter(name: &str, size: f32, text_px: f32) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(size / 2.0))
        .bg(rgb(t::NEUTRAL_5))
        .text_size(px(text_px))
        .font_family(t::font_body_extrabold())
        .text_color(rgb(t::NEUTRAL_11))
        .child(name.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default())
}

fn popup(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(14.0))
        .w(px(512.0))
        .max_w_full()
        .max_h(px(784.0))
        .overflow_y_scroll()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
}

fn backdrop(id: &'static str, inner: impl IntoElement) -> AnyElement {
    crate::ui::scrim(id)
        .child(inner)
        .into_any_element()
}

fn close_button(id: &'static str, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    ui::icon_button(id, ui::Tone::Ghost, ui::Size::XSmall)
        .aria_label(tr("Close"))
        .child(icons::icon(icons::X_REGULAR, 16.0, t::MUTED))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                on(this);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn button(
    id: &'static str,
    tone: ui::Tone,
    label: impl Into<gpui::SharedString>,
    enabled: bool,
    on: impl Fn(&mut Client, &mut gpui::Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    ui::button(id, tone, ui::Size::Small)
        .map(|b| if !enabled { crate::ui::off(b) } else { b })
        .child(crate::ui::lift(label.into()))
        .on_release(
            cx.listener(move |this, _, window, cx| {
                if enabled {
                    on(this, window, cx);
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

pub(crate) fn peer_name(view: &Shared) -> String {
    let open = view.dm_open.clone().unwrap_or_default();
    crate::dm_feeds::store()
        .all()
        .into_iter()
        .find(|e| e.conversation.conversation_id == open)
        .and_then(|e| e.conversation.other)
        .map(|o| o.nickname)
        .unwrap_or_else(|| "them".into())
}

pub fn dialog(
    view: &Shared,
    query: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let d = view.discord_dialog.as_ref()?;
    let peer = peer_name(view);
    let now = crate::now_ms();

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(div().flex().gap(px(6.0)).children((1..=3u8).map(|n| {
            div()
                .h(px(8.0))
                .w(px(if n == d.step { 22.0 } else { 8.0 }))
                .rounded(px(999.0))
                .bg(rgb(if n <= d.step { t::ACCENT_9 } else { t::NEUTRAL_6 }))
        })))
        .child(close_button("discord-close", |c| c.close_discord_dialog(), cx));

    let (text, at) = gryt_core::spans!(di::DROP, drop = tr(di::DROP_BOLD), choose = tr(di::DROP_LINK));
    let body: Vec<AnyElement> = match d.step {
        1 => vec![
            title(di::get_title(&peer)).into_any_element(),
            hint(tr(di::GET_HINT)).into_any_element(),
            steps(di::get_steps()).into_any_element(),
            div()
                .id("discord-drop")
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .h(px(120.0))
                .rounded(px(16.0))
                .border(px(1.5))
                .border_dashed()
                .border_color(rgb(t::NEUTRAL_7))
                .text_size(px(14.0))
                .text_color(rgb(t::NEUTRAL_11))
                .cursor_pointer()
                .hover(|h| h.border_color(rgb(t::ACCENT_9)).text_color(rgb(t::NEUTRAL_12)))
                .child(icons::icon(icons::UPLOAD_SIMPLE_REGULAR, 24.0, t::NEUTRAL_11))
                .child(
                    gpui::StyledText::new(text)
                        .with_font_family_overrides(vec![(at[0].clone(), t::font_body_bold().into())])
                        .with_highlights(vec![(
                            at[1].clone(),
                            gpui::HighlightStyle {
                                color: Some(rgb(t::ACCENT_11).into()),
                                underline: Some(gpui::UnderlineStyle {
                                    thickness: px(1.0),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                        )]),
                )
                .on_release(
                    cx.listener(|this, _, _, cx| crate::discord_job::choose_package(this.shared.clone(), cx)),
                )
                .into_any_element(),
            div().children(d.error.clone().map(error_hint)).into_any_element(),
            div()
                .flex()
                .justify_end()
                .child(button("discord-cancel", ui::Tone::Neutral, tr("Cancel"), true, |c, _, _| c.close_discord_dialog(), cx))
                .into_any_element(),
        ],
        2 => {
            let q = query.read(cx).text().to_string();
            let shown = di::filter(&d.dms, &q);
            vec![
                title(tr(di::PICK_TITLE)).into_any_element(),
                hint(di::pick_hint(d.dms.len())).into_any_element(),
                div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(query.clone()).into_any_element(),
                crate::ui::with_bar("discord-dms", div()
                    .id("discord-dms")
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .max_h(px(280.0))
                    .overflow_y_scroll()
                    .children(shown.into_iter().enumerate().map(|(ix, dm)| {
                        let on = d.picked.as_deref() == Some(dm.channel_id.as_str());
                        let id = dm.channel_id.clone();
                        div()
                            .id(("discord-dm", ix))
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .min_h(px(56.0))
                            .px(px(14.0))
                            .rounded(px(14.0))
                            .cursor_pointer()
                            .bg(rgb(if on { t::ACCENT_3 } else { t::NEUTRAL_3 }))
                            .when(on, |d| d.border(px(1.5)).border_color(rgb(t::ACCENT_9)))
                            .text_color(rgb(t::NEUTRAL_12))
                            .child(letter(&dm.name, 32.0, 14.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_family(t::font_body_bold())
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child(dm.name.clone()),
                                    )
                                    .child(hint(di::dm_line(dm))),
                            )
                            .children(on.then(|| icons::icon(icons::CHECK_REGULAR, 18.0, t::ACCENT_9)))
                            .on_release(
                                cx.listener(move |this, _, _, cx| {
                                    this.pick_discord_dm(&id);
                                    cx.notify();
                                }),
                            )
                    })))
                    .into_any_element(),
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(button("discord-back", ui::Tone::Neutral, tr("Back"), true, |c, _, _| c.discord_step(1), cx))
                    .child(button("discord-next", ui::Tone::Primary, tr("Next"), d.picked.is_some(), |c, _, _| c.discord_next(), cx))
                    .into_any_element(),
            ]
        }
        _ => match &d.plan {
            None => vec![],
            Some(plan) => {
                let expired = di::expired(plan.links_until, now);
                let facts = di::facts(plan, now, &Local);
                let rows = facts.into_iter().map(|(label, value, bad)| {
                    div()
                        .flex()
                        .justify_between()
                        .gap_3()
                        .py(px(9.0))
                        .border_t_1()
                        .border_color(rgb(t::NEUTRAL_6))
                        .text_size(px(14.0))
                        .child(div().text_color(rgb(t::NEUTRAL_11)).child(label))
                        .child(
                            div()
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_right()
                                .when(bad, |d| d.text_color(rgb(t::DANGER_11)))
                                .child(value),
                        )
                });
                vec![
                    title(di::confirm_title(&peer)).into_any_element(),
                    div().flex().flex_col().children(rows).into_any_element(),
                    div().children(expired.then(|| error_hint(tr(di::EXPIRED_HINT)))).into_any_element(),
                    div()
                        .flex()
                        .items_start()
                        .gap(px(12.0))
                        .px(px(14.0))
                        .py(px(12.0))
                        .rounded(px(14.0))
                        .bg(rgb(t::NEUTRAL_3))
                        .text_size(px(13.0))
                        .line_height(px(13.0 * 1.45))
                        .text_color(rgb(t::NEUTRAL_12))
                        .child(letter(&peer, 32.0, 12.0))
                        .child(div().flex_1().min_w_0().child(di::only_your_side(&peer)))
                        .into_any_element(),
                    hint(tr(di::FILES_HINT)).into_any_element(),
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(button("discord-back3", ui::Tone::Neutral, tr("Back"), true, |c, _, _| c.discord_step(2), cx))
                        .child(button(
                            "discord-start",
                            ui::Tone::Primary,
                            di::start_label(expired),
                            true,
                            |c, _, _| crate::discord_job::start(c.shared.clone()),
                            cx,
                        ))
                        .into_any_element(),
                ]
            }
        },
    };

    Some(backdrop("discord-dialog", crate::ui::with_bar("discord-popup", popup("discord-popup").child(header).children(body))))
}

fn shine(label: &'static str) -> impl IntoElement {
    use gpui::{linear_color_stop as stop, linear_gradient as ramp, AnimationExt};
    let (clear, lit) = (rgba(0xffffff00), rgba(0xffffff73));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .w_full()
        .flex()
        .child(div().h_full().w(gpui::relative(0.5)).bg(ramp(90.0, stop(clear, 0.0), stop(lit, 1.0))))
        .child(div().h_full().w(gpui::relative(0.5)).bg(ramp(90.0, stop(lit, 0.0), stop(clear, 1.0))))
        .with_animation(
            gpui::SharedString::from(format!("discord-shine-{label}")),
            gpui::Animation::new(std::time::Duration::from_millis(1600)).repeat().with_easing(|x| t::cubic_bezier(0.42, 0.0, 0.58, 1.0, x)),
            |d, v| d.left(gpui::relative(2.0 * v - 1.0)),
        )
}

fn bar(label: &'static str, count: di::Count, active: bool) -> gpui::Div {
    let pct = count.pct() as f32 / 100.0;
    let shining = active && count.done < count.total && !gryt_core::spring::reduced();
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(6.0))
        .child(hint("").flex().child(label).child(div().ml_auto().child(di::bar_count(count))))
        .child(
            div()
                .h(px(6.0))
                .w_full()
                .rounded(px(999.0))
                .bg(rgb(t::NEUTRAL_5))
                .overflow_hidden()
                .child(div().relative().h_full().w(gpui::relative(pct)).overflow_hidden().rounded_l_full().when(pct >= 0.995, |d| d.rounded_r_full()).bg(rgb(t::ACCENT_9)).when(shining, |d| d.child(shine(label)))),
        )
}

fn card_shell(warning: bool) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(16.0))
        .bg(rgb(if warning { t::WARNING_3 } else { t::ACCENT_3 }))
        .when(warning, |d| d.border_1().border_color(rgb(t::WARNING_7)))
}

fn heading(icon: &'static str, colour: u32, label: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(icons::icon(icon, 16.0, colour))
        .child(
            div()
                .flex_1()
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(label.into()),
        )
}

fn small(id: &'static str, tone: ui::Tone, label: &'static str, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    button(id, tone, label, true, move |c, _, _| on(c), cx)
}

pub fn card(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let state = &crate::discord_job::shown(view)?;
    let peer = peer_name(view);
    let now = crate::now_ms();
    let open_dialog = |c: &mut Client| c.open_discord_dialog();
    Some(match state {
        di::State::Done { mine, theirs, files, too_large, first_at, last_at, .. } => div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .px(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(t::NEUTRAL_11))
                            .child(tr("From Discord")),
                    )
                    .child(div().ml_auto().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(di::done_side(*theirs))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py(px(10.0))
                    .rounded(px(t::radius_md()))
                    .bg(rgb(t::NEUTRAL_3))
                    .text_size(px(13.0))
                    .child(di::done_counts(*mine, *theirs, &peer))
                    .children((*too_large > 0).then(|| div().child(di::too_large_line(*too_large))))
                    .child(div().text_color(rgb(t::MUTED)).child(di::done_span(*files, *first_at, *last_at, &Local)))
                    .child(
                        div()
                            .id("discord-details")
                            .cursor_pointer()
                            .underline()
                            .text_color(rgb(t::ACCENT_11))
                            .child(tr("View details"))
                            .on_release(
                                cx.listener(|this, _, _, cx| {
                                    this.shared.lock().expect("ui state").discord_receipt = true;
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .into_any_element(),
        di::State::Stopped { name, done, total } => card_shell(false)
            .child(heading(icons::ARCHIVE_FILL, t::ACCENT_11, msg("Import stopped").english()))
            .child(text(di::stopped_text(name, *done, *total)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(small("discord-continue", ui::Tone::Primary, tr("Continue"), open_dialog, cx))
                    .child(small("discord-dismiss", ui::Tone::Neutral, tr("Dismiss"), |c| c.dismiss_discord(), cx)),
            )
            .into_any_element(),
        di::State::Asked { by } => card_shell(false)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(letter(by, 32.0, 12.0))
                    .child(
                        div()
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(di::asked_title(by)),
                    ),
            )
            .child(text(tr(di::ASKED_TEXT)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(small("discord-add", ui::Tone::Primary, tr("Add my side"), open_dialog, cx))
                    .child(small("discord-notnow", ui::Tone::Neutral, tr("Not now"), |c| c.dismiss_discord(), cx)),
            )
            .into_any_element(),
        di::State::Missing { files, imported, links_until, .. } => card_shell(true)
            .child(heading(icons::WARNING_FILL, t::WARNING_11, di::missing_title(files - imported)))
            .child(text(di::missing_text(*links_until, *imported, now, DESKTOP, &Local)))
            .child(steps(di::missing_steps()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(small(
                        "discord-details2",
                        ui::Tone::Primary,
                        tr("View details"),
                        |c| c.shared.lock().expect("ui state").discord_receipt = true,
                        cx,
                    ))
                    .child(small("discord-drop-new", ui::Tone::Primary, tr("Drop the new package"), open_dialog, cx))
                    .child(small("discord-dismiss2", ui::Tone::Neutral, tr("Dismiss"), |c| c.dismiss_discord(), cx)),
            )
            .into_any_element(),
        di::State::Running { paused, messages, downloaded, sent, bytes_per_second, finishes_at, limited, links_until, peer_added } => {
            let paused = *paused;
            card_shell(false)
                .child(
                    heading(icons::ARCHIVE_FILL, t::ACCENT_11, di::running_title(paused)).child(
                        ui::icon_button("discord-pause", ui::Tone::Neutral, ui::Size::XSmall)
                            .aria_label(if paused { tr("Resume") } else { tr("Pause") })
                            .child(icons::icon(if paused { icons::PLAY_FILL } else { icons::PAUSE_FILL }, 14.0, t::TEXT))
                            .on_release(
                                cx.listener(|this, _, _, cx| {
                                    this.pause_discord();
                                    cx.notify();
                                }),
                            ),
                    ),
                )
                .child(bar(tr("Messages"), *messages, !paused))
                .child(bar(tr("Downloaded"), *downloaded, !paused))
                .child(bar(tr("Sent to server"), *sent, !paused))
                .children((!paused).then(|| hint(di::speed_line(*bytes_per_second, *finishes_at, *links_until, &Local))))
                .children((!paused && *limited).then(|| hint(tr(di::LIMITED))))
                .children((!peer_added).then(|| hint(di::only_yours_running(&peer))))
                .into_any_element()
        }
    })
}

pub fn receipt(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.discord_receipt {
        return None;
    }
    let left_out = match crate::discord_job::shown(view)? {
        di::State::Done { left_out, .. } | di::State::Missing { left_out, .. } => left_out.clone(),
        _ => return None,
    };
    let can_change = view.permissions.iter().any(|p| p == "manage_server");
    let big: Vec<_> = left_out.iter().filter(|f| f.reason == di::Reason::TooLarge).cloned().collect();
    let gone: Vec<_> = left_out.iter().filter(|f| f.reason == di::Reason::NotDownloaded).cloned().collect();
    let close = |c: &mut Client| c.shared.lock().expect("ui state").discord_receipt = false;
    let can_retry = crate::discord_job::can_retry();
    let again = |files: &[di::LeftOut]| {
        let urls: Vec<String> = files.iter().map(|f| f.url.clone()).collect();
        move |c: &mut Client| {
            c.shared.lock().expect("ui state").discord_receipt = false;
            crate::discord_job::retry(c.shared.clone(), urls.clone());
        }
    };

    let list = |id: &'static str, files: &[di::LeftOut]| {
        crate::ui::with_bar(id, div()
            .id(id)
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(160.0))
            .overflow_y_scroll()
            .text_size(px(13.0))
            .children(files.iter().map(|f| {
                div()
                    .flex()
                    .gap_3()
                    .child(div().flex_1().min_w_0().truncate().child(f.name.clone()))
                    .children(f.size.map(|s| div().text_color(rgb(t::MUTED)).child(di::format_file_size(s))))
            })))
    };
    let section_title = |s: &'static str| {
        div().text_size(px(13.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(s)
    };

    let popup = popup("discord-receipt")
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(title(tr(di::RECEIPT_TITLE)))
                .child(close_button("discord-receipt-x", close, cx)),
        )
        .child(hint(di::receipt_summary(left_out.len())))
        .children((!big.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(section_title(tr(di::TOO_BIG_HEADING)))
                .child(hint(di::too_big_hint(can_change, di::need_mb(&left_out))))
                .child(list("discord-big", &big))
                .child(div().flex().child(if can_retry {
                    small("discord-big-again", ui::Tone::Primary, tr("Try again"), again(&big), cx)
                } else {
                    small(
                        "discord-drop-again",
                        ui::Tone::Primary,
                        tr("Drop the package to try again"),
                        |c| {
                            c.shared.lock().expect("ui state").discord_receipt = false;
                            c.open_discord_dialog();
                        },
                        cx,
                    )
                }))
        }))
        .children((!gone.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(section_title(tr(di::GONE_HEADING)))
                .child(hint(tr(di::GONE_HINT)))
                .child(list("discord-gone", &gone))
                .children(can_retry.then(|| div().flex().child(small("discord-gone-again", ui::Tone::Neutral, tr("Try again"), again(&gone), cx))))
        }))
        .child(div().flex().justify_end().child(small("discord-receipt-close", ui::Tone::Neutral, tr("Close"), close, cx)));
    Some(backdrop("discord-receipt-backdrop", crate::ui::with_bar("discord-receipt", popup)))
}
