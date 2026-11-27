//! `PlanModeBanner.tsx` and `PausedServer.tsx`: a Gryt Cloud server after a
//! failed payment. The banner sits over the channel for everyone; the owner's
//! opens "Your card was declined". A paused server shows this in place of its
//! channels.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use gryt_core::plan_mode as pm;

use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client, Shared};

fn owner(view: &Shared) -> bool {
    view.role == "owner"
}

fn tile(glyph: &'static str, side: f32, glyph_size: f32, bg: u32, fg: u32) -> gpui::Div {
    div().flex().flex_none().items_center().justify_center().size(px(side)).rounded(px(t::radius_md())).bg(rgb(bg)).child(icons::icon(glyph, glyph_size, fg))
}

fn billing(id: &'static str, label: String, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    ui::button(id, ui::Tone::Primary, ui::Size::Medium)
        .child(label)
        .child(icons::icon(icons::ARROW_SQUARE_OUT_BOLD, 12.0, t::ON_ACCENT))
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.open_url(pm::BILLING_URL)))
}

pub fn banner(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.panel == crate::Panel::Messages || view.failed {
        return None;
    }
    let owner = owner(view);
    let (title, text) = pm::banner(view.plan_mode.as_deref(), owner, &view.plan_dates, crate::now_ms())?;
    let frame = div().flex_none().rounded(px(t::radius_lg())).bg(rgb(t::DANGER_3)).border_1().border_color(rgb(t::DANGER_6));
    if !owner {
        return Some(
            frame
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_3()
                .px_5()
                .py(px(10.0))
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::DANGER_11)).child(title))
                .child(div().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(text))
                .into_any_element(),
        );
    }
    Some(
        frame
            .flex()
            .items_center()
            .gap(px(14.0))
            .px_5()
            .py_3()
            .child(tile(icons::WARNING_FILL, 36.0, 18.0, t::DANGER_4, t::DANGER_11))
            .child(
                div()
                    .id("plan-why")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .cursor_pointer()
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                    .child(div().text_size(px(13.0)).underline().child(text))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.shared.lock().expect("ui state").plan_why = true;
                        cx.notify();
                    })),
            )
            .child(billing("plan-try-again", pm::TRY_AGAIN.into(), cx))
            .into_any_element(),
    )
}

fn close_why(cx: &mut Context<Client>) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").plan_why = false;
        cx.notify();
    })
}

/// 6.3: what happened, what happens next, and the usual reasons a card is refused.
pub fn why(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.plan_why {
        return None;
    }
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let label = |text: &'static str| div().text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(text.to_uppercase());
    let steps = pm::steps(&view.plan_dates);
    let colour = |c: u8| match c {
        0 => t::SUCCESS_11,
        1 => t::WARNING_11,
        _ => t::DANGER_11,
    };
    let causes = [icons::CREDIT_CARD_FILL, icons::SHIELD_WARNING_FILL, icons::PROHIBIT_FILL];
    // shortcut: no Cloud usage asked for here, so the line names no amount or day until it is.
    let what = pm::what_happened(&server, None, None);
    let popup = div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .w(px(540.0))
        .max_w_full()
        .p_6()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(tile(icons::WARNING_FILL, 36.0, 18.0, t::DANGER_3, t::DANGER_11))
                .child(div().flex_1().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(pm::WHY_TITLE))
                .child(ui::icon_button("plan-why-x", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::X_BOLD, 16.0, t::TEXT)).on_mouse_down(MouseButton::Left, close_why(cx))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .rounded(px(t::radius_lg()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .px_4()
                .py_3()
                .child(div().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(pm::WHAT_HAPPENED))
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(what)),
        )
        .when(!steps.is_empty(), |d| {
            d.child(label(pm::WHAT_NEXT)).child(div().flex().gap(px(6.0)).children(steps.into_iter().map(|(when, what, c)| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(6.0))
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(div().h(px(4.0)).rounded_full().bg(rgb(colour(c))))
                    .child(div().text_size(px(13.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(when))
                    .child(what)
            })))
        })
        .child(label(pm::CAUSES_TITLE))
        .child(
            div().flex().flex_col().overflow_hidden().rounded(px(t::radius_lg())).border_1().border_color(rgb(t::BORDER)).children(pm::CAUSES.iter().zip(causes).enumerate().map(|(i, (text, glyph))| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .min_h(px(60.0))
                    .px_4()
                    .py_3()
                    .text_size(px(t::TEXT_SM))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when(i > 0, |d| d.border_t_1().border_color(rgb(t::NEUTRAL_4)))
                    .child(tile(glyph, 36.0, 18.0, t::NEUTRAL_4, t::TEXT))
                    .child(*text)
            })),
        )
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(ui::button("plan-why-close", ui::Tone::Ghost, ui::Size::Large).flex_1().child("Close").on_mouse_down(MouseButton::Left, close_why(cx)))
                .child(billing("plan-why-retry", pm::TRY_AGAIN.into(), cx).flex_1()),
        );
    Some(crate::confirm_dialog::backdrop("plan-why-dialog", div().occlude().child(popup)))
}

/// 6.6 (members) and 6.7 (owner), in place of the channels.
pub fn paused(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.plan_mode.as_deref() != Some("paused") || view.panel == crate::Panel::Messages {
        return None;
    }
    let owner = owner(view);
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let host = view.host.clone();
    let buttons = if owner {
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(10.0))
            .pt(px(6.0))
            .child(ui::button("paused-download", ui::Tone::Neutral, ui::Size::Medium).child(pm::DOWNLOAD).on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.open_url(&format!("{}/servers", gryt_core::cloud::CONSOLE))),
            ))
            // shortcut: Renew names no amount, since Cloud usage isn't asked for outside settings yet.
            .child(billing("paused-renew", pm::renew_label(None), cx))
    } else {
        div().flex().justify_center().pt(px(6.0)).child(ui::button("paused-leave", ui::Tone::Neutral, ui::Size::Medium).child(pm::LEAVE).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").leave_server = Some((host.clone(), true));
                cx.notify();
            }),
        ))
    };
    Some(
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .w(px(420.0))
                    .max_w_full()
                    .child(div().flex().items_center().justify_center().size(px(56.0)).rounded(px(16.0)).bg(rgb(t::DANGER_3)).child(icons::icon(icons::PAUSE_FILL, 26.0, t::DANGER_11)))
                    .child(div().text_size(px(24.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_center().child(pm::paused_title(&server)))
                    .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).text_center().child(pm::paused_text(owner, &view.plan_dates)))
                    .child(buttons),
            )
            .into_any_element(),
    )
}
