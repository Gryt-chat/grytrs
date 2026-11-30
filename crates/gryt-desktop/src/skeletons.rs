use gpui::{div, prelude::*, px, AnyElement};
use crate::theme::{rgba};

use crate::theme as t;

const WASH: u32 = 0xffffff17;

#[derive(Clone, Copy)]
pub enum Variant {
    Text,
    Rounded,
    Circular,
}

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
        .opacity(pulse(crate::now_ms()))
        .into_any_element()
}

fn pulse(now: i64) -> f32 {
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    let half = (now.rem_euclid(2000) as f32 / 1000.0 - 1.0).abs();
    0.5 + 0.5 * t::cubic_bezier(0.4, 0.0, 0.6, 1.0, half)
}

pub fn picture_size(width: Option<u32>, height: Option<u32>, cap: f32) -> Option<(f32, f32)> {
    let (w, h) = (width? as f32, height? as f32);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let shown = w.min(cap).min(cap * w / h);
    Some((shown, shown * h / w))
}

pub fn picture(width: Option<u32>, height: Option<u32>, cap: f32) -> AnyElement {
    let (w, h) = picture_size(width, height, cap).unwrap_or((320.0, 240.0));
    div().flex_none().w(px(w)).h(px(h)).rounded(px(t::radius_md())).bg(rgba(WASH)).into_any_element()
}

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

#[cfg(test)]
mod tests {
    use super::picture_size;

    #[test]
    fn the_pulse_dims_to_half_and_back_every_two_seconds() {
        assert_eq!(super::pulse(0), 1.0);
        assert_eq!(super::pulse(1000), 0.5);
        assert_eq!(super::pulse(2000), 1.0);
        assert!((super::pulse(500) - 0.75).abs() < 0.01);
    }

    #[test]
    fn a_picture_is_capped_either_way_and_keeps_its_shape() {
        assert_eq!(picture_size(Some(600), Some(300), 480.0), Some((480.0, 240.0)));
        assert_eq!(picture_size(Some(1000), Some(500), 620.0), Some((620.0, 310.0)));
        assert_eq!(picture_size(Some(100), Some(1000), 480.0), Some((48.0, 480.0)));
        assert_eq!(picture_size(Some(300), Some(200), 480.0), Some((300.0, 200.0)));
        assert_eq!(picture_size(None, Some(5), 480.0), None);
        assert_eq!(picture_size(Some(0), Some(5), 480.0), None);
    }
}
