//! `components/skeletons/`: the shapes that stand in for a channel list, a
//! member, a server's details and the voice view while they load.
//!
//! `@gryt/ui`'s `Skeleton` is white at 9% with a pulse, and its own comment
//! says why that rather than a surface colour:
//!
//! > Not bg-gryt-surface-raised: four points of luminance is invisible on a
//! > laptop at an angle. A white wash stays visible on any surface, and dims
//! > as it pulses.
//!
//! The pulse is not here. A GPUI window that is not drawing has no animation
//! clock, so a pulsing skeleton would sit at whatever value the last frame
//! left it on. Still at full is the honest one of the two.

use gpui::{div, prelude::*, px, AnyElement};
use crate::theme::{rgba};

use crate::theme as t;

/// `bg-white/9`.
const WASH: u32 = 0xffffff17;

#[derive(Clone, Copy)]
pub enum Variant {
    /// `h-4 rounded-(--gryt-radius-sm)`.
    Text,
    /// `rounded-(--gryt-radius-lg)`.
    Rounded,
    /// `rounded-(--gryt-radius-full)`.
    Circular,
}

/// One bar. `height` of `None` is the text variant's own `h-4`.
pub fn bar(variant: Variant, width: f32, height: Option<f32>) -> AnyElement {
    let height = height.unwrap_or(16.0);
    let radius = match variant {
        Variant::Text => t::radius_sm(),
        Variant::Rounded => t::radius_lg(),
        Variant::Circular => height / 2.0,
    };
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .bg(rgba(WASH))
        .into_any_element()
}

/// `ChannelSkeleton`: four rows, their names alternating 80 and 120 wide so
/// the column does not read as a table.
pub fn channels() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .w_full()
        .children((0..4).map(|i| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .p_2()
                .rounded(px(t::radius_lg()))
                .bg(rgb_neutral_3())
                .border_1()
                .border_color(crate::theme::rgb(t::NEUTRAL_4))
                .child(bar(Variant::Circular, 16.0, Some(16.0)))
                .child(bar(
                    Variant::Text,
                    if i % 2 == 0 { 80.0 } else { 120.0 },
                    Some(16.0),
                ))
        }))
        .into_any_element()
}

fn rgb_neutral_3() -> gpui::Rgba {
    crate::theme::rgb(t::NEUTRAL_3)
}

/// `UserSkeleton`: a 24px face, a name, and the status mark on the other end.
pub fn user() -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(bar(Variant::Circular, 24.0, Some(24.0)))
                .child(bar(Variant::Text, 80.0, Some(16.0))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(bar(Variant::Circular, 12.0, Some(12.0))),
        )
        .into_any_element()
}

/// `ServerDetailsSkeleton`: the server's name and its line, then the channel
/// list.
pub fn server_details() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .w_full()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .w_full()
                // The header's own bar is radius-md there rather than the
                // text variant's radius-sm.
                .child(
                    div()
                        .flex_none()
                        .w(px(120.0))
                        .h(px(24.0))
                        .rounded(px(t::radius_md()))
                        .bg(rgba(WASH)),
                )
                .child(bar(Variant::Text, 80.0, Some(16.0))),
        )
        .child(channels())
        .into_any_element()
}

/// `VoiceViewSkeleton`: three tiles with a 48px face each, and the controls
/// pinned to the bottom.
pub fn voice_view() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .rounded(px(t::radius_lg()))
        .bg(rgb_neutral_3())
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_4()
                .children((0..3).map(|i| {
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .px_12()
                        .py_4()
                        .rounded(px(t::radius_lg()))
                        .bg(rgb_neutral_3())
                        .border_1()
                        .border_color(crate::theme::rgb(t::NEUTRAL_4))
                        .child(bar(Variant::Circular, 48.0, Some(48.0)))
                        .child(bar(
                            Variant::Text,
                            if i % 2 == 0 { 60.0 } else { 80.0 },
                            Some(16.0),
                        ))
                }))
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .p_6()
                        .child(
                            div()
                                .w(px(120.0))
                                .h(px(40.0))
                                .rounded(px(t::radius_md()))
                                .bg(rgba(WASH)),
                        ),
                ),
        )
        .into_any_element()
}
