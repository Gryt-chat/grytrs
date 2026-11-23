//! `ServerPluginsModal`: what a server runs, for the people it runs it on.
//! And `PluginPanels`: what client plugins have asked to show, under the
//! member list.

use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::server_plugins as sp;

/// The port runs no client plugins, so nothing is ever installed here.
const INSTALLED: &[&str] = &[];

pub fn modal(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.plugins_open {
        return None;
    }
    let plugins = &view.plugins;
    let missing = sp::missing_halves(plugins, INSTALLED);
    let missing_ids: Vec<&str> = missing.iter().map(|p| p.id.as_str()).collect();

    let list = if plugins.is_empty() {
        div()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::MUTED))
            .child(sp::NOTHING_NAMED)
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(plugins.iter().enumerate().map(|(ix, p)| {
                let is_missing = missing_ids.contains(&p.id.as_str());
                card(ix, p, is_missing, cx)
            }))
            .into_any_element()
    };

    Some(
        div()
            .id("server-plugins")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .child(
                div()
                    .id("server-plugins-popup")
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(640.0))
                    .max_w_full()
                    .max_h(px(752.0))
                    .overflow_y_scroll()
                    .p(px(20.0))
                    .rounded(px(t::radius_surface()))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(t::TEXT_BASE))
                                    .font_family(t::font_body_semibold())
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(sp::title(&view.host)),
                            )
                            .child(
                                ui::icon_button("server-plugins-close", ui::Tone::Ghost, ui::Size::XSmall)
                                    .aria_label("Close")
                                    .child(icons::icon(icons::X_REGULAR, 16.0, t::MUTED))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.shared.lock().expect("ui state").plugins_open = false;
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(sp::INTRO))
                    .children((!missing.is_empty()).then(|| {
                        ui::surface(false).child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(bold_sm(sp::missing_heading(missing.len())))
                                .child(muted_xs(sp::MISSING_BODY)),
                        )
                    }))
                    .child(list),
            )
            .into_any_element(),
    )
}

fn bold_sm(text: String) -> gpui::Div {
    div()
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(text)
}

fn muted_xs(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(text.into())
}

fn card(ix: usize, p: &sp::Announced, missing: bool, cx: &mut Context<Client>) -> AnyElement {
    // The name bold, then "by author" and "not installed here" in the
    // normal weight and muted, in one run.
    let mut heading = p.name.clone();
    let bold_end = heading.len();
    if let Some(a) = &p.author {
        heading.push_str(&format!(" by {a}"));
    }
    if missing {
        heading.push_str(sp::NOT_INSTALLED);
    }
    let heading = gpui::StyledText::new(heading.clone())
        .with_highlights(vec![
            (
                0..bold_end,
                gpui::HighlightStyle { color: Some(rgb(t::TEXT).into()), ..Default::default() },
            ),
            (
                bold_end..heading.len(),
                gpui::HighlightStyle { color: Some(rgb(t::MUTED).into()), ..Default::default() },
            ),
        ])
        .with_font_family_overrides(vec![(0..bold_end, t::font_body_bold().into())]);

    let homepage = p.homepage.clone();
    ui::surface(false)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).child(heading))
                .children(p.description.clone().map(|d| div().text_size(px(t::TEXT_XS)).child(d)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .children(sp::describe_capabilities(&p.capabilities).into_iter().map(|l| div().child(l))),
                )
                .children(p.capabilities.is_empty().then(|| muted_xs(sp::ASKED_NOTHING)))
                .children((missing && homepage.is_none()).then(|| muted_xs(sp::NO_ADDRESS)))
                .children(homepage.map(|href| {
                    div()
                        .id(("plugin-link", ix))
                        .cursor_pointer()
                        .text_size(px(t::TEXT_XS))
                        .underline()
                        .child(sp::link_label(missing))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(&href)))
                })),
        )
        .into_any_element()
}

/// `PluginPanels`, inside the member list's scroll, after the groups.
pub fn panels(view: &Shared) -> impl Iterator<Item = AnyElement> + '_ {
    view.panels.shown().map(|(_, name, panel)| {
        div()
            .mt_4()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_1()
                    .pt(px(2.0))
                    .pb(px(6.0))
                    .bg(rgb(t::NEUTRAL_3))
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(
                        div()
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(panel.title.to_uppercase()),
                    )
                    .child(
                        div()
                            .font_family(t::font_body_medium())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .opacity(0.7)
                            .child(name.to_string()),
                    ),
            )
            .child(if panel.rows.is_empty() {
                div()
                    .px_1()
                    .py_1()
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .opacity(0.7)
                    .child(sp::NOTHING_TO_SHOW)
            } else {
                div().flex().flex_col().gap_1().children(panel.rows.iter().map(|r| {
                    div()
                        .flex()
                        .items_baseline()
                        .gap_2()
                        .px_1()
                        .py(px(2.0))
                        .min_w_0()
                        .text_size(px(t::TEXT_SM))
                        .child(div().flex_shrink(1.0).min_w_0().truncate().child(r.label.clone()))
                        .children(r.value.clone().map(|v| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_right()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(v)
                        }))
                }))
            })
            .into_any_element()
    })
}
