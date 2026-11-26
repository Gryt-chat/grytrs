//! `CallCapsuleFace.tsx`: the face on the rail while a call is up, and the
//! card that opens off it.
//!
//! The face is 36px, round, under a double ring: `0 0 0 2px
//! --gryt-success-3, 0 0 0 4px --gryt-call-ring`, with `mb-1` under it. It
//! sits above `MiniControls` at the bottom of the rail, and pressing it takes
//! you back to the call.
//!
//! The card is a `PreviewCard` on the right, `align: end`, 14px off the face:
//! 250px wide at `p-3.5` with `gap-2.5`. The title at 14px weight 700 over
//! where it is at 12px muted, then the clock in `--gryt-success-11` with the
//! faces of up to five people piled on the right at 24px each, overlapped by
//! 6 and ringed in `--gryt-surface`. Back to the call closes it.
//!
//! One branch of three. A DM draws the other person, a group draws
//! `GroupFace`, and a server channel draws the server's own icon — this is
//! the third, because the DM directory has not been ported.

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::{images, theme as t, ui, Client, Shared};

const FACE: f32 = 36.0;
const PILE: f32 = 24.0;
const PILE_MAX: usize = 5;

/// `.gryt-call-capsule`: the pill the face and the mini controls sit in.
/// `6px 4px` at radius 9999, on `--gryt-success-3` behind an inset
/// `--gryt-success-6`.
///
/// Amber until the call is actually up, so the controls being there is not
/// read as the call being there.
pub fn capsule(live: bool, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        // `gap: isColumn ? "5px" : "8px"`.
        .gap(px(5.0))
        .rounded_full()
        // `padding: 6px 4px` under an inset 1px shadow, which takes no room; a border does, so it comes off the padding.
        .px(px(3.0))
        .py(px(5.0))
        .bg(rgb(if live { t::SUCCESS_3 } else { t::WARNING_3 }))
        .border_1()
        .border_color(rgb(if live { t::SUCCESS_6 } else { t::WARNING_6 }))
        .children(children)
        .into_any_element()
}

/// The capsule's camera and share: `CallControlButton`, green while live as the call bar's are.
pub fn media_button(id: &'static str, glyph: &'static str, live: bool) -> gpui::Stateful<gpui::Div> {
    crate::ui::icon_button(id, crate::ui::Tone::Ghost, crate::ui::Size::XSmall)
        .relative()
        .when(live, |d| d.bg(rgb(t::SUCCESS_6)))
        .child(crate::icons::icon(glyph, 16.0, if live { t::SUCCESS_11 } else { t::MUTED }))
}

/// `direction="popout"`: the same pill as a row, as the popout's hover bar has it.
pub fn capsule_row(live: bool, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded_full()
        .px(px(3.0))
        .py(px(5.0))
        .bg(rgb(if live { t::SUCCESS_3 } else { t::WARNING_3 }))
        .border_1()
        .border_color(rgb(if live { t::SUCCESS_6 } else { t::WARNING_6 }))
        .children(children)
        .into_any_element()
}

pub fn face(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let channel_id = view.in_voice.clone()?;
    let name = view
        .channels
        .iter()
        .find(|c| c.id == channel_id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "Voice".to_string());
    Some(
        div()
            .id("call-capsule")
            .relative()
            .mb_1()
            .flex_none()
            .size(px(FACE))
            .rounded_full()
            .cursor_pointer()
            // `0 0 0 2px --gryt-success-3, 0 0 0 4px --gryt-call-ring`.
            // Two spread-only shadows rather than a border, so the 36px box
            // stays 36px and lines up with the controls under it.
            .shadow(vec![
                gpui::BoxShadow {
                    color: rgb(t::SUCCESS_3).into(),
                    offset: gpui::point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(2.0),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: rgb(t::SUCCESS_9).into(),
                    offset: gpui::point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(4.0),
                    inset: false,
                },
            ])
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(t::SURFACE_RAISED))
            .text_size(px(t::TEXT_XS))
            .font_family(t::font_body_medium())
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(rgb(t::TEXT))
            .child(t::initial(if view.server.is_empty() { &name } else { &view.server }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.toggle_capsule_card();
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

/// The card, drawn over the layout rather than inside the 56px rail: at 250
/// it would wrap a channel name one character per line. The real one is a
/// popover off the face.
pub fn card(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.capsule_card {
        return None;
    }
    let channel_id = view.in_voice.clone()?;
    let channel = view.channels.iter().find(|c| c.id == channel_id);
    let title = channel.map(|c| c.name.clone()).unwrap_or_else(|| "Voice".into());
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let people: Vec<&crate::Row> = view
        .members
        .iter()
        .filter(|m| m.presence == "in_voice")
        .take(PILE_MAX)
        .collect();
    let seconds = gryt_core::call_clock::elapsed(view.call_since, crate::now_ms());

    Some(
        div()
            .absolute()
            .left(px(66.0))
            .bottom(px(72.0))
            .flex()
            .w(px(250.0))
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .rounded(px(t::radius_lg()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_SM))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(t::TEXT))
                            .child(crate::emoji::shortcodes(&title).into_owned()),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            // `Voice · {serverName}`: the server-channel
                            // branch. A DM says Call and a group Group call.
                            .child(format!("Voice \u{b7} {server}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(t::SUCCESS_11))
                            .child(gryt_core::call_clock::capsule_line(
                                view.call_since.is_some(),
                                seconds,
                            )),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .flex()
                            .children(people.into_iter().enumerate().map(|(ix, m)| {
                                let disc = div()
                                    .flex_none()
                                    .size(px(PILE))
                                    .rounded_full()
                                    .overflow_hidden()
                                    // `marginLeft: -6` on every one, the
                                    // first included.
                                    .ml(px(-6.0))
                                    .border(px(2.0))
                                    .border_color(rgb(t::SURFACE));
                                let _ = ix;
                                match crate::owls::designed_for(&m.name, m.worn.as_deref())
                                    .or_else(|| view.avatar_url(&m.id).and_then(|url| images::cache().get(&url)))
                                {
                                    Some(image) => disc.child(img(image).size_full()),
                                    None => disc
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(rgb(t::tile_colour(&m.id)))
                                        .text_size(px(10.0))
                                        .text_color(rgb(t::ON_ACCENT))
                                        .child(crate::ui::owl_fill(&m.name)),
                                }
                            })),
                    ),
            )
            .child(
                ui::button("capsule-back", ui::Tone::Primary, ui::Size::Small)
                    .flex_none()
                    .child(crate::ui::lift("Back to the call"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.back_to_call();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}
