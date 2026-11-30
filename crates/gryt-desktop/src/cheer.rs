//! `.cheer-owl .owl-hop` and `Confetti`: the owl's hop every 1.6s and the 28 pieces that burst and fall
//! every 3.2s, both on `cubic-bezier(.16, 1, .3, 1)` and still under reduced motion. The wings don't
//! swing and a piece doesn't spin, since GPUI can't turn a div and the owl is one picture.

use gpui::{div, prelude::*, px, rgb, AnyElement};

use crate::theme as t;

/// `cubic-bezier(.16, 1, .3, 1)`, near enough as an expo ease-out.
fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(4)
}

/// `gryt-hop`: up 70 of the 1560 units the owl is drawn in by 30% of the cycle, and back by its end.
pub fn hop(ms: i64) -> f32 {
    let x = (ms.rem_euclid(1600)) as f32 / 1600.0;
    let up = if x < 0.3 { ease(x / 0.3) } else { 1.0 - ease((x - 0.3) / 0.7) };
    -70.0 * up
}

/// `gryt-burst` for one piece: how far along its path (0 to 1 across the first 45%, then the fall), and its opacity.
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
                w: [6.0, 8.0, 10.0][i % 3],
                h: [6.0, 10.0, 14.0][(i * 7) % 3],
                colour: COLOURS[i % COLOURS.len()],
                delay_ms: (r(4.0) * 250.0).round() as i64,
            }
        })
        .collect()
}

/// The owl, `size` px, hopping; `still` or reduced motion holds it down.
pub fn owl(image: std::sync::Arc<gpui::Image>, size: f32, still: bool) -> AnyElement {
    let moving = !still && !gryt_core::spring::reduced();
    let lift = if moving { hop(crate::now_ms()) * size / 1560.0 } else { 0.0 };
    if moving {
        crate::ANIMATE_UNTIL.fetch_max(crate::now_ms() + 50, std::sync::atomic::Ordering::Relaxed);
    }
    div().flex().flex_none().mt(px(lift)).child(gpui::img(image).size(px(size))).into_any_element()
}

/// A burst from the middle of the `size` box it sits in, 40% down. Nothing under reduced motion.
pub fn confetti(size: f32) -> AnyElement {
    if gryt_core::spring::reduced() {
        return div().into_any_element();
    }
    let ms = crate::now_ms();
    crate::ANIMATE_UNTIL.fetch_max(ms + 50, std::sync::atomic::Ordering::Relaxed);
    div()
        .absolute()
        .inset_0()
        .children(pieces().into_iter().map(|p| {
            let (along, fall, opacity) = burst(ms, p.delay_ms);
            let (x, y) = (p.dx * along, (p.dy + 120.0) * along + fall);
            div().absolute().left(px(size * 0.5 + x)).top(px(size * 0.4 + y)).w(px(p.w)).h(px(p.h)).rounded(px(2.0)).bg(rgb(p.colour)).opacity(opacity)
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owl_is_down_at_the_ends_and_highest_at_30_percent() {
        assert_eq!(hop(0), 0.0);
        assert!((hop(480) + 70.0).abs() < 0.01);
        assert!(hop(1599).abs() < 0.5);
        assert!(hop(240) < hop(100) || hop(240) < -40.0);
    }

    #[test]
    fn a_piece_flies_then_falls_and_fades() {
        assert_eq!(burst(1440, 0), (1.0, 0.0, 1.0));
        assert_eq!(burst(2500, 0).2, 0.0);
        assert!(burst(1700, 0).2 < 1.0);
        assert_eq!(pieces().len(), 28);
    }
}
