use crate::theme::rgb;
use gpui::{div, prelude::*, px, AnyElement};

use crate::theme as t;

// The curve both keyframe sets name, applied per keyframe segment as CSS does.
fn ease(x: f32) -> f32 {
    t::cubic_bezier(0.16, 1.0, 0.3, 1.0, x.clamp(0.0, 1.0))
}

pub fn hop(ms: i64) -> f32 {
    let x = (ms.rem_euclid(1600)) as f32 / 1600.0;
    let up = if x < 0.3 { ease(x / 0.3) } else { 1.0 - ease((x - 0.3) / 0.7) };
    -70.0 * up
}

fn burst(ms: i64, delay_ms: i64) -> (f32, f32, f32) {
    let x = ((ms - delay_ms).rem_euclid(3200)) as f32 / 3200.0;
    if x < 0.45 {
        (ease(x / 0.45), 0.0, 1.0)
    } else if x < 0.6 {
        let k = ease((x - 0.45) / 0.15);
        (1.0, 40.0 * k, 1.0 - k)
    } else {
        (1.0, 40.0, 0.0)
    }
}

const COLOURS: [u32; 6] = [t::ACCENT_9, t::WARNING_11, t::DANGER_11, t::SUCCESS_11, t::ACCENT_11, 0x7dd3fc];

struct Piece {
    dx: f32,
    dy: f32,
    rot: f32,
    w: f32,
    h: f32,
    colour: u32,
    delay_ms: i64,
}

fn pieces() -> Vec<Piece> {
    (0..28)
        .map(|i| {
            let r = |n: f32| ((i as f32 * 97.13 + n * 13.7).sin() + 1.0) / 2.0;
            Piece {
                dx: (r(1.0) * 440.0 - 220.0).round(),
                dy: (-40.0 - r(2.0) * 150.0).round(),
                rot: (r(3.0) * 1000.0 - 500.0).round(),
                w: [6.0, 8.0, 10.0][i % 3],
                h: [6.0, 10.0, 14.0][(i * 7) % 3],
                colour: COLOURS[i % COLOURS.len()],
                delay_ms: (r(4.0) * 250.0).round() as i64,
            }
        })
        .collect()
}

// `gryt-cheer`: 0 to -14deg, 0.8s ease-in-out, alternating.
pub fn wing(ms: i64) -> f32 {
    let u = ms.rem_euclid(1600) as f32 / 800.0;
    -14.0 * t::motion_ease_in_out(if u <= 1.0 { u } else { 2.0 - u })
}

const VIEW: (f32, f32, f32, f32) = (-160.0, -260.0, 1589.0, 1560.0);
const WING_COLOUR: u32 = 0x7c6ec3;

// GPUI turns an svg about its centre c, so turning about p needs a shift of (R - I)(c - p).
fn wing_at(size: f32, pivot: (f32, f32), mirrored: bool, degrees: f32) -> AnyElement {
    let k = size / VIEW.2.max(VIEW.3);
    let top = (size - VIEW.3 * k) / 2.0;
    let p = ((pivot.0 - VIEW.0) * k, (pivot.1 - VIEW.1) * k + top);
    let c = (size / 2.0, size / 2.0);
    let a = (if mirrored { -degrees } else { degrees }).to_radians();
    let (s, co) = a.sin_cos();
    let (vx, vy) = (c.0 - p.0, c.1 - p.1);
    let shift = gpui::point(px(vx * co - vy * s - vx), px(vx * s + vy * co - vy));
    let turn = gpui::Transformation::rotate(gpui::radians(a)).with_translation(shift).with_scaling(gpui::size(if mirrored { -1.0 } else { 1.0 }, 1.0));
    gpui::svg().path("cheer-wing.svg").absolute().inset_0().size(px(size)).text_color(rgb(WING_COLOUR)).with_transformation(turn).into_any_element()
}

pub fn owl(image: std::sync::Arc<gpui::Image>, size: f32, still: bool) -> AnyElement {
    let moving = !still && !gryt_core::spring::reduced();
    let now = crate::now_ms();
    let lift = if moving { hop(now) * size / VIEW.3 } else { 0.0 };
    let swing = if moving { wing(now) } else { 0.0 };
    if moving {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
    div()
        .relative()
        .flex()
        .flex_none()
        .mt(px(lift))
        .child(gpui::img(image).size(px(size)))
        .child(wing_at(size, (1010.0, 844.0), false, swing))
        .child(wing_at(size, (1269.0 - 1010.0, 844.0), true, swing))
        .into_any_element()
}

pub fn confetti(size: f32) -> AnyElement {
    if gryt_core::spring::reduced() {
        return div().into_any_element();
    }
    let ms = crate::now_ms();
    crate::ANIMATE_UNTIL.fetch_max(ms + 50, std::sync::atomic::Ordering::Relaxed);
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            for p in pieces() {
                let (along, fall, opacity) = burst(ms, p.delay_ms);
                if opacity <= 0.0 {
                    continue;
                }
                let centre = (ox + size * 0.5 + p.dx * along + p.w / 2.0, oy + size * 0.4 + (p.dy + 120.0) * along + fall + p.h / 2.0);
                let mut b = gpui::PathBuilder::fill();
                b.add_polygon(&piece_outline(p.w, p.h, (p.rot * along).to_radians(), centre), true);
                if let Ok(path) = b.build() {
                    window.paint_path(path, gpui::Rgba { a: opacity, ..rgb(p.colour) });
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

// A 2px-round rectangle turned about its centre, since a div can't rotate.
fn piece_outline(w: f32, h: f32, angle: f32, (cx, cy): (f32, f32)) -> Vec<gpui::Point<gpui::Pixels>> {
    let r = 2.0f32.min(w / 2.0).min(h / 2.0);
    let (s, c) = angle.sin_cos();
    let corners = [(w / 2.0 - r, -h / 2.0 + r, -90.0f32), (w / 2.0 - r, h / 2.0 - r, 0.0), (-w / 2.0 + r, h / 2.0 - r, 90.0), (-w / 2.0 + r, -h / 2.0 + r, 180.0)];
    corners
        .iter()
        .flat_map(|&(x, y, from)| (0..=4).map(move |i| {
            let a = (from + i as f32 * 22.5).to_radians();
            (x + r * a.cos(), y + r * a.sin())
        }))
        .map(|(x, y)| gpui::point(px(cx + x * c - y * s), px(cy + x * s + y * c)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owl_is_down_at_the_ends_and_highest_at_30_percent() {
        assert!(hop(0).abs() < 1e-3);
        assert!((hop(480) + 70.0).abs() < 0.01);
        assert!(hop(1599).abs() < 0.5);
        assert!(hop(240) < hop(100) || hop(240) < -40.0);
    }

    #[test]
    fn the_wings_swing_to_minus_14_and_back_every_1600ms() {
        assert!(wing(0).abs() < 1e-3);
        assert!((wing(800) + 14.0).abs() < 0.01);
        assert!((wing(400) + 7.0).abs() < 0.01);
        assert!((wing(1200) - wing(400)).abs() < 0.01);
        assert!(wing(1600).abs() < 1e-3);
    }

    #[test]
    fn a_piece_flies_then_falls_and_fades() {
        let along = burst(1440, 0).0;
        assert!((along - 1.0).abs() < 1e-3, "{along}");
        assert_eq!(burst(2500, 0).2, 0.0);
        assert!(burst(1700, 0).2 < 1.0);
        assert_eq!(pieces().len(), 28);
    }
}
