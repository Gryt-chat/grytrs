//! The swatch's picker. Gryt's swatch is `<input type="color">`, which in Electron opens
//! Chromium's chooser: a saturation and value square over a hue strip. This is its maths.

use super::oklch::{hex_to_rgb, rgb_to_hex};

/// Hue in degrees, saturation and value from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

pub fn hex_to_hsv(hex: &str) -> Option<Hsv> {
    let [r, g, b] = hex_to_rgb(hex);
    if [r, g, b].iter().any(|c| c.is_nan()) {
        return None;
    }
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    Some(Hsv { h, s: if max == 0.0 { 0.0 } else { d / max }, v: max })
}

pub fn hsv_to_hex(c: Hsv) -> String {
    let h = c.h.rem_euclid(360.0) / 60.0;
    let chroma = c.v * c.s;
    let x = chroma * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = c.v - chroma;
    rgb_to_hex([r + m, g + m, b + m])
}

/// The square at a point, 0 to 1 across and down: saturation rises to the right and value
/// falls going down.
pub fn at_square(hue: f64, x: f64, y: f64) -> Hsv {
    Hsv { h: hue, s: x.clamp(0.0, 1.0), v: 1.0 - y.clamp(0.0, 1.0) }
}

/// The strip at a point, 0 to 1 across, as a hue. The right end is 359, so it stays red
/// rather than wrapping to the left mark.
pub fn at_strip(x: f64) -> f64 {
    (x.clamp(0.0, 1.0) * 360.0).min(359.0)
}

/// The strip's stops, every 60 degrees, for drawing it in two-stop pieces.
pub const STRIP_STOPS: [&str; 7] = ["#ff0000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff", "#ff0000"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_survives_the_round_trip() {
        for hex in ["#968ff8", "#111318", "#ffffff", "#000000", "#4ade80", "#ff0000", "#7dd3fc", "#fbbf24"] {
            assert_eq!(hsv_to_hex(hex_to_hsv(hex).unwrap()), hex);
        }
        assert_eq!(hex_to_hsv("#ff0000"), Some(Hsv { h: 0.0, s: 1.0, v: 1.0 }));
        assert_eq!(hex_to_hsv("#zz0000"), None);
    }

    #[test]
    fn the_square_and_strip_read_like_chromium() {
        assert_eq!(hsv_to_hex(at_square(120.0, 1.0, 0.0)), "#00ff00");
        assert_eq!(hsv_to_hex(at_square(120.0, 0.0, 0.0)), "#ffffff");
        assert_eq!(hsv_to_hex(at_square(120.0, 0.5, 1.0)), "#000000");
        assert_eq!(at_strip(0.5), 180.0);
        assert_eq!(at_strip(2.0), 359.0);
        for (i, stop) in STRIP_STOPS.iter().enumerate() {
            assert_eq!(hsv_to_hex(Hsv { h: i as f64 * 60.0, s: 1.0, v: 1.0 }), *stop);
        }
    }
}
